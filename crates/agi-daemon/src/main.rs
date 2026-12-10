//! Daemon de usuário (ADR 0005): dono das Sessões, do SQLite e do socket da UI.
//! O binário só resolve caminhos, abre diário e socket e espera SIGINT/SIGTERM
//! para encerrar; o protocolo fica em `agi_daemon::servidor`.

use std::env;
use std::os::unix::fs::DirBuilderExt;
use std::process::ExitCode;

use agi_daemon::caminhos::{caminho_diario, caminho_diario_legado, caminho_socket};
use agi_daemon::diario::Diario;
use agi_daemon::ouvinte;
use agi_daemon::publicador::Publicador;
use agi_daemon::servidor::Servidor;
use tokio::signal::unix::{SignalKind, signal};

#[tokio::main]
async fn main() -> ExitCode {
    match rodar().await {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("agi-daemon: {e}");
            ExitCode::FAILURE
        }
    }
}

async fn rodar() -> Result<(), Box<dyn std::error::Error>> {
    let sock = caminho_socket(env::var_os("XDG_RUNTIME_DIR"))?;
    let arquivo = caminho_diario(env::var_os("XDG_STATE_HOME"), env::var_os("HOME"))?;
    let legado = caminho_diario_legado(env::var_os("XDG_STATE_HOME"), env::var_os("HOME"))?;
    if let Some(dir) = arquivo.parent() {
        std::fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(dir)?;
    }
    // Importa o diário JSON Lines de versões anteriores antes de aceitar conexões.
    let publicador = Publicador::new(Diario::abrir_importando(&arquivo, &legado)?);
    // A guarda remove o socket quando `rodar` termina.
    let (ouvinte, _guarda) = ouvinte::abrir(&sock).await?;
    eprintln!(
        "agi-daemon v{} ouvindo em {}",
        agi_protocolo::VERSAO,
        sock.display()
    );

    let mut termino = signal(SignalKind::terminate())?;
    tokio::select! {
        r = Servidor::new(publicador).servir(ouvinte) => r?,
        r = tokio::signal::ctrl_c() => r?,
        _ = termino.recv() => {}
    }
    eprintln!("agi-daemon encerrando");
    Ok(())
}
