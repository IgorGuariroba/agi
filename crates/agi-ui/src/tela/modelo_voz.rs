//! Modelo local de voz (Piper): instalação sob demanda em `~/.local/share/agi/voz`.
//!
//! Instala o que `voz.py` espera: o venv com `piper-tts` (via `uv`) e o modelo `pt_BR-faber-medium`
//! (`.onnx` e `.onnx.json`, via `curl`). O trabalho roda numa thread; a tela só consulta o canal.

use super::egui;
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::Duration;

const BASE: &str =
    "https://huggingface.co/rhasspy/piper-voices/resolve/main/pt/pt_BR/faber/medium/";
const MODELO: &str = "pt_BR-faber-medium.onnx";
/// Tamanho exibido ao lado do botão "Baixar" (modelo de 61 MB e o venv com `piper-tts`).
pub(super) const TAMANHO: &str = "≈ 100 MB";

/// Pasta do modelo: `$AGI_VOZ_DIR` ou `~/.local/share/agi/voz` (a mesma que `voz.py` lê).
pub(super) fn pasta_padrao() -> PathBuf {
    if let Some(p) = std::env::var_os("AGI_VOZ_DIR").filter(|p| !p.is_empty()) {
        return p.into();
    }
    std::env::var_os("HOME")
        .map_or_else(PathBuf::new, PathBuf::from)
        .join(".local/share/agi/voz")
}

#[derive(Debug)]
enum Fase {
    Parado,
    Baixando(Receiver<Result<(), String>>),
    Falhou(String),
}

#[derive(Debug)]
pub(super) struct Modelo {
    pasta: PathBuf,
    /// Pasta dos executáveis `uv` e `curl` no lugar do `PATH` (testes).
    executaveis: Option<PathBuf>,
    fase: Fase,
}

impl Default for Modelo {
    fn default() -> Self {
        Self {
            pasta: pasta_padrao(),
            executaveis: None,
            fase: Fase::Parado,
        }
    }
}

impl Modelo {
    pub fn usar(&mut self, pasta: PathBuf, executaveis: Option<PathBuf>) {
        self.pasta = pasta;
        self.executaveis = executaveis;
    }

    pub fn pasta(&self) -> &Path {
        &self.pasta
    }

    pub fn instalado(&self) -> bool {
        instalado(&self.pasta)
    }

    pub fn baixando(&self) -> bool {
        matches!(self.fase, Fase::Baixando(_))
    }

    pub fn erro(&self) -> Option<&str> {
        match &self.fase {
            Fase::Falhou(e) => Some(e),
            _ => None,
        }
    }

    pub fn baixar(&mut self, ctx: &egui::Context) {
        if self.baixando() {
            return;
        }
        let (tx, rx) = mpsc::channel();
        let (pasta, exec, ctx) = (self.pasta.clone(), self.executaveis.clone(), ctx.clone());
        std::thread::spawn(move || {
            let _ = tx.send(instalar(&pasta, exec.as_deref()));
            ctx.request_repaint();
        });
        self.fase = Fase::Baixando(rx);
    }

    /// Recolhe o resultado da thread; chame uma vez por quadro enquanto a página estiver aberta.
    pub fn acompanhar(&mut self, ctx: &egui::Context) {
        let Fase::Baixando(rx) = &self.fase else {
            return;
        };
        match rx.try_recv() {
            Ok(Ok(())) => self.fase = Fase::Parado,
            Ok(Err(e)) => self.fase = Fase::Falhou(e),
            Err(TryRecvError::Empty) => ctx.request_repaint_after(Duration::from_millis(200)),
            Err(TryRecvError::Disconnected) => {
                self.fase = Fase::Falhou("A instalação foi interrompida.".into());
            }
        }
    }
}

pub(super) fn instalado(pasta: &Path) -> bool {
    pasta.join("venv/bin/piper").is_file()
        && pasta.join(MODELO).is_file()
        && pasta.join(format!("{MODELO}.json")).is_file()
}

fn instalar(pasta: &Path, executaveis: Option<&Path>) -> Result<(), String> {
    let programa = |nome: &str| executaveis.map_or_else(|| nome.into(), |d| d.join(nome));
    std::fs::create_dir_all(pasta)
        .map_err(|e| format!("Não foi possível criar {}: {e}", pasta.display()))?;
    let venv = pasta.join("venv");
    let uv = programa("uv");
    if !venv.join("bin/python").is_file() {
        executar(Command::new(&uv).arg("venv").arg(&venv), "uv")?;
    }
    if !venv.join("bin/piper").is_file() {
        executar(
            Command::new(&uv)
                .args(["pip", "install", "--python"])
                .arg(venv.join("bin/python"))
                .arg("piper-tts"),
            "uv",
        )?;
    }
    for nome in [MODELO.to_owned(), format!("{MODELO}.json")] {
        let destino = pasta.join(&nome);
        if destino.is_file() {
            continue;
        }
        let parcial = pasta.join(format!("{nome}.part"));
        executar(
            Command::new(programa("curl"))
                .args(["-fsSL", "--retry", "2", "-o"])
                .arg(&parcial)
                .arg(format!("{BASE}{nome}")),
            "curl",
        )?;
        std::fs::rename(&parcial, &destino)
            .map_err(|e| format!("Não foi possível salvar {nome}: {e}"))?;
    }
    Ok(())
}

fn executar(comando: &mut Command, nome: &str) -> Result<(), String> {
    let saida = comando
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .output()
        .map_err(|e| match e.kind() {
            io::ErrorKind::NotFound => {
                format!("O programa {nome} não foi encontrado. Instale-o e tente de novo.")
            }
            _ => format!("Não foi possível executar {nome}: {e}"),
        })?;
    if saida.status.success() {
        return Ok(());
    }
    let erro = String::from_utf8_lossy(&saida.stderr);
    let ultima = erro
        .lines()
        .rev()
        .find(|l| !l.trim().is_empty())
        .unwrap_or("sem detalhes");
    Err(format!("A instalação falhou em {nome}: {}", ultima.trim()))
}
