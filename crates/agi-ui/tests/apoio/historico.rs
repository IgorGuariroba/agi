//! Um quadro real da aplicação, sem GPU, socket ou preferências do usuário.
use agi_protocolo::{CorpoEvento, Evento, Sequencia, ThreadId};
use agi_ui::{atalhos::MapaAtalhos, tela::AppUi, transporte::TransporteMemoria};
use eframe::egui;

pub struct Historico {
    pub app: AppUi<TransporteMemoria>,
    ctx: egui::Context,
}

impl Historico {
    pub fn novo(turnos: usize) -> Self {
        let mut app = AppUi::new(TransporteMemoria::new(true), MapaAtalhos::default(), None);
        let thread = ThreadId("conversa".into());
        let mut seq = 0;
        for _ in 0..turnos {
            for corpo in [
                CorpoEvento::TurnoIniciado,
                CorpoEvento::TextoParcial {
                    texto: "Resultado da análise do projeto.".into(),
                },
                CorpoEvento::TurnoConcluido,
            ] {
                seq += 1;
                app.estado_mut().aplicar_evento(Evento {
                    seq: Sequencia(seq),
                    thread: thread.clone(),
                    corpo,
                });
            }
        }
        assert!(app.estado_mut().selecionar_thread(&thread));
        let mut historico = Self {
            app,
            ctx: egui::Context::default(),
        };
        historico.quadro();
        assert_eq!(
            historico
                .app
                .estado()
                .thread_ativa()
                .map(|t| t.turnos.len()),
            Some(turnos)
        );
        historico
    }

    pub fn quadro(&mut self) {
        let entrada = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1120., 720.),
            )),
            ..Default::default()
        };
        let _ = self.ctx.run(entrada, |ctx| self.app.desenhar(ctx));
    }
}
