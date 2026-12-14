//! Partida do daemon: abre o diário (importando o JSON Lines das versões
//! anteriores) e o socket da UI, na ordem que mantém uma instância só.

use std::os::unix::fs::DirBuilderExt;
use std::path::Path;

use tokio::net::UnixListener;

use crate::diario::Diario;
use crate::ouvinte::{self, GuardaSocket};
use crate::publicador::Publicador;

/// Daemon pronto para servir. A guarda mantém o lock de instância e remove o
/// socket ao cair.
#[derive(Debug)]
pub struct Iniciado {
    pub publicador: Publicador,
    pub ouvinte: UnixListener,
    pub guarda: GuardaSocket,
}

/// Pega a guarda de instância do socket `sock`, abre o diário em `arquivo`
/// (importando `legado`, se houver) e só então abre o socket.
///
/// A guarda vem antes da importação e vive até o encerramento (dentro da
/// [`GuardaSocket`]): um daemon antigo que a segura poderia gravar no JSON
/// Lines depois da importação, e esses eventos nunca chegariam ao banco.
/// Ela só cobre o mesmo socket: contra um daemon antigo com outro
/// `XDG_RUNTIME_DIR`, o diário segura o flock do próprio `legado` enquanto
/// vive (ver [`Diario::abrir_importando`]).
///
/// # Errors
///
/// Falha ao obter a trava da instância, preparar o diário ou abrir o socket do daemon.
pub async fn iniciar(
    sock: &Path,
    arquivo: &Path,
    legado: &Path,
) -> Result<Iniciado, Box<dyn std::error::Error>> {
    let (sock, arquivo, legado) = (sock.to_owned(), arquivo.to_owned(), legado.to_owned());
    let (instancia, diario) = tokio::task::spawn_blocking(move || {
        let instancia = ouvinte::travar(&sock)?;
        if let Some(dir) = arquivo.parent() {
            std::fs::DirBuilder::new()
                .recursive(true)
                .mode(0o700)
                .create(dir)?;
        }
        // Importa o diário JSON Lines de versões anteriores antes de aceitar conexões.
        let diario = Diario::abrir_importando(&arquivo, &legado, &instancia)?;
        Ok::<_, crate::diario::ErroDiario>((instancia, diario))
    })
    .await??;
    let publicador = Publicador::new(diario);
    let (ouvinte, guarda) = ouvinte::abrir_com(instancia).await?;
    Ok(Iniciado {
        publicador,
        ouvinte,
        guarda,
    })
}
