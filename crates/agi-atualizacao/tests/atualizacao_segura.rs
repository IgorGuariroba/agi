//! Testes isolados end-to-end para atualização segura, agendamento em Turno
//! ativo, backup SQLite com WAL, validação de comunicação UI↔daemon,
//! rollback automático e controlador assíncrono para GUI.
#![expect(
    clippy::expect_used,
    reason = "auxiliares de teste fora de #[test]; falhar com mensagem é o desejado"
)]

use std::fs::{self, File};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Shutdown, TcpListener};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixListener;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use agi_atualizacao::sha256::sha256_bytes;
use agi_atualizacao::{
    Atualizador, CaminhosInstalacao, Canal, ControladorAtualizacaoUi, ControladorServico,
    ErroAtualizacao, FaseUiAtualizacao, FonteDiretorioLocal, FonteGitHubCurl, PoliticaExecucao,
    PoliticaUrl, ReleaseBruto, ResultadoAtualizacao, SituacaoAtualizacao, SondaDaemon,
    SondaSocketUnix, ValidadorExecutavel,
};
use agi_protocolo::{
    AprovacaoId, Comando, ComandoId, CorpoEvento, Decisao, Evento, Sequencia, ThreadId, codificar,
    decodificar,
};
use flate2::Compression;
use flate2::write::GzEncoder;
use rusqlite::Connection;

static PROXIMO_ID_TESTE: AtomicU64 = AtomicU64::new(1);

struct DirTemporario {
    caminho: PathBuf,
}

impl DirTemporario {
    fn novo(nome: &str) -> Self {
        let id = PROXIMO_ID_TESTE.fetch_add(1, Ordering::Relaxed);
        let caminho =
            std::env::temp_dir().join(format!("agiat-{nome}-{}-{id}", std::process::id()));
        let _ = fs::remove_dir_all(&caminho);
        fs::create_dir_all(&caminho).expect("cria diretório temporário");
        Self { caminho }
    }

    fn path(&self) -> &Path {
        &self.caminho
    }
}

impl Drop for DirTemporario {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.caminho);
    }
}

fn construir_pacote_release(
    dir_saida: &Path,
    tag: &str,
    marcador_daemon: &str,
    marcador_ui: &str,
    marcador_cli: &str,
) -> (PathBuf, PathBuf, String) {
    fs::create_dir_all(dir_saida).expect("cria saída de pacote");
    let nome_tgz = format!("agi-{tag}-linux-x86_64.tar.gz");
    let caminho_tgz = dir_saida.join(&nome_tgz);
    let caminho_sha = dir_saida.join(format!("{nome_tgz}.sha256"));

    let daemon_script = format!("#!/bin/sh\n# {marcador_daemon}\necho '{marcador_daemon}'\n");
    let ui_script = format!("#!/bin/sh\n# {marcador_ui}\necho '{marcador_ui}'\n");
    let cli_script = format!("#!/bin/sh\n# {marcador_cli}\necho '{marcador_cli}'\n");
    let service =
        "[Unit]\nDescription=Daemon do AGI\n\n[Service]\nExecStart=%h/.local/bin/agi-daemon\n";
    let desktop = format!(
        "[Desktop Entry]\nType=Application\nName=AGI\nComment=v{tag}\nTryExec=agi-ui\nExec=agi-ui\nIcon=agi\n"
    );
    let svg = format!("<svg data-tag=\"{tag}\"/>\n");

    let tar_bytes = construir_tar_ustar(&[
        ("agi-daemon", daemon_script.as_bytes(), "0000755\0"),
        ("agi-ui", ui_script.as_bytes(), "0000755\0"),
        ("agi", cli_script.as_bytes(), "0000755\0"),
        ("agi-daemon.service", service.as_bytes(), "0000644\0"),
        ("AGI.desktop", desktop.as_bytes(), "0000644\0"),
        ("agi.svg", svg.as_bytes(), "0000644\0"),
    ]);

    let f = File::create(&caminho_tgz).expect("cria tgz");
    let mut gz = GzEncoder::new(f, Compression::default());
    gz.write_all(&tar_bytes).expect("grava tgz");
    gz.finish().expect("finaliza gzip");

    let bytes_tgz = fs::read(&caminho_tgz).expect("lê tgz");
    let hash = sha256_bytes(&bytes_tgz);
    fs::write(&caminho_sha, format!("{hash}  {nome_tgz}\n")).expect("grava sha256");

    (caminho_tgz, caminho_sha, hash)
}

fn construir_tar_ustar(entradas: &[(&str, &[u8], &str)]) -> Vec<u8> {
    let mut buf = Vec::new();
    for &(nome, dados, modo) in entradas {
        let mut cab = [0u8; 512];
        cab[..nome.len()].copy_from_slice(nome.as_bytes());
        cab[100..108].copy_from_slice(modo.as_bytes());
        cab[108..116].copy_from_slice(b"0000000\0");
        cab[116..124].copy_from_slice(b"0000000\0");
        let tam = format!("{:011o}\0", dados.len());
        cab[124..136].copy_from_slice(tam.as_bytes());
        cab[136..148].copy_from_slice(b"00000000000\0");
        cab[148..156].fill(b' ');
        cab[156] = b'0';
        cab[257..263].copy_from_slice(b"ustar\0");
        cab[263..265].copy_from_slice(b"00");
        let soma: u32 = cab.iter().map(|&b| u32::from(b)).sum();
        let cks = format!("{soma:06o}\0 ");
        cab[148..156].copy_from_slice(cks.as_bytes());
        buf.extend_from_slice(&cab);
        buf.extend_from_slice(dados);
        let pad = (512 - (dados.len() % 512)) % 512;
        buf.extend(std::iter::repeat_n(0u8, pad));
    }
    buf.extend(std::iter::repeat_n(0u8, 1024));
    buf
}

fn escrever_releases_json(dir: &Path, tags: &[(&str, bool, bool)]) {
    let lista: Vec<ReleaseBruto> = tags
        .iter()
        .map(|&(tag, prerelease, draft)| {
            let nome = format!("agi-{tag}-linux-x86_64.tar.gz");
            ReleaseBruto {
                tag_name: tag.to_owned(),
                name: Some(tag.to_owned()),
                draft,
                prerelease,
                body: Some(format!("Notas de {tag}")),
                published_at: Some("2026-12-11T18:00:00Z".to_owned()),
                assets: vec![
                    agi_atualizacao::tipos::AtivoRelease {
                        name: nome.clone(),
                        browser_download_url: format!(
                            "https://github.com/IgorGuariroba/agi/releases/download/{tag}/{nome}"
                        ),
                    },
                    agi_atualizacao::tipos::AtivoRelease {
                        name: format!("{nome}.sha256"),
                        browser_download_url: format!(
                            "https://github.com/IgorGuariroba/agi/releases/download/{tag}/{nome}.sha256"
                        ),
                    },
                ],
            }
        })
        .collect();
    let json = serde_json::to_vec_pretty(&lista).expect("serializa releases");
    fs::write(dir.join("releases.json"), json).expect("grava releases.json");
}

#[derive(Clone, Debug)]
struct EstadoDaemonSimulado {
    ativo: bool,
    paradas: usize,
    inicios: usize,
    eventos: Vec<Evento>,
    parar_flag: Option<Arc<AtomicBool>>,
}

#[derive(Debug)]
struct DaemonSimulado {
    caminhos: CaminhosInstalacao,
    estado: Arc<Mutex<EstadoDaemonSimulado>>,
    handle: Mutex<Option<thread::JoinHandle<()>>>,
}

impl DaemonSimulado {
    fn novo(caminhos: CaminhosInstalacao, eventos_iniciais: Vec<Evento>) -> Arc<Self> {
        Arc::new(Self {
            caminhos,
            estado: Arc::new(Mutex::new(EstadoDaemonSimulado {
                ativo: false,
                paradas: 0,
                inicios: 0,
                eventos: eventos_iniciais,
                parar_flag: None,
            })),
            handle: Mutex::new(None),
        })
    }

    fn adicionar_evento(&self, thread: &str, corpo: CorpoEvento) -> u64 {
        let mut g = self.estado.lock().expect("lock estado");
        let seq = u64::try_from(g.eventos.len() + 1).expect("seq");
        g.eventos.push(Evento {
            seq: Sequencia(seq),
            thread: ThreadId(thread.to_owned()),
            corpo,
        });
        seq
    }

    fn paradas(&self) -> usize {
        self.estado.lock().expect("lock").paradas
    }

    fn inicios(&self) -> usize {
        self.estado.lock().expect("lock").inicios
    }

    fn iniciar(&self) -> Result<(), ErroAtualizacao> {
        let bin = fs::read_to_string(self.caminhos.bin_daemon()).unwrap_or_default();
        if bin.contains("FALHA_NAO_INICIA") {
            return Err(ErroAtualizacao::ServicoFalhou(
                "daemon simulado recusou iniciar".to_owned(),
            ));
        }
        if bin.contains("MIGRA_SQLITE_E_QUEBRA") {
            let conn = Connection::open(self.caminhos.banco_diario())?;
            conn.pragma_update(None, "user_version", 2)?;
            conn.execute_batch("DELETE FROM eventos;")?;
            drop(conn);
        }

        let socket = self
            .caminhos
            .socket_daemon()
            .expect("socket isolado presente");
        if let Some(pai) = socket.parent() {
            fs::create_dir_all(pai)?;
        }
        if socket.exists() {
            let _ = fs::remove_file(&socket);
        }
        let listener = UnixListener::bind(&socket)?;
        listener.set_nonblocking(true)?;

        let modo_incompativel =
            bin.contains("PROTOCOLO_INCOMPATIVEL") || bin.contains("MIGRA_SQLITE_E_QUEBRA");
        let flag = Arc::new(AtomicBool::new(false));
        {
            let mut g = self.estado.lock().expect("lock");
            g.ativo = true;
            g.inicios += 1;
            g.parar_flag = Some(Arc::clone(&flag));
        }

        let estado_arc = Arc::clone(&self.estado);
        let flag_thread = Arc::clone(&flag);
        let sock_clone = socket.clone();
        let join = thread::spawn(move || {
            while !flag_thread.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((stream, _)) => {
                        let st = Arc::clone(&estado_arc);
                        let fl = Arc::clone(&flag_thread);
                        thread::spawn(move || {
                            atender_cliente_simulado(stream, &st, &fl, modo_incompativel);
                        });
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(10));
                    }
                    Err(_) => break,
                }
            }
            let _ = fs::remove_file(sock_clone);
        });
        *self.handle.lock().expect("handle") = Some(join);
        Ok(())
    }
}

impl Drop for DaemonSimulado {
    fn drop(&mut self) {
        let _ = self.parar();
    }
}

impl ControladorServico for DaemonSimulado {
    fn esta_ativo(&self) -> Result<bool, ErroAtualizacao> {
        Ok(self.estado.lock().expect("lock").ativo)
    }

    fn parar(&self) -> Result<(), ErroAtualizacao> {
        let (flag, estava_ativo) = {
            let mut g = self.estado.lock().expect("lock");
            let ativo = g.ativo;
            if ativo {
                g.paradas += 1;
            }
            g.ativo = false;
            (g.parar_flag.take(), ativo)
        };
        if let Some(f) = flag {
            f.store(true, Ordering::Relaxed);
        }
        if let Some(j) = self.handle.lock().expect("handle").take() {
            let _ = j.join();
        }
        let _ = estava_ativo;
        Ok(())
    }

    fn recarregar_e_iniciar(&self) -> Result<(), ErroAtualizacao> {
        let _ = self.parar();
        self.iniciar()
    }
}

fn atender_cliente_simulado(
    stream: std::os::unix::net::UnixStream,
    estado: &Arc<Mutex<EstadoDaemonSimulado>>,
    parar_flag: &Arc<AtomicBool>,
    modo_incompativel: bool,
) {
    let _ = stream.set_nonblocking(false);
    let _ = stream.set_read_timeout(Some(Duration::from_millis(30)));
    let Ok(escrita_raw) = stream.try_clone() else {
        return;
    };
    let mut escrita = escrita_raw;
    let mut leitura = BufReader::new(stream);
    let mut linha = String::new();

    // Espera o primeiro comando (normalmente Assinar).
    loop {
        if parar_flag.load(Ordering::Relaxed) {
            return;
        }
        linha.clear();
        match leitura.read_line(&mut linha) {
            Ok(0) => return,
            Ok(_) => break,
            Err(e)
                if matches!(
                    e.kind(),
                    std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                ) => {}
            Err(_) => return,
        }
    }

    if modo_incompativel {
        let _ = escrita.write_all(b"{\"v\":99,\"dados\":{}}\n");
        let _ = escrita.flush();
        let _ = escrita.shutdown(Shutdown::Both);
        return;
    }

    let Ok(Comando::Assinar { desde }) = decodificar::<Comando>(&linha) else {
        return;
    };

    let mut enviados_ate = desde.0;
    loop {
        if parar_flag.load(Ordering::Relaxed) {
            let _ = escrita.shutdown(Shutdown::Both);
            return;
        }

        let pendentes: Vec<Evento> = {
            let g = estado.lock().expect("lock");
            g.eventos
                .iter()
                .filter(|e| e.seq.0 > enviados_ate)
                .cloned()
                .collect()
        };
        for ev in pendentes {
            if let Ok(cod) = codificar(&ev) {
                if escrita.write_all(cod.as_bytes()).is_err() {
                    return;
                }
                enviados_ate = ev.seq.0;
            }
        }
        let _ = escrita.flush();

        let mut buf = [0u8; 64];
        match leitura.get_mut().read(&mut buf) {
            Ok(0) => {
                // Cliente fechou escrita: entrega remanescentes e fecha.
                let finais: Vec<Evento> = {
                    let g = estado.lock().expect("lock");
                    g.eventos
                        .iter()
                        .filter(|e| e.seq.0 > enviados_ate)
                        .cloned()
                        .collect()
                };
                for ev in finais {
                    if let Ok(cod) = codificar(&ev) {
                        let _ = escrita.write_all(cod.as_bytes());
                    }
                }
                let _ = escrita.flush();
                let _ = escrita.shutdown(Shutdown::Both);
                return;
            }
            Ok(_) => {}
            Err(e)
                if matches!(
                    e.kind(),
                    std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                ) => {}
            Err(_) => return,
        }
    }
}

fn preparar_instalacao_inicial(
    raiz: &Path,
    marcador_v1: &str,
    eventos: Vec<Evento>,
) -> (CaminhosInstalacao, Arc<DaemonSimulado>) {
    let caminhos = CaminhosInstalacao::isolado(raiz);
    fs::create_dir_all(caminhos.bin_dir()).expect("bin_dir");
    fs::create_dir_all(caminhos.unidade_systemd().parent().expect("sys")).expect("sys");
    fs::create_dir_all(caminhos.atalho_desktop().parent().expect("desk")).expect("desk");
    fs::create_dir_all(caminhos.icone_svg().parent().expect("icon")).expect("icon");
    fs::create_dir_all(caminhos.config_dir()).expect("cfg");
    fs::create_dir_all(caminhos.state_dir()).expect("state");

    for (caminho, texto, modo) in [
        (
            caminhos.bin_daemon(),
            format!("#!/bin/sh\n# {marcador_v1}\n"),
            0o755,
        ),
        (
            caminhos.bin_ui(),
            format!("#!/bin/sh\n# ui-{marcador_v1}\n"),
            0o755,
        ),
        (
            caminhos.bin_cli(),
            format!("#!/bin/sh\n# cli-{marcador_v1}\n"),
            0o755,
        ),
        (
            caminhos.unidade_systemd(),
            "[Unit]\nDescription=v0.1.0\n\n[Service]\nExecStart=%h/.local/bin/agi-daemon\n"
                .to_owned(),
            0o644,
        ),
        (
            caminhos.atalho_desktop(),
            "[Desktop Entry]\nName=AGI\nExec=agi-ui\n".to_owned(),
            0o644,
        ),
        (
            caminhos.icone_svg(),
            "<svg data-v=\"0.1.0\"/>\n".to_owned(),
            0o644,
        ),
    ] {
        fs::write(&caminho, texto).expect("grava inicial");
        fs::set_permissions(&caminho, fs::Permissions::from_mode(modo)).expect("chmod");
    }

    let reg = serde_json::json!({
        "versao": "0.1.0",
        "tag": "v0.1.0",
        "canal": "estavel",
        "sha256": "0".repeat(64),
        "instalado_em": "2026-12-11T00:00:00Z"
    });
    fs::write(
        caminhos.arquivo_versao_instalada(),
        serde_json::to_vec_pretty(&reg).expect("json"),
    )
    .expect("grava versao-instalada");

    // Cria banco SQLite WAL v1 com os eventos iniciais.
    let conn = Connection::open(caminhos.banco_diario()).expect("abre sqlite");
    conn.pragma_update(None, "journal_mode", "WAL")
        .expect("wal");
    conn.pragma_update(None, "user_version", 1).expect("v1");
    conn.execute_batch(
        "CREATE TABLE eventos (seq INTEGER PRIMARY KEY, thread TEXT NOT NULL, evento TEXT NOT NULL);",
    )
    .expect("ddl");
    for ev in &eventos {
        let linha = codificar(ev).expect("codifica");
        conn.execute(
            "INSERT INTO eventos (seq, thread, evento) VALUES (?1, ?2, ?3)",
            rusqlite::params![
                i64::try_from(ev.seq.0).expect("seq"),
                ev.thread.0,
                linha.trim_end_matches('\n')
            ],
        )
        .expect("insere");
    }
    drop(conn);

    let daemon = DaemonSimulado::novo(caminhos.clone(), eventos);
    daemon.iniciar().expect("inicia daemon inicial");
    (caminhos, daemon)
}

#[derive(Debug, Clone)]
struct ServicoCompartilhado(Arc<DaemonSimulado>);

impl ControladorServico for ServicoCompartilhado {
    fn esta_ativo(&self) -> Result<bool, ErroAtualizacao> {
        self.0.esta_ativo()
    }

    fn parar(&self) -> Result<(), ErroAtualizacao> {
        self.0.parar()
    }

    fn recarregar_e_iniciar(&self) -> Result<(), ErroAtualizacao> {
        self.0.recarregar_e_iniciar()
    }
}

fn evento(seq: u64, thread: &str, corpo: CorpoEvento) -> Evento {
    Evento {
        seq: Sequencia(seq),
        thread: ThreadId(thread.to_owned()),
        corpo,
    }
}

fn construir_atualizador(
    caminhos: CaminhosInstalacao,
    dir_releases: &Path,
    daemon: Arc<DaemonSimulado>,
) -> Atualizador {
    let sonda = Box::new(SondaSocketUnix::new(caminhos.socket_daemon()));
    Atualizador::com_dependencias(
        caminhos,
        Box::new(FonteDiretorioLocal::new(dir_releases)),
        Box::new(ServicoCompartilhado(daemon)),
        sonda,
        Box::new(ValidadorExecutavel),
    )
    .com_timeout_comunicacao(Duration::from_secs(3))
}

#[test]
fn atualizacao_completa_troca_ui_daemon_cli_faz_backup_e_verifica_comunicacao() {
    let temp = DirTemporario::novo("completa");
    let eventos = vec![
        evento(1, "t1", CorpoEvento::TurnoIniciado),
        evento(2, "t1", CorpoEvento::TurnoConcluido),
    ];
    let (caminhos, daemon) = preparar_instalacao_inicial(temp.path(), "DAEMON_V1", eventos);

    let releases = temp.path().join("releases");
    construir_pacote_release(&releases, "v0.2.0", "DAEMON_V2", "UI_V2", "CLI_V2");
    escrever_releases_json(&releases, &[("v0.2.0", false, false)]);

    let at = construir_atualizador(caminhos.clone(), &releases, Arc::clone(&daemon));
    let mut etapas = Vec::new();
    let res = at
        .atualizar(PoliticaExecucao::Agora, &mut |e| etapas.push(e))
        .expect("atualização bem-sucedida");

    match res {
        ResultadoAtualizacao::Aplicada {
            versao_anterior,
            versao_nova,
            canal,
            backup_banco,
            reiniciar_ui,
        } => {
            assert_eq!(versao_anterior.as_deref(), Some("0.1.0"));
            assert_eq!(versao_nova, "0.2.0");
            assert_eq!(canal, Canal::Estavel);
            assert!(reiniciar_ui);
            let bk = backup_banco.expect("backup do banco criado");
            assert!(bk.exists());
            let perm = fs::metadata(&bk).expect("meta").permissions().mode() & 0o777;
            assert_eq!(perm, 0o600);
        }
        outro @ (ResultadoAtualizacao::JaAtualizada { .. }
        | ResultadoAtualizacao::Agendada { .. }) => {
            panic!("esperava Aplicada, veio {outro:?}");
        }
    }

    assert!(
        fs::read_to_string(caminhos.bin_daemon())
            .expect("d")
            .contains("DAEMON_V2")
    );
    assert!(
        fs::read_to_string(caminhos.bin_ui())
            .expect("u")
            .contains("UI_V2")
    );
    assert!(
        fs::read_to_string(caminhos.bin_cli())
            .expect("c")
            .contains("CLI_V2")
    );
    assert!(
        fs::read_to_string(caminhos.icone_svg())
            .expect("s")
            .contains("v0.2.0")
    );
    assert!(
        fs::read_to_string(caminhos.atalho_desktop())
            .expect("desk")
            .contains(&caminhos.bin_ui().display().to_string())
    );
    assert!(!caminhos.arquivo_transacao().exists());
    assert!(!caminhos.arquivo_pendente().exists());
    assert_eq!(at.versao_atual().expect("versao"), "0.2.0");
    assert_eq!(daemon.paradas(), 1);
    assert_eq!(daemon.inicios(), 2);
}

#[test]
fn recusa_atualizacao_imediata_com_turno_ou_aprovacao_pendente() {
    let temp = DirTemporario::novo("ocupado");
    let eventos = vec![
        evento(1, "t1", CorpoEvento::TurnoIniciado),
        evento(
            2,
            "t1",
            CorpoEvento::AprovacaoPendente {
                aprovacao: AprovacaoId("ap-1".to_owned()),
                ferramenta: "Bash".to_owned(),
                entrada: serde_json::json!({"command": "ls"}),
            },
        ),
    ];
    let (caminhos, daemon) = preparar_instalacao_inicial(temp.path(), "DAEMON_V1", eventos);
    let releases = temp.path().join("releases");
    construir_pacote_release(&releases, "v0.2.0", "DAEMON_V2", "UI_V2", "CLI_V2");
    escrever_releases_json(&releases, &[("v0.2.0", false, false)]);

    let at = construir_atualizador(caminhos.clone(), &releases, Arc::clone(&daemon));
    let err = at
        .atualizar(PoliticaExecucao::Agora, &mut |_| {})
        .expect_err("deve recusar enquanto há Turno/aprovação");

    match err {
        ErroAtualizacao::DaemonOcupado(ativ) => {
            assert_eq!(ativ.turnos_em_andamento, vec!["t1"]);
            assert_eq!(ativ.aprovacoes_pendentes, vec!["ap-1"]);
        }
        outro => panic!("erro inesperado: {outro:?}"),
    }
    assert_eq!(daemon.paradas(), 0);
    assert!(
        fs::read_to_string(caminhos.bin_daemon())
            .expect("d")
            .contains("DAEMON_V1")
    );
}

#[test]
fn atualizar_quando_terminar_espera_aprovacao_e_turno_e_aplica_automaticamente() {
    let temp = DirTemporario::novo("quando-terminar");
    let eventos = vec![
        evento(1, "t1", CorpoEvento::TurnoIniciado),
        evento(
            2,
            "t1",
            CorpoEvento::AprovacaoPendente {
                aprovacao: AprovacaoId("ap-9".to_owned()),
                ferramenta: "Write".to_owned(),
                entrada: serde_json::json!({}),
            },
        ),
    ];
    let (caminhos, daemon) = preparar_instalacao_inicial(temp.path(), "DAEMON_V1", eventos);
    let releases = temp.path().join("releases");
    construir_pacote_release(&releases, "v0.2.0", "DAEMON_V2", "UI_V2", "CLI_V2");
    escrever_releases_json(&releases, &[("v0.2.0", false, false)]);

    let at = construir_atualizador(caminhos.clone(), &releases, Arc::clone(&daemon));
    let agendada = at
        .atualizar(PoliticaExecucao::QuandoTerminar, &mut |_| {})
        .expect("agenda quando ocupado");
    assert!(matches!(agendada, ResultadoAtualizacao::Agendada { .. }));
    assert!(caminhos.arquivo_pendente().exists());
    assert!(
        fs::read_to_string(caminhos.bin_daemon())
            .expect("d")
            .contains("DAEMON_V1")
    );

    // Em segundo plano, usuário decide aprovação e o Turno termina.
    let daemon_bg = Arc::clone(&daemon);
    let produtor = thread::spawn(move || {
        thread::sleep(Duration::from_millis(120));
        daemon_bg.adicionar_evento(
            "t1",
            CorpoEvento::AprovacaoDecidida {
                aprovacao: AprovacaoId("ap-9".to_owned()),
                comando: ComandoId("cmd-1".to_owned()),
                decisao: Decisao::Aprovar,
            },
        );
        thread::sleep(Duration::from_millis(80));
        daemon_bg.adicionar_evento("t1", CorpoEvento::TurnoConcluido);
    });

    let cancelar = AtomicBool::new(false);
    let desfecho = at
        .aguardar_e_aplicar_pendente(&cancelar, Some(Duration::from_secs(5)), &mut |_| {})
        .expect("aplica assim que ocioso");
    produtor.join().expect("thread produtora");

    assert!(matches!(
        desfecho,
        ResultadoAtualizacao::Aplicada { versao_nova, .. } if versao_nova == "0.2.0"
    ));
    assert!(
        fs::read_to_string(caminhos.bin_daemon())
            .expect("d")
            .contains("DAEMON_V2")
    );
    assert!(
        fs::read_to_string(caminhos.bin_ui())
            .expect("u")
            .contains("UI_V2")
    );
    assert!(!caminhos.arquivo_pendente().exists());
}

#[test]
fn rollback_automatico_restaura_binarios_e_sqlite_apos_migracao_falha() {
    let temp = DirTemporario::novo("rollback");
    let eventos = vec![
        evento(1, "t1", CorpoEvento::TurnoIniciado),
        evento(2, "t1", CorpoEvento::TurnoConcluido),
    ];
    let (caminhos, daemon) = preparar_instalacao_inicial(temp.path(), "DAEMON_V1", eventos);
    let releases = temp.path().join("releases");
    // O daemon simulado reconhece MIGRA_SQLITE_E_QUEBRA: migra para esquema 2,
    // apaga a tabela de eventos e responde versão 99 no protocolo.
    construir_pacote_release(
        &releases,
        "v0.2.0",
        "DAEMON_V2_MIGRA_SQLITE_E_QUEBRA",
        "UI_V2_QUEBRADA",
        "CLI_V2_QUEBRADA",
    );
    escrever_releases_json(&releases, &[("v0.2.0", false, false)]);

    let at = construir_atualizador(caminhos.clone(), &releases, Arc::clone(&daemon));
    let err = at
        .atualizar(PoliticaExecucao::Agora, &mut |_| {})
        .expect_err("falha pós-migração deve disparar rollback");

    match err {
        ErroAtualizacao::Revertida {
            rollback_ok,
            detalhe_rollback,
            ..
        } => {
            assert!(rollback_ok, "detalhe: {detalhe_rollback:?}");
        }
        outro => panic!("esperava Revertida, veio {outro:?}"),
    }

    // Todos os arquivos e metadados voltaram para v0.1.0.
    assert!(
        fs::read_to_string(caminhos.bin_daemon())
            .expect("d")
            .contains("DAEMON_V1")
    );
    assert!(
        fs::read_to_string(caminhos.bin_ui())
            .expect("u")
            .contains("ui-DAEMON_V1")
    );
    assert!(
        fs::read_to_string(caminhos.bin_cli())
            .expect("c")
            .contains("cli-DAEMON_V1")
    );
    assert_eq!(at.versao_atual().expect("v"), "0.1.0");
    assert!(!caminhos.arquivo_transacao().exists());

    // O SQLite voltou ao esquema 1 com os 2 eventos intactos.
    let conn = Connection::open(caminhos.banco_diario()).expect("abre db");
    let uv: i64 = conn
        .pragma_query_value(None, "user_version", |r| r.get(0))
        .expect("uv");
    let total: i64 = conn
        .query_row("SELECT COUNT(*) FROM eventos", [], |r| r.get(0))
        .expect("count");
    assert_eq!(uv, 1);
    assert_eq!(total, 2);

    // Daemon anterior voltou ativo e respondendo protocolo v1.
    let resumo = SondaSocketUnix::new(caminhos.socket_daemon())
        .verificar_comunicacao(Duration::from_secs(2))
        .expect("comunicação restaurada");
    assert_eq!(resumo.ultima_sequencia, 2);
}

#[test]
fn rejeita_checksum_adulterado_e_trava_concorrente() {
    let temp = DirTemporario::novo("sha-lock");
    let (caminhos, daemon) = preparar_instalacao_inicial(temp.path(), "DAEMON_V1", vec![]);
    let releases = temp.path().join("releases");
    let (_tgz, sha_path, _) =
        construir_pacote_release(&releases, "v0.2.0", "DAEMON_V2", "UI_V2", "CLI_V2");
    escrever_releases_json(&releases, &[("v0.2.0", false, false)]);

    // Adultera o .sha256 mantendo formato válido.
    fs::write(
        &sha_path,
        format!("{}  agi-v0.2.0-linux-x86_64.tar.gz\n", "f".repeat(64)),
    )
    .expect("corrompe sha");

    let at = construir_atualizador(caminhos.clone(), &releases, Arc::clone(&daemon));
    let err = at
        .atualizar(PoliticaExecucao::Agora, &mut |_| {})
        .expect_err("sha inválido");
    assert!(matches!(err, ErroAtualizacao::ChecksumInvalido(_)));
    assert_eq!(daemon.paradas(), 0);

    // Testa trava exclusiva de atualização em andamento.
    fs::create_dir_all(caminhos.dir_atualizacao()).expect("dir at");
    let trava = fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .open(caminhos.lock_atualizacao())
        .expect("abre lock");
    trava.lock().expect("pega lock");
    let err_lock = at
        .atualizar(PoliticaExecucao::Agora, &mut |_| {})
        .expect_err("deve acusar concorrência");
    assert!(matches!(err_lock, ErroAtualizacao::AtualizacaoEmAndamento));
}

#[test]
fn controlador_ui_troca_canal_aguarda_turno_e_sinaliza_reinicio() {
    let temp = DirTemporario::novo("gui-ctrl");
    let eventos = vec![evento(1, "t1", CorpoEvento::TurnoIniciado)];
    let (caminhos, daemon) = preparar_instalacao_inicial(temp.path(), "DAEMON_V1", eventos);
    let releases = temp.path().join("releases");
    construir_pacote_release(&releases, "v0.2.0", "DAEMON_V2", "UI_V2", "CLI_V2");
    construir_pacote_release(&releases, "v0.3.0-alfa.1", "DAEMON_A1", "UI_A1", "CLI_A1");
    escrever_releases_json(
        &releases,
        &[("v0.2.0", false, false), ("v0.3.0-alfa.1", true, false)],
    );

    let notifs = Arc::new(AtomicU64::new(0));
    let notifs_cb = Arc::clone(&notifs);
    let caminhos_cb = caminhos.clone();
    let releases_cb = releases.clone();
    let daemon_cb = Arc::clone(&daemon);

    let ctrl = ControladorAtualizacaoUi::new(move || {
        Ok(construir_atualizador(
            caminhos_cb.clone(),
            &releases_cb,
            Arc::clone(&daemon_cb),
        ))
    })
    .expect("cria controlador")
    .com_callback_mudanca(Arc::new(move || {
        notifs_cb.fetch_add(1, Ordering::Relaxed);
    }))
    .com_timeout_espera(LIMITE_ESPERA);

    ctrl.solicitar_troca_canal(Canal::Alfa)
        .expect("troca canal");
    esperar_ate(LIMITE_ESPERA, || {
        let e = ctrl.estado();
        matches!(e.fase, FaseUiAtualizacao::Ocioso) && e.situacao.is_some()
    });

    let est = ctrl.estado();
    assert_eq!(est.canal, Canal::Alfa);
    match est.situacao.expect("situação") {
        SituacaoAtualizacao::Disponivel { release, .. } => {
            assert_eq!(release.tag, "v0.3.0-alfa.1");
        }
        outro @ SituacaoAtualizacao::Atualizada { .. } => panic!("esperava alfa: {outro:?}"),
    }

    // "Atualizar e reiniciar" agora deve falhar porque há Turno ativo.
    ctrl.solicitar_atualizar_e_reiniciar().expect("dispara");
    esperar_ate(LIMITE_ESPERA, || {
        matches!(ctrl.estado().fase, FaseUiAtualizacao::Erro { .. })
    });

    // "Atualizar quando terminar" entra em espera e conclui quando o Turno termina.
    ctrl.solicitar_atualizar_quando_terminar()
        .expect("agenda espera");
    esperar_ate(LIMITE_ESPERA, || {
        matches!(
            ctrl.estado().fase,
            FaseUiAtualizacao::AguardandoDaemonOcioso { .. }
        )
    });

    daemon.adicionar_evento("t1", CorpoEvento::TurnoConcluido);

    esperar_ate(LIMITE_ESPERA, || {
        matches!(
            ctrl.estado().fase,
            FaseUiAtualizacao::ProntaParaReiniciarUi { .. }
        )
    });

    let final_est = ctrl.estado();
    assert!(final_est.reiniciar_ui_pendente);
    assert_eq!(final_est.versao_atual, "0.3.0-alfa.1");
    assert!(notifs.load(Ordering::Relaxed) >= 4);
}

#[test]
fn fonte_github_curl_baixa_via_servidor_http_loopback() {
    let temp = DirTemporario::novo("http");
    let dist = temp.path().join("dist");
    let (tgz, sha, _) = construir_pacote_release(&dist, "v0.2.0", "DAEMON_V2", "UI_V2", "CLI_V2");

    let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
    let porta = listener.local_addr().expect("addr").port();
    let base_url = format!("http://127.0.0.1:{porta}");
    let tgz_nome = tgz.file_name().expect("nome").to_string_lossy().to_string();
    let sha_nome = sha.file_name().expect("sha").to_string_lossy().to_string();

    let rel_json = serde_json::to_vec(&vec![ReleaseBruto {
        tag_name: "v0.2.0".to_owned(),
        name: Some("v0.2.0".to_owned()),
        draft: false,
        prerelease: false,
        body: None,
        published_at: None,
        assets: vec![
            agi_atualizacao::tipos::AtivoRelease {
                name: tgz_nome.clone(),
                browser_download_url: format!("{base_url}/{tgz_nome}"),
            },
            agi_atualizacao::tipos::AtivoRelease {
                name: sha_nome.clone(),
                browser_download_url: format!("{base_url}/{sha_nome}"),
            },
        ],
    }])
    .expect("json");
    let tgz_bytes = fs::read(&tgz).expect("tgz");
    let sha_bytes = fs::read(&sha).expect("sha");

    let parar = Arc::new(AtomicBool::new(false));
    let parar_srv = Arc::clone(&parar);
    listener.set_nonblocking(true).expect("nonblocking");
    let srv = thread::spawn(move || {
        while !parar_srv.load(Ordering::Relaxed) {
            match listener.accept() {
                Ok((mut conn, _)) => {
                    let mut req = [0u8; 2048];
                    let n = conn.read(&mut req).unwrap_or(0);
                    let linha = String::from_utf8_lossy(&req[..n]);
                    let caminho = linha
                        .lines()
                        .next()
                        .and_then(|l| l.split_whitespace().nth(1))
                        .unwrap_or("/");
                    let (status, corpo): (&str, &[u8]) = if caminho == "/releases.json" {
                        ("200 OK", &rel_json)
                    } else if caminho.ends_with(".tar.gz.sha256") {
                        ("200 OK", &sha_bytes)
                    } else if caminho.ends_with(".tar.gz") {
                        ("200 OK", &tgz_bytes)
                    } else {
                        ("404 Not Found", b"not found")
                    };
                    let resp = format!(
                        "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        corpo.len()
                    );
                    let _ = conn.write_all(resp.as_bytes());
                    let _ = conn.write_all(corpo);
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    thread::sleep(Duration::from_millis(10));
                }
                Err(_) => break,
            }
        }
    });

    let (caminhos, daemon) = preparar_instalacao_inicial(temp.path(), "DAEMON_V1", Vec::new());
    let fonte = FonteGitHubCurl::new("IgorGuariroba/agi", Some(base_url)).expect("fonte loopback");
    assert!(
        PoliticaUrl::padrao()
            .validar(&format!("http://127.0.0.1:{porta}/releases.json"))
            .is_err()
    );

    let at = Atualizador::com_dependencias(
        caminhos.clone(),
        Box::new(fonte),
        Box::new(ServicoCompartilhado(Arc::clone(&daemon))),
        Box::new(SondaSocketUnix::new(caminhos.socket_daemon())),
        Box::new(ValidadorExecutavel),
    )
    .com_timeout_comunicacao(Duration::from_secs(3));

    let res = at
        .atualizar(PoliticaExecucao::Agora, &mut |_| {})
        .expect("atualiza via http loopback");
    assert!(matches!(
        res,
        ResultadoAtualizacao::Aplicada { versao_nova, .. } if versao_nova == "0.2.0"
    ));

    parar.store(true, Ordering::Relaxed);
    let _ = srv.join();
}

/// Folga para disco lento na CI: cada etapa faz vários `fsync`. Só é gasta por
/// inteiro quando o teste falha.
const LIMITE_ESPERA: Duration = Duration::from_secs(30);

fn esperar_ate(limite: Duration, mut cond: impl FnMut() -> bool) {
    let inicio = Instant::now();
    while inicio.elapsed() < limite {
        if cond() {
            return;
        }
        thread::sleep(Duration::from_millis(20));
    }
    assert!(cond(), "condição não satisfeita em {limite:?}");
}

#[test]
fn cancelar_espera_grafica_preserva_instalacao_e_limpa_agendamento() {
    let temp = DirTemporario::novo("cancelar-gui");
    let (caminhos, daemon) = preparar_instalacao_inicial(
        temp.path(),
        "DAEMON_V1",
        vec![evento(1, "t1", CorpoEvento::TurnoIniciado)],
    );
    let releases = temp.path().join("releases");
    construir_pacote_release(&releases, "v0.2.0", "DAEMON_V2", "UI_V2", "CLI_V2");
    escrever_releases_json(&releases, &[("v0.2.0", false, false)]);
    let base = caminhos.clone();
    let servidor = daemon.clone();
    let ctrl = ControladorAtualizacaoUi::new(move || {
        Ok(construir_atualizador(
            base.clone(),
            &releases,
            servidor.clone(),
        ))
    })
    .expect("controlador");
    ctrl.solicitar_atualizar_quando_terminar().expect("agenda");
    esperar_ate(LIMITE_ESPERA, || ctrl.estado().pendente.is_some());
    assert!(ctrl.cancelar_agendamento().expect("cancela"));
    daemon.adicionar_evento("t1", CorpoEvento::TurnoConcluido);
    esperar_ate(LIMITE_ESPERA, || ctrl.solicitar_verificacao().is_ok());
    esperar_ate(LIMITE_ESPERA, || ctrl.estado().ultima_verificacao.is_some());
    let estado = ctrl.estado();
    assert!(matches!(estado.fase, FaseUiAtualizacao::Ocioso));
    assert!(estado.pendente.is_none());
    assert!(!estado.reiniciar_ui_pendente);
    assert!(!caminhos.arquivo_pendente().exists());
    assert!(
        std::fs::read_to_string(caminhos.bin_daemon())
            .expect("binário inicial")
            .contains("DAEMON_V1")
    );
}
