//! Login de um Agente pelo próprio executável (`claude auth login`), sem travar a tela.
//!
//! O processo imprime o link de login e espera o retorno do navegador. A tela abre o link
//! com `xdg-open`; quando o processo termina com sucesso, o Agente está pronto.
use std::io::{BufRead as _, BufReader, Write as _};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::{Arc, Mutex};

use eframe::egui;

/// Caminho do executável: na `pasta` dada (testes), ou pelo `PATH`.
pub(super) fn executavel(pasta: Option<&Path>, nome: &str) -> PathBuf {
    pasta.map_or_else(|| PathBuf::from(nome), |d| d.join(nome))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Fase {
    /// O processo ainda não imprimiu o link.
    Preparando,
    /// Link pronto, ainda não aberto: a tela abre quando o usuário pedir.
    Link {
        url: String,
    },
    /// Link pronto; `aberto` diz se o navegador abriu.
    Aguardando {
        url: String,
        aberto: bool,
    },
    Pronto,
    Falhou,
}

#[derive(Debug)]
pub(super) struct Login {
    fase: Arc<Mutex<Fase>>,
    filho: Arc<Mutex<Option<Child>>>,
    /// Entrada do processo: o código colado no passo 3 (`agy login --no-browser`).
    entrada: Arc<Mutex<Option<ChildStdin>>>,
    pasta: Option<PathBuf>,
}

impl Login {
    /// Roda `executavel argumentos…` e acompanha a saída numa thread. Com `abrir`, abre o
    /// link no navegador assim que ele aparece; sem, espera em [`Fase::Link`].
    /// `pasta` substitui o `PATH` na busca do `xdg-open` (testes).
    pub(super) fn iniciar(
        ctx: &egui::Context,
        executavel: PathBuf,
        argumentos: Vec<String>,
        pasta: Option<PathBuf>,
        abrir_ao_receber: bool,
    ) -> Self {
        let fase = Arc::new(Mutex::new(Fase::Preparando));
        let filho = Arc::new(Mutex::new(None));
        let entrada = Arc::new(Mutex::new(None));
        let (ctx, fase_t, filho_t) = (ctx.clone(), Arc::clone(&fase), Arc::clone(&filho));
        let entrada_t = Arc::clone(&entrada);
        let pasta_t = pasta.clone();
        std::thread::spawn(move || {
            let definir = |nova: Fase| {
                if let Ok(mut f) = fase_t.lock() {
                    *f = nova;
                }
                ctx.request_repaint();
            };
            let processo = Command::new(&executavel)
                .args(&argumentos)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                // Sem tela gráfica o Agente não abre o navegador por conta própria: quem abre é a tela.
                .env_remove("DISPLAY")
                .env_remove("WAYLAND_DISPLAY")
                .spawn();
            let Ok(mut processo) = processo else {
                definir(Fase::Falhou);
                return;
            };
            let saida = processo.stdout.take();
            if let Ok(mut e) = entrada_t.lock() {
                *e = processo.stdin.take();
            }
            if let Ok(mut f) = filho_t.lock() {
                *f = Some(processo);
            }
            if let Some(saida) = saida {
                for linha in BufReader::new(saida).lines().map_while(Result::ok) {
                    if let Some(url) = link(&linha) {
                        if abrir_ao_receber {
                            let aberto = abrir(pasta_t.as_deref(), &url);
                            definir(Fase::Aguardando { url, aberto });
                        } else {
                            definir(Fase::Link { url });
                        }
                    }
                }
            }
            let sucesso = filho_t
                .lock()
                .ok()
                .and_then(|mut f| f.as_mut().and_then(|p| p.wait().ok()))
                .is_some_and(|s| s.success());
            definir(if sucesso { Fase::Pronto } else { Fase::Falhou });
        });
        Self {
            fase,
            filho,
            entrada,
            pasta,
        }
    }

    /// Envia `codigo` ao processo, como se colado no terminal e seguido de Enter.
    pub(super) fn enviar(&self, codigo: &str) -> bool {
        let Ok(mut e) = self.entrada.lock() else {
            return false;
        };
        e.as_mut()
            .is_some_and(|e| writeln!(e, "{codigo}").and_then(|()| e.flush()).is_ok())
    }

    pub(super) fn fase(&self) -> Fase {
        self.fase.lock().map_or(Fase::Falhou, |f| f.clone())
    }

    /// Abre o link (de novo) no navegador. Devolve `false` se não abriu.
    pub(super) fn abrir_de_novo(&self) -> bool {
        let (Fase::Aguardando { url, .. } | Fase::Link { url }) = self.fase() else {
            return false;
        };
        let aberto = abrir(self.pasta.as_deref(), &url);
        if let Ok(mut f) = self.fase.lock() {
            *f = Fase::Aguardando { url, aberto };
        }
        aberto
    }
}

impl Drop for Login {
    /// Cancelar o fluxo encerra o processo de login.
    fn drop(&mut self) {
        if let Ok(mut f) = self.filho.lock()
            && let Some(processo) = f.as_mut()
        {
            let _ = processo.kill();
        }
    }
}

/// O primeiro link `https://` da linha.
fn link(linha: &str) -> Option<String> {
    let inicio = linha.find("https://")?;
    let url: String = linha[inicio..]
        .chars()
        .take_while(|c| !c.is_whitespace() && *c != '\u{1b}' && *c != '\u{7}')
        .collect();
    Some(url)
}

fn abrir(pasta: Option<&Path>, url: &str) -> bool {
    Command::new(executavel(pasta, "xdg-open"))
        .arg(url)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

/// Passo 1 do cartão: confere se o Agente está instalado e, se não, roda o instalador oficial.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum EstadoInstalacao {
    /// Lendo a versão ou rodando o instalador.
    Instalando,
    /// Instalado, com a versão lida do executável.
    Instalado(String),
    /// O instalador falhou ou o executável continua ausente.
    Falhou,
}

#[derive(Debug)]
pub(super) struct Instalacao {
    estado: Arc<Mutex<EstadoInstalacao>>,
}

impl Instalacao {
    /// Lê `executavel --version`; se falhar, roda `sh -c instalador` e lê de novo. `pasta`
    /// vem antes do `PATH` do instalador (testes).
    pub(super) fn iniciar(
        ctx: &egui::Context,
        executavel: PathBuf,
        instalador: &'static str,
        pasta: Option<PathBuf>,
    ) -> Self {
        let estado = Arc::new(Mutex::new(EstadoInstalacao::Instalando));
        let (ctx, estado_t) = (ctx.clone(), Arc::clone(&estado));
        std::thread::spawn(move || {
            let mut versao = versao(&executavel);
            if versao.is_none() {
                let mut comando = Command::new("sh");
                comando
                    .args(["-c", instalador])
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null());
                if let Some(pasta) = &pasta {
                    let path = std::env::var_os("PATH").unwrap_or_default();
                    let mut caminhos = vec![pasta.clone()];
                    caminhos.extend(std::env::split_paths(&path));
                    if let Ok(junto) = std::env::join_paths(caminhos) {
                        comando.env("PATH", junto);
                    }
                }
                if comando.status().is_ok_and(|s| s.success()) {
                    versao = self::versao(&executavel);
                }
            }
            if let Ok(mut e) = estado_t.lock() {
                *e = versao.map_or(EstadoInstalacao::Falhou, EstadoInstalacao::Instalado);
            }
            ctx.request_repaint();
        });
        Self { estado }
    }

    pub(super) fn estado(&self) -> EstadoInstalacao {
        self.estado
            .lock()
            .map_or(EstadoInstalacao::Falhou, |e| e.clone())
    }
}

/// Versão do Agente (`<executável> --version`): a primeira palavra que começa com dígito,
/// como "2.1.346 (Claude Code)" e "codex-cli 0.177.4".
pub(super) fn versao(executavel: &Path) -> Option<String> {
    Command::new(executavel)
        .arg("--version")
        .stdin(Stdio::null())
        .output()
        .ok()
        .filter(|saida| saida.status.success())
        .and_then(|saida| {
            String::from_utf8_lossy(&saida.stdout)
                .split_whitespace()
                .find(|p| p.starts_with(|c: char| c.is_ascii_digit()))
                .map(str::to_owned)
        })
}

/// `true` se o Agente já entrou na conta (`claude auth status`, `codex login status`: código 0).
pub(super) fn conectado(executavel: &Path, argumentos: &[&str]) -> bool {
    !argumentos.is_empty()
        && Command::new(executavel)
            .args(argumentos)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|s| s.success())
}

/// Terminal embutido do login: um shell real com o comando de login já digitado. Ele só roda
/// com Enter, como na régua (revisão obrigatória).
pub(super) struct TerminalLogin {
    comando: String,
    tela: Arc<Mutex<vt100::Parser>>,
    entrada: Arc<Mutex<Box<dyn std::io::Write + Send>>>,
    processo: Box<dyn portable_pty::Child + Send + Sync>,
}

impl std::fmt::Debug for TerminalLogin {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TerminalLogin").finish_non_exhaustive()
    }
}

/// Linhas e colunas do terminal de login.
pub(super) const LINHAS: u16 = 14;
pub(super) const COLUNAS: u16 = 80;

impl TerminalLogin {
    /// Abre o shell em `pasta_de_trabalho` e digita `comando` sem Enter. Com `pasta` (testes), o
    /// shell é o `/bin/sh` e a `pasta` vem antes no `PATH`.
    pub(super) fn iniciar(
        ctx: &egui::Context,
        comando: &str,
        pasta: Option<&Path>,
    ) -> Result<Self, String> {
        use portable_pty::{CommandBuilder, NativePtySystem, PtySize, PtySystem as _};
        let linhas = std::num::NonZeroU16::new(LINHAS).ok_or("terminal sem linhas")?;
        let colunas = std::num::NonZeroU16::new(COLUNAS).ok_or("terminal sem colunas")?;
        let pty = NativePtySystem::default()
            .openpty(PtySize {
                rows: linhas.get(),
                cols: colunas.get(),
                ..PtySize::default()
            })
            .map_err(|e| e.to_string())?;
        let shell = match pasta {
            Some(_) => "/bin/sh".into(),
            None => std::env::var_os("SHELL").unwrap_or_else(|| "/bin/sh".into()),
        };
        let mut cmd = CommandBuilder::new(shell);
        if let Ok(atual) = std::env::current_dir() {
            cmd.cwd(atual);
        }
        cmd.env("TERM", "xterm-256color");
        if let Some(pasta) = pasta {
            let caminho = std::env::var_os("PATH").unwrap_or_default();
            let mut novo = pasta.as_os_str().to_owned();
            novo.push(":");
            novo.push(caminho);
            cmd.env("PATH", novo);
        }
        let mut leitor = pty.master.try_clone_reader().map_err(|e| e.to_string())?;
        let entrada = Arc::new(Mutex::new(
            pty.master.take_writer().map_err(|e| e.to_string())?,
        ));
        let processo = pty.slave.spawn_command(cmd).map_err(|e| e.to_string())?;
        let tela = Arc::new(Mutex::new(vt100::Parser::new(linhas, colunas, 0)));
        let (parser, ctx) = (Arc::clone(&tela), ctx.clone());
        let (digitar, mut pendente) = (Arc::clone(&entrada), Some(comando.to_owned()));
        std::thread::spawn(move || {
            let mut buf = [0; 8192];
            while let Ok(n) = std::io::Read::read(&mut leitor, &mut buf) {
                if n == 0 {
                    break;
                }
                if let Ok(mut p) = parser.lock() {
                    p.process(&buf[..n]);
                }
                // O comando entra depois do prompt: antes, o eco do terminal o duplicaria.
                if let Some(texto) = pendente.take()
                    && let Ok(mut e) = digitar.lock()
                {
                    let _ = e.write_all(texto.as_bytes());
                    let _ = e.flush();
                }
                ctx.request_repaint();
            }
        });
        Ok(Self {
            comando: comando.to_owned(),
            tela,
            entrada,
            processo,
        })
    }

    /// Comando de login digitado ao abrir.
    pub(super) fn comando(&self) -> &str {
        &self.comando
    }

    /// Texto da tela, linha a linha.
    pub(super) fn conteudo(&self) -> String {
        self.tela
            .lock()
            .map_or_else(|_| String::new(), |p| p.screen().contents())
    }

    /// Envia bytes ao shell, como se digitados.
    pub(super) fn digitar(&mut self, dados: &[u8]) {
        if let Ok(mut e) = self.entrada.lock() {
            let _ = e.write_all(dados);
            let _ = e.flush();
        }
    }

    /// Linha e coluna do cursor, se visível.
    pub(super) fn cursor(&self) -> Option<(u16, u16)> {
        let p = self.tela.lock().ok()?;
        let tela = p.screen();
        (!tela.hide_cursor()).then(|| tela.cursor_position())
    }
}

impl Drop for TerminalLogin {
    fn drop(&mut self) {
        let _ = self.processo.kill();
        let _ = self.processo.wait();
    }
}

#[cfg(test)]
mod testes {
    use super::link;

    #[test]
    fn acha_o_link_na_linha_do_agente() {
        assert_eq!(
            link("https://claude.ai/oauth/authorize?z-abc").as_deref(),
            Some("https://claude.ai/oauth/authorize?z-abc")
        );
        assert_eq!(
            link("visite: https://x.y/a b").as_deref(),
            Some("https://x.y/a")
        );
        assert_eq!(link("Paste code here if prompted >"), None);
    }
}
