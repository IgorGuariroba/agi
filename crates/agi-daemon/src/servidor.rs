//! Socket Unix da UI (ADR 0010): lê `Comando`s em JSON Lines e devolve
//! `Evento`s do [`Diario`].
//!
//! `Assinar { desde }` manda o histórico depois de `desde` e, em seguida, cada
//! evento novo, sem lacuna nem duplicata. Linhas inválidas e decisões
//! recusadas são registradas no log e não derrubam a conexão.

use std::io;
use std::sync::Arc;

use agi_protocolo::{Comando, Evento, Sequencia, codificar, decodificar};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::unix::OwnedWriteHalf;
use tokio::net::{UnixListener, UnixStream};
use tokio::sync::{Mutex, broadcast};

use crate::diario::{Diario, Resultado};

/// Eventos novos em trânsito por assinante antes de ele precisar de replay.
const CAPACIDADE_PUBLICACAO: usize = 1024;

#[derive(Debug)]
pub struct Servidor {
    estado: Arc<Estado>,
}

#[derive(Debug)]
struct Estado {
    diario: Mutex<Diario>,
    /// Publicado com o lock do diário seguro, para que um assinante que pega
    /// o lock e se inscreve não perca nem repita evento.
    novos: broadcast::Sender<Evento>,
}

impl Servidor {
    #[must_use]
    pub fn new(diario: Diario) -> Self {
        let (novos, _) = broadcast::channel(CAPACIDADE_PUBLICACAO);
        Self {
            estado: Arc::new(Estado {
                diario: Mutex::new(diario),
                novos,
            }),
        }
    }

    /// Aceita conexões para sempre; cada uma roda em sua própria tarefa.
    pub async fn servir(self, ouvinte: UnixListener) -> io::Result<()> {
        loop {
            let (conexao, _) = ouvinte.accept().await?;
            let estado = Arc::clone(&self.estado);
            tokio::spawn(async move {
                if let Err(e) = atender(conexao, &estado).await {
                    eprintln!("conexão encerrada com erro: {e}");
                }
            });
        }
    }
}

/// Assinatura ativa de uma conexão: o canal e a última sequência enviada.
struct Assinatura {
    novos: broadcast::Receiver<Evento>,
    ultima: Sequencia,
}

async fn atender(conexao: UnixStream, estado: &Estado) -> io::Result<()> {
    let (leitura, mut escrita) = conexao.into_split();
    let mut linhas = BufReader::new(leitura).lines();
    let mut assinatura: Option<Assinatura> = None;
    loop {
        tokio::select! {
            linha = linhas.next_line() => {
                let Some(linha) = linha? else { return Ok(()) };
                match decodificar::<Comando>(&linha) {
                    Ok(comando) => {
                        tratar(comando, estado, &mut escrita, &mut assinatura).await?;
                    }
                    Err(e) => eprintln!("comando ignorado: {e}"),
                }
            }
            recebido = proximo(assinatura.as_mut()), if assinatura.is_some() => {
                if let Some(a) = assinatura.as_mut() {
                    match recebido {
                        Ok(ev) => enviar_novos(&mut escrita, a, vec![ev]).await?,
                        // Assinante lento: retoma do diário a partir do que já mandou.
                        Err(broadcast::error::RecvError::Lagged(_)) => {
                            let eventos = estado.diario.lock().await.desde(a.ultima);
                            enviar_novos(&mut escrita, a, eventos).await?;
                        }
                        Err(broadcast::error::RecvError::Closed) => assinatura = None,
                    }
                }
            }
        }
    }
}

async fn proximo(
    assinatura: Option<&mut Assinatura>,
) -> Result<Evento, broadcast::error::RecvError> {
    match assinatura {
        Some(a) => a.novos.recv().await,
        None => std::future::pending().await,
    }
}

async fn tratar(
    comando: Comando,
    estado: &Estado,
    escrita: &mut OwnedWriteHalf,
    assinatura: &mut Option<Assinatura>,
) -> io::Result<()> {
    match comando {
        Comando::Assinar { desde } => {
            let (novos, historico) = {
                let diario = estado.diario.lock().await;
                (estado.novos.subscribe(), diario.desde(desde))
            };
            let a = assinatura.insert(Assinatura {
                novos,
                ultima: desde,
            });
            enviar_novos(escrita, a, historico).await?;
        }
        Comando::Decidir {
            comando,
            aprovacao,
            decisao,
        } => {
            let mut diario = estado.diario.lock().await;
            match diario.decidir(comando, &aprovacao, decisao) {
                Ok(Resultado::Registrada(seq)) => {
                    for ev in diario.desde(Sequencia(seq.0 - 1)) {
                        // Sem assinantes, `send` falha; o evento já está no diário.
                        let _ = estado.novos.send(ev);
                    }
                }
                Ok(Resultado::Repetida) => {
                    eprintln!("decisão repetida para {aprovacao:?} ignorada");
                }
                Err(e) => eprintln!("decisão recusada para {aprovacao:?}: {e:?}"),
            }
        }
        Comando::EnviarPedido { .. } | Comando::Interromper { .. } => {
            eprintln!("comando ainda não suportado: {comando:?}");
        }
    }
    Ok(())
}

/// Envia só eventos posteriores ao último enviado, mantendo a ordem sem duplicata.
async fn enviar_novos(
    escrita: &mut OwnedWriteHalf,
    assinatura: &mut Assinatura,
    eventos: Vec<Evento>,
) -> io::Result<()> {
    for ev in eventos {
        if ev.seq.0 > assinatura.ultima.0 {
            let linha = codificar(&ev).map_err(io::Error::other)?;
            escrita.write_all(linha.as_bytes()).await?;
            assinatura.ultima = ev.seq;
        }
    }
    Ok(())
}
