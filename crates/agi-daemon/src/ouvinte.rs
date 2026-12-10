//! Abertura e fechamento do socket Unix da UI.

use std::io;
use std::os::unix::fs::{DirBuilderExt, FileTypeExt, PermissionsExt};
use std::path::{Path, PathBuf};

use tokio::net::{UnixListener, UnixStream};

/// Remove a entrada do socket quando o daemon encerra.
#[derive(Debug)]
pub struct GuardaSocket {
    caminho: PathBuf,
}

impl Drop for GuardaSocket {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.caminho);
    }
}

/// Cria o diretório do socket com 0700 e abre o socket.
///
/// Se o caminho já existe: um socket que aceita conexão é de outra instância viva
/// (erro `AddrInUse`, nada é removido); um socket que recusa conexão é órfão e é
/// substituído; qualquer outro tipo de arquivo é deixado intacto (`AlreadyExists`).
pub async fn abrir(caminho: &Path) -> io::Result<(UnixListener, GuardaSocket)> {
    if let Some(dir) = caminho.parent() {
        std::fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(dir)?;
        // `mode` não vale para um diretório que já existia.
        std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))?;
    }
    match std::fs::symlink_metadata(caminho) {
        Ok(meta) if meta.file_type().is_socket() => {
            if UnixStream::connect(caminho).await.is_ok() {
                return Err(io::Error::new(
                    io::ErrorKind::AddrInUse,
                    format!(
                        "outra instância do agi-daemon já ouve em {}",
                        caminho.display()
                    ),
                ));
            }
            std::fs::remove_file(caminho)?;
        }
        Ok(_) => {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                format!(
                    "{} existe e não é um socket; não vou apagá-lo",
                    caminho.display()
                ),
            ));
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        Err(e) => return Err(e),
    }
    let ouvinte = UnixListener::bind(caminho)?;
    Ok((
        ouvinte,
        GuardaSocket {
            caminho: caminho.to_path_buf(),
        },
    ))
}
