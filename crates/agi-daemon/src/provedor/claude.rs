//! Adaptador do **Provedor** Claude Code via `stream-json` bidirecional e
//! `--permission-prompt-tool stdio` (ADR 0002, ADR 0006, `docs/plans/marco-1.md`).

use std::collections::HashMap;
use std::path::PathBuf;
use std::process::{ExitStatus, Stdio};
use std::time::Duration;

use agi_protocolo::{AprovacaoId, Decisao};
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStderr, ChildStdin, ChildStdout, Command};
use tokio::sync::mpsc;
use tokio::task::JoinHandle;
use tokio::time::Instant;

use super::{
    ComandoTurno, ErroProvedor, EventoProvedor, PedidoTurno, Provedor, ResultadoDecisao, Turno,
    Uso, gerar_aprovacao_id,
};
use crate::diario::{ProvedorId, SessaoCliId};

/// Identificador estável do **Provedor** Claude no diário (ADR 0008).
pub const ID: &str = "claude";

/// Prazo padrão após enviar `interrupt` antes de encerrar o processo à força.
pub const PRAZO_INTERRUPCAO_PADRAO: Duration = Duration::from_secs(5);

const LIMITE_STDERR: usize = 8192;
const CAPACIDADE_EVENTOS: usize = 256;
const CAPACIDADE_COMANDOS: usize = 32;
const REQUEST_ID_INIT: &str = "init-1";
const REQUEST_ID_INTERRUPT: &str = "int-1";
/// Depois que o CLI sai, quanto esperar o EOF do stdout antes de encerrar o
/// **Turno** mesmo assim (um neto que escapou do grupo pode segurar o pipe).
const PRAZO_EOF_APOS_SAIDA: Duration = Duration::from_millis(500);
/// Escrever no stdin do CLI não pode travar o ator indefinidamente.
const PRAZO_ESCRITA: Duration = Duration::from_secs(30);

/// Adaptador do **Agente** Claude Code (`claude` CLI).
#[derive(Debug, Clone)]
pub struct Claude {
    binario: PathBuf,
    modelo: Option<String>,
    prazo_interrupcao: Duration,
}

impl Default for Claude {
    fn default() -> Self {
        Self::padrao()
    }
}

impl Claude {
    /// Adaptador apontando para `claude` no `PATH`, sem fixar **Modelo**.
    #[must_use]
    pub fn padrao() -> Self {
        Self {
            binario: PathBuf::from(ID),
            modelo: None,
            prazo_interrupcao: PRAZO_INTERRUPCAO_PADRAO,
        }
    }

    /// Configura o caminho do binário do CLI (útil para testes e instalações customizadas).
    #[must_use]
    pub fn com_binario(mut self, binario: impl Into<PathBuf>) -> Self {
        self.binario = binario.into();
        self
    }

    /// Fixa a flag `--model` passada ao CLI do Claude Code.
    #[must_use]
    pub fn com_modelo(mut self, modelo: impl Into<String>) -> Self {
        self.modelo = Some(modelo.into());
        self
    }

    /// Configura quanto tempo aguardar o CLI encerrar após `interrupt`.
    #[must_use]
    pub fn com_prazo_interrupcao(mut self, prazo: Duration) -> Self {
        self.prazo_interrupcao = prazo;
        self
    }

    fn montar_comando(&self, pedido: &PedidoTurno) -> Command {
        use agi_protocolo::PerfilPermissao;
        let mut cmd = Command::new(&self.binario);
        cmd.args([
            "-p",
            "--input-format",
            "stream-json",
            "--output-format",
            "stream-json",
            "--verbose",
            "--include-partial-messages",
            "--permission-mode",
            match pedido.perfil {
                PerfilPermissao::SomenteLeitura => "dontAsk",
                PerfilPermissao::AcessoTotal => "bypassPermissions",
                PerfilPermissao::Supervisionado => "manual",
                PerfilPermissao::PermitirEdicoes => "acceptEdits",
            },
            "--permission-prompt-tool",
            "stdio",
        ]);
        if pedido.perfil == PerfilPermissao::SomenteLeitura {
            cmd.args([
                "--safe-mode",
                "--strict-mcp-config",
                "--tools",
                "Read,Glob,Grep",
            ]);
        }
        let modelo = pedido.modelo.as_ref().or(self.modelo.as_ref());
        if let Some(modelo) = modelo {
            cmd.args(["--model", modelo]);
        }
        if let Some(esforco) = pedido.esforco.filter(|e| {
            e.suportado(
                Some(agi_protocolo::Agente::Claude),
                modelo.map_or("", String::as_str),
            )
        }) {
            cmd.args(["--effort", esforco.nome()]);
        }
        if let Some(sessao) = &pedido.sessao
            && !sessao.0.is_empty()
        {
            cmd.args(["--resume", &sessao.0]);
        }
        cmd.current_dir(&pedido.projeto)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            // Grupo próprio: interromper ou encerrar o **Turno** mata também
            // as ferramentas que o CLI lançou (netos), não só o processo direto.
            .process_group(0)
            .kill_on_drop(true);
        cmd
    }
}

impl Provedor for Claude {
    fn id(&self) -> ProvedorId {
        ProvedorId(ID.into())
    }

    fn iniciar_turno(&self, pedido: PedidoTurno) -> Result<Turno, ErroProvedor> {
        let mut filho = lancar(&mut self.montar_comando(&pedido)).map_err(ErroProvedor::Iniciar)?;
        let stdin = filho
            .stdin
            .take()
            .ok_or_else(|| ErroProvedor::Iniciar(std::io::Error::other("stdin do CLI ausente")))?;
        let stdout = filho
            .stdout
            .take()
            .ok_or_else(|| ErroProvedor::Iniciar(std::io::Error::other("stdout do CLI ausente")))?;
        let stderr = filho
            .stderr
            .take()
            .ok_or_else(|| ErroProvedor::Iniciar(std::io::Error::other("stderr do CLI ausente")))?;

        let (tx_eventos, rx_eventos) = mpsc::channel(CAPACIDADE_EVENTOS);
        let (tx_comandos, rx_comandos) = mpsc::channel(CAPACIDADE_COMANDOS);
        let tarefa_stderr = tokio::spawn(drenar_stderr(stderr));
        let grupo = GrupoProcessos::do_lider(filho.id());

        let ator = AtorClaude {
            filho,
            grupo,
            prazo_eof: None,
            stdin: Some(stdin),
            tarefa_stderr: Some(tarefa_stderr),
            tx_eventos,
            rx_comandos,
            comandos_abertos: true,
            prazo_interrupcao: self.prazo_interrupcao,
            prazo_fim: None,
            interrompido_pedido: false,
            sessao_atual: None,
            viu_delta_na_mensagem: false,
            diff: String::new(),
            pendentes: HashMap::new(),
            por_request_id: HashMap::new(),
            ordem_pendentes: Vec::new(),
        };
        tokio::spawn(ator.executar(stdout, pedido.texto, pedido.imagens));
        Ok(Turno::novo(tx_comandos, rx_eventos))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum EstadoPendente {
    Pendente,
    Decidida,
    Cancelada,
}

#[derive(Debug)]
struct AprovacaoRegistrada {
    request_id: String,
    entrada: Value,
    estado: EstadoPendente,
}

enum PassoFluxo {
    Continuar,
    Encerrar,
}

use super::{GrupoProcessos, lancar};

struct AtorClaude {
    filho: Child,
    grupo: GrupoProcessos,
    /// Prazo para o EOF do stdout; `Some` assim que o processo direto do CLI sai.
    prazo_eof: Option<Instant>,
    stdin: Option<ChildStdin>,
    tarefa_stderr: Option<JoinHandle<String>>,
    tx_eventos: mpsc::Sender<EventoProvedor>,
    rx_comandos: mpsc::Receiver<ComandoTurno>,
    comandos_abertos: bool,
    prazo_interrupcao: Duration,
    prazo_fim: Option<Instant>,
    interrompido_pedido: bool,
    sessao_atual: Option<SessaoCliId>,
    viu_delta_na_mensagem: bool,
    diff: String,
    pendentes: HashMap<AprovacaoId, AprovacaoRegistrada>,
    por_request_id: HashMap<String, AprovacaoId>,
    ordem_pendentes: Vec<AprovacaoId>,
}

impl AtorClaude {
    async fn executar(
        mut self,
        stdout: ChildStdout,
        texto_inicial: String,
        imagens: Vec<agi_protocolo::Imagem>,
    ) {
        if let Err(e) = self.enviar_handshake(&texto_inicial, &imagens).await
            && e.kind() != std::io::ErrorKind::BrokenPipe
        {
            self.falhar_com_motivo(format!("falha ao enviar pedido inicial ao CLI: {e}"))
                .await;
            return;
        }

        let mut leitura = BufReader::new(stdout);
        let mut linha = Vec::new();
        loop {
            tokio::select! {
                lidos = leitura.read_until(b'\n', &mut linha) => {
                    match self.tratar_leitura(lidos, &mut linha).await {
                        PassoFluxo::Continuar => {}
                        PassoFluxo::Encerrar => return,
                    }
                }
                cmd = self.rx_comandos.recv(), if self.comandos_abertos => {
                    match cmd {
                        Some(comando) => self.tratar_comando(comando).await,
                        None => self.comandos_abertos = false,
                    }
                }
                () = esperar_prazo(self.prazo_fim), if self.prazo_fim.is_some() => {
                    self.encerrar_por_prazo_interrupcao().await;
                    return;
                }
                _ = self.filho.wait(), if self.prazo_eof.is_none() => {
                    // O CLI saiu: netos ainda podem segurar o stdout. Mata o
                    // grupo e lê o que restou no pipe até o EOF ou o prazo.
                    self.grupo.matar();
                    self.prazo_eof = Some(Instant::now() + PRAZO_EOF_APOS_SAIDA);
                }
                () = esperar_prazo(self.prazo_eof), if self.prazo_eof.is_some() => {
                    self.encerrar_sem_result().await;
                    return;
                }
            }
        }
    }

    async fn enviar_handshake(
        &mut self,
        texto: &str,
        imagens: &[agi_protocolo::Imagem],
    ) -> std::io::Result<()> {
        let content = if imagens.is_empty() {
            json!(texto)
        } else {
            let mut blocos:Vec<_>=imagens.iter().map(|i|json!({"type":"image","source":{"type":"base64","media_type":"image/jpeg","data":i.0}})).collect();
            if !texto.is_empty() {
                blocos.push(json!({"type":"text","text":texto}));
            }
            Value::Array(blocos)
        };
        let init = json!({
            "type": "control_request",
            "request_id": REQUEST_ID_INIT,
            "request": { "subtype": "initialize" }
        });
        let user = json!({
            "type": "user",
            "message": {
                "role": "user",
                "content": content
            }
        });
        self.escrever_json(&init).await?;
        self.escrever_json(&user).await?;
        if let Some(stdin) = self.stdin.as_mut() {
            stdin.flush().await?;
        }
        Ok(())
    }

    async fn tratar_leitura(
        &mut self,
        lidos: std::io::Result<usize>,
        linha: &mut Vec<u8>,
    ) -> PassoFluxo {
        match lidos {
            Ok(0) => {
                self.encerrar_sem_result().await;
                PassoFluxo::Encerrar
            }
            Ok(_) => {
                let passo = self.processar_linha(linha).await;
                linha.clear();
                passo
            }
            Err(e) => {
                self.falhar_com_motivo(format!("erro ao ler stdout do CLI: {e}"))
                    .await;
                PassoFluxo::Encerrar
            }
        }
    }

    async fn processar_linha(&mut self, bytes: &[u8]) -> PassoFluxo {
        let Ok(texto) = std::str::from_utf8(bytes) else {
            self.falhar_com_motivo("saída do CLI em UTF-8 inválido".into())
                .await;
            return PassoFluxo::Encerrar;
        };
        let limpa = texto.trim();
        if limpa.is_empty() {
            return PassoFluxo::Continuar;
        }
        let Ok(valor) = serde_json::from_str::<Value>(limpa) else {
            self.falhar_com_motivo(format!(
                "JSON inválido na saída do CLI: {}",
                resumir_texto(limpa)
            ))
            .await;
            return PassoFluxo::Encerrar;
        };
        let Some(tipo) = valor.get("type").and_then(Value::as_str) else {
            self.falhar_com_motivo("evento do CLI sem campo string 'type'".into())
                .await;
            return PassoFluxo::Encerrar;
        };

        if !self.atualizar_sessao(&valor).await {
            return PassoFluxo::Encerrar;
        }

        match tipo {
            "stream_event" => self.tratar_stream_event(&valor).await,
            "assistant" => self.tratar_assistant(&valor).await,
            "user" => {
                if let Some(resultado) = valor.get("tool_use_result") {
                    self.registrar_diff(resultado);
                }
                PassoFluxo::Continuar
            }
            "control_request" => self.tratar_control_request(&valor).await,
            "control_cancel_request" => self.tratar_control_cancel(&valor).await,
            "control_response" => self.tratar_control_response(&valor).await,
            "result" => {
                self.tratar_result(&valor).await;
                PassoFluxo::Encerrar
            }
            _ => PassoFluxo::Continuar,
        }
    }

    async fn atualizar_sessao(&mut self, valor: &Value) -> bool {
        let Some(id) = valor.get("session_id").and_then(Value::as_str) else {
            return true;
        };
        if id.is_empty() || self.sessao_atual.as_ref().is_some_and(|s| s.0 == id) {
            return true;
        }
        let sessao = SessaoCliId(id.to_owned());
        self.sessao_atual = Some(sessao.clone());
        self.emitir(EventoProvedor::SessaoIdentificada(sessao))
            .await
    }

    async fn tratar_stream_event(&mut self, valor: &Value) -> PassoFluxo {
        let Some(ev) = valor.get("event") else {
            return PassoFluxo::Continuar;
        };
        match ev.get("type").and_then(Value::as_str) {
            Some("message_start") => {
                self.viu_delta_na_mensagem = false;
            }
            Some("content_block_delta") => {
                let delta = ev.get("delta");
                let e_texto =
                    delta.and_then(|d| d.get("type")).and_then(Value::as_str) == Some("text_delta");
                if e_texto
                    && let Some(texto) = delta.and_then(|d| d.get("text")).and_then(Value::as_str)
                    && !texto.is_empty()
                {
                    self.viu_delta_na_mensagem = true;
                    if !self
                        .emitir(EventoProvedor::TextoParcial(texto.to_owned()))
                        .await
                    {
                        return PassoFluxo::Encerrar;
                    }
                }
            }
            _ => {}
        }
        PassoFluxo::Continuar
    }

    async fn tratar_assistant(&mut self, valor: &Value) -> PassoFluxo {
        if self.viu_delta_na_mensagem {
            self.viu_delta_na_mensagem = false;
            return PassoFluxo::Continuar;
        }
        let Some(blocos) = valor.pointer("/message/content").and_then(Value::as_array) else {
            return PassoFluxo::Continuar;
        };
        for bloco in blocos {
            let e_texto = bloco.get("type").and_then(Value::as_str) == Some("text");
            if e_texto
                && let Some(texto) = bloco.get("text").and_then(Value::as_str)
                && !texto.is_empty()
                && !self
                    .emitir(EventoProvedor::TextoParcial(texto.to_owned()))
                    .await
            {
                return PassoFluxo::Encerrar;
            }
        }
        PassoFluxo::Continuar
    }

    async fn tratar_control_request(&mut self, valor: &Value) -> PassoFluxo {
        let request_id = valor
            .get("request_id")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty());
        let subtype = valor.pointer("/request/subtype").and_then(Value::as_str);

        if subtype != Some("can_use_tool") {
            if let Some(req_id) = request_id {
                let erro = json!({
                    "type": "control_response",
                    "response": {
                        "subtype": "error",
                        "request_id": req_id,
                        "error": "subtipo não suportado"
                    }
                });
                let _ = self.escrever_json(&erro).await;
                if let Some(stdin) = self.stdin.as_mut() {
                    let _ = stdin.flush().await;
                }
            }
            return PassoFluxo::Continuar;
        }

        let Some(req_id) = request_id else {
            self.falhar_com_motivo("control_request can_use_tool sem request_id".into())
                .await;
            return PassoFluxo::Encerrar;
        };
        let Some(ferramenta) = valor
            .pointer("/request/tool_name")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
        else {
            self.falhar_com_motivo("control_request can_use_tool sem tool_name".into())
                .await;
            return PassoFluxo::Encerrar;
        };

        if self.por_request_id.contains_key(req_id) {
            return PassoFluxo::Continuar;
        }

        let entrada = match valor.pointer("/request/input") {
            Some(v) if !v.is_null() => v.clone(),
            _ => json!({}),
        };
        let aprovacao = gerar_aprovacao_id(ID);
        self.por_request_id
            .insert(req_id.to_owned(), aprovacao.clone());
        self.ordem_pendentes.push(aprovacao.clone());
        self.pendentes.insert(
            aprovacao.clone(),
            AprovacaoRegistrada {
                request_id: req_id.to_owned(),
                entrada: entrada.clone(),
                estado: EstadoPendente::Pendente,
            },
        );
        if self
            .emitir(EventoProvedor::AprovacaoPendente {
                aprovacao,
                ferramenta: ferramenta.to_owned(),
                entrada,
            })
            .await
        {
            PassoFluxo::Continuar
        } else {
            PassoFluxo::Encerrar
        }
    }

    async fn tratar_control_cancel(&mut self, valor: &Value) -> PassoFluxo {
        let req_id = valor
            .get("request_id")
            .and_then(Value::as_str)
            .or_else(|| valor.pointer("/request/request_id").and_then(Value::as_str));
        let Some(req_id) = req_id else {
            return PassoFluxo::Continuar;
        };
        let Some(aprovacao) = self.por_request_id.get(req_id).cloned() else {
            return PassoFluxo::Continuar;
        };
        let cancelou = if let Some(item) = self.pendentes.get_mut(&aprovacao)
            && item.estado == EstadoPendente::Pendente
        {
            item.estado = EstadoPendente::Cancelada;
            true
        } else {
            false
        };
        if cancelou
            && !self
                .emitir(EventoProvedor::AprovacaoCancelada { aprovacao })
                .await
        {
            return PassoFluxo::Encerrar;
        }
        PassoFluxo::Continuar
    }

    async fn tratar_control_response(&mut self, valor: &Value) -> PassoFluxo {
        let Some(resp) = valor.get("response") else {
            return PassoFluxo::Continuar;
        };
        let req_id = resp.get("request_id").and_then(Value::as_str);
        let subtype = resp.get("subtype").and_then(Value::as_str);
        if req_id == Some(REQUEST_ID_INIT) && subtype == Some("error") {
            let msg = resp
                .get("error")
                .and_then(Value::as_str)
                .unwrap_or("falha no handshake inicial do Claude");
            self.falhar_com_motivo(msg.to_owned()).await;
            return PassoFluxo::Encerrar;
        }
        PassoFluxo::Continuar
    }

    fn registrar_diff(&mut self, resultado: &Value) {
        let (Some(arquivo), Some(hunks)) = (
            resultado["filePath"].as_str(),
            resultado["structuredPatch"].as_array(),
        ) else {
            return;
        };
        if hunks.is_empty() || self.diff.len() >= 120_000 {
            return;
        }
        self.diff.extend(arquivo.chars().take(4096));
        self.diff.push('\n');
        for hunk in hunks {
            let Some(linhas) = hunk["lines"].as_array() else {
                continue;
            };
            for linha in linhas.iter().filter_map(Value::as_str) {
                self.diff.extend(
                    linha
                        .chars()
                        .take(120_000usize.saturating_sub(self.diff.len())),
                );
                self.diff.push('\n');
                if self.diff.len() >= 120_000 {
                    return;
                }
            }
        }
    }

    async fn tratar_result(&mut self, valor: &Value) {
        if !self.diff.is_empty() {
            let diff = std::mem::take(&mut self.diff);
            let _ = self.emitir(EventoProvedor::Diff(diff)).await;
        }
        if let Some(uso) = extrair_uso(valor)
            && !self.emitir(EventoProvedor::Uso(uso)).await
        {
            self.fechar_e_aguardar().await;
            return;
        }
        if !self.cancelar_pendentes().await {
            self.fechar_e_aguardar().await;
            return;
        }
        let subtype = valor.get("subtype").and_then(Value::as_str);
        let is_error = valor
            .get("is_error")
            .and_then(Value::as_bool)
            .unwrap_or(false);

        let evento_final = if subtype == Some("success") && !is_error {
            EventoProvedor::TurnoConcluido
        } else if self.interrompido_pedido {
            EventoProvedor::TurnoInterrompido
        } else {
            EventoProvedor::TurnoFalhou {
                motivo: extrair_motivo_erro(valor),
            }
        };
        let _ = self.emitir(evento_final).await;
        self.fechar_e_aguardar().await;
    }

    async fn encerrar_sem_result(&mut self) {
        self.stdin.take();
        let status = self.aguardar_saida().await;
        let stderr = self.recolher_stderr().await;
        if !self.cancelar_pendentes().await {
            return;
        }
        let evento_final = if self.interrompido_pedido {
            EventoProvedor::TurnoInterrompido
        } else {
            EventoProvedor::TurnoFalhou {
                motivo: formatar_saida_sem_result(status, &stderr),
            }
        };
        let _ = self.emitir(evento_final).await;
    }

    async fn tratar_comando(&mut self, comando: ComandoTurno) {
        match comando {
            ComandoTurno::Decidir {
                aprovacao,
                decisao,
                resposta,
            } => {
                let res = self.decidir(&aprovacao, decisao).await;
                let _ = resposta.send(res);
            }
            ComandoTurno::Interromper { resposta } => {
                let res = self.interromper().await;
                let _ = resposta.send(res);
            }
        }
    }

    async fn decidir(
        &mut self,
        aprovacao: &AprovacaoId,
        decisao: Decisao,
    ) -> Result<ResultadoDecisao, ErroProvedor> {
        let Some(item) = self.pendentes.get(aprovacao) else {
            return Err(ErroProvedor::AprovacaoDesconhecida);
        };
        match item.estado {
            EstadoPendente::Decidida => return Ok(ResultadoDecisao::Repetida),
            EstadoPendente::Cancelada => return Err(ErroProvedor::AprovacaoCancelada),
            EstadoPendente::Pendente => {}
        }

        let payload_decisao = match decisao {
            Decisao::Aprovar => json!({
                "behavior": "allow",
                "updatedInput": item.entrada
            }),
            Decisao::Recusar => json!({
                "behavior": "deny",
                "message": "Recusado pelo usuário."
            }),
        };
        let resposta = json!({
            "type": "control_response",
            "response": {
                "subtype": "success",
                "request_id": item.request_id,
                "response": payload_decisao
            }
        });

        self.escrever_json(&resposta)
            .await
            .map_err(ErroProvedor::Escrita)?;
        if let Some(stdin) = self.stdin.as_mut() {
            stdin.flush().await.map_err(ErroProvedor::Escrita)?;
        }
        if let Some(item) = self.pendentes.get_mut(aprovacao) {
            item.estado = EstadoPendente::Decidida;
        }
        Ok(ResultadoDecisao::Enviada)
    }

    async fn interromper(&mut self) -> Result<(), ErroProvedor> {
        if self.interrompido_pedido {
            return Ok(());
        }
        self.interrompido_pedido = true;
        self.prazo_fim = Some(Instant::now() + self.prazo_interrupcao);
        let req = json!({
            "type": "control_request",
            "request_id": REQUEST_ID_INTERRUPT,
            "request": { "subtype": "interrupt" }
        });
        match self.escrever_json(&req).await {
            Ok(()) => {
                if let Some(stdin) = self.stdin.as_mut()
                    && let Err(e) = stdin.flush().await
                    && e.kind() != std::io::ErrorKind::BrokenPipe
                {
                    return Err(ErroProvedor::Escrita(e));
                }
                Ok(())
            }
            Err(e) if e.kind() == std::io::ErrorKind::BrokenPipe => Ok(()),
            Err(e) => Err(ErroProvedor::Escrita(e)),
        }
    }

    async fn escrever_json(&mut self, valor: &Value) -> std::io::Result<()> {
        let Some(stdin) = self.stdin.as_mut() else {
            return Err(std::io::Error::new(
                std::io::ErrorKind::BrokenPipe,
                "stdin do CLI fechado",
            ));
        };
        let mut linha = serde_json::to_string(valor).map_err(std::io::Error::other)?;
        linha.push('\n');
        // Um CLI que parou de ler o stdin enche o pipe; sem prazo o ator
        // travaria e nem a interrupção seria atendida.
        tokio::time::timeout(PRAZO_ESCRITA, stdin.write_all(linha.as_bytes()))
            .await
            .map_err(|_| {
                std::io::Error::new(
                    std::io::ErrorKind::TimedOut,
                    "CLI não consumiu o stdin dentro do prazo",
                )
            })?
    }

    async fn emitir(&mut self, evento: EventoProvedor) -> bool {
        let tx_eventos = self.tx_eventos.clone();
        let mut evento = Some(evento);
        loop {
            tokio::select! {
                perm = tx_eventos.reserve() => {
                    match perm {
                        Ok(slot) => {
                            if let Some(ev) = evento.take() {
                                slot.send(ev);
                            }
                            return true;
                        }
                        Err(_) => return false,
                    }
                }
                cmd = self.rx_comandos.recv(), if self.comandos_abertos => {
                    match cmd {
                        Some(comando) => self.tratar_comando(comando).await,
                        None => self.comandos_abertos = false,
                    }
                }
            }
        }
    }

    async fn cancelar_pendentes(&mut self) -> bool {
        let mut para_cancelar = Vec::new();
        for id in &self.ordem_pendentes {
            if let Some(item) = self.pendentes.get_mut(id)
                && item.estado == EstadoPendente::Pendente
            {
                item.estado = EstadoPendente::Cancelada;
                para_cancelar.push(id.clone());
            }
        }
        for aprovacao in para_cancelar {
            if !self
                .emitir(EventoProvedor::AprovacaoCancelada { aprovacao })
                .await
            {
                return false;
            }
        }
        true
    }

    async fn falhar_com_motivo(&mut self, motivo: String) {
        self.stdin.take();
        self.grupo.matar();
        let _ = self.aguardar_saida().await;
        if let Some(tarefa) = self.tarefa_stderr.take() {
            tarefa.abort();
        }
        if self.cancelar_pendentes().await {
            let _ = self.emitir(EventoProvedor::TurnoFalhou { motivo }).await;
        }
    }

    async fn encerrar_por_prazo_interrupcao(&mut self) {
        self.stdin.take();
        self.grupo.matar();
        let _ = self.aguardar_saida().await;
        if let Some(tarefa) = self.tarefa_stderr.take() {
            tarefa.abort();
        }
        if self.cancelar_pendentes().await {
            let _ = self.emitir(EventoProvedor::TurnoInterrompido).await;
        }
    }

    async fn fechar_e_aguardar(&mut self) {
        self.stdin.take();
        let _ = self.aguardar_saida().await;
        if let Some(tarefa) = self.tarefa_stderr.take() {
            tarefa.abort();
        }
    }

    async fn aguardar_saida(&mut self) -> Option<ExitStatus> {
        let status = if let Ok(Ok(status)) =
            tokio::time::timeout(self.prazo_interrupcao, self.filho.wait()).await
        {
            Some(status)
        } else {
            self.grupo.matar();
            let _ = self.filho.kill().await;
            self.filho.wait().await.ok()
        };
        // Sobras do **Turno** (ferramentas ainda rodando) morrem com ele.
        self.grupo.matar();
        status
    }

    async fn recolher_stderr(&mut self) -> String {
        let Some(mut tarefa) = self.tarefa_stderr.take() else {
            return String::new();
        };
        tokio::select! {
            res = &mut tarefa => res.unwrap_or_default(),
            () = tokio::time::sleep(Duration::from_millis(250)) => {
                tarefa.abort();
                String::new()
            }
        }
    }
}

async fn esperar_prazo(prazo: Option<Instant>) {
    match prazo {
        Some(alvo) => tokio::time::sleep_until(alvo).await,
        None => std::future::pending().await,
    }
}

async fn drenar_stderr(mut stderr: ChildStderr) -> String {
    let mut capturado = Vec::new();
    let mut buf = [0_u8; 1024];
    loop {
        match stderr.read(&mut buf).await {
            Ok(0) | Err(_) => break,
            Ok(n) => {
                let restante = LIMITE_STDERR.saturating_sub(capturado.len());
                if restante > 0 {
                    capturado.extend_from_slice(&buf[..n.min(restante)]);
                }
            }
        }
    }
    String::from_utf8_lossy(&capturado).trim().to_owned()
}

fn extrair_uso(valor: &Value) -> Option<Uso> {
    let usage = valor.get("usage")?;
    let tokens_entrada = usage.get("input_tokens").and_then(Value::as_u64);
    let tokens_saida = usage.get("output_tokens").and_then(Value::as_u64);
    if tokens_entrada.is_none() && tokens_saida.is_none() {
        return None;
    }
    Some(Uso {
        tokens_entrada: tokens_entrada.unwrap_or(0),
        tokens_saida: tokens_saida.unwrap_or(0),
    })
}

fn extrair_motivo_erro(valor: &Value) -> String {
    if let Some(erros) = valor.get("errors").and_then(Value::as_array) {
        let msgs: Vec<&str> = erros
            .iter()
            .filter_map(Value::as_str)
            .filter(|s| !s.is_empty())
            .collect();
        if !msgs.is_empty() {
            return msgs.join("; ");
        }
    }
    if let Some(res) = valor
        .get("result")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
    {
        return res.to_owned();
    }
    if let Some(sub) = valor
        .get("subtype")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
    {
        return format!("CLI encerrou com {sub}");
    }
    "CLI do Claude falhou sem motivo detalhado".to_owned()
}

fn formatar_saida_sem_result(status: Option<ExitStatus>, stderr: &str) -> String {
    let codigo = match status.and_then(|s| s.code()) {
        Some(c) => format!("código {c}"),
        None => "sinal".to_owned(),
    };
    if stderr.is_empty() {
        format!("CLI do Claude encerrou sem result ({codigo})")
    } else {
        format!("CLI do Claude encerrou sem result ({codigo}): {stderr}")
    }
}

fn resumir_texto(texto: &str) -> String {
    let limite = 120;
    if texto.chars().count() <= limite {
        return texto.to_owned();
    }
    let prefixo: String = texto.chars().take(limite).collect();
    format!("{prefixo}...")
}
