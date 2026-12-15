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

/// Uma sessão que dá para trazer como **Thread**: tem id e uma mensagem do usuário.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Sessao {
    pub id: String,
    pub origem: Origem,
    pub pasta: PathBuf,
    /// Primeira mensagem do usuário.
    pub pedido: String,
    /// Última resposta do Agente.
    pub resposta: Option<String>,
    pub quando: SystemTime,
}

/// Uma linha da revisão: um repositório (pelo remoto git) ou uma pasta sem remoto.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Achado {
    /// `dono/repositorio` do remoto `origin`; `None` vai para "Outras pastas".
    pub remoto: Option<String>,
    /// Pasta mais recente do grupo: é ela que vira o Projeto.
    pub pasta: PathBuf,
    /// Todas as sessões no histórico, importáveis ou não.
    pub sessoes: usize,
    /// As que viram Threads, da mais antiga para a mais recente.
    pub importaveis: Vec<Sessao>,
    pub origens: Vec<Origem>,
    pub ultima: SystemTime,
}

/// Lê o histórico em `home` e devolve os repositórios primeiro e as pastas sem remoto
/// depois, cada grupo do mais recente para o mais antigo. Pastas que não existem mais
/// ficam de fora.
pub(super) fn achar(home: &Path) -> Vec<Achado> {
    let mut sessoes = Vec::new();
    for arquivo in jsonl(&home.join(".claude/projects"), 1) {
        sessoes.extend(ler(&arquivo, Origem::Claude));
    }
    for arquivo in jsonl(&home.join(".codex/sessions"), 3) {
        sessoes.extend(ler(&arquivo, Origem::Codex));
    }
    sessoes.sort_by_key(|(s, _)| s.quando);
    let mut grupos: BTreeMap<(Option<String>, Option<PathBuf>), Achado> = BTreeMap::new();
    let mut remotos: BTreeMap<PathBuf, Option<String>> = BTreeMap::new();
    for (sessao, importavel) in sessoes {
        let pasta = sessao.pasta.clone();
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
            importaveis: Vec::new(),
            origens: Vec::new(),
            ultima: SystemTime::UNIX_EPOCH,
        });
        grupo.sessoes += 1;
        if !grupo.origens.contains(&sessao.origem) {
            grupo.origens.push(sessao.origem);
            grupo.origens.sort();
        }
        if sessao.quando >= grupo.ultima {
            grupo.ultima = sessao.quando;
            grupo.pasta = pasta;
        }
        if importavel {
            grupo.importaveis.push(sessao);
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

/// Lê uma sessão. Sem `cwd` não há pasta e a sessão some; sem id ou sem mensagem do
/// usuário ela conta na pasta, mas não vira Thread.
fn ler(arquivo: &Path, origem: Origem) -> Option<(Sessao, bool)> {
    let leitor = BufReader::new(std::fs::File::open(arquivo).ok()?);
    let (mut pasta, mut id, mut pedido, mut resposta) = (None, None, None, None);
    for linha in leitor.lines().map_while(Result::ok) {
        let Ok(v) = serde_json::from_str::<serde_json::Value>(&linha) else {
            continue;
        };
        let lido = match origem {
            Origem::Claude => linha_do_claude(&v),
            Origem::Codex => linha_do_codex(&v),
        };
        pasta = pasta.or(lido.pasta);
        id = id.or(lido.id);
        if pedido.is_none() {
            pedido = lido.pedido;
        }
        if lido.resposta.is_some() {
            resposta = lido.resposta;
        }
    }
    let pasta = PathBuf::from(pasta.filter(|p: &String| !p.is_empty())?);
    let importavel = id.is_some() && pedido.is_some();
    Some((
        Sessao {
            id: id.unwrap_or_default(),
            origem,
            pasta,
            pedido: pedido.unwrap_or_default(),
            resposta,
            quando: modificado(arquivo),
        },
        importavel,
    ))
}

/// O que uma linha do histórico diz sobre a sessão.
#[derive(Default)]
struct Linha {
    pasta: Option<String>,
    id: Option<String>,
    pedido: Option<String>,
    resposta: Option<String>,
}

fn texto(v: Option<&serde_json::Value>) -> Option<String> {
    v?.as_str().map(str::to_owned)
}

/// Junta os blocos de texto de um `content` (texto puro ou lista de blocos).
fn conteudo(v: Option<&serde_json::Value>, tipos: &[&str]) -> Option<String> {
    let v = v?;
    if let Some(t) = v.as_str() {
        return Some(t.to_owned());
    }
    let partes: Vec<&str> = v
        .as_array()?
        .iter()
        .filter(|b| {
            b.get("type")
                .and_then(serde_json::Value::as_str)
                .is_some_and(|t| tipos.contains(&t))
        })
        .filter_map(|b| b.get("text")?.as_str())
        .collect();
    (!partes.is_empty()).then(|| partes.join("\n"))
}

/// Mensagem escrita pelo usuário: sem marcação do próprio CLI (`<command-name>`,
/// `<environment_context>`, instruções do `AGENTS.md`).
fn do_usuario(t: Option<String>) -> Option<String> {
    let t = t?.trim().to_owned();
    (!t.is_empty() && !t.starts_with('<') && !t.starts_with("# AGENTS.md")).then_some(t)
}

fn linha_do_claude(v: &serde_json::Value) -> Linha {
    let mut l = Linha {
        pasta: texto(v.get("cwd")),
        id: texto(v.get("sessionId")),
        ..Linha::default()
    };
    let mensagem = v.get("message").and_then(|m| m.get("content"));
    match v.get("type").and_then(serde_json::Value::as_str) {
        Some("user") if v.get("isMeta") != Some(&serde_json::Value::Bool(true)) => {
            l.pedido = do_usuario(conteudo(mensagem, &["text"]));
        }
        Some("assistant") => l.resposta = conteudo(mensagem, &["text"]),
        _ => {}
    }
    l
}

fn tipo(o: &serde_json::Value) -> Option<&str> {
    o.get("type").and_then(serde_json::Value::as_str)
}

fn linha_do_codex(v: &serde_json::Value) -> Linha {
    let mut l = Linha::default();
    let Some(p) = v.get("payload") else {
        return l;
    };
    match (tipo(v), tipo(p)) {
        (Some("session_meta"), _) => {
            l.pasta = texto(p.get("cwd"));
            l.id = texto(p.get("id"));
        }
        (Some("event_msg"), Some("user_message")) => l.pedido = do_usuario(texto(p.get("message"))),
        (Some("event_msg"), Some("agent_message")) => l.resposta = texto(p.get("message")),
        (Some("response_item"), Some("message")) => {
            match p.get("role").and_then(serde_json::Value::as_str) {
                Some("user") => {
                    l.pedido = do_usuario(conteudo(p.get("content"), &["input_text"]));
                }
                Some("assistant") => l.resposta = conteudo(p.get("content"), &["output_text"]),
                _ => {}
            }
        }
        _ => {}
    }
    l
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
            let linhas = [
                serde_json::json!({"type": "user", "cwd": proj.join(nome), "sessionId": format!("c{i}"),
                    "message": {"role": "user", "content": "<command-name>/clear</command-name>"}}),
                serde_json::json!({"type": "user", "cwd": proj.join(nome), "sessionId": format!("c{i}"),
                    "message": {"role": "user", "content": [{"type": "text", "text": "faça X"}]}}),
                serde_json::json!({"type": "assistant", "sessionId": format!("c{i}"),
                    "message": {"content": [{"type": "text", "text": "feito"}]}}),
            ];
            let texto: String = linhas.iter().map(|l| l.to_string() + "\n").collect();
            std::fs::write(claude.join(format!("{i}.jsonl")), texto).unwrap();
        }
        let codex = home.join(".codex/sessions/2026/12/13");
        std::fs::create_dir_all(&codex).unwrap();
        // Só metadados: conta na pasta, mas não vira Thread.
        let meta = serde_json::json!({"type": "session_meta", "payload": {"id": "x1", "cwd": proj.join("alfa")}});
        std::fs::write(codex.join("rollout-1.jsonl"), format!("{meta}\n")).unwrap();

        let achados = achar(&home);
        assert_eq!(achados.len(), 2, "{achados:?}");
        assert_eq!(achados[0].remoto.as_deref(), Some("exemplo/alfa"));
        assert_eq!(achados[0].sessoes, 2);
        assert_eq!(achados[0].origens, [Origem::Claude, Origem::Codex]);
        let importadas: Vec<_> = achados[0]
            .importaveis
            .iter()
            .map(|s| (s.id.as_str(), s.pedido.as_str(), s.resposta.as_deref()))
            .collect();
        assert_eq!(importadas, [("c0", "faça X", Some("feito"))]);
        assert_eq!(achados[1].remoto, None);
        assert_eq!(achados[1].pasta, proj.join("gama"));
    }

    #[test]
    fn codex_traz_id_primeira_mensagem_e_ultima_resposta() {
        let raiz = tempfile::tempdir().unwrap();
        let arquivo = raiz.path().join("rollout.jsonl");
        let linhas = [
            serde_json::json!({"type": "session_meta", "payload": {"id": "s9", "cwd": raiz.path()}}),
            serde_json::json!({"type": "response_item", "payload": {"type": "message", "role": "user",
                "content": [{"type": "input_text", "text": "<environment_context>x</environment_context>"}]}}),
            serde_json::json!({"type": "event_msg", "payload": {"type": "user_message", "message": "oi"}}),
            serde_json::json!({"type": "event_msg", "payload": {"type": "agent_message", "message": "um"}}),
            serde_json::json!({"type": "event_msg", "payload": {"type": "agent_message", "message": "dois"}}),
        ];
        let texto: String = linhas.iter().map(|l| l.to_string() + "\n").collect();
        std::fs::write(&arquivo, texto).unwrap();
        let (sessao, importavel) = ler(&arquivo, Origem::Codex).unwrap();
        assert!(importavel);
        assert_eq!((sessao.id.as_str(), sessao.pedido.as_str()), ("s9", "oi"));
        assert_eq!(sessao.resposta.as_deref(), Some("dois"));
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
