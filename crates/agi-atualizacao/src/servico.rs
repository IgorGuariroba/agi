//! Controle da unidade `systemd --user` (`agi-daemon.service`) e renderização
//! dos arquivos de empacotamento para o ambiente do usuário.

use std::fmt;
use std::process::Command;
use std::thread;
use std::time::{Duration, Instant};

use crate::caminhos::CaminhosInstalacao;
use crate::erro::ErroAtualizacao;

const UNIDADE_DAEMON: &str = "agi-daemon.service";

/// Abstração para controlar o ciclo de vida do `agi-daemon` em produção e em testes isolados.
pub trait ControladorServico: fmt::Debug + Send + Sync {
    /// Verdadeiro quando o ciclo de vida do processo é supervisionado (ex.: `systemd --user`).
    fn gerenciado(&self) -> bool {
        true
    }

    /// Informa se o serviço do daemon está ativo neste momento.
    ///
    /// # Errors
    ///
    /// Falha se não for possível consultar o estado do serviço.
    fn esta_ativo(&self) -> Result<bool, ErroAtualizacao>;

    /// Para o serviço do daemon com segurança e aguarda a saída do processo.
    ///
    /// # Errors
    ///
    /// Falha se não for possível parar o serviço ou confirmar a saída do daemon.
    fn parar(&self) -> Result<(), ErroAtualizacao>;

    /// Recarrega definições de unidade e (re)inicia o serviço do daemon.
    ///
    /// # Errors
    ///
    /// Falha se o gerenciador não conseguir recarregar as unidades ou iniciar o serviço.
    fn recarregar_e_iniciar(&self) -> Result<(), ErroAtualizacao>;
}

/// Controlador real usando `systemctl --user` sem `sudo`.
#[derive(Debug, Clone, Default)]
pub struct ControladorSystemdUsuario;

impl ControladorSystemdUsuario {
    /// Cria o controlador padrão para a sessão systemd do usuário.
    #[must_use]
    pub const fn new() -> Self {
        Self
    }

    fn garantir_barramento() -> Result<(), ErroAtualizacao> {
        let saida = executar_systemctl(&["--user", "show-environment"])?;
        if !saida.status.success() {
            let stderr = String::from_utf8_lossy(&saida.stderr).trim().to_owned();
            return Err(ErroAtualizacao::ServicoFalhou(format!(
                "barramento systemd --user indisponível: {stderr}"
            )));
        }
        Ok(())
    }
}

impl ControladorServico for ControladorSystemdUsuario {
    fn esta_ativo(&self) -> Result<bool, ErroAtualizacao> {
        Self::garantir_barramento()?;
        let saida = executar_systemctl(&["--user", "is-active", "--quiet", UNIDADE_DAEMON])?;
        Ok(saida.status.success())
    }

    fn parar(&self) -> Result<(), ErroAtualizacao> {
        Self::garantir_barramento()?;
        if !self.esta_ativo()? {
            return Ok(());
        }
        let saida = executar_systemctl(&["--user", "stop", UNIDADE_DAEMON])?;
        if !saida.status.success() {
            let stderr = String::from_utf8_lossy(&saida.stderr).trim().to_owned();
            return Err(ErroAtualizacao::ServicoFalhou(format!(
                "falha ao parar {UNIDADE_DAEMON}: {stderr}"
            )));
        }
        let limite = Instant::now() + Duration::from_secs(15);
        while Instant::now() < limite {
            if !self.esta_ativo()? {
                return Ok(());
            }
            thread::sleep(Duration::from_millis(50));
        }
        Err(ErroAtualizacao::ServicoFalhou(format!(
            "tempo esgotado esperando {UNIDADE_DAEMON} parar"
        )))
    }

    fn recarregar_e_iniciar(&self) -> Result<(), ErroAtualizacao> {
        Self::garantir_barramento()?;
        let reload = executar_systemctl(&["--user", "daemon-reload"])?;
        if !reload.status.success() {
            let stderr = String::from_utf8_lossy(&reload.stderr).trim().to_owned();
            return Err(ErroAtualizacao::ServicoFalhou(format!(
                "falha em daemon-reload: {stderr}"
            )));
        }
        let _ = executar_systemctl(&["--user", "enable", UNIDADE_DAEMON]);
        let restart = executar_systemctl(&["--user", "restart", UNIDADE_DAEMON])?;
        if !restart.status.success() {
            let stderr = String::from_utf8_lossy(&restart.stderr).trim().to_owned();
            return Err(ErroAtualizacao::ServicoFalhou(format!(
                "falha ao iniciar {UNIDADE_DAEMON}: {stderr}"
            )));
        }
        Ok(())
    }
}

/// Controlador no-op para instalações sem systemd (`--sem-systemd`).
#[derive(Debug, Clone, Copy, Default)]
pub struct ControladorSemSystemd;

impl ControladorServico for ControladorSemSystemd {
    fn gerenciado(&self) -> bool {
        false
    }

    fn esta_ativo(&self) -> Result<bool, ErroAtualizacao> {
        Ok(false)
    }

    fn parar(&self) -> Result<(), ErroAtualizacao> {
        Ok(())
    }

    fn recarregar_e_iniciar(&self) -> Result<(), ErroAtualizacao> {
        Ok(())
    }
}

fn executar_systemctl(args: &[&str]) -> Result<std::process::Output, ErroAtualizacao> {
    Command::new("systemctl").args(args).output().map_err(|e| {
        if e.kind() == std::io::ErrorKind::NotFound {
            ErroAtualizacao::FerramentaAusente("systemctl")
        } else {
            ErroAtualizacao::Io(e)
        }
    })
}

/// Ajusta `ExecStart=` na unidade `agi-daemon.service` quando o diretório de
/// binários foge de `%h/.local/bin`.
#[must_use]
pub fn renderizar_unidade_systemd(conteudo: &str, caminhos: &CaminhosInstalacao) -> String {
    if caminhos.usa_bin_padrao() {
        return conteudo.to_owned();
    }
    let exec_custom = format!("ExecStart={}", caminhos.bin_daemon().display());
    reescrever_linhas(conteudo, |linha| {
        if linha.starts_with("ExecStart=") {
            exec_custom.clone()
        } else {
            linha.to_owned()
        }
    })
}

/// Ajusta `Exec=` e `TryExec=` no `AGI.desktop` para o caminho absoluto do `agi-ui`.
#[must_use]
pub fn renderizar_atalho_desktop(conteudo: &str, caminhos: &CaminhosInstalacao) -> String {
    let escapado = caminhos.bin_ui().display().to_string().replace(' ', "\\s");
    let exec_linha = format!("Exec={escapado}");
    let try_linha = format!("TryExec={escapado}");
    reescrever_linhas(conteudo, |linha| {
        if linha.starts_with("Exec=") {
            exec_linha.clone()
        } else if linha.starts_with("TryExec=") {
            try_linha.clone()
        } else {
            linha.to_owned()
        }
    })
}

fn reescrever_linhas(conteudo: &str, mut f: impl FnMut(&str) -> String) -> String {
    let termina_nl = conteudo.ends_with('\n');
    let mut linhas: Vec<String> = conteudo.lines().map(&mut f).collect();
    if termina_nl {
        linhas.push(String::new());
    }
    linhas.join("\n")
}

#[cfg(test)]
mod testes {
    use std::path::Path;

    use super::*;

    #[test]
    fn renderizar_preserva_execstart_padrao_e_ajusta_desktop() {
        let caminhos = CaminhosInstalacao::isolado(Path::new("/tmp/agi-srv"));
        let svc = "[Service]\nExecStart=%h/.local/bin/agi-daemon\n";
        assert_eq!(renderizar_unidade_systemd(svc, &caminhos), svc);

        let desktop = "[Desktop Entry]\nTryExec=agi-ui\nExec=agi-ui\n";
        let out = renderizar_atalho_desktop(desktop, &caminhos);
        assert!(out.contains("Exec=/tmp/agi-srv/home/.local/bin/agi-ui"));
        assert!(out.contains("TryExec=/tmp/agi-srv/home/.local/bin/agi-ui"));
    }
}
