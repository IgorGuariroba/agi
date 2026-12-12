//! Daemon de usuário (ADR 0005): dono das Sessões, do SQLite e do socket da UI.
//! O binário só resolve caminhos, abre diário e socket e espera SIGINT/SIGTERM
//! para encerrar; o protocolo fica em `agi_daemon::servidor`.

use std::env;
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;

use agi_daemon::caminhos::{caminho_diario, caminho_diario_legado, caminho_socket};
use agi_daemon::inicio::{Iniciado, iniciar};
use agi_daemon::notificacao::NotifySend;
use agi_daemon::provedor::Provedor;
use agi_daemon::provedor::claude::Claude;
use agi_daemon::provedor::codex::Codex;
use agi_daemon::servidor::Servidor;
use agi_daemon::turnos::Turnos;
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
    let provedor: Arc<dyn Provedor> = match env::var("AGI_PROVEDOR").as_deref() {
        Ok("claude") | Err(env::VarError::NotPresent) => Arc::new(Claude::padrao()),
        Ok("codex") => Arc::new(Codex::default()),
        _ => return Err("AGI_PROVEDOR deve ser claude ou codex".into()),
    };
    let sock = caminho_socket(env::var_os("XDG_RUNTIME_DIR"))?;
    let arquivo = caminho_diario(env::var_os("XDG_STATE_HOME"), env::var_os("HOME"))?;
    let legado = caminho_diario_legado(env::var_os("XDG_STATE_HOME"), env::var_os("HOME"))?;
    // A guarda remove o socket quando `rodar` termina.
    let Iniciado {
        publicador,
        ouvinte,
        guarda: _guarda,
    } = iniciar(&sock, &arquivo, &legado).await?;
    eprintln!(
        "agi-daemon v{} ouvindo em {}",
        agi_protocolo::VERSAO,
        sock.display()
    );

    let projeto = match env::var_os("AGI_PROJETO") {
        Some(dir) => PathBuf::from(dir),
        None => env::current_dir()?,
    };
    let turnos =
        Turnos::new(publicador, provedor, projeto).com_notificador(Arc::new(NotifySend::default()));
    // ADR 0009: Turnos que a queda anterior deixou abertos seguem com --resume.
    match turnos.retomar_abertos().await {
        Ok(retomadas) if !retomadas.is_empty() => {
            eprintln!(
                "agi-daemon: {} turno(s) retomado(s) após queda",
                retomadas.len()
            );
        }
        Ok(_) => {}
        Err(e) => eprintln!("agi-daemon: falha ao ler turnos abertos: {e}"),
    }

    let mut termino = signal(SignalKind::terminate())?;
    let resultado = tokio::select! {
        r = Servidor::com_turnos(turnos.clone()).servir(ouvinte) => r,
        r = tokio::signal::ctrl_c() => r,
        _ = termino.recv() => Ok(())
    };
    tokio::time::timeout(std::time::Duration::from_secs(10), turnos.encerrar()).await?;
    resultado?;
    eprintln!("agi-daemon encerrando");
    Ok(())
}
