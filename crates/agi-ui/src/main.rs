//! Binário da interface desktop em `egui` sobre `wgpu` (ADR 0003 e ADR 0005).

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
        Box::new(|cc| Ok(Box::new(construir_app(&cc.egui_ctx)))),
    )
}

fn construir_app(ctx: &egui::Context) -> AppUi<TransportePadrao> {
    agi_ui::tela::visual::fonte(ctx);
    let ctx_despertar = ctx.clone();
    let despertar: Arc<dyn Fn() + Send + Sync> = Arc::new(move || ctx_despertar.request_repaint());

    let transporte = match caminhos::caminho_socket(env::var_os("XDG_RUNTIME_DIR")) {
        Ok(caminho) => TransportePadrao::Socket(TransporteSocket::conectar(
            ConfigConexao::padrao(caminho),
            despertar,
        )),
        Err(e) => TransportePadrao::Desativado(TransporteDesativado::new(e.to_string())),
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
        app.configurar_barra(base.join("agi/barra_lateral.json"));
        app.configurar_filas(base.join("agi/filas.json"));
    }
    app.consultar_modelos_claude(ctx);
    if let Some(pasta) = env::var_os("AGI_PROJETO")
        .map(std::path::PathBuf::from)
        .or_else(|| env::current_dir().ok())
    {
        app.abrir_checkout_inicial(&pasta);
    }
    app.configurar_atualizacoes(ctx);
    if let Some(aviso) = aviso_atalhos {
        app.estado_mut().registrar_aviso(aviso);
    }
    app
}
