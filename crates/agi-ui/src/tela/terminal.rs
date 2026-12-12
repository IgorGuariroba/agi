use eframe::egui::{self, Color32, Event, Key};
use portable_pty::{CommandBuilder, MasterPty, PtySize, native_pty_system};
use std::{
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::mpsc::{self, Receiver, Sender},
};

#[derive(Debug, Default)]
pub(super) struct Terminal {
    pasta: PathBuf,
    sessao: Option<Result<Sessao, String>>,
}

struct Sessao {
    mestre: Box<dyn MasterPty + Send>,
    filho: Box<dyn portable_pty::Child + Send + Sync>,
    entrada: Sender<String>,
    saida: Receiver<Vec<u8>>,
    parser: vt100::Parser,
}

impl std::fmt::Debug for Sessao {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Sessao")
            .field("filho", &self.filho)
            .finish_non_exhaustive()
    }
}

impl Drop for Sessao {
    fn drop(&mut self) {
        let _ = self.filho.kill();
        let _ = self.filho.wait();
    }
}

impl Sessao {
    fn abrir(
        pasta: &Path,
        tamanho: PtySize,
        ctx: egui::Context,
    ) -> Result<Self, Box<dyn std::error::Error>> {
        let par = native_pty_system().openpty(tamanho)?;
        let mut leitor = par.master.try_clone_reader()?;
        let mut escritor = par.master.take_writer()?;
        let mut comando =
            CommandBuilder::new(std::env::var_os("SHELL").unwrap_or_else(|| "/bin/sh".into()));
        comando.cwd(pasta);
        comando.env("TERM", "xterm-256color");
        let filho = par.slave.spawn_command(comando)?;
        let (tx, saida) = mpsc::sync_channel(64);
        std::thread::spawn(move || {
            let mut buf = [0; 8192];
            while let Ok(n) = leitor.read(&mut buf) {
                if n == 0 || tx.send(buf[..n].to_vec()).is_err() {
                    break;
                }
                ctx.request_repaint();
            }
            drop(tx);
            ctx.request_repaint();
        });
        let (entrada, rx) = mpsc::channel::<String>();
        std::thread::spawn(move || {
            for texto in rx {
                if escritor.write_all(texto.as_bytes()).is_err() {
                    break;
                }
            }
        });
        Ok(Self {
            mestre: par.master,
            filho,
            entrada,
            saida,
            parser: vt100::Parser::new(tamanho.rows, tamanho.cols, 5000),
        })
    }

    fn atualizar(&mut self, ctx: &egui::Context) -> bool {
        for _ in 0..64 {
            match self.saida.try_recv() {
                Ok(bytes) => self.parser.process(&bytes),
                Err(mpsc::TryRecvError::Empty) => return true,
                Err(mpsc::TryRecvError::Disconnected) => return false,
            }
        }
        ctx.request_repaint();
        true
    }
}

impl Terminal {
    pub(super) fn mostrar(&mut self, ui: &mut egui::Ui, pasta: &Path) {
        let fonte = egui::FontId::monospace(14.);
        let celula = ui.fonts_mut(|f| egui::vec2(f.glyph_width(&fonte, 'M'), f.row_height(&fonte)));
        let area = ui.available_size();
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let tamanho = PtySize {
            rows: (area.y / celula.y).clamp(2., 500.) as u16,
            cols: (area.x / celula.x).clamp(2., 1000.) as u16,
            ..Default::default()
        };
        if self.pasta != pasta {
            pasta.clone_into(&mut self.pasta);
            self.sessao = None;
        }
        let nova = self.sessao.is_none();
        let resultado = self.sessao.get_or_insert_with(|| {
            Sessao::abrir(pasta, tamanho, ui.ctx().clone()).map_err(|e| e.to_string())
        });
        if let Ok(s) = resultado
            && !s.atualizar(ui.ctx())
        {
            *resultado = Err("Sessão encerrada".into());
        }
        let sessao = match resultado {
            Ok(s) => s,
            Err(erro) => {
                ui.label(erro.as_str());
                if ui.button("Reabrir terminal").clicked() {
                    self.sessao = None;
                }
                return;
            }
        };
        if sessao.parser.screen().size() != (tamanho.rows, tamanho.cols)
            && sessao.mestre.resize(tamanho).is_ok()
        {
            sessao
                .parser
                .screen_mut()
                .set_size(tamanho.rows, tamanho.cols);
        }
        let (rect, resposta) = ui.allocate_exact_size(area, egui::Sense::click());
        if nova || resposta.clicked() {
            resposta.request_focus();
        }
        if resposta.hovered() {
            let delta = ui.input(|i| i.raw_scroll_delta.y);
            if delta != 0. {
                let tela = sessao.parser.screen_mut();
                tela.set_scrollback(tela.scrollback().saturating_add_signed(if delta > 0. {
                    3
                } else {
                    -3
                }));
            }
        }
        if resposta.has_focus() {
            ui.memory_mut(|m| {
                m.set_focus_lock_filter(
                    resposta.id,
                    egui::EventFilter {
                        tab: true,
                        horizontal_arrows: true,
                        vertical_arrows: true,
                        escape: true,
                    },
                );
            });
            let mut texto = String::new();
            ui.input_mut(|i| {
                i.events.retain(|evento| {
                    if let Some(s) = entrada(evento, sessao.parser.screen()) {
                        texto.push_str(&s);
                        false
                    } else {
                        true
                    }
                });
            });
            if !texto.is_empty() {
                sessao.parser.screen_mut().set_scrollback(0);
                let _ = sessao.entrada.send(texto);
            }
        }
        desenhar(
            &ui.painter_at(rect),
            rect,
            sessao.parser.screen(),
            resposta.has_focus(),
            &fonte,
            celula,
        );
    }
}

fn desenhar(
    pintor: &egui::Painter,
    rect: egui::Rect,
    tela: &vt100::Screen,
    foco: bool,
    fonte: &egui::FontId,
    celula: egui::Vec2,
) {
    pintor.rect_filled(rect, 0., FUNDO);

    let (linhas, colunas) = tela.size();
    for y in 0..linhas {
        for x in 0..colunas {
            let Some(c) = tela.cell(y, x) else { continue };
            let pos = rect.min + egui::vec2(f32::from(x) * celula.x, f32::from(y) * celula.y);
            let mut fg = cor(c.fgcolor(), Color32::LIGHT_GRAY);
            let mut bg = cor(c.bgcolor(), FUNDO);
            let cursor = foco
                && !tela.hide_cursor()
                && tela.scrollback() == 0
                && tela.cursor_position() == (y, x);
            if c.inverse() ^ cursor {
                std::mem::swap(&mut fg, &mut bg);
            }
            if bg != FUNDO {
                pintor.rect_filled(egui::Rect::from_min_size(pos, celula), 0., bg);
            }
            if c.has_contents() && c.contents() != " " {
                pintor.text(pos, egui::Align2::LEFT_TOP, c.contents(), fonte.clone(), fg);
            }
        }
    }
}

fn entrada(evento: &Event, tela: &vt100::Screen) -> Option<String> {
    let Event::Key {
        key,
        modifiers,
        pressed: true,
        ..
    } = evento
    else {
        return match evento {
            Event::Text(s) => Some(s.clone()),
            Event::Paste(s) if tela.bracketed_paste() => Some(format!("\x1b[200~{s}\x1b[201~")),
            Event::Paste(s) => Some(s.replace('\n', "\r")),
            Event::Copy => Some("\x03".into()),
            Event::Cut => Some("\x18".into()),
            _ => None,
        };
    };
    if modifiers.ctrl && (Key::A..=Key::Z).contains(key) {
        return Some(char::from(*key as u8 - Key::A as u8 + 1).to_string());
    }
    let seq = match key {
        Key::Enter => "\r",
        Key::Backspace => "\x7f",
        Key::Escape => "\x1b",
        Key::Tab if modifiers.shift => "\x1b[Z",
        Key::Tab => "\t",
        Key::Delete => "\x1b[3~",
        Key::Home => "\x1b[H",
        Key::End => "\x1b[F",
        Key::PageUp => "\x1b[5~",
        Key::PageDown => "\x1b[6~",
        Key::ArrowUp => "\x1b[A",
        Key::ArrowDown => "\x1b[B",
        Key::ArrowRight => "\x1b[C",
        Key::ArrowLeft => "\x1b[D",
        _ => return None,
    };
    Some(
        if tela.application_cursor() && seq.ends_with(['A', 'B', 'C', 'D', 'H', 'F']) {
            seq.replace('[', "O")
        } else {
            seq.into()
        },
    )
}

const FUNDO: Color32 = Color32::from_rgb(18, 20, 24);
fn cor(color: vt100::Color, padrao: Color32) -> Color32 {
    const ANSI: [u32; 16] = [
        0x0020_2020,
        0x00cd_4949,
        0x0065_bc65,
        0x00d7_b85a,
        0x0057_88de,
        0x00b9_79c9,
        0x0049_baba,
        0x00cc_cccc,
        0x0088_8888,
        0x00ff_6666,
        0x0088_ee88,
        0x00ff_dd77,
        0x0088_aaff,
        0x00ff_99ff,
        0x0077_eeee,
        0x00ff_ffff,
    ];
    match color {
        vt100::Color::Default => padrao,
        vt100::Color::Rgb(r, g, b) => Color32::from_rgb(r, g, b),
        vt100::Color::Idx(i @ 0..=15) => {
            let [_, r, g, b] = ANSI[usize::from(i)].to_be_bytes();
            Color32::from_rgb(r, g, b)
        }
        vt100::Color::Idx(i @ 232..=255) => Color32::from_gray(8 + (i - 232) * 10),
        vt100::Color::Idx(i) => {
            let v = i - 16;
            let canal = |n| if n == 0 { 0 } else { 55 + n * 40 };
            Color32::from_rgb(canal(v / 36), canal(v / 6 % 6), canal(v % 6))
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn executa_comando_na_pasta() -> Result<(), Box<dyn std::error::Error>> {
        let pasta = std::env::temp_dir().join(format!("agi-pty-{}", std::process::id()));
        std::fs::create_dir(&pasta)?;
        let mut sessao = Sessao::abrir(&pasta, PtySize::default(), egui::Context::default())?;
        sessao
            .entrada
            .send("test -t 0 && pwd > resultado && echo AGI$((6*7))\r".into())?;
        let limite = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while !sessao.parser.screen().contents().contains("AGI42") {
            let bytes = sessao
                .saida
                .recv_timeout(limite.saturating_duration_since(std::time::Instant::now()))?;
            sessao.parser.process(&bytes);
        }
        let resultado = std::fs::read_to_string(pasta.join("resultado"))?;
        assert_eq!(Path::new(resultado.trim()), pasta.canonicalize()?);
        drop(sessao);
        std::fs::remove_dir_all(pasta)?;
        Ok(())
    }

    #[test]
    fn entrada_traduz_teclas_colagem_e_cursor_de_aplicacao() {
        let mut parser = vt100::Parser::new(24, 80, 0);
        let tela = parser.screen();
        assert_eq!(
            entrada(&Event::Text("oi".into()), tela).as_deref(),
            Some("oi")
        );
        assert_eq!(
            entrada(&Event::Paste("a\nb".into()), tela).as_deref(),
            Some("a\rb")
        );
        assert_eq!(entrada(&Event::Copy, tela).as_deref(), Some("\x03"));
        assert_eq!(entrada(&Event::Cut, tela).as_deref(), Some("\x18"));
        assert_eq!(entrada(&Event::PointerGone, tela), None);

        let evento_chave = |key, modifiers| Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        };
        assert_eq!(
            entrada(&evento_chave(Key::C, egui::Modifiers::CTRL), tela).as_deref(),
            Some("\x03")
        );
        for (k, mods, esperado) in [
            (Key::Enter, egui::Modifiers::NONE, "\r"),
            (Key::Backspace, egui::Modifiers::NONE, "\x7f"),
            (Key::Escape, egui::Modifiers::NONE, "\x1b"),
            (Key::Tab, egui::Modifiers::SHIFT, "\x1b[Z"),
            (Key::Tab, egui::Modifiers::NONE, "\t"),
            (Key::Delete, egui::Modifiers::NONE, "\x1b[3~"),
            (Key::Home, egui::Modifiers::NONE, "\x1b[H"),
            (Key::End, egui::Modifiers::NONE, "\x1b[F"),
            (Key::PageUp, egui::Modifiers::NONE, "\x1b[5~"),
            (Key::PageDown, egui::Modifiers::NONE, "\x1b[6~"),
            (Key::ArrowUp, egui::Modifiers::NONE, "\x1b[A"),
            (Key::ArrowDown, egui::Modifiers::NONE, "\x1b[B"),
            (Key::ArrowRight, egui::Modifiers::NONE, "\x1b[C"),
            (Key::ArrowLeft, egui::Modifiers::NONE, "\x1b[D"),
        ] {
            assert_eq!(
                entrada(&evento_chave(k, mods), tela).as_deref(),
                Some(esperado)
            );
        }
        assert_eq!(
            entrada(&evento_chave(Key::F1, egui::Modifiers::NONE), tela),
            None
        );

        // Ativa application cursor (DECCKM) e bracketed paste.
        parser.process(b"\x1b[?1h\x1b[?2004h");
        let tela = parser.screen();
        assert_eq!(
            entrada(&Event::Paste("x".into()), tela).as_deref(),
            Some("\x1b[200~x\x1b[201~")
        );
        assert_eq!(
            entrada(&evento_chave(Key::ArrowUp, egui::Modifiers::NONE), tela).as_deref(),
            Some("\x1bOA")
        );
    }

    #[test]
    fn cor_converte_ansi_rgb_cubo_e_escala_de_cinza() {
        assert_eq!(cor(vt100::Color::Default, FUNDO), FUNDO);
        assert_eq!(
            cor(vt100::Color::Rgb(1, 2, 3), FUNDO),
            Color32::from_rgb(1, 2, 3)
        );
        assert_eq!(
            cor(vt100::Color::Idx(0), FUNDO),
            Color32::from_rgb(32, 32, 32)
        );
        assert_eq!(
            cor(vt100::Color::Idx(15), FUNDO),
            Color32::from_rgb(255, 255, 255)
        );
        assert_eq!(
            cor(vt100::Color::Idx(16), FUNDO),
            Color32::from_rgb(0, 0, 0)
        );
        assert_eq!(
            cor(vt100::Color::Idx(196), FUNDO),
            Color32::from_rgb(255, 0, 0)
        );
        assert_eq!(cor(vt100::Color::Idx(232), FUNDO), Color32::from_gray(8));
        assert_eq!(cor(vt100::Color::Idx(255), FUNDO), Color32::from_gray(238));
    }
}
