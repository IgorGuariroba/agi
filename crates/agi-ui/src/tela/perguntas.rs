//! Perguntas do Agente: formulário de alternativas, resumo e ditado da resposta.

use super::{AprovacaoUi, Decisao, EstadoAprovacao, Icone, egui};
use std::collections::BTreeMap;

#[derive(Clone, Default)]
struct Formulario {
    pagina: usize,
    recolhido: bool,
    escolhas: BTreeMap<String, String>,
    textos: BTreeMap<String, String>,
}

pub(super) fn formulario(
    ui: &mut egui::Ui,
    a: &AprovacaoUi,
    conectado: bool,
    mut controles: impl FnMut(&mut egui::Ui, Controle),
) -> Option<Decisao> {
    let qs = a.entrada["questions"].as_array()?;
    let chave = egui::Id::new(("perguntas", &a.id.0));
    let mut f = ui
        .data_mut(|d| d.get_temp::<Formulario>(chave))
        .unwrap_or_default();
    let q = qs.get(f.pagina)?;
    let id = q["id"].as_str()?;
    let mut envio = None;
    let mut avancar = false;
    let mut voltar = false;
    let habilitado = conectado
        && matches!(
            a.estado,
            EstadoAprovacao::Pendente {
                decisao_enviada: None
            }
        );
    let opcoes = q["options"].as_array().map_or(&[][..], Vec::as_slice);
    let frame = super::moldura_compositor(ui, true).inner_margin(0);
    frame.show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        ui.spacing_mut().item_spacing.y = 0.;
        ui.add_enabled_ui(habilitado, |ui| {
            let (escolheu, dispensar) = cabecalho(ui, &mut f, q, id, qs.len(), opcoes);
            avancar = escolheu;
            if dispensar {
                envio = Some(Decisao::Recusar);
            }
        });
        egui::Frame::NONE
            .fill(ui.visuals().window_fill)
            .stroke(ui.visuals().widgets.noninteractive.bg_stroke)
            .corner_radius(12)
            .inner_margin(egui::Margin {
                left: 12,
                right: 8,
                top: 15,
                bottom: 7,
            })
            .show(ui, |ui| {
                let texto = f.textos.entry(id.into()).or_default();
                let dica = if opcoes.is_empty() {
                    "Digite sua resposta"
                } else {
                    "Digite sua própria resposta ou deixe em branco para usar a opção selecionada"
                };
                let campo = ui.add_enabled(
                    habilitado,
                    egui::TextEdit::singleline(texto)
                        .id_salt((&a.id.0, id))
                        .frame(false)
                        .font(egui::FontId::monospace(14.))
                        .desired_width(f32::INFINITY)
                        .hint_text(dica),
                );
                let valido =
                    habilitado && (!texto.trim().is_empty() || f.escolhas.contains_key(id));
                avancar |=
                    valido && campo.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                ui.add_space(37.);
                let (proxima, anterior) = barra(ui, f.pagina, qs.len(), valido, &mut controles);
                avancar |= proxima;
                voltar = anterior;
            });
    });
    if voltar {
        f.pagina -= 1;
    } else if avancar && habilitado {
        if f.pagina + 1 < qs.len() {
            f.pagina += 1;
        } else {
            for (k, v) in &f.textos {
                if !v.trim().is_empty() {
                    f.escolhas.insert(k.clone(), v.trim().into());
                }
            }
            envio = Some(Decisao::Responder(f.escolhas.clone()));
        }
    }
    ui.data_mut(|d| d.insert_temp(chave, f));
    envio
}

pub(super) fn resumo(ui: &mut egui::Ui, a: &AprovacaoUi) {
    match &a.estado {
        EstadoAprovacao::Pendente { .. } => {
            ui.weak("Resposta solicitada");
        }
        EstadoAprovacao::Decidida {
            decisao: Decisao::Responder(r),
            ..
        } => {
            let mut perguntas = vec![];
            let mut respostas = vec![];
            for q in a.entrada["questions"].as_array().into_iter().flatten() {
                if let Some(v) = q["id"].as_str().and_then(|k| r.get(k)) {
                    perguntas.push(q["question"].as_str().unwrap_or_default());
                    respostas.push(v.as_str());
                }
            }
            ui.weak(format!(
                "{}   {}",
                perguntas.join(" · "),
                respostas.join(" · ")
            ));
        }
        _ => {
            ui.weak("Perguntas dispensadas");
        }
    }
}

fn alternativas(
    ui: &mut egui::Ui,
    f: &mut Formulario,
    id: &str,
    opcoes: &[serde_json::Value],
) -> bool {
    let mut avancar = false;
    egui::ScrollArea::vertical()
        .max_height(155.)
        .show(ui, |ui| {
            for (i, op) in opcoes.iter().enumerate() {
                let Some(label) = op["label"].as_str() else {
                    continue;
                };
                let escolha = f.escolhas.entry(id.into()).or_insert_with(|| label.into());
                let atalho = egui::Key::from_name(&(i + 1).to_string()).is_some_and(|k| {
                    ui.is_enabled() && ui.input_mut(|e| e.consume_key(egui::Modifiers::ALT, k))
                });
                let (rect, linha) = ui.allocate_exact_size(
                    egui::vec2(ui.available_width(), 36.),
                    egui::Sense::click(),
                );
                let linha = linha.on_hover_text(op["description"].as_str().unwrap_or_default());
                linha.widget_info(|| {
                    egui::WidgetInfo::selected(
                        egui::WidgetType::SelectableLabel,
                        ui.is_enabled(),
                        escolha == label,
                        label,
                    )
                });
                if linha.hovered() || escolha == label {
                    ui.painter().rect_filled(
                        rect,
                        4.,
                        ui.visuals().hyperlink_color.gamma_multiply(0.055),
                    );
                }
                let ponto = rect.left_center() + egui::vec2(8., 0.);
                ui.painter().rect_filled(
                    egui::Rect::from_center_size(ponto + egui::vec2(22., 0.), egui::vec2(44., 20.)),
                    4.,
                    ui.visuals().faint_bg_color,
                );
                ui.painter().text(
                    ponto + egui::vec2(22., 0.),
                    egui::Align2::CENTER_CENTER,
                    format!("Alt+{}", i + 1),
                    egui::FontId::monospace(12.),
                    ui.visuals().weak_text_color(),
                );
                ui.painter().with_clip_rect(rect).text(
                    ponto + egui::vec2(54., 0.),
                    egui::Align2::LEFT_CENTER,
                    label,
                    egui::FontId::monospace(14.),
                    ui.visuals().text_color(),
                );
                if linha.clicked() || atalho {
                    *escolha = label.into();
                    f.textos.remove(id);
                    avancar = true;
                }
            }
        });
    avancar
}

pub(super) enum Controle {
    Anexar,
    Parar,
    Modelo,
}

pub(super) fn ditado(ctx: &egui::Context, a: &AprovacaoUi, trecho: &str) -> bool {
    let chave = egui::Id::new(("perguntas", &a.id.0));
    ctx.data_mut(|d| {
        let Some(mut f) = d.get_temp::<Formulario>(chave) else {
            return false;
        };
        let Some(id) = a.entrada["questions"][f.pagina]["id"].as_str() else {
            return false;
        };
        let texto = f.textos.entry(id.into()).or_default();
        if !texto.is_empty() {
            texto.push(' ');
        }
        texto.push_str(trecho);
        d.insert_temp(chave, f);
        true
    })
}

fn cabecalho(
    ui: &mut egui::Ui,
    f: &mut Formulario,
    q: &serde_json::Value,
    id: &str,
    total: usize,
    opcoes: &[serde_json::Value],
) -> (bool, bool) {
    let mut dispensar = false;
    let mut avancar = false;
    let largura = ui.available_width();
    let margem = if largura > 480. { 21 } else { 4 };
    egui::Frame::NONE
        .outer_margin(egui::Margin::symmetric(margem, 0))
        .inner_margin(egui::Margin::symmetric(margem, 9))
        .fill(ui.visuals().window_fill)
        .corner_radius(12)
        .stroke(ui.visuals().widgets.noninteractive.bg_stroke)
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                Icone::Mensagem.mostrar(ui);
                ui.weak("Pergunta Codex precisa de uma resposta");
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if Icone::Limpar.botao(ui, "Dispensar perguntas").clicked() {
                        dispensar = true;
                    }
                    if Icone::SetaBaixo
                        .botao(ui, "Recolher ou expandir pergunta")
                        .clicked()
                    {
                        f.recolhido = !f.recolhido;
                    }
                    ui.weak(format!("{}/{}", f.pagina + 1, total));
                });
            });
            if !f.recolhido {
                ui.add_space(10.);
                ui.label(egui::RichText::new(q["question"].as_str().unwrap_or_default()).size(14.));
                ui.add_space(10.);
                if !opcoes.is_empty() {
                    egui::Frame::group(ui.style())
                        .fill(ui.visuals().panel_fill)
                        .inner_margin(6)
                        .corner_radius(6)
                        .show(ui, |ui| {
                            avancar = alternativas(ui, f, id, opcoes);
                        });
                }
            }
        });

    (avancar, dispensar)
}

fn barra(
    ui: &mut egui::Ui,
    pagina: usize,
    total: usize,
    valido: bool,
    controles: &mut impl FnMut(&mut egui::Ui, Controle),
) -> (bool, bool) {
    let mut avancar = false;
    let mut voltar = false;
    ui.allocate_ui_with_layout(
        egui::vec2(ui.available_width(), 32.),
        egui::Layout::left_to_right(egui::Align::Center),
        |ui| {
            controles(ui, Controle::Anexar);
            ui.with_layout(
                egui::Layout::right_to_left(egui::Align::Center).with_main_wrap(true),
                |ui| {
                    controles(ui, Controle::Parar);
                    let rotulo = if pagina + 1 == total {
                        "Enviar respostas"
                    } else {
                        "Próxima pergunta"
                    };
                    let cor = if ui.visuals().dark_mode {
                        egui::Color32::from_rgb(155, 119, 175)
                    } else {
                        ui.visuals().hyperlink_color
                    };
                    let botao = egui::Button::new(
                        egui::RichText::new(rotulo)
                            .size(14.)
                            .color(ui.visuals().panel_fill),
                    )
                    .corner_radius(14)
                    .fill(cor)
                    .min_size(egui::vec2(166., 28.));
                    avancar |= ui.add_enabled(valido, botao).clicked();
                    voltar = pagina > 0 && ui.button("Anterior").clicked();
                    controles(ui, Controle::Modelo);
                },
            );
        },
    );

    (avancar, voltar)
}
