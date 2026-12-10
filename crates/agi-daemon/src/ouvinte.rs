//! Abertura e fechamento do socket Unix da UI.

use std::fs::{File, OpenOptions, TryLockError};
use std::io;
use std::os::unix::fs::{DirBuilderExt, FileTypeExt, MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};

use tokio::net::{UnixListener, UnixStream};

/// Mantém o lock de instância e remove o socket ao encerrar, mas só se a
/// entrada no caminho ainda for o socket que esta instância criou (mesmo
/// dispositivo e inode).
#[derive(Debug)]
pub struct GuardaSocket {
    caminho: PathBuf,
    dispositivo: u64,
    inode: u64,
    /// flock exclusivo de `<socket>.lock`, liberado quando a guarda cai.
    _lock: File,
}

impl Drop for GuardaSocket {
    /// Remove a entrada só se ainda for a nossa **e** não houver mais listener.
    /// Inode sozinho não basta: após `remove_file`, o sistema de arquivos pode
    /// reaproveitar o número para o socket de outra instância viva (ABA).
    fn drop(&mut self) {
        let Ok(meta) = std::fs::symlink_metadata(&self.caminho) else {
            return;
        };
        if meta.dev() != self.dispositivo || meta.ino() != self.inode {
            return;
        }
        if let Err(e) = std::os::unix::net::UnixStream::connect(&self.caminho)
            && e.kind() == io::ErrorKind::ConnectionRefused
        {
            let _ = std::fs::remove_file(&self.caminho);
        }
    }
}

/// Cria o diretório do socket com 0700 e abre o socket.
///
/// Antes de tocar no caminho, pega um flock exclusivo em `<socket>.lock`: só
/// uma instância por vez decide sobre o socket, então duas aberturas
/// simultâneas nunca apagam uma à outra. O arquivo de lock não é removido
/// (apagá-lo reabriria a corrida). Com o lock:
/// - socket que aceita conexão: outra instância viva (antiga) → `AddrInUse`;
/// - socket que recusa conexão (`ECONNREFUSED`): órfão, é substituído;
/// - outro erro de conexão, ou arquivo que não é socket: nada é removido.
pub async fn abrir(caminho: &Path) -> io::Result<(UnixListener, GuardaSocket)> {
    if let Some(dir) = caminho.parent() {
        std::fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(dir)?;
        // `mode` não vale para um diretório que já existia.
        std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))?;
    }
    let lock = travar_instancia(caminho)?;
    match std::fs::symlink_metadata(caminho) {
        Ok(meta) if meta.file_type().is_socket() => match UnixStream::connect(caminho).await {
            Ok(_) => return Err(em_uso(caminho)),
            Err(e) if e.kind() == io::ErrorKind::ConnectionRefused => {
                std::fs::remove_file(caminho)?;
            }
            Err(e) => return Err(e),
        },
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
    let meta = std::fs::symlink_metadata(caminho)?;
    Ok((
        ouvinte,
        GuardaSocket {
            caminho: caminho.to_path_buf(),
            dispositivo: meta.dev(),
            inode: meta.ino(),
            _lock: lock,
        },
    ))
}

fn travar_instancia(caminho: &Path) -> io::Result<File> {
    let mut nome = caminho.as_os_str().to_owned();
    nome.push(".lock");
    let lock = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .open(PathBuf::from(nome))?;
    match lock.try_lock() {
        Ok(()) => Ok(lock),
        Err(TryLockError::WouldBlock) => Err(em_uso(caminho)),
        Err(TryLockError::Error(e)) => Err(e),
    }
}

fn em_uso(caminho: &Path) -> io::Error {
    io::Error::new(
        io::ErrorKind::AddrInUse,
        format!(
            "outra instância do agi-daemon já ouve em {}",
            caminho.display()
        ),
    )
}
