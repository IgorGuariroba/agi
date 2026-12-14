use super::{Align, EstadoApp, Icone, Layout, RichText, Ui, egui, estilo_controles, vec2, visual};
use crate::dispositivo::{Dispositivo, Notificacao, Ordem};

pub(super) fn alternar(ui: &mut Ui, nome: &str, ligado: &mut bool) {
    let (r, mut resp) = ui.allocate_exact_size(vec2(30., 18.), egui::Sense::click());
    if resp.clicked() {
        *ligado = !*ligado;
        resp.mark_changed();
    }
    resp.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::Checkbox, ui.is_enabled(), *ligado, nome)
    });
    visual::rotulo(&resp, nome);
    let cor = if *ligado {
        egui::Color32::from_rgb(207, 155, 231)
    } else {
        egui::Color32::from_rgb(81, 86, 108)
    };
    ui.painter().rect_filled(r, 9, cor);
    let centro = r.center() + vec2(if *ligado { 6. } else { -6. }, 0.);
    let tinta = if *ligado {
        ui.visuals().panel_fill
    } else {
        ui.visuals().weak_text_color()
    };
    ui.painter().circle_filled(centro, 7., tinta);
    resp.on_hover_cursor(egui::CursorIcon::PointingHand);
}

fn secao(ui: &mut Ui, titulo: &str, conteudo: impl FnOnce(&mut Ui)) {
    super::focar(ui, titulo);
    ui.horizontal(|ui| {
        ui.add_space(8.);
        ui.label(RichText::new(titulo).size(16.).strong());
    });
    ui.add_space(10.);
    egui::Frame::group(ui.style())
        .inner_margin(0)
        .corner_radius(10)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 0.;
            conteudo(ui);
        });
    ui.add_space(32.);
}

fn linha(ui: &mut Ui, altura: f32, titulo: &str, descricao: &str, controle: impl FnOnce(&mut Ui)) {
    super::focar(ui, titulo);
    let largura = ui.available_width();
    let compacto = largura < 620.;
    ui.push_id(titulo, |ui| {
        let margem = egui::Margin::symmetric(16, 12);
        egui::Frame::NONE.inner_margin(margem).show(ui, |ui| {
            let texto = |ui: &mut Ui| {
                ui.spacing_mut().item_spacing.y = 5.;
                ui.label(RichText::new(titulo).size(14.));
                ui.add(egui::Label::new(RichText::new(descricao).weak().size(12.)).wrap());
            };
            if compacto {
                ui.set_width(largura - 32.);
                texto(ui);
                ui.add_space(6.);
                estilo_controles(ui);
                ui.horizontal(controle);
            } else {
                ui.allocate_ui_with_layout(
                    vec2(largura - 32., altura - 24.),
                    Layout::left_to_right(Align::Center),
                    |ui| {
                        let w = ui.available_width() - 300.;
                        ui.allocate_ui_with_layout(
                            vec2(w, altura - 24.),
                            Layout::top_down(Align::Min),
                            |ui| {
                                ui.set_width(w);
                                texto(ui);
                            },
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            estilo_controles(ui);
                            controle(ui);
                        });
                    },
                );
            }
        });
    });
    ui.add(egui::Separator::default().spacing(1.));
}

fn opcao<T: PartialEq + Copy>(ui: &mut Ui, valor: &mut T, itens: &[(T, &str)], largura: f32) {
    let atual = itens
        .iter()
        .find(|(v, _)| v == valor)
        .map_or("", |(_, s)| *s);
    egui::ComboBox::from_id_salt("opcoes")
        .width(largura)
        .truncate()
        .selected_text(atual)
        .show_ui(ui, |ui| {
            for &(v, nome) in itens {
                ui.selectable_value(valor, v, nome);
            }
        });
}

fn notificacoes(ui: &mut Ui, d: &mut Dispositivo) {
    secao(ui, "Notificações", |ui| {
        linha(
            ui,
            104.,
            "Notificações de threads",
            "Alertas do sistema quando uma thread termina, falha ou precisa de uma resposta ou aprovação. Vale para este dispositivo enquanto o AGI está aberto.",
            |ui| {
                opcao(
                    ui,
                    &mut d.notificacao,
                    &[
                        (Notificacao::Desativada, "Desativadas"),
                        (Notificacao::Visual, "Só notificações"),
                        (Notificacao::Som, "Só som"),
                        (Notificacao::Ambas, "Notificações com som"),
                    ],
                    224.,
                );
            },
        );
        linha(
            ui,
            84.,
            "Notificações no app",
            "Mostra um aviso quando outra thread termina, falha ou precisa de uma resposta ou aprovação enquanto o AGI está em foco.",
            |ui| alternar(ui, "Notificações no app", &mut d.no_app),
        );
    });
}

fn barra(ui: &mut Ui, app: &mut EstadoApp) {
    let d = &mut app.dispositivo;
    secao(ui, "Barra lateral", |ui| {
        linha(
            ui,
            84.,
            "Itens de navegação",
            "Ícones na barra lateral. Configurações fica sempre visível. Salvo neste dispositivo.",
            |ui| {
                let n = d.navegacao.iter().filter(|v| **v).count();
                egui::ComboBox::from_id_salt("itens")
                    .width(176.)
                    .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                    .selected_text(format!("{n} de 3 ativados"))
                    .show_ui(ui, |ui| {
                        for (item, nome) in d.navegacao.iter_mut().zip([
                            "Mudanças no Projeto",
                            "Filtros de estado",
                            "Uso",
                        ]) {
                            ui.checkbox(item, nome);
                        }
                    });
            },
        );
        linha(
            ui,
            66.,
            "Agrupamento de projetos",
            "Combina repositórios correspondentes entre ambientes.",
            |ui| {
                indisponivel(ui, "Agrupamento de projetos", true);
            },
        );
        linha(
            ui,
            66.,
            "Ordem dos projetos",
            "Ordem dos projetos no seletor da barra lateral e na paleta de comandos.",
            |ui| {
                opcao(
                    ui,
                    &mut d.ordem,
                    &[
                        (Ordem::Recente, "Última mensagem do usuário"),
                        (Ordem::Criacao, "Data de criação"),
                        (Ordem::Manual, "Manual"),
                    ],
                    176.,
                );
            },
        );
        if d.ordem == Ordem::Manual {
            for p in &app.projetos {
                if !d.manual.contains(&p.id.0) {
                    d.manual.push(p.id.0.clone());
                }
            }
            for i in 0..d.manual.len() {
                ui.push_id(i, |ui| {
                    ui.horizontal(|ui| {
                        ui.add_space(16.);
                        if Icone::Subir
                            .controle(ui, "Mover para cima", i > 0, false)
                            .clicked()
                        {
                            d.manual.swap(i, i - 1);
                        }
                        if Icone::Descer
                            .controle(ui, "Mover para baixo", i + 1 < d.manual.len(), false)
                            .clicked()
                        {
                            d.manual.swap(i, i + 1);
                        }
                        ui.label(&d.manual[i]);
                    })
                });
            }
        }
        linha(
            ui,
            102.,
            "Seção Trabalhando",
            "Agrupa as threads em andamento em uma seção separada. Elas voltam ao topo da caixa de entrada quando precisam da sua atenção.",
            |ui| alternar(ui, "Seção Trabalhando", &mut d.trabalhando),
        );
    });
}

fn indisponivel(ui: &mut Ui, nome: &str, mut valor: bool) {
    ui.add_enabled_ui(false, |ui| alternar(ui, nome, &mut valor))
        .response
        .on_disabled_hover_text("Recurso ainda indisponível no AGI.");
}

pub(super) fn mostrar(ui: &mut Ui, app: &mut EstadoApp) {
    ui.spacing_mut().item_spacing.y = 0.;
    notificacoes(ui, &mut app.dispositivo);
    barra(ui, app);
    secao(ui, "Confirmações", |ui| {
        linha(
            ui,
            66.,
            "Confirmação ao desafixar",
            "Pergunta antes de desafixar uma thread da seção de fixadas.",
            |ui| indisponivel(ui, "Confirmação ao desafixar", false),
        );
        linha(
            ui,
            66.,
            "Confirmação ao arquivar",
            "Exige um segundo clique para confirmar antes de arquivar uma thread.",
            |ui| {
                alternar(
                    ui,
                    "Confirmação ao arquivar",
                    &mut app.dispositivo.confirmar_arquivo,
                );
            },
        );
        linha(
            ui,
            66.,
            "Confirmação ao excluir",
            "Pergunta antes de excluir uma thread e o histórico dela.",
            |ui| indisponivel(ui, "Confirmação ao excluir", true),
        );
        linha(
            ui,
            66.,
            "Confirmação ao fechar terminais",
            "Pergunta antes de fechar terminais e parar os processos em execução.",
            |ui| indisponivel(ui, "Confirmação ao fechar terminais", true),
        );
    });
    secao(ui, "Exibição", |ui| {
        linha(
            ui,
            66.,
            "Idioma",
            "Idioma da interface neste dispositivo.",
            |ui| {
                ui.label("Português (Brasil)");
            },
        );
        linha(
            ui,
            66.,
            "Formato de horário",
            "Usa o formato de horário do sistema.",
            |ui| {
                ui.label("Padrão do sistema");
            },
        );
    });
}
