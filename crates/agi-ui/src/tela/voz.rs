//! Leitura em voz alta das respostas e controle de velocidade.

use super::{Icone, ThreadId, egui};
use crate::dispositivo::LeituraVoz;
use std::io::{self, BufRead, Write};
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Mutex};

#[derive(Debug)]
pub(super) struct Leitura {
    pub thread: ThreadId,
    pub numero: u64,
    processo: Child,
    eventos: Receiver<String>,
    erro: Arc<Mutex<String>>,
    leitor_erro: Option<std::thread::JoinHandle<()>>,
    palavra: Option<String>,
    velocidade: u16,
    pausada: bool,
}

pub(super) fn velocidade(ui: &mut egui::Ui, atual: &mut u16, largura: f32) {
    let valores = [(75, "0,75×"), (100, "1×"), (125, "1,25×"), (150, "1,5×")];
    let nome = valores
        .iter()
        .find(|(v, _)| v == atual)
        .map_or("1×", |v| v.1);
    egui::ComboBox::from_id_salt("velocidade_leitura")
        .width(largura)
        .selected_text(nome)
        .show_ui(ui, |ui| {
            for (valor, nome) in valores {
                ui.selectable_value(atual, valor, nome);
            }
        });
}

impl Leitura {
    pub fn iniciar(
        thread: ThreadId,
        numero: u64,
        texto: &str,
        op: &LeituraVoz,
        pasta: &Path,
    ) -> io::Result<Self> {
        let mut processo = Command::new("python3")
            .args(["-I", "-c", include_str!("voz.py")])
            .env_remove("OPENROUTER_API_KEY")
            .env("AGI_VOZ_DIR", pasta)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .process_group(0)
            .spawn()?;
        let (tx, eventos) = mpsc::channel();
        let mut entrada = processo
            .stdin
            .take()
            .ok_or_else(|| io::Error::other("Entrada de voz indisponível"))?;
        let saida = processo
            .stdout
            .take()
            .ok_or_else(|| io::Error::other("Saída de voz indisponível"))?;
        let dados = serde_json::to_string(&(op, texto))?;
        writeln!(entrada, "{dados}")?;
        processo.stdin = Some(entrada);
        let erro = Arc::new(Mutex::new(String::new()));
        let leitor_erro = processo.stderr.take().map(|stderr| {
            let erro = Arc::clone(&erro);
            std::thread::spawn(move || {
                for linha in io::BufReader::new(stderr).lines().map_while(Result::ok) {
                    if !linha.trim().is_empty()
                        && let Ok(mut ultima) = erro.lock()
                    {
                        linha.trim().clone_into(&mut ultima);
                    }
                }
            })
        });
        std::thread::spawn(move || {
            for linha in io::BufReader::new(saida).lines().map_while(Result::ok) {
                if tx.send(linha).is_err() {
                    break;
                }
            }
        });
        Ok(Self {
            thread,
            numero,
            processo,
            eventos,
            erro,
            leitor_erro,
            palavra: None,
            velocidade: op.velocidade,
            pausada: false,
        })
    }

    /// Última linha que o sintetizador escreveu no stderr: o motivo de uma falha.
    pub fn ultimo_erro(&mut self) -> Option<String> {
        if let Some(leitor) = self.leitor_erro.take() {
            let _ = leitor.join();
        }
        self.erro
            .lock()
            .ok()
            .map(|e| e.clone())
            .filter(|e| !e.is_empty())
    }

    pub fn terminou(&mut self, ctx: &egui::Context) -> Option<bool> {
        for evento in self.eventos.try_iter() {
            self.palavra = Some(evento);
        }
        match self.processo.try_wait() {
            Ok(None) => {
                ctx.request_repaint_after(std::time::Duration::from_millis(80));
                None
            }
            Ok(Some(status)) => Some(status.success()),
            Err(_) => Some(false),
        }
    }

    fn enviar(&mut self, comando: &serde_json::Value) {
        if let Some(entrada) = &mut self.processo.stdin {
            let _ = writeln!(entrada, "{comando}");
        }
    }

    pub fn barra(&mut self, ui: &mut egui::Ui) -> bool {
        let mut parar = false;
        egui::Frame::group(ui.style())
            .corner_radius(10)
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    let (icone, dica) = if self.pausada {
                        (Icone::Tocar, "Retomar leitura")
                    } else {
                        (Icone::Pausar, "Pausar leitura")
                    };
                    if icone.botao(ui, dica).clicked() {
                        self.pausada = !self.pausada;
                        self.enviar(&serde_json::json!(["set_property", "pause", self.pausada]));
                    }
                    let estado = if self.pausada {
                        "Pausada"
                    } else if self.palavra.is_none() {
                        "Preparando a leitura"
                    } else {
                        "Lendo em voz alta"
                    };
                    ui.label(estado);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        parar = Icone::Parar.botao(ui, "Encerrar leitura").clicked();
                        let antes = self.velocidade;
                        velocidade(ui, &mut self.velocidade, 66.);
                        if antes != self.velocidade {
                            self.enviar(&serde_json::json!([
                                "set_property",
                                "speed",
                                f32::from(self.velocidade) / 100.
                            ]));
                        }
                        let (area, _) =
                            ui.allocate_exact_size(egui::vec2(48., 14.), egui::Sense::hover());
                        let fase = if self.pausada || self.palavra.is_none() {
                            0.
                        } else {
                            ui.input(|i| {
                                std::time::Duration::from_secs_f64(i.time % 1.).as_secs_f32()
                            })
                        };
                        for i in 0..12_u8 {
                            let x = f32::from(i);
                            let h = 2. + 4. * (fase * std::f32::consts::PI + x * 0.7).sin().abs();
                            let centro = egui::pos2(area.left() + x * 4., area.center().y);
                            let d = egui::vec2(0., h);
                            ui.painter().line_segment(
                                [centro - d, centro + d],
                                (1.5, ui.visuals().weak_text_color()),
                            );
                        }
                        if let Some(p) = &self.palavra {
                            ui.add(egui::Label::new(p).truncate());
                        }
                    });
                });
            });
        parar
    }
}
impl Drop for Leitura {
    fn drop(&mut self) {
        if matches!(self.processo.try_wait(), Ok(None)) {
            // Interrompe também o sintetizador e o reprodutor do grupo.
            let _ = Command::new("kill")
                .args(["-KILL", "--", &format!("-{}", self.processo.id())])
                .status();
            let _ = self.processo.kill();
            let _ = self.processo.wait();
        }
    }
}
