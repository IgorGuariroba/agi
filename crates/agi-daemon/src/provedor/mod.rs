//! Interface comum de **Provedor** (ADR 0002, ADR 0006): cada adaptador
//! dirige o CLI instalado de um **Agente** em modo JSON estruturado e traduz
//! sua saída e aprovações para eventos e controles tipados.

pub mod claude;
pub mod codex;
mod codex_rpc;

use std::collections::hash_map::RandomState;
use std::fmt;
use std::hash::BuildHasher;
use std::io;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use agi_protocolo::{AprovacaoId, Decisao};
use tokio::sync::{mpsc, oneshot};

use crate::diario::{ProvedorId, SessaoCliId};

static PROXIMO_CONTADOR_APROVACAO: AtomicU64 = AtomicU64::new(1);

/// Pedido para executar um **Turno** em um **Projeto** via **Provedor**.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PedidoTurno {
    pub permissao: agi_protocolo::Permissao,
    pub anexos: Vec<agi_protocolo::Anexo>,
    pub projeto: PathBuf,
    pub texto: String,
    /// Id de sessão do CLI guardado para `--resume` (ADR 0008/0009), se houver.
    pub sessao: Option<SessaoCliId>,
    pub modelo: Option<String>,
    pub esforco: Option<agi_protocolo::Esforco>,
}

/// Uso de tokens reportado pelo **Agente** no **Turno**.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Uso {
    pub tokens_entrada: u64,
    pub tokens_saida: u64,
    pub janela: Option<u64>,
    pub cache: Option<u64>,
}

/// Evento tipado emitido por um **Provedor** durante um **Turno** (ADR 0006).
#[derive(Debug, Clone, PartialEq)]
pub enum EventoProvedor {
    SessaoIdentificada(SessaoCliId),
    TextoParcial(String),
    AprovacaoPendente {
        aprovacao: AprovacaoId,
        ferramenta: String,
        entrada: serde_json::Value,
    },
    AprovacaoCancelada {
        aprovacao: AprovacaoId,
    },
    Uso(Uso),
    Diff(String),
    TurnoConcluido,
    TurnoInterrompido,
    LimiteAtingido {
        motivo: String,
        ate: u64,
    },
    TurnoFalhou {
        motivo: String,
    },
}

/// Efeito de enviar uma decisão de aprovação ao **Provedor**.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResultadoDecisao {
    /// Primeira decisão para esta aprovação: enviada ao CLI.
    Enviada,
    /// Aprovação já decidida neste **Turno**: nada foi reenviado ao CLI.
    Repetida,
}

/// Falha ao iniciar ou controlar um **Turno** em um **Provedor**.
#[derive(Debug)]
pub enum ErroProvedor {
    /// Falha ao lançar o processo do CLI do **Agente**.
    Iniciar(io::Error),
    /// Falha de E/S ao enviar decisão ou controle ao CLI em execução.
    Escrita(io::Error),
    /// Nenhuma aprovação com esse id pertence a este **Turno**.
    AprovacaoDesconhecida,
    /// A aprovação foi cancelada antes de ser decidida.
    AprovacaoCancelada,
    /// O **Turno** já encerrou e não aceita mais comandos.
    TurnoEncerrado,
}

impl fmt::Display for ErroProvedor {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Iniciar(e) => write!(f, "falha ao iniciar CLI do provedor: {e}"),
            Self::Escrita(e) => write!(f, "falha ao escrever para CLI do provedor: {e}"),
            Self::AprovacaoDesconhecida => write!(f, "aprovação desconhecida no turno"),
            Self::AprovacaoCancelada => write!(f, "aprovação cancelada antes da decisão"),
            Self::TurnoEncerrado => write!(f, "turno já encerrado"),
        }
    }
}

impl std::error::Error for ErroProvedor {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Iniciar(e) | Self::Escrita(e) => Some(e),
            Self::AprovacaoDesconhecida | Self::AprovacaoCancelada | Self::TurnoEncerrado => None,
        }
    }
}

/// Comando enviado do daemon para a tarefa que dirige um **Turno** ativo.
#[derive(Debug)]
pub enum ComandoTurno {
    Decidir {
        aprovacao: AprovacaoId,
        decisao: Decisao,
        resposta: oneshot::Sender<Result<ResultadoDecisao, ErroProvedor>>,
    },
    Interromper {
        resposta: oneshot::Sender<Result<(), ErroProvedor>>,
    },
}

/// Interface comum de um **Provedor** (um adaptador por **Agente**, ADR 0006).
///
/// Invariante de todo **Turno** devolvido por [`Provedor::iniciar_turno`]: antes
/// de [`Turno::proximo`] (ou [`EventosTurno::proximo`]) retornar `None`, o
/// **Provedor** emite exatamente um evento final
/// ([`EventoProvedor::TurnoConcluido`], [`EventoProvedor::TurnoInterrompido`]
/// ou [`EventoProvedor::TurnoFalhou`]).
pub trait Provedor: fmt::Debug + Send + Sync {
    /// Identificador estável do **Provedor** (ex.: `"claude"`, `"codex"`).
    fn id(&self) -> ProvedorId;

    /// Inicia um **Turno** no diretório do **Projeto** e devolve o par
    /// controle + fluxo de eventos.
    ///
    /// # Errors
    ///
    /// Falha se o provedor não conseguir iniciar o turno solicitado.
    fn iniciar_turno(&self, pedido: PedidoTurno) -> Result<Turno, ErroProvedor>;
}

/// **Turno** em execução em um **Provedor**, reunindo controle e fluxo de eventos.
#[derive(Debug)]
pub struct Turno {
    controle: ControleTurno,
    eventos: EventosTurno,
}

impl Turno {
    /// Monta um **Turno** a partir dos canais de comandos e eventos do adaptador.
    #[must_use]
    pub fn novo(
        comandos: mpsc::Sender<ComandoTurno>,
        eventos: mpsc::Receiver<EventoProvedor>,
    ) -> Self {
        Self {
            controle: ControleTurno {
                comandos,
                interrompido: std::sync::Arc::default(),
            },
            eventos: EventosTurno { eventos },
        }
    }

    /// Handle clonável para aprovar, recusar ou interromper o **Turno**.
    #[must_use]
    pub fn controle(&self) -> ControleTurno {
        self.controle.clone()
    }

    /// Separa controle (clonável) e fluxo de eventos em donos independentes.
    #[must_use]
    pub fn dividir(self) -> (ControleTurno, EventosTurno) {
        (self.controle, self.eventos)
    }

    /// Próximo evento do **Turno**, ou `None` depois do evento final.
    pub async fn proximo(&mut self) -> Option<EventoProvedor> {
        self.eventos.proximo().await
    }

    /// Envia a decisão de uma **Aprovação pendente** ao **Provedor**.
    ///
    /// # Errors
    ///
    /// Falha se o turno tiver sido interrompido ou encerrado ou se o provedor rejeitar a
    /// decisão.
    pub async fn decidir(
        &self,
        aprovacao: &AprovacaoId,
        decisao: Decisao,
    ) -> Result<ResultadoDecisao, ErroProvedor> {
        self.controle.decidir(aprovacao, decisao).await
    }

    /// Solicita a interrupção do **Turno** em andamento.
    ///
    /// # Errors
    ///
    /// Falha se o turno já tiver terminado ou se o provedor não conseguir interrompê-lo.
    pub async fn interromper(&self) -> Result<(), ErroProvedor> {
        self.controle.interromper().await
    }
}

/// Handle clonável para enviar decisões e interrupções a um **Turno** ativo.
///
/// Descartar todos os clones não encerra nem aborta o **Turno**; apenas fecha
/// o canal de entrada de novos comandos.
#[derive(Debug, Clone)]
pub struct ControleTurno {
    comandos: mpsc::Sender<ComandoTurno>,
    interrompido: std::sync::Arc<tokio::sync::Mutex<bool>>,
}

impl ControleTurno {
    /// Envia a decisão de uma **Aprovação pendente** ao **Provedor**.
    ///
    /// # Errors
    ///
    /// Falha se o turno tiver sido interrompido ou encerrado ou se o provedor rejeitar a
    /// decisão.
    pub async fn decidir(
        &self,
        aprovacao: &AprovacaoId,
        decisao: Decisao,
    ) -> Result<ResultadoDecisao, ErroProvedor> {
        self.reservar_decisao()
            .await?
            .enviar(aprovacao, decisao)
            .await
    }

    // A interrupção não pode ultrapassar uma decisão entre o SQLite e a fila.
    pub(crate) async fn reservar_decisao(&self) -> Result<EnvioDecisao<'_>, ErroProvedor> {
        let guarda = self.interrompido.lock().await;
        if *guarda {
            return Err(ErroProvedor::AprovacaoCancelada);
        }
        Ok(EnvioDecisao {
            controle: self,
            _guarda: guarda,
        })
    }

    /// Solicita a interrupção do **Turno** em andamento (idempotente enquanto ativo).
    ///
    /// # Errors
    ///
    /// Falha se o turno já tiver terminado ou se o provedor não conseguir interrompê-lo.
    pub async fn interromper(&self) -> Result<(), ErroProvedor> {
        let (tx, rx) = oneshot::channel();
        *self.interrompido.lock().await = true;
        self.comandos
            .send(ComandoTurno::Interromper { resposta: tx })
            .await
            .map_err(|_| ErroProvedor::TurnoEncerrado)?;
        rx.await.map_err(|_| ErroProvedor::TurnoEncerrado)?
    }
}

pub(crate) struct EnvioDecisao<'a> {
    controle: &'a ControleTurno,
    _guarda: tokio::sync::MutexGuard<'a, bool>,
}

impl EnvioDecisao<'_> {
    pub(crate) async fn enviar(
        self,
        aprovacao: &AprovacaoId,
        decisao: Decisao,
    ) -> Result<ResultadoDecisao, ErroProvedor> {
        let (tx, rx) = oneshot::channel();
        self.controle
            .comandos
            .send(ComandoTurno::Decidir {
                aprovacao: aprovacao.clone(),
                decisao,
                resposta: tx,
            })
            .await
            .map_err(|_| ErroProvedor::TurnoEncerrado)?;
        drop(self);
        rx.await.map_err(|_| ErroProvedor::TurnoEncerrado)?
    }
}

/// Fluxo de eventos emitidos por um **Turno** ativo.
#[derive(Debug)]
pub struct EventosTurno {
    eventos: mpsc::Receiver<EventoProvedor>,
}

impl EventosTurno {
    /// Próximo evento do **Turno**, ou `None` depois do evento final.
    pub async fn proximo(&mut self) -> Option<EventoProvedor> {
        self.eventos.recv().await
    }
}

/// Gera um [`AprovacaoId`] único entre **Turnos**, **Threads**, `--resume` e
/// reinícios do daemon (ADR 0009/0010).
#[must_use]
pub fn gerar_aprovacao_id(provedor: &str) -> AprovacaoId {
    let seq = PROXIMO_CONTADOR_APROVACAO.fetch_add(1, Ordering::Relaxed);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let entropia = RandomState::new().hash_one((seq, nanos, std::process::id()));
    AprovacaoId(format!(
        "apr-{provedor}-{}-{nanos}-{seq}-{entropia:016x}",
        std::process::id()
    ))
}

/// Grupo de processos do CLI; mata o grupo inteiro ao ser descartado, para
/// que nenhuma ferramenta sobreviva ao **Turno** (nem a um pânico do ator).
#[derive(Debug)]
struct GrupoProcessos(Option<rustix::process::Pid>);

impl GrupoProcessos {
    fn do_lider(pid: Option<u32>) -> Self {
        Self(
            pid.and_then(|p| i32::try_from(p).ok())
                .and_then(rustix::process::Pid::from_raw),
        )
    }

    fn matar(&self) {
        if let Some(pgid) = self.0 {
            // ESRCH (grupo já vazio) é o caso comum e não importa.
            let _ = rustix::process::kill_process_group(pgid, rustix::process::Signal::KILL);
        }
    }
}

impl Drop for GrupoProcessos {
    fn drop(&mut self) {
        self.matar();
    }
}

/// `spawn` com novas tentativas para `ETXTBSY`: um `fork` concorrente (outro
/// **Turno**, ou o binário recém-gravado por uma atualização) pode ainda
/// segurar o executável aberto para escrita por alguns milissegundos.
fn lancar(cmd: &mut tokio::process::Command) -> std::io::Result<tokio::process::Child> {
    const TENTATIVAS: u32 = 20;
    let mut tentativa = 1;
    loop {
        match cmd.spawn() {
            Err(e)
                if e.kind() == std::io::ErrorKind::ExecutableFileBusy && tentativa < TENTATIVAS =>
            {
                tentativa += 1;
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            resultado => return resultado,
        }
    }
}

fn bloco_texto(a: &agi_protocolo::Anexo) -> serde_json::Value {
    serde_json::json!({"type":"text","text":format!("Arquivo de texto: {}\n{}",a.nome,a.dados)})
}

fn conteudo_claude(texto: &str, anexos: &[agi_protocolo::Anexo]) -> serde_json::Value {
    use serde_json::json;
    if anexos.is_empty() {
        return json!(texto);
    }
    let mut blocos = vec![json!({"type":"text","text":texto})];
    for a in anexos {
        blocos.push(if a.mime == "text/plain" {
            bloco_texto(a)
        } else {
            let tipo = if a.mime == "application/pdf" {
                "document"
            } else {
                "image"
            };
            json!({"type":tipo,"source":{"type":"base64","media_type":a.mime,"data":a.dados}})
        });
    }
    serde_json::Value::Array(blocos)
}

fn entrada_codex(texto: &str, anexos: &[agi_protocolo::Anexo]) -> Vec<serde_json::Value> {
    use serde_json::json;
    let mut entrada = vec![json!({"type":"text","text":texto})];
    for a in anexos {
        entrada.push(if a.mime == "text/plain" {
            bloco_texto(a)
        } else {
            let tipo = if a.mime.starts_with("audio/") {
                "audio"
            } else {
                "image"
            };
            json!({"type":tipo,"url":format!("data:{};base64,{}",a.mime,a.dados)})
        });
    }
    entrada
}
