//! Transporte entre `agi-ui` e `agi-daemon` sobre socket Unix (ADR 0010).
//!
//! Usa apenas biblioteca padrão (`std::os::unix::net::UnixStream`) e threads
//! dedicadas, mantendo a UI responsiva com reconexão automática e assinatura
//! a partir da última [`Sequencia`] aplicada.

use std::collections::VecDeque;
use std::fmt;
use std::io::{BufRead, BufReader, Write};
use std::net::Shutdown;
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, mpsc};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use agi_protocolo::{Comando, ErroProtocolo, Evento, Sequencia, codificar, decodificar};

use crate::estado::EstadoConexao;

/// Mensagem entregue pelo transporte para o loop da interface.
#[derive(Debug, Clone, PartialEq)]
pub enum MensagemTransporte {
    Conexao(EstadoConexao),
    Evento(Evento),
    AvisoProtocolo(String),
    ComandoNaoEnviado(Comando, String),
    Recusa(agi_protocolo::PedidoRecusado),
}

/// Contrato abstrato de comunicação com o daemon, permitindo testes sem socket.
pub trait TransporteDaemon: fmt::Debug {
    /// Envia um [`Comando`] ao daemon.
    fn enviar(&mut self, comando: Comando) -> Result<(), String>;

    /// Drena a próxima mensagem pendente vinda do daemon ou supervisor.
    fn receber(&mut self) -> Option<MensagemTransporte>;

    /// Atualiza o marco de [`Sequencia`] já aplicado na UI para o próximo `Assinar`.
    fn registrar_sequencia_aplicada(&mut self, seq: Sequencia);

    /// Solicita reconexão imediata (ex.: botão manual ou detecção de lacuna).
    fn reconectar_agora(&mut self);
}

/// Parâmetros de conexão e espera exponencial de reconexão.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfigConexao {
    pub caminho_socket: PathBuf,
    pub backoff_inicial: Duration,
    pub backoff_maximo: Duration,
}

impl ConfigConexao {
    /// Configuração padrão usada pela UI em produção.
    #[must_use]
    pub const fn padrao(caminho_socket: PathBuf) -> Self {
        Self {
            caminho_socket,
            backoff_inicial: Duration::from_millis(150),
            backoff_maximo: Duration::from_millis(2_000),
        }
    }
}

enum Sinal {
    Comando(Comando),
    ReconectarAgora,
    LeitorEncerrou { geracao: u64, motivo: String },
    Encerrar,
}

struct SessaoSsh(std::process::Child);

impl Drop for SessaoSsh {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

struct Destino {
    config: ConfigConexao,
    ssh: Option<String>,
}

impl Destino {
    fn abrir(&self) -> Result<(UnixStream, Option<SessaoSsh>), String> {
        let Some(host) = &self.ssh else {
            let caminho = &self.config.caminho_socket;
            return UnixStream::connect(caminho)
                .map(|s| (s, None))
                .map_err(|e| format!("falha ao conectar em {}: {e}", caminho.display()));
        };
        abrir_ssh(host)
            .map(|(s, filho)| (s, Some(filho)))
            .map_err(|e| format!("SSH {host}: {e}. Confira a chave, o daemon e socat remoto."))
    }
}

// O par mantém o mesmo enquadramento e permite interromper a leitura no shutdown.
fn abrir_ssh(host: &str) -> std::io::Result<(UnixStream, SessaoSsh)> {
    use std::io::Read;
    use std::os::fd::OwnedFd;
    let (mut ui, ssh) = UnixStream::pair()?;
    let filho = SessaoSsh(std::process::Command::new("ssh")
        .args(["-T", "-oBatchMode=yes", "-oStrictHostKeyChecking=yes", "-oConnectTimeout=6",
               "-oServerAliveInterval=15", "-oServerAliveCountMax=2", "--", host])
        .arg(r#"s="${XDG_RUNTIME_DIR:-/run/user/$(id -u)}/agi/daemon.sock"; test -S "$s" && command -v socat >/dev/null && printf AGI && exec socat STDIO UNIX-CONNECT:"$s""#)
        .stdin(OwnedFd::from(ssh.try_clone()?))
        .stdout(OwnedFd::from(ssh))
        .spawn()?);
    ui.set_read_timeout(Some(Duration::from_secs(10)))?;
    let mut pronto = [0; 3];
    ui.read_exact(&mut pronto)?;
    if &pronto != b"AGI" {
        return Err(std::io::Error::other("resposta SSH inesperada"));
    }
    ui.set_read_timeout(None)?;
    ui.set_write_timeout(Some(Duration::from_secs(10)))?;
    Ok((ui, filho))
}

struct ConexaoAtiva {
    _ssh: Option<SessaoSsh>,
    escrita: UnixStream,
    leitor: Option<JoinHandle<()>>,
    recebeu_evento_valido: Arc<AtomicBool>,
    conectado_em: Instant,
}

/// Cliente real sobre socket Unix com supervisor e reconexão automática.
pub struct TransporteSocket {
    tx_sinal: mpsc::Sender<Sinal>,
    rx_msg: mpsc::Receiver<MensagemTransporte>,
    ultima_seq: Arc<AtomicU64>,
    supervisor: Option<JoinHandle<()>>,
}

impl fmt::Debug for TransporteSocket {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TransporteSocket")
            .field("ultima_seq", &self.ultima_seq.load(Ordering::Relaxed))
            .finish_non_exhaustive()
    }
}

impl TransporteSocket {
    /// Inicia a conexão em segundo plano e chama `despertar` a cada novidade.
    #[must_use]
    pub fn conectar(config: ConfigConexao, despertar: Arc<dyn Fn() + Send + Sync>) -> Self {
        Self::iniciar(Destino { config, ssh: None }, despertar)
    }

    /// Usa o alias do OpenSSH e o socket padrão do usuário remoto via socat.
    #[must_use]
    pub fn conectar_ssh(host: String, despertar: Arc<dyn Fn() + Send + Sync>) -> Self {
        Self::iniciar(
            Destino {
                config: ConfigConexao::padrao(PathBuf::new()),
                ssh: Some(host),
            },
            despertar,
        )
    }

    fn iniciar(destino: Destino, despertar: Arc<dyn Fn() + Send + Sync>) -> Self {
        let (tx_sinal, rx_sinal) = mpsc::channel();
        let (tx_msg, rx_msg) = mpsc::channel();
        let ultima_seq = Arc::new(AtomicU64::new(0));

        let tx_sinal_sup = tx_sinal.clone();
        let ultima_seq_sup = Arc::clone(&ultima_seq);
        let supervisor = std::thread::spawn(move || {
            executar_supervisor(
                destino,
                ultima_seq_sup,
                tx_sinal_sup,
                rx_sinal,
                tx_msg,
                despertar,
            );
        });

        Self {
            tx_sinal,
            rx_msg,
            ultima_seq,
            supervisor: Some(supervisor),
        }
    }
}

impl TransporteDaemon for TransporteSocket {
    fn enviar(&mut self, comando: Comando) -> Result<(), String> {
        self.tx_sinal
            .send(Sinal::Comando(comando))
            .map_err(|_| "supervisor de socket encerrado".to_owned())
    }

    fn receber(&mut self) -> Option<MensagemTransporte> {
        self.rx_msg.try_recv().ok()
    }

    fn registrar_sequencia_aplicada(&mut self, seq: Sequencia) {
        self.ultima_seq.fetch_max(seq.0, Ordering::Release);
    }

    fn reconectar_agora(&mut self) {
        let _ = self.tx_sinal.send(Sinal::ReconectarAgora);
    }
}

impl Drop for TransporteSocket {
    fn drop(&mut self) {
        let _ = self.tx_sinal.send(Sinal::Encerrar);
        if let Some(supervisor) = self.supervisor.take() {
            let _ = supervisor.join();
        }
    }
}

#[expect(
    clippy::needless_pass_by_value,
    reason = "assinatura limpa para a thread supervisora dona dos canais"
)]
fn executar_supervisor(
    destino: Destino,
    ultima_seq: Arc<AtomicU64>,
    tx_sinal: mpsc::Sender<Sinal>,
    rx_sinal: mpsc::Receiver<Sinal>,
    tx_msg: mpsc::Sender<MensagemTransporte>,
    despertar: Arc<dyn Fn() + Send + Sync>,
) {
    let backoff_inicial = destino.config.backoff_inicial.max(Duration::from_millis(1));
    let mut geracao_atual: u64 = 0;
    let mut tentativa: u32 = 0;
    let mut espera_atual = backoff_inicial;
    let backoff_maximo = destino.config.backoff_maximo.max(espera_atual);
    let mut conexao_ativa: Option<ConexaoAtiva> = None;

    let inicio = MensagemTransporte::Conexao(EstadoConexao::Conectando);
    emitir(&tx_msg, &despertar, inicio);

    loop {
        if conexao_ativa.is_none() {
            match abrir_conexao(
                &destino,
                &ultima_seq,
                &mut geracao_atual,
                &tx_msg,
                &tx_sinal,
                &despertar,
            ) {
                Ok(ativa) => {
                    conexao_ativa = Some(ativa);
                    emitir(
                        &tx_msg,
                        &despertar,
                        MensagemTransporte::Conexao(EstadoConexao::Conectado),
                    );
                }
                Err(motivo) => {
                    tentativa = tentativa.saturating_add(1);
                    emitir(
                        &tx_msg,
                        &despertar,
                        MensagemTransporte::Conexao(EstadoConexao::Reconectando {
                            tentativa,
                            motivo,
                        }),
                    );
                    if !aguardar_backoff(&rx_sinal, &tx_msg, &despertar, espera_atual) {
                        break;
                    }
                    espera_atual = espera_atual.saturating_mul(2).min(backoff_maximo);
                }
            }
            continue;
        }

        match rx_sinal.recv() {
            Ok(Sinal::Encerrar) | Err(_) => break,
            Ok(Sinal::ReconectarAgora) => {
                fechar_conexao(&mut conexao_ativa);
                tentativa = 0;
                espera_atual = backoff_inicial;
                emitir(
                    &tx_msg,
                    &despertar,
                    MensagemTransporte::Conexao(EstadoConexao::Conectando),
                );
            }
            Ok(Sinal::LeitorEncerrou { geracao, motivo }) => {
                if geracao == geracao_atual
                    && !tratar_queda_com_backoff(
                        &mut conexao_ativa,
                        &mut tentativa,
                        &mut espera_atual,
                        backoff_inicial,
                        backoff_maximo,
                        motivo,
                        &rx_sinal,
                        &tx_msg,
                        &despertar,
                    )
                {
                    break;
                }
            }
            Ok(Sinal::Comando(comando)) => {
                if let Some(ativa) = conexao_ativa.as_mut()
                    && let Err(motivo) = escrever_comando(&mut ativa.escrita, &comando)
                {
                    emitir(
                        &tx_msg,
                        &despertar,
                        MensagemTransporte::ComandoNaoEnviado(comando, motivo.clone()),
                    );
                    if !tratar_queda_com_backoff(
                        &mut conexao_ativa,
                        &mut tentativa,
                        &mut espera_atual,
                        backoff_inicial,
                        backoff_maximo,
                        motivo,
                        &rx_sinal,
                        &tx_msg,
                        &despertar,
                    ) {
                        break;
                    }
                }
            }
        }
    }

    fechar_conexao(&mut conexao_ativa);
}

#[expect(
    clippy::too_many_arguments,
    reason = "helper interno de supervisão que evita duplicar a lógica de queda e backoff"
)]
fn tratar_queda_com_backoff(
    conexao_ativa: &mut Option<ConexaoAtiva>,
    tentativa: &mut u32,
    espera_atual: &mut Duration,
    backoff_inicial: Duration,
    backoff_maximo: Duration,
    motivo: String,
    rx_sinal: &mpsc::Receiver<Sinal>,
    tx_msg: &mpsc::Sender<MensagemTransporte>,
    despertar: &Arc<dyn Fn() + Send + Sync>,
) -> bool {
    let estava_saudavel = conexao_ativa.as_ref().is_some_and(|ativa| {
        ativa.recebeu_evento_valido.load(Ordering::Acquire)
            || ativa.conectado_em.elapsed() >= backoff_maximo
    });
    fechar_conexao(conexao_ativa);
    if estava_saudavel {
        *tentativa = 0;
        *espera_atual = backoff_inicial;
    }
    *tentativa = tentativa.saturating_add(1);
    emitir(
        tx_msg,
        despertar,
        MensagemTransporte::Conexao(EstadoConexao::Reconectando {
            tentativa: *tentativa,
            motivo,
        }),
    );
    if !aguardar_backoff(rx_sinal, tx_msg, despertar, *espera_atual) {
        return false;
    }
    *espera_atual = espera_atual.saturating_mul(2).min(backoff_maximo);
    true
}

fn abrir_conexao(
    destino: &Destino,
    ultima_seq: &AtomicU64,
    geracao_atual: &mut u64,
    tx_msg: &mpsc::Sender<MensagemTransporte>,
    tx_sinal: &mpsc::Sender<Sinal>,
    despertar: &Arc<dyn Fn() + Send + Sync>,
) -> Result<ConexaoAtiva, String> {
    let (mut escrita, ssh) = destino.abrir()?;
    let desde = Sequencia(ultima_seq.load(Ordering::Acquire));
    escrever_comando(&mut escrita, &Comando::Assinar { desde })?;
    let leitura = escrita
        .try_clone()
        .map_err(|e| format!("falha ao clonar socket de leitura: {e}"))?;

    *geracao_atual += 1;
    let geracao = *geracao_atual;
    let recebeu_evento_valido = Arc::new(AtomicBool::new(false));
    let recebeu_leitor = Arc::clone(&recebeu_evento_valido);
    let tx_msg_leitor = tx_msg.clone();
    let tx_sinal_leitor = tx_sinal.clone();
    let despertar_leitor = Arc::clone(despertar);
    let leitor = std::thread::spawn(move || {
        executar_leitura(
            leitura,
            geracao,
            &recebeu_leitor,
            &tx_msg_leitor,
            &tx_sinal_leitor,
            &despertar_leitor,
        );
    });

    Ok(ConexaoAtiva {
        _ssh: ssh,
        escrita,
        leitor: Some(leitor),
        recebeu_evento_valido,
        conectado_em: Instant::now(),
    })
}

fn escrever_comando(escrita: &mut UnixStream, comando: &Comando) -> Result<(), String> {
    let linha = codificar(comando).map_err(|e| format!("falha ao codificar comando: {e}"))?;
    escrita
        .write_all(linha.as_bytes())
        .map_err(|e| format!("falha ao escrever no socket: {e}"))?;
    escrita
        .flush()
        .map_err(|e| format!("falha ao enviar dados no socket: {e}"))?;
    Ok(())
}

fn fechar_conexao(conexao: &mut Option<ConexaoAtiva>) {
    if let Some(mut ativa) = conexao.take() {
        let _ = ativa.escrita.shutdown(Shutdown::Both);
        drop(ativa.escrita);
        if let Some(leitor) = ativa.leitor.take() {
            let _ = leitor.join();
        }
    }
}

/// Retorna `false` se o supervisor deve encerrar.
fn aguardar_backoff(
    rx_sinal: &mpsc::Receiver<Sinal>,
    tx_msg: &mpsc::Sender<MensagemTransporte>,
    despertar: &Arc<dyn Fn() + Send + Sync>,
    espera: Duration,
) -> bool {
    let prazo = Instant::now() + espera;
    loop {
        let restante = prazo.saturating_duration_since(Instant::now());
        if restante.is_zero() {
            return true;
        }
        match rx_sinal.recv_timeout(restante) {
            Ok(Sinal::Encerrar) | Err(mpsc::RecvTimeoutError::Disconnected) => return false,
            Ok(Sinal::ReconectarAgora) | Err(mpsc::RecvTimeoutError::Timeout) => return true,
            Ok(Sinal::Comando(comando)) => {
                emitir(
                    tx_msg,
                    despertar,
                    MensagemTransporte::ComandoNaoEnviado(
                        comando,
                        "Comando não enviado porque o daemon está desconectado.".into(),
                    ),
                );
            }
            Ok(Sinal::LeitorEncerrou { .. }) => {}
        }
    }
}

fn executar_leitura(
    leitura: UnixStream,
    geracao: u64,
    recebeu_evento_valido: &AtomicBool,
    tx_msg: &mpsc::Sender<MensagemTransporte>,
    tx_sinal: &mpsc::Sender<Sinal>,
    despertar: &Arc<dyn Fn() + Send + Sync>,
) {
    let mut leitor = BufReader::new(leitura);
    let mut linha = Vec::new();
    let motivo = loop {
        linha.clear();
        match leitor.read_until(b'\n', &mut linha) {
            Ok(0) => break "conexão encerrada pelo daemon".to_owned(),
            Ok(_) => {
                if !linha.ends_with(b"\n") {
                    break "conexão encerrada antes do fim da linha".to_owned();
                }
                let Ok(texto) = std::str::from_utf8(&linha) else {
                    emitir(
                        tx_msg,
                        despertar,
                        MensagemTransporte::AvisoProtocolo(
                            "Linha recebida do daemon não é UTF-8 válido.".into(),
                        ),
                    );
                    continue;
                };
                match decodificar::<Evento>(texto) {
                    Ok(ev) => {
                        recebeu_evento_valido.store(true, Ordering::Release);
                        emitir(tx_msg, despertar, MensagemTransporte::Evento(ev));
                    }
                    Err(ErroProtocolo::VersaoIncompativel { recebida }) => {
                        let msg = format!(
                            "Versão do protocolo incompatível: recebida v{recebida}, esperada v{}",
                            agi_protocolo::VERSAO
                        );
                        emitir(
                            tx_msg,
                            despertar,
                            MensagemTransporte::AvisoProtocolo(msg.clone()),
                        );
                        break msg;
                    }
                    Err(ErroProtocolo::Json(e)) => {
                        if let Ok(recusa) = decodificar::<agi_protocolo::PedidoRecusado>(texto) {
                            emitir(tx_msg, despertar, MensagemTransporte::Recusa(recusa));
                            continue;
                        }
                        if decodificar::<agi_protocolo::RespostaHarness>(texto).is_ok() {
                            continue;
                        }
                        emitir(
                            tx_msg,
                            despertar,
                            MensagemTransporte::AvisoProtocolo(format!(
                                "Linha do daemon ignorada (JSON inválido): {e}"
                            )),
                        );
                    }
                }
            }
            Err(e) => break format!("erro de leitura no socket: {e}"),
        }
    };
    let _ = tx_sinal.send(Sinal::LeitorEncerrou { geracao, motivo });
}

fn emitir(
    tx_msg: &mpsc::Sender<MensagemTransporte>,
    despertar: &Arc<dyn Fn() + Send + Sync>,
    msg: MensagemTransporte,
) {
    let _ = tx_msg.send(msg);
    despertar();
}

/// Transporte usado quando falta configuração básica (ex.: `XDG_RUNTIME_DIR`).
#[derive(Debug)]
pub struct TransporteDesativado {
    pendente: Option<String>,
}

impl TransporteDesativado {
    /// Cria um transporte que reporta o erro de configuração na primeira leitura.
    #[must_use]
    pub fn new(motivo: impl Into<String>) -> Self {
        Self {
            pendente: Some(motivo.into()),
        }
    }
}

impl TransporteDaemon for TransporteDesativado {
    fn enviar(&mut self, _comando: Comando) -> Result<(), String> {
        Err("socket do daemon não configurado".into())
    }

    fn receber(&mut self) -> Option<MensagemTransporte> {
        self.pendente
            .take()
            .map(|motivo| MensagemTransporte::Conexao(EstadoConexao::ErroConfiguracao(motivo)))
    }

    fn registrar_sequencia_aplicada(&mut self, _seq: Sequencia) {}

    fn reconectar_agora(&mut self) {}
}

/// Transporte padrão usado pelo binário `agi-ui`.
#[derive(Debug)]
pub enum TransportePadrao {
    Socket(TransporteSocket),
    Desativado(TransporteDesativado),
}

impl TransporteDaemon for TransportePadrao {
    fn enviar(&mut self, comando: Comando) -> Result<(), String> {
        match self {
            Self::Socket(s) => s.enviar(comando),
            Self::Desativado(d) => d.enviar(comando),
        }
    }

    fn receber(&mut self) -> Option<MensagemTransporte> {
        match self {
            Self::Socket(s) => s.receber(),
            Self::Desativado(d) => d.receber(),
        }
    }

    fn registrar_sequencia_aplicada(&mut self, seq: Sequencia) {
        match self {
            Self::Socket(s) => s.registrar_sequencia_aplicada(seq),
            Self::Desativado(d) => d.registrar_sequencia_aplicada(seq),
        }
    }

    fn reconectar_agora(&mut self) {
        match self {
            Self::Socket(s) => s.reconectar_agora(),
            Self::Desativado(d) => d.reconectar_agora(),
        }
    }
}

/// Transporte em memória para testes determinísticos da UI.
#[derive(Debug)]
pub struct TransporteMemoria {
    entrada: VecDeque<MensagemTransporte>,
    enviados: Vec<Comando>,
    ultima_seq_registrada: Sequencia,
    reconexoes_solicitadas: u32,
    falhar_envio: Option<String>,
}

impl Default for TransporteMemoria {
    fn default() -> Self {
        Self::new(true)
    }
}

impl TransporteMemoria {
    /// Cria um transporte simulado; quando `conectado` é `true`, já inicia conectado.
    #[must_use]
    pub fn new(conectado: bool) -> Self {
        let mut entrada = VecDeque::new();
        if conectado {
            entrada.push_back(MensagemTransporte::Conexao(EstadoConexao::Conectado));
        }
        Self {
            entrada,
            enviados: Vec::new(),
            ultima_seq_registrada: Sequencia(0),
            reconexoes_solicitadas: 0,
            falhar_envio: None,
        }
    }

    /// Enfileira uma mudança de estado de conexão para a UI consumir.
    pub fn empurrar_conexao(&mut self, estado: EstadoConexao) {
        self.entrada.push_back(MensagemTransporte::Conexao(estado));
    }

    /// Enfileira um [`Evento`] para a UI consumir no próximo quadro.
    pub fn empurrar_evento(&mut self, evento: Evento) {
        self.entrada.push_back(MensagemTransporte::Evento(evento));
    }

    /// Enfileira a recusa de um pedido para a UI consumir no próximo quadro.
    pub fn empurrar_recusa(&mut self, recusa: agi_protocolo::PedidoRecusado) {
        self.entrada.push_back(MensagemTransporte::Recusa(recusa));
    }

    /// Enfileira a notícia de que um comando não saiu para o daemon.
    pub fn empurrar_nao_enviado(&mut self, comando: Comando, motivo: impl Into<String>) {
        self.entrada
            .push_back(MensagemTransporte::ComandoNaoEnviado(
                comando,
                motivo.into(),
            ));
    }

    /// Enfileira um aviso de protocolo para a UI exibir.
    pub fn empurrar_aviso(&mut self, aviso: impl Into<String>) {
        self.entrada
            .push_back(MensagemTransporte::AvisoProtocolo(aviso.into()));
    }

    /// Comandos já enviados pela UI através deste transporte.
    #[must_use]
    pub fn comandos_enviados(&self) -> &[Comando] {
        &self.enviados
    }

    /// Limpa o registro de comandos enviados nos passos anteriores do teste.
    pub fn limpar_comandos(&mut self) {
        self.enviados.clear();
    }

    /// Última sequência registrada pela UI via [`TransporteDaemon::registrar_sequencia_aplicada`].
    #[must_use]
    pub const fn ultima_seq_registrada(&self) -> Sequencia {
        self.ultima_seq_registrada
    }

    /// Quantas vezes a UI pediu reconexão imediata.
    #[must_use]
    pub const fn reconexoes_solicitadas(&self) -> u32 {
        self.reconexoes_solicitadas
    }

    /// Configura falha simulada no envio de comandos.
    pub fn set_falhar_envio(&mut self, erro: Option<String>) {
        self.falhar_envio = erro;
    }
}

impl TransporteDaemon for TransporteMemoria {
    fn enviar(&mut self, comando: Comando) -> Result<(), String> {
        if let Some(erro) = &self.falhar_envio {
            return Err(erro.clone());
        }
        self.enviados.push(comando);
        Ok(())
    }

    fn receber(&mut self) -> Option<MensagemTransporte> {
        self.entrada.pop_front()
    }

    fn registrar_sequencia_aplicada(&mut self, seq: Sequencia) {
        if seq.0 > self.ultima_seq_registrada.0 {
            self.ultima_seq_registrada = seq;
        }
    }

    fn reconectar_agora(&mut self) {
        self.reconexoes_solicitadas += 1;
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    use agi_protocolo::{ComandoId, CorpoEvento, RespostaHarness, ResultadoHarness, ThreadId};

    #[test]
    fn ignora_resposta_harness_sem_aviso_falso() {
        let (mut daemon, ui) = UnixStream::pair().expect("par de sockets");
        let resp = RespostaHarness {
            comando: ComandoId("c1".into()),
            resultado: ResultadoHarness::EdicaoRegistrada { seq: 1 },
        };
        let recusa = RespostaHarness {
            comando: ComandoId("c2".into()),
            resultado: ResultadoHarness::Recusado {
                motivo: "split inválido".into(),
            },
        };
        let ev = Evento {
            seq: Sequencia(1),
            thread: ThreadId("t1".into()),
            corpo: CorpoEvento::TurnoIniciado,
        };
        daemon
            .write_all(codificar(&resp).expect("codifica").as_bytes())
            .expect("escreve resposta");
        daemon
            .write_all(codificar(&recusa).expect("codifica").as_bytes())
            .expect("escreve recusa");
        let listagem = RespostaHarness {
            comando: ComandoId("c3".into()),
            resultado: ResultadoHarness::EdicoesListadas {
                registros: vec![],
                mais: false,
            },
        };
        daemon
            .write_all(codificar(&listagem).expect("codifica").as_bytes())
            .expect("escreve listagem");
        daemon
            .write_all(codificar(&ev).expect("codifica").as_bytes())
            .expect("escreve evento");
        drop(daemon);

        let flag = AtomicBool::new(false);
        let (tx_msg, rx_msg) = mpsc::channel();
        let (tx_sinal, _rx_sinal) = mpsc::channel();
        let despertar: Arc<dyn Fn() + Send + Sync> = Arc::new(|| {});
        executar_leitura(ui, 1, &flag, &tx_msg, &tx_sinal, &despertar);

        let msgs: Vec<_> = rx_msg.try_iter().collect();
        assert_eq!(msgs, vec![MensagemTransporte::Evento(ev)]);
    }
}
