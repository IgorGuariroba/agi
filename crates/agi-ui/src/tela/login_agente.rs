//! Login de um Agente pelo próprio executável (`claude auth login`), sem travar a tela.
//!
//! O processo imprime o link de login e espera o retorno do navegador. A tela abre o link
//! com `xdg-open`; quando o processo termina com sucesso, o Agente está pronto.
use std::io::{BufRead as _, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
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
    pasta: Option<PathBuf>,
}

impl Login {
    /// Roda `executavel argumentos…` e acompanha a saída numa thread.
    /// `pasta` substitui o `PATH` na busca do `xdg-open` (testes).
    pub(super) fn iniciar(
        ctx: &egui::Context,
        executavel: PathBuf,
        argumentos: Vec<String>,
        pasta: Option<PathBuf>,
    ) -> Self {
        let fase = Arc::new(Mutex::new(Fase::Preparando));
        let filho = Arc::new(Mutex::new(None));
        let (ctx, fase_t, filho_t) = (ctx.clone(), Arc::clone(&fase), Arc::clone(&filho));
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
            if let Ok(mut f) = filho_t.lock() {
                *f = Some(processo);
            }
            if let Some(saida) = saida {
                for linha in BufReader::new(saida).lines().map_while(Result::ok) {
                    if let Some(url) = link(&linha) {
                        let aberto = abrir(pasta_t.as_deref(), &url);
                        definir(Fase::Aguardando { url, aberto });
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
        Self { fase, filho, pasta }
    }

    pub(super) fn fase(&self) -> Fase {
        self.fase.lock().map_or(Fase::Falhou, |f| f.clone())
    }

    /// Abre o link de novo no navegador. Devolve `false` se não abriu.
    pub(super) fn abrir_de_novo(&self) -> bool {
        let Fase::Aguardando { url, .. } = self.fase() else {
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
