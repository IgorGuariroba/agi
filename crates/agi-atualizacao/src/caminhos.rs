//! Resolução de caminhos XDG e gravação atômica de arquivos no usuário.

use std::env;
use std::ffi::OsString;
use std::fs::{self, DirBuilder, File, OpenOptions};
use std::io::Write;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use crate::erro::ErroAtualizacao;

static CONTADOR_TEMP: AtomicU64 = AtomicU64::new(1);

/// Conjunto completo de caminhos gerenciados pelo instalador e pelo atualizador.
///
/// Funções puras permitem testar toda a pilha em um diretório temporário
/// isolado sem tocar na conta real do usuário.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CaminhosInstalacao {
    home: Option<PathBuf>,
    binarios: PathBuf,
    systemd_usuario: PathBuf,
    aplicativos: PathBuf,
    icones: PathBuf,
    configuracao: PathBuf,
    estado: PathBuf,
    runtime: Option<PathBuf>,
}

impl CaminhosInstalacao {
    /// Constrói os caminhos seguindo o padrão XDG e overrides opcionais de ambiente.
    ///
    /// # Errors
    ///
    /// Falha se faltar um caminho absoluto para configuração, dados, estado ou binários e não
    /// houver um `HOME` absoluto para derivá-lo.
    pub fn do_ambiente() -> Result<Self, ErroAtualizacao> {
        Self::de_variaveis(VariaveisAmbiente {
            home: env::var_os("HOME"),
            xdg_config_home: env::var_os("XDG_CONFIG_HOME"),
            xdg_data_home: env::var_os("XDG_DATA_HOME"),
            xdg_state_home: env::var_os("XDG_STATE_HOME"),
            xdg_runtime_dir: env::var_os("XDG_RUNTIME_DIR"),
            agi_bin_dir: env::var_os("AGI_BIN_DIR"),
            agi_systemd_user_dir: env::var_os("AGI_SYSTEMD_USER_DIR"),
            agi_desktop_dir: env::var_os("AGI_DESKTOP_DIR"),
            agi_icon_dir: env::var_os("AGI_ICON_DIR"),
        })
    }

    /// Constrói uma árvore completa isolada sob `raiz` (uso em testes e sandbox).
    #[must_use]
    pub fn isolado(raiz: &Path) -> Self {
        let home = raiz.join("home");
        let config = home.join(".config");
        let data = home.join(".local").join("share");
        let state = home.join(".local").join("state");
        Self {
            binarios: home.join(".local").join("bin"),
            systemd_usuario: config.join("systemd").join("user"),
            aplicativos: data.join("applications"),
            icones: data
                .join("icons")
                .join("hicolor")
                .join("scalable")
                .join("apps"),
            configuracao: config.join("agi"),
            estado: state.join("agi"),
            runtime: Some(raiz.join("runtime")),
            home: Some(home),
        }
    }

    pub(crate) fn de_variaveis(vars: VariaveisAmbiente) -> Result<Self, ErroAtualizacao> {
        let home = absoluto(vars.home);
        let config_base = absoluto(vars.xdg_config_home)
            .or_else(|| home.as_ref().map(|h| h.join(".config")))
            .ok_or_else(|| {
                ErroAtualizacao::ConfiguracaoInvalida(
                    "nem XDG_CONFIG_HOME nem HOME definidos".to_owned(),
                )
            })?;
        let data_base = absoluto(vars.xdg_data_home)
            .or_else(|| home.as_ref().map(|h| h.join(".local").join("share")))
            .ok_or_else(|| {
                ErroAtualizacao::ConfiguracaoInvalida(
                    "nem XDG_DATA_HOME nem HOME definidos".to_owned(),
                )
            })?;
        let state_base = absoluto(vars.xdg_state_home)
            .or_else(|| home.as_ref().map(|h| h.join(".local").join("state")))
            .ok_or_else(|| {
                ErroAtualizacao::ConfiguracaoInvalida(
                    "nem XDG_STATE_HOME nem HOME definidos".to_owned(),
                )
            })?;

        let bin_dir = absoluto(vars.agi_bin_dir)
            .or_else(|| home.as_ref().map(|h| h.join(".local").join("bin")))
            .ok_or_else(|| {
                ErroAtualizacao::ConfiguracaoInvalida(
                    "nem AGI_BIN_DIR nem HOME definidos".to_owned(),
                )
            })?;

        let systemd_user_dir = absoluto(vars.agi_systemd_user_dir)
            .unwrap_or_else(|| config_base.join("systemd").join("user"));
        let desktop_dir =
            absoluto(vars.agi_desktop_dir).unwrap_or_else(|| data_base.join("applications"));
        let icon_dir = absoluto(vars.agi_icon_dir).unwrap_or_else(|| {
            data_base
                .join("icons")
                .join("hicolor")
                .join("scalable")
                .join("apps")
        });

        Ok(Self {
            home,
            binarios: bin_dir,
            systemd_usuario: systemd_user_dir,
            aplicativos: desktop_dir,
            icones: icon_dir,
            configuracao: config_base.join("agi"),
            estado: state_base.join("agi"),
            runtime: absoluto(vars.xdg_runtime_dir),
        })
    }

    /// Diretório onde ficam `agi-daemon`, `agi-ui` e `agi`.
    #[must_use]
    pub fn bin_dir(&self) -> &Path {
        &self.binarios
    }

    /// Diretório `HOME`, se conhecido.
    #[must_use]
    pub fn home_dir(&self) -> Option<&Path> {
        self.home.as_deref()
    }

    /// Verdadeiro quando `bin_dir` coincide com `$HOME/.local/bin`.
    #[must_use]
    pub fn usa_bin_padrao(&self) -> bool {
        self.home
            .as_ref()
            .is_some_and(|h| h.join(".local").join("bin") == self.binarios)
    }

    /// Caminho instalado do binário `agi-daemon`.
    #[must_use]
    pub fn bin_daemon(&self) -> PathBuf {
        self.binarios.join("agi-daemon")
    }

    /// Caminho instalado do binário `agi-ui`.
    #[must_use]
    pub fn bin_ui(&self) -> PathBuf {
        self.binarios.join("agi-ui")
    }

    /// Caminho instalado da CLI `agi`.
    #[must_use]
    pub fn bin_cli(&self) -> PathBuf {
        self.binarios.join("agi")
    }

    /// Caminho instalado da unidade systemd de usuário (`agi-daemon.service`).
    #[must_use]
    pub fn unidade_systemd(&self) -> PathBuf {
        self.systemd_usuario.join("agi-daemon.service")
    }

    /// Caminho instalado do lançador (`AGI.desktop`).
    #[must_use]
    pub fn atalho_desktop(&self) -> PathBuf {
        self.aplicativos.join("AGI.desktop")
    }

    /// Caminho instalado do ícone SVG (`agi.svg`).
    #[must_use]
    pub fn icone_svg(&self) -> PathBuf {
        self.icones.join("agi.svg")
    }

    /// Diretório de configuração do usuário (`$XDG_CONFIG_HOME/agi`).
    #[must_use]
    pub fn config_dir(&self) -> &Path {
        &self.configuracao
    }

    /// Arquivo de preferências de atualização (`atualizacao.json`).
    #[must_use]
    pub fn arquivo_configuracao(&self) -> PathBuf {
        self.configuracao.join("atualizacao.json")
    }

    /// Diretório de estado do usuário (`$XDG_STATE_HOME/agi`).
    #[must_use]
    pub fn state_dir(&self) -> &Path {
        &self.estado
    }

    /// Arquivo com a versão validada atualmente instalada (`versao-instalada.json`).
    #[must_use]
    pub fn arquivo_versao_instalada(&self) -> PathBuf {
        self.estado.join("versao-instalada.json")
    }

    /// Banco SQLite principal do histórico do `agi-daemon` (ADR 0008).
    #[must_use]
    pub fn banco_diario(&self) -> PathBuf {
        self.estado.join("diario.sqlite3")
    }

    /// Diretório interno de controle das atualizações (`$XDG_STATE_HOME/agi/atualizacao`).
    #[must_use]
    pub fn dir_atualizacao(&self) -> PathBuf {
        self.estado.join("atualizacao")
    }

    /// Trava exclusiva que serializa operações de atualização.
    #[must_use]
    pub fn lock_atualizacao(&self) -> PathBuf {
        self.dir_atualizacao().join("atualizacao.lock")
    }

    /// Metadados de atualização preparada esperando Turno terminar.
    #[must_use]
    pub fn arquivo_pendente(&self) -> PathBuf {
        self.dir_atualizacao().join("pendente.json")
    }

    /// Metadados da transação de troca atualmente aberta.
    #[must_use]
    pub fn arquivo_transacao(&self) -> PathBuf {
        self.dir_atualizacao().join("transacao.json")
    }

    /// Diretório de staging de pacotes preparados.
    #[must_use]
    pub fn dir_preparada(&self) -> PathBuf {
        self.dir_atualizacao().join("preparada")
    }

    /// Diretório de snapshots temporários de binários e arquivos de empacotamento.
    #[must_use]
    pub fn dir_backups_arquivos(&self) -> PathBuf {
        self.dir_atualizacao().join("backups-arquivos")
    }

    /// Diretório de cópias consistentes do banco SQLite criadas antes de migrações.
    #[must_use]
    pub fn dir_backups_banco(&self) -> PathBuf {
        self.dir_atualizacao().join("backups-banco")
    }

    /// Socket Unix do daemon (`$XDG_RUNTIME_DIR/agi/daemon.sock`), quando `XDG_RUNTIME_DIR` está definido.
    #[must_use]
    pub fn socket_daemon(&self) -> Option<PathBuf> {
        self.runtime
            .as_ref()
            .map(|r| r.join("agi").join("daemon.sock"))
    }
}

pub(crate) struct VariaveisAmbiente {
    pub home: Option<OsString>,
    pub xdg_config_home: Option<OsString>,
    pub xdg_data_home: Option<OsString>,
    pub xdg_state_home: Option<OsString>,
    pub xdg_runtime_dir: Option<OsString>,
    pub agi_bin_dir: Option<OsString>,
    pub agi_systemd_user_dir: Option<OsString>,
    pub agi_desktop_dir: Option<OsString>,
    pub agi_icon_dir: Option<OsString>,
}

fn absoluto(valor: Option<OsString>) -> Option<PathBuf> {
    valor.map(PathBuf::from).filter(|p| p.is_absolute())
}

/// Garante que o diretório existe. Diretórios privados (`0o700`) têm sua
/// permissão reafirmada mesmo se já existirem; diretórios XDG compartilhados
/// preservam suas permissões pré-existentes.
pub(crate) fn garantir_diretorio(dir: &Path, modo: u32) -> Result<(), ErroAtualizacao> {
    if dir.exists() {
        if modo == 0o700 {
            fs::set_permissions(dir, fs::Permissions::from_mode(modo))?;
        }
        return Ok(());
    }
    DirBuilder::new().recursive(true).mode(modo).create(dir)?;
    if modo == 0o700 {
        fs::set_permissions(dir, fs::Permissions::from_mode(modo))?;
    }
    Ok(())
}

/// Grava `conteudo` no `destino` usando arquivo temporário no mesmo diretório,
/// permissões explícitas, `sync_all` e `rename` atômico, seguido de `fsync` do pai.
pub(crate) fn gravar_arquivo_atomico(
    destino: &Path,
    conteudo: &[u8],
    modo_arquivo: u32,
    modo_diretorio: u32,
) -> Result<(), ErroAtualizacao> {
    let dir = destino.parent().ok_or_else(|| {
        ErroAtualizacao::ConfiguracaoInvalida(format!(
            "caminho sem diretório pai: {}",
            destino.display()
        ))
    })?;
    garantir_diretorio(dir, modo_diretorio)?;

    let nome_base = destino
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("arquivo");
    let seq = CONTADOR_TEMP.fetch_add(1, Ordering::Relaxed);
    let temp = dir.join(format!(".{nome_base}.tmp.{}.{seq}", std::process::id()));

    let mut arquivo = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(modo_arquivo)
        .open(&temp)?;
    let resultado = (|| -> Result<(), ErroAtualizacao> {
        arquivo.write_all(conteudo)?;
        arquivo.sync_all()?;
        Ok(())
    })();
    drop(arquivo);

    if let Err(e) = resultado {
        let _ = fs::remove_file(&temp);
        return Err(e);
    }

    if let Err(e) = fs::rename(&temp, destino) {
        let _ = fs::remove_file(&temp);
        return Err(e.into());
    }
    sincronizar_diretorio(dir)?;
    Ok(())
}

/// Copia `origem` para `destino` atomicamente usando staging no mesmo diretório.
pub(crate) fn copiar_arquivo_atomico(
    origem: &Path,
    destino: &Path,
    modo_arquivo: u32,
    modo_diretorio: u32,
) -> Result<(), ErroAtualizacao> {
    let conteudo = fs::read(origem)?;
    gravar_arquivo_atomico(destino, &conteudo, modo_arquivo, modo_diretorio)
}

/// Sincroniza a entrada de diretório no disco após `rename` ou remoção.
pub(crate) fn sincronizar_diretorio(dir: &Path) -> Result<(), ErroAtualizacao> {
    let d = File::open(dir)?;
    d.sync_all()?;
    Ok(())
}

/// Formata um timestamp UTC atual em ISO-8601 (`YYYY-MM-DDTHH:MM:SSZ`) sem crates externas.
#[must_use]
pub(crate) fn agora_utc_iso() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    formatar_unix_utc(secs)
}

#[must_use]
pub(crate) fn formatar_unix_utc(segundos: u64) -> String {
    let dias_totais = segundos / 86_400;
    let resto = segundos % 86_400;
    let hora = resto / 3_600;
    let minuto = (resto % 3_600) / 60;
    let segundo = resto % 60;

    // Conversão civil a partir da era Unix (algoritmo de Howard Hinnant).
    let z = dias_totais.cast_signed() + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let dia = doy - (153 * mp + 2) / 5 + 1;
    let mes = mp + if mp < 10 { 3 } else { -9 };
    let ano = y + i64::from(mes <= 2);

    format!("{ano:04}-{mes:02}-{dia:02}T{hora:02}:{minuto:02}:{segundo:02}Z")
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn caminhos_isolados_ficam_todos_sob_a_raiz() {
        let raiz = Path::new("/tmp/teste-agi-isolado");
        let c = CaminhosInstalacao::isolado(raiz);
        assert!(c.bin_daemon().starts_with(raiz));
        assert!(c.bin_ui().starts_with(raiz));
        assert!(c.bin_cli().starts_with(raiz));
        assert!(c.unidade_systemd().starts_with(raiz));
        assert!(c.atalho_desktop().starts_with(raiz));
        assert!(c.icone_svg().starts_with(raiz));
        assert!(c.banco_diario().starts_with(raiz));
        assert!(c.socket_daemon().expect("socket").starts_with(raiz));
        assert!(c.usa_bin_padrao());
    }

    #[test]
    fn formatar_unix_utc_converte_epoch_e_data_conhecida() {
        assert_eq!(formatar_unix_utc(0), "1970-01-01T00:00:00Z");
        assert_eq!(formatar_unix_utc(1_765_478_400), "2025-12-11T18:40:00Z");
    }
}
