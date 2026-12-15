//! Instalação dos Agentes do Registro ACP: `npm install` (npx) e download de binário (binary).
//! Toda a rede e todo processo ficam atrás de [`Instalador`], para os testes não baixarem nada.

use std::collections::BTreeMap;
use std::fmt::Debug;
use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use serde::Deserialize;

/// Como o Registro distribui um Agente (`distribution`): npx, uvx ou binary por plataforma.
#[derive(Deserialize, Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct Distribuicao {
    #[serde(default)]
    pub npx: Option<Pacote>,
    #[serde(default)]
    pub uvx: Option<Pacote>,
    #[serde(default)]
    pub binary: Option<BTreeMap<String, Binario>>,
}

#[derive(Deserialize, Debug, Clone, PartialEq, Eq)]
pub(super) struct Pacote {
    pub package: String,
}

#[derive(Deserialize, Debug, Clone, PartialEq, Eq)]
pub(super) struct Binario {
    pub archive: String,
    pub cmd: String,
    #[serde(default)]
    pub sha256: Option<String>,
}

/// Plataforma do binário no Registro, como `linux-x86_64` ou `linux-aarch64`.
pub(super) fn plataforma() -> String {
    format!("{}-{}", std::env::consts::OS, std::env::consts::ARCH)
}

/// Pedaço de rede e de processo da instalação; a implementação real é [`Sistema`].
pub trait Instalador: Send + Sync + Debug {
    /// `npm install --prefix <prefixo> <pacote>`; devolve o primeiro executável em `.bin`.
    fn npm(&self, prefixo: &Path, pacote: &str) -> Result<PathBuf, String>;
    /// Baixa `url` para `pasta`, confere `sha256` quando houver, extrai e devolve `pasta/cmd`.
    fn binario(
        &self,
        url: &str,
        sha256: Option<&str>,
        pasta: &Path,
        cmd: &str,
    ) -> Result<PathBuf, String>;
}

/// Instalador de testes: não usa rede nem processo. Grava `pacote.txt` ou `origem.txt` com o que
/// teria sido instalado e cria um executável vazio; `erro` faz a instalação falhar.
#[derive(Debug, Clone, Default)]
pub struct InstaladorFalso {
    pub erro: Option<String>,
    /// Testes da instalação em andamento: a instalação espera o portão ser solto.
    pub portao: Option<std::sync::Arc<std::sync::Mutex<()>>>,
}

impl InstaladorFalso {
    fn esperar_portao(&self) {
        if let Some(portao) = &self.portao {
            drop(portao.lock());
        }
    }
}

impl Instalador for InstaladorFalso {
    fn npm(&self, prefixo: &Path, pacote: &str) -> Result<PathBuf, String> {
        if let Some(erro) = &self.erro {
            return Err(erro.clone());
        }
        self.esperar_portao();
        let bin = prefixo.join("node_modules").join(".bin");
        std::fs::create_dir_all(&bin).map_err(|e| e.to_string())?;
        std::fs::write(prefixo.join("pacote.txt"), pacote).map_err(|e| e.to_string())?;
        let executavel = bin.join("agente");
        std::fs::write(&executavel, "").map_err(|e| e.to_string())?;
        marcar_executavel(&executavel)?;
        Ok(executavel)
    }

    fn binario(
        &self,
        url: &str,
        sha256: Option<&str>,
        pasta: &Path,
        cmd: &str,
    ) -> Result<PathBuf, String> {
        if let Some(erro) = &self.erro {
            return Err(erro.clone());
        }
        self.esperar_portao();
        std::fs::create_dir_all(pasta).map_err(|e| e.to_string())?;
        let origem = format!("{url}\n{}", sha256.unwrap_or(""));
        std::fs::write(pasta.join("origem.txt"), origem).map_err(|e| e.to_string())?;
        let executavel = pasta.join(cmd.trim_start_matches("./"));
        std::fs::write(&executavel, "").map_err(|e| e.to_string())?;
        marcar_executavel(&executavel)?;
        Ok(executavel)
    }
}

/// Instalador real: `npm`, `sha256sum`, `tar`/`unzip` e HTTP por `ureq`.
#[derive(Debug)]
pub(super) struct Sistema;

impl Instalador for Sistema {
    fn npm(&self, prefixo: &Path, pacote: &str) -> Result<PathBuf, String> {
        std::fs::create_dir_all(prefixo).map_err(|e| e.to_string())?;
        let saida = Command::new("npm")
            .arg("install")
            .arg("--prefix")
            .arg(prefixo)
            .arg(pacote)
            .output()
            .map_err(|e| format!("npm não pôde ser executado: {e}"))?;
        if !saida.status.success() {
            return Err(String::from_utf8_lossy(&saida.stderr).trim().to_owned());
        }
        let bin = prefixo.join("node_modules").join(".bin");
        let mut executaveis: Vec<PathBuf> = std::fs::read_dir(&bin)
            .map_err(|e| format!("npm não instalou nenhum executável: {e}"))?
            .filter_map(|e| e.ok().map(|e| e.path()))
            .collect();
        executaveis.sort();
        executaveis
            .into_iter()
            .next()
            .ok_or_else(|| "npm não instalou nenhum executável.".to_owned())
    }

    fn binario(
        &self,
        url: &str,
        sha256: Option<&str>,
        pasta: &Path,
        cmd: &str,
    ) -> Result<PathBuf, String> {
        std::fs::create_dir_all(pasta).map_err(|e| e.to_string())?;
        let nome = url.rsplit('/').next().unwrap_or("agente").to_owned();
        let arquivo = pasta.join(&nome);
        baixar(url, &arquivo)?;
        if let Some(esperado) = sha256 {
            let saida = Command::new("sha256sum")
                .arg(&arquivo)
                .output()
                .map_err(|e| format!("sha256sum não pôde ser executado: {e}"))?;
            let obtido = String::from_utf8_lossy(&saida.stdout);
            let obtido = obtido.split_whitespace().next().unwrap_or_default();
            if !obtido.eq_ignore_ascii_case(esperado) {
                let _ = std::fs::remove_file(&arquivo);
                return Err("O arquivo baixado não confere com o sha256 do Registro.".to_owned());
            }
        }
        match formato(&nome) {
            Formato::TarGz => extrair("tar", &["-xzf"], &arquivo, pasta)?,
            Formato::Zip => extrair("unzip", &["-o", "-q"], &arquivo, pasta)?,
            Formato::Bruto => {}
        }
        let _ = std::fs::remove_file(&arquivo);
        let executavel = pasta.join(cmd.trim_start_matches("./"));
        if !executavel.is_file() {
            return Err(format!("O arquivo baixado não contém `{cmd}`."));
        }
        marcar_executavel(&executavel)?;
        Ok(executavel)
    }
}

/// Como o arquivo baixado vem empacotado, pelo nome.
enum Formato {
    TarGz,
    Zip,
    /// Binário solto: nada a extrair.
    Bruto,
}

fn formato(nome: &str) -> Formato {
    let minusculo = nome.to_ascii_lowercase();
    let arquivo = Path::new(&minusculo);
    let extensao = arquivo
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or_default();
    let tar = arquivo
        .file_stem()
        .and_then(|s| Path::new(s).extension())
        .is_some_and(|e| e == "tar");
    match extensao {
        "tgz" => Formato::TarGz,
        "gz" if tar => Formato::TarGz,
        "zip" => Formato::Zip,
        _ => Formato::Bruto,
    }
}

fn baixar(url: &str, destino: &Path) -> Result<(), String> {
    let agente = ureq::Agent::new_with_config(
        ureq::config::Config::builder()
            .timeout_global(Some(Duration::from_secs(300)))
            .build(),
    );
    let resposta = agente.get(url).call().map_err(|e| e.to_string())?;
    let mut corpo = Vec::new();
    resposta
        .into_body()
        .into_reader()
        .read_to_end(&mut corpo)
        .map_err(|e| e.to_string())?;
    std::fs::write(destino, corpo).map_err(|e| e.to_string())
}

fn extrair(programa: &str, flags: &[&str], arquivo: &Path, pasta: &Path) -> Result<(), String> {
    let mut comando = Command::new(programa);
    comando.args(flags).arg(arquivo);
    if programa == "tar" {
        comando.arg("-C").arg(pasta);
    } else {
        comando.arg("-d").arg(pasta);
    }
    let saida = comando
        .output()
        .map_err(|e| format!("{programa} não pôde ser executado: {e}"))?;
    if saida.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&saida.stderr).trim().to_owned())
    }
}

#[cfg(unix)]
fn marcar_executavel(caminho: &Path) -> Result<(), String> {
    use std::os::unix::fs::PermissionsExt as _;
    std::fs::set_permissions(caminho, std::fs::Permissions::from_mode(0o755))
        .map_err(|e| e.to_string())
}

#[cfg(not(unix))]
fn marcar_executavel(_caminho: &Path) -> Result<(), String> {
    Ok(())
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn formato_pelo_nome_do_arquivo() {
        assert!(matches!(formato("stakpak.tar.gz"), Formato::TarGz));
        assert!(matches!(formato("agente.TGZ"), Formato::TarGz));
        assert!(matches!(formato("agente.zip"), Formato::Zip));
        assert!(matches!(formato("agente"), Formato::Bruto));
        assert!(matches!(formato("solto.gz"), Formato::Bruto));
    }

    #[test]
    fn distribuicao_le_npx_e_binary_por_plataforma() {
        let json = r#"{
            "npx": {"package": "@compass-ai/nova@1.1.71"},
            "binary": {"linux-x86_64": {"archive": "https://x.test/a.tar.gz", "cmd": "./nova", "sha256": "ab"}}
        }"#;
        let d: Distribuicao = serde_json::from_str(json).unwrap();
        assert_eq!(d.npx.unwrap().package, "@compass-ai/nova@1.1.71");
        let b = &d.binary.unwrap()["linux-x86_64"];
        assert_eq!(b.cmd, "./nova");
        assert_eq!(b.sha256.as_deref(), Some("ab"));
        assert!(d.uvx.is_none());
    }
}
