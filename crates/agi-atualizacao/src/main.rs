//! Binário CLI `agi` (comandos `agi atualizar`, `agi versao`, `agi ajuda`).

use std::io;
use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().collect();
    let mut stdout = io::stdout().lock();
    let mut stderr = io::stderr().lock();
    agi_atualizacao::cli::executar_cli(&args, &mut stdout, &mut stderr)
}
