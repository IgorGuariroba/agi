//! Daemon de usuário (ADR 0005): dono das Sessões, do SQLite e do socket da UI.
//! Marco 1: esqueleto. Próximo: `provedor::claude` com o protocolo do spike.

use std::path::PathBuf;

fn caminho_socket() -> PathBuf {
    let base = std::env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    base.join("agi").join("daemon.sock")
}

#[tokio::main]
async fn main() -> std::io::Result<()> {
    let sock = caminho_socket();
    std::fs::create_dir_all(sock.parent().unwrap())?;
    let _ = std::fs::remove_file(&sock);
    let ouvinte = tokio::net::UnixListener::bind(&sock)?;
    eprintln!(
        "agi-daemon v{} ouvindo em {}",
        agi_protocolo::VERSAO,
        sock.display()
    );
    loop {
        let (_conexao, _) = ouvinte.accept().await?;
        eprintln!("UI conectada");
    }
}
