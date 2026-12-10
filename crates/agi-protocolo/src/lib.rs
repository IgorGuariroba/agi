//! Contrato entre `agi-daemon` e `agi-ui` (ADR 0010): JSON Lines sobre socket Unix.

use serde::{Deserialize, Serialize};

pub const VERSAO: u32 = 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Sequencia(pub u64);

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ThreadId(pub String);

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct AprovacaoId(pub String);

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ComandoId(pub String);

/// UI → daemon.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "tipo", rename_all = "snake_case")]
pub enum Comando {
    /// Recebe histórico e eventos a partir da sequência informada.
    Assinar { desde: Sequencia },
    EnviarPedido {
        comando: ComandoId,
        thread: ThreadId,
        texto: String,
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
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Evento {
    pub seq: Sequencia,
    pub thread: ThreadId,
    #[serde(flatten)]
    pub corpo: CorpoEvento,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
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
    AprovacaoDecidida {
        aprovacao: AprovacaoId,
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
