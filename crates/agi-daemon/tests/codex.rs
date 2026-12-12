//! Testes determinísticos do adaptador Codex contra app-server JSON-RPC falso.
#![expect(
    clippy::expect_used,
    reason = "auxiliares de teste fora de #[test]; falhar com mensagem é o desejado"
)]

mod comum;

use agi_protocolo::PerfilPermissao::{AcessoTotal, SomenteLeitura};
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::time::Duration;

use agi_daemon::diario::{ProvedorId, SessaoCliId};
use agi_daemon::provedor::codex::Codex;
use agi_daemon::provedor::{
    ErroProvedor, EventoProvedor, PedidoTurno, Provedor, ResultadoDecisao, Turno,
};
use agi_protocolo::Decisao;
use comum::DirTemp;
use serde_json::Value;

fn app_server_falso(dir: &DirTemp, nome: &str, corpo: &str) -> PathBuf {
    let caminho = dir.caminho(nome);
    std::fs::write(&caminho, format!("#!/usr/bin/env python3\n{corpo}"))
        .expect("grava app-server falso");
    std::fs::set_permissions(&caminho, std::fs::Permissions::from_mode(0o700))
        .expect("marca executável");
    caminho
}

fn projeto(dir: &DirTemp) -> PathBuf {
    let caminho = dir.caminho("projeto");
    std::fs::create_dir(&caminho).expect("cria projeto");
    caminho
}

fn pedido(projeto: PathBuf, texto: &str, sessao: Option<&str>) -> PedidoTurno {
    PedidoTurno {
        perfil: agi_protocolo::PerfilPermissao::default(),
        imagens: Vec::new(),
        projeto,
        texto: texto.into(),
        sessao: sessao.map(|id| SessaoCliId(id.into())),
        modelo: None,
        esforco: None,
    }
}

async fn proximo(turno: &mut Turno) -> Option<EventoProvedor> {
    tokio::time::timeout(Duration::from_secs(5), turno.proximo())
        .await
        .expect("evento recebido dentro do prazo")
}

async fn todos(turno: &mut Turno) -> Vec<EventoProvedor> {
    let mut eventos = Vec::new();
    while let Some(evento) = proximo(turno).await {
        eventos.push(evento);
    }
    eventos
}

fn jsonl(caminho: &std::path::Path) -> Vec<Value> {
    std::fs::read_to_string(caminho)
        .expect("lê log JSONL")
        .lines()
        .map(|linha| serde_json::from_str(linha).expect("JSON válido"))
        .collect()
}

const HANDSHAKE: &str = r#"
import json, sys
def read():
    line = sys.stdin.readline()
    return json.loads(line) if line else None
def emit(obj):
    print(json.dumps(obj), flush=True)
while True:
    msg = read()
    if msg is None: sys.exit(2)
    if msg.get("method") == "initialize":
        emit({"jsonrpc":"2.0", "id":msg["id"], "result":{"userAgent":"fake-codex"}})
        break
emit({"jsonrpc":"2.0", "method":"initialized"})
"#;

#[tokio::test]
async fn inicializa_app_server_e_inicia_thread_e_turno() {
    let dir = DirTemp::novo();
    let projeto = projeto(&dir);
    let log = dir.caminho("mensagens.jsonl");
    let script = app_server_falso(
        &dir,
        "codex",
        &format!(
            r#"
{HANDSHAKE}
with open({log:?}, "w") as f:
    while True:
        msg = read()
        if msg is None: break
        f.write(json.dumps(msg)+"\n"); f.flush()
        if msg.get("method") == "thread/start":
            emit({{"jsonrpc":"2.0","id":msg["id"],"result":{{"thread":{{"id":"thread-1"}}}}}})
        elif msg.get("method") == "turn/start":
            emit({{"jsonrpc":"2.0","id":msg["id"],"result":{{"turn":{{"id":"turn-1"}}}}}})
            emit({{"jsonrpc":"2.0","method":"turn/completed","params":{{"threadId":"thread-1","turn":{{"id":"turn-1","status":"completed"}}}}}})
"#,
            log = log.to_string_lossy()
        ),
    );

    let provedor = Codex::new(script);
    assert_eq!(provedor.id(), ProvedorId("codex".into()));
    let mut turno = provedor
        .iniciar_turno(PedidoTurno {
            perfil: agi_protocolo::PerfilPermissao::PermitirEdicoes,
            modelo: Some("modelo-teste".into()),
            esforco: Some(agi_protocolo::Esforco::High),
            ..pedido(projeto.clone(), "olá", None)
        })
        .expect("inicia");
    assert_eq!(
        todos(&mut turno).await,
        vec![
            EventoProvedor::SessaoIdentificada(SessaoCliId("thread-1".into())),
            EventoProvedor::TurnoConcluido,
        ]
    );
    let mensagens = jsonl(&log);
    assert!(mensagens.iter().any(|m| m["method"] == "thread/start"
        && m["params"]["sandbox"] == "workspace-write"
        && m["params"]["approvalPolicy"] == "untrusted"
        && m["params"]["cwd"] == projeto.to_string_lossy().as_ref()));
    assert!(mensagens.iter().any(|m| m["method"] == "turn/start"
        && m["params"]["model"] == "modelo-teste"
        && m["params"]["effort"] == "high"
        && m["params"]["threadId"] == "thread-1"
        && m["params"]["input"][0]["text"] == "olá"));

    for (perfil, sandbox) in [
        (SomenteLeitura, "read-only"),
        (AcessoTotal, "danger-full-access"),
    ] {
        let mut turno = provedor
            .iniciar_turno(PedidoTurno {
                perfil,
                modelo: Some("gpt-5.4".into()),
                esforco: Some(agi_protocolo::Esforco::Ultra),
                ..pedido(projeto.clone(), "olá", None)
            })
            .expect("inicia");
        assert!(
            todos(&mut turno)
                .await
                .contains(&EventoProvedor::TurnoConcluido)
        );
        let mensagens = jsonl(&log);
        assert!(mensagens.iter().any(|m| m["method"] == "thread/start"
            && m["params"]["sandbox"] == sandbox
            && m["params"]["approvalPolicy"] == "never"));
        assert!(
            mensagens
                .iter()
                .any(|m| m["method"] == "turn/start" && m["params"].get("effort").is_none())
        );
    }
}

#[tokio::test]
async fn streaming_entrega_deltas_e_conclusao() {
    let dir = DirTemp::novo();
    let script = app_server_falso(
        &dir,
        "codex-stream",
        &format!(
            r#"
{HANDSHAKE}
while True:
    msg = read()
    if msg is None: break
    if msg.get("method") == "thread/start": emit({{"id":msg["id"],"result":{{"thread":{{"id":"thread-s"}}}}}})
    elif msg.get("method") == "turn/start":
        emit({{"id":msg["id"],"result":{{"turn":{{"id":"t-s"}}}}}})
        emit({{"method":"item/agentMessage/delta","params":{{"threadId":"outra","turnId":"t-s","delta":"errado"}}}})
        emit({{"method":"turn/completed","params":{{"threadId":"thread-s","turn":{{"id":"outro","status":"failed"}}}}}})
        emit({{"method":"item/agentMessage/delta","params":{{"threadId":"thread-s","turnId":"t-s","itemId":"i1","delta":"parte "}}}})
        emit({{"method":"item/agentMessage/delta","params":{{"threadId":"thread-s","turnId":"t-s","itemId":"i1","delta":"final"}}}})
        emit({{"method":"turn/diff/updated","params":{{"threadId":"thread-s","turnId":"t-s","diff":"+ teste"}}}})
        emit({{"method":"thread/tokenUsage/updated","params":{{"threadId":"thread-s","turnId":"t-s","tokenUsage":{{"last":{{"inputTokens":5,"outputTokens":2}}}}}}}})
        emit({{"method":"turn/completed","params":{{"threadId":"thread-s","turn":{{"id":"t-s","status":"completed"}}}}}})
"#
        ),
    );
    let mut turno = Codex::new(script)
        .iniciar_turno(pedido(projeto(&dir), "x", None))
        .expect("inicia");
    assert_eq!(
        todos(&mut turno).await,
        vec![
            EventoProvedor::SessaoIdentificada(SessaoCliId("thread-s".into())),
            EventoProvedor::TextoParcial("parte ".into()),
            EventoProvedor::TextoParcial("final".into()),
            EventoProvedor::Diff("+ teste".into()),
            EventoProvedor::Uso(agi_daemon::provedor::Uso {
                tokens_entrada: 5,
                tokens_saida: 2
            }),
            EventoProvedor::TurnoConcluido,
        ]
    );
}

async fn testar_decisao(tipo: &str, decisao: Decisao, esperado: &str) {
    let dir = DirTemp::novo();
    let respostas = dir.caminho("respostas.jsonl");
    let script = app_server_falso(
        &dir,
        "codex-approval",
        &format!(
            r#"
{HANDSHAKE}
while True:
    msg = read()
    if msg is None: break
    if msg.get("method") == "thread/start": emit({{"id":msg["id"],"result":{{"thread":{{"id":"thread-a"}}}}}})
    elif msg.get("method") == "turn/start":
        emit({{"id":msg["id"],"result":{{"turn":{{"id":"t-a"}}}}}})
        emit({{"id":"request-1","method":"item/{tipo}/requestApproval","params":{{"threadId":"thread-a","turnId":"t-a","itemId":"cmd-1","command":["echo","hi"],"cwd":"/tmp"}}}})
        answer = read()
        with open({respostas:?}, "w") as f: f.write(json.dumps(answer)+"\n")
        emit({{"method":"turn/completed","params":{{"threadId":"thread-a","turn":{{"id":"t-a","status":"completed"}}}}}})
"#,
            respostas = respostas.to_string_lossy()
        ),
    );
    let mut turno = Codex::new(script)
        .iniciar_turno(pedido(projeto(&dir), "executa", None))
        .expect("inicia");
    let aprovacao = match proximo(&mut turno).await.expect("sessão") {
        EventoProvedor::SessaoIdentificada(_) => {
            match proximo(&mut turno).await.expect("aprovação") {
                EventoProvedor::AprovacaoPendente {
                    aprovacao,
                    ferramenta,
                    ..
                } => {
                    assert_eq!(ferramenta, tipo);
                    aprovacao
                }
                outro => panic!("esperava aprovação, veio {outro:?}"),
            }
        }
        outro => panic!("esperava sessão, veio {outro:?}"),
    };
    assert_eq!(
        turno
            .decidir(&aprovacao, decisao)
            .await
            .expect("envia decisão"),
        ResultadoDecisao::Enviada
    );
    assert!(
        todos(&mut turno)
            .await
            .contains(&EventoProvedor::TurnoConcluido)
    );
    let respostas = jsonl(&respostas);
    assert_eq!(respostas[0]["id"], "request-1");
    assert_eq!(respostas[0]["result"]["decision"], esperado);
}

#[tokio::test]
async fn aprova_pedido_moderno_de_execucao_de_comando() {
    testar_decisao("commandExecution", Decisao::Aprovar, "accept").await;
}

#[tokio::test]
async fn recusa_pedido_moderno_de_execucao_de_comando() {
    testar_decisao("commandExecution", Decisao::Recusar, "decline").await;
}

#[tokio::test]
async fn retoma_thread_existente_com_thread_resume() {
    let dir = DirTemp::novo();
    let log = dir.caminho("metodos.jsonl");
    let script = app_server_falso(
        &dir,
        "codex-resume",
        &format!(
            r#"
{HANDSHAKE}
with open({log:?}, "w") as f:
    while True:
        msg=read()
        if msg is None: break
        f.write(json.dumps(msg)+"\n"); f.flush()
        if msg.get("method") == "thread/resume": emit({{"id":msg["id"],"result":{{"thread":{{"id":"thread-old"}}}}}})
        elif msg.get("method") == "turn/start":
            emit({{"id":msg["id"],"result":{{"turn":{{"id":"t-r"}}}}}})
            emit({{"method":"turn/completed","params":{{"threadId":"thread-old","turn":{{"id":"t-r","status":"completed"}}}}}})
"#,
            log = log.to_string_lossy()
        ),
    );
    let mut turno = Codex::new(script)
        .iniciar_turno(pedido(projeto(&dir), "continua", Some("thread-old")))
        .expect("inicia");
    assert!(
        todos(&mut turno)
            .await
            .contains(&EventoProvedor::TurnoConcluido)
    );
    let mensagens = jsonl(&log);
    assert!(mensagens.iter().any(|m| m["method"] == "thread/resume"
        && m["params"]["sandbox"] == "read-only"
        && m["params"]["threadId"] == "thread-old"));
    assert!(
        mensagens
            .iter()
            .any(|m| m["method"] == "turn/start" && m["params"]["threadId"] == "thread-old")
    );
}

#[tokio::test]
async fn interrompe_turno_ativo() {
    let dir = DirTemp::novo();
    let script = app_server_falso(
        &dir,
        "codex-interrupt",
        &format!(
            r#"
{HANDSHAKE}
while True:
    msg=read()
    if msg is None: break
    if msg.get("method")=="thread/start": emit({{"id":msg["id"],"result":{{"thread":{{"id":"thread-i"}}}}}})
    elif msg.get("method")=="turn/start": emit({{"id":msg["id"],"result":{{"turn":{{"id":"t-i"}}}}}})
    elif msg.get("method")=="turn/interrupt":
        emit({{"id":msg["id"],"result":{{}}}})
        emit({{"method":"turn/completed","params":{{"threadId":"thread-i","turn":{{"id":"t-i","status":"interrupted"}}}}}})
"#
        ),
    );
    let mut turno = Codex::new(script)
        .iniciar_turno(pedido(projeto(&dir), "aguarde", None))
        .expect("inicia");
    assert!(matches!(
        proximo(&mut turno).await,
        Some(EventoProvedor::SessaoIdentificada(_))
    ));
    turno.interromper().await.expect("interrompe");
    assert!(
        todos(&mut turno)
            .await
            .contains(&EventoProvedor::TurnoInterrompido)
    );
}

#[tokio::test]
async fn erro_json_rpc_do_servidor_vira_evento_de_falha() {
    let dir = DirTemp::novo();
    let script = app_server_falso(
        &dir,
        "codex-error",
        &format!(
            r#"
{HANDSHAKE}
while True:
    msg=read()
    if msg is None: break
    if msg.get("method")=="thread/start": emit({{"id":msg["id"],"error":{{"code":-32000,"message":"thread unavailable"}}}})
"#
        ),
    );
    let mut turno = Codex::new(script)
        .iniciar_turno(pedido(projeto(&dir), "falha", None))
        .expect("processo inicia");
    assert!(todos(&mut turno).await.iter().any(|evento|matches!(evento,EventoProvedor::TurnoFalhou{motivo} if motivo.contains("thread unavailable"))));
}

#[test]
fn erro_ao_lancar_executavel_e_reportado() {
    let caminho = PathBuf::from("/caminho/inexistente/codex-app-server");
    let resultado = Codex::new(caminho).iniciar_turno(pedido(PathBuf::from("."), "x", None));
    assert!(matches!(resultado, Err(ErroProvedor::Iniciar(_))));
}

#[tokio::test]
async fn decide_alteracoes_de_arquivo() {
    testar_decisao("fileChange", Decisao::Aprovar, "accept").await;
    testar_decisao("fileChange", Decisao::Recusar, "decline").await;
}

#[tokio::test]
async fn rejeita_resposta_invalida_na_inicializacao() {
    for linha in [
        "invalido",
        r#"{"id":999,"result":{}}"#,
        r#"{"id":1}"#,
        r#"{"id":1,"result":{}}"#,
        r#"{"id":1,"result":{"userAgent":"x"},"error":{}}"#,
        r#"{"jsonrpc":"1.0","id":1,"result":{"userAgent":"x"}}"#,
    ] {
        let dir = DirTemp::novo();
        let script = app_server_falso(
            &dir,
            "codex",
            &format!("input()\nprint('{linha}',flush=True)\ninput()\nimport time; time.sleep(15)"),
        );
        let mut turno = Codex::new(script)
            .iniciar_turno(pedido(projeto(&dir), "x", None))
            .expect("inicia");
        assert!(matches!(
            proximo(&mut turno).await,
            Some(EventoProvedor::TurnoFalhou { .. })
        ));
    }
}
