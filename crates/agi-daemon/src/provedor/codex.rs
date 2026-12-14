//! Adaptador do Codex app-server via JSON-RPC em stdio.

use std::collections::HashMap;
use std::path::PathBuf;
use std::process::Stdio;
use std::time::Duration;

use agi_protocolo::{AprovacaoId, Decisao, Permissao};
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStdin, Command};
use tokio::sync::mpsc;

use super::codex_rpc as rpc;
use super::{
    ComandoTurno, ErroProvedor, EventoProvedor, PedidoTurno, Provedor, ResultadoDecisao, Turno,
    gerar_aprovacao_id,
};
use crate::diario::{ProvedorId, SessaoCliId};

pub const ID: &str = "codex";
const MAX_LINHA: usize = 8 * 1024 * 1024;
const PRAZO_ENCERRAMENTO: Duration = Duration::from_secs(5);

#[derive(Debug, Clone)]
pub struct Codex {
    executavel: PathBuf,
}

impl Default for Codex {
    fn default() -> Self {
        Self::new(ID)
    }
}

impl Codex {
    #[must_use]
    pub fn new(executavel: impl Into<PathBuf>) -> Self {
        Self {
            executavel: executavel.into(),
        }
    }
}

impl Provedor for Codex {
    fn id(&self) -> ProvedorId {
        ProvedorId(ID.into())
    }

    fn iniciar_turno(&self, pedido: PedidoTurno) -> Result<Turno, ErroProvedor> {
        let mut child = super::lancar(
            Command::new(&self.executavel)
                .arg("app-server")
                .current_dir(&pedido.projeto)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .process_group(0)
                .kill_on_drop(true),
        )
        .map_err(ErroProvedor::Iniciar)?;
        let stdin = child
            .stdin
            .take()
            .ok_or_else(|| ErroProvedor::Iniciar(std::io::Error::other("stdin ausente")))?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| ErroProvedor::Iniciar(std::io::Error::other("stdout ausente")))?;
        let (txe, rxe) = mpsc::channel(256);
        let (txc, rxc) = mpsc::channel(32);
        tokio::spawn(
            Ator {
                _grupo: super::GrupoProcessos::do_lider(child.id()),
                child,
                stdin: Some(stdin),
                rx: rxc,
                tx: txe,
                pedido,
                seq: 0,
                thread: None,
                limite_ate: None,
                turno: None,
                pendentes: HashMap::new(),
                interrompido: false,
                done: false,
            }
            .run(stdout),
        );
        Ok(Turno::novo(txc, rxe))
    }
}

struct Pendente {
    pergunta: bool,
    rpc: Value,
    estado: Estado,
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Estado {
    Pendente,
    Decidida,
    Cancelada,
}
struct Ator {
    _grupo: super::GrupoProcessos,
    child: Child,
    stdin: Option<ChildStdin>,
    rx: mpsc::Receiver<ComandoTurno>,
    tx: mpsc::Sender<EventoProvedor>,
    pedido: PedidoTurno,
    seq: u64,
    thread: Option<String>,
    limite_ate: Option<u64>,
    turno: Option<String>,
    pendentes: HashMap<AprovacaoId, Pendente>,
    interrompido: bool,
    done: bool,
}
impl Ator {
    async fn run(mut self, stdout: tokio::process::ChildStdout) {
        let mut reader = BufReader::new(stdout);
        let mut line = Vec::new();
        if self
            .request(
                "initialize",
                json!({"clientInfo":{"name":"agi","version":"0.1.0"}}),
            )
            .await
            .is_err()
        {
            self.finish(false, "falha no initialize").await;
            return;
        }
        let mut pending: HashMap<Value, String> = HashMap::new();
        let initid = self.seq;
        pending.insert(json!(initid), "initialize".into());
        let mut prazo = None;
        let inicio = tokio::time::Instant::now() + Duration::from_secs(60);

        loop {
            let mut limitado = (&mut reader).take((MAX_LINHA - line.len()) as u64);
            tokio::select! {
                () = tokio::time::sleep_until(inicio), if self.turno.is_none() => {
                    self.finish(false,"Codex não iniciou o Turno no prazo").await;
                    break;
                }
                read = limitado.read_until(b'\n', &mut line) => {
                    match read {
                        Ok(0) => { self.finish(false, "Codex encerrou a conexão").await; break; }
                        Ok(_) => {
                            if line.len() >= MAX_LINHA {
                                self.finish(false,"linha do Codex excede o limite").await;
                                break;
                            }
                            let Ok(msg)=serde_json::from_slice::<Value>(&line) else {
                                self.finish(false,"JSON inválido do Codex").await;
                                break;
                            };
                            line.clear();
                            self.message(msg, &mut pending).await;
                            if self.done { break; }
                        }
                        Err(e) => { self.finish(false, &format!("erro lendo Codex: {e}")).await; break; }
                    }
                },
                cmd = self.rx.recv() => match cmd {
                    Some(ComandoTurno::Decidir{aprovacao, decisao, resposta}) => { let result=self.decide(&aprovacao, decisao).await; let _=resposta.send(result); }
                    Some(ComandoTurno::Interromper{resposta}) => { let result=self.interrupt(&mut pending).await; let _=resposta.send(result); prazo=Some(tokio::time::Instant::now()+PRAZO_ENCERRAMENTO); if self.turno.is_none() {self.finish(false,"interrompido").await;break;} }
                    None => { self.finish(false,"controle fechado").await; break; },
                },
                () = async { if let Some(fim)=prazo { tokio::time::sleep_until(fim).await; } }, if prazo.is_some() => { self.finish(false,"interrupção").await; break; }
            }
        }
    }
    // Finalização é sinalizada por mensagem turn/completed.
    async fn request(&mut self, method: &str, params: Value) -> std::io::Result<()> {
        self.seq += 1;
        self.write(rpc::pedido(self.seq, method, params)).await
    }
    async fn write(&mut self, value: Value) -> std::io::Result<()> {
        let stdin = self
            .stdin
            .as_mut()
            .ok_or_else(|| std::io::Error::new(std::io::ErrorKind::BrokenPipe, "stdin fechado"))?;
        let mut s = serde_json::to_vec(&value).map_err(std::io::Error::other)?;
        s.push(b'\n');
        tokio::time::timeout(Duration::from_secs(30), stdin.write_all(&s))
            .await
            .map_err(|_| {
                std::io::Error::new(std::io::ErrorKind::TimedOut, "timeout escrevendo Codex")
            })??;
        stdin.flush().await
    }
    async fn start_turn(&mut self, pending: &mut HashMap<Value, String>) {
        if self
            .write(rpc::notificacao("initialized", None))
            .await
            .is_err()
        {
            self.finish(false, "falha no initialized").await;
            return;
        }
        let (approval, sandbox) = match self.pedido.permissao {
            Permissao::Leitura => ("never", "read-only"),
            Permissao::Edicao | Permissao::Auto => ("on-request", "workspace-write"),
            Permissao::Padrao => ("untrusted", "read-only"),
            Permissao::Total => ("never", "danger-full-access"),
        };
        let mut params =
            json!({"cwd":self.pedido.projeto,"approvalPolicy":approval,"sandbox":sandbox});
        params["approvalsReviewer"] = json!(if self.pedido.permissao == Permissao::Auto {
            "auto_review"
        } else {
            "user"
        });
        let method = if let Some(sessao) = &self.pedido.sessao {
            params["threadId"] = json!(sessao.0);
            "thread/resume"
        } else {
            "thread/start"
        };
        self.enviar(method, params, pending).await;
    }
    async fn enviar(&mut self, method: &str, params: Value, pending: &mut HashMap<Value, String>) {
        if let Err(e) = self.request(method, params).await {
            self.finish(false, &e.to_string()).await;
        } else {
            pending.insert(json!(self.seq), method.into());
        }
    }
    async fn begin_turn(&mut self, pending: &mut HashMap<Value, String>) {
        let mut params = json!({"threadId":self.thread,"input":super::entrada_codex(&self.pedido.texto,&self.pedido.anexos)});
        if let Some(modelo) = &self.pedido.modelo {
            params["model"] = json!(modelo);
        }
        if let Some(esforco) = &self.pedido.esforco {
            params["effort"] = json!(esforco);
        }
        self.enviar("turn/start", params, pending).await;
    }
    async fn message(&mut self, msg: Value, pending: &mut HashMap<Value, String>) {
        if let Some(id) = msg.get("id") {
            if rpc::eh_pedido_servidor(&msg) {
                let method = msg["method"].as_str().unwrap_or_default();
                self.server_request(
                    id.clone(),
                    method,
                    msg.get("params").cloned().unwrap_or_default(),
                )
                .await;
                return;
            }
            let Some(kind) = pending.remove(id) else {
                self.finish(false, "resposta do Codex com id desconhecido")
                    .await;
                return;
            };
            // O app-server 0.177.1 omite jsonrpc nas respostas em stdio.
            if msg.get("jsonrpc").is_some_and(|v| v != "2.0")
                || msg.get("result").is_some() == msg.get("error").is_some()
            {
                self.finish(false, "resposta JSON-RPC inválida do Codex")
                    .await;
                return;
            }
            if msg.get("error").is_some() {
                self.finish(
                    false,
                    msg.pointer("/error/message")
                        .and_then(Value::as_str)
                        .unwrap_or("erro JSON-RPC do Codex"),
                )
                .await;
                self.done = true;
                return;
            }
            let result = &msg["result"];
            match kind.as_str() {
                "initialize" if result["userAgent"].as_str().is_some_and(|s| !s.is_empty()) => {
                    self.start_turn(pending).await;
                }
                "initialize" => self.finish(false, "initialize sem userAgent").await,
                "thread/start" | "thread/resume" => {
                    if let Some(t) = result.pointer("/thread/id").and_then(Value::as_str) {
                        self.thread = Some(t.into());
                        let _ = self
                            .tx
                            .send(EventoProvedor::SessaoIdentificada(SessaoCliId(t.into())))
                            .await;
                        self.begin_turn(pending).await;
                    } else {
                        self.finish(false, "thread.id ausente").await;
                    }
                }
                "turn/start" => {
                    self.turno = result
                        .pointer("/turn/id")
                        .and_then(Value::as_str)
                        .map(str::to_owned);
                    if self.turno.is_none() {
                        self.finish(false, "turn.id ausente").await;
                    }
                }
                _ => {}
            }
            return;
        }
        self.notificacao(&msg).await;
    }
    async fn notificacao(&mut self, msg: &Value) {
        let Some(method) = msg.get("method").and_then(Value::as_str) else {
            return;
        };
        let p = &msg["params"];
        if method == "account/rateLimits/updated" {
            let limites = &p["rateLimits"];
            self.limite_ate = ["primary", "secondary"]
                .iter()
                .map(|k| &limites[*k])
                .filter(|janela| janela["usedPercent"].as_f64().is_some_and(|p| p >= 100.))
                .filter_map(|janela| janela["resetsAt"].as_u64())
                .max();
            return;
        }
        if !self.do_turno(p) {
            return;
        }
        match method {
            "turn/diff/updated" => {
                if let Some(diff) = p["diff"].as_str() {
                    let _ = self
                        .tx
                        .send(EventoProvedor::Diff(diff.chars().take(120_000).collect()))
                        .await;
                }
            }
            "thread/tokenUsage/updated" => {
                let uso = &p["tokenUsage"]["last"];
                if let (Some(tokens_entrada), Some(tokens_saida)) =
                    (uso["inputTokens"].as_u64(), uso["outputTokens"].as_u64())
                {
                    let _ = self
                        .tx
                        .send(EventoProvedor::Uso(super::Uso {
                            tokens_entrada,
                            tokens_saida,
                            janela: p["tokenUsage"]["modelContextWindow"].as_u64(),
                            cache: uso["cachedInputTokens"].as_u64(),
                        }))
                        .await;
                }
            }
            "item/agentMessage/delta" => {
                if let Some(s) = p.get("delta").and_then(Value::as_str) {
                    let _ = self.tx.send(EventoProvedor::TextoParcial(s.into())).await;
                }
            }
            "turn/completed" => {
                let status = p
                    .pointer("/turn/status")
                    .and_then(Value::as_str)
                    .unwrap_or("");
                let erro = &p["turn"]["error"];
                let motivo = if erro["codexErrorInfo"] == "usageLimitExceeded" {
                    "Limite de uso do Codex atingido"
                } else {
                    erro["message"].as_str().unwrap_or(status)
                };
                self.finish(status == "completed", motivo).await;
                self.done = true;
            }
            _ => {}
        }
    }
    fn do_turno(&self, p: &Value) -> bool {
        self.thread.is_some()
            && self.turno.is_some()
            && p["threadId"].as_str() == self.thread.as_deref()
            && p["turnId"]
                .as_str()
                .or_else(|| p.pointer("/turn/id").and_then(Value::as_str))
                == self.turno.as_deref()
    }
    async fn server_request(&mut self, id: Value, method: &str, params: Value) {
        let pergunta = method == "item/tool/requestUserInput"
            && params["questions"].as_array().is_some_and(|qs| {
                !qs.is_empty()
                    && qs.iter().all(|q| {
                        q["id"].is_string() && q["question"].is_string() && q["isSecret"] != true
                    })
            });
        if self.interrompido
            || !self.do_turno(&params)
            || !(pergunta || rpc::eh_pedido_aprovacao(method))
        {
            let _ = self
                .write(rpc::erro(id, -32601, "pedido não suportado"))
                .await;
            return;
        }
        let approval = gerar_aprovacao_id(ID);
        let (tool, input) = if pergunta {
            ("requestUserInput", params)
        } else if method == "item/commandExecution/requestApproval" {
            ("commandExecution", params)
        } else {
            ("fileChange", params)
        };
        self.pendentes.insert(
            approval.clone(),
            Pendente {
                pergunta,
                rpc: id,
                estado: Estado::Pendente,
            },
        );
        let _ = self
            .tx
            .send(EventoProvedor::AprovacaoPendente {
                aprovacao: approval,
                ferramenta: tool.into(),
                entrada: input,
            })
            .await;
    }
    async fn decide(
        &mut self,
        id: &AprovacaoId,
        decision: Decisao,
    ) -> Result<ResultadoDecisao, ErroProvedor> {
        if self.interrompido {
            return Err(ErroProvedor::AprovacaoCancelada);
        }
        let Some(p) = self.pendentes.get(id) else {
            return Err(ErroProvedor::AprovacaoDesconhecida);
        };
        if p.estado == Estado::Decidida {
            return Ok(ResultadoDecisao::Repetida);
        }
        if p.estado == Estado::Cancelada {
            return Err(ErroProvedor::AprovacaoCancelada);
        }
        let rpc = p.rpc.clone();
        let mensagem = if p.pergunta {
            let mut answers = serde_json::Map::new();
            if let Decisao::Responder(respostas) = decision {
                for (id, texto) in respostas {
                    answers.insert(id, json!({"answers":[texto]}));
                }
            }
            rpc::resposta(rpc, json!({"answers":answers}))
        } else {
            rpc::resposta_aprovacao(rpc, decision == Decisao::Aprovar)
        };
        self.write(mensagem).await.map_err(ErroProvedor::Escrita)?;
        if let Some(p) = self.pendentes.get_mut(id) {
            p.estado = Estado::Decidida;
        }
        Ok(ResultadoDecisao::Enviada)
    }
    async fn interrupt(
        &mut self,
        pending: &mut HashMap<Value, String>,
    ) -> Result<(), ErroProvedor> {
        if self.interrompido {
            return Ok(());
        }
        self.interrompido = true;
        let (Some(thread), Some(turn)) = (self.thread.clone(), self.turno.clone()) else {
            return Ok(());
        };
        self.seq += 1;
        let id = json!(self.seq);
        pending.insert(id.clone(), "turn/interrupt".into());
        self.write(json!({"jsonrpc":"2.0","id":id,"method":"turn/interrupt","params":{"threadId":thread,"turnId":turn}})).await.map_err(ErroProvedor::Escrita)
    }
    async fn finish(&mut self, success: bool, reason: &str) {
        self.done = true;
        for (id, p) in &mut self.pendentes {
            if p.estado == Estado::Pendente {
                p.estado = Estado::Cancelada;
                let _ = self
                    .tx
                    .send(EventoProvedor::AprovacaoCancelada {
                        aprovacao: id.clone(),
                    })
                    .await;
            }
        }
        let event = if self.interrompido || reason == "interrupted" {
            EventoProvedor::TurnoInterrompido
        } else if success {
            EventoProvedor::TurnoConcluido
        } else if let Some(ate) = self.limite_ate
            && (reason == "Limite de uso do Codex atingido" || reason.contains("usage limit"))
        {
            EventoProvedor::LimiteAtingido {
                motivo: reason.into(),
                ate,
            }
        } else {
            EventoProvedor::TurnoFalhou {
                motivo: reason.into(),
            }
        };
        let _ = self.tx.send(event).await;
        self.stdin.take();
        let _ = tokio::time::timeout(PRAZO_ENCERRAMENTO, self.child.wait()).await;
        let _ = self.child.kill().await;
    }
}
