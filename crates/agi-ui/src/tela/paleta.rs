//! Paleta de comandos disponíveis no contexto atual.
use super::{AcaoAtalho, AppUi, TransporteDaemon, egui, visual};

impl<T: TransporteDaemon> AppUi<T> {
    pub(super) fn paleta(&mut self, ctx: &egui::Context) {
        let Some(mut busca) = self.paleta.take() else {
            return;
        };
        let mut escolhido = None;
        let modal = egui::Modal::new(egui::Id::new("paleta_comandos")).show(ctx, |ui| {
            ui.set_width((ctx.content_rect().width() - 48.).min(564.));
            let r = ui.add(
                egui::TextEdit::singleline(&mut busca)
                    .hint_text("Pesquisar comandos")
                    .desired_width(f32::INFINITY),
            );
            visual::rotulo(&r, "Pesquisar comandos");
            r.request_focus();
            let filtro = busca.to_lowercase();
            ui.separator();
            egui::ScrollArea::vertical()
                .max_height(360.)
                .show(ui, |ui| {
                    for acao in AcaoAtalho::TODAS {
                        if acao.terminal()
                            || matches!(
                                acao,
                                AcaoAtalho::FocarBusca
                                    | AcaoAtalho::EnviarPedido
                                    | AcaoAtalho::InterromperTurno
                                    | AcaoAtalho::AprovarPendente
                                    | AcaoAtalho::RecusarPendente
                            )
                            || !self.pode_executar_atalho(acao)
                            || !acao.rotulo().to_lowercase().contains(&filtro)
                        {
                            continue;
                        }
                        let botao = egui::Button::new(acao.rotulo())
                            .shortcut_text(self.atalhos.combinacao(acao).to_string())
                            .frame(false)
                            .min_size(egui::vec2(ui.available_width(), 30.));
                        if ui.add(botao).clicked()
                            || ui.input_mut(|i| {
                                i.consume_key(egui::Modifiers::NONE, egui::Key::Enter)
                            })
                        {
                            escolhido = Some(acao);
                        }
                    }
                });
        });
        if let Some(acao) = escolhido {
            self.executar_acao_atalho(ctx, acao);
        } else if !modal.should_close()
            && self
                .atalhos
                .consumir_acao(ctx, true, |a| a == AcaoAtalho::FocarBusca)
                .is_none()
        {
            self.paleta = Some(busca);
        }
    }
}
