//! Barra lateral esquerda estilo inbox (Sidebar V2).
//!
//! Layout de altura total inspirado na barra lateral do T3 Code:
//! - Cabeçalho com botão de recolher, marca, navegação voltar/avançar e selo do canal
//! - Linha de busca sem borda com menu popover de **Projetos** e botão de nova **Thread**
//! - Caixa de entrada principal com cartões ricos, ações rápidas ao passar o mouse,
//!   pré-visualização lateral e menu de contexto
//! - Prateleiras recolhíveis ancoradas na base (`Trabalhando`, `Adiadas` e `Concluídas`)
//! - Rodapé fixo com atalhos para Configurações, Mudanças no Projeto, Filtros, Uso e Atualizações

use crate::dispositivo::Ordem;
use std::path::PathBuf;

use agi_protocolo::{Agente, ThreadId};
use eframe::egui::{
    self, Color32, CornerRadius, Margin, Pos2, Rect, RichText, Sense, Stroke, Vec2,
};

use super::lucide::Icone;
use super::visual;
use crate::atalhos::{AcaoAtalho, MapaAtalhos};
use crate::estado::{
    EstadoApp, EstadoConexao, EstadoThread, FiltroEstado, ProjetoId, ProjetoResumo, SituacaoThread,
    agora_unix_s, formatar_duracao, formatar_tempo_relativo,
};

const PASSO_CONCLUIDAS: usize = 25;
const LIMITE_INICIAL_CONCLUIDAS: usize = 10;
const SEGUNDOS_ADIAR: u64 = 3_600;

/// Ação emitida pela barra lateral para o controlador principal [`super::AppUi`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum AcaoBarra {
    OcultarBarra,
    NovaThread { no_projeto_atual: bool },
    AbrirConfiguracoes,
    AlternarAmbiente,
    AbrirAtualizacoes,
    Reconectar,
    AdicionarProjeto,
    ProjetoAberto,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PopoverBarra {
    Projetos,
    Filtros,
    Uso,
}

#[derive(Debug)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "Uma flag por prateleira da barra lateral."
)]
struct PrateleirasAbertas {
    trabalhando: bool,
    adiadas: bool,
    importadas: bool,
    concluidas: bool,
}

impl Default for PrateleirasAbertas {
    fn default() -> Self {
        Self {
            trabalhando: true,
            adiadas: false,
            importadas: true,
            concluidas: false,
        }
    }
}

/// Estado efêmero de UI da barra lateral (menus abertos, seções recolhíveis, renomeação).
#[derive(Debug)]
pub(super) struct BarraLateral {
    popover: Option<PopoverBarra>,
    focar_busca_projetos: bool,
    busca_projetos: String,
    caminho_novo_projeto: String,
    prateleiras: PrateleirasAbertas,
    limite_concluidas: usize,
    renomeando: Option<(ThreadId, String)>,
    nome_ambiente: String,
    ancora_projetos: Option<Rect>,
    ancora_filtros: Option<Rect>,
    ancora_uso: Option<Rect>,
    pub(super) indicador: super::atualizacoes::Indicador,
}

impl Default for BarraLateral {
    fn default() -> Self {
        Self {
            popover: None,
            focar_busca_projetos: false,
            busca_projetos: String::new(),
            caminho_novo_projeto: String::new(),
            prateleiras: PrateleirasAbertas::default(),
            limite_concluidas: LIMITE_INICIAL_CONCLUIDAS,
            renomeando: None,
            nome_ambiente: detectar_nome_ambiente(),
            ancora_projetos: None,
            ancora_filtros: None,
            ancora_uso: None,
            indicador: super::atualizacoes::Indicador::default(),
        }
    }
}

#[derive(Clone)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "Propriedades independentes do cartão e da preferência de confirmação."
)]
struct ResumoCartao {
    confirmar_arquivo: bool,
    id: ThreadId,
    projeto_id: ProjetoId,
    projeto_curto: String,
    projeto_caminho: Option<PathBuf>,
    titulo: String,
    situacao: SituacaoThread,
    limitada: bool,
    pendentes: usize,
    pergunta: bool,
    agente: Option<Agente>,
    ultima_atividade_unix_s: u64,
    turno_iniciado_unix_s: Option<u64>,
    concluida: bool,
    adiada: bool,
}

enum AcaoCartao {
    Selecionar(ThreadId),
    Concluir(ThreadId),
    Reabrir(ThreadId),
    Adiar(ThreadId),
    IniciarRenomear(ThreadId, String),
    MoverProjeto(ThreadId, ProjetoId),
    Arquivar(ThreadId),
    CopiarTexto(String),
}

struct PreviaCartao {
    cartao: ResumoCartao,
    y_topo: f32,
}

impl BarraLateral {
    pub(super) fn alternar_uso(&mut self) {
        self.alternar_popover(PopoverBarra::Uso);
    }
    fn alternar_popover(&mut self, alvo: PopoverBarra) {
        self.popover = if self.popover == Some(alvo) {
            None
        } else {
            Some(alvo)
        };
    }

    /// Desenha o painel lateral esquerdo completo e seus popovers auxiliares.
    pub(super) fn desenhar(
        &mut self,
        ctx: &egui::Context,
        estado: &mut EstadoApp,
        atalhos: &MapaAtalhos,
        focar_busca: &mut bool,
        ambiente_aberto: bool,
    ) -> Vec<AcaoBarra> {
        let mut acoes = Vec::new();
        let agora_s = agora_unix_s();
        let mut acoes_cartao: Vec<AcaoCartao> = Vec::new();
        let mut previa_hover: Option<PreviaCartao> = None;

        let projetos_snapshot = estado.projetos.clone();

        let largura_max = (ctx.content_rect().width() * 0.35).max(240.0);
        let borda = Stroke::new(
            1.0_f32,
            ctx.style().visuals.widgets.noninteractive.bg_stroke.color,
        );

        let resp_painel = egui::SidePanel::left("barra_lateral")
            .default_width(248.0)
            .min_width(220.0)
            .max_width(largura_max)
            .show_separator_line(false)
            .frame(
                egui::Frame::NONE
                    .fill(ctx.style().visuals.window_fill)
                    .stroke(borda),
            )
            .show(ctx, |ui| {
                egui::TopBottomPanel::top("topo_barra_lateral")
                    .show_separator_line(false)
                    .frame(egui::Frame::NONE)
                    .show_inside(ui, |ui| {
                        desenhar_cabecalho(ui, estado, atalhos, &mut acoes);
                        self.desenhar_linha_busca(ui, estado, atalhos, focar_busca, &mut acoes);
                        desenhar_chips_filtros(ui, estado);
                    });

                egui::TopBottomPanel::bottom("rodape_barra_lateral")
                    .show_separator_line(false)
                    .exact_height(46.0)
                    .frame(egui::Frame::NONE.inner_margin(Margin::symmetric(8, 4)))
                    .show_inside(ui, |ui| {
                        self.desenhar_rodape(ui, estado, ambiente_aberto, &mut acoes);
                    });

                let altura_prateleiras = (ctx.content_rect().height() * 0.52).max(140.0);
                egui::TopBottomPanel::bottom("prateleiras_barra_lateral")
                    .show_separator_line(false)
                    .max_height(altura_prateleiras)
                    .frame(egui::Frame::NONE.inner_margin(Margin::symmetric(8, 2)))
                    .show_inside(ui, |ui| {
                        self.desenhar_prateleiras(
                            ui,
                            estado,
                            &projetos_snapshot,
                            agora_s,
                            &mut acoes_cartao,
                            &mut previa_hover,
                        );
                    });

                egui::CentralPanel::default()
                    .frame(egui::Frame::NONE.inner_margin(Margin::symmetric(8, 4)))
                    .show_inside(ui, |ui| {
                        self.desenhar_caixa_entrada(
                            ui,
                            estado,
                            &projetos_snapshot,
                            agora_s,
                            &mut acoes_cartao,
                            &mut previa_hover,
                        );
                    });
            });

        let x_borda_direita = resp_painel.response.rect.right();
        if let Some(previa) = previa_hover
            && estado.dispositivo.previa
            && self.popover.is_none()
            && self.renomeando.is_none()
            && !egui::Popup::is_any_open(ctx)
        {
            self.desenhar_previa_cartao(ctx, &previa, x_borda_direita);
        }

        match self.popover {
            Some(PopoverBarra::Projetos) => self.desenhar_popover_projetos(ctx, estado, &mut acoes),
            Some(PopoverBarra::Filtros) => self.desenhar_popover_filtros(ctx, estado, &mut acoes),
            Some(PopoverBarra::Uso) => self.desenhar_popover_uso(ctx, estado),
            None => {}
        }
        if self.renomeando.is_some() {
            self.desenhar_modal_renomear(ctx, estado);
        }

        self.aplicar_acoes_cartao(ctx, estado, acoes_cartao);
        acoes
    }

    fn desenhar_linha_busca(
        &mut self,
        ui: &mut egui::Ui,
        estado: &mut EstadoApp,
        atalhos: &MapaAtalhos,
        focar_busca: &mut bool,
        acoes: &mut Vec<AcaoBarra>,
    ) {
        egui::Frame::NONE
            .inner_margin(Margin {left:15,right:8,top:4,bottom:4})
            .show(ui, |ui| {
                ui.allocate_ui_with_layout(
                    Vec2::new(ui.available_width(), 28.0),
                    egui::Layout::left_to_right(egui::Align::Center),
                    |ui| {
                        ui.spacing_mut().item_spacing.x = 0.;
                        Icone::Busca.mostrar(ui);
                        ui.add_space(5.);

                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let resp_nova = ui.add(egui::Button::image(Icone::Nova.imagem(16.))
                                .image_tint_follows_text_color(true)
                                .frame_when_inactive(false)
                                .min_size(Vec2::splat(28.)))
                                .on_hover_text(format!(
                                    "Nova thread ({})\nNova thread no projeto atual:\nShift+clique ({})",
                                    atalhos.combinacao(AcaoAtalho::NovaAlternativa),
                                    atalhos.combinacao(AcaoAtalho::NovaLocal)
                                ));
                            visual::rotulo(&resp_nova, "Nova conversa");
                            if resp_nova.clicked() {
                                let shift = ui.input(|i| i.modifiers.shift);
                                acoes.push(AcaoBarra::NovaThread {
                                    no_projeto_atual: shift,
                                });
                            }

                            let proj_aberto = self.popover == Some(PopoverBarra::Projetos);
                            let icone_proj = Icone::PastaFechada;
                            let resp_proj = icone_proj.controle(
                                ui,
                                "Projetos",
                                true,
                                proj_aberto || estado.filtro_projeto.is_some(),
                            );
                            self.ancora_projetos = Some(resp_proj.rect);
                            if resp_proj.clicked() {
                                self.alternar_popover(PopoverBarra::Projetos);
                                if self.popover.is_some() {
                                    self.busca_projetos.clear();
                                    self.focar_busca_projetos = true;
                                }
                            }

                            if !estado.busca.is_empty()
                                && Icone::Limpar.botao(ui, "Limpar").clicked()
                            {
                                estado.busca.clear();
                            }

                            let largura = ui.available_width().max(60.0);
                            let resp_busca = ui.add(
                                egui::TextEdit::singleline(&mut estado.busca)
                                    .id_salt("busca_threads")
                                    .frame(false)
                                    .font(egui::FontId::monospace(14.))
                                    .hint_text("Pesquisar")
                                    .desired_width(largura),
                            );
                            visual::rotulo(&resp_busca, "Buscar threads");
                            if *focar_busca {
                                resp_busca.request_focus();
                                *focar_busca = false;
                            }
                        });
                    },
                );
            });
    }

    fn desenhar_caixa_entrada(
        &self,
        ui: &mut egui::Ui,
        estado: &EstadoApp,
        projetos: &[ProjetoResumo],
        agora_s: u64,
        acoes_cartao: &mut Vec<AcaoCartao>,
        previa_hover: &mut Option<PreviaCartao>,
    ) {
        let cartoes: Vec<ResumoCartao> = estado
            .threads_entrada(agora_s)
            .into_iter()
            .filter(|t| {
                t.ultima_atividade_seq.0 != 0
                    || t.titulo.is_some()
                    || !t.turnos.is_empty()
                    || !t.rascunho.is_empty()
                    || !t.anexos.is_empty()
                    || !t.fila.is_empty()
                    || t.envio.is_some()
            })
            .map(|t| montar_resumo(estado, t, agora_s))
            .collect();
        let ativa = estado.thread_ativa.as_ref();
        let tem_filtro = !estado.busca.trim().is_empty()
            || estado.filtro_projeto.is_some()
            || estado.filtro_estado != FiltroEstado::Todas;
        let sem_prateleiras =
            estado.threads_trabalhando().is_empty() && estado.threads_concluidas().is_empty();

        egui::ScrollArea::vertical()
            .id_salt("lista_threads_entrada")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                if cartoes.is_empty() {
                    if tem_filtro
                        && sem_prateleiras
                        && estado
                            .threads
                            .values()
                            .any(|t| t.ultima_atividade_seq.0 != 0 || t.titulo.is_some())
                    {
                        ui.add_space(12.0);
                        ui.horizontal(|ui| {
                            ui.add_space(6.0);
                            ui.weak("Nenhuma conversa encontrada");
                        });
                    }
                    return;
                }
                ui.spacing_mut().item_spacing.y = 6.0;
                for cartao in &cartoes {
                    self.desenhar_cartao_thread(
                        ui,
                        cartao,
                        ativa == Some(&cartao.id),
                        projetos,
                        agora_s,
                        acoes_cartao,
                        previa_hover,
                    );
                }
            });
    }

    fn desenhar_prateleiras(
        &mut self,
        ui: &mut egui::Ui,
        estado: &EstadoApp,
        projetos: &[ProjetoResumo],
        agora_s: u64,
        acoes_cartao: &mut Vec<AcaoCartao>,
        previa_hover: &mut Option<PreviaCartao>,
    ) {
        let trabalhando: Vec<ResumoCartao> = estado
            .threads_trabalhando()
            .into_iter()
            .map(|t| montar_resumo(estado, t, agora_s))
            .collect();
        let adiadas: Vec<ResumoCartao> = estado
            .threads_adiadas(agora_s)
            .into_iter()
            .map(|t| montar_resumo(estado, t, agora_s))
            .collect();
        let importadas: Vec<ResumoCartao> = estado
            .threads_importadas()
            .into_iter()
            .map(|t| montar_resumo(estado, t, agora_s))
            .collect();
        let concluidas: Vec<ResumoCartao> = estado
            .threads_concluidas()
            .into_iter()
            .map(|t| montar_resumo(estado, t, agora_s))
            .collect();
        let ativa = estado.thread_ativa.as_ref();

        ui.spacing_mut().item_spacing.y = 4.0;

        if !trabalhando.is_empty() {
            if cabecalho_prateleira(
                ui,
                "Trabalhando",
                trabalhando.len(),
                self.prateleiras.trabalhando,
            ) {
                self.prateleiras.trabalhando = !self.prateleiras.trabalhando;
            }
            if self.prateleiras.trabalhando {
                if trabalhando.len() <= 2 {
                    for cartao in &trabalhando {
                        self.desenhar_cartao_thread(
                            ui,
                            cartao,
                            ativa == Some(&cartao.id),
                            projetos,
                            agora_s,
                            acoes_cartao,
                            previa_hover,
                        );
                    }
                } else {
                    egui::ScrollArea::vertical()
                        .id_salt("scroll_trabalhando")
                        .max_height(190.0)
                        .min_scrolled_height(140.0)
                        .auto_shrink([false, true])
                        .show(ui, |ui| {
                            for cartao in &trabalhando {
                                self.desenhar_cartao_thread(
                                    ui,
                                    cartao,
                                    ativa == Some(&cartao.id),
                                    projetos,
                                    agora_s,
                                    acoes_cartao,
                                    previa_hover,
                                );
                            }
                        });
                }
            }
            ui.add_space(4.0);
        }

        if !adiadas.is_empty() {
            if cabecalho_prateleira(ui, "Adiadas", adiadas.len(), self.prateleiras.adiadas) {
                self.prateleiras.adiadas = !self.prateleiras.adiadas;
            }
            if self.prateleiras.adiadas {
                for cartao in &adiadas {
                    desenhar_linha_compacta(
                        ui,
                        cartao,
                        ativa == Some(&cartao.id),
                        projetos,
                        agora_s,
                        acoes_cartao,
                    );
                }
            }
            ui.add_space(4.0);
        }

        self.desenhar_secao_importadas(ui, &importadas, ativa, projetos, agora_s, acoes_cartao);

        self.desenhar_secao_concluidas(ui, &concluidas, ativa, projetos, agora_s, acoes_cartao);
    }

    /// Grupo `Importadas` com a contagem das Threads trazidas do histórico (casca.44).
    fn desenhar_secao_importadas(
        &mut self,
        ui: &mut egui::Ui,
        importadas: &[ResumoCartao],
        ativa: Option<&ThreadId>,
        projetos: &[ProjetoResumo],
        agora_s: u64,
        acoes_cartao: &mut Vec<AcaoCartao>,
    ) {
        if importadas.is_empty() {
            return;
        }
        if cabecalho_prateleira(
            ui,
            "Importadas",
            importadas.len(),
            self.prateleiras.importadas,
        ) {
            self.prateleiras.importadas = !self.prateleiras.importadas;
        }
        if self.prateleiras.importadas {
            for cartao in importadas {
                desenhar_linha_compacta(
                    ui,
                    cartao,
                    ativa == Some(&cartao.id),
                    projetos,
                    agora_s,
                    acoes_cartao,
                );
            }
        }
        ui.add_space(4.0);
    }

    fn desenhar_secao_concluidas(
        &mut self,
        ui: &mut egui::Ui,
        concluidas: &[ResumoCartao],
        ativa: Option<&ThreadId>,
        projetos: &[ProjetoResumo],
        agora_s: u64,
        acoes_cartao: &mut Vec<AcaoCartao>,
    ) {
        if cabecalho_prateleira(
            ui,
            "Concluídas",
            concluidas.len(),
            self.prateleiras.concluidas,
        ) {
            self.prateleiras.concluidas = !self.prateleiras.concluidas;
            if !self.prateleiras.concluidas {
                self.limite_concluidas = LIMITE_INICIAL_CONCLUIDAS;
            }
        }
        if !self.prateleiras.concluidas {
            return;
        }
        if concluidas.is_empty() {
            ui.horizontal(|ui| {
                ui.add_space(6.0);
                ui.weak(RichText::new("Nenhuma Thread concluída").small());
            });
            return;
        }
        let tem_mais = concluidas.len() > self.limite_concluidas;
        let reserva_botao = if tem_mais { 38.0 } else { 4.0 };
        let visiveis = concluidas.len().min(self.limite_concluidas);
        #[allow(clippy::cast_precision_loss)]
        let desejada = (visiveis.min(10) as f32) * 28.0;
        let limite_altura = (ui.available_height() - reserva_botao).clamp(48.0, 260.0);
        let altura_lista = desejada.clamp(28.0, limite_altura);
        egui::ScrollArea::vertical()
            .id_salt("scroll_concluidas")
            .max_height(limite_altura)
            .min_scrolled_height(altura_lista)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                for cartao in concluidas.iter().take(self.limite_concluidas) {
                    desenhar_linha_compacta(
                        ui,
                        cartao,
                        ativa == Some(&cartao.id),
                        projetos,
                        agora_s,
                        acoes_cartao,
                    );
                }
            });
        if tem_mais {
            let prox = (concluidas.len() - self.limite_concluidas).min(PASSO_CONCLUIDAS);
            ui.add_space(4.0);
            let botao = egui::Button::image_and_text(
                Icone::SetaBaixo.imagem(13.0),
                RichText::new(format!("Mostrar mais {prox}"))
                    .size(12.0)
                    .color(ui.visuals().weak_text_color()),
            )
            .image_tint_follows_text_color(true)
            .fill(ui.visuals().faint_bg_color)
            .corner_radius(CornerRadius::same(6))
            .min_size(Vec2::new(ui.available_width(), 28.0));
            if ui.add(botao).clicked() {
                self.limite_concluidas += PASSO_CONCLUIDAS;
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn desenhar_cartao_thread(
        &self,
        ui: &mut egui::Ui,
        cartao: &ResumoCartao,
        selecionada: bool,
        projetos: &[ProjetoResumo],
        agora_s: u64,
        acoes_cartao: &mut Vec<AcaoCartao>,
        previa_hover: &mut Option<PreviaCartao>,
    ) {
        ui.push_id(("cartao_thread", &cartao.id.0), |ui| {
            let id_hover = ui.make_persistent_id("hover_previo");
            let id_rect = ui.make_persistent_id("rect_previo");
            let estava_hover = ui
                .ctx()
                .data(|d| d.get_temp::<bool>(id_hover).unwrap_or(false));
            let rect_previo = ui.ctx().data(|d| d.get_temp::<Rect>(id_rect));
            let resp_fundo_previo = rect_previo
                .map(|r| ui.interact(r, ui.make_persistent_id("interacao_cartao"), Sense::click()));

            let preenchimento = if selecionada {
                ui.visuals().widgets.active.bg_fill
            } else if estava_hover {
                ui.visuals().widgets.hovered.bg_fill
            } else {
                Color32::TRANSPARENT
            };
            let borda = if selecionada {
                Stroke::new(1.0_f32, ui.visuals().window_stroke.color)
            } else {
                Stroke::NONE
            };

            let mut clicou_interno = false;
            let quadro = egui::Frame::NONE
                .fill(preenchimento)
                .stroke(borda)
                .corner_radius(CornerRadius::same(8))
                .inner_margin(Margin::symmetric(10, 8))
                .show(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    ui.spacing_mut().item_spacing.y = 4.0;
                    clicou_interno |= desenhar_corpo_cartao(
                        ui,
                        cartao,
                        &self.nome_ambiente,
                        estava_hover,
                        agora_s,
                        acoes_cartao,
                    );
                });

            let rect = quadro.response.rect;
            ui.ctx().data_mut(|d| d.insert_temp(id_rect, rect));
            let hover_agora = ui
                .ctx()
                .pointer_hover_pos()
                .is_some_and(|p| rect.contains(p));
            ui.ctx().data_mut(|d| d.insert_temp(id_hover, hover_agora));

            if hover_agora {
                *previa_hover = Some(PreviaCartao {
                    cartao: cartao.clone(),
                    y_topo: rect.top(),
                });
            }
            if let Some(resp_fundo) = resp_fundo_previo {
                if resp_fundo.clicked() && !clicou_interno {
                    acoes_cartao.push(AcaoCartao::Selecionar(cartao.id.clone()));
                }
                resp_fundo.context_menu(|ui| {
                    menu_contexto_thread(ui, cartao, projetos, acoes_cartao);
                });
            }
        });
    }

    fn desenhar_rodape(
        &mut self,
        ui: &mut egui::Ui,
        estado: &EstadoApp,
        ambiente_aberto: bool,
        acoes: &mut Vec<AcaoBarra>,
    ) {
        ui.horizontal_centered(|ui| {
            ui.spacing_mut().item_spacing.x = 10.0;

            if Icone::Configuracao
                .controle(ui, "Configurações", true, false)
                .on_hover_text("Configurações e atalhos")
                .clicked()
            {
                acoes.push(AcaoBarra::AbrirConfiguracoes);
            }

            if estado.dispositivo.navegacao[0]
                && Icone::PullRequest
                    .controle(ui, "Mudanças no Projeto", true, ambiente_aberto)
                    .clicked()
            {
                acoes.push(AcaoBarra::AlternarAmbiente);
            }

            if estado.dispositivo.navegacao[1] {
                let filtro_ativo = estado.filtro_estado != FiltroEstado::Todas
                    || estado.contar_por_filtro(FiltroEstado::AguardandoAprovacao) > 0;
                let resp_filtros = Icone::CirculoPonto.controle(
                    ui,
                    "Filtros de estado",
                    true,
                    self.popover == Some(PopoverBarra::Filtros) || filtro_ativo,
                );
                self.ancora_filtros = Some(resp_filtros.rect);
                if resp_filtros.clicked() {
                    self.alternar_popover(PopoverBarra::Filtros);
                }
            }
            if estado.dispositivo.navegacao[2] {
                let resp_uso =
                    Icone::Uso.controle(ui, "Uso", true, self.popover == Some(PopoverBarra::Uso));
                self.ancora_uso = Some(resp_uso.rect);
                if resp_uso.clicked() {
                    self.alternar_popover(PopoverBarra::Uso);
                }
            }

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if self.indicador.botao(ui) {
                    acoes.push(AcaoBarra::AbrirAtualizacoes);
                }
            });
        });
    }

    fn desenhar_previa_cartao(
        &self,
        ctx: &egui::Context,
        previa: &PreviaCartao,
        x_borda_direita: f32,
    ) {
        let pos_y = previa
            .y_topo
            .min((ctx.content_rect().bottom() - 140.0).max(8.0));
        egui::Area::new(egui::Id::new("previa_cartao_barra"))
            .fixed_pos(Pos2::new(x_borda_direita + 8.0, pos_y))
            .order(egui::Order::Tooltip)
            .interactable(false)
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style())
                    .fill(ui.visuals().window_fill)
                    .stroke(ui.visuals().window_stroke)
                    .corner_radius(CornerRadius::same(8))
                    .inner_margin(Margin::same(12))
                    .show(ui, |ui| {
                        ui.set_max_width(280.0);
                        ui.spacing_mut().item_spacing.y = 6.0;
                        ui.label(RichText::new(&previa.cartao.titulo).strong().size(13.0));
                        ui.horizontal(|ui| {
                            desenhar_selo_projeto(ui, &previa.cartao.projeto_curto, 16.0, false);
                            ui.label(
                                RichText::new(&previa.cartao.projeto_curto)
                                    .size(12.0)
                                    .color(ui.visuals().weak_text_color()),
                            );
                        });
                        ui.horizontal(|ui| {
                            ui.add(
                                Icone::Computador
                                    .imagem(13.0)
                                    .tint(ui.visuals().weak_text_color()),
                            );
                            ui.label(
                                RichText::new(&self.nome_ambiente)
                                    .size(12.0)
                                    .color(ui.visuals().weak_text_color()),
                            );
                        });
                        if let Some(caminho) = &previa.cartao.projeto_caminho {
                            ui.horizontal(|ui| {
                                ui.add(
                                    Icone::Git.imagem(13.0).tint(ui.visuals().weak_text_color()),
                                );
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(caminho.display().to_string())
                                            .size(11.5)
                                            .color(ui.visuals().weak_text_color()),
                                    )
                                    .truncate(),
                                );
                            });
                        }
                        ui.horizontal(|ui| {
                            desenhar_selo_agente(ui, previa.cartao.agente);
                            let rotulo_agente = match previa.cartao.agente {
                                None => "Agente padrão",
                                Some(Agente::Claude) => "Claude",
                                Some(Agente::Codex) => "Codex",
                            };
                            ui.label(
                                RichText::new(format!(
                                    "{rotulo_agente} · {}",
                                    previa.cartao.situacao.rotulo()
                                ))
                                .size(11.5)
                                .color(ui.visuals().weak_text_color()),
                            );
                        });
                    });
            });
    }

    fn desenhar_popover_projetos(
        &mut self,
        ctx: &egui::Context,
        estado: &mut EstadoApp,
        acoes: &mut Vec<AcaoBarra>,
    ) {
        let ancora = self
            .ancora_projetos
            .unwrap_or_else(|| Rect::from_min_size(Pos2::new(180.0, 72.0), Vec2::splat(26.0)));
        let pos = Pos2::new(
            ancora
                .left()
                .min(ctx.content_rect().width() - 296.0)
                .max(8.0),
            ancora.bottom() + 4.0,
        );
        let mut fechar = false;

        let resp = egui::Area::new(egui::Id::new("popover_projetos"))
            .fixed_pos(pos)
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style())
                    .fill(ui.visuals().panel_fill)
                    .stroke(ui.visuals().widgets.noninteractive.bg_stroke)
                    .corner_radius(CornerRadius::same(6))
                    .inner_margin(Margin::same(6))
                    .show(ui, |ui| {
                        ui.set_width(274.0);
                        ui.style_mut()
                            .text_styles
                            .insert(egui::TextStyle::Button, egui::FontId::monospace(14.));
                        ui.spacing_mut().item_spacing.y = 0.0;
                        fechar = self.conteudo_popover_projetos(ui, estado, acoes);
                    });
            });

        if fechar || clicou_fora(ctx, resp.response.rect, self.ancora_projetos) {
            self.popover = None;
        }
    }

    fn conteudo_popover_projetos(
        &mut self,
        ui: &mut egui::Ui,
        estado: &mut EstadoApp,
        acoes: &mut Vec<AcaoBarra>,
    ) -> bool {
        let mut fechar = false;
        ui.horizontal(|ui| {
            ui.set_height(36.);
            ui.add_space(5.);
            ui.spacing_mut().item_spacing.x = 2.;
            Icone::Busca.mostrar(ui);
            let resp_busca = ui.add(
                egui::TextEdit::singleline(&mut self.busca_projetos)
                    .id(egui::Id::new("busca_projetos_popover"))
                    .frame(false)
                    .font(egui::FontId::monospace(14.))
                    .hint_text("Pesquisar projetos...")
                    .desired_width(ui.available_width()),
            );
            visual::rotulo(&resp_busca, "Pesquisar projetos");
            if self.focar_busca_projetos && !ui.is_sizing_pass() {
                resp_busca.request_focus();
                self.focar_busca_projetos = false;
            }
        });
        let (linha, _) =
            ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.), Sense::hover());
        let linha = linha.shrink2(egui::vec2(6., 0.));
        ui.painter()
            .rect_filled(linha, 0., ui.visuals().hyperlink_color);
        ui.add_space(4.);

        let resp_add = ui.add(
            egui::Button::image_and_text(Icone::PastaNova.imagem(15.0), "Adicionar projeto")
                .image_tint_follows_text_color(true)
                .frame_when_inactive(false)
                .min_size(Vec2::new(0., 32.0)),
        );
        if resp_add.clicked() {
            acoes.push(AcaoBarra::AdicionarProjeto);
            return true;
        }

        if item_menu_projeto(
            ui,
            None,
            "Todos os projetos",
            estado.filtro_projeto.is_none(),
        ) {
            estado.filtro_projeto = None;
            fechar = true;
        }

        if let Some(id) = self.lista_projetos(ui, estado) {
            estado.filtro_projeto = Some(id);
            fechar = true;
        }
        fechar
    }

    fn lista_projetos(&self, ui: &mut egui::Ui, estado: &EstadoApp) -> Option<ProjetoId> {
        let filtro = self.busca_projetos.trim().to_lowercase();
        let mut escolha = None;
        let local = ProjetoId::padrao();
        let mut projetos: Vec<_> = estado.projetos.iter().collect();

        match estado.dispositivo.ordem {
            Ordem::Criacao => (),
            Ordem::Manual => projetos.sort_by_key(|p| {
                estado
                    .dispositivo
                    .manual
                    .iter()
                    .position(|v| *v == p.id.0)
                    .unwrap_or(usize::MAX)
            }),
            Ordem::Recente => projetos.sort_by_key(|p| {
                std::cmp::Reverse(
                    estado
                        .threads
                        .values()
                        .filter(|t| t.projeto == p.id)
                        .map(|t| t.ultima_atividade_seq.0)
                        .max()
                        .unwrap_or(0),
                )
            }),
        }
        if estado.dispositivo.ordem != Ordem::Manual {
            projetos.sort_by_key(|p| p.id == local);
        }
        egui::ScrollArea::vertical()
            .id_salt("lista_projetos_popover")
            .min_scrolled_height(248.)
            .max_height(248.)
            .show(ui, |ui| {
                let mut encontrou = false;
                for proj in projetos {
                    let curto = if proj.id == local {
                        "Nenhum projeto"
                    } else {
                        estado.nome_curto_projeto(&proj.id)
                    };
                    if !filtro.is_empty()
                        && !curto.to_lowercase().contains(&filtro)
                        && !proj.nome.to_lowercase().contains(&filtro)
                    {
                        continue;
                    }
                    encontrou = true;
                    let selecionado = estado.filtro_projeto.as_ref() == Some(&proj.id);
                    if item_menu_projeto(ui, Some(curto), curto, selecionado) {
                        escolha = Some(proj.id.clone());
                    }
                }
                if !encontrou && !filtro.is_empty() {
                    ui.weak("Nenhum projeto encontrado");
                }
            });
        escolha
    }

    pub(super) fn form_adicionar_projeto(
        &mut self,
        ui: &mut egui::Ui,
        estado: &mut EstadoApp,
        acoes: &mut Vec<AcaoBarra>,
    ) -> bool {
        let Some(pasta) = self.escolher_pasta(ui, estado, "Abrir em nova Thread") else {
            return false;
        };
        estado.abrir_projeto(pasta);
        acoes.push(AcaoBarra::ProjetoAberto);
        true
    }
    pub(super) fn escolher_pasta(
        &mut self,
        ui: &mut egui::Ui,
        estado: &mut EstadoApp,
        rotulo: &str,
    ) -> Option<PathBuf> {
        let mut escolha = None;
        let inicio = estado.padroes(None).pasta;
        let inicio = if inicio.is_empty() { "~/" } else { &inicio };
        let home = std::env::var("HOME").unwrap_or_default();
        let base = inicio
            .strip_prefix("~/")
            .map_or_else(|| PathBuf::from(inicio), |p| PathBuf::from(&home).join(p));
        egui::Frame::NONE
            .fill(ui.visuals().faint_bg_color)
            .corner_radius(CornerRadius::same(6))
            .inner_margin(Margin::same(6))
            .show(ui, |ui| {
                let campo = ui.add(
                    egui::TextEdit::singleline(&mut self.caminho_novo_projeto)
                        .hint_text(inicio)
                        .desired_width(ui.available_width()),
                );
                visual::rotulo(&campo, "Caminho do projeto");
                let enter = campo.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                if ui.button(rotulo).clicked() || enter {
                    let caminho = self.caminho_novo_projeto.trim();
                    let pasta = caminho
                        .strip_prefix("~/")
                        .map_or_else(|| base.join(caminho), |p| PathBuf::from(&home).join(p));
                    match std::fs::canonicalize(pasta) {
                        Ok(pasta) if pasta.is_dir() => {
                            escolha = Some(pasta);
                            self.caminho_novo_projeto.clear();
                        }
                        _ => estado.registrar_aviso("Escolha uma pasta existente."),
                    }
                }
            });
        escolha
    }

    fn desenhar_popover_filtros(
        &mut self,
        ctx: &egui::Context,
        estado: &mut EstadoApp,
        acoes: &mut Vec<AcaoBarra>,
    ) {
        let ancora = self
            .ancora_filtros
            .unwrap_or_else(|| Rect::from_min_size(Pos2::new(72.0, 640.0), Vec2::splat(26.0)));
        let pos = Pos2::new(ancora.left().max(8.0), (ancora.top() - 8.0).max(8.0));
        let mut fechar = false;

        let resp = egui::Area::new(egui::Id::new("popover_filtros_barra"))
            .fixed_pos(pos)
            .pivot(egui::Align2::LEFT_BOTTOM)
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style())
                    .fill(ui.visuals().window_fill)
                    .stroke(ui.visuals().window_stroke)
                    .corner_radius(CornerRadius::same(9))
                    .inner_margin(Margin::same(10))
                    .show(ui, |ui| {
                        ui.set_width(210.0);
                        ui.spacing_mut().item_spacing.y = 4.0;
                        ui.strong("Filtrar por estado");
                        for filtro in FiltroEstado::TODAS {
                            let qtd = estado.contar_por_filtro(filtro);
                            let selecionado = estado.filtro_estado == filtro;
                            if ui
                                .add_sized(
                                    [ui.available_width(), 24.0],
                                    egui::Button::selectable(
                                        selecionado,
                                        format!("{} ({qtd})", filtro.rotulo()),
                                    ),
                                )
                                .clicked()
                            {
                                estado.filtro_estado = filtro;
                                fechar = true;
                            }
                        }
                        ui.separator();
                        let (cor_dot, texto_conexao) = match &estado.conexao {
                            EstadoConexao::Conectado => {
                                (Color32::from_rgb(80, 200, 140), "Conectado")
                            }
                            EstadoConexao::Conectando => {
                                (ui.visuals().warn_fg_color, "Conectando…")
                            }
                            EstadoConexao::Reconectando { .. } => {
                                (ui.visuals().warn_fg_color, "Reconectando…")
                            }
                            EstadoConexao::ErroConfiguracao(_) => {
                                (ui.visuals().error_fg_color, "Sem conexão")
                            }
                        };
                        ui.horizontal(|ui| {
                            ui.colored_label(cor_dot, "●");
                            ui.small(texto_conexao);
                        });
                        if !estado.conectado()
                            && !matches!(estado.conexao, EstadoConexao::ErroConfiguracao(_))
                            && ui.button("Reconectar").clicked()
                        {
                            acoes.push(AcaoBarra::Reconectar);
                            fechar = true;
                        }
                    });
            });

        if fechar || clicou_fora(ctx, resp.response.rect, self.ancora_filtros) {
            self.popover = None;
        }
    }

    fn desenhar_popover_uso(&mut self, ctx: &egui::Context, estado: &EstadoApp) {
        let ancora = self
            .ancora_uso
            .unwrap_or_else(|| Rect::from_min_size(Pos2::new(108.0, 640.0), Vec2::splat(26.0)));
        let pos = Pos2::new(ancora.left().max(8.0), (ancora.top() - 8.0).max(8.0));
        let resumo = estado.resumo_uso();

        let resp = egui::Area::new(egui::Id::new("popover_uso_barra"))
            .fixed_pos(pos)
            .pivot(egui::Align2::LEFT_BOTTOM)
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style())
                    .fill(ui.visuals().window_fill)
                    .stroke(ui.visuals().window_stroke)
                    .corner_radius(CornerRadius::same(9))
                    .inner_margin(Margin::same(12))
                    .show(ui, |ui| {
                        ui.set_width(250.0);
                        ui.spacing_mut().item_spacing.y = 6.0;
                        ui.strong("Uso de tokens");
                        if resumo.turnos_com_uso == 0 {
                            ui.weak("Nenhum uso informado pelos Agentes ainda.");
                        } else {
                            ui.label(format!(
                                "Entrada: {} · Saída: {}",
                                resumo.entrada_total, resumo.saida_total
                            ));
                            ui.small(format!("{} turnos contabilizados", resumo.turnos_com_uso));
                            ui.separator();
                            egui::ScrollArea::vertical()
                                .id_salt("lista_uso_threads")
                                .max_height(140.0)
                                .show(ui, |ui| {
                                    for (_, titulo, entrada, saida) in
                                        resumo.por_thread.iter().take(8)
                                    {
                                        ui.horizontal(|ui| {
                                            ui.add(egui::Label::new(titulo).truncate());
                                            ui.with_layout(
                                                egui::Layout::right_to_left(egui::Align::Center),
                                                |ui| {
                                                    ui.weak(
                                                        RichText::new(format!("{entrada}/{saida}"))
                                                            .small(),
                                                    );
                                                },
                                            );
                                        });
                                    }
                                });
                        }
                    });
            });

        if clicou_fora(ctx, resp.response.rect, self.ancora_uso) {
            self.popover = None;
        }
    }

    fn desenhar_modal_renomear(&mut self, ctx: &egui::Context, estado: &mut EstadoApp) {
        let mut confirmar = false;
        let mut cancelar = false;
        egui::Window::new("Renomear Thread")
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                if let Some((_, texto)) = &mut self.renomeando {
                    let campo = ui.add(
                        egui::TextEdit::singleline(texto)
                            .id_salt("campo_renomear_thread")
                            .hint_text("Novo título da Thread")
                            .desired_width(280.0),
                    );
                    visual::rotulo(&campo, "Título da Thread");
                    if campo.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        confirmar = true;
                    }
                    if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                        cancelar = true;
                    }
                }
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if ui.button("Salvar").clicked() {
                        confirmar = true;
                    }
                    if ui.button("Cancelar").clicked() {
                        cancelar = true;
                    }
                });
            });
        if confirmar {
            if let Some((id, titulo)) = self.renomeando.take() {
                estado.renomear_thread(&id, &titulo);
            }
        } else if cancelar {
            self.renomeando = None;
        }
    }

    fn aplicar_acoes_cartao(
        &mut self,
        ctx: &egui::Context,
        estado: &mut EstadoApp,
        acoes: Vec<AcaoCartao>,
    ) {
        for acao in acoes {
            match acao {
                AcaoCartao::Selecionar(id) => {
                    estado.selecionar_thread(&id);
                }
                AcaoCartao::Concluir(id) => {
                    estado.concluir_thread(&id);
                }
                AcaoCartao::Reabrir(id) => {
                    estado.reabrir_thread(&id);
                }
                AcaoCartao::Adiar(id) => {
                    estado.adiar_thread(&id, SEGUNDOS_ADIAR);
                }
                AcaoCartao::IniciarRenomear(id, atual) => {
                    self.renomeando = Some((id, atual));
                }
                AcaoCartao::MoverProjeto(id, proj) => {
                    estado.associar_thread_projeto(&id, proj);
                }
                AcaoCartao::Arquivar(id) => {
                    estado.arquivar_thread(&id);
                }
                AcaoCartao::CopiarTexto(texto) => {
                    ctx.copy_text(texto);
                }
            }
        }
    }
}

fn desenhar_cabecalho(
    ui: &mut egui::Ui,
    estado: &mut EstadoApp,
    atalhos: &MapaAtalhos,
    acoes: &mut Vec<AcaoBarra>,
) {
    egui::Frame::NONE
        .inner_margin(Margin::symmetric(8, 0))
        .show(ui, |ui| {
            ui.allocate_ui_with_layout(
                Vec2::new(ui.available_width(), 51.0),
                egui::Layout::left_to_right(egui::Align::Center),
                |ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    if Icone::FecharLateral
                        .controle(ui, "Barra lateral", true, false)
                        .on_hover_text(format!(
                            "Ocultar barra lateral ({})",
                            atalhos.combinacao(AcaoAtalho::AlternarBarraLateral)
                        ))
                        .clicked()
                    {
                        acoes.push(AcaoBarra::OcultarBarra);
                    }
                    ui.add_space(2.0);
                    ui.label(RichText::new("AGI").strong().size(13.5));
                    ui.add_space(4.0);

                    if Icone::Voltar
                        .controle(ui, "Voltar", estado.pode_voltar(), false)
                        .on_hover_text(format!(
                            "Voltar ({})",
                            atalhos.combinacao(AcaoAtalho::VoltarThread)
                        ))
                        .clicked()
                    {
                        estado.voltar_thread();
                    }

                    if Icone::Avancar
                        .controle(ui, "Avançar", estado.pode_avancar(), false)
                        .on_hover_text(format!(
                            "Avançar ({})",
                            atalhos.combinacao(AcaoAtalho::AvancarThread)
                        ))
                        .clicked()
                    {
                        estado.avancar_thread();
                    }

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let badge = ui
                            .add(
                                egui::Button::new(
                                    RichText::new(rotulo_canal_versao())
                                        .size(11.0)
                                        .color(ui.visuals().weak_text_color()),
                                )
                                .fill(ui.visuals().faint_bg_color)
                                .stroke(ui.visuals().widgets.noninteractive.bg_stroke)
                                .corner_radius(CornerRadius::same(5))
                                .min_size(Vec2::new(0.0, 22.0)),
                            )
                            .on_hover_text(format!("AGI {}", env!("CARGO_PKG_VERSION")));
                        if badge.clicked() {
                            acoes.push(AcaoBarra::AbrirAtualizacoes);
                        }
                    });
                },
            );
        });
}

fn desenhar_chips_filtros(ui: &mut egui::Ui, estado: &mut EstadoApp) {
    if estado.filtro_projeto.is_none() && estado.filtro_estado == FiltroEstado::Todas {
        return;
    }
    egui::Frame::NONE
        .inner_margin(Margin::symmetric(10, 2))
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(6.0, 4.0);
                if let Some(proj_id) = estado.filtro_projeto.clone() {
                    let nome = estado.nome_curto_projeto(&proj_id).to_owned();
                    if chip_removivel(ui, &nome, Some(cor_projeto(&nome))) {
                        estado.filtro_projeto = None;
                    }
                }
                if estado.filtro_estado != FiltroEstado::Todas {
                    let rotulo = estado.filtro_estado.rotulo();
                    if chip_removivel(ui, rotulo, Some(ui.visuals().hyperlink_color)) {
                        estado.filtro_estado = FiltroEstado::Todas;
                    }
                }
            });
        });
}

fn desenhar_corpo_cartao(
    ui: &mut egui::Ui,
    cartao: &ResumoCartao,
    nome_ambiente: &str,
    estava_hover: bool,
    agora_s: u64,
    acoes_cartao: &mut Vec<AcaoCartao>,
) -> bool {
    let mut clicou = false;

    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        desenhar_selo_projeto(ui, &cartao.projeto_curto, 17.0, false);
        ui.label(
            RichText::new(&cartao.projeto_curto)
                .size(11.5)
                .color(ui.visuals().weak_text_color()),
        );

        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            if estava_hover {
                let btn_concluir = ui.add(
                    egui::Button::image_and_text(
                        Icone::Check.imagem(12.0),
                        RichText::new("Concluir")
                            .size(11.0)
                            .color(ui.visuals().weak_text_color()),
                    )
                    .image_tint_follows_text_color(true)
                    .frame_when_inactive(false)
                    .min_size(Vec2::new(0.0, 18.0)),
                );
                visual::rotulo(&btn_concluir, &format!("Concluir {}", cartao.titulo));
                if btn_concluir.clicked() {
                    acoes_cartao.push(AcaoCartao::Concluir(cartao.id.clone()));
                    clicou = true;
                }

                let btn_adiar = ui
                    .add(
                        egui::Button::image(Icone::Relogio.imagem(13.0))
                            .image_tint_follows_text_color(true)
                            .frame_when_inactive(false)
                            .min_size(Vec2::splat(18.0)),
                    )
                    .on_hover_text("Adiar 1h");
                visual::rotulo(&btn_adiar, &format!("Adiar {}", cartao.titulo));
                if btn_adiar.clicked() {
                    acoes_cartao.push(AcaoCartao::Adiar(cartao.id.clone()));
                    clicou = true;
                }
            } else {
                desenhar_status_cartao(ui, cartao, agora_s);
            }
        });
    });

    let resp_titulo = ui.add(
        egui::Button::new(
            RichText::new(&cartao.titulo)
                .size(13.0)
                .color(ui.visuals().text_color()),
        )
        .frame(false)
        .truncate()
        .min_size(Vec2::new(ui.available_width(), 18.0)),
    );
    if resp_titulo.clicked() {
        acoes_cartao.push(AcaoCartao::Selecionar(cartao.id.clone()));
        clicou = true;
    }

    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 5.0;
        ui.add(
            Icone::Computador
                .imagem(12.0)
                .tint(ui.visuals().weak_text_color()),
        );
        ui.label(
            RichText::new(nome_ambiente)
                .size(11.0)
                .color(ui.visuals().weak_text_color()),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            desenhar_selo_agente(ui, cartao.agente);
        });
    });
    clicou
}

fn montar_resumo(estado: &EstadoApp, t: &EstadoThread, agora_s: u64) -> ResumoCartao {
    let projeto_caminho = estado
        .projetos
        .iter()
        .find(|p| p.id == t.projeto)
        .and_then(|p| p.caminho.clone());
    ResumoCartao {
        confirmar_arquivo: estado.dispositivo.confirmar_arquivo,
        id: t.id.clone(),
        projeto_id: t.projeto.clone(),
        projeto_curto: estado.nome_curto_projeto(&t.projeto).to_owned(),
        projeto_caminho,
        titulo: t.titulo_exibido(),
        situacao: t.situacao(),
        limitada: t.turnos.last().is_some_and(|turno| {
            turno.limite().is_some()
                && turno
                    .renovacao
                    .as_ref()
                    .is_none_or(|(ate, _)| *ate > agora_s)
        }),
        pendentes: t.total_aprovacoes_pendentes(),
        pergunta: t
            .aprovacao_pendente_ativa()
            .is_some_and(|a| a.ferramenta == "requestUserInput"),
        agente: t.agente,
        ultima_atividade_unix_s: t.ultima_atividade_unix_s,
        turno_iniciado_unix_s: t.turno_iniciado_unix_s,
        concluida: t.concluida_na_barra,
        adiada: t.esta_adiada(agora_s),
    }
}

fn cabecalho_prateleira(ui: &mut egui::Ui, titulo: &str, qtd: usize, aberto: bool) -> bool {
    let id = ui.make_persistent_id(("prateleira", titulo));
    let (rect, resp) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), 28.0), Sense::click());
    visual::rotulo(&resp, &format!("{titulo} ({qtd})"));
    if resp.hovered() {
        ui.painter().rect_filled(
            rect,
            CornerRadius::same(6),
            ui.visuals().widgets.hovered.bg_fill,
        );
    }
    let cor_fraca = ui.visuals().weak_text_color();
    ui.scope_builder(
        egui::UiBuilder::new()
            .max_rect(rect.shrink2(Vec2::new(6.0, 0.0)))
            .id_salt(id),
        |ui| {
            ui.horizontal_centered(|ui| {
                ui.label(RichText::new(titulo).size(12.0).color(cor_fraca));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let icone = if aberto {
                        Icone::SetaBaixo
                    } else {
                        Icone::SetaDireita
                    };
                    ui.add(icone.imagem(13.0).tint(cor_fraca));
                    ui.label(RichText::new(qtd.to_string()).size(11.5).color(cor_fraca));
                });
            });
        },
    );
    resp.clicked()
}

fn desenhar_linha_compacta(
    ui: &mut egui::Ui,
    cartao: &ResumoCartao,
    selecionada: bool,
    projetos: &[ProjetoResumo],
    agora_s: u64,
    acoes_cartao: &mut Vec<AcaoCartao>,
) {
    ui.push_id(("linha_compacta", &cartao.id.0), |ui| {
        let id_hover = ui.make_persistent_id("hover_linha");
        let id_rect = ui.make_persistent_id("rect_linha");
        let estava_hover = ui
            .ctx()
            .data(|d| d.get_temp::<bool>(id_hover).unwrap_or(false));
        let rect_previo = ui.ctx().data(|d| d.get_temp::<Rect>(id_rect));
        let resp_fundo_previo = rect_previo.map(|r| {
            ui.interact(
                r,
                ui.make_persistent_id("interacao_linha_compacta"),
                Sense::click(),
            )
        });
        let preenchimento = if selecionada {
            ui.visuals().widgets.active.bg_fill
        } else if estava_hover {
            ui.visuals().widgets.hovered.bg_fill
        } else {
            Color32::TRANSPARENT
        };

        let mut clicou_reabrir = false;
        let quadro = egui::Frame::NONE
            .fill(preenchimento)
            .corner_radius(CornerRadius::same(6))
            .inner_margin(Margin::symmetric(6, 4))
            .show(ui, |ui| {
                ui.allocate_ui_with_layout(
                    Vec2::new(ui.available_width(), 22.0),
                    egui::Layout::left_to_right(egui::Align::Center),
                    |ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        desenhar_selo_projeto(ui, &cartao.projeto_curto, 16.0, true);

                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if estava_hover {
                                let btn = ui
                                    .add(
                                        egui::Button::image(Icone::Reabrir.imagem(13.0))
                                            .image_tint_follows_text_color(true)
                                            .frame_when_inactive(false)
                                            .min_size(Vec2::splat(18.0)),
                                    )
                                    .on_hover_text("Mover para entrada");
                                visual::rotulo(&btn, &format!("Reabrir {}", cartao.titulo));
                                if btn.clicked() {
                                    acoes_cartao.push(AcaoCartao::Reabrir(cartao.id.clone()));
                                    clicou_reabrir = true;
                                }
                            } else {
                                let tempo = formatar_tempo_relativo(
                                    cartao.ultima_atividade_unix_s,
                                    agora_s,
                                );
                                ui.label(
                                    RichText::new(tempo)
                                        .size(11.0)
                                        .color(ui.visuals().weak_text_color()),
                                );
                            }

                            let resp_titulo = ui.add(
                                egui::Button::new(
                                    RichText::new(&cartao.titulo)
                                        .size(12.0)
                                        .color(ui.visuals().weak_text_color()),
                                )
                                .frame(false)
                                .truncate()
                                .min_size(Vec2::new(ui.available_width(), 18.0)),
                            );
                            if resp_titulo.clicked() {
                                acoes_cartao.push(AcaoCartao::Selecionar(cartao.id.clone()));
                                clicou_reabrir = true;
                            }
                        });
                    },
                );
            });

        let rect = quadro.response.rect;
        ui.ctx().data_mut(|d| d.insert_temp(id_rect, rect));
        let hover = ui
            .ctx()
            .pointer_hover_pos()
            .is_some_and(|p| rect.contains(p));
        ui.ctx().data_mut(|d| d.insert_temp(id_hover, hover));

        if let Some(resp) = resp_fundo_previo {
            if resp.clicked() && !clicou_reabrir {
                acoes_cartao.push(AcaoCartao::Selecionar(cartao.id.clone()));
            }
            resp.context_menu(|ui| {
                menu_contexto_thread(ui, cartao, projetos, acoes_cartao);
            });
        }
    });
}

fn desenhar_status_cartao(ui: &mut egui::Ui, cartao: &ResumoCartao, agora_s: u64) {
    match cartao.situacao {
        SituacaoThread::EmAndamento => {
            let inicio = cartao
                .turno_iniciado_unix_s
                .unwrap_or(cartao.ultima_atividade_unix_s);
            let duracao = formatar_duracao(inicio, agora_s);
            ui.label(
                RichText::new(format!("Trabalhando {duracao}"))
                    .size(11.0)
                    .color(ui.visuals().hyperlink_color),
            );
            desenhar_anel_trabalhando(ui, ui.visuals().hyperlink_color, agora_s);
        }
        SituacaoThread::AguardandoAprovacao => {
            let texto = if cartao.pergunta {
                "Resposta".into()
            } else if cartao.pendentes > 1 {
                format!("Aprovação ({})", cartao.pendentes)
            } else {
                "Aprovação".into()
            };
            ui.label(
                RichText::new(texto)
                    .size(11.0)
                    .color(ui.visuals().warn_fg_color),
            );
        }
        SituacaoThread::Falhou if cartao.limitada => {
            ui.label(
                RichText::new("Limitada")
                    .size(11.)
                    .color(ui.visuals().warn_fg_color),
            );
        }
        SituacaoThread::Falhou => {
            ui.label(
                RichText::new("Falhou")
                    .size(11.0)
                    .color(ui.visuals().error_fg_color),
            );
        }
        SituacaoThread::Interrompida | SituacaoThread::Concluida | SituacaoThread::Ociosa => {
            let tempo = formatar_tempo_relativo(cartao.ultima_atividade_unix_s, agora_s);
            ui.label(
                RichText::new(tempo)
                    .size(11.0)
                    .color(ui.visuals().weak_text_color()),
            );
        }
    }
}

fn desenhar_anel_trabalhando(ui: &mut egui::Ui, cor: Color32, passo_s: u64) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(13.0), Sense::hover());
    let centro = rect.center();
    let raio = 5.0_f32;
    let segmentos = 8_u32;
    let passo = std::f32::consts::TAU / 8.0_f32;
    #[allow(clippy::cast_precision_loss)]
    let fase = (passo_s % 8) as f32 * passo;
    for i in 0..segmentos {
        #[allow(clippy::cast_precision_loss)]
        let a0 = fase + (i as f32) * passo;
        let a1 = a0 + passo * 0.55;
        let p0 = Pos2::new(centro.x + raio * a0.cos(), centro.y + raio * a0.sin());
        let p1 = Pos2::new(centro.x + raio * a1.cos(), centro.y + raio * a1.sin());
        ui.painter()
            .line_segment([p0, p1], Stroke::new(1.4_f32, cor));
    }
}

fn desenhar_selo_agente(ui: &mut egui::Ui, agente: Option<Agente>) {
    let (texto, cor) = match agente {
        Some(Agente::Claude) => ("C", Color32::from_rgb(217, 119, 87)),
        Some(Agente::Codex) => ("X", Color32::from_rgb(103, 194, 157)),
        None => ("A", ui.visuals().hyperlink_color),
    };
    ui.label(RichText::new(texto).strong().size(11.0).color(cor));
}

fn menu_contexto_thread(
    ui: &mut egui::Ui,
    cartao: &ResumoCartao,
    projetos: &[ProjetoResumo],
    acoes: &mut Vec<AcaoCartao>,
) {
    if ui.button("Renomear…").clicked() {
        acoes.push(AcaoCartao::IniciarRenomear(
            cartao.id.clone(),
            cartao.titulo.clone(),
        ));
        ui.close();
    }
    if cartao.concluida || cartao.adiada {
        if ui.button("Mover para entrada").clicked() {
            acoes.push(AcaoCartao::Reabrir(cartao.id.clone()));
            ui.close();
        }
    } else {
        if ui.button("Concluir").clicked() {
            acoes.push(AcaoCartao::Concluir(cartao.id.clone()));
            ui.close();
        }
        if ui.button("Adiar 1h").clicked() {
            acoes.push(AcaoCartao::Adiar(cartao.id.clone()));
            ui.close();
        }
    }
    if projetos.len() > 1 {
        ui.menu_button("Mover para projeto", |ui| {
            for proj in projetos {
                let rotulo = std::path::Path::new(&proj.nome)
                    .file_name()
                    .and_then(std::ffi::OsStr::to_str)
                    .filter(|s| !s.is_empty())
                    .unwrap_or(&proj.nome);
                let atual = proj.id == cartao.projeto_id;
                if ui.selectable_label(atual, rotulo).clicked() && !atual {
                    acoes.push(AcaoCartao::MoverProjeto(cartao.id.clone(), proj.id.clone()));
                    ui.close();
                }
            }
        });
    }
    ui.separator();
    ui.menu_button("Copiar", |ui| {
        if ui.button("Copiar título").clicked() {
            acoes.push(AcaoCartao::CopiarTexto(cartao.titulo.clone()));
            ui.close();
        }
        if ui.button("Copiar ID").clicked() {
            acoes.push(AcaoCartao::CopiarTexto(cartao.id.0.clone()));
            ui.close();
        }
    });
    ui.separator();
    let chave = ui.make_persistent_id(("confirmar_arquivo", &cartao.id.0));
    let confirmar = cartao.confirmar_arquivo
        && ui
            .data(|d| d.get_temp::<f64>(chave))
            .is_some_and(|ate| ui.input(|i| i.time) < ate);
    if ui
        .button(if confirmar {
            "Confirmar arquivamento"
        } else {
            "Arquivar"
        })
        .clicked()
    {
        if cartao.confirmar_arquivo && !confirmar {
            let ate = ui.input(|i| i.time) + 5.;
            ui.data_mut(|d| d.insert_temp(chave, ate));
            return;
        }
        ui.data_mut(|d| d.remove::<f64>(chave));
        acoes.push(AcaoCartao::Arquivar(cartao.id.clone()));
        ui.close();
    }
}

fn item_menu_projeto(
    ui: &mut egui::Ui,
    selo: Option<&str>,
    rotulo: &str,
    selecionado: bool,
) -> bool {
    let (rect, resp) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), 32.0), Sense::click());
    resp.ctx.accesskit_node_builder(resp.id, |n| {
        n.set_role(egui::accesskit::Role::Button);
        n.set_label(rotulo);
    });
    if selecionado {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(2), ui.visuals().faint_bg_color);
    } else if resp.hovered() {
        ui.painter().rect_filled(
            rect,
            CornerRadius::same(2),
            ui.visuals().widgets.hovered.bg_fill,
        );
    }
    ui.scope_builder(
        egui::UiBuilder::new().max_rect(rect.shrink2(Vec2::new(6.0, 0.0))),
        |ui| {
            ui.horizontal_centered(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                let pos = ui.cursor().min;
                if selo == Some("Nenhum projeto") {
                    Icone::SemProjeto.mostrar(ui);
                } else if let Some(nome) = selo {
                    desenhar_selo_projeto(ui, nome, 16.0, false);
                } else {
                    ui.add(
                        Icone::PastaFechada
                            .imagem(15.0)
                            .tint(ui.visuals().weak_text_color()),
                    );
                }
                ui.add(egui::Label::new(RichText::new(rotulo).size(14.)).truncate());
                if selecionado {
                    let centro = Pos2::new(pos.x + 14., rect.center().y + 6.);
                    ui.painter().circle(
                        centro,
                        6.,
                        Color32::from_rgb(209, 154, 232),
                        Stroke::new(1.5_f32, ui.visuals().panel_fill),
                    );
                    Icone::Check
                        .imagem(10.)
                        .tint(ui.visuals().panel_fill)
                        .paint_at(ui, Rect::from_center_size(centro, Vec2::splat(10.)));
                }
            });
        },
    );
    resp.clicked()
}

fn chip_removivel(ui: &mut egui::Ui, texto: &str, cor_ponto: Option<Color32>) -> bool {
    let mut job = egui::text::LayoutJob::default();
    let fonte = egui::FontId::monospace(11.0);
    if let Some(cor) = cor_ponto {
        job.append("● ", 0.0, egui::TextFormat::simple(fonte.clone(), cor));
    }
    job.append(
        texto,
        0.0,
        egui::TextFormat::simple(fonte.clone(), ui.visuals().text_color()),
    );
    job.append(
        " ×",
        0.0,
        egui::TextFormat::simple(fonte, ui.visuals().weak_text_color()),
    );
    let resp = ui.add(
        egui::Button::new(job)
            .fill(ui.visuals().faint_bg_color)
            .stroke(ui.visuals().widgets.noninteractive.bg_stroke)
            .corner_radius(CornerRadius::same(6))
            .min_size(Vec2::new(0.0, 22.0)),
    );
    visual::rotulo(&resp, &format!("Limpar filtro {texto}"));
    resp.clicked()
}

fn clicou_fora(ctx: &egui::Context, area: Rect, ancora: Option<Rect>) -> bool {
    if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        return true;
    }
    ctx.input(|i| {
        if !i.pointer.any_pressed() {
            return false;
        }
        let Some(pos) = i.pointer.interact_pos() else {
            return false;
        };
        !area.contains(pos) && ancora.is_none_or(|a| !a.contains(pos))
    })
}

/// Desenha o selo quadrado com as iniciais do **Projeto** (usado nos cartões e no cabeçalho).
pub(super) fn desenhar_selo_projeto(
    ui: &mut egui::Ui,
    nome_curto: &str,
    tamanho: f32,
    esmaecido: bool,
) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(tamanho), Sense::hover());
    let fundo = if esmaecido {
        ui.visuals().widgets.hovered.bg_fill
    } else {
        cor_projeto(nome_curto)
    };
    let cor_texto = if esmaecido {
        ui.visuals().weak_text_color()
    } else {
        Color32::WHITE
    };
    ui.painter().rect_filled(rect, CornerRadius::same(4), fundo);
    let iniciais = iniciais_projeto(nome_curto);
    let fonte_tam = if iniciais.len() > 1 {
        tamanho * 0.50
    } else {
        tamanho * 0.62
    };
    ui.painter().text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        iniciais,
        egui::FontId::monospace(fonte_tam),
        cor_texto,
    );
}

/// Calcula 1 ou 2 iniciais maiúsculas para o selo do **Projeto**.
#[must_use]
pub(super) fn iniciais_projeto(nome: &str) -> String {
    let partes: Vec<&str> = nome
        .split(['-', '_', ' ', '/'])
        .filter(|s| !s.is_empty())
        .collect();
    if partes.len() >= 2 {
        let mut s = String::new();
        for parte in partes.iter().take(2) {
            if let Some(ch) = parte.chars().next() {
                for up in ch.to_uppercase() {
                    s.push(up);
                }
            }
        }
        if !s.is_empty() {
            return s;
        }
    }
    nome.chars()
        .find(|c| c.is_alphanumeric())
        .map_or_else(|| "P".into(), |c| c.to_uppercase().to_string())
}

/// Cor determinística agradável para o selo do **Projeto**.
#[must_use]
pub(super) fn cor_projeto(nome: &str) -> Color32 {
    const PALETA: [Color32; 8] = [
        Color32::from_rgb(16, 163, 127),
        Color32::from_rgb(59, 130, 246),
        Color32::from_rgb(225, 29, 72),
        Color32::from_rgb(217, 119, 6),
        Color32::from_rgb(139, 92, 246),
        Color32::from_rgb(8, 145, 178),
        Color32::from_rgb(13, 148, 136),
        Color32::from_rgb(5, 150, 105),
    ];
    let mut hash: usize = 5381;
    for b in nome.bytes() {
        hash = hash.wrapping_mul(33).wrapping_add(usize::from(b));
    }
    PALETA[hash % PALETA.len()]
}

fn rotulo_canal_versao() -> &'static str {
    let versao = env!("CARGO_PKG_VERSION");
    if versao.contains("-alfa") {
        "Alfa"
    } else if versao.contains("-beta") {
        "Beta"
    } else if versao.contains("-rc") {
        "RC"
    } else {
        "Estável"
    }
}

pub(super) fn detectar_nome_ambiente() -> String {
    if let Ok(conteudo) = std::fs::read_to_string("/etc/hostname") {
        let limpo = conteudo.trim();
        if !limpo.is_empty() {
            return limpo.to_owned();
        }
    }
    if let Ok(host) = std::env::var("HOSTNAME") {
        let limpo = host.trim();
        if !limpo.is_empty() {
            return limpo.to_owned();
        }
    }
    "local".into()
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn iniciais_e_cor_do_projeto_sao_deterministicas() {
        assert_eq!(iniciais_projeto("agi"), "A");
        assert_eq!(iniciais_projeto("meu-app"), "MA");
        assert_eq!(iniciais_projeto("gestor_de_gastos"), "GD");
        assert_eq!(iniciais_projeto("---"), "P");
        assert_eq!(cor_projeto("agi"), cor_projeto("agi"));
    }
}
