//! Consulta de releases, política de URLs confiáveis e download seguro.

use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use semver::Version;
use url::Url;

use crate::caminhos::copiar_arquivo_atomico;
use crate::erro::ErroAtualizacao;
use crate::tipos::{Canal, InfoRelease, ReleaseBruto, SituacaoAtualizacao};

const HOSTS_GITHUB: [&str; 4] = [
    "github.com",
    "api.github.com",
    "objects.githubusercontent.com",
    "release-assets.githubusercontent.com",
];

const MAX_RELEASES_JSON_BYTES: u64 = 2 * 1024 * 1024;

/// Política de validação para URLs de metadados e pacotes de release.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PoliticaUrl {
    hosts_confiaveis: Vec<String>,
    permitir_http_loopback: bool,
}

impl Default for PoliticaUrl {
    fn default() -> Self {
        Self::padrao()
    }
}

impl PoliticaUrl {
    /// Política padrão de produção: exige HTTPS em hosts oficiais do GitHub.
    #[must_use]
    pub fn padrao() -> Self {
        Self {
            hosts_confiaveis: HOSTS_GITHUB.iter().map(|s| (*s).to_owned()).collect(),
            permitir_http_loopback: false,
        }
    }

    /// Permite também `http://127.0.0.1` ou `http://localhost` para testes isolados.
    #[must_use]
    pub fn com_loopback_http(mut self) -> Self {
        self.permitir_http_loopback = true;
        self
    }

    /// Permite um host HTTPS adicional (espelho corporativo ou de teste).
    #[must_use]
    pub fn com_host_adicional(mut self, host: impl Into<String>) -> Self {
        self.hosts_confiaveis.push(host.into().to_ascii_lowercase());
        self
    }

    /// Valida a URL contra a política configurada.
    ///
    /// # Errors
    ///
    /// Falha se a URL for inválida ou violar a política de acesso da fonte.
    pub fn validar(&self, texto: &str) -> Result<Url, ErroAtualizacao> {
        let url =
            Url::parse(texto).map_err(|e| ErroAtualizacao::UrlInvalida(format!("{texto}: {e}")))?;
        if !url.username().is_empty() || url.password().is_some() {
            return Err(ErroAtualizacao::UrlInvalida(
                "credenciais embutidas na URL são proibidas".to_owned(),
            ));
        }
        let host = url
            .host_str()
            .ok_or_else(|| ErroAtualizacao::UrlInvalida(format!("URL sem host: {texto}")))?
            .to_ascii_lowercase();

        match url.scheme() {
            "https" => {
                if self.hosts_confiaveis.iter().any(|h| h == &host) {
                    Ok(url)
                } else {
                    Err(ErroAtualizacao::HostNaoConfiavel(host))
                }
            }
            "http" if self.permitir_http_loopback && eh_loopback(&host) => Ok(url),
            "http" => Err(ErroAtualizacao::UrlInvalida(format!(
                "HTTP não criptografado recusado: {texto}"
            ))),
            esquema => Err(ErroAtualizacao::UrlInvalida(format!(
                "esquema não suportado '{esquema}': {texto}"
            ))),
        }
    }
}

fn eh_loopback(host: &str) -> bool {
    matches!(host, "127.0.0.1" | "localhost" | "[::1]" | "::1")
}

/// Origem abstrata de metadados e download de releases (GitHub real, servidor local ou pasta).
pub trait FonteReleases: fmt::Debug + Send + Sync {
    /// Lista os releases disponíveis na origem.
    ///
    /// # Errors
    ///
    /// Falha se a fonte não puder obter ou interpretar a lista de versões.
    fn listar_releases(&self) -> Result<Vec<ReleaseBruto>, ErroAtualizacao>;

    /// Baixa o arquivo de `url` para `destino` impondo o limite máximo de bytes.
    ///
    /// # Errors
    ///
    /// Falha se a URL for recusada, o limite de bytes for excedido ou a transferência ou
    /// gravação falhar.
    fn baixar_arquivo(
        &self,
        url: &str,
        destino: &Path,
        max_bytes: u64,
    ) -> Result<(), ErroAtualizacao>;

    /// Informa o percentual quando a fonte conhece o tamanho do pacote.
    ///
    /// # Errors
    ///
    /// Propaga os erros de download, inclusive violações do limite de bytes.
    fn baixar_com_progresso(
        &self,
        url: &str,
        destino: &Path,
        max_bytes: u64,
        _progresso: &mut dyn FnMut(u8),
    ) -> Result<(), ErroAtualizacao> {
        self.baixar_arquivo(url, destino, max_bytes)
    }

    /// Política de URL usada ao validar os assets selecionados.
    fn politica_url(&self) -> &PoliticaUrl;
}

/// Seleciona o release mais recente compatível com `canal` e compara com `versao_atual`.
///
/// # Errors
///
/// Falha se a versão atual for inválida ou a política rejeitar a URL do pacote ou do
/// checksum de uma versão candidata.
pub fn selecionar_release(
    versao_atual: &str,
    canal: Canal,
    releases: &[ReleaseBruto],
    politica: &PoliticaUrl,
) -> Result<SituacaoAtualizacao, ErroAtualizacao> {
    let atual_limpa = versao_atual.trim().trim_start_matches('v');
    let semver_atual = Version::parse(atual_limpa)
        .map_err(|e| ErroAtualizacao::SemVer(format!("{versao_atual}: {e}")))?;

    let mut melhor: Option<(Version, InfoRelease)> = None;

    for release in releases {
        if release.draft {
            continue;
        }
        let Some(tag_sem_v) = release.tag_name.strip_prefix('v') else {
            continue;
        };
        let Ok(ver) = Version::parse(tag_sem_v) else {
            continue;
        };
        let eh_pre = release.prerelease || !ver.pre.is_empty();
        if canal == Canal::Estavel && eh_pre {
            continue;
        }

        let nome_pacote = format!("agi-{}-linux-x86_64.tar.gz", release.tag_name);
        let nome_checksum = format!("{nome_pacote}.sha256");

        let Some(asset_pacote) = release.assets.iter().find(|a| a.name == nome_pacote) else {
            continue;
        };
        let Some(asset_checksum) = release.assets.iter().find(|a| a.name == nome_checksum) else {
            continue;
        };

        politica.validar(&asset_pacote.browser_download_url)?;
        politica.validar(&asset_checksum.browser_download_url)?;

        let substituir = match &melhor {
            None => true,
            Some((atual_melhor, _)) => ver > *atual_melhor,
        };
        if substituir {
            let info = InfoRelease {
                versao: ver.to_string(),
                tag: release.tag_name.clone(),
                canal: if eh_pre { Canal::Alfa } else { Canal::Estavel },
                pre_release: eh_pre,
                notas: release.body.clone(),
                publicado_em: release.published_at.clone(),
                url_pacote: asset_pacote.browser_download_url.clone(),
                url_checksum: asset_checksum.browser_download_url.clone(),
                nome_pacote,
            };
            melhor = Some((ver, info));
        }
    }

    match melhor {
        Some((ver, info)) if ver > semver_atual => Ok(SituacaoAtualizacao::Disponivel {
            versao_atual: semver_atual.to_string(),
            canal,
            release: info,
        }),
        Some((_, info)) => Ok(SituacaoAtualizacao::Atualizada {
            versao_atual: semver_atual.to_string(),
            canal,
            ultimo_release: Some(info),
        }),
        None => Ok(SituacaoAtualizacao::Atualizada {
            versao_atual: semver_atual.to_string(),
            canal,
            ultimo_release: None,
        }),
    }
}

/// Fonte de releases baseada no `curl` do sistema (GitHub Releases ou espelho HTTPS/loopback).
#[derive(Debug, Clone)]
pub struct FonteGitHubCurl {
    repositorio: String,
    url_base: Option<String>,
    politica: PoliticaUrl,
}

impl FonteGitHubCurl {
    /// Cria uma fonte apontando para o repositório GitHub ou para `url_base` opcional.
    ///
    /// # Errors
    ///
    /// Falha se o repositório não seguir o formato `dono/nome` ou a URL base for inválida ou
    /// proibida.
    pub fn new(
        repositorio: impl Into<String>,
        url_base: Option<String>,
    ) -> Result<Self, ErroAtualizacao> {
        let repositorio = repositorio.into();
        if !repositorio_valido(&repositorio) {
            return Err(ErroAtualizacao::ConfiguracaoInvalida(format!(
                "repositório inválido: '{repositorio}' (esperado dono/nome)"
            )));
        }
        let mut politica = PoliticaUrl::padrao();
        if let Some(base) = &url_base
            && let Ok(parsed) = Url::parse(base)
            && parsed.scheme() == "http"
            && parsed.host_str().is_some_and(eh_loopback)
        {
            politica = politica.com_loopback_http();
        }
        if let Some(base) = &url_base {
            politica.validar(base)?;
        }
        Ok(Self {
            repositorio,
            url_base: url_base.map(|b| b.trim_end_matches('/').to_owned()),
            politica,
        })
    }

    fn url_lista_releases(&self) -> String {
        match &self.url_base {
            Some(base) => format!("{base}/releases.json"),
            None => format!(
                "https://api.github.com/repos/{}/releases?per_page=30",
                self.repositorio
            ),
        }
    }
}

impl FonteReleases for FonteGitHubCurl {
    fn listar_releases(&self) -> Result<Vec<ReleaseBruto>, ErroAtualizacao> {
        let url = self.url_lista_releases();
        let validada = self.politica.validar(&url)?;
        let bytes = executar_curl_bytes(&validada, MAX_RELEASES_JSON_BYTES)?;
        if let Ok(lista) = serde_json::from_slice::<Vec<ReleaseBruto>>(&bytes) {
            return Ok(lista);
        }
        let unico: ReleaseBruto = serde_json::from_slice(&bytes)?;
        Ok(vec![unico])
    }

    fn baixar_arquivo(
        &self,
        url: &str,
        destino: &Path,
        max_bytes: u64,
    ) -> Result<(), ErroAtualizacao> {
        self.baixar_com_progresso(url, destino, max_bytes, &mut |_| {})
    }

    fn baixar_com_progresso(
        &self,
        url: &str,
        destino: &Path,
        max_bytes: u64,
        progresso: &mut dyn FnMut(u8),
    ) -> Result<(), ErroAtualizacao> {
        let validada = self.politica.validar(url)?;
        executar_curl_para_arquivo(&validada, destino, max_bytes, progresso)
    }

    fn politica_url(&self) -> &PoliticaUrl {
        &self.politica
    }
}

/// Fonte offline baseada em um diretório local contendo `releases.json` e os pacotes.
#[derive(Debug, Clone)]
pub struct FonteDiretorioLocal {
    diretorio: PathBuf,
    politica: PoliticaUrl,
}

impl FonteDiretorioLocal {
    /// Cria uma fonte apontando para `diretorio` (que deve conter `releases.json`).
    #[must_use]
    pub fn new(diretorio: impl Into<PathBuf>) -> Self {
        Self {
            diretorio: diretorio.into(),
            politica: PoliticaUrl::padrao().com_loopback_http(),
        }
    }
}

impl FonteReleases for FonteDiretorioLocal {
    fn listar_releases(&self) -> Result<Vec<ReleaseBruto>, ErroAtualizacao> {
        let caminho = self.diretorio.join("releases.json");
        let conteudo = fs::read(&caminho)?;
        if let Ok(lista) = serde_json::from_slice::<Vec<ReleaseBruto>>(&conteudo) {
            return Ok(lista);
        }
        let unico: ReleaseBruto = serde_json::from_slice(&conteudo)?;
        Ok(vec![unico])
    }

    fn baixar_arquivo(
        &self,
        url: &str,
        destino: &Path,
        max_bytes: u64,
    ) -> Result<(), ErroAtualizacao> {
        let validada = self.politica.validar(url)?;
        let nome = validada
            .path_segments()
            .and_then(|mut segs| segs.next_back())
            .filter(|s| !s.is_empty() && !s.contains(".."))
            .ok_or_else(|| {
                ErroAtualizacao::UrlInvalida(format!("URL sem nome de arquivo: {url}"))
            })?;
        let origem = self.diretorio.join(nome);
        let meta = fs::metadata(&origem)?;
        if meta.len() > max_bytes {
            return Err(ErroAtualizacao::DownloadFalhou(format!(
                "arquivo {} excede o limite de {} bytes",
                origem.display(),
                max_bytes
            )));
        }
        copiar_arquivo_atomico(&origem, destino, 0o600, 0o700)
    }

    fn politica_url(&self) -> &PoliticaUrl {
        &self.politica
    }
}

fn repositorio_valido(repo: &str) -> bool {
    let Some((dono, nome)) = repo.split_once('/') else {
        return false;
    };
    !dono.is_empty()
        && !nome.is_empty()
        && !nome.contains('/')
        && dono
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-' || b == b'_')
        && nome
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-' || b == b'_')
}

fn executar_curl_bytes(url: &Url, max_bytes: u64) -> Result<Vec<u8>, ErroAtualizacao> {
    let mut cmd = comando_curl_base(url, max_bytes);
    cmd.arg("-H")
        .arg("Accept: application/vnd.github+json")
        .arg("-H")
        .arg("X-GitHub-Api-Version: 2022-11-28")
        .arg(url.as_str());

    let saida = cmd.output().map_err(|e| {
        if e.kind() == std::io::ErrorKind::NotFound {
            ErroAtualizacao::FerramentaAusente("curl")
        } else {
            ErroAtualizacao::Io(e)
        }
    })?;

    if !saida.status.success() {
        let stderr = String::from_utf8_lossy(&saida.stderr).trim().to_owned();
        return Err(ErroAtualizacao::DownloadFalhou(format!(
            "curl falhou ao consultar {url}: {stderr}"
        )));
    }
    Ok(saida.stdout)
}

fn percentual_curl(linha: &str) -> Option<u8> {
    let numero = linha.split_whitespace().last()?.strip_suffix('%')?;
    let valor = numero.split('.').next()?.parse::<u8>().ok()?;
    (valor <= 100).then_some(valor)
}

fn executar_curl_para_arquivo(
    url: &Url,
    destino: &Path,
    max_bytes: u64,
    progresso: &mut dyn FnMut(u8),
) -> Result<(), ErroAtualizacao> {
    use std::io::{BufRead, BufReader};
    let dir = destino.parent().ok_or_else(|| {
        ErroAtualizacao::ConfiguracaoInvalida(format!(
            "destino sem diretório pai: {}",
            destino.display()
        ))
    })?;
    crate::caminhos::garantir_diretorio(dir, 0o700)?;
    let temp = dir.join(format!(".download.tmp.{}", std::process::id()));
    let _ = fs::remove_file(&temp);

    let mut cmd = comando_curl_base(url, max_bytes);
    cmd.env("LC_ALL", "C")
        .args(["--no-silent", "--progress-bar", "-o"])
        .arg(&temp)
        .arg(url.as_str())
        .stderr(std::process::Stdio::piped());

    let mut filho = cmd.spawn().map_err(|e| {
        let _ = fs::remove_file(&temp);
        if e.kind() == std::io::ErrorKind::NotFound {
            ErroAtualizacao::FerramentaAusente("curl")
        } else {
            ErroAtualizacao::Io(e)
        }
    })?;

    let mut stderr = String::new();
    let mut ultimo = None;
    if let Some(canal) = filho.stderr.take() {
        for parte in BufReader::new(canal).split(b'\r').map_while(Result::ok) {
            let texto = String::from_utf8_lossy(&parte);
            for linha in texto.lines() {
                if let Some(p) = percentual_curl(linha) {
                    if ultimo != Some(p) {
                        progresso(p);
                        ultimo = Some(p);
                    }
                } else if linha.contains("curl:") {
                    stderr.push_str(linha);
                }
            }
        }
    }
    if !filho.wait()?.success() {
        let _ = fs::remove_file(&temp);
        return Err(ErroAtualizacao::DownloadFalhou(format!(
            "curl falhou ao baixar {url}: {stderr}"
        )));
    }

    fs::set_permissions(&temp, std::os::unix::fs::PermissionsExt::from_mode(0o600))?;
    fs::File::open(&temp)?.sync_all()?;
    fs::rename(&temp, destino)?;
    crate::caminhos::sincronizar_diretorio(dir)?;
    Ok(())
}

fn comando_curl_base(url: &Url, max_bytes: u64) -> Command {
    let mut cmd = Command::new("curl");
    cmd.args([
        "--fail",
        "--silent",
        "--show-error",
        "--location",
        "--max-redirs",
        "5",
        "--connect-timeout",
        "15",
        "--max-time",
        "180",
        "--max-filesize",
        &max_bytes.to_string(),
        "--user-agent",
        concat!("agi-atualizacao/", env!("CARGO_PKG_VERSION")),
    ]);
    if url.scheme() == "https" {
        cmd.args(["--proto", "=https", "--proto-redir", "=https", "--tlsv1.2"]);
    }
    cmd
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::tipos::AtivoRelease;

    #[test]
    fn interpreta_barra_curl_sem_inventar_progresso() {
        assert_eq!(percentual_curl("####    45.9%"), Some(45));
        assert_eq!(percentual_curl("######## 100.0%"), Some(100));
        assert_eq!(percentual_curl(" -=O=- "), None);
    }

    fn release_ficticio(tag: &str, prerelease: bool, draft: bool) -> ReleaseBruto {
        let nome = format!("agi-{tag}-linux-x86_64.tar.gz");
        ReleaseBruto {
            tag_name: tag.to_owned(),
            name: Some(tag.to_owned()),
            draft,
            prerelease,
            body: None,
            published_at: None,
            assets: vec![
                AtivoRelease {
                    name: nome.clone(),
                    browser_download_url: format!(
                        "https://github.com/IgorGuariroba/agi/releases/download/{tag}/{nome}"
                    ),
                },
                AtivoRelease {
                    name: format!("{nome}.sha256"),
                    browser_download_url: format!(
                        "https://github.com/IgorGuariroba/agi/releases/download/{tag}/{nome}.sha256"
                    ),
                },
            ],
        }
    }

    #[test]
    fn politica_url_exige_https_confiavel_e_bloqueia_http_remoto() {
        let p = PoliticaUrl::padrao();
        assert!(
            p.validar("https://github.com/IgorGuariroba/agi/releases/latest")
                .is_ok()
        );
        assert!(p.validar("https://objects.githubusercontent.com/x").is_ok());
        assert!(matches!(
            p.validar("https://evil.example.com/payload.tar.gz"),
            Err(ErroAtualizacao::HostNaoConfiavel(_))
        ));
        assert!(matches!(
            p.validar("http://github.com/x"),
            Err(ErroAtualizacao::UrlInvalida(_))
        ));
        assert!(matches!(
            p.validar("https://user:pass@github.com/x"),
            Err(ErroAtualizacao::UrlInvalida(_))
        ));

        let local = PoliticaUrl::padrao().com_loopback_http();
        assert!(local.validar("http://127.0.0.1:8080/releases.json").is_ok());
    }

    #[test]
    fn selecao_respeita_canal_estavel_e_alfa_e_ignora_draft() {
        let releases = vec![
            release_ficticio("v0.1.0", false, false),
            release_ficticio("v0.2.0", false, false),
            release_ficticio("v0.3.0-alfa.1", true, false),
            release_ficticio("v9.9.9", false, true),
        ];
        let pol = PoliticaUrl::padrao();

        let estavel = selecionar_release("0.1.0", Canal::Estavel, &releases, &pol).expect("ok");
        match estavel {
            SituacaoAtualizacao::Disponivel { release, .. } => assert_eq!(release.tag, "v0.2.0"),
            outro @ SituacaoAtualizacao::Atualizada { .. } => {
                panic!("esperava Disponivel v0.2.0, veio {outro:?}");
            }
        }

        let alfa = selecionar_release("0.2.0", Canal::Alfa, &releases, &pol).expect("ok");
        match alfa {
            SituacaoAtualizacao::Disponivel { release, .. } => {
                assert_eq!(release.tag, "v0.3.0-alfa.1");
            }
            outro @ SituacaoAtualizacao::Atualizada { .. } => {
                panic!("esperava Disponivel v0.3.0-alfa.1, veio {outro:?}");
            }
        }

        let ja = selecionar_release("0.2.0", Canal::Estavel, &releases, &pol).expect("ok");
        assert!(matches!(ja, SituacaoAtualizacao::Atualizada { .. }));
    }
}
