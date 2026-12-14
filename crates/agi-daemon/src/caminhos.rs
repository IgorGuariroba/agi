//! Onde o daemon guarda o socket e o diário. Funções puras: recebem as
//! variáveis de ambiente para serem testáveis.

use std::ffi::OsString;
use std::io;
use std::path::PathBuf;

/// `$XDG_RUNTIME_DIR/agi/daemon.sock`.
///
/// Sem `XDG_RUNTIME_DIR` (ou com valor relativo) falha em vez de cair no
/// diretório temporário compartilhado, onde outro usuário poderia criar o
/// caminho antes. A unidade systemd de usuário (M1.9) sempre define a variável.
///
/// # Errors
///
/// Falha se `XDG_RUNTIME_DIR` estiver ausente ou for relativo.
pub fn caminho_socket(xdg_runtime_dir: Option<OsString>) -> io::Result<PathBuf> {
    let base = absoluto(xdg_runtime_dir).ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::NotFound,
            "XDG_RUNTIME_DIR ausente ou relativo: rode o agi-daemon numa sessão de usuário \
             (ex.: unidade systemd --user) para ter um diretório privado do socket",
        )
    })?;
    Ok(base.join("agi").join("daemon.sock"))
}

/// `$XDG_STATE_HOME/agi/diario.sqlite3`, ou `$HOME/.local/state/agi/diario.sqlite3`.
///
/// # Errors
///
/// Falha se nem `XDG_STATE_HOME` nem `HOME` indicar um caminho absoluto.
pub fn caminho_diario(
    xdg_state_home: Option<OsString>,
    home: Option<OsString>,
) -> io::Result<PathBuf> {
    Ok(dir_estado(xdg_state_home, home)?.join("diario.sqlite3"))
}

/// Diário JSON Lines das versões anteriores, ao lado do banco
/// (`.../agi/diario.jsonl`). Importado na primeira abertura do banco.
///
/// # Errors
///
/// Falha se nem `XDG_STATE_HOME` nem `HOME` indicar um caminho absoluto.
pub fn caminho_diario_legado(
    xdg_state_home: Option<OsString>,
    home: Option<OsString>,
) -> io::Result<PathBuf> {
    Ok(dir_estado(xdg_state_home, home)?.join("diario.jsonl"))
}

/// `$XDG_STATE_HOME/agi`, ou `$HOME/.local/state/agi`.
fn dir_estado(xdg_state_home: Option<OsString>, home: Option<OsString>) -> io::Result<PathBuf> {
    let base = absoluto(xdg_state_home)
        .or_else(|| absoluto(home).map(|h| h.join(".local").join("state")))
        .ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::NotFound,
                "nem XDG_STATE_HOME nem HOME definidos: não sei onde gravar o diário",
            )
        })?;
    Ok(base.join("agi"))
}

fn absoluto(valor: Option<OsString>) -> Option<PathBuf> {
    valor.map(PathBuf::from).filter(|p| p.is_absolute())
}
