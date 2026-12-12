//! Uma instância completa da UI por destino. Só a máquina visível despacha a fila.
use agi_ui::{tela::AppUi, transporte::TransportePadrao};
use eframe::egui;
use std::path::PathBuf;

pub struct Maquinas {
    sessoes: Vec<(Option<String>, AppUi<TransportePadrao>)>,
    ativa: usize,
    destino: String,
}

fn valido(host: &str) -> bool {
    !host.is_empty()
        && host.len() <= 240
        && !host.starts_with('-')
        && host
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"@._-:".contains(&b))
}

pub fn arquivo_filas(host: Option<&str>) -> PathBuf {
    match host {
        Some(h) => PathBuf::from(format!("agi/ssh/{h}.json")),
        None => PathBuf::from("agi/filas.json"),
    }
}

impl Maquinas {
    pub fn nova(ctx: &egui::Context) -> Self {
        super::tema(ctx);
        Self {
            sessoes: vec![(None, super::construir_app(ctx, None))],
            ativa: 0,
            destino: String::new(),
        }
    }

    fn seletor(&mut self, ui: &mut egui::Ui) -> usize {
        let mut proxima = self.ativa;
        ui.label("Máquina");
        egui::ComboBox::from_id_salt("maquina")
            .selected_text(
                self.sessoes[self.ativa]
                    .0
                    .as_ref()
                    .map_or_else(|| "Local".into(), |h| format!("SSH · {h}")),
            )
            .show_ui(ui, |ui| {
                for (i, (host, _)) in self.sessoes.iter().enumerate() {
                    ui.selectable_value(
                        &mut proxima,
                        i,
                        host.as_ref()
                            .map_or_else(|| "Local".into(), |h| format!("SSH · {h}")),
                    );
                }
            });
        ui.menu_button("Conectar via SSH", |ui| {
            ui.label("Alias SSH ou usuário@servidor");
            ui.text_edit_singleline(&mut self.destino);
            ui.small("Requer chave SSH, host conhecido, socat e agi-daemon remoto em execução.");
            let host = self.destino.trim();
            if ui
                .add_enabled(valido(host), egui::Button::new("Conectar"))
                .clicked()
            {
                proxima = self
                    .sessoes
                    .iter()
                    .position(|(h, _)| h.as_deref() == Some(host))
                    .unwrap_or_else(|| {
                        self.sessoes.push((
                            Some(host.to_owned()),
                            super::construir_app(ui.ctx(), Some(host)),
                        ));
                        self.sessoes.len() - 1
                    });
                self.destino.clear();
                ui.close();
            }
        });
        proxima
    }
}

impl eframe::App for Maquinas {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let proxima = egui::TopBottomPanel::top("maquinas")
            .show(ctx, |ui| ui.horizontal_wrapped(|ui| self.seletor(ui)).inner)
            .inner;
        for (i, (_, app)) in self.sessoes.iter_mut().enumerate() {
            if i == self.ativa {
                app.desenhar(ctx);
            } else {
                app.processar_transporte();
            }
        }
        if proxima != self.ativa {
            self.ativa = proxima;
            // Limpa foco e histórico de desfazer de editores com o mesmo ID.
            ctx.memory_mut(|m| {
                m.data.clear();
                m.stop_text_input();
            });
            ctx.request_repaint();
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    #[test]
    fn destinos_e_filas_independentes() {
        for h in ["", "-oProxyCommand=x", "../a", "u@a b", "a;echo"] {
            assert!(!valido(h));
        }
        assert!(valido("eu@host-1"));
        assert_ne!(arquivo_filas(None), arquivo_filas(Some("Local")));
        assert_ne!(arquivo_filas(Some("a")), arquivo_filas(Some("b")));
    }
}
