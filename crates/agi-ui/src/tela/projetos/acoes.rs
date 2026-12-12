use super::{Command, Path, PathBuf, Stdio, git};
use std::io::Read;

pub(super) fn comando(mut cmd: Command) -> Result<String, String> {
    let mut filho = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| e.to_string())?;
    let erros = filho.stderr.take().ok_or("Sem stderr")?;
    let leitor = std::thread::spawn(move || ler(erros));
    let saida = ler(filho.stdout.take().ok_or("Sem stdout")?);
    let status = filho.wait().map_err(|e| e.to_string())?;
    let erro = leitor.join().map_err(|_| "Erro de leitura")??;
    let texto = saida?;
    if status.success() {
        Ok(texto)
    } else {
        Err(format!("{status}\n{erro}\n{texto}"))
    }
}

fn ler(mut fluxo: impl Read) -> Result<String, String> {
    let mut bytes = Vec::new();
    fluxo
        .by_ref()
        .take(256_001)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() > 256_000 {
        std::io::copy(&mut fluxo, &mut std::io::sink()).map_err(|e| e.to_string())?;
        bytes.truncate(256_000);
        bytes.extend_from_slice("\n… saída limitada a 256 kB".as_bytes());
    }
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

fn revisao(pasta: &Path, nome: &str) -> Result<String, String> {
    git(
        pasta,
        &[
            "rev-parse",
            "--verify",
            "--end-of-options",
            &format!("{nome}^{{commit}}"),
        ],
    )
    .map(|s| s.trim().to_owned())
}

pub(super) fn comparar(pasta: &Path, de: &str, ate: &str) -> Result<String, String> {
    let diff = git(
        pasta,
        &[
            "diff",
            "--no-color",
            "--no-ext-diff",
            "--no-textconv",
            &revisao(pasta, de)?,
            &revisao(pasta, ate)?,
            "--",
        ],
    )?;
    Ok(if diff.is_empty() {
        "Sem diferenças.".into()
    } else {
        diff
    })
}

pub(super) fn isolar(pasta: &Path, copia: &Path, base: &str) -> Result<(), String> {
    if !copia.is_absolute() || copia.try_exists().map_err(|e| e.to_string())? {
        return Err("Informe uma nova pasta com caminho absoluto.".into());
    }
    git(
        pasta,
        &[
            "worktree",
            "add",
            "--detach",
            "--",
            copia.to_str().ok_or("Caminho inválido")?,
            &revisao(pasta, base)?,
        ],
    )?;
    Ok(())
}

pub(super) fn copias(pasta: &Path) -> Result<Vec<PathBuf>, String> {
    let lista = git(pasta, &["worktree", "list", "--porcelain", "-z"])?;
    Ok(lista
        .split("\0\0")
        .filter_map(|item| {
            let mut campos = item.split('\0');
            let caminho = campos.next()?.strip_prefix("worktree ")?;
            campos
                .any(|s| s.starts_with("HEAD "))
                .then(|| PathBuf::from(caminho))
        })
        .collect())
}

pub(super) fn scripts(pasta: &Path) -> Vec<(String, String)> {
    let Some(json) = std::fs::File::open(pasta.join("package.json"))
        .ok()
        .and_then(|f| serde_json::from_reader::<_, serde_json::Value>(f.take(1_048_576)).ok())
    else {
        return Vec::new();
    };
    json["scripts"]
        .as_object()
        .into_iter()
        .flatten()
        .filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_owned())))
        .collect()
}

pub(super) fn abrir(pasta: &Path, programa: &str) -> Result<(), String> {
    let mut filho = Command::new(programa)
        .arg(pasta)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| e.to_string())?;
    std::thread::spawn(move || {
        let _ = filho.wait();
    });
    Ok(())
}
