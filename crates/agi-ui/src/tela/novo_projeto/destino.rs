use super::{
    AppUi, Etapa, FocoPendente, Icone, Key, Modifiers, TransporteDaemon, barra_lateral, egui,
    janela, navegar, rodape, visual,
};
use crate::estado::{EstadoApp, ProjetoId};
use std::time::Duration;

#[derive(Debug, Default)]
pub(in crate::tela) struct DestinoThread {
    busca: String,
    indice: usize,
    navegando: bool,
}

impl<T: TransporteDaemon> AppUi<T> {
    pub(in crate::tela) fn selecionar_destino(&mut self, ctx: &egui::Context) {
        let Some(mut destino) = self.destino_thread.take() else {
            return;
        };
        let mut voltar = false;
        let modal = janela(ctx, "destino_thread", |ui| {
            let tecla = |k| ui.input_mut(|i| i.consume_key(Modifiers::NONE, k));
            voltar = destino.busca.is_empty() && tecla(Key::Backspace);
            if ui.input_mut(|i| i.consume_key(Modifiers::COMMAND | Modifiers::ALT, Key::N)) {
                return Some(ProjetoId::padrao());
            }
            let enter = tecla(Key::Enter);
            let cima = tecla(Key::ArrowUp);
            let baixo = tecla(Key::ArrowDown);
            ui.horizontal(|ui| {
                voltar |= Icone::Voltar.botao(ui, "Voltar aos comandos").clicked();
                ui.spacing_mut().item_spacing.x = 0.;
                let campo = ui.add(
                    egui::TextEdit::singleline(&mut destino.busca)
                        .frame(false)
                        .hint_text("Pesquisar...")
                        .desired_width(f32::INFINITY),
                );
                visual::rotulo(&campo, "Pesquisar projeto da nova thread");
                campo.request_focus();
                if campo.changed() {
                    destino.indice = 0;
                    destino.navegando = false;
                }
            });
            ui.add_space(14.);
            let escolha = egui::ScrollArea::vertical()
                .max_height(310.)
                .show(ui, |ui| {
                    destino.listar(ui, &self.estado, enter, cima, baixo)
                })
                .inner;
            rodape(ui, Etapa::Fontes);
            escolha
        });
        if let Some(id) = modal.inner {
            if self.estado.filtro_projeto.as_ref() != Some(&id) {
                self.estado.filtro_projeto = None;
            }
            self.estado.criar_thread_local(Some(id));
            self.foco_pendente = Some(FocoPendente::Compositor);
        } else if voltar {
            self.paleta = Some(String::new());
        } else if modal.should_close() {
            self.foco_pendente = Some(FocoPendente::Compositor);
        } else {
            self.destino_thread = Some(destino);
        }
    }

    pub(in crate::tela) fn confirmar_criacao(&mut self, ctx: &egui::Context) {
        let Some((pasta, inicio)) = &self.projeto_criado else {
            return;
        };
        let Some(restante) = Duration::from_secs(4).checked_sub(inicio.elapsed()) else {
            self.projeto_criado = None;
            return;
        };
        ctx.request_repaint_after(restante);
        let mut fechar = false;
        egui::Area::new(egui::Id::new("projeto_criado"))
            .order(egui::Order::Foreground)
            .anchor(egui::Align2::RIGHT_TOP, egui::vec2(-32., 84.))
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style())
                    .inner_margin(12)
                    .fill(ui.visuals().panel_fill)
                    .show(ui, |ui| {
                        ui.set_width((ctx.content_rect().width() - 90.).clamp(130., 334.));
                        ui.spacing_mut().item_spacing.y = 0.;
                        ui.horizontal(|ui| {
                            ui.add(
                                Icone::Confirmado
                                    .imagem(15.)
                                    .tint(egui::Color32::from_rgb(20, 196, 153)),
                            );
                            let nome = pasta.file_name().unwrap_or_default().to_string_lossy();
                            ui.add(egui::Label::new(format!("{nome} criado")).truncate());
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    fechar =
                                        Icone::Limpar.botao(ui, "Fechar confirmação").clicked();
                                },
                            );
                        });
                        ui.weak(pasta.display().to_string());
                    });
            });
        if fechar {
            self.projeto_criado = None;
        }
    }
}

impl DestinoThread {
    fn listar(
        &mut self,
        ui: &mut egui::Ui,
        app: &EstadoApp,
        enter: bool,
        cima: bool,
        baixo: bool,
    ) -> Option<ProjetoId> {
        let atual = app.thread_ativa().map(|t| &t.projeto);
        let local = ProjetoId::padrao();
        let filtro = self.busca.to_lowercase();
        let mut projetos: Vec<_> = app
            .projetos
            .iter()
            .filter(|p| p.id != local)
            .map(|p| (&p.id, app.nome_curto_projeto(&p.id), p.caminho.as_deref()))
            .chain(std::iter::once((&local, "Nenhum projeto", None)))
            .filter(|(_, nome, caminho)| {
                nome.to_lowercase().contains(&filtro)
                    || caminho.is_some_and(|p| p.to_string_lossy().to_lowercase().contains(&filtro))
            })
            .collect();
        projetos.sort_by_key(|(id, _, _)| (Some(*id) != atual, *id != &local));
        if projetos.is_empty() {
            ui.vertical_centered(|ui| {
                ui.add_space(24.);
                ui.weak("Nenhum comando, projeto ou thread correspondente.");
                ui.add_space(24.);
            });
            return None;
        }
        ui.weak("Projetos");
        ui.add_space(5.);
        ui.spacing_mut().item_spacing.y = 0.;
        self.navegando |= cima || baixo;
        navegar(&mut self.indice, projetos.len(), cima, baixo);
        let mut numero = 0;
        for (i, (id, nome, pasta)) in projetos.into_iter().enumerate() {
            let atalho = if id == &local {
                "Ctrl Alt N".to_owned()
            } else {
                numero += 1;
                if numero <= 9 {
                    format!("Ctrl {numero}")
                } else {
                    String::new()
                }
            };
            let direto = id != &local
                && numero <= 9
                && Key::from_name(&numero.to_string())
                    .is_some_and(|k| ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, k)));
            let prefixo = if Some(id) == atual { "Atual · " } else { "" };
            let detalhe = pasta.map(|p| format!("{prefixo}Local · {}", p.display()));
            let ativo = self.indice == i;
            let r = linha(
                ui,
                nome,
                detalhe.as_deref(),
                &atalho,
                ativo && self.navegando,
                id == &local,
            );
            if ativo && (cima || baixo) {
                r.scroll_to_me(None);
            }
            if r.clicked() || direto || (ativo && enter) {
                return Some(id.clone());
            }
        }
        None
    }
}

fn linha(
    ui: &mut egui::Ui,
    nome: &str,
    detalhe: Option<&str>,
    atalho: &str,
    ativo: bool,
    local: bool,
) -> egui::Response {
    let altura = if detalhe.is_some() { 48. } else { 32. };
    let (rect, r) = ui.allocate_exact_size(
        egui::vec2(ui.available_width(), altura),
        egui::Sense::click(),
    );
    r.ctx.accesskit_node_builder(r.id, |n| {
        n.set_role(egui::accesskit::Role::Button);
        n.set_label(nome);
    });
    if r.hovered() || ativo {
        ui.painter()
            .rect_filled(rect, 4., ui.visuals().faint_bg_color);
    }
    ui.scope_builder(
        egui::UiBuilder::new().max_rect(rect.shrink2(egui::vec2(6., 0.))),
        |ui| {
            ui.horizontal_centered(|ui| {
                if local {
                    Icone::SemProjeto.mostrar(ui);
                } else {
                    barra_lateral::desenhar_selo_projeto(ui, nome, 16., false);
                }
                ui.vertical(|ui| {
                    ui.add_space(6.);
                    ui.set_width((ui.available_width() - 98.).max(40.));
                    ui.add(egui::Label::new(egui::RichText::new(nome).size(14.)).truncate());
                    if let Some(detalhe) = detalhe {
                        ui.add(
                            egui::Label::new(egui::RichText::new(detalhe).weak().size(12.))
                                .truncate(),
                        );
                    }
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 4.;
                    for tecla in atalho.split_whitespace().rev() {
                        ui.label(
                            egui::RichText::new(tecla)
                                .weak()
                                .size(12.)
                                .background_color(ui.visuals().faint_bg_color),
                        );
                    }
                });
            });
        },
    );
    r
}
