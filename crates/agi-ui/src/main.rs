//! UI cliente em egui sobre wgpu (ADR 0003). Marco 1: janela vazia.

fn main() -> eframe::Result {
    eframe::run_native(
        "agi",
        eframe::NativeOptions::default(),
        Box::new(|_cc| Ok(Box::new(App))),
    )
}

struct App;

impl eframe::App for App {
    fn update(&mut self, ctx: &eframe::egui::Context, _frame: &mut eframe::Frame) {
        eframe::egui::CentralPanel::default().show(ctx, |ui| {
            ui.heading("agi");
            ui.label(format!(
                "Protocolo v{} · daemon: não conectado",
                agi_protocolo::VERSAO
            ));
        });
    }
}
