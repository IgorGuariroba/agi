//! Contrato entre `agi-daemon` e `agi-ui` (ADR 0010): JSON Lines sobre socket Unix.
//!
//! Cada linha é um envelope versionado `{"v":1,"dados":{...}}` terminado em `\n`.

use std::fmt;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

pub const VERSAO: u32 = 1;

/// Tipo que trafega no socket: [`Comando`] (UI → daemon) ou [`Evento`] (daemon → UI).
/// Selado: só os tipos do protocolo podem ser codificados.
pub trait Mensagem: Serialize + DeserializeOwned + selado::Selado {}

impl Mensagem for Comando {}
impl Mensagem for Evento {}
impl Mensagem for PedidoRecusado {}

/// Resposta privada ao remetente, sem alterar o histórico da Thread ativa.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PedidoRecusado {
    pub recusado: ComandoId,
    pub thread: ThreadId,
    pub motivo: String,
}

mod selado {
    pub trait Selado {}
    impl Selado for super::Comando {}
    impl Selado for super::Evento {}
    impl Selado for super::PedidoRecusado {}
}

#[derive(Serialize)]
struct EnvelopeSaida<'a, T> {
    v: u32,
    dados: &'a T,
}

#[derive(Deserialize)]
struct Cabecalho {
    v: u32,
}

#[derive(Deserialize)]
struct EnvelopeEntrada<T> {
    dados: T,
}

/// Codifica uma mensagem como uma linha JSON Lines, terminada em `\n`.
///
/// Devolve `Result` porque o serde não prova em tipo que a serialização é
/// infalível; quem chama decide o que fazer em vez de o protocolo entrar em pânico.
pub fn codificar<T: Mensagem>(mensagem: &T) -> Result<String, ErroProtocolo> {
    let envelope = EnvelopeSaida {
        v: VERSAO,
        dados: mensagem,
    };
    let mut linha = serde_json::to_string(&envelope)?;
    linha.push('\n');
    Ok(linha)
}

/// Decodifica uma linha. A versão é conferida antes do conteúdo, então uma
/// linha de outra versão é recusada mesmo que `dados` tenha outro formato.
pub fn decodificar<T: Mensagem>(linha: &str) -> Result<T, ErroProtocolo> {
    let Cabecalho { v } = serde_json::from_str(linha)?;
    if v != VERSAO {
        return Err(ErroProtocolo::VersaoIncompativel { recebida: v });
    }
    let EnvelopeEntrada { dados } = serde_json::from_str(linha)?;
    Ok(dados)
}

#[derive(Debug)]
pub enum ErroProtocolo {
    /// Linha que não é JSON, não tem o formato esperado ou não pôde ser serializada.
    Json(serde_json::Error),
    /// Envelope com versão diferente de [`VERSAO`].
    VersaoIncompativel { recebida: u32 },
}

impl fmt::Display for ErroProtocolo {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Json(e) => write!(f, "JSON do protocolo: {e}"),
            Self::VersaoIncompativel { recebida } => write!(
                f,
                "versão do protocolo incompatível: recebida {recebida}, esperada {VERSAO}"
            ),
        }
    }
}

impl std::error::Error for ErroProtocolo {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Json(e) => Some(e),
            Self::VersaoIncompativel { .. } => None,
        }
    }
}

impl From<serde_json::Error> for ErroProtocolo {
    fn from(e: serde_json::Error) -> Self {
        Self::Json(e)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Sequencia(pub u64);

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ThreadId(pub String);

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct AprovacaoId(pub String);

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ComandoId(pub String);

/// Níveis de esforço comuns aos dois provedores.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Esforco {
    Low,
    Medium,
    High,
}
impl Esforco {
    #[must_use]
    pub const fn nome(self) -> &'static str {
        match self {
            Self::Low => "low",
            Self::Medium => "medium",
            Self::High => "high",
        }
    }
}

/// UI → daemon.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "tipo", rename_all = "snake_case")]
pub enum Comando {
    /// Recebe histórico e eventos a partir da sequência informada.
    Assinar { desde: Sequencia },
    EnviarPedido {
        comando: ComandoId,
        thread: ThreadId,
        texto: String,
    },
    /// Envio configurável (M2.3). O comando legado permanece para versões anteriores da UI.
    EnviarPedidoConfigurado {
        comando: ComandoId,
        thread: ThreadId,
        texto: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        modelo: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        esforco: Option<Esforco>,
    },
    Decidir {
        comando: ComandoId,
        aprovacao: AprovacaoId,
        decisao: Decisao,
    },
    Interromper {
        comando: ComandoId,
        thread: ThreadId,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Decisao {
    Aprovar,
    Recusar,
}

/// daemon → UI. Sempre persistido antes de publicado.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Evento {
    pub seq: Sequencia,
    pub thread: ThreadId,
    #[serde(flatten)]
    pub corpo: CorpoEvento,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "tipo", rename_all = "snake_case")]
pub enum CorpoEvento {
    TurnoIniciado,
    TextoParcial {
        texto: String,
    },
    AprovacaoPendente {
        aprovacao: AprovacaoId,
        ferramenta: String,
        entrada: serde_json::Value,
    },
    /// Só a primeira decisão de cada aprovação vira evento (ADR 0010).
    AprovacaoDecidida {
        aprovacao: AprovacaoId,
        /// Comando que tomou a decisão, para rastrear quem decidiu.
        comando: ComandoId,
        decisao: Decisao,
    },
    AprovacaoCancelada {
        aprovacao: AprovacaoId,
    },
    TurnoConcluido,
    TurnoInterrompido,
    TurnoFalhou {
        motivo: String,
    },
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn evento_roundtrip_json_lines() {
        let ev = Evento {
            seq: Sequencia(7),
            thread: ThreadId("t1".into()),
            corpo: CorpoEvento::AprovacaoPendente {
                aprovacao: AprovacaoId("a1".into()),
                ferramenta: "Write".into(),
                entrada: serde_json::json!({"file_path": "x"}),
            },
        };
        let linha = serde_json::to_string(&ev).unwrap();
        assert!(!linha.contains('\n'));
        let volta: Evento = serde_json::from_str(&linha).unwrap();
        assert_eq!(volta.seq, Sequencia(7));
    }
}
