//! Seam: orquestração `Turnos` + `Publicador`/`Diario` + `Servidor::com_turnos`
//! sobre socket Unix (ADR 0008, ADR 0009, ADR 0010).
#![expect(
    clippy::expect_used,
    clippy::panic,
    reason = "auxiliares de teste fora de #[test]; falhar com mensagem é o desejado"
)]

mod comum;

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use agi_daemon::diario::{Diario, ProvedorId, SessaoCliId};
use agi_daemon::provedor::claude::Claude;
use agi_daemon::provedor::{
    ComandoTurno, ErroProvedor, EventoProvedor, PedidoTurno, Provedor, Turno,
};
use agi_daemon::publicador::Publicador;
use agi_daemon::servidor::Servidor;
use agi_daemon::turnos::{ErroTurno, TEXTO_RETOMADA, TurnoAberto, Turnos, turnos_abertos};
use agi_protocolo::{
    Comando, ComandoId, CorpoEvento, Decisao, Evento, Sequencia, ThreadId, codificar, decodificar,
};
use comum::DirTemp;
use serde_json::Value;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader, Lines};
use tokio::net::unix::{OwnedReadHalf, OwnedWriteHalf};
use tokio::net::{UnixListener, UnixStream};
use tokio::sync::{mpsc, watch};

fn criar_cli_falso(dir: &DirTemp, nome: &str, corpo_python: &str) -> PathBuf {
    let caminho = dir.caminho(nome);
    let script = format!("#!/usr/bin/env python3\n{corpo_python}");
    std::fs::write(&caminho, script).expect("grava script falso");
    std::fs::set_permissions(&caminho, std::fs::Permissions::from_mode(0o700))
        .expect("marca executável");
    caminho
}

fn ler_linhas_json(caminho: &Path) -> Vec<Value> {
    let conteudo = std::fs::read_to_string(caminho).expect("lê registro JSON");
    conteudo
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| serde_json::from_str(l).expect("linha JSON válida"))
        .collect()
}

struct DaemonTeste {
    dir_socket: DirTemp,
    publicador: Publicador,
    turnos: Turnos,
    servidor: tokio::task::JoinHandle<std::io::Result<()>>,
}

impl DaemonTeste {
    fn subir(diario: Diario, provedor: Arc<dyn Provedor>, projeto: PathBuf) -> Self {
        let publicador = Publicador::new(diario);
        let turnos = Turnos::new(publicador.clone(), provedor, projeto);
        let dir_socket = DirTemp::novo();
        let ouvinte = UnixListener::bind(dir_socket.caminho("d.sock")).expect("bind");
        let servidor = tokio::spawn(Servidor::com_turnos(turnos.clone()).servir(ouvinte));
        Self {
            dir_socket,
            publicador,
            turnos,
            servidor,
        }
    }

    async fn derrubar(self) {
        self.servidor.abort();
        let _ = self.servidor.await;
        // A UI pode receber o evento final antes de a tarefa liberar o diário.
        tokio::time::timeout(Duration::from_secs(5), self.turnos.encerrar())
            .await
            .expect("encerramento dos turnos");
    }

    async fn conectar(&self) -> Cliente {
        let (leitura, escrita) = UnixStream::connect(self.dir_socket.caminho("d.sock"))
            .await
            .expect("conectar")
            .into_split();
        Cliente {
            linhas: BufReader::new(leitura).lines(),
            escrita,
        }
    }
}

struct Cliente {
    linhas: Lines<BufReader<OwnedReadHalf>>,
    escrita: OwnedWriteHalf,
}

impl Cliente {
    async fn enviar(&mut self, cmd: &Comando) {
        let linha = codificar(cmd).expect("codifica");
        self.escrita
            .write_all(linha.as_bytes())
            .await
            .expect("envia");
    }

    async fn assinar(&mut self, desde: u64) {
        self.enviar(&Comando::Assinar {
            desde: Sequencia(desde),
        })
        .await;
    }

    async fn receber(&mut self) -> Evento {
        let linha = tokio::time::timeout(Duration::from_secs(5), self.linhas.next_line())
            .await
            .expect("evento dentro do prazo")
            .expect("ler linha")
            .expect("conexão aberta");
        decodificar(&linha).expect("evento válido")
    }

    async fn esperar_aprovacao(&mut self) -> (agi_protocolo::AprovacaoId, String, Value) {
        match self.receber().await.corpo {
            CorpoEvento::AprovacaoPendente {
                aprovacao,
                ferramenta,
                entrada,
            } => (aprovacao, ferramenta, entrada),
            outro => panic!("esperava AprovacaoPendente, veio {outro:?}"),
        }
    }

    async fn fechar(mut self) {
        let _ = self.escrita.shutdown().await;
        while let Ok(Some(_)) =
            tokio::time::timeout(Duration::from_secs(2), self.linhas.next_line())
                .await
                .expect("EOF ao fechar conexão")
        {}
    }
}

fn script_turno_completo(log_respostas: &Path) -> String {
    format!(
        r#"
import json, sys
sys.stdin.readline()
sys.stdin.readline()
def emit(obj):
    print(json.dumps(obj), flush=True)

emit({{"type": "system", "subtype": "init", "session_id": "ses-socket-1"}})
emit({{"type": "stream_event", "event": {{"type": "message_start"}}}})
emit({{"type": "stream_event", "event": {{"type": "content_block_delta", "delta": {{"type": "text_delta", "text": "Vou criar "}}}}}})
emit({{"type": "stream_event", "event": {{"type": "content_block_delta", "delta": {{"type": "text_delta", "text": "o arquivo."}}}}}})
emit({{"type": "assistant", "message": {{"content": [{{"type": "text", "text": "Vou criar o arquivo."}}]}}}})
emit({{
    "type": "control_request",
    "request_id": "req-sock-1",
    "request": {{
        "subtype": "can_use_tool",
        "tool_name": "Write",
        "input": {{"file_path": "ok.txt", "content": "feito"}}
    }}
}})

resp = json.loads(sys.stdin.readline())
with open({log:?}, "a") as f:
    f.write(json.dumps(resp) + "\n")
if resp["response"]["response"]["behavior"] == "allow":
    inp = resp["response"]["response"]["updatedInput"]
    with open(inp["file_path"], "w") as f:
        f.write(inp["content"])
emit({{"type": "assistant", "message": {{"content": [{{"type": "text", "text": "Pronto."}}]}}}})
emit({{"type": "result", "subtype": "success", "is_error": False, "session_id": "ses-socket-1"}})
"#,
        log = log_respostas.to_string_lossy(),
    )
}

#[tokio::test]
async fn turno_completo_com_aprovacao_e_decisao_repetida_pelo_socket() {
    let dir = DirTemp::novo();
    let projeto = dir.caminho("proj");
    std::fs::create_dir(&projeto).expect("cria projeto");
    let log_respostas = dir.caminho("respostas.jsonl");
    let script = criar_cli_falso(&dir, "claude-turno", &script_turno_completo(&log_respostas));

    let daemon = DaemonTeste::subir(
        Diario::em_memoria().expect("diário"),
        Arc::new(Claude::padrao().com_binario(script)),
        projeto.clone(),
    );
    let mut ui = daemon.conectar().await;
    ui.assinar(0).await;

    ui.enviar(&Comando::EnviarPedido {
        comando: ComandoId("cmd-1".into()),
        thread: ThreadId("t1".into()),
        texto: "crie ok.txt".into(),
    })
    .await;

    assert_eq!(ui.receber().await.corpo, CorpoEvento::TurnoIniciado);
    assert_eq!(
        ui.receber().await.corpo,
        CorpoEvento::TextoParcial {
            texto: "Vou criar ".into()
        }
    );
    assert_eq!(
        ui.receber().await.corpo,
        CorpoEvento::TextoParcial {
            texto: "o arquivo.".into()
        }
    );
    let (aprovacao, ferramenta, entrada) = ui.esperar_aprovacao().await;
    assert_eq!(ferramenta, "Write");
    assert_eq!(entrada["file_path"], "ok.txt");

    // Envia a decisão 3 vezes (mesmo comando e comandos/decisões diferentes).
    for (cmd_id, decisao) in [
        ("dec-1", Decisao::Aprovar),
        ("dec-1", Decisao::Aprovar),
        ("dec-2", Decisao::Recusar),
    ] {
        ui.enviar(&Comando::Decidir {
            comando: ComandoId(cmd_id.into()),
            aprovacao: aprovacao.clone(),
            decisao,
        })
        .await;
    }

    assert_eq!(
        ui.receber().await.corpo,
        CorpoEvento::AprovacaoDecidida {
            aprovacao,
            comando: ComandoId("dec-1".into()),
            decisao: Decisao::Aprovar,
        }
    );
    assert_eq!(
        ui.receber().await.corpo,
        CorpoEvento::TextoParcial {
            texto: "Pronto.".into()
        }
    );
    assert_eq!(ui.receber().await.corpo, CorpoEvento::TurnoConcluido);

    assert_eq!(
        std::fs::read_to_string(projeto.join("ok.txt")).expect("arquivo"),
        "feito"
    );
    assert_eq!(
        daemon
            .publicador
            .sessao_cli(&ThreadId("t1".into()), &ProvedorId("claude".into()))
            .await
            .expect("consulta sessao"),
        Some(SessaoCliId("ses-socket-1".into()))
    );
    assert_eq!(ler_linhas_json(&log_respostas).len(), 1);
    daemon.derrubar().await;
}

#[tokio::test]
async fn segundo_turno_na_mesma_thread_usa_resume_com_sessao_persistida() {
    let dir = DirTemp::novo();
    let banco = dir.caminho("diario.sqlite3");
    let projeto = dir.caminho("proj");
    std::fs::create_dir(&projeto).expect("cria projeto");
    let log_chamadas = dir.caminho("chamadas.jsonl");

    let script = criar_cli_falso(
        &dir,
        "claude-resume",
        &format!(
            r#"
import json, sys
sys.stdin.readline()
user = json.loads(sys.stdin.readline())
with open({log:?}, "a") as f:
    f.write(json.dumps({{"argv": sys.argv[1:], "texto": user["message"]["content"]}}) + "\n")
print(json.dumps({{"type": "system", "subtype": "init", "session_id": "ses-persistida"}}), flush=True)
print(json.dumps({{"type": "assistant", "message": {{"content": [{{"type": "text", "text": "ok"}}]}}}}), flush=True)
print(json.dumps({{"type": "result", "subtype": "success", "is_error": False}}), flush=True)
"#,
            log = log_chamadas.to_string_lossy(),
        ),
    );

    let primeiro = DaemonTeste::subir(
        Diario::abrir(&banco).expect("abre banco"),
        Arc::new(Claude::padrao().com_binario(script.clone())),
        projeto.clone(),
    );
    let mut ui1 = primeiro.conectar().await;
    ui1.assinar(0).await;
    ui1.enviar(&Comando::EnviarPedido {
        comando: ComandoId("c1".into()),
        thread: ThreadId("t1".into()),
        texto: "primeiro".into(),
    })
    .await;
    assert_eq!(ui1.receber().await.corpo, CorpoEvento::TurnoIniciado);
    assert_eq!(
        ui1.receber().await.corpo,
        CorpoEvento::TextoParcial { texto: "ok".into() }
    );
    assert_eq!(ui1.receber().await.corpo, CorpoEvento::TurnoConcluido);
    ui1.fechar().await;
    primeiro.derrubar().await;

    let segundo = DaemonTeste::subir(
        Diario::abrir(&banco).expect("reabre banco"),
        Arc::new(Claude::padrao().com_binario(script)),
        projeto,
    );
    let mut ui2 = segundo.conectar().await;
    ui2.assinar(3).await;
    ui2.enviar(&Comando::EnviarPedido {
        comando: ComandoId("c2".into()),
        thread: ThreadId("t1".into()),
        texto: "segundo".into(),
    })
    .await;
    assert_eq!(ui2.receber().await.corpo, CorpoEvento::TurnoIniciado);
    assert_eq!(
        ui2.receber().await.corpo,
        CorpoEvento::TextoParcial { texto: "ok".into() }
    );
    assert_eq!(ui2.receber().await.corpo, CorpoEvento::TurnoConcluido);

    let chamadas = ler_linhas_json(&log_chamadas);
    assert_eq!(chamadas.len(), 2);
    let argv1: Vec<&str> = chamadas[0]["argv"]
        .as_array()
        .expect("argv1")
        .iter()
        .map(|v| v.as_str().expect("str"))
        .collect();
    let argv2: Vec<&str> = chamadas[1]["argv"]
        .as_array()
        .expect("argv2")
        .iter()
        .map(|v| v.as_str().expect("str"))
        .collect();
    assert!(!argv1.contains(&"--resume"), "{argv1:?}");
    assert!(
        argv2
            .windows(2)
            .any(|w| w == ["--resume", "ses-persistida"]),
        "{argv2:?}"
    );
    segundo.derrubar().await;
}

#[tokio::test]
async fn recusar_pelo_socket_mantem_arquivo_ausente_e_encerra_turno() {
    let dir = DirTemp::novo();
    let projeto = dir.caminho("proj");
    std::fs::create_dir(&projeto).expect("cria projeto");

    let script = criar_cli_falso(
        &dir,
        "claude-recusa-socket",
        r#"
import json, sys
sys.stdin.readline()
sys.stdin.readline()
print(json.dumps({
    "type": "control_request",
    "request_id": "req-recusa",
    "request": {
        "subtype": "can_use_tool",
        "tool_name": "Write",
        "input": {"file_path": "nao_criar.txt", "content": "x"}
    }
}), flush=True)
resp = json.loads(sys.stdin.readline())
if resp["response"]["response"]["behavior"] == "allow":
    open("nao_criar.txt", "w").write("x")
print(json.dumps({"type": "result", "subtype": "success", "is_error": False}), flush=True)
"#,
    );

    let daemon = DaemonTeste::subir(
        Diario::em_memoria().expect("diário"),
        Arc::new(Claude::padrao().com_binario(script)),
        projeto.clone(),
    );
    let mut ui = daemon.conectar().await;
    ui.assinar(0).await;
    ui.enviar(&Comando::EnviarPedido {
        comando: ComandoId("c1".into()),
        thread: ThreadId("t1".into()),
        texto: "tente escrever".into(),
    })
    .await;

    assert_eq!(ui.receber().await.corpo, CorpoEvento::TurnoIniciado);
    let apr = match ui.receber().await.corpo {
        CorpoEvento::AprovacaoPendente { aprovacao, .. } => aprovacao,
        outro => panic!("esperava AprovacaoPendente, veio {outro:?}"),
    };

    ui.enviar(&Comando::Decidir {
        comando: ComandoId("dec-rec".into()),
        aprovacao: apr.clone(),
        decisao: Decisao::Recusar,
    })
    .await;

    assert_eq!(
        ui.receber().await.corpo,
        CorpoEvento::AprovacaoDecidida {
            aprovacao: apr,
            comando: ComandoId("dec-rec".into()),
            decisao: Decisao::Recusar,
        }
    );
    assert_eq!(ui.receber().await.corpo, CorpoEvento::TurnoConcluido);
    assert!(!projeto.join("nao_criar.txt").exists());
    daemon.derrubar().await;
}

#[tokio::test]
async fn interromper_pelo_socket_cancela_aprovacao_persiste_e_libera_thread() {
    let dir = DirTemp::novo();
    let projeto = dir.caminho("proj");
    std::fs::create_dir(&projeto).expect("cria projeto");

    let script = criar_cli_falso(
        &dir,
        "claude-int-socket",
        r#"
import json, sys
sys.stdin.readline()
user = json.loads(sys.stdin.readline())
if user["message"]["content"] == "primeiro":
    print(json.dumps({
        "type": "control_request",
        "request_id": "req-int",
        "request": {"subtype": "can_use_tool", "tool_name": "Bash", "input": {"command": "echo"}}
    }), flush=True)
    msg = json.loads(sys.stdin.readline())
    if msg.get("request", {}).get("subtype") == "interrupt":
        print(json.dumps({"type": "control_cancel_request", "request_id": "req-int"}), flush=True)
        print(json.dumps({"type": "result", "subtype": "error_during_execution", "is_error": True}), flush=True)
else:
    print(json.dumps({"type": "assistant", "message": {"content": [{"type": "text", "text": "liberada"}]}}), flush=True)
    print(json.dumps({"type": "result", "subtype": "success", "is_error": False}), flush=True)
"#,
    );

    let daemon = DaemonTeste::subir(
        Diario::em_memoria().expect("diário"),
        Arc::new(Claude::padrao().com_binario(script)),
        projeto,
    );
    let mut ui = daemon.conectar().await;
    ui.assinar(0).await;

    ui.enviar(&Comando::EnviarPedido {
        comando: ComandoId("c1".into()),
        thread: ThreadId("t1".into()),
        texto: "primeiro".into(),
    })
    .await;

    assert_eq!(ui.receber().await.corpo, CorpoEvento::TurnoIniciado);
    let apr = match ui.receber().await.corpo {
        CorpoEvento::AprovacaoPendente { aprovacao, .. } => aprovacao,
        outro => panic!("esperava AprovacaoPendente, veio {outro:?}"),
    };

    ui.enviar(&Comando::Interromper {
        comando: ComandoId("int-1".into()),
        thread: ThreadId("t1".into()),
    })
    .await;

    assert_eq!(
        ui.receber().await.corpo,
        CorpoEvento::AprovacaoCancelada {
            aprovacao: apr.clone(),
        }
    );
    assert_eq!(ui.receber().await.corpo, CorpoEvento::TurnoInterrompido);

    // Tentativa de decidir aprovação cancelada não entra no diário.
    assert!(
        daemon
            .turnos
            .decidir(ComandoId("tarde".into()), &apr, Decisao::Aprovar)
            .await
            .is_err()
    );

    // A Thread está liberada para um novo Turno imediato.
    ui.enviar(&Comando::EnviarPedido {
        comando: ComandoId("c2".into()),
        thread: ThreadId("t1".into()),
        texto: "segundo".into(),
    })
    .await;
    assert_eq!(ui.receber().await.corpo, CorpoEvento::TurnoIniciado);
    assert_eq!(
        ui.receber().await.corpo,
        CorpoEvento::TextoParcial {
            texto: "liberada".into()
        }
    );
    assert_eq!(ui.receber().await.corpo, CorpoEvento::TurnoConcluido);
    daemon.derrubar().await;
}

/// Segundo adaptador `Provedor` falso em memória, provando o seam da interface
/// comum (M1.3) sem depender do adaptador Claude.
#[derive(Debug)]
struct ProvedorMemoria {
    liberar: watch::Receiver<bool>,
    inicios: AtomicUsize,
}

impl Provedor for ProvedorMemoria {
    fn id(&self) -> ProvedorId {
        ProvedorId("memoria".into())
    }

    fn iniciar_turno(&self, pedido: PedidoTurno) -> Result<Turno, ErroProvedor> {
        self.inicios.fetch_add(1, Ordering::Relaxed);
        let (tx_eventos, rx_eventos) = mpsc::channel(16);
        let (tx_comandos, mut rx_comandos) = mpsc::channel::<ComandoTurno>(8);
        let mut liberar = self.liberar.clone();
        tokio::spawn(async move {
            let _ = tx_eventos
                .send(EventoProvedor::TextoParcial(pedido.texto))
                .await;
            let concluido = tokio::select! {
                _ = liberar.wait_for(|&ok| ok) => true,
                Some(ComandoTurno::Interromper { resposta }) = rx_comandos.recv() => {
                    let _ = resposta.send(Ok(()));
                    false
                }
            };
            let evento = if concluido {
                EventoProvedor::TurnoConcluido
            } else {
                EventoProvedor::TurnoInterrompido
            };
            let _ = tx_eventos.send(evento).await;
        });
        Ok(Turno::novo(tx_comandos, rx_eventos))
    }
}

#[tokio::test]
async fn um_turno_ativo_por_thread_recusa_segundo_pedido_e_permite_outra_thread() {
    let dir = DirTemp::novo();
    let (tx_liberar, rx_liberar) = watch::channel(false);
    let provedor = Arc::new(ProvedorMemoria {
        liberar: rx_liberar,
        inicios: AtomicUsize::new(0),
    });
    let publicador = Publicador::new(Diario::em_memoria().expect("diário"));
    let turnos = Turnos::new(
        publicador.clone(),
        Arc::<ProvedorMemoria>::clone(&provedor),
        dir.caminho("."),
    );

    turnos
        .enviar_pedido(ThreadId("t1".into()), "primeiro".into())
        .await
        .expect("inicia t1");

    let repetido = turnos
        .enviar_pedido(ThreadId("t1".into()), "concorrente".into())
        .await;
    assert!(
        matches!(repetido, Err(ErroTurno::TurnoJaAtivo)),
        "{repetido:?}"
    );

    turnos
        .enviar_pedido(ThreadId("t2".into()), "outra thread".into())
        .await
        .expect("inicia t2 em paralelo");
    assert_eq!(provedor.inicios.load(Ordering::Relaxed), 2);

    let mut ass = publicador.assinar(Sequencia(0)).await.expect("assina");
    let _ = tx_liberar.send(true);

    let mut concluidas = Vec::new();
    while concluidas.len() < 2 {
        let ev = tokio::time::timeout(Duration::from_secs(5), ass.proximo())
            .await
            .expect("prazo")
            .expect("diário")
            .expect("evento");
        if ev.corpo == CorpoEvento::TurnoConcluido {
            concluidas.push(ev.thread);
        }
    }
    assert!(concluidas.contains(&ThreadId("t1".into())));
    assert!(concluidas.contains(&ThreadId("t2".into())));
}

#[tokio::test]
async fn chamada_recriada_no_resume_com_mesmo_request_id_exige_nova_decisao_no_diario() {
    let dir = DirTemp::novo();
    let banco = dir.caminho("diario.sqlite3");
    let projeto = dir.caminho("proj");
    std::fs::create_dir(&projeto).expect("cria projeto");

    let script = criar_cli_falso(
        &dir,
        "claude-recria",
        r#"
import json, sys
sys.stdin.readline()
sys.stdin.readline()
print(json.dumps({"type": "system", "subtype": "init", "session_id": "ses-recria"}), flush=True)
print(json.dumps({
    "type": "control_request",
    "request_id": "req-identico",
    "request": {
        "subtype": "can_use_tool",
        "tool_name": "Write",
        "input": {"file_path": "alvo.txt", "content": "mesmo"}
    }
}), flush=True)
msg = json.loads(sys.stdin.readline())
if msg["type"] == "control_response" and msg["response"]["response"]["behavior"] == "allow":
    inp = msg["response"]["response"]["updatedInput"]
    with open(inp["file_path"], "w") as f:
        f.write(inp["content"])
    print(json.dumps({"type": "result", "subtype": "success", "is_error": False}), flush=True)
else:
    print(json.dumps({"type": "control_cancel_request", "request_id": "req-identico"}), flush=True)
    print(json.dumps({"type": "result", "subtype": "error_during_execution", "is_error": True}), flush=True)
"#,
    );

    let claude = Arc::new(Claude::padrao().com_binario(script));

    // Turno 1: aprova req-identico.
    let daemon1 = DaemonTeste::subir(
        Diario::abrir(&banco).expect("abre banco"),
        Arc::<Claude>::clone(&claude),
        projeto.clone(),
    );
    let mut ui1 = daemon1.conectar().await;
    ui1.assinar(0).await;
    ui1.enviar(&Comando::EnviarPedido {
        comando: ComandoId("c1".into()),
        thread: ThreadId("t1".into()),
        texto: "primeira".into(),
    })
    .await;
    assert_eq!(ui1.receber().await.corpo, CorpoEvento::TurnoIniciado);
    let apr1 = match ui1.receber().await.corpo {
        CorpoEvento::AprovacaoPendente { aprovacao, .. } => aprovacao,
        outro => panic!("esperava AprovacaoPendente 1, veio {outro:?}"),
    };
    ui1.enviar(&Comando::Decidir {
        comando: ComandoId("d1".into()),
        aprovacao: apr1.clone(),
        decisao: Decisao::Aprovar,
    })
    .await;
    assert!(matches!(
        ui1.receber().await.corpo,
        CorpoEvento::AprovacaoDecidida { .. }
    ));
    assert_eq!(ui1.receber().await.corpo, CorpoEvento::TurnoConcluido);
    let ultima_seq = daemon1.publicador.ultima().await.0;
    ui1.fechar().await;
    daemon1.derrubar().await;

    // Reinício / --resume: CLI emite exatamente o mesmo request_id e argumentos.
    let daemon2 = DaemonTeste::subir(
        Diario::abrir(&banco).expect("reabre banco"),
        claude,
        projeto,
    );
    let mut ui2 = daemon2.conectar().await;
    ui2.assinar(ultima_seq).await;
    ui2.enviar(&Comando::EnviarPedido {
        comando: ComandoId("c2".into()),
        thread: ThreadId("t1".into()),
        texto: "retomada".into(),
    })
    .await;
    assert_eq!(ui2.receber().await.corpo, CorpoEvento::TurnoIniciado);
    let apr2 = match ui2.receber().await.corpo {
        CorpoEvento::AprovacaoPendente { aprovacao, .. } => aprovacao,
        outro => panic!("esperava AprovacaoPendente 2, veio {outro:?}"),
    };
    assert_ne!(apr1, apr2, "chamada recriada precisa de novo AprovacaoId");

    ui2.enviar(&Comando::Decidir {
        comando: ComandoId("d2".into()),
        aprovacao: apr2.clone(),
        decisao: Decisao::Aprovar,
    })
    .await;
    assert_eq!(
        ui2.receber().await.corpo,
        CorpoEvento::AprovacaoDecidida {
            aprovacao: apr2,
            comando: ComandoId("d2".into()),
            decisao: Decisao::Aprovar,
        }
    );
    assert_eq!(ui2.receber().await.corpo, CorpoEvento::TurnoConcluido);
    daemon2.derrubar().await;
}

#[tokio::test]
async fn aprovacao_sem_provedor_apos_reinicio_permanece_pendente() {
    let publicador = Publicador::new(Diario::em_memoria().expect("diário"));
    let aprovacao = agi_protocolo::AprovacaoId("anterior".into());
    publicador
        .anexar(
            ThreadId("t".into()),
            CorpoEvento::AprovacaoPendente {
                aprovacao: aprovacao.clone(),
                ferramenta: "Write".into(),
                entrada: Value::Null,
            },
        )
        .await
        .expect("pendência");
    let turnos = Turnos::new(
        publicador.clone(),
        Arc::new(Claude::padrao()),
        PathBuf::new(),
    );
    assert!(matches!(
        turnos
            .decidir(ComandoId("c".into()), &aprovacao, Decisao::Aprovar)
            .await,
        Err(ErroTurno::SemTurnoAtivo)
    ));
    assert_eq!(publicador.ultima().await, Sequencia(1));
}

#[tokio::test]
async fn encerramento_aguarda_evento_final_e_recusa_novos_pedidos() {
    let (_tx, liberar) = watch::channel(false);
    let publicador = Publicador::new(Diario::em_memoria().expect("diário"));
    let turnos = Turnos::new(
        publicador.clone(),
        Arc::new(ProvedorMemoria {
            liberar,
            inicios: AtomicUsize::new(0),
        }),
        PathBuf::new(),
    );
    let thread = ThreadId("t".into());
    turnos
        .enviar_pedido(thread.clone(), "pedido".into())
        .await
        .expect("inicia");
    tokio::time::timeout(Duration::from_secs(2), turnos.encerrar())
        .await
        .expect("encerra");
    assert_eq!(publicador.ultima().await, Sequencia(3));
    assert!(turnos.enviar_pedido(thread, "tarde".into()).await.is_err());
}

#[tokio::test]
async fn pedido_que_nao_inicia_turno_devolve_recusa_so_ao_remetente() {
    let (_tx, liberar) = watch::channel(false);
    let daemon = DaemonTeste::subir(
        Diario::em_memoria().expect("diário"),
        Arc::new(ProvedorMemoria {
            liberar,
            inicios: AtomicUsize::new(0),
        }),
        PathBuf::new(),
    );
    let mut ui = daemon.conectar().await;
    let pedir = |id: &str, thread: &str| Comando::EnviarPedidoConfigurado {
        comando: ComandoId(id.into()),
        thread: ThreadId(thread.into()),
        texto: "pedido".into(),
        modelo: Some("m".into()),
        esforco: None,
    };
    let recusa = async |ui: &mut Cliente| {
        let linha = tokio::time::timeout(Duration::from_secs(5), ui.linhas.next_line())
            .await
            .expect("recusa dentro do prazo")
            .expect("ler linha")
            .expect("conexão aberta");
        decodificar::<agi_protocolo::PedidoRecusado>(&linha).expect("recusa válida")
    };

    let mut outra = daemon.conectar().await;
    outra.assinar(0).await;

    // Sem assinatura, só as recusas chegam: a primeira resposta é a do c2.
    ui.enviar(&pedir("c1", "t1")).await;
    ui.enviar(&pedir("c2", "t1")).await;
    let r = recusa(&mut ui).await;
    assert_eq!(r.recusado, ComandoId("c2".into()));
    assert_eq!(r.thread, ThreadId("t1".into()));

    // Daemon encerrando: o Turno não começa e nenhum evento avisaria a UI.
    daemon.turnos.encerrar().await;
    let ultima = daemon.publicador.ultima().await;
    ui.enviar(&pedir("c3", "t2")).await;
    let r = recusa(&mut ui).await;
    assert_eq!(r.recusado, ComandoId("c3".into()));
    assert_eq!(daemon.publicador.ultima().await, ultima);

    // A outra conexão recebe só os eventos do Turno do c1, nenhuma recusa.
    assert_eq!(outra.receber().await.corpo, CorpoEvento::TurnoIniciado);
    for _ in 1..ultima.0 {
        outra.receber().await;
    }
    let extra = tokio::time::timeout(Duration::from_millis(200), outra.linhas.next_line()).await;
    assert!(extra.is_err(), "linha inesperada: {extra:?}");
    daemon.derrubar().await;
}

#[derive(Debug)]
struct ProvedorQueRegistra(std::sync::Mutex<Vec<PedidoTurno>>);

impl Provedor for ProvedorQueRegistra {
    fn id(&self) -> ProvedorId {
        ProvedorId("registra".into())
    }

    fn iniciar_turno(&self, pedido: PedidoTurno) -> Result<Turno, ErroProvedor> {
        self.0.lock().expect("pedidos").push(pedido);
        let (eventos, rx) = mpsc::channel(1);
        let (tx, _comandos) = mpsc::channel(1);
        eventos
            .try_send(EventoProvedor::TurnoConcluido)
            .expect("canal vazio");
        Ok(Turno::novo(tx, rx))
    }
}

#[tokio::test]
async fn modelo_e_esforco_do_pedido_chegam_ao_provedor_e_voltam_na_retomada() {
    use agi_protocolo::Esforco;
    let provedor = Arc::new(ProvedorQueRegistra(std::sync::Mutex::default()));
    let daemon = DaemonTeste::subir(
        Diario::em_memoria().expect("diário"),
        Arc::<ProvedorQueRegistra>::clone(&provedor),
        PathBuf::new(),
    );
    let mut ui = daemon.conectar().await;
    ui.assinar(0).await;
    let t = ThreadId("t".into());
    for (modelo, esforco) in [("  ", None), (" opus ", Some(Esforco::High))] {
        ui.enviar(&Comando::EnviarPedidoConfigurado {
            comando: ComandoId("c".into()),
            thread: t.clone(),
            texto: "pedido".into(),
            modelo: Some(modelo.into()),
            esforco,
        })
        .await;
        assert_eq!(ui.receber().await.corpo, CorpoEvento::TurnoIniciado);
        assert_eq!(ui.receber().await.corpo, CorpoEvento::TurnoConcluido);
    }

    // Queda no meio do Turno: o diário fica com ele aberto.
    let publicador = daemon.publicador.clone();
    publicador
        .guardar_sessao_cli(&t, &provedor.id(), &SessaoCliId("s".into()))
        .await
        .expect("sessão");
    publicador
        .anexar(t.clone(), CorpoEvento::TurnoIniciado)
        .await
        .expect("início");
    daemon.turnos.retomar_abertos().await.expect("retoma");
    let usados: Vec<_> = provedor
        .0
        .lock()
        .expect("pedidos")
        .iter()
        .map(|p| (p.modelo.clone(), p.esforco))
        .collect();
    let opus = (Some("opus".to_owned()), Some(Esforco::High));
    assert_eq!(usados, vec![(None, None), opus.clone(), opus]);

    // Um Turno sem opções não herda as anteriores numa retomada.
    esperar_corpos(&publicador, 6).await;
    daemon
        .turnos
        .enviar_pedido(t.clone(), "padrão".into())
        .await
        .expect("inicia");
    assert_eq!(
        publicador.opcoes_turno(&t).await.expect("opções"),
        agi_daemon::diario::OpcoesTurno::default()
    );
    daemon.derrubar().await;
}

#[derive(Debug)]
struct ProvedorSemCancelamento;

impl Provedor for ProvedorSemCancelamento {
    fn id(&self) -> ProvedorId {
        ProvedorId("sem-cancelamento".into())
    }

    fn iniciar_turno(&self, _: PedidoTurno) -> Result<Turno, ErroProvedor> {
        let (eventos, rx) = mpsc::channel(1);
        let (tx, mut comandos) = mpsc::channel(2);
        tokio::spawn(async move {
            eventos
                .send(EventoProvedor::AprovacaoPendente {
                    aprovacao: agi_protocolo::AprovacaoId("a".into()),
                    ferramenta: "Write".into(),
                    entrada: Value::Null,
                })
                .await
                .expect("pendência");
            if let Some(ComandoTurno::Interromper { resposta }) = comandos.recv().await {
                let _ = resposta.send(Ok(()));
                // O CLI fecha sem emitir control_cancel_request.
            }
        });
        Ok(Turno::novo(tx, rx))
    }
}

#[tokio::test]
async fn fim_abrupto_cancela_pendencia_antes_do_evento_terminal() {
    let publicador = Publicador::new(Diario::em_memoria().expect("diário"));
    let turnos = Turnos::new(
        publicador.clone(),
        Arc::new(ProvedorSemCancelamento),
        PathBuf::new(),
    );
    let thread = ThreadId("t".into());
    turnos
        .enviar_pedido(thread.clone(), "pedido".into())
        .await
        .expect("inicia");
    let mut assinatura = publicador.assinar(Sequencia(1)).await.expect("assina");
    let mut proximo = async || {
        tokio::time::timeout(Duration::from_secs(2), assinatura.proximo())
            .await
            .expect("prazo")
            .expect("diário")
            .expect("evento")
            .corpo
    };
    assert!(matches!(
        proximo().await,
        CorpoEvento::AprovacaoPendente { .. }
    ));
    turnos.interromper(&thread).await.expect("interrompe");
    assert!(matches!(
        proximo().await,
        CorpoEvento::AprovacaoCancelada { .. }
    ));
    assert!(matches!(proximo().await, CorpoEvento::TurnoFalhou { .. }));
}

#[tokio::test]
async fn decisao_apos_interrupcao_nao_entra_na_fila_do_provedor() {
    let (tx, mut comandos) = mpsc::channel(2);
    let (_eventos, rx) = mpsc::channel(1);
    let turno = Turno::novo(tx, rx);
    let controle = turno.controle();
    let tarefa = tokio::spawn(async move { controle.interromper().await });
    let Some(ComandoTurno::Interromper { resposta }) = comandos.recv().await else {
        panic!("esperava interrupção");
    };
    resposta.send(Ok(())).expect("resposta");
    tarefa.await.expect("tarefa").expect("interrupção");
    let id = agi_protocolo::AprovacaoId("a".into());
    assert!(matches!(
        tokio::time::timeout(Duration::from_secs(1), turno.decidir(&id, Decisao::Aprovar)).await,
        Ok(Err(ErroProvedor::AprovacaoCancelada))
    ));
    assert!(comandos.try_recv().is_err());
}

fn ev(seq: u64, thread: &str, corpo: CorpoEvento) -> Evento {
    Evento {
        seq: Sequencia(seq),
        thread: ThreadId(thread.into()),
        corpo,
    }
}

fn pendente(id: &str) -> CorpoEvento {
    CorpoEvento::AprovacaoPendente {
        aprovacao: agi_protocolo::AprovacaoId(id.into()),
        ferramenta: "Write".into(),
        entrada: Value::Null,
    }
}

#[test]
fn turnos_abertos_lista_so_turnos_sem_evento_final_com_pendencias_vivas() {
    use agi_protocolo::AprovacaoId;
    let eventos = vec![
        ev(1, "fechada", CorpoEvento::TurnoIniciado),
        ev(2, "fechada", pendente("f1")),
        ev(3, "fechada", CorpoEvento::TurnoConcluido),
        ev(4, "aberta", CorpoEvento::TurnoIniciado),
        ev(5, "aberta", pendente("a1")),
        ev(6, "aberta", pendente("a2")),
        ev(
            7,
            "aberta",
            CorpoEvento::AprovacaoDecidida {
                aprovacao: AprovacaoId("a1".into()),
                comando: ComandoId("c".into()),
                decisao: Decisao::Aprovar,
            },
        ),
        ev(8, "sem-pendencia", CorpoEvento::TurnoIniciado),
        ev(9, "segunda", CorpoEvento::TurnoIniciado),
        ev(10, "segunda", CorpoEvento::TurnoInterrompido),
        ev(11, "segunda", CorpoEvento::TurnoIniciado),
        ev(12, "segunda", pendente("s1")),
        ev(
            13,
            "segunda",
            CorpoEvento::AprovacaoCancelada {
                aprovacao: AprovacaoId("s1".into()),
            },
        ),
    ];
    assert_eq!(
        turnos_abertos(&eventos),
        vec![
            TurnoAberto {
                thread: ThreadId("aberta".into()),
                pendentes: vec![AprovacaoId("a2".into())],
            },
            TurnoAberto {
                thread: ThreadId("sem-pendencia".into()),
                pendentes: vec![],
            },
            TurnoAberto {
                thread: ThreadId("segunda".into()),
                pendentes: vec![],
            },
        ]
    );
}

async fn publicador_com_turno_aberto(sessao: Option<&str>) -> Publicador {
    let publicador = Publicador::new(Diario::em_memoria().expect("diário"));
    let t = ThreadId("t".into());
    publicador
        .anexar(t.clone(), CorpoEvento::TurnoIniciado)
        .await
        .expect("início");
    publicador
        .anexar(t.clone(), pendente("orfa"))
        .await
        .expect("pendência");
    if let Some(sessao) = sessao {
        publicador
            .guardar_sessao_cli(
                &t,
                &ProvedorId("claude".into()),
                &SessaoCliId(sessao.into()),
            )
            .await
            .expect("sessão");
    }
    publicador
}

async fn esperar_corpos(publicador: &Publicador, ate: u64) -> Vec<CorpoEvento> {
    let inicio = tokio::time::Instant::now();
    while publicador.ultima().await.0 < ate {
        assert!(
            inicio.elapsed() < Duration::from_secs(5),
            "diário parou em {:?}",
            publicador.historico().await
        );
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    publicador
        .historico()
        .await
        .expect("histórico")
        .into_iter()
        .map(|e| e.corpo)
        .collect()
}

#[tokio::test]
async fn retomada_sem_sessao_cancela_orfa_e_falha_o_turno_sem_lancar_cli() {
    let publicador = publicador_com_turno_aberto(None).await;
    let turnos = Turnos::new(
        publicador.clone(),
        Arc::new(Claude::padrao().com_binario("/nao/existe/claude")),
        PathBuf::new(),
    );
    assert_eq!(turnos.retomar_abertos().await.expect("retoma"), vec![]);
    let corpos = esperar_corpos(&publicador, 4).await;
    assert_eq!(
        corpos[2],
        CorpoEvento::AprovacaoCancelada {
            aprovacao: agi_protocolo::AprovacaoId("orfa".into())
        }
    );
    assert!(
        matches!(&corpos[3], CorpoEvento::TurnoFalhou { motivo, .. } if motivo.contains("sessão"))
    );
    // A Thread ficou livre para um novo pedido.
    assert_eq!(
        turnos_abertos(&publicador.historico().await.expect("histórico")),
        vec![]
    );
}

#[tokio::test]
async fn retomada_que_termina_sem_recriar_a_chamada_cancela_a_orfa() {
    let dir = DirTemp::novo();
    let argv = dir.caminho("argv.json");
    let script = criar_cli_falso(
        &dir,
        "claude-retoma-direto",
        &format!(
            r#"
import json, sys
sys.stdin.readline()
user = json.loads(sys.stdin.readline())
json.dump({{"argv": sys.argv, "texto": user["message"]["content"]}}, open({argv:?}, "w"))
print(json.dumps({{"type": "result", "subtype": "success", "is_error": False}}), flush=True)
"#,
            argv = argv.display().to_string()
        ),
    );
    let publicador = publicador_com_turno_aberto(Some("ses-x")).await;
    let turnos = Turnos::new(
        publicador.clone(),
        Arc::new(Claude::padrao().com_binario(script)),
        dir.caminho("."),
    );
    assert_eq!(
        turnos.retomar_abertos().await.expect("retoma"),
        vec![ThreadId("t".into())]
    );
    let corpos = esperar_corpos(&publicador, 4).await;
    assert_eq!(
        corpos[2..],
        [
            CorpoEvento::AprovacaoCancelada {
                aprovacao: agi_protocolo::AprovacaoId("orfa".into())
            },
            CorpoEvento::TurnoConcluido,
        ]
    );
    let registro: Value =
        serde_json::from_str(&std::fs::read_to_string(&argv).expect("argv")).expect("json");
    assert_eq!(registro["texto"], TEXTO_RETOMADA);
    assert!(
        registro["argv"]
            .as_array()
            .expect("argv")
            .windows(2)
            .any(|w| w[0] == "--resume" && w[1] == "ses-x")
    );
}

// Adversarial: decidir a pendência órfã enquanto o CLI retomado ainda não
// recriou a chamada não pode registrar decisão sem destino (ADR 0009).
#[tokio::test]
async fn decidir_orfa_antes_da_chamada_recriada_mantem_pendente() {
    let dir = DirTemp::novo();
    let liberar = dir.caminho("liberar");
    let script = criar_cli_falso(
        &dir,
        "claude-retoma-lento",
        &format!(
            r#"
import json, os, sys, time
sys.stdin.readline()
sys.stdin.readline()
while not os.path.exists({liberar:?}):
    time.sleep(0.01)
print(json.dumps({{"type": "result", "subtype": "success", "is_error": False}}), flush=True)
"#,
            liberar = liberar.display().to_string()
        ),
    );
    let publicador = publicador_com_turno_aberto(Some("ses-y")).await;
    let turnos = Turnos::new(
        publicador.clone(),
        Arc::new(Claude::padrao().com_binario(script)),
        dir.caminho("."),
    );
    turnos.retomar_abertos().await.expect("retoma");
    let orfa = agi_protocolo::AprovacaoId("orfa".into());
    assert!(matches!(
        turnos
            .decidir(ComandoId("c".into()), &orfa, Decisao::Aprovar)
            .await,
        Err(ErroTurno::SemTurnoAtivo)
    ));
    assert_eq!(publicador.ultima().await, Sequencia(2), "nada registrado");
    std::fs::write(&liberar, "").expect("libera");
    let corpos = esperar_corpos(&publicador, 4).await;
    assert_eq!(corpos[3], CorpoEvento::TurnoConcluido);
}

#[tokio::test]
async fn troca_de_agente_usa_apenas_contexto_da_thread_e_pasta_escolhida() {
    let dir = DirTemp::novo();
    let pasta = dir.caminho("projeto");
    std::fs::create_dir(&pasta).expect("pasta");
    let provedor = Arc::new(ProvedorQueRegistra(std::sync::Mutex::default()));
    let mut diario = Diario::em_memoria().expect("diário");
    let thread = ThreadId("a".into());
    diario
        .anexar(
            thread.clone(),
            CorpoEvento::TurnoNoProjeto {
                esforco: None,
                inicio_unix_s: None,
                modelo: None,
                destino: agi_protocolo::Destino {
                    permissao: agi_protocolo::Permissao::Padrao,
                    pasta: Some(pasta.clone()),
                    agente: Some(agi_protocolo::Agente::Claude),
                },
                pedido: "pedido antigo".into(),
            },
        )
        .expect("início");
    diario
        .anexar(
            thread.clone(),
            CorpoEvento::TextoParcial {
                texto: "minha resposta".into(),
            },
        )
        .expect("texto");
    diario
        .anexar(thread.clone(), CorpoEvento::TurnoConcluido)
        .expect("fim");
    diario
        .anexar(
            ThreadId("b".into()),
            CorpoEvento::TextoParcial {
                texto: "outra conversa".into(),
            },
        )
        .expect("texto");
    let daemon = DaemonTeste::subir(
        diario,
        Arc::<ProvedorQueRegistra>::clone(&provedor),
        PathBuf::new(),
    );
    let mut ui = daemon.conectar().await;
    ui.assinar(4).await;
    ui.enviar(&Comando::EnviarNoProjeto {
        comando: ComandoId("c".into()),
        thread,
        texto: "continuar".into(),
        modelo: None,
        esforco: None,
        destino: agi_protocolo::Destino {
            permissao: agi_protocolo::Permissao::Padrao,
            pasta: Some(pasta.clone()),
            agente: None,
        },
    })
    .await;
    assert!(
        matches!(ui.receber().await.corpo,CorpoEvento::TurnoNoProjeto{pedido,..} if pedido=="continuar")
    );
    assert_eq!(ui.receber().await.corpo, CorpoEvento::TurnoConcluido);
    let pedido = provedor.0.lock().expect("pedidos")[0].clone();
    assert_eq!(pedido.projeto, pasta);
    assert!(pedido.texto.contains("minha resposta"));
    assert!(!pedido.texto.contains("outra conversa"));
    assert!(pedido.texto.ends_with("continuar"));
    ui.fechar().await;
    daemon.derrubar().await;
}

#[tokio::test]
async fn socket_transporta_anexo_sem_publicar_conteudo_no_historico() {
    let dir = DirTemp::novo();
    let provedor = Arc::new(ProvedorQueRegistra(std::sync::Mutex::default()));
    let daemon = DaemonTeste::subir(
        Diario::em_memoria().expect("diário"),
        Arc::<ProvedorQueRegistra>::clone(&provedor),
        dir.caminho("."),
    );
    let mut ui = daemon.conectar().await;
    ui.assinar(0).await;
    let anexo = agi_protocolo::Anexo::novo("nota.txt".into(), &b"conteudo privado".repeat(8192))
        .expect("anexo");
    ui.enviar(&Comando::EnviarMultimodal {
        comando: ComandoId("m".into()),
        thread: ThreadId("t".into()),
        texto: "leia".into(),
        modelo: None,
        esforco: None,
        destino: None,
        anexos: vec![anexo.clone()],
    })
    .await;
    assert!(
        matches!(ui.receber().await.corpo,CorpoEvento::TurnoNoProjeto{pedido,..} if pedido=="leia\n[Anexo: nota.txt]")
    );
    assert_eq!(ui.receber().await.corpo, CorpoEvento::TurnoConcluido);
    assert_eq!(provedor.0.lock().expect("pedidos")[0].anexos, vec![anexo]);
    ui.fechar().await;
    daemon.derrubar().await;
}

#[tokio::test]
async fn thread_importada_vira_turno_concluido_e_o_proximo_pedido_retoma_a_sessao() {
    let dir = DirTemp::novo();
    let projeto = dir.caminho("proj");
    std::fs::create_dir(&projeto).expect("cria projeto");
    let log_chamadas = dir.caminho("chamadas.jsonl");
    let script = criar_cli_falso(
        &dir,
        "claude-importada",
        &format!(
            r#"
import json, sys
sys.stdin.readline()
sys.stdin.readline()
with open({log:?}, "a") as f:
    f.write(json.dumps({{"argv": sys.argv[1:]}}) + "\n")
print(json.dumps({{"type": "system", "subtype": "init", "session_id": "ses-importada"}}), flush=True)
print(json.dumps({{"type": "result", "subtype": "success", "is_error": False}}), flush=True)
"#,
            log = log_chamadas.to_string_lossy(),
        ),
    );
    let daemon = DaemonTeste::subir(
        Diario::em_memoria().expect("diário"),
        Arc::new(Claude::padrao().com_binario(script)),
        projeto.clone(),
    );
    let destino = agi_protocolo::Destino {
        permissao: agi_protocolo::Permissao::Padrao,
        pasta: Some(projeto.clone()),
        agente: Some(agi_protocolo::Agente::Claude),
    };
    let mut ui = daemon.conectar().await;
    ui.assinar(0).await;
    ui.enviar(&Comando::ImportarThread {
        comando: ComandoId("i1".into()),
        thread: ThreadId("t1".into()),
        destino: destino.clone(),
        sessao: "ses-importada".into(),
        pedido: "olá".into(),
        resposta: Some("oi".into()),
        inicio_unix_s: Some(1),
    })
    .await;
    assert!(matches!(
        ui.receber().await.corpo,
        CorpoEvento::TurnoNoProjeto { pedido, .. } if pedido == "olá"
    ));
    assert_eq!(
        ui.receber().await.corpo,
        CorpoEvento::TextoParcial { texto: "oi".into() }
    );
    assert_eq!(ui.receber().await.corpo, CorpoEvento::TurnoConcluido);

    ui.enviar(&Comando::EnviarNoProjeto {
        comando: ComandoId("c2".into()),
        thread: ThreadId("t1".into()),
        texto: "continuar".into(),
        modelo: None,
        esforco: None,
        destino,
    })
    .await;
    assert!(matches!(
        ui.receber().await.corpo,
        CorpoEvento::TurnoNoProjeto { pedido, .. } if pedido == "continuar"
    ));
    assert_eq!(ui.receber().await.corpo, CorpoEvento::TurnoConcluido);
    let chamadas = ler_linhas_json(&log_chamadas);
    let argv: Vec<&str> = chamadas[0]["argv"]
        .as_array()
        .expect("argv")
        .iter()
        .map(|v| v.as_str().expect("str"))
        .collect();
    assert!(
        argv.windows(2).any(|w| w == ["--resume", "ses-importada"]),
        "{argv:?}"
    );
    ui.fechar().await;
    daemon.derrubar().await;
}
