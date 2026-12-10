//! Diário de eventos do daemon (ADR 0010): cada evento recebe a próxima
//! [`Sequencia`], e a UI reassina a partir da última que aplicou.
//!
//! Também guarda o estado de cada **Aprovação pendente**. Regras:
//! - só a primeira decisão vira evento, e só por [`Diario::decidir`]; anexar
//!   `AprovacaoDecidida` direto é recusado, para a regra não ser contornada;
//! - aprovação cancelada não aceita decisão;
//! - reanunciar um id de aprovação já visto é recusado: não reabre nem
//!   republica a pendência (uma chamada recriada no `--resume` tem id novo).

use std::collections::HashMap;
use std::fmt;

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
    estado: EstadoAprovacao,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum EstadoAprovacao {
    Pendente,
    Decidida,
    Cancelada,
}

/// Efeito de uma decisão aceita.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Resultado {
    /// Primeira decisão: virou evento `AprovacaoDecidida` com esta sequência.
    Registrada(Sequencia),
    /// A aprovação já tinha sido decidida; nada foi registrado.
    Repetida,
}

/// Decisão que não pode ser aplicada.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErroDecisao {
    /// Nenhum `AprovacaoPendente` com esse id passou pelo diário.
    AprovacaoDesconhecida,
    /// A aprovação foi cancelada (ex.: Turno interrompido) antes de ser decidida.
    AprovacaoCancelada,
}

#[derive(Debug)]
pub enum ErroDiario {
    Decisao(ErroDecisao),
    /// `AprovacaoDecidida` só entra pelo [`Diario::decidir`].
    DecisaoSoPorDecidir,
    /// `AprovacaoPendente` com um id que o diário já conhece.
    PendenciaRepetida,
}

impl fmt::Display for ErroDiario {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Decisao(ErroDecisao::AprovacaoDesconhecida) => {
                write!(f, "aprovação desconhecida")
            }
            Self::Decisao(ErroDecisao::AprovacaoCancelada) => write!(f, "aprovação cancelada"),
            Self::DecisaoSoPorDecidir => {
                write!(f, "decisão de aprovação só pode ser registrada por decidir")
            }
            Self::PendenciaRepetida => write!(f, "aprovação pendente já anunciada"),
        }
    }
}

impl std::error::Error for ErroDiario {}

impl From<ErroDecisao> for ErroDiario {
    fn from(e: ErroDecisao) -> Self {
        Self::Decisao(e)
    }
}

impl Diario {
    /// Diário só em memória.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Anexa um evento com a próxima sequência (a primeira é 1).
    pub fn anexar(
        &mut self,
        thread: ThreadId,
        corpo: CorpoEvento,
    ) -> Result<Sequencia, ErroDiario> {
        match &corpo {
            CorpoEvento::AprovacaoDecidida { .. } => return Err(ErroDiario::DecisaoSoPorDecidir),
            CorpoEvento::AprovacaoPendente { aprovacao, .. }
                if self.aprovacoes.contains_key(aprovacao) =>
            {
                return Err(ErroDiario::PendenciaRepetida);
            }
            _ => {}
        }
        Ok(self.registrar(thread, corpo))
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
    ) -> Result<Resultado, ErroDiario> {
        let estado = self
            .aprovacoes
            .get(aprovacao)
            .ok_or(ErroDecisao::AprovacaoDesconhecida)?;
        match estado.estado {
            EstadoAprovacao::Decidida => Ok(Resultado::Repetida),
            EstadoAprovacao::Cancelada => Err(ErroDecisao::AprovacaoCancelada.into()),
            EstadoAprovacao::Pendente => {
                let thread = estado.thread.clone();
                let seq = self.registrar(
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
    }

    fn registrar(&mut self, thread: ThreadId, corpo: CorpoEvento) -> Sequencia {
        let evento = Evento {
            seq: Sequencia(self.ultima + 1),
            thread,
            corpo,
        };
        self.aplicar(evento)
    }

    /// Aplica um evento já validado ao estado em memória.
    fn aplicar(&mut self, evento: Evento) -> Sequencia {
        match &evento.corpo {
            CorpoEvento::AprovacaoPendente { aprovacao, .. } => {
                self.aprovacoes.insert(
                    aprovacao.clone(),
                    Aprovacao {
                        thread: evento.thread.clone(),
                        estado: EstadoAprovacao::Pendente,
                    },
                );
            }
            CorpoEvento::AprovacaoDecidida { aprovacao, .. } => {
                self.mudar_estado(aprovacao, EstadoAprovacao::Decidida);
            }
            CorpoEvento::AprovacaoCancelada { aprovacao } => {
                self.mudar_estado(aprovacao, EstadoAprovacao::Cancelada);
            }
            _ => {}
        }
        self.ultima = evento.seq.0;
        let seq = evento.seq;
        self.eventos.push(evento);
        seq
    }

    /// Só uma aprovação pendente muda de estado: decidida ou cancelada é final.
    fn mudar_estado(&mut self, aprovacao: &AprovacaoId, novo: EstadoAprovacao) {
        if let Some(a) = self.aprovacoes.get_mut(aprovacao)
            && a.estado == EstadoAprovacao::Pendente
        {
            a.estado = novo;
        }
    }
}
