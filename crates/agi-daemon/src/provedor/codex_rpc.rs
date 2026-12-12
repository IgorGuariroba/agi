//! Construção e classificação de mensagens JSON-RPC 2.0 do Codex app-server.
//!
//! O transporte do app-server usa uma mensagem JSON por linha em stdio. Este
//! módulo mantém o formato comum separado do ator que dirigirá o processo.

use serde_json::{Value, json};

/// Monta um pedido JSON-RPC com `id`, método e parâmetros.
#[must_use]
pub fn pedido(id: impl Into<Value>, metodo: &str, parametros: Value) -> Value {
    let mut msg = notificacao(metodo, Some(parametros));
    msg["id"] = id.into();
    msg
}

/// Monta uma notificação JSON-RPC (sem `id` nem resposta esperada).
#[must_use]
pub fn notificacao(metodo: &str, parametros: Option<Value>) -> Value {
    let mut mensagem = json!({"jsonrpc": "2.0", "method": metodo});
    if let Some(parametros) = parametros {
        mensagem["params"] = parametros;
    }
    mensagem
}

/// Monta resposta de sucesso para um pedido iniciado pelo app-server.
#[must_use]
pub fn resposta(id: Value, resultado: Value) -> Value {
    let mut msg = json!({"jsonrpc": "2.0"});
    msg["id"] = id;
    msg["result"] = resultado;
    msg
}

/// Monta resposta de erro JSON-RPC para um pedido não suportado.
#[must_use]
pub fn erro(id: Value, codigo: i64, mensagem: &str) -> Value {
    let mut msg = json!({"jsonrpc": "2.0", "error": {"code": codigo, "message": mensagem}});
    msg["id"] = id;
    msg
}

/// Monta a decisão de aprovação usada pelos métodos atuais do app-server.
#[must_use]
pub fn resposta_aprovacao(id: Value, aceitar: bool) -> Value {
    resposta(
        id,
        json!({"decision": if aceitar { "accept" } else { "decline" }}),
    )
}

/// Indica se uma mensagem recebida é pedido do servidor (tem método e id).
#[must_use]
pub fn eh_pedido_servidor(mensagem: &Value) -> bool {
    mensagem.get("method").is_some_and(Value::is_string) && mensagem.get("id").is_some()
}

/// Apenas os métodos que aceitam a resposta moderna accept/decline.
#[must_use]
pub fn eh_pedido_aprovacao(metodo: &str) -> bool {
    matches!(
        metodo,
        "item/fileChange/requestApproval" | "item/commandExecution/requestApproval"
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn constroi_pedido_com_id_metodo_e_parametros() {
        assert_eq!(
            pedido(7, "thread/start", json!({"cwd": "/tmp"})),
            json!({"jsonrpc":"2.0", "id":7, "method":"thread/start", "params":{"cwd":"/tmp"}})
        );
    }

    #[test]
    fn notificacao_nao_inclui_id_e_omite_parametros_ausentes() {
        assert_eq!(
            notificacao("initialized", None),
            json!({"jsonrpc":"2.0", "method":"initialized"})
        );
        assert_eq!(
            notificacao("event", Some(json!({"x": 1}))),
            json!({"jsonrpc":"2.0", "method":"event", "params":{"x":1}})
        );
    }

    #[test]
    fn monta_respostas_de_sucesso_erro_e_aprovacao() {
        assert_eq!(
            resposta(json!("r"), json!({"ok": true})),
            json!({"jsonrpc":"2.0", "id":"r", "result":{"ok":true}})
        );
        assert_eq!(
            erro(json!(4), -32601, "unsupported"),
            json!({"jsonrpc":"2.0", "id":4, "error":{"code":-32601, "message":"unsupported"}})
        );
        assert_eq!(
            resposta_aprovacao(json!(5), true)["result"]["decision"],
            "accept"
        );
        assert_eq!(
            resposta_aprovacao(json!(6), false)["result"]["decision"],
            "decline"
        );
    }

    #[test]
    fn classifica_pedidos_servidor_e_metodos_de_aprovacao() {
        assert!(eh_pedido_servidor(
            &json!({"id": 1, "method": "approval", "params": {}})
        ));
        assert!(!eh_pedido_servidor(&json!({"method": "initialized"})));
        assert!(eh_pedido_aprovacao("item/fileChange/requestApproval"));
        assert!(eh_pedido_aprovacao("item/commandExecution/requestApproval"));
        assert!(!eh_pedido_aprovacao("execCommandApproval"));
        assert!(!eh_pedido_aprovacao("item/permissions/requestApproval"));
        assert!(!eh_pedido_aprovacao("thread/start"));
    }
}
