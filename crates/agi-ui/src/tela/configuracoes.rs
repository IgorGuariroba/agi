//! Configurações de novas Threads. O seletor não altera a conversa em andamento.
mod atalhos;
mod geral;
mod provedores;
use crate::atalhos::MapaAtalhos;
mod navegacao;
mod voz;
use super::{EstadoApp, Icone, modelos::Seletor, visual};
use crate::preferencias::{Ajustes, Escopo, Padroes};
use agi_protocolo::Permissao;
use eframe::egui::{self, Align, Layout, RichText, Ui, vec2};

pub(super) enum Destino {
    Atualizacoes,
}

#[derive(Debug, Default)]
pub(super) struct Painel {
    pub aberto: bool,
    pub arquivo_atalhos: Option<std::path::PathBuf>,
    editor: atalhos::Editor,
    voz: voz::PainelVoz,
    modelo_voz: super::modelo_voz::Modelo,
    pagina: &'static str,
    foco: Option<&'static str>,
    restaurar: bool,
    pub arquivo: Option<std::path::PathBuf>,
    erro: Option<String>,
    busca: String,
    escopo: Escopo,
    confirmar_total: bool,
    provedores: provedores::Pagina,
}

impl Painel {
    pub fn abrir_voz(&mut self) {
        self.aberto = true;
        self.pagina = "Voz";
    }

    /// Abre Configurações > Provedores com o Provedor `id` selecionado (o primeiro, sem `id`).
    pub fn abrir_provedores(&mut self, id: Option<&str>) {
        self.aberto = true;
        self.pagina = "Provedores";
        self.provedores.abrir(id);
    }

    /// Onde `agentes.json` guarda os Agentes ativados e as personalizações dos Provedores.
    pub fn usar_agentes(&mut self, arquivo: std::path::PathBuf) {
        self.provedores.usar_arquivo(arquivo);
    }

    /// Pasta dos executáveis dos Agentes no lugar do `PATH` (testes).
    pub fn usar_pasta_de_agentes(&mut self, pasta: std::path::PathBuf) {
        self.provedores.usar_pasta(pasta);
    }

    /// Pasta do modelo de voz local e, nos testes, a dos executáveis `uv` e `curl`.
    pub fn usar_voz_local(
        &mut self,
        pasta: std::path::PathBuf,
        executaveis: Option<std::path::PathBuf>,
    ) {
        self.modelo_voz.usar(pasta, executaveis);
    }

    pub fn voz_local_instalada(&self) -> bool {
        self.modelo_voz.instalado()
    }

    pub fn pasta_de_voz(&self) -> &std::path::Path {
        self.modelo_voz.pasta()
    }

    pub fn abrir_atalhos(&mut self) {
        self.aberto = true;
        self.pagina = "Atalhos de teclado";
    }

    pub fn atalhos_abertos(&self) -> bool {
        self.aberto && self.pagina == "Atalhos de teclado"
    }

    pub fn desenhar(
        &mut self,
        ctx: &egui::Context,
        app: &mut EstadoApp,
        seletor: &mut Seletor,
        mapa: &mut MapaAtalhos,
    ) -> Option<Destino> {
        if self.pagina.is_empty() {
            self.pagina = "Geral";
        }
        let antes = app.dispositivo.clone();
        let mut destino = None;
        let tam = (ctx.content_rect().size() - vec2(64., 80.)).min(vec2(1152., 948.));
        let largura = if tam.x < 850. { 169. } else { 240. };
        let frame = egui::Frame::window(&ctx.style())
            .fill(ctx.style().visuals.panel_fill)
            .inner_margin(0)
            .corner_radius(6)
            .stroke(egui::Stroke::new(1.5_f32, ctx.style().visuals.text_color()));
        let modal = egui::Modal::new(egui::Id::new("configuracoes"))
            .frame(frame)
            .show(ctx, |ui| {
                estilo(ui);
                ui.set_min_size(tam);
                ui.set_max_size(tam);
                ui.spacing_mut().item_spacing = vec2(0., 0.);
                ui.horizontal_top(|ui| {
                    ui.allocate_ui_with_layout(
                        vec2(largura, tam.y),
                        Layout::top_down(Align::Min),
                        |ui| {
                            egui::Frame::NONE.inner_margin(10).show(ui, |ui| {
                                ui.spacing_mut().item_spacing.x = 8.;
                                destino = self.lateral(ui, tam.y);
                            });
                        },
                    );
                    ui.add(egui::Separator::default().spacing(1.));
                    ui.vertical(|ui| {
                        ui.set_width(tam.x - largura - 2.);
                        ui.spacing_mut().item_spacing.x = 8.;
                        self.cabecalho(ui, app, mapa);
                        ui.add(egui::Separator::default().spacing(1.));
                        egui::ScrollArea::vertical()
                            .id_salt(("opcoes", self.pagina))
                            .max_height(tam.y - 49.)
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                egui::Frame::NONE
                                    .inner_margin(if tam.x < 850. {
                                        egui::Margin::same(12)
                                    } else {
                                        egui::Margin::symmetric(32, 26)
                                    })
                                    .show(ui, |ui| {
                                        ui.set_width(ui.available_width());
                                        ui.spacing_mut().item_spacing.y = 6.;
                                        if let Some(e) = &self.erro {
                                            ui.colored_label(ui.visuals().error_fg_color, e);
                                        }
                                        self.pagina_atual(ui, app, seletor, mapa);
                                    });
                            });
                    });
                });
            });
        let configurando = self.voz.aberta();
        self.voz.dialogo(ctx, &mut app.dispositivo.voz.provedor);
        if antes != app.dispositivo
            && let Some(p) = &self.arquivo
        {
            self.erro = app
                .dispositivo
                .salvar(p)
                .err()
                .map(|e| format!("Não foi possível salvar as preferências. {e}"));
        }
        if (!configurando && modal.should_close()) || destino.is_some() {
            self.aberto = false;
        }
        if !self.aberto {
            self.voz = voz::PainelVoz::default();
            self.pagina = "Geral";
            self.editor = atalhos::Editor::default();
            self.restaurar = false;
            self.foco = None;
            self.confirmar_total = false;
            self.busca.clear();
            self.provedores.fechar();
        }
        destino
    }

    fn cabecalho(&mut self, ui: &mut Ui, app: &mut EstadoApp, mapa: &mut MapaAtalhos) {
        ui.allocate_ui_with_layout(
            vec2(ui.available_width(), 48.),
            Layout::left_to_right(Align::Center),
            |ui| {
                ui.add_space(12.);
                ui.weak("Configurações  /");
                ui.label(self.pagina);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.add_space(6.);
                    if Icone::Limpar.botao(ui, "Fechar configurações").clicked() {
                        self.aberto = false;
                    }
                    if self.atalhos_abertos()
                        && Icone::Reabrir.botao(ui, "Restaurar padrões").clicked()
                    {
                        let resultado = app.preferencias.salvar_atalhos(
                            mapa,
                            self.arquivo_atalhos.as_deref(),
                            &self.escopo,
                            None,
                        );
                        self.editor.resultado(resultado, "Padrões restaurados.");
                    }
                    if matches!(self.pagina, "Geral" | "Aparência") {
                        let nome = if self.restaurar {
                            "Confirmar restauração"
                        } else {
                            "Restaurar padrões do dispositivo"
                        };
                        let texto = if ui.available_width() < 255. {
                            ""
                        } else {
                            nome
                        };
                        let botao = ui.add(
                            egui::Button::image_and_text(
                                Icone::Reabrir
                                    .imagem(13.)
                                    .tint(ui.visuals().weak_text_color()),
                                RichText::new(texto).size(12.),
                            )
                            .frame(false),
                        );
                        visual::rotulo(&botao, nome);
                        if botao.on_hover_text(nome).clicked() {
                            if self.restaurar {
                                app.dispositivo = crate::dispositivo::Dispositivo::default();
                            }
                            self.restaurar = !self.restaurar;
                        }
                    }
                });
            },
        );
    }

    fn pagina_atual(
        &mut self,
        ui: &mut Ui,
        app: &mut EstadoApp,
        seletor: &mut Seletor,
        mapa: &mut MapaAtalhos,
    ) {
        let foco = self.foco.take();
        ui.data_mut(|d| d.insert_temp(egui::Id::new("busca_configuracoes"), foco));
        match self.pagina {
            "Atalhos de teclado" => {
                ui.scope(|ui| {
                    estilo_controles(ui);
                    self.escopos(ui, app);
                });
                self.editor.mostrar(
                    ui,
                    mapa,
                    self.arquivo_atalhos.as_deref(),
                    &mut app.preferencias,
                    &self.escopo,
                );
            }
            "Voz" => self
                .voz
                .mostrar(ui, &mut app.dispositivo.voz, &mut self.modelo_voz),
            "Threads" => self.conteudo(ui, app, seletor),
            "Geral" => geral::mostrar(ui, app),
            "Aparência" => grupo(ui, "Interface", |ui| {
                ui.label("Escala da interface");
                ui.add(egui::Slider::new(&mut app.dispositivo.escala, 80..=140).suffix("%"));
                ui.checkbox(
                    &mut app.dispositivo.previa,
                    "Pré-visualizar threads ao passar o mouse",
                );
            }),
            "Chat" => {
                grupo(ui, "Conversas", |ui| {
                    ui.checkbox(&mut app.dispositivo.no_app, "Notificações no app");
                    ui.checkbox(
                        &mut app.dispositivo.confirmar_arquivo,
                        "Confirmação ao arquivar",
                    );
                });
                if ui.button("Configurar novas threads").clicked() {
                    self.pagina = "Threads";
                }
            }
            "Provedores" => self.provedores.mostrar(ui, &mut self.erro),
            "Projetos" => grupo(ui, "Projetos", |ui| {
                for p in &app.projetos {
                    if ui.button(&p.nome).on_hover_text(&p.id.0).clicked() {
                        self.escopo.projeto = Some(p.id.0.clone());
                        self.pagina = "Threads";
                    }
                }
            }),
            "Ambientes" => grupo(ui, "Ambiente local", |ui| {
                ui.label(&app.preferencias.ambiente);
                ui.weak(if app.conectado() {
                    "Conectado"
                } else {
                    "Desconectado"
                });
                if ui.button("Configurar threads deste ambiente").clicked() {
                    self.escopo.ambiente = Some(app.preferencias.ambiente.clone());
                    self.pagina = "Threads";
                }
            }),
            _ => grupo(ui, "AGI", |ui| {
                ui.label(format!("Versão {}", env!("CARGO_PKG_VERSION")));
                ui.collapsing("Licença dos ícones Lucide", |ui| {
                    ui.label(include_str!("../../assets/lucide/LICENSE"));
                });
            }),
        }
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
            let projeto = egui::ComboBox::from_id_salt("projetos")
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
            visual::rotulo(&projeto.response, "Projeto das configurações");
            ui.weak("em");
            let ambiente = egui::ComboBox::from_id_salt("ambientes")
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
            visual::rotulo(&ambiente.response, "Ambiente das configurações");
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
        grupo(ui, "Geração de texto", |ui| {
            let mut modelo = padroes.gerador.clone();
            if linha(
                ui,
                "Modelo de geração de texto",
                "Modelo usado para sugerir a próxima mensagem.",
                ajustes.gerador.is_some(),
                |ui| seletor.configurar(ui, "Modelo de geração de texto", &mut modelo),
            ) {
                ajustes.gerador = None;
            } else if modelo != padroes.gerador {
                ajustes.gerador = Some(modelo);
            }
            ui.separator();
            let mut ativar = padroes.sugerir;
            if linha(
                ui,
                "Sugerir próximo prompt",
                "Mostra uma sugestão no editor vazio. Tab aceita sem enviar. Cada sugestão envia parte do último pedido e da resposta ao modelo escolhido em uma requisição extra.",
                ajustes.sugerir.is_some(),
                |ui| {
                    ui.toggle_value(
                        &mut ativar,
                        if padroes.sugerir {
                            "Ativado"
                        } else {
                            "Desativado"
                        },
                    );
                },
            ) {
                ajustes.sugerir = None;
            } else if ativar != padroes.sugerir {
                ajustes.sugerir = Some(ativar);
            }
        });
        if ajustes != antes {
            app.preferencias.salvar(ajustes);
            app.atualizar_nova_thread();
            ui.ctx().request_repaint();
        }
    }

    fn permissoes(&mut self, ui: &mut Ui, ajustes: &mut Ajustes, atual: Permissao) {
        let nome = super::modelos::nome_permissao(atual);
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
                        for p in super::modelos::MODOS {
                            let n = super::modelos::nome_permissao(p);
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
    focar(
        ui,
        if titulo == "Modelo" {
            "Modelo padrão"
        } else {
            titulo
        },
    );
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

fn focar(ui: &Ui, nome: &str) {
    if ui.data(|d| {
        d.get_temp::<Option<&'static str>>(egui::Id::new("busca_configuracoes"))
            .flatten()
    }) == Some(nome)
    {
        ui.scroll_to_cursor(Some(Align::Min));
    }
}
