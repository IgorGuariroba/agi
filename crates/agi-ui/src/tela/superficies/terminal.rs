use eframe::egui::{self, Ui};
use portable_pty::{CommandBuilder, NativePtySystem, PtySize, PtySystem};
use std::{
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

#[derive(Default, Debug)]
pub(in crate::tela) struct Terminal {
    sessao: Option<Sessao>,
    foco: Option<egui::Id>,
    entrada: String,
    erro: Option<String>,
}
struct Sessao {
    pasta: PathBuf,
    tela: Arc<Mutex<vt100::Parser>>,
    entrada: Box<dyn Write + Send>,
    processo: Box<dyn portable_pty::Child + Send + Sync>,
}
impl std::fmt::Debug for Sessao {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Sessao")
            .field("pasta", &self.pasta)
            .finish_non_exhaustive()
    }
}
impl Drop for Sessao {
    fn drop(&mut self) {
        let _ = self.processo.kill();
        let _ = self.processo.wait();
    }
}
impl Sessao {
    fn iniciar(
        ctx: &egui::Context,
        pasta: &Path,
        shell: std::ffi::OsString,
    ) -> Result<Self, String> {
        let linhas = std::num::NonZeroU16::new(32).ok_or("terminal sem linhas")?;
        let colunas = std::num::NonZeroU16::new(90).ok_or("terminal sem colunas")?;
        let pty = NativePtySystem::default()
            .openpty(PtySize {
                rows: linhas.get(),
                cols: colunas.get(),
                ..PtySize::default()
            })
            .map_err(|e| e.to_string())?;
        let mut cmd = CommandBuilder::new(shell);
        cmd.cwd(pasta);
        cmd.env("TERM", "xterm-256color");
        let mut leitor = pty.master.try_clone_reader().map_err(|e| e.to_string())?;
        let entrada = pty.master.take_writer().map_err(|e| e.to_string())?;
        let processo = pty.slave.spawn_command(cmd).map_err(|e| e.to_string())?;
        let tela = Arc::new(Mutex::new(vt100::Parser::new(linhas, colunas, 1000)));
        let parser = Arc::clone(&tela);
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let mut buf = [0; 8192];
            while let Ok(n) = leitor.read(&mut buf) {
                if n == 0 {
                    break;
                }
                if let Ok(mut p) = parser.lock() {
                    p.process(&buf[..n]);
                }
                ctx.request_repaint();
            }
            ctx.request_repaint();
        });
        Ok(Self {
            pasta: pasta.into(),
            tela,
            entrada,
            processo,
        })
    }
}
impl Terminal {
    pub(in crate::tela) fn preencher(&mut self, cmd: String) {
        self.entrada = cmd;
    }
    pub(super) fn tem_foco(&self, ctx: &egui::Context) -> bool {
        self.foco.is_some_and(|id| ctx.memory(|m| m.has_focus(id)))
    }
    pub(super) fn desenhar(&mut self, ui: &mut Ui, pasta: &Path, focar: bool) {
        if self.sessao.is_none() && self.erro.is_none() {
            match Sessao::iniciar(
                ui.ctx(),
                pasta,
                std::env::var_os("SHELL").unwrap_or_else(|| "/bin/sh".into()),
            ) {
                Ok(s) => self.sessao = Some(s),
                Err(e) => self.erro = Some(e),
            }
        }
        if let Some(e) = &self.erro {
            ui.weak(e);
        }
        if (self.erro.is_some()
            || self
                .sessao
                .as_mut()
                .is_some_and(|s| s.processo.try_wait().ok().flatten().is_some()))
            && ui.button("Reiniciar terminal").clicked()
        {
            *self = Self::default();
            return;
        }
        let Some(s) = &mut self.sessao else { return };
        ui.weak(s.pasta.display().to_string());
        if s.pasta != pasta {
            ui.weak("Terminal de outro projeto.");
            if ui.button("Encerrar e abrir neste projeto").clicked() {
                self.sessao = None;
                self.erro = None;
                self.entrada.clear();
            }
            return;
        }
        let texto = s.tela.lock().map_or_default(|p| p.screen().contents());
        egui::ScrollArea::both()
            .stick_to_bottom(true)
            .max_height((ui.available_height() - 82.).max(60.))
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.monospace(texto);
            });
        let campo = ui.add(
            egui::TextEdit::singleline(&mut self.entrada)
                .desired_width(f32::INFINITY)
                .hint_text("Comando"),
        );
        self.foco = Some(campo.id);
        if focar {
            campo.request_focus();
        }
        ui.horizontal(|ui| {
            let dados = if ui.button("Executar").clicked()
                || campo.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter))
            {
                campo.request_focus();
                Some(std::mem::take(&mut self.entrada) + "\r")
            } else if ui.button("Ctrl+C").clicked() {
                Some("\x03".into())
            } else {
                None
            };
            if let Some(dados) = dados
                && let Err(e) = s.entrada.write_all(dados.as_bytes())
            {
                self.erro = Some(e.to_string());
            }
        });
    }
}

#[test]
fn superficies_terminal_executa_na_pasta_do_projeto() -> Result<(), Box<dyn std::error::Error>> {
    let pasta = tempfile::tempdir()?;
    let mut sessao = Sessao::iniciar(&egui::Context::default(), pasta.path(), "/bin/sh".into())?;
    sessao.entrada.write_all(b"pwd; exit\r")?;
    for _ in 0..100 {
        let texto = sessao
            .tela
            .lock()
            .map_err(|_| "parser")?
            .screen()
            .contents();
        if texto.contains(&pasta.path().display().to_string()) {
            return Ok(());
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    Err("Terminal não retornou o caminho esperado".into())
}
