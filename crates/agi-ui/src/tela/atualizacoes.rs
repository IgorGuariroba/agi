//! Configuração do atualizador e acompanhamento da troca conjunta da UI e do daemon.
mod aviso;
use crate::estado::EstadoApp;
use agi_atualizacao::{
    Canal, ControladorAtualizacaoUi as Controle, EtapaAtualizacao as Etapa,
    FaseUiAtualizacao as Fase, SituacaoAtualizacao,
};
use aviso::Aviso;
use eframe::egui;
use std::sync::{Arc, mpsc};

#[derive(Debug, Default)]
pub(super) struct Painel {
    pub(super) aberta: bool,
    confirmar: Option<String>,
    aviso: Option<Aviso>,
    contagem: Option<std::time::Instant>,
    controle: Option<Arc<Controle>>,
    carregando: Option<mpsc::Receiver<Result<Controle, String>>>,
    cancelando: Option<mpsc::Receiver<Result<bool, String>>>,
    erro: Option<String>,
    reinicio_solicitado: bool,
    fechando: bool,
}

#[derive(Debug, Default, PartialEq)]
pub(super) enum Indicador {
    #[default]
    Verificar,
    Atualizado,
    Consultando,
    Disponivel(String, Option<String>),
    Baixando(Option<u8>),
    Contagem(u64),
    Instalando,
    Agendado,
    Reiniciar,
}

impl Indicador {
    pub(super) fn botao(&self, ui: &mut egui::Ui) -> bool {
        let dica = match self {
            Self::Verificar | Self::Atualizado => "Verificar atualizações",
            Self::Baixando(Some(p)) => &format!("Baixando atualização… {p}%"),
            Self::Baixando(None) => "Baixando atualização…",
            Self::Contagem(n) => &format!("Reiniciando em {n}s"),
            Self::Consultando => "Verificando atualizações…",
            Self::Disponivel(tag, _) => &format!("AGI {tag} disponível"),
            Self::Instalando => "Atualização em andamento",
            Self::Agendado => "Atualização agendada",
            Self::Reiniciar => "Reinicie o AGI para concluir",
        };
        let destaque = matches!(
            self,
            Self::Disponivel(..) | Self::Reiniciar | Self::Agendado
        );
        let texto = match self {
            Self::Baixando(_) => Some("Baixando"),
            Self::Instalando => Some("Instalando"),
            Self::Agendado => Some("Agendada"),
            _ => None,
        };
        let largura = if texto.is_some() && ui.layout().main_dir() == egui::Direction::RightToLeft {
            ui.available_width().clamp(32., 116.)
        } else {
            32.
        };
        let (rect, resp) = ui.allocate_exact_size(egui::vec2(largura, 32.), egui::Sense::click());
        resp.widget_info(|| {
            egui::WidgetInfo::labeled(egui::WidgetType::Button, true, "Atualizações")
        });
        super::visual::rotulo(&resp, "Atualizações");
        let centro = rect.right_center() - egui::vec2(16., 0.);
        let v = ui.visuals();
        let ativo = resp.hovered() || resp.has_focus();
        let cor = if ativo || destaque {
            v.text_color()
        } else {
            v.weak_text_color()
        };
        let verificando = matches!(self, Self::Consultando);
        let contagem = matches!(self, Self::Contagem(_));
        if !verificando && (ativo || destaque || texto.is_some() || contagem) {
            let fundo = if ativo {
                v.widgets.hovered.bg_fill
            } else {
                v.panel_fill.lerp_to_gamma(v.text_color(), 0.08)
            };
            ui.painter().rect_filled(rect, 16., fundo);
        }
        if let Some(texto) = texto
            && largura > 62.
        {
            let area = egui::Rect::from_min_max(
                rect.min + egui::vec2(9., 0.),
                rect.max - egui::vec2(34., 0.),
            );
            ui.scope_builder(
                egui::UiBuilder::new()
                    .max_rect(area)
                    .layout(egui::Layout::left_to_right(egui::Align::Center)),
                |ui| {
                    ui.add(
                        egui::Label::new(egui::RichText::new(texto).size(12.))
                            .truncate()
                            .selectable(false)
                            .sense(egui::Sense::hover()),
                    );
                },
            );
        }
        self.desenhar_icone(ui, centro, cor);
        if verificando || contagem || matches!(self, Self::Baixando(_) | Self::Instalando) {
            resp.on_hover_text(dica);
            return false;
        }
        if destaque {
            let ponto = centro + egui::vec2(7., -7.);
            ui.painter()
                .circle_filled(ponto, 4., ui.visuals().panel_fill);
            ui.painter().circle_filled(ponto, 3., cor);
        }
        self.previa(ui, resp, dica)
    }

    fn previa(&self, ui: &egui::Ui, resp: egui::Response, dica: &str) -> bool {
        let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
        if let Self::Disponivel(_, Some(notas)) = self
            && !notas.trim().is_empty()
        {
            let largura = (ui.ctx().content_rect().width() - 36.).clamp(120., 388.);
            let mut previa = egui::Tooltip::for_enabled(&resp).width(largura).gap(3.);
            previa.popup = previa.popup.align(egui::RectAlign::TOP);
            previa.show(|ui| {
                ui.set_width(largura);
                ui.vertical(|ui| {
                    ui.strong("Atualização pronta para baixar");
                    ui.weak(dica);
                    ui.separator();
                    egui::ScrollArea::vertical()
                        .max_height(320.)
                        .show(ui, |ui| {
                            ui.add(egui::Label::new(notas).wrap());
                        });
                });
            });
            resp.clicked()
        } else {
            resp.on_hover_text(dica).clicked()
        }
    }
    fn desenhar_icone(&self, ui: &egui::Ui, centro: egui::Pos2, cor: egui::Color32) {
        let v = ui.visuals();
        let area = egui::Rect::from_center_size(centro, egui::Vec2::splat(16.));
        if let Self::Contagem(n) = self {
            ui.painter()
                .circle_stroke(centro, 15., v.widgets.noninteractive.bg_stroke);
            ui.painter().text(
                centro,
                egui::Align2::CENTER_CENTER,
                format!("{n}s"),
                egui::FontId::proportional(12.),
                cor,
            );
        } else {
            let icone = match self {
                Self::Disponivel(..) | Self::Baixando(_) => super::Icone::Baixar,
                Self::Agendado => super::Icone::Relogio,
                _ => super::Icone::Atualizar,
            };
            let mut imagem = icone.imagem(16.).tint(cor);
            if matches!(self, Self::Consultando | Self::Instalando) {
                let angulo = ui.input(|i| {
                    std::time::Duration::from_secs_f64(i.time.rem_euclid(std::f64::consts::TAU))
                        .as_secs_f32()
                        * 5.
                });
                imagem = imagem.rotate(angulo, egui::Vec2::splat(0.5));
                ui.ctx().request_repaint();
            }
            imagem.paint_at(ui, area);
            if let Self::Baixando(p) = self {
                ui.painter()
                    .circle_stroke(centro, 14., v.widgets.noninteractive.bg_stroke);
                if let Some(p) = p {
                    let pontos = (0_u8..=64)
                        .map(|i| {
                            let angulo = std::f32::consts::TAU
                                * (f32::from(i) * f32::from(*p) / 6400. - 0.25);
                            centro + 14. * egui::Vec2::angled(angulo)
                        })
                        .collect();
                    ui.painter()
                        .add(egui::Shape::line(pontos, egui::Stroke::new(1.6_f32, cor)));
                } else {
                    egui::Spinner::new()
                        .color(cor)
                        .paint_at(ui, area.expand(7.));
                }
            }
        }
    }
}

impl Painel {
    pub(super) fn indicador(&self) -> Indicador {
        let Some(c) = &self.controle else {
            return Indicador::Verificar;
        };
        let e = c.estado();
        match e.fase {
            Fase::Verificando => Indicador::Consultando,
            Fase::Atualizando(Etapa::BaixandoPacote { .. }) => Indicador::Baixando(None),
            Fase::Atualizando(Etapa::ProgressoDownload { percentual }) => {
                Indicador::Baixando(Some(percentual))
            }
            Fase::Atualizando(_) => Indicador::Instalando,
            Fase::ProntaParaReiniciarUi { .. } if self.contagem.is_some() => {
                Indicador::Contagem(self.segundos())
            }
            Fase::AguardandoDaemonOcioso { .. } => Indicador::Agendado,
            Fase::ProntaParaReiniciarUi { .. } => Indicador::Reiniciar,
            Fase::Erro { .. } => Indicador::Verificar,
            Fase::Ocioso if e.pendente.is_some() => Indicador::Agendado,
            Fase::Ocioso => match e.situacao {
                Some(SituacaoAtualizacao::Disponivel { release, .. }) => {
                    Indicador::Disponivel(release.tag, release.notas)
                }
                Some(SituacaoAtualizacao::Atualizada { .. }) => Indicador::Atualizado,
                None => Indicador::Verificar,
            },
        }
    }

    fn atualizar_contagem(&mut self, ocupado: bool, rascunho: bool) -> bool {
        if ocupado || rascunho {
            self.contagem = None;
            self.reinicio_solicitado = false;
            return false;
        }
        self.contagem.get_or_insert_with(std::time::Instant::now);
        true
    }

    fn segundos(&self) -> u64 {
        5_u64.saturating_sub(self.contagem.map_or(0, |inicio| inicio.elapsed().as_secs()))
    }

    pub(super) fn abrir_pelo_atalho(&mut self) {
        match self.indicador() {
            Indicador::Disponivel(..) => {
                self.confirmar = Some(super::barra_lateral::detectar_nome_ambiente());
                self.aberta = true;
            }
            Indicador::Atualizado | Indicador::Verificar if self.controle.is_some() => {
                if let Some(c) = &self.controle {
                    self.erro = c.solicitar_verificacao().err().map(|e| e.to_string());
                    self.aberta = false;
                }
            }
            Indicador::Consultando
            | Indicador::Contagem(_)
            | Indicador::Instalando
            | Indicador::Baixando(_) => {}
            _ => self.aberta = true,
        }
    }

    pub(super) fn iniciar(&mut self, ctx: &egui::Context) {
        let (tx, rx) = mpsc::channel();
        self.carregando = Some(rx);
        let tela = ctx.clone();
        std::thread::spawn(move || {
            let resultado = Controle::padrao().map_err(|e| e.to_string());
            let _ = tx.send(resultado);
            tela.request_repaint();
        });
    }

    fn receber(&mut self, ctx: &egui::Context) {
        if let Some(rx) = &self.carregando
            && let Some(resultado) = receber(rx)
        {
            self.carregando = None;
            match resultado {
                Ok(c) => {
                    let tela = ctx.clone();
                    self.controle = Some(Arc::new(c.com_callback_mudanca(Arc::new(move || {
                        tela.request_repaint();
                    }))));
                    self.erro = None;
                    if let Some(c) = &self.controle
                        && c.estado().pendente.is_none()
                    {
                        self.erro = c.solicitar_verificacao().err().map(|e| e.to_string());
                    }
                }
                Err(e) => self.erro = Some(e),
            }
        }
        if let Some(rx) = &self.cancelando
            && let Some(resultado) = receber(rx)
        {
            self.cancelando = None;
            self.aberta = true;
            self.erro = match resultado {
                Ok(true) => {
                    self.reinicio_solicitado = false;
                    None
                }
                Ok(false) => Some(
                    "Não havia agendamento para cancelar. Confira se a instalação já começou."
                        .into(),
                ),
                Err(mensagem) => Some(mensagem),
            };
        }
    }

    pub(super) fn desenhar(&mut self, ctx: &egui::Context, app: &EstadoApp) {
        self.receber(ctx);
        if self.fechando {
            return;
        }
        let controle = self.controle.clone();
        let estado = controle.as_ref().map(|c| c.estado());
        Aviso::sincronizar(
            &mut self.aviso,
            estado.as_ref().map(|e| &e.fase),
            self.erro.as_deref(),
            self.reinicio_solicitado,
        );
        if let Some(aviso) = &mut self.aviso {
            aviso.mostrar(ctx);
        }
        if !self.aberta && !self.reinicio_solicitado {
            return;
        }
        let ativos = app
            .threads
            .values()
            .filter(|t| t.turno_em_andamento())
            .count();
        let aprovacoes: usize = app
            .threads
            .values()
            .map(crate::estado::EstadoThread::total_aprovacoes_pendentes)
            .sum();
        let ocupado = ativos + aprovacoes > 0;
        let rascunho = tem_rascunho(app);
        if self.reinicio_solicitado
            && let (Some(c), Some(e)) = (&controle, &estado)
        {
            match e.fase {
                Fase::ProntaParaReiniciarUi { .. } => {
                    if self.atualizar_contagem(ocupado, rascunho) {
                        if self.segundos() > 0 {
                            ctx.request_repaint_after(std::time::Duration::from_millis(100));
                            return;
                        }
                        self.reinicio_solicitado = false;
                        self.contagem = None;
                        self.reiniciar(c, ctx);
                        self.aberta = !self.fechando;
                        return;
                    }
                    self.aberta = true;
                }
                Fase::Ocioso
                    if matches!(e.situacao, Some(SituacaoAtualizacao::Atualizada { .. })) =>
                {
                    self.reinicio_solicitado = false;
                }
                Fase::Erro { .. } => {
                    self.reinicio_solicitado = false;
                    self.aberta = false;
                }
                _ => {}
            }
        }
        if !self.aberta {
            return;
        }
        if let Some(maquina) = &self.confirmar {
            if let (Some(c), Some(e)) = (&controle, &estado)
                && let Some(SituacaoAtualizacao::Disponivel { release, .. }) = &e.situacao
                && matches!(e.fase, Fase::Ocioso)
                && e.pendente.is_none()
            {
                let atividade = e.atividade_daemon.as_ref();
                let ativos = ativos.max(atividade.map_or(0, |a| a.turnos_em_andamento.len()));
                let aprovacoes =
                    aprovacoes.max(atividade.map_or(0, |a| a.aprovacoes_pendentes.len()));
                let ocupado = ativos + aprovacoes > 0;
                let resposta =
                    confirmacao(ctx, maquina, &release.tag, ativos, aprovacoes, rascunho);
                if let Some(aceita) = resposta {
                    self.confirmar = None;
                    self.aberta = false;
                    if aceita {
                        self.solicitar(if ocupado {
                            c.solicitar_atualizar_quando_terminar()
                        } else {
                            c.solicitar_atualizar_e_reiniciar()
                        });
                    }
                }
                return;
            }
            self.confirmar = None;
        }
        self.janela(ctx, controle.as_ref(), estado.as_ref(), ocupado, rascunho);
    }

    fn janela(
        &mut self,
        ctx: &egui::Context,
        controle: Option<&Arc<Controle>>,
        estado: Option<&agi_atualizacao::EstadoUiAtualizacao>,
        ocupado: bool,
        rascunho: bool,
    ) {
        let mut aberta = true;
        let janela = egui::Window::new("Atualizações").default_width(388.);
        janela.open(&mut aberta).show(ctx, |ui| {
            let (Some(c), Some(e)) = (controle, estado) else {
                if self.carregando.is_some() {
                    ui.spinner();
                } else {
                    ui.label("Atualizador indisponível.");
                    if ui.button("Tentar novamente").clicked() {
                        self.iniciar(ctx);
                    }
                }
                return;
            };
            ui.label(format!("Versão instalada: {}", e.versao_atual));
            let livre =
                matches!(e.fase, Fase::Ocioso | Fase::Erro { .. }) && self.cancelando.is_none();
            self.canal(ui, c, e, livre);
            if let Some(data) = &e.ultima_verificacao {
                ui.small(format!("Verificado em {data}"));
            }
            self.acoes(ui, c, e, livre, ocupado);
            if e.pendente.is_some()
                && (livre || matches!(e.fase, Fase::AguardandoDaemonOcioso { .. }))
                && self.cancelando.is_none()
                && ui.button("Cancelar atualização agendada").clicked()
            {
                self.cancelar(c, ctx);
            }
            mostrar_fase(ui, &e.fase);
            if matches!(e.fase, Fase::ProntaParaReiniciarUi { .. }) {
                if rascunho {
                    ui.label("Guarde seus rascunhos antes de reiniciar.");
                }
                if ui
                    .add_enabled(
                        !ocupado && !rascunho,
                        egui::Button::new("Reiniciar AGI agora"),
                    )
                    .clicked()
                {
                    self.reiniciar(c, ctx);
                }
            }
        });
        self.aberta = aberta
            && (!self.reinicio_solicitado
                || matches!(
                    estado.as_ref().map(|e| &e.fase),
                    Some(Fase::AguardandoDaemonOcioso { .. })
                ));
    }

    fn canal(
        &mut self,
        ui: &mut egui::Ui,
        c: &Controle,
        e: &agi_atualizacao::EstadoUiAtualizacao,
        livre: bool,
    ) {
        ui.add_enabled_ui(livre && e.pendente.is_none(), |ui| {
            ui.horizontal(|ui| {
                ui.label("Canal");
                for canal in [Canal::Estavel, Canal::Alfa] {
                    if ui
                        .selectable_label(e.canal == canal, canal.rotulo())
                        .clicked()
                        && canal != e.canal
                    {
                        self.erro = c.solicitar_troca_canal(canal).err().map(|e| e.to_string());
                    }
                }
                if ui.button("Verificar agora").clicked() {
                    self.erro = c.solicitar_verificacao().err().map(|e| e.to_string());
                }
            });
        });
    }

    fn acoes(
        &mut self,
        ui: &mut egui::Ui,
        c: &Controle,
        e: &agi_atualizacao::EstadoUiAtualizacao,
        livre: bool,
        ocupado: bool,
    ) {
        if matches!(e.fase, Fase::Ocioso) {
            match &e.situacao {
                Some(SituacaoAtualizacao::Disponivel { release, .. }) => {
                    ui.label(format!("Disponível: {}", release.tag));
                    ui.horizontal_wrapped(|ui| {
                        if ui
                            .add_enabled(
                                livre && !ocupado,
                                egui::Button::new("Atualizar e reiniciar"),
                            )
                            .clicked()
                        {
                            self.solicitar(c.solicitar_atualizar_e_reiniciar());
                        }
                        if ui
                            .add_enabled(livre, egui::Button::new("Atualizar quando terminar"))
                            .clicked()
                        {
                            self.solicitar(c.solicitar_atualizar_quando_terminar());
                        }
                    });
                }
                Some(SituacaoAtualizacao::Atualizada { .. }) => {
                    ui.label("Você está na versão mais recente.");
                }
                None => {
                    ui.label("Ainda não verificado.");
                }
            }
        }
    }
    fn solicitar(&mut self, resultado: Result<(), agi_atualizacao::ErroAtualizacao>) {
        self.aberta = false;
        self.reinicio_solicitado = resultado.is_ok();
        self.erro = resultado.err().map(|e| e.to_string());
    }

    fn cancelar(&mut self, c: &Arc<Controle>, ctx: &egui::Context) {
        let (tx, rx) = mpsc::channel();
        self.cancelando = Some(rx);
        let tela = ctx.clone();
        let c = Arc::clone(c);
        std::thread::spawn(move || {
            let _ = tx.send(c.cancelar_agendamento().map_err(|e| e.to_string()));
            tela.request_repaint();
        });
    }

    fn reiniciar(&mut self, c: &Controle, ctx: &egui::Context) {
        let args: Vec<_> = std::env::args_os().skip(1).collect();
        match c.iniciar_nova_ui(&args) {
            Ok(_) => {
                self.fechando = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            Err(e) => self.erro = Some(format!("Não foi possível iniciar a nova interface: {e}")),
        }
    }
}

fn tem_rascunho(app: &EstadoApp) -> bool {
    !app.rascunho_inicial.is_empty()
        || app.threads.values().any(|t| {
            !t.rascunho.is_empty() || !t.fila.is_empty() || !t.pedidos_aguardando_inicio.is_empty()
        })
}

fn botoes_confirmacao(ui: &mut egui::Ui, ocupado: bool, escolha: &mut Option<bool>) {
    ui.spacing_mut().button_padding = egui::vec2(12., 7.);
    let cor = if ui.visuals().dark_mode {
        egui::Color32::from_rgb(207, 155, 231)
    } else {
        ui.visuals().text_color()
    };
    let fundo = ui.visuals().panel_fill;
    if ui
        .add(
            egui::Button::new("Cancelar")
                .stroke(ui.visuals().widgets.noninteractive.bg_stroke)
                .corner_radius(6),
        )
        .clicked()
    {
        *escolha = Some(false);
    }
    let rotulo = if ocupado { "Agendar" } else { "Atualizar" };
    if ui
        .add(
            egui::Button::new(egui::RichText::new(rotulo).color(fundo))
                .fill(cor)
                .corner_radius(6),
        )
        .clicked()
    {
        *escolha = Some(true);
    }
}

fn confirmacao(
    ctx: &egui::Context,
    maquina: &str,
    tag: &str,
    ativos: usize,
    aprovacoes: usize,
    rascunho: bool,
) -> Option<bool> {
    let ocupado = ativos + aprovacoes > 0;
    let aviso = if ocupado {
        "A instalação vai aguardar o fim dos turnos e das aprovações."
    } else if rascunho {
        "Guarde seus rascunhos antes de reiniciar. O AGI aguardará sua confirmação."
    } else {
        "O AGI reiniciará em 5 segundos após a instalação."
    };
    let largura = (ctx.content_rect().width() - 40.).clamp(230., 574.);
    let mut escolha = None;
    let frame = egui::Frame::window(&ctx.style())
        .inner_margin(0)
        .corner_radius(14)
        .fill(ctx.style().visuals.panel_fill);
    let modal = egui::Modal::new(egui::Id::new("confirmar_atualizacao"))
        .frame(frame)
        .show(ctx, |ui| {
            ui.set_width(largura);
            ui.spacing_mut().item_spacing.y = 0.;
            egui::Frame::NONE.inner_margin(24).show(ui, |ui| {
                ui.set_width(largura - 48.);
                ui.label(
                    egui::RichText::new("Atualizar 1 máquina?")
                        .strong()
                        .size(20.),
                );
                ui.add_space(12.);
                ui.weak(format!("AGI {tag}"));
                ui.add_space(22.);
                let status = if ocupado {
                    format!("{ativos} em execução · {aprovacoes} aprovações")
                } else {
                    "Sem atividade".into()
                };
                if largura >= 480. {
                    ui.columns(3, |col| {
                        for (c, titulo) in col.iter_mut().zip(["Máquina", "AGI", "Atividade"]) {
                            c.weak(titulo);
                        }
                    });
                    ui.add(egui::Separator::default().spacing(14.));
                    ui.columns(3, |col| {
                        col[0].label(maquina);
                        col[1].label("Este app");
                        col[1].weak("reinicia por último");
                        col[2].label(status);
                    });
                } else {
                    ui.label(maquina);
                    ui.weak(status);
                }
            });
            egui::Frame::NONE
                .fill(
                    ui.visuals()
                        .panel_fill
                        .lerp_to_gamma(ui.visuals().selection.bg_fill, 0.18),
                )
                .corner_radius(egui::CornerRadius {
                    nw: 0,
                    ne: 0,
                    sw: 14,
                    se: 14,
                })
                .inner_margin(24)
                .show(ui, |ui| {
                    ui.set_width(largura - 48.);
                    if largura >= 480. {
                        ui.horizontal_top(|ui| {
                            ui.allocate_ui(egui::vec2(largura - 246., 32.), |ui| {
                                ui.set_width(largura - 246.);
                                ui.add(egui::Label::new(egui::RichText::new(aviso).weak()).wrap());
                            });
                            botoes_confirmacao(ui, ocupado, &mut escolha);
                        });
                    } else {
                        ui.add(egui::Label::new(egui::RichText::new(aviso).weak()).wrap());
                        ui.add_space(12.);
                        ui.horizontal_wrapped(|ui| botoes_confirmacao(ui, ocupado, &mut escolha));
                    }
                });
        });
    if modal.should_close() {
        Some(false)
    } else {
        escolha
    }
}

fn receber<T>(rx: &mpsc::Receiver<Result<T, String>>) -> Option<Result<T, String>> {
    match rx.try_recv() {
        Ok(v) => Some(v),
        Err(mpsc::TryRecvError::Empty) => None,
        Err(mpsc::TryRecvError::Disconnected) => {
            Some(Err("O atualizador encerrou inesperadamente.".into()))
        }
    }
}

fn mostrar_fase(ui: &mut egui::Ui, fase: &Fase) {
    match fase {
        Fase::Ocioso => {}
        Fase::Verificando => {
            ui.spinner();
            ui.label("Consultando versões…");
        }
        Fase::Atualizando(etapa) => {
            ui.spinner();
            ui.label(match etapa {
                Etapa::ConsultandoReleases => "Consultando versões…",
                Etapa::ProgressoDownload { .. } | Etapa::BaixandoPacote { .. } => {
                    "Baixando pacote…"
                }
                Etapa::VerificandoIntegridade { .. } => "Verificando integridade…",
                Etapa::VerificandoAtividadeDaemon => "Verificando atividade…",
                Etapa::AguardandoDaemonOcioso { .. } => "Aguardando o daemon…",
                Etapa::PreparandoBackup => "Copiando banco de dados…",
                Etapa::ParandoDaemon => "Parando daemon…",
                Etapa::SubstituindoArquivos => "Instalando arquivos…",
                Etapa::IniciandoDaemon => "Iniciando daemon…",
                Etapa::VerificandoComunicacao => "Verificando comunicação…",
                Etapa::ExecutandoRollback { .. } => "Restaurando versão anterior…",
                Etapa::Concluida => "Instalação concluída.",
            });
        }
        Fase::AguardandoDaemonOcioso { atividade, .. } => {
            ui.label(format!(
                "Aguardando conclusão. Turnos ativos: {}. Aprovações pendentes: {}.",
                atividade.turnos_em_andamento.len(),
                atividade.aprovacoes_pendentes.len()
            ));
        }
        Fase::ProntaParaReiniciarUi {
            versao_nova,
            backup_banco,
            ..
        } => {
            ui.label(format!("Versão {versao_nova} instalada e verificada."));
            if let Some(backup) = backup_banco {
                ui.small(format!("Backup do banco: {}", backup.display()));
            }
        }
        Fase::Erro { .. } => {
            ui.weak("A operação falhou. Tente novamente.");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use agi_atualizacao::{
        Atualizador, CaminhosInstalacao, ControladorSemSystemd, FonteDiretorioLocal,
        SondaSocketUnix, ValidadorElfLinux,
    };
    use egui_kittest::{Harness, kittest::Queryable as _};

    #[test]
    fn contagem_para_quando_surge_rascunho_ou_atividade() {
        let mut painel = Painel {
            reinicio_solicitado: true,
            ..Painel::default()
        };
        let mut app = EstadoApp::new();
        assert!(painel.atualizar_contagem(false, tem_rascunho(&app)));
        assert_eq!(painel.segundos(), 5);
        painel.contagem = std::time::Instant::now().checked_sub(std::time::Duration::from_secs(5));
        assert_eq!(painel.segundos(), 0);
        app.rascunho_inicial = "mensagem".into();
        assert!(!painel.atualizar_contagem(false, tem_rascunho(&app)));
        assert!(!painel.reinicio_solicitado);
        assert!(painel.contagem.is_none());
        painel.reinicio_solicitado = true;
        assert!(!painel.atualizar_contagem(true, false));
        assert!(!painel.reinicio_solicitado);
    }

    #[test]
    fn erro_exibe_aviso_dispensavel_sem_abrir_janela() {
        let painel = Painel {
            erro: Some("verificação SHA-256 falhou: dados técnicos".into()),
            ..Painel::default()
        };
        let mut janela =
            Harness::builder().build_state(|ctx, p| p.desenhar(ctx, &EstadoApp::new()), painel);
        janela.run();
        assert!(
            janela
                .query_by_label("Falha ao verificar a atualização")
                .is_some()
        );
        assert!(janela.query_by_label("Copiar detalhes do erro").is_some());
        assert!(janela.query_by_label("Atualizações").is_none());
        janela.get_by_label("Fechar notificação").click();
        janela.run();
        assert!(janela.query_by_label("Fechar notificação").is_none());
    }

    #[test]
    fn painel_com_instalacao_isolada_exibe_canais_e_consulta() {
        let raiz = std::env::temp_dir().join(format!(
            "agi-painel-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .expect("relógio")
                .as_nanos()
        ));
        std::fs::create_dir(&raiz).expect("pasta de teste");
        let base = raiz.clone();
        let controle = Controle::new(move || {
            Ok(Atualizador::com_dependencias(
                CaminhosInstalacao::isolado(&base),
                Box::new(FonteDiretorioLocal::new(&base)),
                Box::new(ControladorSemSystemd),
                Box::new(SondaSocketUnix::new(None)),
                Box::new(ValidadorElfLinux),
            ))
        })
        .expect("controlador local");
        let painel = Painel {
            aberta: true,
            controle: Some(Arc::new(controle)),
            ..Painel::default()
        };
        let mut janela =
            Harness::builder().build_state(|ctx, p| p.desenhar(ctx, &EstadoApp::new()), painel);
        janela.run();
        for canal in [Canal::Estavel, Canal::Alfa] {
            assert!(janela.query_by_label(canal.rotulo()).is_some());
        }
        assert!(janela.query_by_label("Verificar agora").is_some());
        assert!(janela.query_by_label("Atualizar e reiniciar").is_none());
        let nome = "agi-v99.0.0-linux-x86_64.tar.gz";
        let url = "https://github.com/IgorGuariroba/agi/releases/download/v99.0.0";
        std::fs::write(raiz.join("releases.json"), format!(r#"{{"tag_name":"v99.0.0","prerelease":false,"draft":false,"body":"Novidades","assets":[
            {{"name":"{nome}","browser_download_url":"{url}/{nome}"}},
            {{"name":"{nome}.sha256","browser_download_url":"{url}/{nome}.sha256"}}
        ]}}"#)).expect("release local");
        let painel = janela.state_mut();
        assert_eq!(painel.indicador(), Indicador::Verificar);
        painel.abrir_pelo_atalho();
        let inicio = std::time::Instant::now();
        while matches!(
            painel.indicador(),
            Indicador::Verificar | Indicador::Consultando
        ) && inicio.elapsed() < std::time::Duration::from_secs(2)
        {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert_eq!(
            painel.indicador(),
            Indicador::Disponivel("v99.0.0".into(), Some("Novidades".into()))
        );
        painel.aberta = false;
        painel.abrir_pelo_atalho();
        assert!(!painel.reinicio_solicitado);
        janela.run();
        assert!(janela.query_by_label("Atualizar 1 máquina?").is_some());
        janela.get_by_label("Cancelar").click();
        janela.run();
        assert!(!janela.state().aberta);
        assert!(!janela.state().reinicio_solicitado);
        std::fs::remove_dir_all(raiz).expect("limpeza");
    }
}
