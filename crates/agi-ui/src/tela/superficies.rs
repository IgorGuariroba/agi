//! Ferramentas laterais. Uma aba por ferramenta, com estado independente.
mod arquivos;
pub(super) mod navegador;
pub(super) mod terminais;
mod terminal;
use super::{AppUi, Icone, TransporteDaemon, visual};
use agi_protocolo::ThreadId;
use eframe::egui::{self, Key, Ui};
use std::path::PathBuf;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Aba {
    Web,
    Terminal,
    Arquivos,
    Diff,
    Pr,
    Links,
    Dispositivo,
    Agentes,
    Chat,
}
use Aba::{Agentes, Arquivos, Chat, Diff, Dispositivo, Links, Pr, Terminal, Web};
const ABAS: [Aba; 9] = [
    Web,
    Terminal,
    Arquivos,
    Diff,
    Pr,
    Links,
    Dispositivo,
    Agentes,
    Chat,
];
impl Aba {
    fn dados(self) -> (&'static str, Icone, Key) {
        match self {
            Web => ("Navegador", Icone::Mundo, Key::B),
            Terminal => ("Terminal", Icone::Terminal, Key::T),
            Arquivos => ("Arquivos", Icone::Arquivos, Key::F),
            Diff => ("Diff", Icone::Diff, Key::D),
            Pr => ("Pull request", Icone::PullRequest, Key::P),
            Links => ("Itens vinculados", Icone::Link, Key::L),
            Dispositivo => ("Dispositivo", Icone::Dispositivo, Key::M),
            Agentes => ("Subagentes", Icone::Bot, Key::A),
            Chat => ("Chat paralelo", Icone::Chat, Key::S),
        }
    }
    fn disponivel(self) -> bool {
        !matches!(self, Pr | Links | Agentes | Dispositivo)
    }
}

#[derive(Default, Debug)]
pub(super) struct Painel {
    pub aberto: bool,
    ampliado: bool,
    area: Option<egui::Rect>,
    abas: Vec<Aba>,
    fechadas: Vec<Aba>,
    ativa: Option<Aba>,
    pasta: Option<PathBuf>,
    arquivos: arquivos::Explorador,
    diff: arquivos::Mudancas,
    pub(super) terminal: terminais::Terminais,
    web: navegador::Navegador,
    conversas: std::collections::HashMap<ThreadId, ThreadId>,
}
impl Painel {
    pub(super) fn navegador_ativo(&self) -> bool {
        self.aberto && self.ativa == Some(Web)
    }
    pub(super) fn atalho_web(&mut self, acao: crate::atalhos::AcaoAtalho) {
        self.web.atalho(acao);
    }
    pub(super) fn visualizar(&mut self, raiz: PathBuf, caminho: PathBuf) {
        self.abrir_arquivos();
        if self.pasta.as_ref() != Some(&raiz) {
            self.diff = arquivos::Mudancas::default();
        }
        self.pasta = Some(raiz);
        self.arquivos = arquivos::Explorador::novo(caminho);
    }
    pub(super) fn foco_terminal(&self, ctx: &egui::Context) -> bool {
        self.aberto && self.ativa == Some(Terminal) && self.terminal.tem_foco(ctx)
    }
    pub(super) fn tem_foco(&self, ctx: &egui::Context) -> bool {
        self.aberto
            && ctx
                .memory(egui::Memory::focused)
                .and_then(|id| ctx.read_response(id))
                .is_some_and(|r| self.area.is_some_and(|a| a.contains(r.rect.center())))
    }

    fn abrir(&mut self, aba: Aba) {
        if !self.abas.contains(&aba) {
            self.abas.push(aba);
        }
        self.ativa = Some(aba);
    }
    fn fechar(&mut self, aba: Aba) {
        let Some(i) = self.abas.iter().position(|a| *a == aba) else {
            return;
        };
        self.abas.remove(i);
        self.fechadas.push(aba);
        if self.ativa == Some(aba) {
            self.ativa = self.abas.get(i).or(self.abas.last()).copied();
        }
        match aba {
            Terminal => self.terminal = terminais::Terminais::default(),
            Web => self.web = navegador::Navegador::default(),
            Arquivos => self.arquivos = arquivos::Explorador::default(),
            Diff => self.diff = arquivos::Mudancas::default(),
            _ => {}
        }
    }
    fn menu(&mut self, ui: &mut Ui, popup: bool) {
        let largura = ui.available_width().min(if popup { 214. } else { 320. });
        for aba in ABAS {
            let (nome, icone, tecla) = aba.dados();
            let botao = egui::Button::image_and_text(icone.imagem(15.), nome)
                .image_tint_follows_text_color(true)
                .frame_when_inactive(false)
                .min_size(egui::vec2(largura, 28.))
                .shortcut_text(tecla.name());
            let r = ui.add_enabled(aba.disponivel(), botao);
            if !aba.disponivel() {
                r.on_disabled_hover_text(if aba == Dispositivo {
                    "A conexão com simuladores e emuladores ainda não está disponível no AGI."
                } else {
                    "Integração indisponível nesta versão"
                });
                continue;
            }
            if r.clicked()
                || (!ui.ctx().wants_keyboard_input()
                    && (popup || !egui::Popup::is_any_open(ui.ctx()))
                    && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, tecla)))
            {
                self.abrir(aba);
                if popup {
                    ui.close();
                }
            }
        }
    }
    fn topo(&mut self, ui: &mut Ui) {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 2.;
            let mut fechar = None;
            for aba in self.abas.iter().copied() {
                let (nome, icone, _) = aba.dados();
                let r = ui.add(
                    egui::Button::image_and_text(icone.imagem(14.), nome)
                        .image_tint_follows_text_color(true)
                        .selected(self.ativa == Some(aba))
                        .frame_when_inactive(false),
                );
                if r.clicked() {
                    self.ativa = Some(aba);
                }
                if r.middle_clicked()
                    || (self.ativa == Some(aba)
                        && Icone::Limpar.botao(ui, &format!("Fechar {nome}")).clicked())
                {
                    fechar = Some(aba);
                }
            }
            if let Some(aba) = fechar {
                self.fechar(aba);
            }
            let mais = Icone::Mais.botao(ui, "Abrir superfície");
            egui::Popup::menu(&mais)
                .width(224.)
                .show(|ui| self.menu(ui, true));
            let (icone, nome) = if self.ampliado {
                (Icone::Restaurar, "Restaurar painel")
            } else {
                (Icone::Expandir, "Ampliar painel")
            };
            if icone.botao(ui, nome).clicked() {
                self.ampliado = !self.ampliado;
            }
        });
    }
}

impl<T: TransporteDaemon> AppUi<T> {
    pub(super) fn desenhar_superficies(&mut self, ctx: &egui::Context) -> bool {
        if !self.superficies.aberto {
            return false;
        }
        let largura = ctx.available_rect().width();
        if largura < 720. || self.superficies.ampliado {
            egui::CentralPanel::default().show(ctx, |ui| self.conteudo_superficies(ui));
            true
        } else {
            egui::SidePanel::right("superficies")
                .default_width(largura * 0.44)
                .width_range(290. ..=largura - 410.)
                .frame(visual::lateral(ctx))
                .show(ctx, |ui| self.conteudo_superficies(ui));
            false
        }
    }
    fn conteudo_superficies(&mut self, ui: &mut Ui) {
        // A largura arrastada deve sobreviver à troca para uma aba de conteúdo estreito.
        ui.set_min_width(ui.available_width());
        let pasta = self
            .estado
            .thread_ativa()
            .and_then(|t| self.estado.projetos.iter().find(|p| p.id == t.projeto))
            .and_then(|p| p.caminho.clone());
        let painel = &mut self.superficies;
        painel.area = Some(ui.max_rect());
        if painel.pasta != pasta {
            painel.arquivos = arquivos::Explorador::default();
            painel.diff = arquivos::Mudancas::default();
            painel.pasta = pasta;
        }
        painel.topo(ui);
        ui.add_space(10.);
        let Some(aba) = painel.ativa else {
            egui::ScrollArea::vertical().show(ui, |ui| {
                ui.add_space(((ui.available_height() - 360.) / 2.).max(0.));
                ui.vertical_centered(|ui| {
                    ui.weak("Abrir uma superfície");
                    ui.add_space(8.);
                    ui.allocate_ui_with_layout(
                        egui::vec2(ui.available_width().min(320.), 306.),
                        egui::Layout::top_down(egui::Align::Min),
                        |ui| painel.menu(ui, false),
                    );
                });
            });
            return;
        };
        if aba == Chat {
            self.chat_paralelo(ui);
            return;
        }
        if painel.pasta.is_none() && aba != Web {
            ui.weak("Abra uma pasta de projeto para usar esta ferramenta.");
            let mut acoes = Vec::new();
            self.barra_lateral
                .form_adicionar_projeto(ui, &mut self.estado, &mut acoes);
            self.aplicar_acoes_barra(&acoes);
            return;
        }
        ui.push_id(aba.dados().0, |ui| match aba {
            Web => painel.web.desenhar(ui),
            _ => {
                if let Some(pasta) = &painel.pasta {
                    match aba {
                        Arquivos => painel.arquivos.desenhar(ui, pasta),
                        Diff => painel.diff.desenhar(ui, pasta, self.estado.ultima_seq),
                        Terminal if painel.terminal.desenhar(ui, pasta) => painel.fechar(Terminal),
                        _ => {}
                    }
                }
            }
        });
    }
    fn threads_do_chat_paralelo(&mut self) -> (agi_protocolo::ThreadId, agi_protocolo::ThreadId) {
        let origem = self
            .estado
            .thread_ativa
            .clone()
            .unwrap_or_else(|| self.estado.criar_thread_local(None));
        let projeto = self.estado.thread_ativa().map(|t| t.projeto.clone());
        let id = self
            .superficies
            .conversas
            .entry(origem.clone())
            .or_insert_with(|| self.estado.criar_thread_em_segundo_plano(projeto))
            .clone();
        (origem, id)
    }

    fn chat_paralelo(&mut self, ui: &mut Ui) {
        let (origem, id) = self.threads_do_chat_paralelo();
        let conectado = self.estado.conectado();
        let Some(t) = self.estado.threads.get_mut(&id) else {
            return;
        };
        let mut decisao = None;
        let mut adicionar = None;
        let mut resposta_clicada = None;
        ui.horizontal(|ui| {
            ui.strong("Chat paralelo");
            if let Some(turno) = t.turnos.last().filter(|t| !t.resposta.is_empty())
                && ui.button("Adicionar ao chat").clicked()
            {
                adicionar = Some(turno.resposta.clone());
            }
        });
        egui::ScrollArea::vertical()
            .max_height((ui.available_height() - 100.).max(80.))
            .auto_shrink([false, false])
            .stick_to_bottom(true)
            .show(ui, |ui| {
                for (indice, turno) in t.turnos.iter().enumerate() {
                    let ouvindo = super::botao_ouvir(
                        self.voz.as_ref(),
                        self.estado.dispositivo.voz.provedor,
                        &id,
                        turno.numero,
                    );
                    let mut acao = None;
                    super::desenhar_turno(ui, turno, conectado, &mut decisao, ouvindo, &mut acao);
                    if let Some(acao) = acao {
                        resposta_clicada = Some((indice, acao));
                    }
                }
                for pedido in &t.pedidos_aguardando_inicio {
                    ui.weak(pedido);
                }
                super::desenhar_fila(ui, t);
            });
        if let Some((indice, acao)) = resposta_clicada {
            self.acao_resposta(&id, indice, acao);
            return;
        }
        if let Some(a) = t
            .aprovacao_pendente_ativa()
            .filter(|a| a.ferramenta == "requestUserInput")
        {
            let id = a.id.clone();
            if let Some(d) = super::perguntas::formulario(ui, a, conectado, |_, _| {}) {
                self.enviar_decisao(&id, d);
            }
            return;
        }
        ui.add(
            egui::TextEdit::multiline(&mut t.rascunho)
                .desired_width(f32::INFINITY)
                .desired_rows(2)
                .hint_text("Pergunte no chat paralelo"),
        );
        let enviar = ui
            .add_enabled(
                conectado && !t.rascunho.trim().is_empty() && t.anexos.is_empty(),
                egui::Button::new("Enviar no chat paralelo"),
            )
            .clicked();
        if !enviar && decisao.is_none() && adicionar.is_none() {
            return;
        }
        let texto = t.rascunho.clone();
        if enviar
            && let Some(cmd) = self.estado.preparar_envio_configurado(
                Some(id),
                &texto,
                (!self.estado.modelo.is_empty()).then(|| self.estado.modelo.clone()),
                self.estado.esforco,
            )
        {
            self.despachar(cmd);
        }
        if let Some((id, d)) = decisao {
            self.enviar_decisao(&id, d);
        }
        if let Some(resposta) = adicionar {
            let destino = self
                .estado
                .threads
                .get_mut(&origem)
                .map_or(&mut self.estado.rascunho_inicial, |t| &mut t.rascunho);
            if !destino.is_empty() {
                destino.push('\n');
            }
            destino.push_str(&resposta);
        }
    }
}

impl Painel {
    pub(super) fn alternar(&mut self, acao: crate::atalhos::AcaoAtalho) {
        use crate::atalhos::AcaoAtalho as A;
        match acao {
            A::Ampliar => self.ampliado = !self.ampliado,
            A::NovoPainel => self.ativa = None,
            A::FecharPainel => {
                if let Some(aba) = self.ativa {
                    self.fechar(aba);
                    self.aberto = !self.abas.is_empty();
                } else {
                    self.aberto = false;
                }
            }
            A::Reabrir => {
                if let Some(aba) = self.fechadas.pop() {
                    self.aberto = true;
                    self.abrir(aba);
                }
            }
            A::Arquivos | A::Navegador | A::Diff => {
                let aba = match acao {
                    A::Arquivos => Arquivos,
                    A::Navegador => Web,
                    _ => Diff,
                };
                self.aberto = !self.aberto || self.ativa != Some(aba);
                if self.aberto {
                    self.abrir(aba);
                }
            }
            _ => {}
        }
    }
    pub(super) fn abrir_arquivos(&mut self) {
        self.aberto = true;
        self.abrir(Arquivos);
    }
    pub(super) fn abrir_diff(&mut self) {
        self.aberto = true;
        self.abrir(Diff);
    }
    pub(super) fn abrir_chat(&mut self) {
        self.aberto = true;
        self.abrir(Chat);
    }
    pub(super) fn paralelo<'a>(
        &'a self,
        estado: &'a crate::estado::EstadoApp,
    ) -> Option<&'a crate::estado::EstadoThread> {
        estado
            .threads
            .get(self.conversas.get(estado.thread_ativa.as_ref()?)?)
    }
}
