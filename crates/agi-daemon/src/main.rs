//! Daemon de usuário (ADR 0005): dono das Sessões, do SQLite e do socket da UI.
//! O binário só escolhe o caminho do socket; o protocolo fica em `agi_daemon::servidor`.

use std::path::PathBuf;

use agi_daemon::diario::Diario;
use agi_daemon::publicador::Publicador;
use agi_daemon::servidor::Servidor;

fn caminho_socket() -> PathBuf {
    let base = std::env::var_os("XDG_RUNTIME_DIR").map_or_else(std::env::temp_dir, PathBuf::from);
    base.join("agi").join("daemon.sock")
}

#[tokio::main]
async fn main() -> std::io::Result<()> {
    let sock = caminho_socket();
    if let Some(dir) = sock.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let _ = std::fs::remove_file(&sock);
    let ouvinte = tokio::net::UnixListener::bind(&sock)?;
    eprintln!(
        "agi-daemon v{} ouvindo em {}",
        agi_protocolo::VERSAO,
        sock.display()
    );
    Servidor::new(Publicador::new(Diario::new()))
        .servir(ouvinte)
        .await
}
