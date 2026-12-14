//! Falhas de atualização não devem tomar o foco da conversa.
use super::{Fase, egui};
use crate::tela::Icone;
use std::time::{Duration, Instant};

#[derive(Debug)]
pub(super) struct Aviso {
    mensagem: String,
    titulo: &'static str,
    resumo: &'static str,
    inicio: Option<Instant>,
}

impl Aviso {
    pub(super) fn sincronizar(
        atual: &mut Option<Self>,
        fase: Option<&Fase>,
        erro: Option<&str>,
        instalando: bool,
    ) {
        let (mensagem, rollback) = match (erro, fase) {
            (Some(e), _) => (e, None),
            (
                _,
                Some(Fase::Erro {
                    mensagem,
                    rollback_executado,
                }),
            ) => (mensagem.as_str(), *rollback_executado),
            _ => {
                *atual = None;
                return;
            }
        };
        if atual.as_ref().is_some_and(|a| a.mensagem == mensagem) {
            return;
        }
        let (titulo, resumo) = match rollback {
            Some(false) => (
                "Falha ao restaurar o AGI",
                "A restauração falhou. Copie os detalhes antes de tentar novamente.",
            ),
            Some(true) => (
                "Não foi possível instalar a atualização",
                "A versão anterior foi restaurada.",
            ),
            None if mensagem.contains("SHA-256") => (
                "Falha ao verificar a atualização",
                "O pacote não passou na verificação de integridade. A instalação foi cancelada.",
            ),
            None if mensagem.starts_with("Não foi possível iniciar a nova interface") => (
                "Não foi possível reiniciar o AGI",
                "Abra o aplicativo novamente para concluir.",
            ),
            None if instalando && mensagem.starts_with("download falhou") => (
                "Não foi possível baixar a atualização",
                "Confira a conexão e tente novamente.",
            ),
            None if instalando => (
                "Não foi possível atualizar o AGI",
                "Copie os detalhes para consultar a causa da falha.",
            ),
            None => (
                "Não foi possível verificar atualizações",
                "Tente novamente ou copie os detalhes do erro.",
            ),
        };
        *atual = Some(Self {
            mensagem: mensagem.into(),
            titulo,
            resumo,
            inicio: Some(Instant::now()),
        });
    }

    pub(super) fn mostrar(&mut self, ctx: &egui::Context) {
        let Some(inicio) = self.inicio else {
            return;
        };
        let margem = if ctx.content_rect().width() > 640. {
            32.
        } else {
            16.
        };
        let largura = (ctx.content_rect().width() - 2. * margem).min(360.);
        let mut fechar = false;
        let area = egui::Area::new(egui::Id::new("aviso_atualizacao"))
            .order(egui::Order::Foreground)
            .movable(false)
            .anchor(egui::Align2::RIGHT_TOP, egui::vec2(-margem, 44. + margem))
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style())
                    .corner_radius(10)
                    .inner_margin(12)
                    .show(ui, |ui| {
                        ui.set_width(largura - 26.);
                        ui.horizontal_top(|ui| {
                            let (r, _) =
                                ui.allocate_exact_size(egui::vec2(16., 20.), egui::Sense::hover());
                            let cor = ui.visuals().error_fg_color;
                            ui.painter().circle_stroke(
                                r.center(),
                                7.,
                                egui::Stroke::new(1.5_f32, cor),
                            );
                            ui.painter().text(
                                r.center(),
                                egui::Align2::CENTER_CENTER,
                                "!",
                                egui::FontId::proportional(13.),
                                cor,
                            );
                            ui.vertical(|ui| {
                                ui.set_width((largura - 115.).max(80.));
                                ui.add(
                                    egui::Label::new(
                                        egui::RichText::new(self.titulo).strong().size(14.),
                                    )
                                    .wrap(),
                                );
                                ui.add(
                                    egui::Label::new(
                                        egui::RichText::new(self.resumo).weak().size(12.),
                                    )
                                    .wrap(),
                                );
                            });
                            if Icone::Copiar.botao(ui, "Copiar detalhes do erro").clicked() {
                                ctx.copy_text(self.mensagem.clone());
                            }
                            fechar = Icone::Limpar.botao(ui, "Fechar notificação").clicked();
                        });
                    });
            });
        let duracao = Duration::from_secs(8);
        if fechar {
            self.inicio = None;
        } else if area.response.contains_pointer() {
            self.inicio = Some(Instant::now());
            ctx.request_repaint_after(duracao);
        } else if inicio.elapsed() >= duracao {
            self.inicio = None;
            ctx.request_repaint();
        } else {
            ctx.request_repaint_after(duracao.saturating_sub(inicio.elapsed()));
        }
    }
}
