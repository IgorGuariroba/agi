//! Binário da interface desktop em `egui` sobre `wgpu` (ADR 0003 e ADR 0005).

mod maquinas;
use std::env;
use std::sync::Arc;

use agi_ui::atalhos::MapaAtalhos;
use agi_ui::caminhos;
use agi_ui::tela::AppUi;
use agi_ui::transporte::{ConfigConexao, TransporteDesativado, TransportePadrao, TransporteSocket};
use eframe::egui;

fn main() -> eframe::Result {
    let opcoes = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1120.0, 720.0])
            .with_min_inner_size([640.0, 420.0]),
        ..Default::default()
    };

    eframe::run_native(
        "agi",
        opcoes,
        Box::new(|cc| Ok(Box::new(maquinas::Maquinas::nova(&cc.egui_ctx)))),
    )
}

fn construir_app(ctx: &egui::Context, host: Option<&str>) -> AppUi<TransportePadrao> {
    let ctx_despertar = ctx.clone();
    let despertar: Arc<dyn Fn() + Send + Sync> = Arc::new(move || ctx_despertar.request_repaint());

    let transporte = if let Some(host) = host {
        TransportePadrao::Socket(TransporteSocket::conectar_ssh(host.to_owned(), despertar))
    } else {
        match caminhos::caminho_socket(env::var_os("XDG_RUNTIME_DIR")) {
            Ok(caminho) => TransportePadrao::Socket(TransporteSocket::conectar(
                ConfigConexao::padrao(caminho),
                despertar,
            )),
            Err(e) => TransportePadrao::Desativado(TransporteDesativado::new(e.to_string())),
        }
    };

    let caminho_atalhos =
        caminhos::caminho_atalhos(env::var_os("XDG_CONFIG_HOME"), env::var_os("HOME")).ok();
    let mut aviso_atalhos: Option<String> = None;
    let atalhos = match &caminho_atalhos {
        Some(caminho) => match MapaAtalhos::carregar_arquivo(caminho) {
            Ok(mapa) => mapa,
            Err(e) => {
                aviso_atalhos = Some(format!(
                    "Falha ao carregar atalhos em {}: {e}. Usando padrões.",
                    caminho.display()
                ));
                MapaAtalhos::default()
            }
        },
        None => MapaAtalhos::default(),
    };

    let mut app = AppUi::new(transporte, atalhos, caminho_atalhos);
    if host.is_some() {
        app.marcar_remota();
    }
    let base = env::var_os("XDG_STATE_HOME")
        .map(std::path::PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| {
            env::var_os("HOME")
                .map(std::path::PathBuf::from)
                .filter(|p| p.is_absolute())
                .map(|p| p.join(".local/state"))
        });
    if let Some(base) = base {
        app.configurar_filas(base.join(maquinas::arquivo_filas(host)));
    }
    app.configurar_atualizacoes(ctx);
    if let Some(aviso) = aviso_atalhos {
        app.estado_mut().registrar_aviso(aviso);
    }
    app
}

fn tema(ctx: &egui::Context) {
    use egui::{Color32, FontFamily};
    let mut v = egui::Visuals::dark();
    v.panel_fill = Color32::from_rgb(26, 27, 38);
    v.window_fill = Color32::from_rgb(31, 33, 47);
    v.extreme_bg_color = Color32::from_rgb(22, 23, 33);
    v.faint_bg_color = Color32::from_rgb(35, 38, 55);
    v.selection.bg_fill = Color32::from_rgb(48, 70, 110);
    v.hyperlink_color = Color32::from_rgb(134, 182, 255);
    v.widgets.inactive.bg_fill = Color32::from_rgb(43, 46, 63);
    v.widgets.hovered.bg_fill = Color32::from_rgb(57, 65, 91);
    v.widgets.active.bg_fill = Color32::from_rgb(73, 76, 105);
    v.override_text_color = Some(Color32::from_rgb(195, 203, 230));
    ctx.set_visuals(v);
    ctx.style_mut(|s| {
        for f in s.text_styles.values_mut() {
            f.family = FontFamily::Monospace;
        }
        s.spacing.item_spacing = egui::vec2(7., 5.);
    });
}
