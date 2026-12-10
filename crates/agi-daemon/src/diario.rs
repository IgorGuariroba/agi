//! Diário de eventos do daemon (ADR 0010): cada evento recebe a próxima
//! [`Sequencia`], e a UI reassina a partir da última que aplicou.
//!
//! Persistência: [`Diario::abrir`] grava cada evento como uma linha JSON Lines
//! (envelope do protocolo) num arquivo só de acréscimo, antes de o evento
//! existir em memória, e relê o arquivo ao abrir. A linha é entregue ao kernel
//! (sobrevive à queda do daemon), sem `fsync` por evento; durabilidade contra
//! queda de energia e o histórico de longo prazo ficam com o SQLite (M1.2, ADR 0008).
//!
//! Também guarda o estado de cada **Aprovação pendente**. Regras:
//! - só a primeira decisão vira evento, e só por [`Diario::decidir`]; anexar
//!   `AprovacaoDecidida` direto é recusado, para a regra não ser contornada;
//! - aprovação cancelada não aceita decisão; cancelar só vale para aprovação
//!   pendente e na Thread dela;
//! - reanunciar um id de aprovação já visto é recusado: não reabre nem
//!   republica a pendência (uma chamada recriada no `--resume` tem id novo).

use std::collections::HashMap;
use std::fmt;
use std::fs::{File, OpenOptions};
use std::io::{self, Read, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;

use agi_protocolo::{
    AprovacaoId, ComandoId, CorpoEvento, Decisao, ErroProtocolo, Evento, Sequencia, ThreadId,
    codificar, decodificar,
};

#[derive(Debug, Default)]
pub struct Diario {
    eventos: Vec<Evento>,
    ultima: u64,
    aprovacoes: HashMap<AprovacaoId, Aprovacao>,
    arquivo: Option<Arquivo>,
}

#[derive(Debug)]
struct Arquivo {
    arquivo: File,
    /// Tamanho até a última linha completa, para desfazer escrita parcial.
    tamanho: u64,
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

/// Cancelamento que não pode ser aplicado (nada é gravado nem publicado).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErroCancelamento {
    AprovacaoDesconhecida,
    /// Decidida é final: cancelar depois não muda nada.
    JaDecidida,
    JaCancelada,
    /// O cancelamento veio de outra Thread que não a da aprovação.
    ThreadErrada,
}

#[derive(Debug)]
pub enum ErroDiario {
    Io(io::Error),
    Protocolo(ErroProtocolo),
    /// Linha completa do arquivo que não é um evento válido na sequência.
    Corrompido {
        linha: usize,
        motivo: String,
    },
    Decisao(ErroDecisao),
    Cancelamento(ErroCancelamento),
    /// `AprovacaoDecidida` só entra pelo [`Diario::decidir`].
    DecisaoSoPorDecidir,
    /// `AprovacaoPendente` com um id que o diário já conhece.
    PendenciaRepetida,
}

impl fmt::Display for ErroDiario {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(e) => write!(f, "E/S do diário: {e}"),
            Self::Protocolo(e) => write!(f, "{e}"),
            Self::Corrompido { linha, motivo } => {
                write!(f, "diário corrompido na linha {linha}: {motivo}")
            }
            Self::Decisao(ErroDecisao::AprovacaoDesconhecida) => {
                write!(f, "aprovação desconhecida")
            }
            Self::Decisao(ErroDecisao::AprovacaoCancelada) => write!(f, "aprovação cancelada"),
            Self::Cancelamento(e) => write!(f, "cancelamento recusado: {e:?}"),
            Self::DecisaoSoPorDecidir => {
                write!(f, "decisão de aprovação só pode ser registrada por decidir")
            }
            Self::PendenciaRepetida => write!(f, "aprovação pendente já anunciada"),
        }
    }
}

impl std::error::Error for ErroDiario {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(e) => Some(e),
            Self::Protocolo(e) => Some(e),
            _ => None,
        }
    }
}

impl From<io::Error> for ErroDiario {
    fn from(e: io::Error) -> Self {
        Self::Io(e)
    }
}

impl From<ErroProtocolo> for ErroDiario {
    fn from(e: ErroProtocolo) -> Self {
        Self::Protocolo(e)
    }
}

impl From<ErroCancelamento> for ErroDiario {
    fn from(e: ErroCancelamento) -> Self {
        Self::Cancelamento(e)
    }
}

impl From<ErroDecisao> for ErroDiario {
    fn from(e: ErroDecisao) -> Self {
        Self::Decisao(e)
    }
}

impl Diario {
    /// Diário só em memória (testes; nada sobrevive ao processo).
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Abre (ou cria, com permissão 0600) o arquivo do diário e reconstrói
    /// eventos, sequência e estado das aprovações. Uma última linha sem `\n`
    /// (queda no meio da escrita) é descartada e truncada; uma linha completa
    /// vazia, inválida ou fora de sequência é [`ErroDiario::Corrompido`].
    pub fn abrir(caminho: &Path) -> Result<Self, ErroDiario> {
        let mut arquivo = OpenOptions::new()
            .read(true)
            .append(true)
            .create(true)
            .mode(0o600)
            .open(caminho)?;
        let mut bytes = Vec::new();
        arquivo.read_to_end(&mut bytes)?;
        let completas = bytes.iter().rposition(|&b| b == b'\n').map_or(0, |i| i + 1);
        let tamanho = u64::try_from(completas).map_err(io::Error::other)?;
        if completas < bytes.len() {
            arquivo.set_len(tamanho)?;
        }

        let mut diario = Self::new();
        // Cada trecho termina em `\n`; só o resto sem `\n` (já truncado) fica de fora.
        for (i, trecho) in bytes[..completas]
            .split_inclusive(|&b| b == b'\n')
            .enumerate()
        {
            let numero = i + 1;
            let corrompido = |motivo: String| ErroDiario::Corrompido {
                linha: numero,
                motivo,
            };
            let linha = trecho.strip_suffix(b"\n").unwrap_or(trecho);
            if linha.is_empty() {
                return Err(corrompido("linha vazia".into()));
            }
            let texto = std::str::from_utf8(linha).map_err(|e| corrompido(e.to_string()))?;
            let evento: Evento = decodificar(texto).map_err(|e| corrompido(e.to_string()))?;
            if evento.seq.0 != diario.ultima + 1 {
                return Err(corrompido(format!(
                    "sequência {} depois de {}",
                    evento.seq.0, diario.ultima
                )));
            }
            diario.aplicar(evento);
        }
        diario.arquivo = Some(Arquivo { arquivo, tamanho });
        Ok(diario)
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
            CorpoEvento::AprovacaoCancelada { aprovacao } => {
                self.validar_cancelamento(&thread, aprovacao)?;
            }
            _ => {}
        }
        self.registrar(thread, corpo)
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
                )?;
                Ok(Resultado::Registrada(seq))
            }
        }
    }

    fn validar_cancelamento(
        &self,
        thread: &ThreadId,
        aprovacao: &AprovacaoId,
    ) -> Result<(), ErroCancelamento> {
        let a = self
            .aprovacoes
            .get(aprovacao)
            .ok_or(ErroCancelamento::AprovacaoDesconhecida)?;
        if &a.thread != thread {
            return Err(ErroCancelamento::ThreadErrada);
        }
        match a.estado {
            EstadoAprovacao::Pendente => Ok(()),
            EstadoAprovacao::Decidida => Err(ErroCancelamento::JaDecidida),
            EstadoAprovacao::Cancelada => Err(ErroCancelamento::JaCancelada),
        }
    }

    /// Grava (se houver arquivo) e só então aplica: persistido antes de publicado.
    fn registrar(&mut self, thread: ThreadId, corpo: CorpoEvento) -> Result<Sequencia, ErroDiario> {
        let evento = Evento {
            seq: Sequencia(self.ultima + 1),
            thread,
            corpo,
        };
        if let Some(a) = self.arquivo.as_mut() {
            a.gravar(&codificar(&evento)?)?;
        }
        Ok(self.aplicar(evento))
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

impl Arquivo {
    fn gravar(&mut self, linha: &str) -> io::Result<()> {
        match self.arquivo.write_all(linha.as_bytes()) {
            Ok(()) => {
                self.tamanho += linha.len() as u64;
                Ok(())
            }
            Err(e) => {
                // Desfaz a linha parcial para não deixar lixo no meio do arquivo.
                let _ = self.arquivo.set_len(self.tamanho);
                Err(e)
            }
        }
    }
}
