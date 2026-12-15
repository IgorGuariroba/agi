//! Socket Unix da UI (ADR 0010): lê `Comando`s em JSON Lines e devolve
//! `Evento`s do [`Publicador`].
//!
//! Linhas inválidas (JSON, versão ou UTF-8) e decisões recusadas vão para o
//! log e não derrubam a conexão. Quando o cliente fecha a escrita (EOF), o
//! que já existia é entregue antes de fechar a escrita do lado do daemon.
//!
//! Se o replay do diário falha (no `Assinar` ou ao repor um assinante lento),
//! a conexão é fechada: é o aviso, sem mudar o protocolo, para a UI
//! reconectar e reassinar desde a última sequência que aplicou.

use std::io;

use agi_protocolo::{Comando, Mensagem, RespostaHarness, ResultadoHarness, codificar, decodificar};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::unix::OwnedWriteHalf;
use tokio::net::{UnixListener, UnixStream};

use crate::diario::{ErroDiario, Resultado};
use crate::publicador::{Assinatura, Publicador};
use crate::turnos::Turnos;

#[derive(Debug)]
pub struct Servidor {
    publicador: Publicador,
    turnos: Option<Turnos>,
}

impl Servidor {
    #[must_use]
    pub fn new(publicador: Publicador) -> Self {
        Self {
            publicador,
            turnos: None,
        }
    }

    /// Servidor ligado ao orquestrador de **Turnos** (aceita `EnviarPedido`,
    /// `Decidir` e `Interromper` além de `Assinar`).
    #[must_use]
    pub fn com_turnos(turnos: Turnos) -> Self {
        Self {
            publicador: turnos.publicador().clone(),
            turnos: Some(turnos),
        }
    }

    /// Aceita conexões para sempre; cada uma roda em sua própria tarefa.
    ///
    /// # Errors
    ///
    /// Propaga o erro do ouvinte se não for possível aceitar uma nova conexão.
    pub async fn servir(self, ouvinte: UnixListener) -> io::Result<()> {
        loop {
            let (conexao, _) = ouvinte.accept().await?;
            let publicador = self.publicador.clone();
            let turnos = self.turnos.clone();
            tokio::spawn(async move {
                if let Err(e) = atender(conexao, &publicador, turnos.as_ref()).await {
                    eprintln!("conexão encerrada com erro: {e}");
                }
            });
        }
    }
}

async fn atender(
    conexao: UnixStream,
    publicador: &Publicador,
    turnos: Option<&Turnos>,
) -> io::Result<()> {
    let (leitura, mut escrita) = conexao.into_split();
    let mut leitura = BufReader::new(leitura);
    // Fica fora do laço: `read_until` acumula aqui se o `select!` cancelar no meio.
    let mut linha = Vec::new();
    let mut assinatura: Option<Assinatura> = None;
    loop {
        tokio::select! {
            lidos = leitura.read_until(b'\n', &mut linha) => {
                if lidos? == 0 {
                    return encerrar(escrita, assinatura, publicador).await;
                }
                if let Some(nova) = tratar(&mut linha, &mut escrita, publicador, turnos).await? {
                    assinatura = Some(nova);
                }
                linha.clear();
            }
            evento = proximo(assinatura.as_mut()), if assinatura.is_some() => {
                match evento.map_err(io::Error::other)? {
                    Some(ev) => {
                        let saida = codificar(&ev).map_err(io::Error::other)?;
                        escrita.write_all(saida.as_bytes()).await?;
                    }
                    None => assinatura = None,
                }
            }
        }
    }
}

/// EOF do cliente (ele fechou a escrita): entrega o que já existia até agora
/// (replay pendente e eventos já aceitos) e só então fecha a escrita.
async fn encerrar(
    mut escrita: OwnedWriteHalf,
    assinatura: Option<Assinatura>,
    publicador: &Publicador,
) -> io::Result<()> {
    if let Some(mut a) = assinatura {
        let alvo = publicador.ultima().await;
        while a.ultima().0 < alvo.0
            && let Some(ev) = a.proximo().await.map_err(io::Error::other)?
        {
            let saida = codificar(&ev).map_err(io::Error::other)?;
            escrita.write_all(saida.as_bytes()).await?;
        }
    }
    escrita.shutdown().await
}

async fn proximo(
    assinatura: Option<&mut Assinatura>,
) -> Result<Option<agi_protocolo::Evento>, ErroDiario> {
    match assinatura {
        Some(a) => a.proximo().await,
        None => std::future::pending().await,
    }
}

/// Trata uma linha recebida; devolve a nova assinatura se for `Assinar`.
/// Erro só quando o replay do `Assinar` falha: a conexão deve ser fechada.
async fn tratar(
    bytes: &mut Vec<u8>,
    escrita: &mut OwnedWriteHalf,
    publicador: &Publicador,
    turnos: Option<&Turnos>,
) -> io::Result<Option<Assinatura>> {
    // Uma linha com anexos pode ter vários MiB. Transfere o buffer inteiro
    // para o parser sem duplicar os dados nem reter a alocação na conexão.
    let comando = if bytes.len() > 64 * 1024 {
        let linha = std::mem::take(bytes);
        tokio::task::spawn_blocking(move || ler_comando(&linha)).await?
    } else {
        ler_comando(bytes)
    };
    let Some(comando) = comando else {
        return Ok(None);
    };
    match comando {
        Comando::Assinar { desde } => {
            let assinatura = publicador
                .assinar(desde)
                .await
                .map_err(|e| io::Error::other(format!("replay desde {} falhou: {e}", desde.0)))?;
            return Ok(Some(assinatura));
        }
        Comando::Decidir {
            comando,
            aprovacao,
            decisao,
        } => {
            decidir(turnos, publicador, comando, aprovacao, decisao).await;
        }
        pedido @ (Comando::EnviarMultimodal { .. }
        | Comando::EnviarPedido { .. }
        | Comando::EnviarPedidoConfigurado { .. }
        | Comando::EnviarNoProjeto { .. }) => tratar_pedido(escrita, turnos, pedido).await?,
        Comando::Interromper { thread, .. } => match turnos {
            Some(t) => {
                if let Err(e) = t.interromper(&thread).await {
                    eprintln!("interrupção para {thread:?} recusada: {e}");
                }
            }
            None => eprintln!("comando ainda não suportado: Interromper({thread:?})"),
        },
        Comando::RegistrarEdicaoHarness { comando, registro } => {
            tratar_registrar_harness(escrita, publicador, comando, &registro).await?;
        }
        Comando::ImportarThread {
            comando,
            thread,
            destino,
            sessao,
            pedido,
            resposta,
            inicio_unix_s,
        } => {
            let importacao = Importacao {
                thread: thread.clone(),
                destino,
                sessao,
                pedido,
                resposta,
                inicio_unix_s,
            };
            if let Err(motivo) = importar(publicador, importacao).await {
                let recusa = agi_protocolo::PedidoRecusado {
                    recusado: comando,
                    thread,
                    motivo,
                };
                enviar_mensagem(escrita, &recusa).await?;
            }
        }
        Comando::ListarEdicoesHarness {
            comando,
            problema_id,
            split,
            depois_de,
        } => {
            tratar_listar_harness(
                escrita,
                publicador,
                comando,
                problema_id.as_deref(),
                split.as_deref(),
                depois_de,
            )
            .await?;
        }
    }
    Ok(None)
}

async fn decidir(
    turnos: Option<&Turnos>,
    publicador: &Publicador,
    comando: agi_protocolo::ComandoId,
    aprovacao: agi_protocolo::AprovacaoId,
    decisao: agi_protocolo::Decisao,
) {
    let res = match turnos {
        Some(t) => t
            .decidir(comando, &aprovacao, decisao)
            .await
            .map_err(|e| e.to_string()),
        None => publicador
            .decidir(comando, &aprovacao, decisao)
            .await
            .map_err(|e| e.to_string()),
    };
    match res {
        Ok(Resultado::Registrada(_)) => {}
        Ok(Resultado::Repetida) => {
            eprintln!("decisão repetida para {aprovacao:?} ignorada");
        }
        Err(e) => eprintln!("decisão para {aprovacao:?} recusada: {e}"),
    }
}
async fn tratar_pedido(
    escrita: &mut OwnedWriteHalf,
    turnos: Option<&Turnos>,
    pedido: Comando,
) -> io::Result<()> {
    let (comando, thread, texto, modelo, esforco, destino, anexos) = match pedido {
        Comando::EnviarMultimodal {
            comando,
            thread,
            texto,
            modelo,
            esforco,
            destino,
            anexos,
        } => (comando, thread, texto, modelo, esforco, destino, anexos),
        Comando::EnviarPedido {
            comando,
            thread,
            texto,
        } => (comando, thread, texto, None, None, None, vec![]),
        Comando::EnviarPedidoConfigurado {
            comando,
            thread,
            texto,
            modelo,
            esforco,
        } => (comando, thread, texto, modelo, esforco, None, vec![]),
        Comando::EnviarNoProjeto {
            comando,
            thread,
            texto,
            modelo,
            esforco,
            destino,
        } => (
            comando,
            thread,
            texto,
            modelo,
            esforco,
            Some(destino),
            vec![],
        ),
        _ => return Err(io::Error::other("Comando não é um pedido.")),
    };
    let motivo = if let Some(t) = turnos {
        match t
            .enviar_com_anexos(thread.clone(), texto, modelo, esforco, destino, anexos)
            .await
        {
            Ok(()) => return Ok(()),
            Err(crate::turnos::ErroTurno::TurnoJaAtivo) => {
                "Já existe um Turno ativo nesta Thread.".to_owned()
            }
            Err(crate::turnos::ErroTurno::NaoIniciado(e)) => {
                eprintln!("pedido para {thread:?} não iniciado: {e}");
                format!("O Turno não foi iniciado: {e}")
            }
            // O Turno começou: o evento final no histórico avisa a UI.
            Err(e) => {
                eprintln!("pedido para {thread:?} falhou: {e}");
                return Ok(());
            }
        }
    } else {
        "Daemon sem suporte a Turnos.".to_owned()
    };
    let resposta = agi_protocolo::PedidoRecusado {
        recusado: comando,
        thread,
        motivo,
    };
    enviar_mensagem(escrita, &resposta).await
}

/// Sessão de um Agente feita fora do AGI, a importar como Thread.
struct Importacao {
    thread: agi_protocolo::ThreadId,
    destino: agi_protocolo::Destino,
    sessao: String,
    pedido: String,
    resposta: Option<String>,
    inicio_unix_s: Option<u64>,
}

/// Grava a Thread importada como um **Turno** concluído na pasta e no Agente da sessão;
/// o próximo pedido nela retoma a sessão do CLI. Devolve o motivo da recusa.
async fn importar(publicador: &Publicador, i: Importacao) -> Result<(), String> {
    use agi_protocolo::{Agente, CorpoEvento};
    let provedor = match i.destino.agente {
        Some(Agente::Claude) => "claude",
        Some(Agente::Codex) => "codex",
        None => return Err("A importação precisa do Agente da sessão.".into()),
    };
    let pasta_ok = match &i.destino.pasta {
        Some(p) if p.is_absolute() => tokio::fs::metadata(p).await.is_ok_and(|m| m.is_dir()),
        _ => false,
    };
    if !pasta_ok {
        return Err("Pasta do Projeto indisponível".into());
    }
    if i.sessao.trim().is_empty() || i.pedido.trim().is_empty() {
        return Err("Sessão sem id ou sem mensagem para importar.".into());
    }
    let mut corpos = vec![CorpoEvento::TurnoNoProjeto {
        esforco: None,
        inicio_unix_s: i.inicio_unix_s,
        modelo: None,
        destino: i.destino,
        pedido: i.pedido,
    }];
    if let Some(texto) = i.resposta.filter(|t| !t.trim().is_empty()) {
        corpos.push(CorpoEvento::TextoParcial { texto });
    }
    corpos.push(CorpoEvento::TurnoConcluido);
    publicador
        .importar_thread(
            i.thread,
            crate::diario::ProvedorId(provedor.into()),
            crate::diario::SessaoCliId(i.sessao),
            corpos,
        )
        .await
        .map_err(|e| format!("A Thread não foi importada: {e}"))
}

async fn tratar_registrar_harness(
    escrita: &mut OwnedWriteHalf,
    publicador: &Publicador,
    comando: agi_protocolo::ComandoId,
    registro: &agi_protocolo::EdicaoHarness,
) -> io::Result<()> {
    let resultado = match publicador.registrar_edicao_harness(registro).await {
        Ok(seq) => ResultadoHarness::EdicaoRegistrada { seq },
        Err(e) => {
            eprintln!("registro de edição de harness recusado: {e}");
            ResultadoHarness::Recusado {
                motivo: e.to_string(),
            }
        }
    };
    enviar_mensagem(escrita, &RespostaHarness { comando, resultado }).await
}

async fn tratar_listar_harness(
    escrita: &mut OwnedWriteHalf,
    publicador: &Publicador,
    comando: agi_protocolo::ComandoId,
    problema_id: Option<&str>,
    split: Option<&str>,
    depois_de: u64,
) -> io::Result<()> {
    let resultado = match publicador
        .edicoes_harness(problema_id, split, depois_de)
        .await
    {
        Ok((registros, mais)) => ResultadoHarness::EdicoesListadas { registros, mais },
        Err(e) => {
            eprintln!("listagem de edições de harness recusada: {e}");
            ResultadoHarness::Recusado {
                motivo: e.to_string(),
            }
        }
    };
    enviar_mensagem(escrita, &RespostaHarness { comando, resultado }).await
}

async fn enviar_mensagem<T: Mensagem>(escrita: &mut OwnedWriteHalf, msg: &T) -> io::Result<()> {
    let linha = codificar(msg).map_err(io::Error::other)?;
    escrita.write_all(linha.as_bytes()).await
}

fn ler_comando(bytes: &[u8]) -> Option<Comando> {
    let Ok(texto) = std::str::from_utf8(bytes) else {
        eprintln!("linha descartada: não é UTF-8 válido");
        return None;
    };
    match decodificar::<Comando>(texto) {
        Ok(c) => Some(c),
        Err(e) => {
            eprintln!("comando ignorado: {e}");
            None
        }
    }
}

#[cfg(test)]
mod testes {
    use std::time::Duration;

    use agi_protocolo::{CorpoEvento, Evento, Sequencia, ThreadId};
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader, Lines};
    use tokio::net::unix::{OwnedReadHalf, OwnedWriteHalf};

    use super::*;
    use crate::diario::Diario;

    fn t1() -> ThreadId {
        ThreadId("t1".into())
    }

    /// Liga `atender` a um par de sockets e devolve o lado da UI.
    fn conectar(
        publicador: &Publicador,
    ) -> (
        Lines<BufReader<OwnedReadHalf>>,
        OwnedWriteHalf,
        tokio::task::JoinHandle<io::Result<()>>,
    ) {
        let (ui, daemon) = UnixStream::pair().expect("par de sockets");
        let publicador = publicador.clone();
        let tarefa = tokio::spawn(async move { atender(daemon, &publicador, None).await });
        let (leitura, escrita) = ui.into_split();
        (BufReader::new(leitura).lines(), escrita, tarefa)
    }

    async fn assinar(escrita: &mut OwnedWriteHalf, desde: u64) {
        let linha = codificar(&Comando::Assinar {
            desde: Sequencia(desde),
        })
        .expect("codifica");
        escrita.write_all(linha.as_bytes()).await.expect("envia");
    }

    async fn proxima_linha(linhas: &mut Lines<BufReader<OwnedReadHalf>>) -> Option<String> {
        tokio::time::timeout(Duration::from_secs(2), linhas.next_line())
            .await
            .expect("a UI não pode ficar esperando sem saber que a assinatura acabou")
            // Fechamento com erro (ex.: ECONNRESET) também avisa a UI.
            .unwrap_or(None)
    }

    /// O `INSERT` do evento 2 persistiu, mas anexar devolveu `Indeterminado`:
    /// até reabrir, nada além da última sequência confirmada em memória sai
    /// pelo socket, nem no replay de uma assinatura nova.
    #[tokio::test]
    async fn assinatura_nova_nao_recebe_evento_de_gravacao_indeterminada() {
        let publicador = Publicador::new(Diario::em_memoria().expect("diário em memória"));
        publicador
            .anexar(t1(), CorpoEvento::TurnoIniciado)
            .await
            .expect("anexa");
        publicador.diario().lock().await.falhar_apos_gravar = true;
        let r = publicador.anexar(t1(), CorpoEvento::TurnoConcluido).await;
        assert!(
            matches!(
                r,
                Err(ErroDiario::Indeterminado {
                    seq: Sequencia(2),
                    ..
                })
            ),
            "{r:?}"
        );
        let (mut linhas, mut escrita, _tarefa) = conectar(&publicador);

        assinar(&mut escrita, 1).await;

        let nada = tokio::time::timeout(Duration::from_millis(500), linhas.next_line()).await;
        assert!(nada.is_err(), "evento não confirmado entregue: {nada:?}");
    }

    #[tokio::test]
    async fn replay_que_falha_no_assinar_fecha_a_conexao() {
        let publicador = Publicador::new(Diario::em_memoria().expect("diário em memória"));
        publicador
            .anexar(t1(), CorpoEvento::TurnoIniciado)
            .await
            .expect("anexa");
        publicador.diario().lock().await.falhar_leitura = true;
        let (mut linhas, mut escrita, tarefa) = conectar(&publicador);

        assinar(&mut escrita, 0).await;

        assert_eq!(proxima_linha(&mut linhas).await, None);
        assert!(tarefa.await.expect("tarefa").is_err());
    }

    #[tokio::test]
    async fn replay_que_falha_para_assinante_lento_fecha_a_conexao() {
        let publicador =
            Publicador::com_capacidade(Diario::em_memoria().expect("diário em memória"), 1);
        publicador
            .anexar(t1(), CorpoEvento::TurnoIniciado)
            .await
            .expect("anexa");
        let (mut linhas, mut escrita, tarefa) = conectar(&publicador);
        assinar(&mut escrita, 0).await;
        let primeira = proxima_linha(&mut linhas).await.expect("evento 1");
        assert_eq!(
            decodificar::<Evento>(&primeira).expect("evento").seq,
            Sequencia(1)
        );
        publicador.diario().lock().await.falhar_leitura = true;

        // Mantém o executor de uma thread parado enquanto outra thread publica.
        // Assim a conexão não drena o canal de 1 entre os commits assíncronos.
        let runtime = tokio::runtime::Handle::current();
        std::thread::scope(|scope| {
            scope.spawn(|| {
                runtime.block_on(async {
                    for _ in 0..3 {
                        publicador
                            .anexar(t1(), CorpoEvento::TurnoConcluido)
                            .await
                            .expect("anexa");
                    }
                });
            });
        });

        assert_eq!(proxima_linha(&mut linhas).await, None);
        assert!(tarefa.await.expect("tarefa").is_err());
    }
}
