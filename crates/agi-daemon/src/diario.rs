//! Diário de eventos do daemon (ADR 0010): cada evento recebe a próxima
//! [`Sequencia`], e a UI reassina a partir da última que aplicou.
//!
//! Também guarda o estado de cada **Aprovação pendente**, para que só a
//! primeira decisão vire evento.

use std::collections::HashMap;

use agi_protocolo::{AprovacaoId, ComandoId, CorpoEvento, Decisao, Evento, Sequencia, ThreadId};

#[derive(Debug, Default)]
pub struct Diario {
    eventos: Vec<Evento>,
    ultima: u64,
    aprovacoes: HashMap<AprovacaoId, Aprovacao>,
}

#[derive(Debug)]
struct Aprovacao {
    thread: ThreadId,
    decidida: bool,
}

/// Efeito de uma decisão aceita.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Resultado {
    /// Primeira decisão: virou evento `AprovacaoDecidida` com esta sequência.
    Registrada(Sequencia),
    /// A aprovação já tinha sido decidida; nada foi registrado.
    Repetida,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErroDecisao {
    /// Nenhum `AprovacaoPendente` com esse id passou pelo diário.
    AprovacaoDesconhecida,
}

impl Diario {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Anexa um evento com a próxima sequência (a primeira é 1).
    /// Um `AprovacaoPendente` passa a aceitar uma decisão; reanunciar um id
    /// já conhecido não reabre a decisão.
    pub fn anexar(&mut self, thread: ThreadId, corpo: CorpoEvento) -> Sequencia {
        if let CorpoEvento::AprovacaoPendente { aprovacao, .. } = &corpo {
            self.aprovacoes
                .entry(aprovacao.clone())
                .or_insert_with(|| Aprovacao {
                    thread: thread.clone(),
                    decidida: false,
                });
        }
        self.ultima += 1;
        let seq = Sequencia(self.ultima);
        self.eventos.push(Evento { seq, thread, corpo });
        seq
    }

    /// Replay de `Assinar { desde }`: eventos com sequência maior que `seq`, em ordem.
    #[must_use]
    pub fn desde(&self, seq: Sequencia) -> Vec<Evento> {
        self.eventos
            .iter()
            .filter(|e| e.seq.0 > seq.0)
            .cloned()
            .collect()
    }

    /// Registra a decisão de uma aprovação. Só a primeira vale (ADR 0010):
    /// as seguintes, com qualquer comando ou decisão, são [`Resultado::Repetida`].
    pub fn decidir(
        &mut self,
        comando: ComandoId,
        aprovacao: &AprovacaoId,
        decisao: Decisao,
    ) -> Result<Resultado, ErroDecisao> {
        let estado = self
            .aprovacoes
            .get_mut(aprovacao)
            .ok_or(ErroDecisao::AprovacaoDesconhecida)?;
        if estado.decidida {
            return Ok(Resultado::Repetida);
        }
        estado.decidida = true;
        let thread = estado.thread.clone();
        let seq = self.anexar(
            thread,
            CorpoEvento::AprovacaoDecidida {
                aprovacao: aprovacao.clone(),
                comando,
                decisao,
            },
        );
        Ok(Resultado::Registrada(seq))
    }
}
