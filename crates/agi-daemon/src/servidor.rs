//! Socket Unix da UI (ADR 0010): lê `Comando`s em JSON Lines e devolve
//! `Evento`s do [`Publicador`].
//!
//! Linhas inválidas (JSON, versão ou UTF-8) e decisões recusadas vão para o
//! log e não derrubam a conexão. Quando o cliente fecha a escrita (EOF), o
//! que já existia é entregue antes de fechar a escrita do lado do daemon.

use std::io;

use agi_protocolo::{Comando, codificar, decodificar};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::unix::OwnedWriteHalf;
use tokio::net::{UnixListener, UnixStream};

use crate::diario::Resultado;
use crate::publicador::{Assinatura, Publicador};

#[derive(Debug)]
pub struct Servidor {
    publicador: Publicador,
}

impl Servidor {
    #[must_use]
    pub fn new(publicador: Publicador) -> Self {
        Self { publicador }
    }

    /// Aceita conexões para sempre; cada uma roda em sua própria tarefa.
    pub async fn servir(self, ouvinte: UnixListener) -> io::Result<()> {
        loop {
            let (conexao, _) = ouvinte.accept().await?;
            let publicador = self.publicador.clone();
            tokio::spawn(async move {
                if let Err(e) = atender(conexao, &publicador).await {
                    eprintln!("conexão encerrada com erro: {e}");
                }
            });
        }
    }
}

async fn atender(conexao: UnixStream, publicador: &Publicador) -> io::Result<()> {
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
                if let Some(nova) = tratar(&linha, publicador).await {
                    assinatura = Some(nova);
                }
                linha.clear();
            }
            evento = proximo(assinatura.as_mut()), if assinatura.is_some() => {
                match evento {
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
            && let Some(ev) = a.proximo().await
        {
            let saida = codificar(&ev).map_err(io::Error::other)?;
            escrita.write_all(saida.as_bytes()).await?;
        }
    }
    escrita.shutdown().await
}

async fn proximo(assinatura: Option<&mut Assinatura>) -> Option<agi_protocolo::Evento> {
    match assinatura {
        Some(a) => a.proximo().await,
        None => std::future::pending().await,
    }
}

/// Trata uma linha recebida; devolve a nova assinatura se for `Assinar`.
async fn tratar(bytes: &[u8], publicador: &Publicador) -> Option<Assinatura> {
    let Ok(texto) = std::str::from_utf8(bytes) else {
        eprintln!("linha descartada: não é UTF-8 válido");
        return None;
    };
    let comando = match decodificar::<Comando>(texto) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("comando ignorado: {e}");
            return None;
        }
    };
    match comando {
        Comando::Assinar { desde } => match publicador.assinar(desde).await {
            Ok(assinatura) => return Some(assinatura),
            Err(e) => eprintln!("assinatura desde {} recusada: {e}", desde.0),
        },
        Comando::Decidir {
            comando,
            aprovacao,
            decisao,
        } => match publicador.decidir(comando, &aprovacao, decisao).await {
            Ok(Resultado::Registrada(_)) => {}
            Ok(Resultado::Repetida) => eprintln!("decisão repetida para {aprovacao:?} ignorada"),
            Err(e) => eprintln!("decisão para {aprovacao:?} recusada: {e}"),
        },
        Comando::EnviarPedido { .. } | Comando::Interromper { .. } => {
            eprintln!("comando ainda não suportado: {comando:?}");
        }
    }
    None
}
