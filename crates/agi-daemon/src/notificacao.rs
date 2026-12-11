//! Notificação desktop de **Aprovação pendente** quando nenhuma UI está
//! conectada (Marco 1, M1.7). Dirige o `notify-send` instalado, como os
//! **Agentes** e **Canais** são dirigidos por CLIs externas (ADR 0007).

use std::fmt;
use std::path::PathBuf;
use std::process::Stdio;
use std::time::Duration;

use agi_protocolo::ThreadId;
use serde_json::Value;
use tokio::process::Command;

/// Prazo para o `notify-send` terminar antes de ser abandonado.
const PRAZO_NOTIFICADOR: Duration = Duration::from_secs(10);
const LIMITE_RESUMO: usize = 120;

/// O que a notificação de uma **Aprovação pendente** mostra.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AvisoAprovacao {
    pub thread: ThreadId,
    pub ferramenta: String,
    /// Resumo curto da entrada da ferramenta (caminho, comando...).
    pub resumo: String,
}

impl AvisoAprovacao {
    #[must_use]
    pub fn novo(thread: ThreadId, ferramenta: String, entrada: &Value) -> Self {
        Self {
            thread,
            ferramenta,
            resumo: resumir_entrada(entrada),
        }
    }

    #[must_use]
    pub fn titulo(&self) -> String {
        format!("AGI: aprovação pendente ({})", self.ferramenta)
    }

    #[must_use]
    pub fn corpo(&self) -> String {
        if self.resumo.is_empty() {
            format!("Thread {}", self.thread.0)
        } else {
            format!("Thread {}: {}", self.thread.0, self.resumo)
        }
    }
}

/// Destino das notificações do daemon. Não pode bloquear o **Turno**.
pub trait Notificador: fmt::Debug + Send + Sync {
    fn aprovacao_pendente(&self, aviso: AvisoAprovacao);
}

/// Não notifica (padrão nos testes e sem sessão gráfica).
#[derive(Debug, Default, Clone, Copy)]
pub struct SemNotificacao;

impl Notificador for SemNotificacao {
    fn aprovacao_pendente(&self, _aviso: AvisoAprovacao) {}
}

/// Notificação pelo `notify-send` (libnotify) da sessão do usuário.
#[derive(Debug, Clone)]
pub struct NotifySend {
    binario: PathBuf,
}

impl Default for NotifySend {
    fn default() -> Self {
        Self {
            binario: PathBuf::from("notify-send"),
        }
    }
}

impl NotifySend {
    #[must_use]
    pub fn com_binario(binario: impl Into<PathBuf>) -> Self {
        Self {
            binario: binario.into(),
        }
    }
}

impl Notificador for NotifySend {
    fn aprovacao_pendente(&self, aviso: AvisoAprovacao) {
        let mut cmd = Command::new(&self.binario);
        cmd.args([
            "--app-name=AGI",
            "--urgency=critical",
            "--icon=dialog-question",
            "--",
            &aviso.titulo(),
            &aviso.corpo(),
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .kill_on_drop(true);
        match cmd.spawn() {
            Ok(mut filho) => {
                tokio::spawn(async move {
                    match tokio::time::timeout(PRAZO_NOTIFICADOR, filho.wait()).await {
                        Ok(Ok(status)) if status.success() => {}
                        Ok(Ok(status)) => eprintln!("notify-send terminou com {status}"),
                        Ok(Err(e)) => eprintln!("falha ao aguardar notify-send: {e}"),
                        Err(_) => eprintln!("notify-send não terminou no prazo"),
                    }
                });
            }
            Err(e) => eprintln!("falha ao lançar notify-send: {e}"),
        }
    }
}

/// Campo que melhor descreve a entrada de ferramentas conhecidas, ou o JSON
/// compacto, truncado em [`LIMITE_RESUMO`] caracteres.
fn resumir_entrada(entrada: &Value) -> String {
    let campo = ["command", "file_path", "path", "url", "pattern"]
        .iter()
        .find_map(|chave| entrada.get(chave).and_then(Value::as_str));
    let texto = match campo {
        Some(t) => t.to_owned(),
        None if entrada.is_null() => String::new(),
        None if entrada.as_object().is_some_and(serde_json::Map::is_empty) => String::new(),
        None => entrada.to_string(),
    };
    let linha = texto.split_whitespace().collect::<Vec<_>>().join(" ");
    if linha.chars().count() <= LIMITE_RESUMO {
        return linha;
    }
    let prefixo: String = linha.chars().take(LIMITE_RESUMO).collect();
    format!("{prefixo}…")
}

#[cfg(test)]
mod testes {
    use super::*;
    use serde_json::json;

    fn aviso(entrada: &Value) -> AvisoAprovacao {
        AvisoAprovacao::novo(ThreadId("t1".into()), "Bash".into(), entrada)
    }

    #[test]
    fn resumo_prefere_campo_conhecido_e_compacta_espacos() {
        assert_eq!(
            aviso(&json!({"command": "ls\n  -la", "description": "x"})).resumo,
            "ls -la"
        );
        assert_eq!(
            aviso(&json!({"file_path": "a.txt", "content": "y"})).resumo,
            "a.txt"
        );
    }

    #[test]
    fn resumo_de_entrada_desconhecida_vazia_ou_longa() {
        assert_eq!(aviso(&json!({"x": 1})).resumo, r#"{"x":1}"#);
        assert_eq!(aviso(&json!({})).resumo, "");
        assert_eq!(aviso(&Value::Null).resumo, "");
        let longo = aviso(&json!({"command": "a".repeat(500)})).resumo;
        assert_eq!(longo.chars().count(), LIMITE_RESUMO + 1);
        assert!(longo.ends_with('…'));
    }

    #[test]
    fn titulo_e_corpo() {
        let a = aviso(&json!({"command": "rm x"}));
        assert_eq!(a.titulo(), "AGI: aprovação pendente (Bash)");
        assert_eq!(a.corpo(), "Thread t1: rm x");
        assert_eq!(aviso(&json!({})).corpo(), "Thread t1");
    }
}
