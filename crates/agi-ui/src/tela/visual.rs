//! Tema, fontes e peças visuais comuns às telas.

use super::Icone;
use eframe::egui;
use egui::{Color32, FontId, Stroke, TextStyle, Ui};
use std::{env, fs, path::PathBuf};

fn paleta() -> String {
    let Some(home) = env::var_os("HOME").map(PathBuf::from) else {
        return String::new();
    };
    [
        ("XDG_STATE_HOME", ".local/state"),
        ("XDG_CONFIG_HOME", ".config"),
    ]
    .into_iter()
    .find_map(|(var, base)| {
        fs::read_to_string(
            env::var_os(var)
                .map_or_else(|| home.join(base), PathBuf::from)
                .join("omarchy/current/theme/colors.toml"),
        )
        .ok()
    })
    .unwrap_or_default()
}

pub fn configurar(ctx: &egui::Context) {
    let id = egui::Id::new("agi.estilo");
    if ctx.data_mut(|d| d.get_temp::<bool>(id).unwrap_or_default()) {
        return;
    }
    ctx.data_mut(|d| d.insert_temp(id, true));
    egui_extras::install_image_loaders(ctx);
    let cores = paleta();
    let cor = |nome: &str, padrao: Color32| {
        cores
            .lines()
            .filter_map(|l| l.split_once('='))
            .find(|(k, _)| k.trim() == nome)
            .and_then(|(_, v)| Color32::from_hex(v.trim().trim_matches('"')).ok())
            .unwrap_or(padrao)
    };
    let fundo = cor("background", Color32::from_rgb(26, 27, 38));
    let texto = cor("foreground", Color32::from_rgb(180, 190, 224));
    let destaque = cor("accent", Color32::from_rgb(122, 162, 247));
    let tom = |t| fundo.lerp_to_gamma(texto, t);
    let mut v = if fundo.intensity() > 0.5 {
        egui::Visuals::light()
    } else {
        egui::Visuals::dark()
    };
    v.panel_fill = fundo;
    v.window_fill = tom(0.045);
    v.extreme_bg_color = tom(0.055);
    v.faint_bg_color = tom(0.08);
    v.code_bg_color = cor("dark_background", tom(0.05));
    v.hyperlink_color = destaque;
    v.selection.bg_fill = cor("selection", tom(0.21));
    v.selection.stroke = Stroke::new(1_f32, destaque);
    v.window_stroke = Stroke::new(1_f32, tom(0.2));
    v.widgets.noninteractive.bg_stroke = Stroke::new(1_f32, tom(0.11));
    v.widgets.noninteractive.fg_stroke = Stroke::new(1_f32, texto);
    v.weak_text_color = Some(tom(0.76));
    for (w, t) in [
        (&mut v.widgets.inactive, 0.04),
        (&mut v.widgets.hovered, 0.15),
        (&mut v.widgets.active, 0.23),
        (&mut v.widgets.open, 0.18),
    ] {
        w.bg_fill = tom(t);
        w.weak_bg_fill = tom(t);
        w.bg_stroke = Stroke::NONE;
        w.fg_stroke = Stroke::new(1.3_f32, texto);
        w.corner_radius = 5.into();
    }
    ctx.set_visuals(v);
    ctx.style_mut(|s| {
        s.spacing.item_spacing = egui::vec2(7., 6.);
        s.spacing.button_padding = egui::vec2(6., 4.);
        s.spacing.interact_size.y = 23.;
        s.spacing.combo_width = 80.;
        for (tipo, tamanho) in [
            (TextStyle::Body, 13.),
            (TextStyle::Button, 12.),
            (TextStyle::Small, 11.),
            (TextStyle::Heading, 19.),
            (TextStyle::Monospace, 13.),
        ] {
            s.text_styles.insert(tipo, FontId::monospace(tamanho));
        }
    });
}

pub fn fonte(ctx: &egui::Context) {
    let Ok(bytes) = fs::read("/usr/share/fonts/TTF/JetBrainsMonoNerdFont-Regular.ttf") else {
        return;
    };
    let mut fontes = egui::FontDefinitions::default();
    fontes.font_data.insert(
        "JetBrains Mono".into(),
        egui::FontData::from_owned(bytes).into(),
    );
    fontes
        .families
        .entry(egui::FontFamily::Monospace)
        .or_default()
        .insert(0, "JetBrains Mono".into());
    ctx.set_fonts(fontes);
}

pub fn rotulo(r: &egui::Response, nome: &str) {
    r.ctx.accesskit_node_builder(r.id, |n| n.set_label(nome));
}

pub fn coluna(ui: &mut Ui, conteudo: impl FnOnce(&mut Ui)) {
    let mut area = ui.available_rect_before_wrap();
    let margem = ((area.width() - 1152.) / 2.).max(0.);
    area.min.x += margem;
    area.max.x -= margem;
    ui.scope_builder(egui::UiBuilder::new().max_rect(area), conteudo);
}

/// Escolha na tela inicial: "ou comece sem um Projeto" ou um dos Projetos listados.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Inicio {
    SemProjeto,
    Projeto(usize),
}

/// Título central 30px; com Projeto, o nome é um seletor (casca.44).
pub fn inicio(ui: &mut Ui, projeto: Option<&str>, projetos: &[String]) -> Option<Inicio> {
    ui.vertical_centered(|ui| {
        let Some(nome) = projeto else {
            ui.label(egui::RichText::new("Em que vamos trabalhar?").size(30.));
            ui.weak("Abra um Projeto ou comece sem um Projeto");
            return None;
        };
        let mut escolha = None;
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new("O que vamos construir em ").size(30.));
            egui::ComboBox::from_id_salt("inicio_projeto")
                .selected_text(egui::RichText::new(nome).size(30.).strong())
                .show_ui(ui, |ui| {
                    for (i, p) in projetos.iter().enumerate() {
                        if ui.selectable_label(p == nome, p).clicked() {
                            escolha = Some(Inicio::Projeto(i));
                        }
                    }
                });
            ui.label(egui::RichText::new("?").size(30.));
        });
        let sem_projeto = ui
            .add(
                egui::Button::new(
                    egui::RichText::new("ou comece sem um Projeto")
                        .size(14.)
                        .color(egui::Color32::from_rgb(161, 161, 161)),
                )
                .frame_when_inactive(false),
            )
            .clicked();
        if sem_projeto {
            Some(Inicio::SemProjeto)
        } else {
            escolha
        }
    })
    .inner
}

pub fn lateral(ctx: &egui::Context) -> egui::Frame {
    egui::Frame::NONE
        .fill(ctx.style().visuals.window_fill)
        .inner_margin(10)
}

pub fn resposta(ui: &mut Ui, texto: &str) {
    let mut restante = texto;
    while let Some(inicio) = restante
        .find("```")
        .filter(|&i| i == 0 || restante[..i].ends_with('\n'))
    {
        let (antes, bloco) = restante.split_at(inicio);
        if !antes.trim().is_empty() {
            super::midia::texto(ui, antes.trim_end());
        }
        let Some((linguagem, corpo)) = bloco[3..].split_once('\n') else {
            ui.label(bloco);
            return;
        };
        let (codigo, depois) = corpo.split_once("\n```").unwrap_or((corpo, ""));
        egui::Frame::NONE
            .fill(ui.visuals().code_bg_color)
            .corner_radius(6)
            .inner_margin(10)
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.weak(linguagem.trim());
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if Icone::Copiar.botao(ui, "Copiar").clicked() {
                            ui.ctx().copy_text(codigo.to_owned());
                        }
                    });
                });
                egui::ScrollArea::horizontal()
                    .id_salt(ui.next_auto_id())
                    .show(ui, |ui| {
                        ui.monospace(codigo);
                    });
            });
        restante = depois.trim_start_matches('\n');
    }
    if !restante.is_empty() {
        super::midia::texto(ui, restante);
    }
}
