//! Abertura e fechamento do socket Unix da UI.

use std::fs::{File, OpenOptions, TryLockError};
use std::io;
use std::os::unix::fs::{DirBuilderExt, FileTypeExt, MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};

use tokio::net::UnixListener;

/// Mantém o lock de instância e remove o socket ao encerrar, mas só se a
/// entrada no caminho ainda for o socket que esta instância criou (mesmo
/// dispositivo e inode).
#[derive(Debug)]
pub struct GuardaSocket {
    caminho: PathBuf,
    dispositivo: u64,
    inode: u64,
    /// Liberada depois de o `drop` decidir sobre o socket.
    _instancia: GuardaInstancia,
}

/// Guarda de instância: flock exclusivo em `<socket>.lock`, liberado quando
/// a guarda cai. É o lock que as versões antigas (diário JSON Lines) também
/// tomam e seguram enquanto vivem, então quem a tem sabe que nenhum daemon,
/// antigo ou novo, está rodando com este socket.
#[derive(Debug)]
pub struct GuardaInstancia {
    socket: PathBuf,
    _lock: crate::Trava,
}

impl GuardaInstancia {
    /// Caminho do socket que esta guarda protege.
    #[must_use]
    pub fn socket(&self) -> &Path {
        &self.socket
    }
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
        if let Err(e) = sondar(&self.caminho)
            && e.kind() == io::ErrorKind::ConnectionRefused
        {
            let _ = std::fs::remove_file(&self.caminho);
        }
    }
}

// Uma fila de conexões cheia não pode travar o Drop nem a partida do daemon.
// Só ECONNREFUSED autoriza remover a entrada.
fn sondar(caminho: &Path) -> io::Result<()> {
    use rustix::net::{
        AddressFamily, SocketAddrUnix, SocketFlags, SocketType, connect, socket_with,
    };
    let socket = socket_with(
        AddressFamily::UNIX,
        SocketType::STREAM,
        SocketFlags::NONBLOCK | SocketFlags::CLOEXEC,
        None,
    )?;
    connect(socket, &SocketAddrUnix::new(caminho)?).map_err(Into::into)
}

/// Cria o diretório do socket com 0700 e pega a guarda de instância.
/// Falha com `AddrInUse` se outra instância (antiga ou nova) a tem.
///
/// # Errors
///
/// Falha se não for possível preparar o diretório ou obter a trava exclusiva da instância.
pub fn travar(caminho: &Path) -> io::Result<GuardaInstancia> {
    if let Some(dir) = caminho.parent() {
        std::fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(dir)?;
        // `mode` não vale para um diretório que já existia.
        std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))?;
    }
    Ok(GuardaInstancia {
        socket: caminho.to_path_buf(),
        _lock: crate::Trava(travar_instancia(caminho)?),
    })
}

/// Pega a guarda de instância ([`travar`]) e abre o socket ([`abrir_com`]).
///
/// # Errors
///
/// Falha se a instância já estiver em uso ou se não for possível preparar e abrir o socket.
pub async fn abrir(caminho: &Path) -> io::Result<(UnixListener, GuardaSocket)> {
    let caminho = caminho.to_owned();
    tokio::task::spawn_blocking(move || vincular(travar(&caminho)?)).await?
}

/// Abre o socket da guarda de instância.
///
/// Só quem tem a guarda decide sobre o socket, então duas aberturas
/// simultâneas nunca apagam uma à outra. O arquivo de lock não é removido
/// (apagá-lo reabriria a corrida). Com a guarda:
/// - socket que aceita conexão: outra instância viva (antiga) → `AddrInUse`;
/// - socket que recusa conexão (`ECONNREFUSED`): órfão, é substituído;
/// - outro erro de conexão, ou arquivo que não é socket: nada é removido.
///
/// # Errors
///
/// Falha se não for possível preparar o caminho ou associar o ouvinte ao socket.
pub async fn abrir_com(instancia: GuardaInstancia) -> io::Result<(UnixListener, GuardaSocket)> {
    tokio::task::spawn_blocking(move || vincular(instancia)).await?
}

fn vincular(instancia: GuardaInstancia) -> io::Result<(UnixListener, GuardaSocket)> {
    let caminho = instancia.socket();
    match std::fs::symlink_metadata(caminho) {
        Ok(meta) if meta.file_type().is_socket() => match sondar(caminho) {
            Ok(()) => return Err(em_uso(caminho)),
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => return Err(em_uso(caminho)),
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
            _instancia: instancia,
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
