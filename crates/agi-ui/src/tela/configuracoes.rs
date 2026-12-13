//! Configurações de novas Threads. O seletor não altera a conversa em andamento.
use super::{EstadoApp, Icone, modelos::Seletor, visual};
use crate::preferencias::{Ajustes, Escopo, Padroes};
use agi_protocolo::Permissao;
use eframe::egui::{self, Align, Layout, RichText, Ui, vec2};

pub(super) enum Destino {
    Atalhos,
    Atualizacoes,
}

#[derive(Debug, Default)]
pub(super) struct Painel {
    pub aberto: bool,
    busca: String,
    escopo: Escopo,
    confirmar_total: bool,
}

impl Painel {
    pub fn desenhar(
        &mut self,
        ctx: &egui::Context,
        app: &mut EstadoApp,
        seletor: &mut Seletor,
    ) -> Option<Destino> {
        let mut destino = None;
        let tam = (ctx.content_rect().size() - vec2(64., 72.)).min(vec2(1152., 960.));
        let largura = if tam.x < 850. { 169. } else { 240. };
        let frame = egui::Frame::window(&ctx.style())
            .fill(ctx.style().visuals.panel_fill)
            .inner_margin(0)
            .corner_radius(8);
        let modal = egui::Modal::new(egui::Id::new("configuracoes"))
            .frame(frame)
            .show(ctx, |ui| {
                estilo(ui);
                ui.set_min_size(tam);
                ui.set_max_size(tam);
                ui.spacing_mut().item_spacing.x = 0.;
                ui.horizontal_top(|ui| {
                    ui.allocate_ui_with_layout(
                        vec2(largura, tam.y),
                        Layout::top_down(Align::Min),
                        |ui| {
                            egui::Frame::NONE.inner_margin(10).show(ui, |ui| {
                                ui.spacing_mut().item_spacing.x = 8.;
                                destino = self.lateral(ui);
                            });
                        },
                    );
                    ui.separator();
                    ui.vertical(|ui| {
                        ui.set_width(tam.x - largura - 2.);
                        ui.spacing_mut().item_spacing.x = 8.;
                        ui.allocate_ui_with_layout(
                            vec2(ui.available_width(), 46.),
                            Layout::left_to_right(Align::Center),
                            |ui| {
                                ui.add_space(16.);
                                ui.weak("Configurações  /");
                                ui.label("Threads");
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    ui.add_space(10.);
                                    if Icone::Limpar.botao(ui, "Fechar configurações").clicked() {
                                        self.aberto = false;
                                    }
                                });
                            },
                        );
                        ui.separator();
                        egui::ScrollArea::vertical()
                            .max_height(tam.y - 58.)
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                egui::Frame::NONE
                                    .inner_margin(if tam.x < 850. { 12 } else { 30 })
                                    .show(ui, |ui| {
                                        ui.set_width(ui.available_width());
                                        self.conteudo(ui, app, seletor);
                                    });
                            });
                    });
                });
            });
        if modal.should_close() || destino.is_some() {
            self.aberto = false;
        }
        if !self.aberto {
            self.confirmar_total = false;
            self.busca.clear();
        }
        destino
    }

    fn lateral(&mut self, ui: &mut Ui) -> Option<Destino> {
        ui.horizontal(|ui| {
            Icone::Busca.mostrar(ui);
            let r = ui.add(
                egui::TextEdit::singleline(&mut self.busca)
                    .frame(false)
                    .hint_text("Pesquisar")
                    .desired_width(ui.available_width()),
            );
            visual::rotulo(&r, "Pesquisar configurações");
        });
        ui.add_space(18.);
        let busca = self.busca.trim().to_lowercase();
        let item = |ui: &mut Ui, icone: Icone, nome: &str, ativo: bool| {
            let botao = egui::Button::image_and_text(
                icone.imagem(16.).tint(ui.visuals().text_color()),
                nome,
            )
            .frame_when_inactive(false)
            .selected(ativo)
            .min_size(vec2(ui.available_width(), 32.));
            ui.add(botao).clicked()
        };
        if "atalhos de teclado".contains(&busca)
            && item(ui, Icone::Terminal, "Atalhos de teclado", false)
        {
            return Some(Destino::Atalhos);
        }
        if "atualizações".contains(&busca) && item(ui, Icone::Atualizar, "Atualizações", false)
        {
            return Some(Destino::Atualizacoes);
        }
        if busca.is_empty() {
            ui.add_space(16.);
            ui.weak("Agentes");
            item(ui, Icone::Chat, "Threads", true);
        } else {
            for nome in [
                "Threads",
                "Modelo padrão",
                "Modelo alternativo",
                "Permissões",
                "Adicionar projeto começa em",
            ] {
                if nome.to_lowercase().contains(&busca) && item(ui, Icone::Chat, nome, true) {
                    self.busca.clear();
                }
            }
        }
        None
    }

    fn escopos(&mut self, ui: &mut Ui, app: &EstadoApp) {
        let antes = self.escopo.clone();
        ui.horizontal_wrapped(|ui| {
            ui.weak("Aplicando configurações para");
            let nome = app
                .projetos
                .iter()
                .find(|p| Some(&p.id.0) == self.escopo.projeto.as_ref())
                .map_or("Todos os projetos", |p| p.nome.as_str());
            egui::ComboBox::from_id_salt("projetos")
                .selected_text(nome)
                .width(178.)
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut self.escopo.projeto, None, "Todos os projetos");
                    for p in &app.projetos {
                        ui.selectable_value(
                            &mut self.escopo.projeto,
                            Some(p.id.0.clone()),
                            &p.nome,
                        )
                        .on_hover_text(&p.id.0);
                    }
                });
            ui.weak("em");
            egui::ComboBox::from_id_salt("ambientes")
                .selected_text(
                    self.escopo
                        .ambiente
                        .as_deref()
                        .unwrap_or("Todos os ambientes"),
                )
                .width(188.)
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut self.escopo.ambiente, None, "Todos os ambientes");
                    let ambiente = &app.preferencias.ambiente;
                    ui.selectable_value(
                        &mut self.escopo.ambiente,
                        Some(ambiente.clone()),
                        ambiente,
                    );
                });
        });
        if antes != self.escopo {
            self.confirmar_total = false;
        }
    }

    fn conteudo(&mut self, ui: &mut Ui, app: &mut EstadoApp, seletor: &mut Seletor) {
        ui.scope(|ui| {
            estilo_controles(ui);
            self.escopos(ui, app);
        });
        let antes = app.preferencias.ajustes(&self.escopo);
        let mut ajustes = antes.clone();
        let padroes = app.preferencias.resolver(&self.escopo);
        if let Some(erro) = &app.preferencias.erro {
            ui.colored_label(ui.visuals().error_fg_color, erro);
        }
        if self.escopo.projeto.is_none() {
            grupo(ui, "Novos projetos", |ui| {
                let mut pasta = padroes.pasta.clone();
                if linha(
                    ui,
                    "Adicionar projeto começa em",
                    "Deixe vazio para usar ~/ ao adicionar um projeto.",
                    ajustes.pasta.is_some(),
                    |ui| {
                        let campo = ui.add(
                            egui::TextEdit::singleline(&mut pasta)
                                .hint_text("~/")
                                .desired_width(250.),
                        );
                        visual::rotulo(&campo, "Pasta inicial de projetos");
                        if campo.changed() {
                            ajustes.pasta = Some(pasta.clone());
                        }
                    },
                ) {
                    ajustes.pasta = None;
                }
            });
        }
        grupo(ui, "Novas threads", |ui| {
            modelos(ui, seletor, &mut ajustes, &padroes);
            ui.separator();
            self.permissoes(ui, &mut ajustes, padroes.permissao);
            ui.separator();
            linha(
                ui,
                "Workspace",
                "Onde as novas threads começam.",
                false,
                |ui| {
                    ui.add(egui::Label::new("Checkout atual").selectable(false));
                },
            );
        });
        if ajustes != antes {
            app.preferencias.salvar(ajustes);
            app.atualizar_nova_thread();
            ui.ctx().request_repaint();
        }
    }

    fn permissoes(&mut self, ui: &mut Ui, ajustes: &mut Ajustes, atual: Permissao) {
        let nomes = [
            (Permissao::Padrao, "Padrão"),
            (Permissao::Leitura, "Somente leitura"),
            (Permissao::Edicao, "Editar projeto"),
            (Permissao::Total, "Acesso total"),
        ];
        let nome = nomes
            .iter()
            .find(|(p, _)| *p == atual)
            .map_or("Padrão", |(_, n)| *n);
        if linha(
            ui,
            "Permissões",
            "Permissões padrão para novas threads. Os projetos podem substituí-las.",
            ajustes.permissao.is_some(),
            |ui| {
                egui::ComboBox::from_id_salt("permissoes")
                    .selected_text(nome)
                    .width(158.)
                    .show_ui(ui, |ui| {
                        for (p, n) in nomes {
                            if ui.selectable_label(atual == p, n).clicked() {
                                self.confirmar_total = p == Permissao::Total;
                                if !self.confirmar_total {
                                    ajustes.permissao = Some(p);
                                }
                            }
                        }
                    });
            },
        ) {
            ajustes.permissao = None;
            self.confirmar_total = false;
        }
        if self.confirmar_total {
            ui.colored_label(
                ui.visuals().warn_fg_color,
                "Acesso total permite comandos e edições sem confirmação em novas threads.",
            );
            ui.horizontal(|ui| {
                if ui.button("Confirmar acesso total").clicked() {
                    ajustes.permissao = Some(Permissao::Total);
                    self.confirmar_total = false;
                }
                if ui.button("Cancelar").clicked() {
                    self.confirmar_total = false;
                }
            });
        }
    }
}

fn modelos(ui: &mut Ui, seletor: &mut Seletor, ajustes: &mut Ajustes, padroes: &Padroes) {
    for (titulo, rotulo, descricao, escolha, campo) in [
        (
            "Modelo",
            "Modelo padrão",
            "Modelo padrão para novas threads. Os projetos podem substituí-lo.",
            &padroes.principal,
            &mut ajustes.principal,
        ),
        (
            "Modelo alternativo",
            "Modelo alternativo",
            "Usado em novas threads quando o provedor do modelo padrão atinge o limite de uso.",
            &padroes.alternativo,
            &mut ajustes.alternativo,
        ),
    ] {
        if titulo == "Modelo alternativo" {
            ui.separator();
        }
        let mut novo = escolha.clone();
        if linha(ui, titulo, descricao, campo.is_some(), |ui| {
            seletor.configurar(ui, rotulo, &mut novo);
        }) {
            *campo = None;
        } else if novo != *escolha {
            *campo = Some(novo);
        }
    }
}

fn estilo(ui: &mut Ui) {
    for tipo in [egui::TextStyle::Body, egui::TextStyle::Button] {
        ui.style_mut()
            .text_styles
            .insert(tipo, egui::FontId::monospace(14.));
    }
    let fundo = ui.visuals().panel_fill;
    let texto = ui.visuals().text_color();
    ui.visuals_mut().weak_text_color = Some(fundo.lerp_to_gamma(texto, 0.72));
    ui.visuals_mut().selection.bg_fill = fundo.lerp_to_gamma(texto, 0.18);
}
fn estilo_controles(ui: &mut Ui) {
    let fundo = ui.visuals().panel_fill;
    let texto = ui.visuals().text_color();
    ui.spacing_mut().interact_size.y = 28.;
    let v = ui.visuals_mut();
    v.widgets.inactive.weak_bg_fill = fundo.lerp_to_gamma(texto, 0.12);
    v.widgets.inactive.bg_stroke = egui::Stroke::new(1_f32, fundo.lerp_to_gamma(texto, 0.35));
    v.extreme_bg_color = v.widgets.inactive.weak_bg_fill;
}

fn grupo(ui: &mut Ui, titulo: &str, conteudo: impl FnOnce(&mut Ui)) {
    ui.add_space(30.);
    ui.horizontal(|ui| {
        ui.add_space(8.);
        ui.label(RichText::new(titulo).strong().size(16.));
    });
    ui.add_space(10.);
    egui::Frame::group(ui.style())
        .corner_radius(10)
        .inner_margin(14)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            conteudo(ui);
        });
}

fn linha(
    ui: &mut Ui,
    titulo: &str,
    descricao: &str,
    redefinivel: bool,
    controle: impl FnOnce(&mut Ui),
) -> bool {
    let mut reset = false;
    let largura = ui.available_width();
    let compacto = largura < 610.;
    let mut texto = |ui: &mut Ui| {
        ui.horizontal(|ui| {
            ui.label(titulo);
            if redefinivel
                && Icone::Reabrir
                    .botao(ui, &format!("Restaurar {titulo}"))
                    .clicked()
            {
                reset = true;
            }
        });
        ui.add(egui::Label::new(RichText::new(descricao).size(12.).weak()).wrap());
    };
    ui.push_id(titulo, |ui| {
        if compacto {
            ui.vertical(texto);
            ui.horizontal_wrapped(|ui| {
                estilo_controles(ui);
                controle(ui);
            });
        } else {
            ui.allocate_ui_with_layout(
                vec2(largura, 48.),
                Layout::left_to_right(Align::Center),
                |ui| {
                    ui.allocate_ui_with_layout(
                        vec2(largura - 310., 42.),
                        Layout::top_down(Align::Min),
                        |ui| {
                            ui.set_width(largura - 310.);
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
    reset
}
