//! Sonda do socket Unix do `agi-daemon` pelo protocolo JSON Lines (ADR 0010).
//!
//! Consulta atividade em curso (**Turno** ou **Aprovação pendente**), aguarda o
//! encerramento natural quando solicitado e verifica a comunicação UI↔daemon
//! após a troca de versão sem alterar o daemon nem o protocolo.

use std::collections::BTreeSet;
use std::fmt;
use std::io::{self, BufRead, BufReader, Write};
use std::net::Shutdown;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use agi_protocolo::{Comando, CorpoEvento, Evento, Sequencia, VERSAO, codificar, decodificar};

use crate::erro::ErroAtualizacao;
use crate::tipos::{AtividadeDaemon, ResumoComunicacao};

/// Contrato para inspecionar o daemon vivo e validar o protocolo UI↔daemon.
pub trait SondaDaemon: fmt::Debug + Send + Sync {
    /// Consulta um retrato atual da atividade do daemon; devolve `Ok(None)` se o
    /// daemon estiver parado (socket ausente ou recusando conexão).
    ///
    /// # Errors
    ///
    /// Falha se a consulta expirar ou ocorrer um erro de comunicação com o daemon em execução.
    fn atividade_atual(
        &self,
        timeout: Duration,
    ) -> Result<Option<AtividadeDaemon>, ErroAtualizacao>;

    /// Aguarda até o daemon ficar sem **Turnos** em andamento nem **Aprovações
    /// pendentes**, respeitando `cancelar` e `timeout` opcional.
    ///
    /// # Errors
    ///
    /// Falha se a espera for cancelada, o prazo expirar ou a consulta de atividade falhar.
    fn aguardar_ocioso(
        &self,
        cancelar: &AtomicBool,
        timeout: Option<Duration>,
        ao_atualizar: &mut dyn FnMut(AtividadeDaemon),
    ) -> Result<(), ErroAtualizacao>;

    /// Verifica a comunicação real com o daemon pelo protocolo v1 até `timeout`.
    ///
    /// # Errors
    ///
    /// Falha se o daemon não responder corretamente pelo protocolo esperado dentro do prazo.
    fn verificar_comunicacao(
        &self,
        timeout: Duration,
    ) -> Result<ResumoComunicacao, ErroAtualizacao>;
}

/// Implementação padrão que conversa diretamente com `$XDG_RUNTIME_DIR/agi/daemon.sock`.
#[derive(Debug, Clone)]
pub struct SondaSocketUnix {
    caminho_socket: Option<PathBuf>,
}

impl SondaSocketUnix {
    /// Cria uma sonda para o caminho do socket Unix do daemon.
    #[must_use]
    pub fn new(caminho_socket: Option<PathBuf>) -> Self {
        Self { caminho_socket }
    }

    fn exigir_socket(&self) -> Result<&Path, ErroAtualizacao> {
        self.caminho_socket.as_deref().ok_or_else(|| {
            ErroAtualizacao::ComunicacaoFalhou(
                "XDG_RUNTIME_DIR ausente ou relativo: caminho do socket indefinido".to_owned(),
            )
        })
    }
}

impl SondaDaemon for SondaSocketUnix {
    fn atividade_atual(
        &self,
        timeout: Duration,
    ) -> Result<Option<AtividadeDaemon>, ErroAtualizacao> {
        let Some(socket) = self.caminho_socket.as_deref() else {
            return Ok(None);
        };
        match conectar_se_ativo(socket)? {
            None => Ok(None),
            Some(stream) => {
                let resumo = ler_retrato(stream, timeout)?;
                Ok(Some(resumo.atividade))
            }
        }
    }

    fn aguardar_ocioso(
        &self,
        cancelar: &AtomicBool,
        timeout: Option<Duration>,
        ao_atualizar: &mut dyn FnMut(AtividadeDaemon),
    ) -> Result<(), ErroAtualizacao> {
        let socket = self.exigir_socket()?;
        let inicio = Instant::now();

        loop {
            if cancelar.load(Ordering::Relaxed) {
                return Err(ErroAtualizacao::Cancelada);
            }
            if let Some(limite) = timeout
                && inicio.elapsed() >= limite
            {
                return Err(ErroAtualizacao::ComunicacaoFalhou(
                    "tempo esgotado aguardando o daemon concluir o Turno ou aprovação pendente"
                        .to_owned(),
                ));
            }

            let Some(stream) = conectar_se_ativo(socket)? else {
                // Daemon está parado: não há Turno nem aprovação ativa no socket.
                return Ok(());
            };
            let snapshot = ler_retrato(stream, Duration::from_secs(5))?;
            ao_atualizar(snapshot.atividade.clone());
            if !snapshot.atividade.ocupado() {
                return Ok(());
            }

            // Abre assinatura contínua para acompanhar eventos em tempo real.
            match acompanhar_ate_ocioso(
                socket,
                snapshot.ultima_sequencia,
                cancelar,
                timeout.map(|t| t.saturating_sub(inicio.elapsed())),
                ao_atualizar,
            )? {
                DesfechoEspera::Ocioso => {
                    // Confirma em um novo retrato curto que nenhum novo Turno começou na janela.
                    if let Some(check) = conectar_se_ativo(socket)? {
                        let confirmado = ler_retrato(check, Duration::from_secs(5))?;
                        ao_atualizar(confirmado.atividade.clone());
                        if !confirmado.atividade.ocupado() {
                            return Ok(());
                        }
                    } else {
                        return Ok(());
                    }
                }
                DesfechoEspera::Reconectar => {
                    thread::sleep(Duration::from_millis(100));
                }
            }
        }
    }

    fn verificar_comunicacao(
        &self,
        timeout: Duration,
    ) -> Result<ResumoComunicacao, ErroAtualizacao> {
        let socket = self.exigir_socket()?;
        let prazo = Instant::now() + timeout;
        let mut ultimo_erro = String::from("socket do daemon indisponível");

        while Instant::now() < prazo {
            match UnixStream::connect(socket) {
                Ok(stream) => {
                    let restante = prazo
                        .saturating_duration_since(Instant::now())
                        .max(Duration::from_millis(250));
                    match ler_retrato(stream, restante) {
                        Ok(resumo) => return Ok(resumo),
                        Err(e) => ultimo_erro = e.to_string(),
                    }
                }
                Err(e)
                    if matches!(
                        e.kind(),
                        io::ErrorKind::NotFound | io::ErrorKind::ConnectionRefused
                    ) =>
                {
                    ultimo_erro = format!("{}: {e}", socket.display());
                }
                Err(e) => {
                    return Err(ErroAtualizacao::ComunicacaoFalhou(format!(
                        "falha ao conectar em {}: {e}",
                        socket.display()
                    )));
                }
            }
            thread::sleep(Duration::from_millis(50));
        }

        Err(ErroAtualizacao::ComunicacaoFalhou(ultimo_erro))
    }
}

enum DesfechoEspera {
    Ocioso,
    Reconectar,
}

fn conectar_se_ativo(socket: &Path) -> Result<Option<UnixStream>, ErroAtualizacao> {
    match UnixStream::connect(socket) {
        Ok(stream) => Ok(Some(stream)),
        Err(e)
            if matches!(
                e.kind(),
                io::ErrorKind::NotFound | io::ErrorKind::ConnectionRefused
            ) =>
        {
            Ok(None)
        }
        Err(e) => Err(ErroAtualizacao::ComunicacaoFalhou(format!(
            "erro ao conectar em {}: {e}",
            socket.display()
        ))),
    }
}

fn ler_retrato(
    mut stream: UnixStream,
    timeout: Duration,
) -> Result<ResumoComunicacao, ErroAtualizacao> {
    stream.set_read_timeout(Some(timeout))?;
    stream.set_write_timeout(Some(timeout))?;

    let pedido = codificar(&Comando::Assinar {
        desde: Sequencia(0),
    })?;
    stream.write_all(pedido.as_bytes()).map_err(|e| {
        ErroAtualizacao::ComunicacaoFalhou(format!("falha ao enviar Assinar ao daemon: {e}"))
    })?;
    stream.flush()?;
    // Fecha somente a escrita: pelo contrato de `servidor.rs`, o daemon entrega
    // todo o replay pendente e então fecha a conexão (EOF).
    stream.shutdown(Shutdown::Write)?;

    let mut leitor = BufReader::new(stream);
    let mut estado = DobradorAtividade::default();
    let mut linha = String::new();

    loop {
        linha.clear();
        let lidos = leitor.read_line(&mut linha).map_err(|e| {
            ErroAtualizacao::ComunicacaoFalhou(format!("leitura do socket falhou: {e}"))
        })?;
        if lidos == 0 {
            break;
        }
        let evento: Evento = decodificar(&linha)?;
        estado.aplicar(&evento);
    }

    let atividade = estado.resumir();
    Ok(ResumoComunicacao {
        versao_protocolo: VERSAO,
        ultima_sequencia: atividade.ultima_sequencia,
        atividade,
    })
}

fn acompanhar_ate_ocioso(
    socket: &Path,
    min_seq: u64,
    cancelar: &AtomicBool,
    timeout: Option<Duration>,
    ao_atualizar: &mut dyn FnMut(AtividadeDaemon),
) -> Result<DesfechoEspera, ErroAtualizacao> {
    let Some(mut stream) = conectar_se_ativo(socket)? else {
        return Ok(DesfechoEspera::Ocioso);
    };
    stream.set_read_timeout(Some(Duration::from_millis(200)))?;
    stream.set_write_timeout(Some(Duration::from_secs(5)))?;

    let pedido = codificar(&Comando::Assinar {
        desde: Sequencia(0),
    })?;
    stream.write_all(pedido.as_bytes()).map_err(|e| {
        ErroAtualizacao::ComunicacaoFalhou(format!("falha ao assinar eventos ao vivo: {e}"))
    })?;
    stream.flush()?;

    let inicio = Instant::now();
    let mut leitor = BufReader::new(stream);
    let mut estado = DobradorAtividade::default();
    let mut linha = String::new();

    loop {
        if cancelar.load(Ordering::Relaxed) {
            return Err(ErroAtualizacao::Cancelada);
        }
        if let Some(limite) = timeout
            && inicio.elapsed() >= limite
        {
            return Err(ErroAtualizacao::ComunicacaoFalhou(
                "tempo esgotado aguardando conclusão no daemon".to_owned(),
            ));
        }

        linha.clear();
        match leitor.read_line(&mut linha) {
            Ok(0) => return Ok(DesfechoEspera::Reconectar),
            Ok(_) => {
                let evento: Evento = decodificar(&linha)?;
                estado.aplicar(&evento);
                let atual = estado.resumir();
                ao_atualizar(atual.clone());
                if atual.ultima_sequencia >= min_seq && !atual.ocupado() {
                    return Ok(DesfechoEspera::Ocioso);
                }
            }
            Err(e)
                if matches!(
                    e.kind(),
                    io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
                ) =>
            {
                let atual = estado.resumir();
                if atual.ultima_sequencia >= min_seq && !atual.ocupado() {
                    return Ok(DesfechoEspera::Ocioso);
                }
            }
            Err(e) => {
                return Err(ErroAtualizacao::ComunicacaoFalhou(format!(
                    "leitura ao vivo falhou: {e}"
                )));
            }
        }
    }
}

/// Dobra eventos do protocolo em estado operacional do daemon.
#[derive(Debug, Default)]
pub struct DobradorAtividade {
    turnos_ativos: BTreeSet<String>,
    aprovacoes_pendentes: BTreeSet<String>,
    ultima_sequencia: u64,
}

impl DobradorAtividade {
    /// Aplica um evento recebido no stream do daemon ao resumo de atividade.
    pub fn aplicar(&mut self, evento: &Evento) {
        self.ultima_sequencia = self.ultima_sequencia.max(evento.seq.0);
        match &evento.corpo {
            CorpoEvento::TurnoIniciado | CorpoEvento::TurnoNoProjeto { .. } => {
                self.turnos_ativos.insert(evento.thread.0.clone());
            }
            CorpoEvento::TurnoConcluido
            | CorpoEvento::TurnoInterrompido
            | CorpoEvento::TurnoFalhou { .. } => {
                self.turnos_ativos.remove(&evento.thread.0);
            }
            CorpoEvento::AprovacaoPendente { aprovacao, .. } => {
                self.aprovacoes_pendentes.insert(aprovacao.0.clone());
            }
            CorpoEvento::AprovacaoDecidida { aprovacao, .. }
            | CorpoEvento::AprovacaoCancelada { aprovacao } => {
                self.aprovacoes_pendentes.remove(&aprovacao.0);
            }
            CorpoEvento::Uso { .. }
            | CorpoEvento::Diff { .. }
            | CorpoEvento::TextoParcial { .. } => {}
        }
    }

    /// Converte o estado acumulado em [`AtividadeDaemon`].
    #[must_use]
    pub fn resumir(&self) -> AtividadeDaemon {
        AtividadeDaemon {
            turnos_em_andamento: self.turnos_ativos.iter().cloned().collect(),
            aprovacoes_pendentes: self.aprovacoes_pendentes.iter().cloned().collect(),
            ultima_sequencia: self.ultima_sequencia,
        }
    }
}

#[cfg(test)]
mod testes {
    use agi_protocolo::{AprovacaoId, ComandoId, Decisao, ThreadId};

    use super::*;

    fn ev(seq: u64, thread: &str, corpo: CorpoEvento) -> Evento {
        Evento {
            seq: Sequencia(seq),
            thread: ThreadId(thread.to_owned()),
            corpo,
        }
    }

    #[test]
    fn dobrador_acompanha_turnos_e_aprovacoes_pendentes() {
        let mut d = DobradorAtividade::default();
        assert!(!d.resumir().ocupado());

        d.aplicar(&ev(1, "t1", CorpoEvento::TurnoIniciado));
        assert!(d.resumir().ocupado());
        assert_eq!(d.resumir().turnos_em_andamento, vec!["t1"]);

        d.aplicar(&ev(
            2,
            "t1",
            CorpoEvento::AprovacaoPendente {
                aprovacao: AprovacaoId("a1".to_owned()),
                ferramenta: "Bash".to_owned(),
                entrada: serde_json::json!({}),
            },
        ));
        assert_eq!(d.resumir().aprovacoes_pendentes, vec!["a1"]);

        d.aplicar(&ev(
            3,
            "t1",
            CorpoEvento::AprovacaoDecidida {
                aprovacao: AprovacaoId("a1".to_owned()),
                comando: ComandoId("c1".to_owned()),
                decisao: Decisao::Aprovar,
            },
        ));
        assert_eq!(d.resumir().aprovacoes_pendentes, Vec::<String>::new());
        assert!(d.resumir().ocupado());

        d.aplicar(&ev(4, "t1", CorpoEvento::TurnoConcluido));
        let resumo = d.resumir();
        assert!(!resumo.ocupado());
        assert_eq!(resumo.ultima_sequencia, 4);
    }
}
