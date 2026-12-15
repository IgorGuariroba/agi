//! Histórico de sessões do Claude Code e do Codex: as pastas em que o usuário trabalhou,
//! agrupadas pelo remoto git, para "Encontrar meus projetos" (casca.40–45).

use std::collections::BTreeMap;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// Agente que gravou a sessão.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Origem {
    Claude,
    Codex,
}

/// Uma linha da revisão: um repositório (pelo remoto git) ou uma pasta sem remoto.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Achado {
    /// `dono/repositorio` do remoto `origin`; `None` vai para "Outras pastas".
    pub remoto: Option<String>,
    /// Pasta mais recente do grupo: é ela que vira o Projeto.
    pub pasta: PathBuf,
    pub sessoes: usize,
    pub origens: Vec<Origem>,
    pub ultima: SystemTime,
}

/// Lê o histórico em `home` e devolve os repositórios primeiro e as pastas sem remoto
/// depois, cada grupo do mais recente para o mais antigo. Pastas que não existem mais
/// ficam de fora.
pub(super) fn achar(home: &Path) -> Vec<Achado> {
    let mut sessoes = Vec::new();
    for arquivo in jsonl(&home.join(".claude/projects"), 1) {
        if let Some(pasta) = cwd(&arquivo, |v| v.get("cwd")) {
            sessoes.push((pasta, Origem::Claude, modificado(&arquivo)));
        }
    }
    for arquivo in jsonl(&home.join(".codex/sessions"), 3) {
        if let Some(pasta) = cwd(&arquivo, cwd_do_codex) {
            sessoes.push((pasta, Origem::Codex, modificado(&arquivo)));
        }
    }
    let mut grupos: BTreeMap<(Option<String>, Option<PathBuf>), Achado> = BTreeMap::new();
    let mut remotos: BTreeMap<PathBuf, Option<String>> = BTreeMap::new();
    for (pasta, origem, quando) in sessoes {
        if !pasta.is_dir() {
            continue;
        }
        let remoto = remotos
            .entry(pasta.clone())
            .or_insert_with(|| remoto(&pasta))
            .clone();
        let chave = match &remoto {
            Some(r) => (Some(r.clone()), None),
            None => (None, Some(pasta.clone())),
        };
        let grupo = grupos.entry(chave).or_insert_with(|| Achado {
            remoto,
            pasta: pasta.clone(),
            sessoes: 0,
            origens: Vec::new(),
            ultima: SystemTime::UNIX_EPOCH,
        });
        grupo.sessoes += 1;
        if !grupo.origens.contains(&origem) {
            grupo.origens.push(origem);
            grupo.origens.sort();
        }
        if quando >= grupo.ultima {
            grupo.ultima = quando;
            grupo.pasta = pasta;
        }
    }
    let mut lista: Vec<Achado> = grupos.into_values().collect();
    lista.sort_by(|a, b| {
        a.remoto
            .is_none()
            .cmp(&b.remoto.is_none())
            .then(b.ultima.cmp(&a.ultima))
    });
    lista
}

/// No Codex, o `cwd` fica no `payload` da linha `session_meta`.
fn cwd_do_codex(v: &serde_json::Value) -> Option<&serde_json::Value> {
    if v.get("type")?.as_str()? != "session_meta" {
        return None;
    }
    v.get("payload")?.get("cwd")
}

/// Arquivos `.jsonl` até `fundo` níveis abaixo de `raiz`.
fn jsonl(raiz: &Path, fundo: usize) -> Vec<PathBuf> {
    let mut saida = Vec::new();
    let Ok(entradas) = std::fs::read_dir(raiz) else {
        return saida;
    };
    for entrada in entradas.flatten() {
        let caminho = entrada.path();
        if caminho.is_dir() {
            if fundo > 0 {
                saida.extend(jsonl(&caminho, fundo - 1));
            }
        } else if caminho.extension().is_some_and(|e| e == "jsonl") {
            saida.push(caminho);
        }
    }
    saida
}

/// A pasta de trabalho da sessão: o primeiro `cwd` das primeiras linhas do arquivo.
fn cwd(
    arquivo: &Path,
    campo: fn(&serde_json::Value) -> Option<&serde_json::Value>,
) -> Option<PathBuf> {
    let leitor = BufReader::new(std::fs::File::open(arquivo).ok()?);
    leitor
        .lines()
        .take(50)
        .map_while(Result::ok)
        .find_map(|linha| {
            let valor: serde_json::Value = serde_json::from_str(&linha).ok()?;
            let texto = campo(&valor)?.as_str()?;
            (!texto.is_empty()).then(|| PathBuf::from(texto))
        })
}

fn modificado(arquivo: &Path) -> SystemTime {
    std::fs::metadata(arquivo)
        .and_then(|m| m.modified())
        .unwrap_or(SystemTime::UNIX_EPOCH)
}

/// `dono/repositorio` do remoto `origin` da pasta, se ela estiver num repositório git.
fn remoto(pasta: &Path) -> Option<String> {
    let url = super::projetos::git(pasta, &["remote", "get-url", "origin"]).ok()?;
    nome_do_remoto(url.trim())
}

/// `https://host/dono/repo.git` e `git@host:dono/repo.git` viram `dono/repo`.
pub(super) fn nome_do_remoto(url: &str) -> Option<String> {
    let caminho = url
        .split_once("://")
        .map_or_else(
            || url.split_once(':').map(|(_, c)| c),
            |(_, resto)| resto.split_once('/').map(|(_, c)| c),
        )?
        .trim_end_matches('/');
    let caminho = caminho.strip_suffix(".git").unwrap_or(caminho);
    let mut partes = caminho.rsplit('/');
    let repo = partes.next().filter(|s| !s.is_empty())?;
    let dono = partes.next().filter(|s| !s.is_empty())?;
    Some(format!("{dono}/{repo}"))
}

/// Tempo desde a última sessão, curto como na régua ("agora", "5 min", "3 h", "2 d").
pub(super) fn desde(quando: SystemTime, agora: SystemTime) -> String {
    let s = agora.duration_since(quando).map_or(0, |d| d.as_secs());
    match s {
        0..60 => "agora".to_owned(),
        60..3_600 => format!("{} min", s / 60),
        3_600..86_400 => format!("{} h", s / 3_600),
        _ => format!("{} d", s / 86_400),
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    fn git(pasta: &Path, args: &[&str]) {
        let ok = std::process::Command::new("git")
            .arg("-C")
            .arg(pasta)
            .args(args)
            .status()
            .is_ok_and(|s| s.success());
        assert!(ok, "git {args:?}");
    }

    #[test]
    fn remotos_https_e_ssh_viram_dono_e_repositorio() {
        for (url, nome) in [
            ("https://github.com/exemplo/alfa.git", Some("exemplo/alfa")),
            ("git@github.com:exemplo/beta.git", Some("exemplo/beta")),
            ("ssh://git@host:22/grupo/sub/repo", Some("sub/repo")),
            ("https://host/sozinho", None),
        ] {
            assert_eq!(nome_do_remoto(url).as_deref(), nome, "{url}");
        }
    }

    #[test]
    fn agrupa_pelo_remoto_e_deixa_pastas_sem_git_no_fim() {
        let raiz = tempfile::tempdir().unwrap();
        let home = raiz.path().join("home");
        let proj = raiz.path().join("projetos");
        for (nome, url) in [
            ("alfa", Some("https://github.com/exemplo/alfa.git")),
            ("gama", None),
        ] {
            let pasta = proj.join(nome);
            std::fs::create_dir_all(&pasta).unwrap();
            if let Some(url) = url {
                git(&pasta, &["init", "-q"]);
                git(&pasta, &["remote", "add", "origin", url]);
            }
        }
        let claude = home.join(".claude/projects/x");
        std::fs::create_dir_all(&claude).unwrap();
        for (i, nome) in ["alfa", "gama", "sumiu"].iter().enumerate() {
            let linha = serde_json::json!({"type": "user", "cwd": proj.join(nome)});
            std::fs::write(claude.join(format!("{i}.jsonl")), format!("{linha}\n")).unwrap();
        }
        let codex = home.join(".codex/sessions/2026/12/13");
        std::fs::create_dir_all(&codex).unwrap();
        let meta =
            serde_json::json!({"type": "session_meta", "payload": {"cwd": proj.join("alfa")}});
        std::fs::write(codex.join("rollout-1.jsonl"), format!("{meta}\n")).unwrap();

        let achados = achar(&home);
        assert_eq!(achados.len(), 2, "{achados:?}");
        assert_eq!(achados[0].remoto.as_deref(), Some("exemplo/alfa"));
        assert_eq!(achados[0].sessoes, 2);
        assert_eq!(achados[0].origens, [Origem::Claude, Origem::Codex]);
        assert_eq!(achados[1].remoto, None);
        assert_eq!(achados[1].pasta, proj.join("gama"));
    }

    #[test]
    fn sem_historico_nada_e_achado() {
        let raiz = tempfile::tempdir().unwrap();
        assert_eq!(achar(raiz.path()), []);
    }

    #[test]
    fn tempo_desde_a_ultima_sessao() {
        let agora = SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_000_000);
        let antes = |s| agora - std::time::Duration::from_secs(s);
        assert_eq!(desde(antes(5), agora), "agora");
        assert_eq!(desde(antes(300), agora), "5 min");
        assert_eq!(desde(antes(7_200), agora), "2 h");
        assert_eq!(desde(antes(172_800), agora), "2 d");
    }
}
