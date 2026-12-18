//! E2E: binário `agi-daemon` real (`CARGO_BIN_EXE_agi-daemon`), socket Unix,
//! SQLite em disco e CLI `claude` simulado no `PATH`.
#![expect(
    clippy::expect_used,
    clippy::panic,
    reason = "auxiliares de teste fora de #[test]; falhar com mensagem é o desejado"
)]

mod comum;

use std::ffi::OsString;
use std::fs::OpenOptions;
use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use agi_daemon::diario::{Diario, ProvedorId, SessaoCliId};
use agi_protocolo::{
    AprovacaoId, Comando, ComandoId, CorpoEvento, Decisao, Evento, Sequencia, ThreadId, codificar,
    decodificar,
};
use comum::DirTemp;
use serde_json::Value;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader, Lines};
use tokio::net::UnixStream;
use tokio::net::unix::{OwnedReadHalf, OwnedWriteHalf};
use tokio::process::{Child, Command};

const PRAZO: Duration = Duration::from_secs(5);

const PYTHON_COMUM: &str = r#"
import json, os, select, signal, sys, time

signal.alarm(25)
_buf = bytearray()

def ler_linha_bloqueante():
    while True:
        pos = _buf.find(b"\n")
        if pos != -1:
            linha = bytes(_buf[:pos]).decode("utf-8")
            del _buf[:pos + 1]
            return linha
        pedaco = os.read(0, 4096)
        if not pedaco:
            if _buf:
                linha = bytes(_buf).decode("utf-8")
                _buf.clear()
                return linha
            return None
        _buf.extend(pedaco)

def drenar_linhas_prontas(espera):
    linhas = []
    while True:
        pos = _buf.find(b"\n")
        if pos != -1:
            linhas.append(bytes(_buf[:pos]).decode("utf-8"))
            del _buf[:pos + 1]
            continue
        prontos, _, _ = select.select([0], [], [], espera)
        if not prontos:
            return linhas
        pedaco = os.read(0, 4096)
        if not pedaco:
            if _buf:
                linhas.append(bytes(_buf).decode("utf-8"))
                _buf.clear()
            return linhas
        _buf.extend(pedaco)
        espera = 0

def emit(obj):
    print(json.dumps(obj), flush=True)

def marcar(caminho):
    tmp = f"{caminho}.tmp"
    with open(tmp, "w", encoding="utf-8") as f:
        f.write("ok\n")
        f.flush()
        os.fsync(f.fileno())
    os.replace(tmp, caminho)

def ler_handshake():
    init = json.loads(ler_linha_bloqueante())
    assert init["type"] == "control_request", init
    assert init["request"]["subtype"] == "initialize", init
    user = json.loads(ler_linha_bloqueante())
    assert user["type"] == "user", user
    return init, user
"#;

/// Ambiente isolado em diretório temporário para subir o binário `agi-daemon`
/// sem interferir no estado do usuário nem usar contas reais.
struct AmbienteE2e {
    _dir: DirTemp,
    runtime: PathBuf,
    estado: PathBuf,
    home: PathBuf,
    projeto: PathBuf,
    cwd: PathBuf,
    bin: PathBuf,
    socket: PathBuf,
    banco: PathBuf,
    stderr: PathBuf,
    stdout: PathBuf,
}

impl AmbienteE2e {
    fn novo(script_claude: &str) -> Self {
        let dir = DirTemp::novo();
        let runtime = dir.caminho("r");
        let estado = dir.caminho("s");
        let home = dir.caminho("h");
        let projeto = dir.caminho("p");
        let cwd = dir.caminho("w");
        let bin = dir.caminho("b");
        for sub in [&runtime, &estado, &home, &projeto, &cwd, &bin] {
            std::fs::create_dir(sub).expect("cria subdiretório temporário");
        }
        std::fs::set_permissions(&runtime, std::fs::Permissions::from_mode(0o700))
            .expect("define permissão privada em XDG_RUNTIME_DIR");

        let claude = bin.join("claude");
        let conteudo = format!("#!/usr/bin/env python3\n{PYTHON_COMUM}\n{script_claude}");
        let mut arq = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&claude)
            .expect("cria claude simulado");
        arq.write_all(conteudo.as_bytes())
            .expect("grava claude simulado");
        arq.sync_all().expect("sincroniza claude simulado");
        drop(arq);
        std::fs::set_permissions(&claude, std::fs::Permissions::from_mode(0o700))
            .expect("marca claude simulado como executável");

        Self {
            socket: runtime.join("agi").join("daemon.sock"),
            banco: estado.join("agi").join("diario.sqlite3"),
            stderr: dir.caminho("daemon.stderr"),
            stdout: dir.caminho("daemon.stdout"),
            _dir: dir,
            runtime,
            estado,
            home,
            projeto,
            cwd,
            bin,
        }
    }

    /// Põe outro executável Python simulado no `PATH` do daemon.
    fn instalar_no_path(&self, nome: &str, corpo_python: &str) {
        let caminho = self.bin.join(nome);
        std::fs::write(&caminho, format!("#!/usr/bin/env python3\n{corpo_python}"))
            .expect("grava executável simulado");
        std::fs::set_permissions(&caminho, std::fs::Permissions::from_mode(0o700))
            .expect("marca executável simulado");
    }

    fn projeto(&self) -> &Path {
        &self.projeto
    }

    fn cwd(&self) -> &Path {
        &self.cwd
    }

    fn path_filho(&self) -> OsString {
        let mut entradas = vec![self.bin.clone()];
        if let Some(atual) = std::env::var_os("PATH") {
            entradas.extend(std::env::split_paths(&atual));
        }
        std::env::join_paths(entradas).expect("monta PATH com claude simulado")
    }

    async fn subir_daemon(&self) -> DaemonAtivo {
        let stdout = std::fs::File::create(&self.stdout).expect("cria arquivo stdout");
        let stderr = std::fs::File::create(&self.stderr).expect("cria arquivo stderr");
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_agi-daemon"));
        cmd.current_dir(&self.cwd)
            .env("XDG_RUNTIME_DIR", &self.runtime)
            .env("XDG_STATE_HOME", &self.estado)
            .env("HOME", &self.home)
            .env("AGI_PROJETO", &self.projeto)
            .env("PATH", self.path_filho())
            .env_remove("ANTHROPIC_API_KEY")
            .env_remove("CLAUDE_CODE_OAUTH_TOKEN")
            .stdin(Stdio::null())
            .stdout(Stdio::from(stdout))
            .stderr(Stdio::from(stderr))
            .kill_on_drop(true);

        let mut filho = cmd.spawn().expect("lança binário agi-daemon");
        let inicio = tokio::time::Instant::now();
        loop {
            if let Some(status) = filho.try_wait().expect("consulta estado do daemon") {
                let log = std::fs::read_to_string(&self.stderr).unwrap_or_default();
                panic!("agi-daemon encerrou cedo ({status}):\n{log}");
            }
            if let Ok(stream) = UnixStream::connect(&self.socket).await {
                drop(stream);
                break;
            }
            assert!(
                inicio.elapsed() < PRAZO,
                "agi-daemon não abriu o socket {} em {PRAZO:?}:\n{}",
                self.socket.display(),
                std::fs::read_to_string(&self.stderr).unwrap_or_default()
            );
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        assert!(
            self.banco.exists(),
            "arquivo SQLite do diário não foi criado em {}",
            self.banco.display()
        );
        DaemonAtivo {
            filho,
            socket: self.socket.clone(),
            stderr: self.stderr.clone(),
        }
    }

    fn ler_eventos_sqlite(&self) -> Vec<Evento> {
        let diario = Diario::abrir(&self.banco).expect("abre SQLite após encerrar daemon");
        diario.desde(Sequencia(0)).expect("lê eventos do SQLite")
    }

    fn ler_sessao_sqlite(&self, thread: &str) -> Option<SessaoCliId> {
        let diario = Diario::abrir(&self.banco).expect("abre SQLite após encerrar daemon");
        diario
            .sessao_cli(&ThreadId(thread.into()), &ProvedorId("claude".into()))
            .expect("consulta sessão do CLI no SQLite")
    }
}

struct DaemonAtivo {
    filho: Child,
    socket: PathBuf,
    stderr: PathBuf,
}

impl Drop for DaemonAtivo {
    fn drop(&mut self) {
        let _ = self.filho.start_kill();
    }
}

impl DaemonAtivo {
    async fn conectar(&self) -> Cliente {
        let stream = tokio::time::timeout(PRAZO, UnixStream::connect(&self.socket))
            .await
            .expect("prazo ao conectar no socket do daemon")
            .expect("conexão Unix com daemon");
        let (leitura, escrita) = stream.into_split();
        Cliente {
            linhas: BufReader::new(leitura).lines(),
            escrita,
        }
    }

    /// Queda abrupta: `SIGKILL`, sem chance de o daemon persistir nada.
    async fn derrubar(mut self) {
        self.filho.kill().await.expect("SIGKILL no agi-daemon");
    }

    async fn encerrar(mut self) {
        if let Some(pid) = self.filho.id() {
            let status_kill = tokio::time::timeout(
                Duration::from_secs(2),
                Command::new("kill")
                    .args(["-TERM", &pid.to_string()])
                    .status(),
            )
            .await
            .expect("prazo ao enviar SIGTERM")
            .expect("executa kill -TERM");
            assert!(status_kill.success(), "kill -TERM falhou: {status_kill}");
        }
        let status = if let Ok(res) = tokio::time::timeout(PRAZO, self.filho.wait()).await {
            res.expect("aguarda término do agi-daemon")
        } else {
            let _ = self.filho.kill().await;
            let _ = self.filho.wait().await;
            let log = std::fs::read_to_string(&self.stderr).unwrap_or_default();
            panic!("agi-daemon não encerrou após SIGTERM dentro de {PRAZO:?}:\n{log}");
        };
        let log = std::fs::read_to_string(&self.stderr).unwrap_or_default();
        assert!(
            status.success(),
            "agi-daemon terminou com erro ({status}):\n{log}"
        );
        assert!(
            !self.socket.exists(),
            "socket {} permaneceu no disco após encerramento limpo",
            self.socket.display()
        );
    }
}

struct Cliente {
    linhas: Lines<BufReader<OwnedReadHalf>>,
    escrita: OwnedWriteHalf,
}

impl Cliente {
    async fn enviar(&mut self, cmd: &Comando) {
        let linha = codificar(cmd).expect("codifica comando");
        tokio::time::timeout(PRAZO, async {
            self.escrita.write_all(linha.as_bytes()).await?;
            self.escrita.flush().await
        })
        .await
        .expect("prazo ao enviar comando")
        .expect("escrita no socket");
    }

    async fn assinar(&mut self, desde: u64) {
        self.enviar(&Comando::Assinar {
            desde: Sequencia(desde),
        })
        .await;
    }

    async fn receber(&mut self) -> Evento {
        let linha = tokio::time::timeout(PRAZO, self.linhas.next_line())
            .await
            .expect("evento não chegou no prazo")
            .expect("leitura do socket")
            .expect("daemon fechou o socket antes do evento esperado");
        decodificar(&linha).expect("evento JSON válido")
    }

    async fn fechar_e_drenar(mut self) -> Vec<Evento> {
        tokio::time::timeout(PRAZO, self.escrita.shutdown())
            .await
            .expect("prazo ao fechar escrita do cliente")
            .expect("shutdown de escrita");
        let mut restantes = Vec::new();
        while let Some(linha) = tokio::time::timeout(PRAZO, self.linhas.next_line())
            .await
            .expect("prazo esperando EOF após shutdown")
            .expect("leitura durante drenagem")
        {
            restantes.push(decodificar(&linha).expect("evento válido durante drenagem"));
        }
        restantes
    }

    async fn fechar_sem_sobras(self) {
        assert_eq!(self.fechar_e_drenar().await, [] as [Evento; 0]);
    }
}

async fn esperar_arquivo(caminho: &Path) {
    let inicio = tokio::time::Instant::now();
    while !caminho.exists() {
        assert!(
            inicio.elapsed() < PRAZO,
            "arquivo sinalizador {} não apareceu em {PRAZO:?}",
            caminho.display()
        );
        tokio::time::sleep(Duration::from_millis(15)).await;
    }
}

fn marcar_arquivo(caminho: &Path) {
    let mut tmp = caminho.as_os_str().to_os_string();
    tmp.push(".tmp");
    let mut arq = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .open(&tmp)
        .expect("cria sinalizador temporário");
    arq.write_all(b"ok\n").expect("grava sinalizador");
    arq.sync_all().expect("sincroniza sinalizador");
    drop(arq);
    std::fs::rename(&tmp, caminho).expect("publica sinalizador atomicamente");
}

fn ler_linhas_json(caminho: &Path) -> Vec<Value> {
    let conteudo = std::fs::read_to_string(caminho).expect("lê arquivo JSONL");
    conteudo
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| serde_json::from_str(l).expect("linha JSON válida"))
        .collect()
}

fn script_aprovacao_com_trava(
    respostas: &Path,
    decisao_recebida: &Path,
    liberar_fim: &Path,
    req_id: &str,
    arquivo: &str,
    conteudo: &str,
) -> String {
    format!(
        r#"
ler_handshake()
emit({{"type": "system", "subtype": "init", "session_id": "ses-apr-e2e"}})
emit({{
    "type": "control_request",
    "request_id": {req_id:?},
    "request": {{
        "subtype": "can_use_tool",
        "tool_name": "Write",
        "input": {{"file_path": {arquivo:?}, "content": {conteudo:?}}}
    }}
}})

primeira = ler_linha_bloqueante()
assert primeira is not None
recebidas = [json.loads(primeira)]
marcar({decisao_recebida:?})

while not os.path.exists({liberar_fim:?}):
    for extra in drenar_linhas_prontas(0.02):
        recebidas.append(json.loads(extra))
for extra in drenar_linhas_prontas(0.0):
    recebidas.append(json.loads(extra))

with open({respostas:?}, "w", encoding="utf-8") as f:
    for item in recebidas:
        f.write(json.dumps(item) + "\n")
    f.flush()
    os.fsync(f.fileno())

decisao = recebidas[0]["response"]["response"]
if decisao["behavior"] == "allow":
    inp = decisao["updatedInput"]
    with open(inp["file_path"], "w", encoding="utf-8") as f:
        f.write(inp["content"])
    emit({{"type": "assistant", "message": {{"content": [{{"type": "text", "text": "efeito aplicado"}}]}}}})
else:
    emit({{"type": "assistant", "message": {{"content": [{{"type": "text", "text": "efeito recusado"}}]}}}})
emit({{"type": "result", "subtype": "success", "is_error": False, "session_id": "ses-apr-e2e"}})
"#,
        req_id = req_id,
        arquivo = arquivo,
        conteudo = conteudo,
        decisao_recebida = decisao_recebida.to_string_lossy(),
        liberar_fim = liberar_fim.to_string_lossy(),
        respostas = respostas.to_string_lossy(),
    )
}

fn texto_parcial(ev: &Evento) -> &str {
    match &ev.corpo {
        CorpoEvento::TextoParcial { texto } => texto,
        outro => panic!("esperava TextoParcial, veio {outro:?}"),
    }
}

fn extrair_aprovacao(ev: Evento) -> AprovacaoId {
    match ev.corpo {
        CorpoEvento::AprovacaoPendente { aprovacao, .. } => aprovacao,
        outro => panic!("esperava AprovacaoPendente, veio {outro:?}"),
    }
}

#[tokio::test]
async fn reconexao_durante_streaming_reconstroi_texto_sem_perda_nem_duplicata() {
    let dir_sinais = DirTemp::novo();
    let liberar_meio = dir_sinais.caminho("liberar_meio");
    let meio_emitido = dir_sinais.caminho("meio_emitido");
    let liberar_fim = dir_sinais.caminho("liberar_fim");
    let script = format!(
        r#"
ler_handshake()
emit({{"type": "system", "subtype": "init", "session_id": "ses-stream-1"}})
emit({{"type": "stream_event", "session_id": "ses-stream-1", "event": {{"type": "message_start"}}}})
for trecho in ["parte-1 ", "parte-2 "]:
    emit({{"type": "stream_event", "event": {{"type": "content_block_delta", "delta": {{"type": "text_delta", "text": trecho}}}}}})

while not os.path.exists({liberar_meio:?}):
    time.sleep(0.015)

for trecho in ["durante-queda-3 ", "durante-queda-4 "]:
    emit({{"type": "stream_event", "event": {{"type": "content_block_delta", "delta": {{"type": "text_delta", "text": trecho}}}}}})
marcar({meio_emitido:?})

while not os.path.exists({liberar_fim:?}):
    time.sleep(0.015)

for trecho in ["ao-vivo-5 ", "ao-vivo-6"]:
    emit({{"type": "stream_event", "event": {{"type": "content_block_delta", "delta": {{"type": "text_delta", "text": trecho}}}}}})
emit({{"type": "assistant", "session_id": "ses-stream-1", "message": {{"content": [{{"type": "text", "text": "parte-1 parte-2 durante-queda-3 durante-queda-4 ao-vivo-5 ao-vivo-6"}}]}}}})
emit({{"type": "result", "subtype": "success", "is_error": False, "session_id": "ses-stream-1", "usage": {{"input_tokens": 10, "output_tokens": 6}}}})
"#,
        liberar_meio = liberar_meio.to_string_lossy(),
        meio_emitido = meio_emitido.to_string_lossy(),
        liberar_fim = liberar_fim.to_string_lossy(),
    );

    let amb = AmbienteE2e::novo(&script);
    let daemon = amb.subir_daemon().await;
    let thread = ThreadId("t-stream".into());

    let mut ui1 = daemon.conectar().await;
    ui1.assinar(0).await;
    ui1.enviar(&Comando::EnviarPedido {
        comando: ComandoId("cmd-stream".into()),
        thread: thread.clone(),
        texto: "streaming".into(),
    })
    .await;

    let mut recebidos = vec![
        ui1.receber().await,
        ui1.receber().await,
        ui1.receber().await,
    ];
    assert_eq!(recebidos[0].seq, Sequencia(1));
    assert_eq!(recebidos[0].corpo, CorpoEvento::TurnoIniciado);
    assert_eq!(recebidos[1].seq, Sequencia(2));
    assert_eq!(texto_parcial(&recebidos[1]), "parte-1 ");
    assert_eq!(recebidos[2].seq, Sequencia(3));
    assert_eq!(texto_parcial(&recebidos[2]), "parte-2 ");
    ui1.fechar_sem_sobras().await;

    marcar_arquivo(&liberar_meio);
    esperar_arquivo(&meio_emitido).await;
    tokio::time::sleep(Duration::from_millis(50)).await;

    let mut ui2 = daemon.conectar().await;
    ui2.assinar(3).await;
    let ev4 = ui2.receber().await;
    let ev5 = ui2.receber().await;
    assert_eq!(ev4.seq, Sequencia(4));
    assert_eq!(texto_parcial(&ev4), "durante-queda-3 ");
    assert_eq!(ev5.seq, Sequencia(5));
    assert_eq!(texto_parcial(&ev5), "durante-queda-4 ");
    recebidos.extend([ev4, ev5]);

    marcar_arquivo(&liberar_fim);
    let ev6 = ui2.receber().await;
    let ev7 = ui2.receber().await;
    let ev8 = ui2.receber().await;
    assert_eq!(ev6.seq, Sequencia(6));
    assert_eq!(texto_parcial(&ev6), "ao-vivo-5 ");
    assert_eq!(ev7.seq, Sequencia(7));
    assert_eq!(texto_parcial(&ev7), "ao-vivo-6");
    conferir_uso(&ev8);
    let ev9 = ui2.receber().await;
    assert_eq!(ev9.seq, Sequencia(9));
    assert_eq!(ev9.corpo, CorpoEvento::TurnoConcluido);
    recebidos.extend([ev6, ev7, ev8, ev9]);
    ui2.fechar_sem_sobras().await;

    let texto_completo: String = recebidos[1..7].iter().map(texto_parcial).collect();
    assert_eq!(
        texto_completo,
        "parte-1 parte-2 durante-queda-3 durante-queda-4 ao-vivo-5 ao-vivo-6"
    );

    let mut ui3 = daemon.conectar().await;
    ui3.assinar(0).await;
    let mut replay = Vec::with_capacity(9);
    for _ in 0..9 {
        replay.push(ui3.receber().await);
    }
    ui3.fechar_sem_sobras().await;
    assert_eq!(replay, recebidos);

    daemon.encerrar().await;
    assert_eq!(amb.ler_eventos_sqlite(), recebidos);
    assert_eq!(
        amb.ler_sessao_sqlite("t-stream"),
        Some(SessaoCliId("ses-stream-1".into()))
    );
}

fn verificar_efeito_decisao(
    amb: &AmbienteE2e,
    respostas: &Path,
    req_id: &str,
    arquivo: &str,
    conteudo: &str,
    decisao_vencedora: &Decisao,
) {
    let reg = ler_linhas_json(respostas);
    assert_eq!(reg.len(), 1, "CLI não pode receber duas decisões: {reg:?}");
    assert_eq!(reg[0]["response"]["request_id"], req_id);
    let resp_cli = &reg[0]["response"]["response"];
    let alvo = amb.projeto().join(arquivo);
    match decisao_vencedora {
        Decisao::Responder(_) => panic!("esperava decisão de permissão"),
        Decisao::Aprovar => {
            assert_eq!(resp_cli["behavior"], "allow");
            assert_eq!(
                resp_cli["updatedInput"],
                serde_json::json!({"file_path": arquivo, "content": conteudo})
            );
            assert_eq!(
                std::fs::read_to_string(&alvo).expect("arquivo aprovado"),
                conteudo
            );
        }
        Decisao::Recusar => {
            assert_eq!(resp_cli["behavior"], "deny");
            assert!(resp_cli["message"].as_str().is_some_and(|m| !m.is_empty()));
            assert!(!alvo.exists());
        }
    }
    assert!(!amb.cwd().join(arquivo).exists());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn duas_conexoes_concorrentes_decidindo_mesma_aprovacao_registram_uma_unica_decisao() {
    let dir_sinais = DirTemp::novo();
    let respostas = dir_sinais.caminho("respostas.jsonl");
    let decisao_recebida = dir_sinais.caminho("decisao_recebida");
    let liberar_fim = dir_sinais.caminho("liberar_fim");
    let script = script_aprovacao_com_trava(
        &respostas,
        &decisao_recebida,
        &liberar_fim,
        "req-corrida-1",
        "aprovado.txt",
        "ganhou",
    );

    let amb = AmbienteE2e::novo(&script);
    let daemon = amb.subir_daemon().await;
    let mut ui_a = daemon.conectar().await;
    let mut ui_b = daemon.conectar().await;
    ui_a.assinar(0).await;
    ui_b.assinar(0).await;

    ui_a.enviar(&Comando::EnviarPedido {
        comando: ComandoId("cmd-pedido".into()),
        thread: ThreadId("t-corrida".into()),
        texto: "crie aprovado.txt".into(),
    })
    .await;

    assert_eq!(ui_a.receber().await.corpo, CorpoEvento::TurnoIniciado);
    assert_eq!(ui_b.receber().await.corpo, CorpoEvento::TurnoIniciado);
    let ev_pend_a = ui_a.receber().await;
    assert_eq!(ev_pend_a, ui_b.receber().await);
    let apr = extrair_aprovacao(ev_pend_a);

    let cmd_a = Comando::Decidir {
        comando: ComandoId("cmd-a".into()),
        aprovacao: apr.clone(),
        decisao: Decisao::Aprovar,
    };
    let cmd_b = Comando::Decidir {
        comando: ComandoId("cmd-b".into()),
        aprovacao: apr.clone(),
        decisao: Decisao::Recusar,
    };
    tokio::join!(ui_a.enviar(&cmd_a), ui_b.enviar(&cmd_b));

    let (ev_a, ev_b) = tokio::join!(ui_a.receber(), ui_b.receber());
    assert_eq!(ev_a, ev_b);
    assert_eq!(ev_a.seq, Sequencia(3));
    let decisao_vencedora = match &ev_a.corpo {
        CorpoEvento::AprovacaoDecidida {
            aprovacao,
            comando,
            decisao,
        } if aprovacao == &apr => match (comando.0.as_str(), decisao.clone()) {
            ("cmd-a", Decisao::Aprovar) => Decisao::Aprovar,
            ("cmd-b", Decisao::Recusar) => Decisao::Recusar,
            outro => panic!("decisão vencedora inesperada: {outro:?}"),
        },
        outro => panic!("esperava AprovacaoDecidida para {apr:?}, veio {outro:?}"),
    };

    ui_a.fechar_sem_sobras().await;
    ui_b.fechar_sem_sobras().await;
    esperar_arquivo(&decisao_recebida).await;

    let mut ui_final = daemon.conectar().await;
    ui_final.assinar(3).await;
    marcar_arquivo(&liberar_fim);

    assert_eq!(ui_final.receber().await.seq, Sequencia(4));
    let ev5 = ui_final.receber().await;
    assert_eq!(ev5.seq, Sequencia(5));
    assert_eq!(ev5.corpo, CorpoEvento::TurnoConcluido);
    ui_final.fechar_sem_sobras().await;

    daemon.encerrar().await;

    verificar_efeito_decisao(
        &amb,
        &respostas,
        "req-corrida-1",
        "aprovado.txt",
        "ganhou",
        &decisao_vencedora,
    );
    let eventos_db = amb.ler_eventos_sqlite();
    assert_eq!(eventos_db.len(), 5);
    assert_eq!(eventos_db[2], ev_a);
    assert_eq!(eventos_db[4], ev5);
}

#[tokio::test]
async fn aprovar_em_uma_conexao_cria_arquivo_e_segunda_conexao_recusando_depois_e_ignorada() {
    let dir_sinais = DirTemp::novo();
    let respostas = dir_sinais.caminho("respostas.jsonl");
    let decisao_recebida = dir_sinais.caminho("decisao_recebida");
    let liberar_fim = dir_sinais.caminho("liberar_fim");
    let script = script_aprovacao_com_trava(
        &respostas,
        &decisao_recebida,
        &liberar_fim,
        "req-aprovar-1",
        "criado_e2e.txt",
        "ok aprovado",
    );

    let amb = AmbienteE2e::novo(&script);
    let daemon = amb.subir_daemon().await;
    let mut ui_a = daemon.conectar().await;
    let mut ui_b = daemon.conectar().await;
    ui_a.assinar(0).await;
    ui_b.assinar(0).await;

    ui_a.enviar(&Comando::EnviarPedido {
        comando: ComandoId("cmd-pedido".into()),
        thread: ThreadId("t-aprovar".into()),
        texto: "crie criado_e2e.txt".into(),
    })
    .await;

    assert_eq!(ui_a.receber().await.corpo, CorpoEvento::TurnoIniciado);
    assert_eq!(ui_b.receber().await.corpo, CorpoEvento::TurnoIniciado);
    let apr = extrair_aprovacao(ui_a.receber().await);
    assert_eq!(extrair_aprovacao(ui_b.receber().await), apr);

    ui_a.enviar(&Comando::Decidir {
        comando: ComandoId("cmd-aprovar".into()),
        aprovacao: apr.clone(),
        decisao: Decisao::Aprovar,
    })
    .await;

    let dec_a = ui_a.receber().await;
    let dec_b = ui_b.receber().await;
    assert_eq!(dec_a, dec_b);
    assert_eq!(dec_a.seq, Sequencia(3));
    assert_eq!(
        dec_a.corpo,
        CorpoEvento::AprovacaoDecidida {
            aprovacao: apr.clone(),
            comando: ComandoId("cmd-aprovar".into()),
            decisao: Decisao::Aprovar,
        }
    );

    ui_b.enviar(&Comando::Decidir {
        comando: ComandoId("cmd-recusar-tardio".into()),
        aprovacao: apr,
        decisao: Decisao::Recusar,
    })
    .await;
    ui_b.fechar_sem_sobras().await;

    esperar_arquivo(&decisao_recebida).await;
    marcar_arquivo(&liberar_fim);

    let ev4 = ui_a.receber().await;
    let ev5 = ui_a.receber().await;
    assert_eq!(ev4.seq, Sequencia(4));
    assert_eq!(texto_parcial(&ev4), "efeito aplicado");
    assert_eq!(ev5.seq, Sequencia(5));
    assert_eq!(ev5.corpo, CorpoEvento::TurnoConcluido);
    ui_a.fechar_sem_sobras().await;

    daemon.encerrar().await;

    verificar_efeito_decisao(
        &amb,
        &respostas,
        "req-aprovar-1",
        "criado_e2e.txt",
        "ok aprovado",
        &Decisao::Aprovar,
    );
    let eventos_db = amb.ler_eventos_sqlite();
    assert_eq!(eventos_db.len(), 5);
    assert_eq!(eventos_db[2], dec_a);
}

#[tokio::test]
async fn recusa_sem_efeito_mantem_arquivo_ausente_e_encerra_turno() {
    let dir_sinais = DirTemp::novo();
    let respostas = dir_sinais.caminho("respostas.jsonl");
    let decisao_recebida = dir_sinais.caminho("decisao_recebida");
    let liberar_fim = dir_sinais.caminho("liberar_fim");
    let script_base = script_aprovacao_com_trava(
        &respostas,
        &decisao_recebida,
        &liberar_fim,
        "req-recusa-1",
        "segredo.txt",
        "proibido",
    );
    let script = r#"
ler_handshake()
emit({"type": "system", "subtype": "init", "session_id": "ses-recusa-e2e"})
emit({"type": "stream_event", "event": {"type": "message_start"}})
emit({"type": "stream_event", "event": {"type": "content_block_delta", "delta": {"type": "text_delta", "text": "Posso criar segredo.txt?"}}})
emit({"type": "assistant", "message": {"content": [{"type": "text", "text": "Posso criar segredo.txt?"}]}})
"#
    .to_string()
        + script_base
            .strip_prefix("\nler_handshake()")
            .expect("prefixo");

    let amb = AmbienteE2e::novo(&script);
    let daemon = amb.subir_daemon().await;
    let mut ui = daemon.conectar().await;
    ui.assinar(0).await;

    ui.enviar(&Comando::EnviarPedido {
        comando: ComandoId("cmd-recusa".into()),
        thread: ThreadId("t-recusa".into()),
        texto: "tente escrever segredo".into(),
    })
    .await;

    assert_eq!(ui.receber().await.corpo, CorpoEvento::TurnoIniciado);
    let ev2 = ui.receber().await;
    assert_eq!(ev2.seq, Sequencia(2));
    assert_eq!(texto_parcial(&ev2), "Posso criar segredo.txt?");
    let apr = extrair_aprovacao(ui.receber().await);

    ui.enviar(&Comando::Decidir {
        comando: ComandoId("cmd-recusar".into()),
        aprovacao: apr.clone(),
        decisao: Decisao::Recusar,
    })
    .await;
    let ev4 = ui.receber().await;
    assert_eq!(ev4.seq, Sequencia(4));
    assert_eq!(
        ev4.corpo,
        CorpoEvento::AprovacaoDecidida {
            aprovacao: apr.clone(),
            comando: ComandoId("cmd-recusar".into()),
            decisao: Decisao::Recusar,
        }
    );

    let mut ui_tardia = daemon.conectar().await;
    ui_tardia
        .enviar(&Comando::Decidir {
            comando: ComandoId("cmd-aprovar-tardio".into()),
            aprovacao: apr,
            decisao: Decisao::Aprovar,
        })
        .await;
    ui_tardia.fechar_sem_sobras().await;

    esperar_arquivo(&decisao_recebida).await;
    marcar_arquivo(&liberar_fim);

    let ev5 = ui.receber().await;
    let ev6 = ui.receber().await;
    assert_eq!(ev5.seq, Sequencia(5));
    assert_eq!(texto_parcial(&ev5), "efeito recusado");
    assert_eq!(ev6.seq, Sequencia(6));
    assert_eq!(ev6.corpo, CorpoEvento::TurnoConcluido);
    ui.fechar_sem_sobras().await;

    daemon.encerrar().await;

    verificar_efeito_decisao(
        &amb,
        &respostas,
        "req-recusa-1",
        "segredo.txt",
        "proibido",
        &Decisao::Recusar,
    );
    assert!(
        std::fs::read_dir(amb.projeto())
            .expect("lista projeto")
            .next()
            .is_none(),
        "recusa não pode produzir arquivos no projeto"
    );
    let eventos_db = amb.ler_eventos_sqlite();
    assert_eq!(eventos_db.len(), 6);
    assert_eq!(eventos_db[3], ev4);
}

fn script_interrupcao(chamadas: &Path, controle: &Path) -> String {
    format!(
        r#"
_, user = ler_handshake()
texto = user["message"]["content"]
with open({chamadas:?}, "a", encoding="utf-8") as f:
    f.write(json.dumps({{"argv": sys.argv[1:], "cwd": os.getcwd(), "texto": texto}}) + "\n")
    f.flush()
    os.fsync(f.fileno())

emit({{"type": "system", "subtype": "init", "session_id": "ses-int-e2e"}})
if texto == "primeiro turno":
    emit({{"type": "stream_event", "event": {{"type": "message_start"}}}})
    emit({{"type": "stream_event", "event": {{"type": "content_block_delta", "delta": {{"type": "text_delta", "text": "trabalhando..."}}}}}})
    emit({{
        "type": "control_request",
        "request_id": "req-int-e2e",
        "request": {{
            "subtype": "can_use_tool",
            "tool_name": "Write",
            "input": {{"file_path": "nao_pode_existir.txt", "content": "falha"}}
        }}
    }})
    linha = ler_linha_bloqueante()
    assert linha is not None
    msg = json.loads(linha)
    with open({controle:?}, "a", encoding="utf-8") as f:
        f.write(json.dumps(msg) + "\n")
        f.flush()
        os.fsync(f.fileno())
    if msg.get("type") == "control_request" and msg.get("request", {{}}).get("subtype") == "interrupt":
        emit({{"type": "control_cancel_request", "request_id": "req-int-e2e"}})
        emit({{"type": "result", "subtype": "error_during_execution", "is_error": True, "session_id": "ses-int-e2e"}})
    else:
        dec = msg.get("response", {{}}).get("response", {{}})
        if dec.get("behavior") == "allow":
            with open("nao_pode_existir.txt", "w", encoding="utf-8") as f:
                f.write("falha")
        emit({{"type": "result", "subtype": "success", "is_error": False, "session_id": "ses-int-e2e"}})
else:
    emit({{"type": "assistant", "session_id": "ses-int-e2e", "message": {{"content": [{{"type": "text", "text": "thread liberada"}}]}}}})
    emit({{"type": "result", "subtype": "success", "is_error": False, "session_id": "ses-int-e2e"}})
"#,
        chamadas = chamadas.to_string_lossy(),
        controle = controle.to_string_lossy(),
    )
}

fn verificar_chamadas_e_controle(amb: &AmbienteE2e, chamadas: &Path, controle: &Path) {
    let msgs_controle = ler_linhas_json(controle);
    assert_eq!(msgs_controle.len(), 1);
    assert_eq!(msgs_controle[0]["type"], "control_request");
    assert_eq!(msgs_controle[0]["request"]["subtype"], "interrupt");

    let reg_chamadas = ler_linhas_json(chamadas);
    assert_eq!(reg_chamadas.len(), 2);
    let proj_str = amb.projeto().to_string_lossy();
    assert_eq!(reg_chamadas[0]["cwd"].as_str(), Some(proj_str.as_ref()));
    assert_eq!(reg_chamadas[1]["cwd"].as_str(), Some(proj_str.as_ref()));
    let argv1: Vec<&str> = reg_chamadas[0]["argv"]
        .as_array()
        .expect("argv1")
        .iter()
        .map(|v| v.as_str().expect("str"))
        .collect();
    let argv2: Vec<&str> = reg_chamadas[1]["argv"]
        .as_array()
        .expect("argv2")
        .iter()
        .map(|v| v.as_str().expect("str"))
        .collect();
    assert!(!argv1.contains(&"--resume"), "{argv1:?}");
    assert!(
        argv2
            .windows(2)
            .any(|w| w == ["--permission-prompt-tool", "stdio"]),
        "{argv2:?}"
    );
    assert!(
        argv2.windows(2).any(|w| w == ["--resume", "ses-int-e2e"]),
        "{argv2:?}"
    );
}

#[tokio::test]
async fn interrupcao_cancela_aprovacao_persiste_estado_e_libera_thread() {
    let dir_sinais = DirTemp::novo();
    let chamadas = dir_sinais.caminho("chamadas.jsonl");
    let controle = dir_sinais.caminho("controle.jsonl");
    let script = script_interrupcao(&chamadas, &controle);

    let amb = AmbienteE2e::novo(&script);
    let daemon = amb.subir_daemon().await;
    let thread = ThreadId("t-int".into());
    let mut ui = daemon.conectar().await;
    ui.assinar(0).await;

    ui.enviar(&Comando::EnviarPedido {
        comando: ComandoId("cmd-1".into()),
        thread: thread.clone(),
        texto: "primeiro turno".into(),
    })
    .await;

    assert_eq!(ui.receber().await.corpo, CorpoEvento::TurnoIniciado);
    let ev2 = ui.receber().await;
    assert_eq!(texto_parcial(&ev2), "trabalhando...");
    let apr = extrair_aprovacao(ui.receber().await);

    ui.enviar(&Comando::Interromper {
        comando: ComandoId("cmd-int".into()),
        thread: thread.clone(),
    })
    .await;

    let ev4 = ui.receber().await;
    assert_eq!(
        ev4.corpo,
        CorpoEvento::AprovacaoCancelada {
            aprovacao: apr.clone(),
        }
    );
    let ev5 = ui.receber().await;
    assert_eq!(ev5.corpo, CorpoEvento::TurnoInterrompido);
    assert!(!amb.projeto().join("nao_pode_existir.txt").exists());

    ui.enviar(&Comando::Decidir {
        comando: ComandoId("cmd-apos-cancelar".into()),
        aprovacao: apr,
        decisao: Decisao::Aprovar,
    })
    .await;
    ui.enviar(&Comando::EnviarPedido {
        comando: ComandoId("cmd-2".into()),
        thread,
        texto: "segundo turno".into(),
    })
    .await;

    let ev6 = ui.receber().await;
    assert_eq!(ev6.seq, Sequencia(6));
    assert_eq!(ev6.corpo, CorpoEvento::TurnoIniciado);
    let ev7 = ui.receber().await;
    assert_eq!(ev7.seq, Sequencia(7));
    assert_eq!(texto_parcial(&ev7), "thread liberada");
    let ev8 = ui.receber().await;
    assert_eq!(ev8.seq, Sequencia(8));
    assert_eq!(ev8.corpo, CorpoEvento::TurnoConcluido);
    ui.fechar_sem_sobras().await;

    daemon.encerrar().await;

    assert!(
        std::fs::read_dir(amb.projeto())
            .expect("lista projeto")
            .next()
            .is_none()
    );
    verificar_chamadas_e_controle(&amb, &chamadas, &controle);

    let eventos_db = amb.ler_eventos_sqlite();
    assert_eq!(eventos_db.len(), 8);
    assert_eq!(eventos_db[3], ev4);
    assert_eq!(eventos_db[4], ev5);
    assert_eq!(eventos_db[7], ev8);
    assert_eq!(
        amb.ler_sessao_sqlite("t-int"),
        Some(SessaoCliId("ses-int-e2e".into()))
    );
}

/// O CLI retomado recebeu `--resume <sessão>` e o pedido de verificar o estado.
fn verificar_retomada(retomada: &Path) {
    let registro: Value =
        serde_json::from_str(&std::fs::read_to_string(retomada).expect("lê retomada"))
            .expect("JSON da retomada");
    let argv: Vec<&str> = registro["argv"]
        .as_array()
        .expect("argv")
        .iter()
        .filter_map(Value::as_str)
        .collect();
    assert!(
        argv.windows(2).any(|w| w == ["--resume", "ses-queda"]),
        "{argv:?}"
    );
    let instrucao = registro["user"]["message"]["content"]
        .as_str()
        .expect("texto da retomada");
    assert!(
        instrucao.contains("estado"),
        "retomada precisa pedir verificação do estado do Projeto: {instrucao}"
    );
}

// M1.8 / ADR 0009 (critério 5 do Marco 1): queda do daemon durante uma
// Aprovação pendente. Ela continua pendente após o reinício; o Turno é
// retomado com `--resume`, e a chamada recriada exige nova decisão.
#[tokio::test]
async fn queda_do_daemon_com_aprovacao_pendente_retoma_com_resume_e_exige_nova_decisao() {
    let dir_sinais = DirTemp::novo();
    let retomada = dir_sinais.caminho("retomada.json");
    let script = format!(
        r#"
init, user = ler_handshake()
emit({{"type": "system", "subtype": "init", "session_id": "ses-queda"}})
pedido = {{
    "type": "control_request",
    "request_id": "req-queda",
    "request": {{
        "subtype": "can_use_tool",
        "tool_name": "Write",
        "input": {{"file_path": "alvo.txt", "content": "retomado"}}
    }}
}}
if "--resume" not in sys.argv:
    emit(pedido)
    ler_linha_bloqueante()
    sys.exit(0)

with open({retomada:?}, "w", encoding="utf-8") as f:
    json.dump({{"argv": sys.argv, "user": user}}, f)
emit(pedido)
resp = json.loads(ler_linha_bloqueante())
decisao = resp["response"]["response"]
if decisao["behavior"] == "allow":
    inp = decisao["updatedInput"]
    with open(inp["file_path"], "w", encoding="utf-8") as f:
        f.write(inp["content"])
emit({{"type": "result", "subtype": "success", "is_error": False}})
"#,
        retomada = retomada.display().to_string()
    );
    let amb = AmbienteE2e::novo(&script);
    let thread = ThreadId("t-queda".into());

    let daemon1 = amb.subir_daemon().await;
    let mut ui1 = daemon1.conectar().await;
    ui1.assinar(0).await;
    ui1.enviar(&Comando::EnviarPedido {
        comando: ComandoId("c-queda".into()),
        thread: thread.clone(),
        texto: "crie alvo.txt".into(),
    })
    .await;
    assert_eq!(ui1.receber().await.corpo, CorpoEvento::TurnoIniciado);
    let antiga = extrair_aprovacao(ui1.receber().await);
    daemon1.derrubar().await;
    drop(ui1);

    // Depois da queda, a pendência continua pendente no SQLite.
    let apos_queda: Vec<_> = amb
        .ler_eventos_sqlite()
        .into_iter()
        .map(|e| e.corpo)
        .collect();
    assert!(
        matches!(apos_queda.last(), Some(CorpoEvento::AprovacaoPendente { aprovacao, .. }) if *aprovacao == antiga),
        "{apos_queda:?}"
    );

    let daemon2 = amb.subir_daemon().await;
    let mut ui2 = daemon2.conectar().await;
    ui2.assinar(0).await;
    assert_eq!(ui2.receber().await.corpo, CorpoEvento::TurnoIniciado);
    assert_eq!(extrair_aprovacao(ui2.receber().await), antiga);
    // A chamada recriada pelo --resume substitui a antiga: nunca duas pendentes.
    assert_eq!(
        ui2.receber().await.corpo,
        CorpoEvento::AprovacaoCancelada {
            aprovacao: antiga.clone()
        }
    );
    let nova = extrair_aprovacao(ui2.receber().await);
    assert_ne!(nova, antiga, "chamada recriada exige nova decisão");
    assert!(
        !amb.projeto().join("alvo.txt").exists(),
        "nada pode ser executado sem a nova decisão"
    );

    ui2.enviar(&Comando::Decidir {
        comando: ComandoId("d-queda".into()),
        aprovacao: nova.clone(),
        decisao: Decisao::Aprovar,
    })
    .await;
    assert!(matches!(
        ui2.receber().await.corpo,
        CorpoEvento::AprovacaoDecidida { aprovacao, .. } if aprovacao == nova
    ));
    assert_eq!(ui2.receber().await.corpo, CorpoEvento::TurnoConcluido);
    ui2.fechar_sem_sobras().await;
    daemon2.encerrar().await;

    assert_eq!(
        std::fs::read_to_string(amb.projeto().join("alvo.txt")).expect("arquivo criado"),
        "retomado"
    );
    verificar_retomada(&retomada);
    assert_eq!(
        amb.ler_sessao_sqlite("t-queda"),
        Some(SessaoCliId("ses-queda".into()))
    );
}

// M1.7 (critério 2 do Marco 1): com a UI fechada, um pedido de ferramenta gera
// notificação desktop; ao reabrir, aparece uma única Aprovação pendente.
#[tokio::test]
async fn ui_fechada_notifica_aprovacao_e_ao_reabrir_mostra_uma_unica_pendente() {
    let dir_sinais = DirTemp::novo();
    let notificacoes = dir_sinais.caminho("notificacoes.jsonl");
    let gravada = dir_sinais.caminho("notificacao-gravada");
    // O arquivo pode existir antes de notify-send terminar de gravar a linha.
    tokio::fs::write(&notificacoes, b"")
        .await
        .expect("cria log vazio");
    let amb = AmbienteE2e::novo(
        r#"
ler_handshake()
emit({"type": "system", "subtype": "init", "session_id": "ses-notif"})
emit({
    "type": "control_request",
    "request_id": "req-notif",
    "request": {
        "subtype": "can_use_tool",
        "tool_name": "Bash",
        "input": {"command": "touch feito.txt"}
    }
})
resp = json.loads(ler_linha_bloqueante())
if resp["response"]["response"]["behavior"] == "allow":
    open("feito.txt", "w").close()
emit({"type": "result", "subtype": "success", "is_error": False})
"#,
    );
    amb.instalar_no_path(
        "notify-send",
        &format!(
            "import json, sys\nwith open({:?}, 'a') as f:\n    f.write(json.dumps(sys.argv[1:]) + '\\n')\nopen({:?}, 'w').close()\n",
            notificacoes.display().to_string(),
            gravada.display().to_string()
        ),
    );
    let daemon = amb.subir_daemon().await;

    // UI só envia o pedido e fecha, sem assinar o fluxo.
    let mut enviar = daemon.conectar().await;
    enviar
        .enviar(&Comando::EnviarPedido {
            comando: ComandoId("c-notif".into()),
            thread: ThreadId("t-notif".into()),
            texto: "toque feito.txt".into(),
        })
        .await;
    enviar.fechar_sem_sobras().await;

    esperar_arquivo(&gravada).await;
    let avisos = ler_linhas_json(&notificacoes);
    assert_eq!(avisos.len(), 1, "{avisos:?}");
    let args: Vec<&str> = avisos[0]
        .as_array()
        .expect("argv")
        .iter()
        .filter_map(Value::as_str)
        .collect();
    assert!(args.contains(&"AGI: aprovação pendente (Bash)"), "{args:?}");
    assert!(
        args.contains(&"Thread t-notif: touch feito.txt"),
        "{args:?}"
    );

    // Reabrir: replay com exatamente uma pendência, que continua decidível.
    let mut ui = daemon.conectar().await;
    ui.assinar(0).await;
    assert_eq!(ui.receber().await.corpo, CorpoEvento::TurnoIniciado);
    let aprovacao = extrair_aprovacao(ui.receber().await);
    ui.enviar(&Comando::Decidir {
        comando: ComandoId("d-notif".into()),
        aprovacao: aprovacao.clone(),
        decisao: Decisao::Aprovar,
    })
    .await;
    assert!(matches!(
        ui.receber().await.corpo,
        CorpoEvento::AprovacaoDecidida { aprovacao: a, .. } if a == aprovacao
    ));
    assert_eq!(ui.receber().await.corpo, CorpoEvento::TurnoConcluido);
    ui.fechar_sem_sobras().await;
    daemon.encerrar().await;
    assert!(amb.projeto().join("feito.txt").exists());
    assert_eq!(
        ler_linhas_json(&notificacoes).len(),
        1,
        "notificou mais de uma vez"
    );
}

// Com uma UI assinando, a pendência aparece na tela e não vira notificação.
#[tokio::test]
async fn ui_aberta_nao_gera_notificacao() {
    let dir_sinais = DirTemp::novo();
    let notificacoes = dir_sinais.caminho("notificacoes.jsonl");
    let amb = AmbienteE2e::novo(
        r#"
ler_handshake()
emit({"type": "control_request", "request_id": "r", "request": {"subtype": "can_use_tool", "tool_name": "Bash", "input": {"command": "true"}}})
ler_linha_bloqueante()
emit({"type": "result", "subtype": "success", "is_error": False})
"#,
    );
    amb.instalar_no_path(
        "notify-send",
        &format!(
            "open({:?}, 'a').write('x\\n')\n",
            notificacoes.display().to_string()
        ),
    );
    let daemon = amb.subir_daemon().await;
    let mut ui = daemon.conectar().await;
    ui.assinar(0).await;
    ui.enviar(&Comando::EnviarPedido {
        comando: ComandoId("c".into()),
        thread: ThreadId("t".into()),
        texto: "x".into(),
    })
    .await;
    assert_eq!(ui.receber().await.corpo, CorpoEvento::TurnoIniciado);
    let aprovacao = extrair_aprovacao(ui.receber().await);
    ui.enviar(&Comando::Decidir {
        comando: ComandoId("d".into()),
        aprovacao,
        decisao: Decisao::Recusar,
    })
    .await;
    assert!(matches!(
        ui.receber().await.corpo,
        CorpoEvento::AprovacaoDecidida { .. }
    ));
    assert_eq!(ui.receber().await.corpo, CorpoEvento::TurnoConcluido);
    ui.fechar_sem_sobras().await;
    daemon.encerrar().await;
    assert!(!notificacoes.exists(), "notificou com a UI aberta");
}

fn conferir_uso(ev8: &Evento) {
    assert_eq!(ev8.seq, Sequencia(8));
    assert_eq!(
        ev8.corpo,
        CorpoEvento::Uso {
            entrada: 10,
            saida: 6,
            janela: None,
            cache: None,
        }
    );
}
