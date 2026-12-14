//! Seam: trait `Provedor` e adaptador `provedor::claude` contra um CLI Python
//! falso e determinístico em `DirTemp` (sem credenciais nem rede).
#![expect(
    clippy::expect_used,
    reason = "auxiliares de teste fora de #[test]; falhar com mensagem é o desejado"
)]

mod comum;

use std::collections::HashSet;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::time::Duration;

use agi_daemon::diario::{ProvedorId, SessaoCliId};
use agi_daemon::provedor::claude::Claude;
use agi_daemon::provedor::{
    ErroProvedor, EventoProvedor, PedidoTurno, Provedor, ResultadoDecisao, Turno, Uso,
};
use agi_protocolo::{AprovacaoId, Decisao};
use comum::DirTemp;
use serde_json::Value;

fn criar_cli_falso(dir: &DirTemp, nome: &str, corpo_python: &str) -> PathBuf {
    let caminho = dir.caminho(nome);
    let script = format!("#!/usr/bin/env python3\n{corpo_python}");
    std::fs::write(&caminho, script).expect("grava script falso");
    std::fs::set_permissions(&caminho, std::fs::Permissions::from_mode(0o700))
        .expect("marca executável");
    caminho
}

async fn proximo(turno: &mut Turno) -> Option<EventoProvedor> {
    tokio::time::timeout(Duration::from_secs(5), turno.proximo())
        .await
        .expect("evento do provedor dentro do prazo")
}

async fn coletar_todos(turno: &mut Turno) -> Vec<EventoProvedor> {
    let mut eventos = Vec::new();
    while let Some(ev) = proximo(turno).await {
        eventos.push(ev);
    }
    eventos
}

fn ler_linhas_json(caminho: &Path) -> Vec<Value> {
    let conteudo = std::fs::read_to_string(caminho).expect("lê registro JSON");
    conteudo
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| serde_json::from_str(l).expect("linha JSON válida"))
        .collect()
}

#[tokio::test]
async fn streaming_parcial_sem_duplicar_assistant_identifica_sessao_e_uso() {
    let dir = DirTemp::novo();
    let projeto = dir.caminho("projeto");
    std::fs::create_dir(&projeto).expect("cria projeto");
    let log_meta = dir.caminho("meta.json");
    let log_stdin = dir.caminho("stdin.jsonl");

    let script = criar_cli_falso(
        &dir,
        "claude-falso",
        &format!(
            r#"
import json, os, sys

with open({meta:?}, "w") as f:
    json.dump({{"argv": sys.argv[1:], "cwd": os.getcwd()}}, f)

linhas = [json.loads(sys.stdin.readline()), json.loads(sys.stdin.readline())]
with open({stdin:?}, "w") as f:
    for obj in linhas:
        f.write(json.dumps(obj) + "\n")

def emit(obj):
    print(json.dumps(obj), flush=True)

emit({{"type": "system", "subtype": "init", "session_id": "ses-1"}})
emit({{"type": "rate_limit_event", "session_id": "ses-1"}})
emit({{"type": "stream_event", "session_id": "ses-1", "event": {{"type": "message_start"}}}})
emit({{"type": "stream_event", "event": {{"type": "content_block_delta", "delta": {{"type": "thinking_delta", "thinking": "interno"}}}}}})
emit({{"type": "stream_event", "event": {{"type": "content_block_delta", "delta": {{"type": "text_delta", "text": "Olá, "}}}}}})
emit({{"type": "stream_event", "event": {{"type": "content_block_delta", "delta": {{"type": "text_delta", "text": "mundo!"}}}}}})
# Mensagem completa repetindo o mesmo texto do streaming: não pode duplicar.
emit({{"type": "assistant", "session_id": "ses-1", "message": {{"content": [{{"type": "text", "text": "Olá, mundo!"}}]}}}})
emit({{"type":"user","tool_use_result":{{"filePath":"a.rs","structuredPatch":[{{"lines":["-a","+b"]}}]}}}})
emit({{"type": "result", "subtype": "success", "is_error": False, "session_id": "ses-1", "usage": {{"input_tokens": 12, "output_tokens": 7}}}})
"#,
            meta = log_meta.to_string_lossy(),
            stdin = log_stdin.to_string_lossy(),
        ),
    );

    let provedor = Claude::padrao().com_binario(script);
    assert_eq!(provedor.id(), ProvedorId("claude".into()));

    let mut turno = provedor
        .iniciar_turno(PedidoTurno {
            permissao: agi_protocolo::Permissao::Padrao,
            anexos: Vec::new(),
            projeto: projeto.clone(),
            texto: "oi claude".into(),
            sessao: None,
            modelo: None,
            esforco: None,
        })
        .expect("inicia turno");

    let eventos = coletar_todos(&mut turno).await;
    assert_eq!(
        eventos,
        vec![
            EventoProvedor::SessaoIdentificada(SessaoCliId("ses-1".into())),
            EventoProvedor::TextoParcial("Olá, ".into()),
            EventoProvedor::TextoParcial("mundo!".into()),
            EventoProvedor::Diff("a.rs\n-a\n+b\n".into()),
            EventoProvedor::Uso(Uso {
                tokens_entrada: 12,
                tokens_saida: 7,
                janela: None,
                cache: None,
            }),
            EventoProvedor::TurnoConcluido,
        ]
    );

    let meta: Value =
        serde_json::from_str(&std::fs::read_to_string(log_meta).expect("meta")).expect("meta json");
    assert_eq!(
        meta["cwd"].as_str(),
        Some(projeto.to_string_lossy().as_ref())
    );
    let argv: Vec<&str> = meta["argv"]
        .as_array()
        .expect("argv")
        .iter()
        .map(|v| v.as_str().expect("str"))
        .collect();
    assert_eq!(
        argv,
        vec![
            "-p",
            "--input-format",
            "stream-json",
            "--output-format",
            "stream-json",
            "--verbose",
            "--include-partial-messages",
            "--permission-mode",
            "manual",
            "--permission-prompt-tool",
            "stdio",
        ]
    );

    let enviados = ler_linhas_json(&log_stdin);
    assert_eq!(enviados.len(), 2);
    assert_eq!(enviados[0]["type"], "control_request");
    assert_eq!(enviados[0]["request"]["subtype"], "initialize");
    assert_eq!(enviados[1]["type"], "user");
    assert_eq!(enviados[1]["message"]["role"], "user");
    assert_eq!(enviados[1]["message"]["content"], "oi claude");
}

#[tokio::test]
async fn assistant_sem_stream_event_ainda_entrega_texto() {
    let dir = DirTemp::novo();
    let script = criar_cli_falso(
        &dir,
        "claude-sem-stream",
        r#"
import json, sys
sys.stdin.readline()
sys.stdin.readline()
print(json.dumps({"type": "assistant", "message": {"content": [{"type": "text", "text": "resposta direta"}]}}), flush=True)
print(json.dumps({"type": "result", "subtype": "success", "is_error": False}), flush=True)
"#,
    );

    let provedor = Claude::padrao().com_binario(script);
    let mut turno = provedor
        .iniciar_turno(PedidoTurno {
            permissao: agi_protocolo::Permissao::Padrao,
            anexos: Vec::new(),
            projeto: dir.caminho("."),
            texto: "teste".into(),
            sessao: None,
            modelo: None,
            esforco: None,
        })
        .expect("inicia");

    let eventos = coletar_todos(&mut turno).await;
    assert_eq!(
        eventos,
        vec![
            EventoProvedor::TextoParcial("resposta direta".into()),
            EventoProvedor::TurnoConcluido,
        ]
    );
}

#[tokio::test]
async fn resume_e_modelo_passam_flags_na_linha_de_comando() {
    let dir = DirTemp::novo();
    let log_argv = dir.caminho("argv.json");
    let script = criar_cli_falso(
        &dir,
        "claude-flags",
        &format!(
            r#"
import json, sys
with open({argv:?}, "w") as f:
    json.dump(sys.argv[1:], f)
sys.stdin.readline()
sys.stdin.readline()
print(json.dumps({{"type": "result", "subtype": "success", "is_error": False}}), flush=True)
"#,
            argv = log_argv.to_string_lossy(),
        ),
    );

    let provedor = Claude::padrao().com_binario(script).com_modelo("haiku");
    let mut turno = provedor
        .iniciar_turno(PedidoTurno {
            permissao: agi_protocolo::Permissao::Edicao,
            anexos: Vec::new(),
            projeto: dir.caminho("."),
            texto: "continuar".into(),
            sessao: Some(SessaoCliId("ses-anterior".into())),
            modelo: Some("sonnet".into()),
            esforco: Some(agi_protocolo::Esforco::Medium),
        })
        .expect("inicia");

    let eventos = coletar_todos(&mut turno).await;
    assert_eq!(eventos, vec![EventoProvedor::TurnoConcluido]);

    let argv: Vec<String> =
        serde_json::from_str(&std::fs::read_to_string(&log_argv).expect("argv")).expect("json");
    assert!(
        argv.windows(2)
            .any(|w| w == ["--permission-mode", "acceptEdits"])
            && argv.windows(2).any(|w| w == ["--model", "sonnet"])
            && argv.windows(2).any(|w| w == ["--effort", "medium"]),
        "{argv:?}"
    );
    assert!(
        argv.windows(2).any(|w| w == ["--resume", "ses-anterior"]),
        "{argv:?}"
    );

    // Sem escolha no pedido, vale o Modelo configurado no Provedor.
    let mut turno = provedor
        .iniciar_turno(PedidoTurno {
            permissao: agi_protocolo::Permissao::Auto,
            anexos: Vec::new(),
            projeto: dir.caminho("."),
            texto: "padrão".into(),
            sessao: None,
            modelo: None,
            esforco: None,
        })
        .expect("inicia");
    coletar_todos(&mut turno).await;
    let argv: Vec<String> =
        serde_json::from_str(&std::fs::read_to_string(&log_argv).expect("argv")).expect("json");
    assert!(
        argv.windows(2).any(|w| w == ["--model", "haiku"]),
        "{argv:?}"
    );
    assert!(argv.windows(2).any(|w| w == ["--permission-mode", "auto"]));
    assert!(!argv.contains(&"--effort".to_owned()), "{argv:?}");
}

#[tokio::test]
async fn aprovar_envia_updated_input_uma_unica_vez_e_cria_arquivo() {
    let dir = DirTemp::novo();
    let projeto = dir.caminho("proj");
    std::fs::create_dir(&projeto).expect("cria projeto");
    let log_respostas = dir.caminho("respostas.jsonl");
    // O CLI só conclui depois que o teste reenviar as decisões: sem essa trava
    // o Turno pode encerrar antes e os reenvios virariam TurnoEncerrado.
    let liberar = dir.caminho("liberar");

    let script = criar_cli_falso(
        &dir,
        "claude-aprovar",
        &format!(
            r#"
import json, os, sys, time
sys.stdin.readline()
sys.stdin.readline()
print(json.dumps({{
    "type": "control_request",
    "request_id": "req-write-1",
    "request": {{
        "subtype": "can_use_tool",
        "tool_name": "Write",
        "input": {{"file_path": "criado.txt", "content": "ok"}},
        "tool_use_id": "tu-1"
    }}
}}), flush=True)

resp = json.loads(sys.stdin.readline())
with open({respostas:?}, "w") as f:
    f.write(json.dumps(resp) + "\n")

decisao = resp["response"]["response"]
if decisao["behavior"] == "allow":
    inp = decisao["updatedInput"]
    with open(inp["file_path"], "w") as f:
        f.write(inp["content"])
    while not os.path.exists({liberar:?}):
        time.sleep(0.01)
    print(json.dumps({{"type": "assistant", "message": {{"content": [{{"type": "text", "text": "DONE"}}]}}}}), flush=True)
print(json.dumps({{"type": "result", "subtype": "success", "is_error": False}}), flush=True)
"#,
            respostas = log_respostas.to_string_lossy(),
            liberar = liberar.to_string_lossy(),
        ),
    );

    let provedor = Claude::padrao().com_binario(script);
    let mut turno = provedor
        .iniciar_turno(PedidoTurno {
            permissao: agi_protocolo::Permissao::Padrao,
            anexos: Vec::new(),
            projeto: projeto.clone(),
            texto: "crie criado.txt".into(),
            sessao: None,
            modelo: None,
            esforco: None,
        })
        .expect("inicia");

    let aprovacao = match proximo(&mut turno).await.expect("pendencia") {
        EventoProvedor::AprovacaoPendente {
            aprovacao,
            ferramenta,
            entrada,
        } => {
            assert_eq!(ferramenta, "Write");
            assert_eq!(entrada["file_path"], "criado.txt");
            aprovacao
        }
        outro => panic!("esperava AprovacaoPendente, veio {outro:?}"),
    };

    assert_eq!(
        turno
            .decidir(&aprovacao, Decisao::Aprovar)
            .await
            .expect("aprova"),
        ResultadoDecisao::Enviada
    );
    // Reenvios (igual ou contrário) devolvem Repetida e não escrevem no CLI.
    assert_eq!(
        turno
            .decidir(&aprovacao, Decisao::Aprovar)
            .await
            .expect("repetida 1"),
        ResultadoDecisao::Repetida
    );
    assert_eq!(
        turno
            .decidir(&aprovacao, Decisao::Recusar)
            .await
            .expect("repetida 2"),
        ResultadoDecisao::Repetida
    );
    std::fs::write(&liberar, "").expect("libera o CLI");

    let restantes = coletar_todos(&mut turno).await;
    assert_eq!(
        restantes,
        vec![
            EventoProvedor::TextoParcial("DONE".into()),
            EventoProvedor::TurnoConcluido,
        ]
    );
    assert_eq!(
        std::fs::read_to_string(projeto.join("criado.txt")).expect("arquivo criado"),
        "ok"
    );

    verificar_unica_resposta_allow(&log_respostas);
}

fn verificar_unica_resposta_allow(log_respostas: &Path) {
    let respostas = ler_linhas_json(log_respostas);
    assert_eq!(respostas.len(), 1);
    assert_eq!(respostas[0]["type"], "control_response");
    assert_eq!(respostas[0]["response"]["subtype"], "success");
    assert_eq!(respostas[0]["response"]["request_id"], "req-write-1");
    assert_eq!(respostas[0]["response"]["response"]["behavior"], "allow");
    assert_eq!(
        respostas[0]["response"]["response"]["updatedInput"],
        serde_json::json!({"file_path": "criado.txt", "content": "ok"})
    );
}

#[tokio::test]
async fn recusar_envia_deny_e_mantem_arquivo_ausente() {
    let dir = DirTemp::novo();
    let projeto = dir.caminho("proj");
    std::fs::create_dir(&projeto).expect("cria projeto");
    let log_respostas = dir.caminho("respostas.jsonl");

    let script = criar_cli_falso(
        &dir,
        "claude-recusar",
        &format!(
            r#"
import json, sys
sys.stdin.readline()
sys.stdin.readline()
print(json.dumps({{
    "type": "control_request",
    "request_id": "req-deny-1",
    "request": {{
        "subtype": "can_use_tool",
        "tool_name": "Write",
        "input": {{"file_path": "proibido.txt", "content": "nao"}}
    }}
}}), flush=True)
resp = json.loads(sys.stdin.readline())
with open({respostas:?}, "w") as f:
    f.write(json.dumps(resp) + "\n")
if resp["response"]["response"]["behavior"] == "allow":
    open("proibido.txt", "w").write("nao")
print(json.dumps({{"type": "result", "subtype": "success", "is_error": False}}), flush=True)
"#,
            respostas = log_respostas.to_string_lossy(),
        ),
    );

    let provedor = Claude::padrao().com_binario(script);
    let mut turno = provedor
        .iniciar_turno(PedidoTurno {
            permissao: agi_protocolo::Permissao::Padrao,
            anexos: Vec::new(),
            projeto: projeto.clone(),
            texto: "crie proibido.txt".into(),
            sessao: None,
            modelo: None,
            esforco: None,
        })
        .expect("inicia");

    let aprovacao = match proximo(&mut turno).await.expect("pendencia") {
        EventoProvedor::AprovacaoPendente { aprovacao, .. } => aprovacao,
        outro => panic!("esperava AprovacaoPendente, veio {outro:?}"),
    };
    assert_eq!(
        turno
            .decidir(&aprovacao, Decisao::Recusar)
            .await
            .expect("recusa"),
        ResultadoDecisao::Enviada
    );

    assert_eq!(
        coletar_todos(&mut turno).await,
        vec![EventoProvedor::TurnoConcluido]
    );
    assert!(!projeto.join("proibido.txt").exists());

    let respostas = ler_linhas_json(&log_respostas);
    assert_eq!(respostas.len(), 1);
    assert_eq!(respostas[0]["response"]["response"]["behavior"], "deny");
    assert!(
        respostas[0]["response"]["response"]["message"]
            .as_str()
            .is_some_and(|m| !m.is_empty())
    );
}

#[tokio::test]
async fn interromper_durante_aprovacao_cancela_pendencia_e_encerra_turno() {
    let dir = DirTemp::novo();
    let log_interrupts = dir.caminho("interrupts.jsonl");

    let script = criar_cli_falso(
        &dir,
        "claude-interrupt",
        &format!(
            r#"
import json, sys
sys.stdin.readline()
sys.stdin.readline()
print(json.dumps({{
    "type": "control_request",
    "request_id": "req-1",
    "request": {{"subtype": "can_use_tool", "tool_name": "Bash", "input": {{"command": "sleep 99"}}}}
}}), flush=True)

msg = json.loads(sys.stdin.readline())
with open({log:?}, "w") as f:
    f.write(json.dumps(msg) + "\n")

if msg.get("request", {{}}).get("subtype") == "interrupt":
    print(json.dumps({{"type": "control_cancel_request", "request_id": "req-1"}}), flush=True)
    print(json.dumps({{"type": "result", "subtype": "error_during_execution", "is_error": True}}), flush=True)
"#,
            log = log_interrupts.to_string_lossy(),
        ),
    );

    let provedor = Claude::padrao().com_binario(script);
    let mut turno = provedor
        .iniciar_turno(PedidoTurno {
            permissao: agi_protocolo::Permissao::Padrao,
            anexos: Vec::new(),
            projeto: dir.caminho("."),
            texto: "rode comando".into(),
            sessao: None,
            modelo: None,
            esforco: None,
        })
        .expect("inicia");

    let aprovacao = match proximo(&mut turno).await.expect("pendencia") {
        EventoProvedor::AprovacaoPendente { aprovacao, .. } => aprovacao,
        outro => panic!("esperava AprovacaoPendente, veio {outro:?}"),
    };

    turno.interromper().await.expect("interrompe 1");
    // Segunda chamada é idempotente e não envia outro interrupt.
    let _ = turno.interromper().await;

    let eventos = coletar_todos(&mut turno).await;
    assert_eq!(
        eventos,
        vec![
            EventoProvedor::AprovacaoCancelada { aprovacao },
            EventoProvedor::TurnoInterrompido,
        ]
    );

    let interrupts = ler_linhas_json(&log_interrupts);
    assert_eq!(interrupts.len(), 1);
    assert_eq!(interrupts[0]["request"]["subtype"], "interrupt");
}

#[tokio::test]
async fn decidir_aprovacao_cancelada_pelo_cli_retorna_erro_sem_escrever() {
    let dir = DirTemp::novo();
    let script = criar_cli_falso(
        &dir,
        "claude-cancel-vivo",
        r#"
import json, sys
sys.stdin.readline()
sys.stdin.readline()
print(json.dumps({
    "type": "control_request",
    "request_id": "req-a",
    "request": {"subtype": "can_use_tool", "tool_name": "Write", "input": {"file_path": "a"}}
}), flush=True)
print(json.dumps({"type": "control_cancel_request", "request_id": "req-a"}), flush=True)
# Mantém o processo vivo até receber a decisão de uma segunda ferramenta.
print(json.dumps({
    "type": "control_request",
    "request_id": "req-b",
    "request": {"subtype": "can_use_tool", "tool_name": "Write", "input": {"file_path": "b"}}
}), flush=True)
sys.stdin.readline()
print(json.dumps({"type": "result", "subtype": "success", "is_error": False}), flush=True)
"#,
    );

    let provedor = Claude::padrao().com_binario(script);
    let mut turno = provedor
        .iniciar_turno(PedidoTurno {
            permissao: agi_protocolo::Permissao::Padrao,
            anexos: Vec::new(),
            projeto: dir.caminho("."),
            texto: "teste cancelamento".into(),
            sessao: None,
            modelo: None,
            esforco: None,
        })
        .expect("inicia");

    let apr_a = match proximo(&mut turno).await.expect("pendencia a") {
        EventoProvedor::AprovacaoPendente { aprovacao, .. } => aprovacao,
        outro => panic!("esperava AprovacaoPendente, veio {outro:?}"),
    };
    assert_eq!(
        proximo(&mut turno).await,
        Some(EventoProvedor::AprovacaoCancelada {
            aprovacao: apr_a.clone(),
        })
    );
    let apr_b = match proximo(&mut turno).await.expect("pendencia b") {
        EventoProvedor::AprovacaoPendente { aprovacao, .. } => aprovacao,
        outro => panic!("esperava AprovacaoPendente b, veio {outro:?}"),
    };

    let res = turno.decidir(&apr_a, Decisao::Aprovar).await;
    assert!(
        matches!(res, Err(ErroProvedor::AprovacaoCancelada)),
        "{res:?}"
    );

    turno
        .decidir(&apr_b, Decisao::Aprovar)
        .await
        .expect("aprova b");
    assert_eq!(
        coletar_todos(&mut turno).await,
        vec![EventoProvedor::TurnoConcluido]
    );
}

#[tokio::test]
async fn interromper_cli_travado_encerra_apos_prazo_e_cancela_aprovacao() {
    let dir = DirTemp::novo();
    let script = criar_cli_falso(
        &dir,
        "claude-travado",
        r#"
import json, sys, time
sys.stdin.readline()
sys.stdin.readline()
print(json.dumps({
    "type": "control_request",
    "request_id": "req-travado",
    "request": {"subtype": "can_use_tool", "tool_name": "Bash", "input": {"command": "hang"}}
}), flush=True)
# Ignora stdin e dorme muito além do prazo configurado.
time.sleep(30)
"#,
    );

    let provedor = Claude::padrao()
        .com_binario(script)
        .com_prazo_interrupcao(Duration::from_millis(100));
    let mut turno = provedor
        .iniciar_turno(PedidoTurno {
            permissao: agi_protocolo::Permissao::Padrao,
            anexos: Vec::new(),
            projeto: dir.caminho("."),
            texto: "trave".into(),
            sessao: None,
            modelo: None,
            esforco: None,
        })
        .expect("inicia");

    let aprovacao = match proximo(&mut turno).await.expect("pendencia") {
        EventoProvedor::AprovacaoPendente { aprovacao, .. } => aprovacao,
        outro => panic!("esperava AprovacaoPendente, veio {outro:?}"),
    };

    turno.interromper().await.expect("interrompe");
    let eventos = coletar_todos(&mut turno).await;
    assert_eq!(
        eventos,
        vec![
            EventoProvedor::AprovacaoCancelada { aprovacao },
            EventoProvedor::TurnoInterrompido,
        ]
    );
}

#[tokio::test]
async fn control_request_desconhecido_recebe_resposta_de_erro_sem_travar() {
    let dir = DirTemp::novo();
    let log_resp = dir.caminho("resp_desconhecida.jsonl");
    let script = criar_cli_falso(
        &dir,
        "claude-ctrl-desconhecido",
        &format!(
            r#"
import json, sys
sys.stdin.readline()
sys.stdin.readline()
print(json.dumps({{
    "type": "control_request",
    "request_id": "unk-1",
    "request": {{"subtype": "algo_desconhecido"}}
}}), flush=True)
resp = json.loads(sys.stdin.readline())
with open({resp:?}, "w") as f:
    f.write(json.dumps(resp) + "\n")
print(json.dumps({{"type": "result", "subtype": "success", "is_error": False}}), flush=True)
"#,
            resp = log_resp.to_string_lossy(),
        ),
    );

    let provedor = Claude::padrao().com_binario(script);
    let mut turno = provedor
        .iniciar_turno(PedidoTurno {
            permissao: agi_protocolo::Permissao::Padrao,
            anexos: Vec::new(),
            projeto: dir.caminho("."),
            texto: "teste".into(),
            sessao: None,
            modelo: None,
            esforco: None,
        })
        .expect("inicia");

    assert_eq!(
        coletar_todos(&mut turno).await,
        vec![EventoProvedor::TurnoConcluido]
    );

    let resps = ler_linhas_json(&log_resp);
    assert_eq!(resps.len(), 1);
    assert_eq!(resps[0]["type"], "control_response");
    assert_eq!(resps[0]["response"]["subtype"], "error");
    assert_eq!(resps[0]["response"]["request_id"], "unk-1");
}

#[tokio::test]
async fn result_com_erro_emite_turno_falhou() {
    let dir = DirTemp::novo();
    let script = criar_cli_falso(
        &dir,
        "claude-erro-result",
        r#"
import json, sys
sys.stdin.readline()
sys.stdin.readline()
print(json.dumps({
    "type": "result",
    "subtype": "error_during_execution",
    "is_error": True,
    "errors": ["falha simulada no turno"]
}), flush=True)
"#,
    );

    let provedor = Claude::padrao().com_binario(script);
    let mut turno = provedor
        .iniciar_turno(PedidoTurno {
            permissao: agi_protocolo::Permissao::Padrao,
            anexos: Vec::new(),
            projeto: dir.caminho("."),
            texto: "falhe".into(),
            sessao: None,
            modelo: None,
            esforco: None,
        })
        .expect("inicia");

    assert_eq!(
        coletar_todos(&mut turno).await,
        vec![EventoProvedor::TurnoFalhou {
            motivo: "falha simulada no turno".into(),
        }]
    );
}

#[tokio::test]
async fn saida_abrupta_sem_result_emite_turno_falhou_com_stderr() {
    let dir = DirTemp::novo();
    let script = criar_cli_falso(
        &dir,
        "claude-crash",
        r#"
import sys
sys.stderr.write("erro fatal no stderr\n")
sys.stderr.flush()
sys.exit(2)
"#,
    );

    let provedor = Claude::padrao().com_binario(script);
    let mut turno = provedor
        .iniciar_turno(PedidoTurno {
            permissao: agi_protocolo::Permissao::Padrao,
            anexos: Vec::new(),
            projeto: dir.caminho("."),
            texto: "morra".into(),
            sessao: None,
            modelo: None,
            esforco: None,
        })
        .expect("inicia");

    let eventos = coletar_todos(&mut turno).await;
    assert_eq!(eventos.len(), 1);
    match &eventos[0] {
        EventoProvedor::TurnoFalhou { motivo } => {
            assert!(motivo.contains('2'), "{motivo}");
            assert!(motivo.contains("erro fatal no stderr"), "{motivo}");
        }
        outro => panic!("esperava TurnoFalhou, veio {outro:?}"),
    }
}

#[tokio::test]
async fn stdout_invalido_falha_o_turno_e_cancela_aprovacao_pendente() {
    let dir = DirTemp::novo();
    let script = criar_cli_falso(
        &dir,
        "claude-lixo",
        r#"
import json, sys
sys.stdin.readline()
sys.stdin.readline()
print(json.dumps({
    "type": "control_request",
    "request_id": "req-antes-lixo",
    "request": {"subtype": "can_use_tool", "tool_name": "Write", "input": {}}
}), flush=True)
print("{nao e json valido", flush=True)
"#,
    );

    let provedor = Claude::padrao().com_binario(script);
    let mut turno = provedor
        .iniciar_turno(PedidoTurno {
            permissao: agi_protocolo::Permissao::Padrao,
            anexos: Vec::new(),
            projeto: dir.caminho("."),
            texto: "lixo".into(),
            sessao: None,
            modelo: None,
            esforco: None,
        })
        .expect("inicia");

    let aprovacao = match proximo(&mut turno).await.expect("pendencia") {
        EventoProvedor::AprovacaoPendente { aprovacao, .. } => aprovacao,
        outro => panic!("esperava AprovacaoPendente, veio {outro:?}"),
    };
    assert_eq!(
        proximo(&mut turno).await,
        Some(EventoProvedor::AprovacaoCancelada { aprovacao })
    );
    match proximo(&mut turno).await {
        Some(EventoProvedor::TurnoFalhou { motivo }) => {
            assert!(motivo.contains("JSON inválido"), "{motivo}");
        }
        outro => panic!("esperava TurnoFalhou, veio {outro:?}"),
    }
    assert_eq!(proximo(&mut turno).await, None);
}

#[tokio::test]
async fn binario_inexistente_falha_ao_iniciar() {
    let dir = DirTemp::novo();
    let provedor = Claude::padrao().com_binario(dir.caminho("nao-existe-claude"));
    let r = provedor.iniciar_turno(PedidoTurno {
        permissao: agi_protocolo::Permissao::Padrao,
        anexos: Vec::new(),
        projeto: dir.caminho("."),
        texto: "oi".into(),
        sessao: None,
        modelo: None,
        esforco: None,
    });
    assert!(matches!(r, Err(ErroProvedor::Iniciar(_))), "{r:?}");
}

#[tokio::test]
async fn decidir_aprovacao_desconhecida_retorna_erro_sem_escrever_no_cli() {
    let dir = DirTemp::novo();
    let log_respostas = dir.caminho("respostas.jsonl");
    let script = criar_cli_falso(
        &dir,
        "claude-desconhecida",
        &format!(
            r#"
import json, sys
sys.stdin.readline()
sys.stdin.readline()
print(json.dumps({{
    "type": "control_request",
    "request_id": "req-real",
    "request": {{"subtype": "can_use_tool", "tool_name": "Read", "input": {{"file_path": "a"}}}}
}}), flush=True)
resp = json.loads(sys.stdin.readline())
with open({respostas:?}, "w") as f:
    f.write(json.dumps(resp) + "\n")
print(json.dumps({{"type": "result", "subtype": "success", "is_error": False}}), flush=True)
"#,
            respostas = log_respostas.to_string_lossy(),
        ),
    );

    let provedor = Claude::padrao().com_binario(script);
    let mut turno = provedor
        .iniciar_turno(PedidoTurno {
            permissao: agi_protocolo::Permissao::Padrao,
            anexos: Vec::new(),
            projeto: dir.caminho("."),
            texto: "leia".into(),
            sessao: None,
            modelo: None,
            esforco: None,
        })
        .expect("inicia");

    let real = match proximo(&mut turno).await.expect("pendencia") {
        EventoProvedor::AprovacaoPendente { aprovacao, .. } => aprovacao,
        outro => panic!("esperava AprovacaoPendente, veio {outro:?}"),
    };

    let desconhecida = turno
        .decidir(&AprovacaoId("apr-inexistente".into()), Decisao::Aprovar)
        .await;
    assert!(
        matches!(desconhecida, Err(ErroProvedor::AprovacaoDesconhecida)),
        "{desconhecida:?}"
    );

    assert_eq!(
        turno.decidir(&real, Decisao::Aprovar).await.expect("real"),
        ResultadoDecisao::Enviada
    );
    assert_eq!(
        coletar_todos(&mut turno).await,
        vec![EventoProvedor::TurnoConcluido]
    );

    let resps = ler_linhas_json(&log_respostas);
    assert_eq!(resps.len(), 1);
    assert_eq!(resps[0]["response"]["request_id"], "req-real");
}

#[tokio::test]
async fn duas_aprovacoes_com_mesmo_request_id_em_turnos_diferentes_tem_ids_distintos() {
    let dir = DirTemp::novo();
    let script = criar_cli_falso(
        &dir,
        "claude-ids",
        r#"
import json, sys
sys.stdin.readline()
sys.stdin.readline()
print(json.dumps({
    "type": "control_request",
    "request_id": "mesmo-req-id",
    "request": {"subtype": "can_use_tool", "tool_name": "Write", "input": {}}
}), flush=True)
sys.stdin.readline()
print(json.dumps({"type": "result", "subtype": "success", "is_error": False}), flush=True)
"#,
    );

    let provedor = Claude::padrao().com_binario(script);
    let mut ids = HashSet::new();
    for _ in 0..2 {
        let mut turno = provedor
            .iniciar_turno(PedidoTurno {
                permissao: agi_protocolo::Permissao::Padrao,
                anexos: Vec::new(),
                projeto: dir.caminho("."),
                texto: "turno".into(),
                sessao: None,
                modelo: None,
                esforco: None,
            })
            .expect("inicia");
        let apr = match proximo(&mut turno).await.expect("pendencia") {
            EventoProvedor::AprovacaoPendente { aprovacao, .. } => aprovacao,
            outro => panic!("esperava AprovacaoPendente, veio {outro:?}"),
        };
        ids.insert(apr.clone());
        turno.decidir(&apr, Decisao::Aprovar).await.expect("aprova");
        assert_eq!(
            coletar_todos(&mut turno).await,
            vec![EventoProvedor::TurnoConcluido]
        );
    }
    assert_eq!(ids.len(), 2);
}

/// Processo vivo (nem ausente nem zumbi) segundo `/proc/<pid>/stat`.
fn processo_vivo(pid: u32) -> bool {
    std::fs::read_to_string(format!("/proc/{pid}/stat"))
        .ok()
        .and_then(|stat| {
            let depois = stat.rsplit_once(')')?.1;
            depois.split_whitespace().next().map(|s| s != "Z")
        })
        .unwrap_or(false)
}

async fn esperar_morte(pid: u32) -> bool {
    for _ in 0..50 {
        if !processo_vivo(pid) {
            return true;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    false
}

fn ler_pid(caminho: &Path) -> u32 {
    std::fs::read_to_string(caminho)
        .expect("lê pid do neto")
        .trim()
        .parse()
        .expect("pid numérico")
}

// Adversarial: um neto (ferramenta lançada pelo CLI) herda o stdout e o mantém
// aberto depois que o CLI morre. Sem vigiar a saída do processo, o Turno nunca
// veria EOF e ficaria preso para sempre.
#[tokio::test]
async fn cli_morre_com_neto_segurando_stdout_encerra_turno_e_mata_neto() {
    let dir = DirTemp::novo();
    let pid_neto = dir.caminho("neto.pid");
    let script = criar_cli_falso(
        &dir,
        "claude-neto",
        &format!(
            r#"
import subprocess, sys
p = subprocess.Popen(["sleep", "60"])
open({pid:?}, "w").write(str(p.pid))
sys.exit(3)
"#,
            pid = pid_neto.display().to_string()
        ),
    );

    let provedor = Claude::padrao()
        .com_binario(script)
        .com_prazo_interrupcao(Duration::from_millis(200));
    let mut turno = provedor
        .iniciar_turno(PedidoTurno {
            permissao: agi_protocolo::Permissao::Padrao,
            anexos: Vec::new(),
            projeto: dir.caminho("."),
            texto: "lance neto".into(),
            sessao: None,
            modelo: None,
            esforco: None,
        })
        .expect("inicia");

    let eventos = coletar_todos(&mut turno).await;
    assert!(
        matches!(eventos.as_slice(), [EventoProvedor::TurnoFalhou { motivo }] if motivo.contains('3')),
        "{eventos:?}"
    );
    assert!(
        esperar_morte(ler_pid(&pid_neto)).await,
        "neto do CLI sobreviveu ao fim do Turno"
    );
}

// Adversarial: interromper um CLI travado precisa encerrar também as
// ferramentas que ele lançou, não só o processo direto.
#[tokio::test]
async fn interromper_cli_travado_mata_grupo_de_processos() {
    let dir = DirTemp::novo();
    let pid_neto = dir.caminho("neto.pid");
    let script = criar_cli_falso(
        &dir,
        "claude-neto-travado",
        &format!(
            r#"
import json, subprocess, sys, time
sys.stdin.readline()
sys.stdin.readline()
p = subprocess.Popen(["sleep", "60"], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
open({pid:?}, "w").write(str(p.pid))
print(json.dumps({{"type": "system", "session_id": "s-neto"}}), flush=True)
time.sleep(30)
"#,
            pid = pid_neto.display().to_string()
        ),
    );

    let provedor = Claude::padrao()
        .com_binario(script)
        .com_prazo_interrupcao(Duration::from_millis(100));
    let mut turno = provedor
        .iniciar_turno(PedidoTurno {
            permissao: agi_protocolo::Permissao::Padrao,
            anexos: Vec::new(),
            projeto: dir.caminho("."),
            texto: "trave".into(),
            sessao: None,
            modelo: None,
            esforco: None,
        })
        .expect("inicia");

    assert_eq!(
        proximo(&mut turno).await,
        Some(EventoProvedor::SessaoIdentificada(SessaoCliId(
            "s-neto".into()
        )))
    );
    turno.interromper().await.expect("interrompe");
    let eventos = coletar_todos(&mut turno).await;
    assert_eq!(eventos, vec![EventoProvedor::TurnoInterrompido]);
    assert!(
        esperar_morte(ler_pid(&pid_neto)).await,
        "ferramenta lançada pelo CLI sobreviveu à interrupção"
    );
}

#[tokio::test]
async fn envia_imagem_documento_e_texto_como_blocos_nativos() {
    use agi_protocolo::Anexo;
    let dir = DirTemp::novo();
    let script = criar_cli_falso(
        &dir,
        "claude-anexos",
        r#"
import sys, json, base64
sys.stdin.readline()
c = json.loads(sys.stdin.readline())["message"]["content"]
assert c[0] == {"type":"text","text":"analise"}
assert c[1]["type"] == "image"
assert c[1]["source"] == {"type":"base64","media_type":"image/png","data":"iVBORw0KGgo="}
assert c[2]["type"] == "document"
assert c[2]["source"]["media_type"] == "application/pdf"
assert base64.b64decode(c[2]["source"]["data"]) == b"%PDF-1.7"
assert c[3]["type"] == "text" and "conteudo" in c[3]["text"]
print(json.dumps({"type":"result","subtype":"success","is_error":False}), flush=True)
"#,
    );
    let mut turno = Claude::padrao()
        .com_binario(script)
        .iniciar_turno(PedidoTurno {
            permissao: agi_protocolo::Permissao::Padrao,
            anexos: vec![
                Anexo::novo("foto.png".into(), b"\x89PNG\r\n\x1a\n").expect("png"),
                Anexo::novo("doc.pdf".into(), b"%PDF-1.7").expect("pdf"),
                Anexo::novo("nota.txt".into(), b"conteudo").expect("texto"),
            ],
            projeto: dir.caminho("."),
            texto: "analise".into(),
            sessao: None,
            modelo: None,
            esforco: None,
        })
        .expect("inicia");
    assert_eq!(
        coletar_todos(&mut turno).await,
        vec![EventoProvedor::TurnoConcluido]
    );
}

#[tokio::test]
async fn cota_do_claude_usa_instante_informado_pelo_cli() {
    let dir = DirTemp::novo();
    let script = criar_cli_falso(
        &dir,
        "quota",
        r#"
import sys
sys.stdin.readline()
sys.stdin.readline()
print('{"type":"rate_limit_event","rate_limit_info":{"status":"rejected","resetsAt":2000000000}}')
print('{"type":"result","subtype":"success","is_error":true,"result":"Limite semanal"}')
"#,
    );
    let mut turno = Claude::padrao()
        .com_binario(script)
        .iniciar_turno(PedidoTurno {
            permissao: agi_protocolo::Permissao::Padrao,
            anexos: vec![],
            projeto: dir.caminho("."),
            texto: "oi".into(),
            sessao: None,
            modelo: None,
            esforco: None,
        })
        .expect("turno");
    assert!(matches!(
        coletar_todos(&mut turno).await.last(),
        Some(EventoProvedor::LimiteAtingido {
            ate: 2_000_000_000,
            ..
        })
    ));
}
