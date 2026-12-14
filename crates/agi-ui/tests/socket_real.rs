//! Integração real entre `agi-ui` (`TransporteSocket`) e `agi-daemon` via socket Unix.
#![expect(
    clippy::expect_used,
    reason = "auxiliares de teste fora de #[test]; falhar com mensagem é o desejado"
)]

use std::io::Write;
use std::os::unix::net::UnixListener as StdUnixListener;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use agi_daemon::diario::Diario;
use agi_daemon::publicador::Publicador;
use agi_daemon::servidor::Servidor;
use agi_protocolo::{AprovacaoId, CorpoEvento, Decisao, Sequencia, ThreadId};
use agi_ui::atalhos::MapaAtalhos;
use agi_ui::estado::{EstadoApp, EstadoConexao};
use agi_ui::tela::AppUi;
use agi_ui::transporte::{ConfigConexao, TransporteSocket};
use eframe::egui;
use eframe::egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable as _;
use tokio::net::UnixListener;

static CONTADOR_DIR: AtomicU32 = AtomicU32::new(0);

/// Diretório temporário curto para o caminho do socket caber em `sun_path`.
struct DirTemp(PathBuf);

impl DirTemp {
    fn novo() -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.subsec_nanos());
        let n = CONTADOR_DIR.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("agiui{}-{n}-{nanos}", std::process::id()));
        std::fs::create_dir(&dir).expect("diretório temporário novo");
        Self(dir)
    }

    fn caminho(&self, nome: &str) -> PathBuf {
        self.0.join(nome)
    }
}

impl Drop for DirTemp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

struct DaemonReal {
    rt: tokio::runtime::Runtime,
    publicador: Publicador,
    servidor: tokio::task::JoinHandle<std::io::Result<()>>,
    caminho_socket: PathBuf,
}

impl DaemonReal {
    fn subir(caminho_socket: &Path, caminho_sqlite: &Path) -> Self {
        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .expect("runtime tokio");
        let diario = Diario::abrir(caminho_sqlite).expect("abre sqlite");
        let publicador = Publicador::new(diario);
        let servidor_pub = publicador.clone();
        let sock_clonado = caminho_socket.to_path_buf();
        let ouvinte =
            rt.block_on(async move { UnixListener::bind(&sock_clonado).expect("bind socket") });
        let servidor = rt.spawn(Servidor::new(servidor_pub).servir(ouvinte));
        Self {
            rt,
            publicador,
            servidor,
            caminho_socket: caminho_socket.to_path_buf(),
        }
    }

    fn anexar(&self, thread: &str, corpo: CorpoEvento) -> Sequencia {
        let publicador = self.publicador.clone();
        let tid = ThreadId(thread.into());
        self.rt
            .block_on(async move { publicador.anexar(tid, corpo).await })
            .expect("anexa evento")
    }

    fn derrubar(self) {
        self.servidor.abort();
        let _ = self.rt.block_on(self.servidor);
        drop(self.publicador);
        drop(self.rt);
        let _ = std::fs::remove_file(&self.caminho_socket);
    }
}

fn criar_ui_socket(caminho_socket: &Path) -> Harness<'static, AppUi<TransporteSocket>> {
    let config = ConfigConexao {
        caminho_socket: caminho_socket.to_path_buf(),
        backoff_inicial: Duration::from_millis(25),
        backoff_maximo: Duration::from_millis(120),
    };
    let transporte = TransporteSocket::conectar(config, Arc::new(|| {}));
    let app = AppUi::new(transporte, MapaAtalhos::default(), None);
    Harness::builder()
        .with_size(egui::vec2(1120.0, 720.0))
        .build_state(|ctx, app| app.desenhar(ctx), app)
}

fn aguardar_ate(
    harness: &mut Harness<'_, AppUi<TransporteSocket>>,
    prazo: Duration,
    descricao: &str,
    mut condicao: impl FnMut(&EstadoApp) -> bool,
) {
    let inicio = Instant::now();
    loop {
        harness.run();
        if condicao(harness.state().estado()) {
            return;
        }
        assert!(
            inicio.elapsed() < prazo,
            "tempo esgotado aguardando: {descricao} (ultima_seq={}, conexao={:?}, avisos={:?})",
            harness.state().estado().ultima_seq.0,
            harness.state().estado().conexao,
            harness.state().estado().avisos
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn pendente(id: &str, ferramenta: &str, arquivo: &str) -> CorpoEvento {
    CorpoEvento::AprovacaoPendente {
        aprovacao: AprovacaoId(id.into()),
        ferramenta: ferramenta.into(),
        entrada: serde_json::json!({"file_path": arquivo}),
    }
}

#[test]
fn conexao_real_streaming_e_aprovacao_com_daemon() {
    let dir = DirTemp::novo();
    let sock = dir.caminho("d.sock");
    let sqlite = dir.caminho("diario.sqlite3");
    let daemon = DaemonReal::subir(&sock, &sqlite);

    daemon.anexar("t1", CorpoEvento::TurnoIniciado);
    daemon.anexar(
        "t1",
        CorpoEvento::TextoParcial {
            texto: "Analisando ".into(),
        },
    );
    daemon.anexar("t1", pendente("a1", "Write", "ok.txt"));

    let mut ui = criar_ui_socket(&sock);
    aguardar_ate(&mut ui, Duration::from_secs(3), "replay inicial", |e| {
        e.conectado() && e.ultima_seq == Sequencia(3)
    });

    assert!(ui.query_by_label("Analisando ").is_some());
    assert!(ui.query_by_label("Aprovar").is_some());
    ui.get_by_label("Aprovar").click();
    ui.run();

    aguardar_ate(
        &mut ui,
        Duration::from_secs(3),
        "confirmação de aprovação do daemon",
        |e| e.ultima_seq == Sequencia(4),
    );
    assert!(ui.query_by_label("Aprovada").is_some());

    daemon.anexar(
        "t1",
        CorpoEvento::TextoParcial {
            texto: "concluído!".into(),
        },
    );
    daemon.anexar("t1", CorpoEvento::TurnoConcluido);

    aguardar_ate(
        &mut ui,
        Duration::from_secs(3),
        "streaming ao vivo e conclusão",
        |e| e.ultima_seq == Sequencia(6),
    );
    assert!(ui.query_by_label("Analisando concluído!").is_some());
    assert!(ui.query_by_label("Concluído").is_some());

    drop(ui);
    daemon.derrubar();
    let diario = Diario::abrir(&sqlite).expect("reabre sqlite");
    let eventos = diario.desde(Sequencia(3)).expect("lê eventos");
    assert!(matches!(
        &eventos[0].corpo,
        CorpoEvento::AprovacaoDecidida {
            aprovacao,
            decisao: Decisao::Aprovar,
            ..
        } if aprovacao == &AprovacaoId("a1".into())
    ));
}

#[test]
fn fechar_e_reabrir_ui_no_meio_do_streaming_sem_perda_nem_duplicata() {
    let dir = DirTemp::novo();
    let sock = dir.caminho("d.sock");
    let sqlite = dir.caminho("diario.sqlite3");
    let daemon = DaemonReal::subir(&sock, &sqlite);

    daemon.anexar("t1", CorpoEvento::TurnoIniciado);
    daemon.anexar(
        "t1",
        CorpoEvento::TextoParcial {
            texto: "Primeira parte. ".into(),
        },
    );
    daemon.anexar("t1", pendente("a1", "Bash", "cmd.sh"));

    let mut ui1 = criar_ui_socket(&sock);
    aguardar_ate(&mut ui1, Duration::from_secs(3), "ui1 recebe seq 3", |e| {
        e.ultima_seq == Sequencia(3)
    });
    assert!(ui1.query_by_label("Primeira parte. ").is_some());

    let inicio_drop = Instant::now();
    drop(ui1);
    assert!(inicio_drop.elapsed() < Duration::from_secs(1));

    // Daemon continua produzindo enquanto a UI está fechada.
    daemon.anexar(
        "t1",
        CorpoEvento::TextoParcial {
            texto: "Segunda parte.".into(),
        },
    );

    let mut ui2 = criar_ui_socket(&sock);
    aguardar_ate(&mut ui2, Duration::from_secs(3), "ui2 recebe seq 4", |e| {
        e.ultima_seq == Sequencia(4)
    });

    assert!(
        ui2.query_by_label("Primeira parte. Segunda parte.")
            .is_some()
    );
    assert_eq!(ui2.query_all_by_label("Aprovar").count(), 1);

    drop(ui2);
    daemon.derrubar();
}

#[test]
fn reinicio_do_daemon_reconecta_automaticamente_sem_perda_nem_duplicata() {
    let dir = DirTemp::novo();
    let sock = dir.caminho("d.sock");
    let sqlite = dir.caminho("diario.sqlite3");

    let daemon1 = DaemonReal::subir(&sock, &sqlite);
    daemon1.anexar("t1", CorpoEvento::TurnoIniciado);
    daemon1.anexar(
        "t1",
        CorpoEvento::TextoParcial {
            texto: "Antes da queda. ".into(),
        },
    );

    let mut ui = criar_ui_socket(&sock);
    aguardar_ate(
        &mut ui,
        Duration::from_secs(3),
        "recebe seq 2 antes da queda",
        |e| e.conectado() && e.ultima_seq == Sequencia(2),
    );
    assert!(ui.query_by_label("Antes da queda. ").is_some());

    daemon1.derrubar();
    aguardar_ate(
        &mut ui,
        Duration::from_secs(3),
        "detecta queda e entra em Reconectando",
        |e| matches!(e.conexao, EstadoConexao::Reconectando { .. }),
    );

    let daemon2 = DaemonReal::subir(&sock, &sqlite);
    daemon2.anexar(
        "t1",
        CorpoEvento::TextoParcial {
            texto: "Depois da volta.".into(),
        },
    );
    daemon2.anexar("t1", pendente("a2", "Edit", "lib.rs"));

    aguardar_ate(
        &mut ui,
        Duration::from_secs(3),
        "reconecta automaticamente e aplica seq 3 e 4",
        |e| e.conectado() && e.ultima_seq == Sequencia(4),
    );
    assert!(
        ui.query_by_label("Antes da queda. Depois da volta.")
            .is_some()
    );
    assert_eq!(ui.query_all_by_label("Recusar").count(), 1);

    ui.get_by_label("Recusar").click();
    ui.run();
    aguardar_ate(
        &mut ui,
        Duration::from_secs(3),
        "confirma recusa após reconexão",
        |e| e.ultima_seq == Sequencia(5),
    );
    assert!(ui.query_by_label("Recusada").is_some());

    drop(ui);
    daemon2.derrubar();
}

#[test]
fn multiplas_threads_intercaladas_no_socket_real() {
    let dir = DirTemp::novo();
    let sock = dir.caminho("d.sock");
    let sqlite = dir.caminho("diario.sqlite3");
    let daemon = DaemonReal::subir(&sock, &sqlite);

    daemon.anexar("t1", CorpoEvento::TurnoIniciado);
    daemon.anexar("t2", CorpoEvento::TurnoIniciado);
    daemon.anexar("t1", pendente("a1", "Write", "t1.rs"));
    daemon.anexar(
        "t2",
        CorpoEvento::TextoParcial {
            texto: "resposta t2".into(),
        },
    );
    daemon.anexar("t2", CorpoEvento::TurnoConcluido);

    let mut ui = criar_ui_socket(&sock);
    aguardar_ate(&mut ui, Duration::from_secs(3), "recebe 5 eventos", |e| {
        e.ultima_seq == Sequencia(5)
    });

    assert!(
        ui.query_by_role_and_label(Role::Button, "Thread t1")
            .is_some()
    );
    assert!(
        ui.query_by_role_and_label(Role::Button, "Thread t2")
            .is_some()
    );
    assert!(ui.query_by_label("Aprovar").is_some());

    ui.get_by_role_and_label(Role::Button, "Thread t2").click();
    ui.run();
    assert!(ui.query_by_label("resposta t2").is_some());
    assert_eq!(ui.query_all_by_label("Aprovar").count(), 0);

    ui.get_by_role_and_label(Role::Button, "Thread t1").click();
    ui.run();
    assert_eq!(ui.query_all_by_label("Aprovar").count(), 1);

    drop(ui);
    daemon.derrubar();
}

#[test]
fn conecta_apos_daemon_subir_e_resiste_a_linha_invalida_e_versao_incompativel() {
    let dir = DirTemp::novo();
    let sock = dir.caminho("simulado.sock");

    // UI inicia antes de o socket existir e permanece tentando reconectar.
    let mut ui = criar_ui_socket(&sock);
    aguardar_ate(
        &mut ui,
        Duration::from_secs(2),
        "inicia em reconexão sem socket",
        |e| matches!(e.conexao, EstadoConexao::Reconectando { .. }),
    );

    // Servidor simulado envia UTF-8 inválido, JSON inválido e depois evento válido.
    let ouvinte = StdUnixListener::bind(&sock).expect("bind simulado");
    let servidor = std::thread::spawn(move || {
        let (mut cli1, _) = ouvinte.accept().expect("aceita 1");
        cli1.write_all(b"\xff\xfe\n{ruim\n")
            .expect("envia inválidas");
        cli1.write_all(
            b"{\"v\":1,\"dados\":{\"seq\":1,\"thread\":\"t1\",\"tipo\":\"turno_iniciado\"}}\n",
        )
        .expect("envia válido");
        cli1.flush().expect("flush 1");
        std::thread::sleep(Duration::from_millis(80));
        drop(cli1);

        let (mut cli2, _) = ouvinte.accept().expect("aceita 2");
        cli2.write_all(b"{\"v\":99,\"dados\":{}}\n")
            .expect("envia versão incompatível");
        cli2.flush().expect("flush 2");
        std::thread::sleep(Duration::from_millis(80));
    });

    aguardar_ate(
        &mut ui,
        Duration::from_secs(3),
        "recebe evento válido mesmo após linhas ruins",
        |e| e.ultima_seq == Sequencia(1) && e.avisos.len() >= 2,
    );

    aguardar_ate(
        &mut ui,
        Duration::from_secs(3),
        "registra erro de versão incompatível",
        |e| {
            e.avisos
                .iter()
                .any(|a| a.contains("Versão do protocolo incompatível"))
        },
    );

    let inicio_drop = Instant::now();
    drop(ui);
    assert!(inicio_drop.elapsed() < Duration::from_secs(1));
    servidor.join().expect("servidor simulado");
}

#[test]
fn fechar_sessao_libera_callback_do_supervisor() {
    let dir = DirTemp::novo();
    for _ in 0..10 {
        let dono = Arc::new(());
        let observador = Arc::downgrade(&dono);
        let transporte = TransporteSocket::conectar(
            ConfigConexao::padrao(dir.caminho("ausente.sock")),
            Arc::new(move || {
                std::hint::black_box(&dono);
            }),
        );
        assert!(observador.upgrade().is_some());
        drop(transporte);
        assert!(observador.upgrade().is_none());
    }
}
