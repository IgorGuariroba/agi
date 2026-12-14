//! Operações executadas fora do quadro da interface.
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

pub(super) fn expandir(texto: &str, home: &Path) -> PathBuf {
    match texto {
        "~" => home.to_owned(),
        _ => texto
            .strip_prefix("~/")
            .map_or_else(|| PathBuf::from(texto), |p| home.join(p)),
    }
}

pub(super) fn nome_valido(nome: &str) -> bool {
    !nome.is_empty()
        && nome != "."
        && nome != ".."
        && !nome.starts_with('-')
        && nome.len() <= 255
        && nome
            .chars()
            .all(|c| c.is_alphanumeric() || "._- ".contains(c))
}

pub(super) fn origem(texto: &str, github: bool) -> Result<(String, String), String> {
    let endereco = if github {
        let (dono, repo) = texto.split_once('/').ok_or("Use o formato owner/repo.")?;
        if ![dono, repo]
            .iter()
            .all(|s| nome_valido(s) && !s.contains(' '))
        {
            return Err("Use o formato owner/repo.".into());
        }
        format!("https://github.com/{texto}.git")
    } else {
        texto.to_owned()
    };
    let url = if let Some(resto) = endereco.strip_prefix("git@") {
        format!("ssh://git@{}", resto.replacen(':', "/", 1))
    } else {
        endereco.clone()
    };
    let url = url::Url::parse(&url).map_err(|_| "Informe uma URL Git HTTPS ou SSH.")?;
    if !matches!(url.scheme(), "https" | "ssh")
        || url.host_str().is_none()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err("Use HTTPS ou SSH sem credenciais na URL.".into());
    }
    let nome = url
        .path()
        .trim_end_matches('/')
        .rsplit('/')
        .next()
        .unwrap_or_default();
    let nome = nome.strip_suffix(".git").unwrap_or(nome);
    if !nome_valido(nome) {
        return Err("Nome de repositório inválido.".into());
    }
    Ok((endereco, nome.to_owned()))
}

fn comando(pasta: &Path, programa: &str, args: &[&str]) -> Result<(), String> {
    let saida = Command::new("timeout")
        .args(["-k", "5s", "120s", programa])
        .args(args)
        .current_dir(pasta)
        .stdin(Stdio::null())
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GH_PROMPT_DISABLED", "1")
        // Git prioriza user.email e usa EMAIL apenas quando não há identidade configurada.
        .env(
            "EMAIL",
            std::env::var_os("EMAIL").unwrap_or_else(|| "agi@localhost".into()),
        )
        .env("GIT_SSH_COMMAND", "ssh -o BatchMode=yes")
        .output()
        .map_err(|e| format!("{programa}: {e}"))?;
    if saida.status.success() {
        return Ok(());
    }
    let erro = String::from_utf8_lossy(&saida.stderr);
    Err(format!(
        "{programa} ({}): {}",
        saida.status,
        erro.trim().chars().take(320).collect::<String>()
    ))
}

fn reservar_pasta(pasta: &Path) -> Result<(), String> {
    fs::create_dir(pasta).map_err(|e| {
        if e.kind() == std::io::ErrorKind::AlreadyExists {
            format!(
                "{} já existe. Escolha outro nome ou abra a pasta local.",
                pasta.display()
            )
        } else {
            format!("{}: {e}", pasta.display())
        }
    })
}

pub(super) fn criar(base: &Path, nome: &str, privado: bool) -> Result<PathBuf, String> {
    if !nome_valido(nome) {
        return Err("Nome de projeto inválido.".into());
    }
    let pasta = base.join(nome);
    fs::create_dir_all(base).map_err(|e| e.to_string())?;
    reservar_pasta(&pasta)?;
    let inicializar = || -> Result<(), String> {
        comando(&pasta, "git", &["init"])?;
        fs::create_dir(pasta.join("assets")).map_err(|e| e.to_string())?;
        let icone = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64"><rect width="64" height="64" rx="14" fill="#147d75"/><path d="M15 48 32 14 49 48M22 36h20" stroke="white" stroke-width="5" fill="none"/></svg>"##;
        fs::write(pasta.join("assets/icon.svg"), icone).map_err(|e| e.to_string())?;
        let readme = format!(
            "<img src=\"assets/icon.svg\" width=\"64\" height=\"64\" alt=\"\">\n\n# {nome}\n\nCriado no AGI.\n"
        );
        fs::write(pasta.join("README.md"), readme).map_err(|e| e.to_string())?;
        comando(
            &pasta,
            "git",
            &["add", "--", "README.md", "assets/icon.svg"],
        )?;
        comando(&pasta, "git", &["commit", "-m", "Initial commit"])?;
        if privado {
            comando(
                &pasta,
                "gh",
                &[
                    "repo",
                    "create",
                    nome,
                    "--private",
                    "--source=.",
                    "--remote=origin",
                    "--push",
                ],
            )?;
        }
        Ok(())
    };
    inicializar().map_err(|e| format!("Pasta criada em {}. {e}", pasta.display()))?;
    Ok(pasta)
}

pub(super) fn abrir(pasta: &Path, url: Option<&str>) -> Result<PathBuf, String> {
    if let Some(url) = url {
        reservar_pasta(pasta)?;
        comando(pasta, "git", &["clone", "--", url, "."])
            .map_err(|e| format!("Pasta criada em {}. {e}", pasta.display()))?;
    }
    let real = pasta.canonicalize().map_err(|e| e.to_string())?;
    if !real.is_dir() {
        return Err("Escolha uma pasta existente.".into());
    }
    Ok(real)
}

pub(super) fn diretorios(pasta: &Path) -> Result<Vec<String>, String> {
    let mut lista = Vec::new();
    for entrada in fs::read_dir(pasta).map_err(|e| e.to_string())? {
        let entrada = entrada.map_err(|e| e.to_string())?;
        if entrada.path().is_dir()
            && let Ok(nome) = entrada.file_name().into_string()
        {
            lista.push(nome);
        }
    }
    lista.sort_by_key(|n| n.to_lowercase());
    Ok(lista)
}

#[cfg(test)]
mod testes {
    use super::*;
    #[test]
    fn cria_git_sem_sobrescrever_pasta_existente() {
        let base = tempfile::tempdir().unwrap();
        for nome in ["..", ".", "/tmp", "../fora", "a/b", "-opcao", ""] {
            assert!(criar(base.path(), nome, false).is_err());
        }
        let pasta = criar(base.path(), "teste", false).unwrap();
        assert!(pasta.join("assets/icon.svg").is_file());
        comando(&pasta, "git", &["rev-parse", "--verify", "HEAD"]).unwrap();
        fs::write(pasta.join("README.md"), "original").unwrap();
        assert!(criar(base.path(), "teste", false).is_err());
        assert_eq!(
            fs::read_to_string(pasta.join("README.md")).unwrap(),
            "original"
        );
    }

    #[test]
    fn valida_origem_antes_de_clonar() {
        assert_eq!(
            origem("org/app", true).unwrap().0,
            "https://github.com/org/app.git"
        );
        assert_eq!(
            origem("git@github.com:org/app.git", false).unwrap().1,
            "app"
        );
        for url in ["file:///tmp/a", "ext::git", "https://host/", "--help"] {
            assert!(origem(url, false).is_err());
        }
        assert!(origem("org/app/extra", true).is_err());
    }
}
