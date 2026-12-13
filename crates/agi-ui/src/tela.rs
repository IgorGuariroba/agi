//! Camada visual em `egui` para M1.5, barra lateral M2.1 e atalhos M2.7.

use std::collections::BTreeMap;
use std::path::PathBuf;
mod atualizacoes;
mod barra_lateral;
mod entrada;
mod lucide;
mod projetos;
mod superficies;
use lucide::Icone;
pub mod visual;
use atualizacoes::Painel;

use agi_protocolo::{AprovacaoId, Comando, ComandoId, Decisao, Esforco, ThreadId};
use eframe::egui;

use crate::atalhos::{AcaoAtalho, MapaAtalhos};
use crate::estado::{
    AprovacaoUi, EstadoApp, EstadoAprovacao, EstadoConexao, EstadoThread, EstadoTurno,
    ResultadoAplicacao, TurnoUi, id_do_pedido,
};
use crate::transporte::{MensagemTransporte, TransporteDaemon};

#[derive(Debug, Default)]
struct EditorAtalhos {
    aberto: bool,
    campos: BTreeMap<AcaoAtalho, String>,
    erro: Option<String>,
    status: Option<String>,
}

impl EditorAtalhos {
    fn abrir(&mut self, atalhos: &MapaAtalhos) {
        self.sincronizar(atalhos);
        self.erro = None;
        self.status = None;
        self.aberto = true;
    }

    fn sincronizar(&mut self, atalhos: &MapaAtalhos) {
        self.campos = AcaoAtalho::TODAS
            .into_iter()
            .map(|acao| (acao, atalhos.combinacao(acao).to_string()))
            .collect();
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FocoPendente {
    Busca,
    Compositor,
}

/// Aplicação principal da interface conectada a um [`TransporteDaemon`].
#[derive(Debug)]
pub struct AppUi<T: TransporteDaemon> {
    estado: EstadoApp,
    transporte: T,
    atalhos: MapaAtalhos,
    caminho_atalhos: Option<PathBuf>,
    entrada: entrada::Entrada,
    projetos: projetos::Projetos,
    superficies: superficies::Painel,
    gaveta: superficies::terminal::Terminal,
    gaveta_aberta: bool,
    barra_lateral: barra_lateral::BarraLateral,
    barra_lateral_visivel: bool,
    foco_pendente: Option<FocoPendente>,
    editor_atalhos: EditorAtalhos,
    conectado_antes: bool,
    atualizacoes: Painel,
    filas: Option<crate::filas::ArquivoFilas>,
    barra_persistencia: Option<crate::barra_estado::ArquivoBarra>,
}

impl<T: TransporteDaemon> AppUi<T> {
    /// Cria a interface com o transporte, mapa de atalhos e caminho opcional de
    /// persistência em disco.
    #[must_use]
    pub fn new(transporte: T, atalhos: MapaAtalhos, caminho_atalhos: Option<PathBuf>) -> Self {
        Self {
            estado: EstadoApp::new(),
            transporte,
            atalhos,
            caminho_atalhos,
            entrada: entrada::Entrada::default(),
            projetos: projetos::Projetos::default(),
            superficies: superficies::Painel::default(),
            gaveta: superficies::terminal::Terminal::default(),
            gaveta_aberta: false,
            barra_lateral: barra_lateral::BarraLateral::default(),
            barra_lateral_visivel: true,
            foco_pendente: None,
            editor_atalhos: EditorAtalhos::default(),
            conectado_antes: false,
            atualizacoes: Painel::default(),
            filas: None,
            barra_persistencia: None,
        }
    }

    /// Recupera pedidos locais sem enviar novamente os que ficaram sem confirmação.
    pub fn configurar_filas(&mut self, caminho: PathBuf) {
        let mut arquivo = crate::filas::ArquivoFilas::novo(caminho);
        match arquivo.restaurar(&mut self.estado) {
            Ok(()) => {
                self.filas = Some(arquivo);
            }
            Err(e) => self.estado.registrar_aviso(format!(
                "Não foi possível restaurar as filas. O arquivo foi preservado e novos pedidos na Fila não serão salvos: {e}"
            )),
        }
    }

    /// Restaura e passa a persistir os metadados locais da barra lateral.
    pub fn configurar_barra(&mut self, caminho: PathBuf) {
        let mut arquivo = crate::barra_estado::ArquivoBarra::novo(caminho);
        match arquivo.restaurar(&mut self.estado) {
            Ok(()) => {
                self.barra_persistencia = Some(arquivo);
            }
            Err(e) => self.estado.registrar_aviso(format!(
                "Não foi possível restaurar o estado da barra lateral: {e}"
            )),
        }
    }

    /// Liga o controlador assíncrono de atualização à tela de configurações.
    pub fn configurar_atualizacoes(&mut self, ctx: &egui::Context) {
        self.atualizacoes.iniciar(ctx);
    }

    /// Estado puro da aplicação (útil para inspeção em testes).
    #[must_use]
    pub const fn estado(&self) -> &EstadoApp {
        &self.estado
    }

    /// Acesso mutável ao estado puro da aplicação.
    pub const fn estado_mut(&mut self) -> &mut EstadoApp {
        &mut self.estado
    }

    /// Transporte configurado na aplicação.
    #[must_use]
    pub const fn transporte(&self) -> &T {
        &self.transporte
    }

    /// Acesso mutável ao transporte (útil para injetar eventos em testes).
    pub const fn transporte_mut(&mut self) -> &mut T {
        &mut self.transporte
    }

    /// Mapa de atalhos atualmente ativo.
    #[must_use]
    pub const fn atalhos(&self) -> &MapaAtalhos {
        &self.atalhos
    }

    /// Indica se a barra lateral esquerda está visível.
    #[must_use]
    pub const fn barra_lateral_visivel(&self) -> bool {
        self.barra_lateral_visivel
    }

    /// Indica se a janela de configuração de atalhos está aberta.
    #[must_use]
    pub const fn editor_atalhos_aberto(&self) -> bool {
        self.editor_atalhos.aberto
    }

    /// Drena todas as mensagens pendentes do transporte e atualiza o estado.
    pub fn processar_transporte(&mut self) {
        while let Some(msg) = self.transporte.receber() {
            match msg {
                MensagemTransporte::Conexao(estado_conexao) => {
                    let conectado_agora = matches!(estado_conexao, EstadoConexao::Conectado);
                    let virou_conectado = conectado_agora && !self.conectado_antes;
                    self.conectado_antes = conectado_agora;
                    self.estado.conexao = estado_conexao;
                    if virou_conectado {
                        for cmd in self.estado.comandos_decisao_pendentes() {
                            if let Err(e) = self.transporte.enviar(cmd) {
                                self.estado.registrar_aviso(format!(
                                    "Falha ao reenviar decisão pendente: {e}"
                                ));
                            }
                        }
                    }
                }
                MensagemTransporte::Evento(evento) => match self.estado.aplicar_evento(evento) {
                    ResultadoAplicacao::Aplicado => {
                        self.transporte
                            .registrar_sequencia_aplicada(self.estado.ultima_seq);
                    }
                    ResultadoAplicacao::Duplicado => {}
                    ResultadoAplicacao::Lacuna { .. } => {
                        self.transporte.reconectar_agora();
                    }
                },
                MensagemTransporte::Recusa(r) => {
                    self.devolver_pedido(&r.thread, &r.recusado, &r.motivo);
                }
                MensagemTransporte::ComandoNaoEnviado(cmd, erro) => {
                    self.tratar_nao_enviado(&cmd, &erro);
                }
                MensagemTransporte::AvisoProtocolo(aviso) => {
                    self.estado.registrar_aviso(aviso);
                }
            }
        }
    }

    /// Processa novidades do daemon, atalhos e desenha todos os painéis.
    pub fn desenhar(&mut self, ctx: &egui::Context) {
        visual::configurar(ctx);
        self.processar_transporte();
        self.entrada.atualizar(ctx, &mut self.estado);
        self.processar_atalhos(ctx);

        // A barra lateral ocupa toda a altura da janela (de cima a baixo), como no T3 Code.
        if self.barra_lateral_visivel {
            let mut focar_busca = self.foco_pendente == Some(FocoPendente::Busca);
            let acoes = self.barra_lateral.desenhar(
                ctx,
                &mut self.estado,
                &self.atalhos,
                &mut focar_busca,
                self.projetos.aberto,
            );
            if !focar_busca && self.foco_pendente == Some(FocoPendente::Busca) {
                self.foco_pendente = None;
            }
            self.aplicar_acoes_barra(&acoes);
        }

        self.desenhar_barra_superior(ctx);
        let ampliado = self.desenhar_superficies(ctx);
        let paralelo = self
            .superficies
            .paralelo(&self.estado)
            .map(|t| (t.titulo_exibido(), t.turno_em_andamento()));
        let acao = self.projetos.desenhar(
            ctx,
            &mut self.estado,
            paralelo.as_ref(),
            self.atalhos.combinacao(AcaoAtalho::AbrirExternamente),
        );
        match acao {
            Some(projetos::Acao::Arquivos) => {
                self.superficies.abrir_arquivos();
                self.projetos.aberto = false;
            }
            Some(projetos::Acao::Diff) => {
                self.superficies.abrir_diff();
                self.projetos.aberto = false;
            }
            Some(projetos::Acao::Chat) => {
                self.superficies.abrir_chat();
                self.projetos.aberto = false;
            }
            Some(projetos::Acao::Script(cmd)) => {
                self.gaveta.preencher(cmd);
                self.gaveta_aberta = true;
            }
            None => {}
        }
        if !ampliado {
            if self.gaveta_aberta {
                egui::TopBottomPanel::bottom("gaveta_terminal")
                    .resizable(true)
                    .default_height(280.)
                    .min_height(160.)
                    .max_height((ctx.available_rect().height() * 0.65).max(160.))
                    .show(ctx, |ui| {
                        ui.horizontal(|ui| {
                            Icone::Terminal.mostrar(ui);
                            ui.strong("Terminal");
                            if Icone::Limpar.botao(ui, "Ocultar terminal").clicked() {
                                self.gaveta_aberta = false;
                            }
                        });
                        let pasta = self
                            .estado
                            .thread_ativa()
                            .and_then(|t| self.estado.projetos.iter().find(|p| p.id == t.projeto))
                            .and_then(|p| p.caminho.clone())
                            .or_else(|| std::env::current_dir().ok());
                        if let Some(pasta) = pasta {
                            self.gaveta.desenhar(ui, &pasta);
                        }
                    });
            }
            self.desenhar_compositor(ctx);
            self.desenhar_painel_central(ctx);
        }
        // Depois da tela: os cliques e edições deste quadro valem para a Fila
        // que o usuário estava vendo.
        self.despachar_filas(ctx);
        if let Some(filas) = &mut self.filas
            && let Err(e) = filas.salvar_se_mudou(&self.estado)
        {
            self.estado.registrar_aviso(format!(
                "Falha ao salvar as filas. Pedidos mantidos apenas em memória até a próxima mudança: {e}"
            ));
        }
        if let Some(barra) = &mut self.barra_persistencia
            && let Err(e) = barra.salvar_se_mudou(&self.estado)
        {
            self.estado
                .registrar_aviso(format!("Falha ao salvar o estado da barra lateral: {e}"));
        }
        // Inclui a edição do compositor deste quadro na decisão de reinício.
        self.atualizacoes.desenhar(ctx, &self.estado);
        if self.editor_atalhos.aberto {
            self.desenhar_editor_atalhos(ctx);
        }
    }

    fn processar_atalhos(&mut self, ctx: &egui::Context) {
        if self.editor_atalhos.aberto {
            let fechou_por_esc = ctx.input_mut(|input| {
                let pos = input.events.iter().position(|ev| {
                    matches!(
                        ev,
                        egui::Event::Key {
                            key: egui::Key::Escape,
                            pressed: true,
                            repeat: false,
                            modifiers,
                            ..
                        } if modifiers.is_none()
                    )
                });
                if let Some(idx) = pos {
                    input.events.remove(idx);
                    true
                } else {
                    false
                }
            });
            if fechou_por_esc {
                self.editor_atalhos.aberto = false;
            }
            return;
        }

        let painel = self.superficies.tem_foco(ctx);
        let em_campo_texto = ctx.wants_keyboard_input();
        if let Some(acao) = self.atalhos.consumir_acao(ctx, em_campo_texto, |acao| {
            (!painel
                || matches!(
                    acao,
                    AcaoAtalho::Detalhes
                        | AcaoAtalho::Gaveta
                        | AcaoAtalho::Superficies
                        | AcaoAtalho::AbrirExternamente
                ))
                && self.pode_executar_atalho(acao)
        }) {
            self.executar_acao_atalho(acao);
        }
    }

    fn pode_executar_atalho(&self, acao: AcaoAtalho) -> bool {
        let conectado = self.estado.conectado();
        let ativa = self.estado.thread_ativa();
        match acao {
            AcaoAtalho::EnviarPedido => {
                let rascunho = ativa.map_or(self.estado.rascunho_inicial.as_str(), |t| {
                    t.rascunho.as_str()
                });
                conectado
                    && (!rascunho.trim().is_empty() || ativa.is_some_and(|t| !t.anexos.is_empty()))
            }
            AcaoAtalho::InterromperTurno => {
                conectado
                    && ativa.is_some_and(|t| t.turno_em_andamento() && !t.interrupcao_solicitada())
            }
            AcaoAtalho::AprovarPendente | AcaoAtalho::RecusarPendente => {
                conectado
                    && ativa
                        .and_then(EstadoThread::aprovacao_pendente_ativa)
                        .is_some_and(|a| {
                            matches!(
                                a.estado,
                                EstadoAprovacao::Pendente {
                                    decisao_enviada: None
                                }
                            )
                        })
            }
            AcaoAtalho::NovaThread
            | AcaoAtalho::FocarBusca
            | AcaoAtalho::AlternarBarraLateral
            | AcaoAtalho::Detalhes
            | AcaoAtalho::Gaveta
            | AcaoAtalho::Superficies
            | AcaoAtalho::AbrirAtalhos => true,
            AcaoAtalho::ProximaThread | AcaoAtalho::ThreadAnterior => {
                !self.estado.threads_filtradas().is_empty()
            }
            AcaoAtalho::AbrirExternamente => projetos::pasta_ativa(&self.estado).is_some(),
            AcaoAtalho::VoltarThread => self.estado.pode_voltar(),
            AcaoAtalho::AvancarThread => self.estado.pode_avancar(),
        }
    }

    fn executar_acao_atalho(&mut self, acao: AcaoAtalho) {
        match acao {
            AcaoAtalho::AbrirExternamente => {
                if let Some(pasta) = projetos::pasta_ativa(&self.estado) {
                    self.projetos.abrir_selecionado(pasta);
                }
            }
            AcaoAtalho::Detalhes => {
                self.projetos.aberto = !self.projetos.aberto;
                self.superficies.aberto = false;
            }
            AcaoAtalho::Gaveta => {
                self.gaveta_aberta = !self.gaveta_aberta;
            }
            AcaoAtalho::Superficies => {
                self.superficies.aberto = !self.superficies.aberto;
                self.projetos.aberto = false;
            }
            AcaoAtalho::EnviarPedido => self.enviar_pedido_ativo(),
            AcaoAtalho::InterromperTurno => self.interromper_turno_ativo(),
            AcaoAtalho::AprovarPendente => self.decidir_aprovacao_ativa(Decisao::Aprovar),
            AcaoAtalho::RecusarPendente => self.decidir_aprovacao_ativa(Decisao::Recusar),
            AcaoAtalho::NovaThread => {
                let projeto = self
                    .estado
                    .filtro_projeto
                    .clone()
                    .or_else(|| self.estado.thread_ativa().map(|t| t.projeto.clone()));
                self.estado.criar_thread_local(projeto);
                self.foco_pendente = Some(FocoPendente::Compositor);
            }
            AcaoAtalho::FocarBusca => {
                self.barra_lateral_visivel = true;
                self.foco_pendente = Some(FocoPendente::Busca);
            }
            AcaoAtalho::AlternarBarraLateral => {
                self.barra_lateral_visivel = !self.barra_lateral_visivel;
            }
            AcaoAtalho::ProximaThread => {
                self.estado.navegar_thread(1);
            }
            AcaoAtalho::ThreadAnterior => {
                self.estado.navegar_thread(-1);
            }
            AcaoAtalho::VoltarThread => {
                self.estado.voltar_thread();
            }
            AcaoAtalho::AvancarThread => {
                self.estado.avancar_thread();
            }
            AcaoAtalho::AbrirAtalhos => {
                self.editor_atalhos.abrir(&self.atalhos);
            }
        }
    }

    fn aplicar_acoes_barra(&mut self, acoes: &[barra_lateral::AcaoBarra]) {
        for &acao in acoes {
            match acao {
                barra_lateral::AcaoBarra::OcultarBarra => {
                    self.barra_lateral_visivel = false;
                }
                barra_lateral::AcaoBarra::NovaThread { no_projeto_atual } => {
                    let projeto = if no_projeto_atual {
                        self.estado.thread_ativa().map(|t| t.projeto.clone())
                    } else {
                        self.estado
                            .filtro_projeto
                            .clone()
                            .or_else(|| self.estado.thread_ativa().map(|t| t.projeto.clone()))
                    };
                    self.estado.criar_thread_local(projeto);
                    self.foco_pendente = Some(FocoPendente::Compositor);
                }
                barra_lateral::AcaoBarra::AbrirConfiguracoes => {
                    self.editor_atalhos.abrir(&self.atalhos);
                }
                barra_lateral::AcaoBarra::AlternarAmbiente => {
                    self.projetos.aberto = !self.projetos.aberto;
                    self.superficies.aberto = false;
                }
                barra_lateral::AcaoBarra::AbrirAtualizacoes => {
                    self.atualizacoes.aberta = true;
                }
                barra_lateral::AcaoBarra::Reconectar => {
                    self.transporte.reconectar_agora();
                }
                barra_lateral::AcaoBarra::ProjetoAberto => {
                    self.projetos.aberto = !self.superficies.aberto;
                    self.foco_pendente = Some(FocoPendente::Compositor);
                }
            }
        }
    }

    fn enviar_pedido_ativo(&mut self) {
        if !self.estado.conectado() {
            return;
        }
        let thread = self.estado.thread_ativa.clone();
        let (texto, anexos) = match entrada::pedido(&self.estado) {
            Ok(texto) => texto,
            Err(e) => {
                self.estado.registrar_aviso(e);
                return;
            }
        };
        let modelo =
            (!self.estado.modelo.trim().is_empty()).then(|| self.estado.modelo.trim().to_owned());
        let esforco = self.estado.esforco;
        if let Some(cmd) = self
            .estado
            .preparar_envio_com_anexos(thread, &texto, modelo, esforco, anexos)
        {
            self.despachar(&cmd);
        }
    }

    fn despachar_filas(&mut self, ctx: &egui::Context) {
        if !self.estado.conectado() {
            return;
        }
        for id in self.estado.ordem_threads.clone() {
            let pausada = |e: &EstadoApp| e.threads.get(&id).is_some_and(|t| t.fila_pausada);
            let antes = pausada(&self.estado);
            let comando = self.estado.proximo_da_fila(&id);
            if comando.is_some() || pausada(&self.estado) != antes {
                ctx.request_repaint();
            }
            if let Some(cmd) = comando {
                self.despachar(&cmd);
            }
        }
    }

    fn despachar(&mut self, cmd: &Comando) {
        if let Comando::EnviarPedido { thread, .. }
        | Comando::EnviarMultimodal { thread, .. }
        | Comando::EnviarNoProjeto { thread, .. }
        | Comando::EnviarPedidoConfigurado { thread, .. } = cmd
            && let Some(t) = self.estado.threads.get_mut(thread)
        {
            t.envio = Some(cmd.clone());
        }
        if let Err(e) = self.transporte.enviar(cmd.clone()) {
            self.tratar_nao_enviado(cmd, &e);
        }
    }

    fn tratar_nao_enviado(&mut self, cmd: &Comando, erro: &str) {
        if let Some((id, thread)) = id_do_pedido(cmd) {
            self.devolver_pedido(thread, id, erro);
        } else {
            self.estado
                .registrar_aviso(format!("Falha ao enviar comando: {erro}"));
        }
    }

    fn devolver_pedido(&mut self, thread: &ThreadId, id: &ComandoId, motivo: &str) {
        if self.estado.devolver_pedido(thread, id) {
            self.estado
                .registrar_aviso(format!("Pedido devolvido à Fila: {motivo}"));
        }
    }

    fn interromper_turno_ativo(&mut self) {
        if !self.estado.conectado() {
            return;
        }
        let Some(thread) = self.estado.thread_ativa.clone() else {
            return;
        };
        if let Some(cmd) = self.estado.preparar_interrupcao(&thread)
            && let Err(e) = self.transporte.enviar(cmd)
        {
            self.estado
                .registrar_aviso(format!("Falha ao enviar interrupção: {e}"));
        }
    }

    fn decidir_aprovacao_ativa(&mut self, decisao: Decisao) {
        let Some(aprov_id) = self
            .estado
            .thread_ativa()
            .and_then(EstadoThread::aprovacao_pendente_ativa)
            .map(|a| a.id.clone())
        else {
            return;
        };
        self.enviar_decisao(&aprov_id, decisao);
    }

    fn enviar_decisao(&mut self, aprovacao: &AprovacaoId, decisao: Decisao) {
        if !self.estado.conectado() {
            return;
        }
        if let Some(cmd) = self.estado.preparar_decisao(aprovacao, decisao)
            && let Err(e) = self.transporte.enviar(cmd)
        {
            self.estado
                .registrar_aviso(format!("Falha ao enviar decisão: {e}"));
        }
    }

    fn controles_paineis(&mut self, ui: &mut egui::Ui) {
        ui.spacing_mut().item_spacing.x = 4.;
        for (icone, nome, acao, ativo) in [
            (
                Icone::Ambiente,
                "Superfícies",
                AcaoAtalho::Superficies,
                self.superficies.aberto,
            ),
            (
                Icone::Gaveta,
                "Gaveta do terminal",
                AcaoAtalho::Gaveta,
                self.gaveta_aberta,
            ),
            (
                Icone::Resumo,
                "Ambiente",
                AcaoAtalho::Detalhes,
                self.projetos.aberto,
            ),
        ] {
            let r = ui.add(
                egui::Button::image(icone.imagem(16.))
                    .image_tint_follows_text_color(true)
                    .selected(ativo)
                    .frame_when_inactive(ativo)
                    .min_size(egui::Vec2::splat(28.)),
            );
            visual::rotulo(&r, nome);
            if r.on_hover_text(format!(
                "{} ({})",
                acao.rotulo(),
                self.atalhos.combinacao(acao)
            ))
            .clicked()
            {
                self.executar_acao_atalho(acao);
            }
        }
    }
    fn desenhar_barra_superior(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::top("barra_superior")
            .exact_height(42.)
            .show_separator_line(false)
            .frame(
                egui::Frame::NONE
                    .fill(ctx.style().visuals.panel_fill)
                    .inner_margin(egui::Margin::symmetric(12, 0)),
            )
            .show(ctx, |ui| {
                ui.horizontal_centered(|ui| {
                    if !self.barra_lateral_visivel {
                        if Icone::Lateral
                            .controle(ui, "Barra lateral", true, false)
                            .clicked()
                        {
                            self.barra_lateral_visivel = true;
                        }
                        ui.strong("AGI");
                        ui.add_space(10.);
                    }
                    let cabecalho = self.estado.thread_ativa().map(|t| {
                        (
                            self.estado.nome_curto_projeto(&t.projeto).to_owned(),
                            t.titulo_exibido(),
                        )
                    });
                    if let Some((projeto_curto, titulo_thread)) = cabecalho {
                        barra_lateral::desenhar_selo_projeto(ui, &projeto_curto, 18.0, false);
                        ui.weak(&projeto_curto);
                        ui.weak("/");
                        let largura = (ui.available_width() - 274.).max(40.);
                        ui.allocate_ui(egui::vec2(largura, 24.), |ui| {
                            ui.add(egui::Label::new(titulo_thread).truncate());
                        });
                    } else {
                        ui.weak("Nova conversa");
                    }

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        self.controles_paineis(ui);
                        if !self.barra_lateral_visivel {
                            if Icone::Configuracao.botao(ui, "Atalhos").clicked() {
                                self.editor_atalhos.abrir(&self.atalhos);
                            }
                            if Icone::Atualizar.botao(ui, "Atualizações").clicked() {
                                self.atualizacoes.aberta = true;
                            }
                        }
                        if !self.estado.conectado() {
                            ui.colored_label(ui.visuals().warn_fg_color, "●")
                                .on_hover_text(format!(
                                    "Daemon desconectado · seq {}",
                                    self.estado.ultima_seq.0
                                ));
                        }
                        if !self.estado.conectado()
                            && !matches!(self.estado.conexao, EstadoConexao::ErroConfiguracao(_))
                            && ui.button("Reconectar").clicked()
                        {
                            self.transporte.reconectar_agora();
                        }
                    });
                });
            });
    }

    fn opcoes_turno(&mut self, ui: &mut egui::Ui) {
        if let Some(t) = self
            .estado
            .thread_ativa
            .as_ref()
            .and_then(|id| self.estado.threads.get_mut(id))
        {
            use agi_protocolo::Agente;
            let antes = t.agente;
            ui.add_enabled_ui(
                !t.turno_em_andamento() && t.envio.is_none() && t.fila.is_empty(),
                |ui| {
                    egui::ComboBox::from_label("Agente")
                        .selected_text(match t.agente {
                            None => "Padrão",
                            Some(Agente::Claude) => "Claude",
                            Some(Agente::Codex) => "Codex",
                        })
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut t.agente, None, "Padrão");
                            ui.selectable_value(&mut t.agente, Some(Agente::Claude), "Claude");
                            ui.selectable_value(&mut t.agente, Some(Agente::Codex), "Codex");
                        });
                },
            );
            if antes != t.agente {
                self.estado.modelo.clear();
                self.estado.esforco = None;
            }
        }
        let modelo = ui.add(
            egui::TextEdit::singleline(&mut self.estado.modelo)
                .hint_text("Modelo padrão")
                .desired_width(116.0),
        );
        visual::rotulo(&modelo, "Modelo");
        egui::ComboBox::from_label("Esforço")
            .selected_text(self.estado.esforco.map_or("padrão", Esforco::nome))
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut self.estado.esforco, None, "padrão");
                for nivel in [Esforco::Low, Esforco::Medium, Esforco::High] {
                    ui.selectable_value(&mut self.estado.esforco, Some(nivel), nivel.nome());
                }
            });
    }

    fn campo_pedido(&mut self, ui: &mut egui::Ui, salt_thread: String) -> bool {
        let rascunho = match self
            .estado
            .thread_ativa
            .as_ref()
            .and_then(|id| self.estado.threads.get_mut(id))
        {
            Some(t) => &mut t.rascunho,
            None => &mut self.estado.rascunho_inicial,
        };

        let resp_pedido = egui::ScrollArea::vertical()
            .id_salt(("rascunho", &salt_thread))
            .max_height(115.)
            .show(ui, |ui| {
                ui.add(
                    egui::TextEdit::multiline(rascunho)
                        .id_salt(("campo_pedido", salt_thread))
                        .frame(false)
                        .hint_text("Escreva uma mensagem…")
                        .desired_rows(3)
                        .desired_width(f32::INFINITY),
                )
            })
            .inner;
        visual::rotulo(&resp_pedido, "Pedido");
        if self.foco_pendente == Some(FocoPendente::Compositor) {
            resp_pedido.request_focus();
            self.foco_pendente = None;
        }
        rascunho.trim().is_empty()
    }
    fn desenhar_compositor(&mut self, ctx: &egui::Context) {
        let conectado = self.estado.conectado();
        let turno_ativo = self
            .estado
            .thread_ativa()
            .is_some_and(EstadoThread::turno_em_andamento);
        let interrupcao_solicitada = self
            .estado
            .thread_ativa()
            .is_some_and(EstadoThread::interrupcao_solicitada);
        let salt_thread = self
            .estado
            .thread_ativa
            .as_ref()
            .map_or_else(String::new, |id| id.0.clone());

        let mut clicou_enviar = false;
        let mut clicou_interromper = false;

        egui::TopBottomPanel::bottom("compositor_thread")
            .show_separator_line(false)
            .frame(
                egui::Frame::NONE
                    .fill(ctx.style().visuals.panel_fill)
                    .inner_margin(16),
            )
            .show(ctx, |ui| {
                visual::coluna(ui, |ui| {
                    egui::Frame::NONE
                        .inner_margin(12)
                        .corner_radius(9)
                        .stroke(ui.visuals().window_stroke)
                        .fill(ui.visuals().panel_fill)
                        .show(ui, |ui| {
                            entrada::listar(ui, &mut self.estado);
                            let rascunho_vazio = self.campo_pedido(ui, salt_thread)
                                && self
                                    .estado
                                    .thread_ativa()
                                    .is_none_or(|t| t.anexos.is_empty());
                            ui.add_space(4.0);
                            ui.horizontal_top(|ui| {
                                self.entrada.clipe(ui, &mut self.estado);
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center)
                                        .with_main_wrap(true),
                                    |ui| {
                                        let pode_enviar = conectado && !rascunho_vazio;
                                        let acao = if turno_ativo && !rascunho_vazio {
                                            "Enfileirar"
                                        } else {
                                            "Enviar"
                                        };
                                        let enviar = ui.add_enabled(
                                            pode_enviar,
                                            egui::Button::image(
                                                Icone::Subir
                                                    .imagem(17.)
                                                    .tint(ui.visuals().panel_fill),
                                            )
                                            .fill(ui.visuals().hyperlink_color)
                                            .corner_radius(15)
                                            .min_size(egui::vec2(30., 30.)),
                                        );
                                        visual::rotulo(&enviar, acao);
                                        clicou_enviar = enviar
                                            .on_hover_text(format!(
                                                "{acao} ({})",
                                                self.atalhos.combinacao(AcaoAtalho::EnviarPedido)
                                            ))
                                            .clicked();
                                        let pode_interromper =
                                            conectado && turno_ativo && !interrupcao_solicitada;
                                        if turno_ativo {
                                            clicou_interromper = Icone::Parar
                                                .controle(
                                                    ui,
                                                    "Interromper",
                                                    pode_interromper,
                                                    false,
                                                )
                                                .clicked();
                                        }
                                        self.entrada.controles(ui, &mut self.estado);
                                        self.opcoes_turno(ui);
                                    },
                                );
                            });
                        });
                });
            });

        if clicou_enviar {
            self.enviar_pedido_ativo();
        }
        if clicou_interromper {
            self.interromper_turno_ativo();
        }
    }

    fn desenhar_painel_central(&mut self, ctx: &egui::Context) {
        let conectado = self.estado.conectado();
        let mut decisao_clicada: Option<(AprovacaoId, Decisao)> = None;
        let mut limpar_avisos = false;
        let mut recuperar = None;

        egui::CentralPanel::default().show(ctx, |ui| {
            self.desenhar_faixas_aviso(ui, &mut limpar_avisos);

            visual::coluna(ui,|ui|{
            let Some(thread) = self.estado.thread_ativa().cloned() else {
                visual::inicio(ui);
                return;
            };
            egui::ScrollArea::vertical()
                .id_salt("historico_thread")
                .auto_shrink([false, false])
                .stick_to_bottom(true)
                .show(ui, |ui| {
                    if thread.turnos.is_empty() && thread.pedidos_aguardando_inicio.is_empty() && thread.fila.is_empty() {
                        visual::inicio(ui);
                        return;
                    }
                    for turno in &thread.turnos {
                        desenhar_turno(ui, turno, conectado, &mut decisao_clicada);
                        ui.add_space(8.0);
                    }
                    if let Some(t) = self.estado.threads.get_mut(&thread.id) {
                        desenhar_fila(ui, t);
                    }
                    for (idx, pedido) in thread.pedidos_aguardando_inicio.iter().enumerate() {
                        ui.push_id(("aguardando", idx), |ui| {
                            egui::Frame::group(ui.style()).show(ui, |ui| {
                                ui.weak("Enviado ao daemon — aguardando início do Turno");
                                ui.label(pedido);
                                if thread.envio.is_some() && ui.button("Recuperar na fila").on_hover_text("Confira se o daemon recebeu o pedido antes de reenviar.").clicked(){recuperar.clone_from(&thread.envio);}
                            });
                        });
                    }
                });
        });});

        if let Some((id, thread)) = recuperar.as_ref().and_then(id_do_pedido) {
            self.devolver_pedido(
                thread,
                id,
                "Sem confirmação. Verifique o histórico antes de retomar a fila.",
            );
        }
        if limpar_avisos {
            self.estado.limpar_avisos();
        }
        if let Some((aprov_id, decisao)) = decisao_clicada {
            self.enviar_decisao(&aprov_id, decisao);
        }
    }

    fn desenhar_faixas_aviso(&self, ui: &mut egui::Ui, limpar_avisos: &mut bool) {
        match &self.estado.conexao {
            EstadoConexao::Conectado => {}
            EstadoConexao::Conectando => {
                egui::Frame::group(ui.style()).show(ui, |ui| {
                    ui.label("Conectando ao agi-daemon...");
                });
            }
            EstadoConexao::Reconectando { tentativa, motivo } => {
                egui::Frame::group(ui.style()).show(ui, |ui| {
                    ui.colored_label(
                        ui.visuals().warn_fg_color,
                        format!(
                            "Desconectado do daemon (tentativa {tentativa}): {motivo}. \
                             Reconectando automaticamente..."
                        ),
                    );
                });
            }
            EstadoConexao::ErroConfiguracao(motivo) => {
                egui::Frame::group(ui.style()).show(ui, |ui| {
                    ui.colored_label(
                        ui.visuals().error_fg_color,
                        format!("Socket do daemon indisponível: {motivo}"),
                    );
                });
            }
        }

        if !self.estado.avisos.is_empty() {
            egui::Frame::group(ui.style()).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.strong("Avisos");
                    if ui.button("Dispensar").clicked() {
                        *limpar_avisos = true;
                    }
                });
                for aviso in &self.estado.avisos {
                    ui.label(aviso);
                }
            });
        }
    }

    fn desenhar_editor_atalhos(&mut self, ctx: &egui::Context) {
        let mut aplicar = false;
        let mut restaurar = false;
        let mut fechar = false;

        egui::Window::new("Atalhos de teclado")
            .collapsible(false)
            .resizable(true)
            .show(ctx, |ui| {
                ui.label("Use combinações como Ctrl+Enter, Ctrl+Shift+A, Alt+Down ou Esc.");
                ui.add_space(6.0);

                egui::Grid::new("grade_atalhos")
                    .num_columns(2)
                    .spacing([12.0, 6.0])
                    .show(ui, |ui| {
                        for acao in AcaoAtalho::TODAS {
                            let rotulo = ui.label(acao.rotulo());
                            if let Some(valor) = self.editor_atalhos.campos.get_mut(&acao) {
                                ui.add(egui::TextEdit::singleline(valor).desired_width(180.0))
                                    .labelled_by(rotulo.id);
                            }
                            ui.end_row();
                        }
                    });

                ui.add_space(6.0);
                if let Some(erro) = &self.editor_atalhos.erro {
                    ui.colored_label(ui.visuals().error_fg_color, erro);
                } else if let Some(status) = &self.editor_atalhos.status {
                    ui.label(status);
                }

                ui.collapsing("Licença dos ícones Lucide", |ui| {
                    egui::ScrollArea::vertical()
                        .max_height(120.)
                        .show(ui, |ui| {
                            ui.label(include_str!("../assets/lucide/LICENSE"));
                        });
                });
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if ui.button("Aplicar").clicked() {
                        aplicar = true;
                    }
                    if ui.button("Restaurar padrões").clicked() {
                        restaurar = true;
                    }
                    if ui.button("Fechar").clicked() {
                        fechar = true;
                    }
                });
            });

        if aplicar {
            let entradas: Vec<(AcaoAtalho, String)> = AcaoAtalho::TODAS
                .into_iter()
                .map(|acao| {
                    let valor = self
                        .editor_atalhos
                        .campos
                        .get(&acao)
                        .cloned()
                        .unwrap_or_default();
                    (acao, valor)
                })
                .collect();
            match self.atalhos.aplicar_lote(&entradas) {
                Ok(()) => {
                    self.editor_atalhos.sincronizar(&self.atalhos);
                    self.editor_atalhos.erro = None;
                    self.editor_atalhos.status = Some("Atalhos aplicados.".into());
                    self.persistir_atalhos();
                }
                Err(e) => {
                    self.editor_atalhos.erro = Some(e.to_string());
                    self.editor_atalhos.status = None;
                }
            }
        }
        if restaurar {
            self.atalhos.restaurar_padroes();
            self.editor_atalhos.sincronizar(&self.atalhos);
            self.editor_atalhos.erro = None;
            self.editor_atalhos.status = Some("Padrões restaurados.".into());
            self.persistir_atalhos();
        }
        if fechar {
            self.editor_atalhos.aberto = false;
        }
    }

    fn persistir_atalhos(&mut self) {
        if let Some(caminho) = &self.caminho_atalhos
            && let Err(e) = self.atalhos.salvar_arquivo(caminho)
        {
            self.estado.registrar_aviso(format!(
                "Falha ao salvar atalhos em {}: {e}",
                caminho.display()
            ));
        }
    }
}

impl<T: TransporteDaemon + 'static> eframe::App for AppUi<T> {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.desenhar(ctx);
    }
}

fn desenhar_turno(
    ui: &mut egui::Ui,
    turno: &TurnoUi,
    conectado: bool,
    decisao_clicada: &mut Option<(AprovacaoId, Decisao)>,
) {
    ui.push_id(turno.numero, |ui| {
        ui.vertical(|ui| {
            ui.add_space(14.);
            if let Some(pedido) = &turno.pedido {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                    ui.set_max_width(ui.available_width() * 0.80);
                    egui::Frame::NONE
                        .fill(ui.visuals().faint_bg_color)
                        .stroke(ui.visuals().widgets.noninteractive.bg_stroke)
                        .corner_radius(7)
                        .inner_margin(12)
                        .show(ui, |ui| {
                            ui.add(egui::Label::new(pedido).wrap().halign(egui::Align::Min));
                        });
                });
                ui.add_space(14.);
            }
            ui.horizontal(|ui| {
                ui.label(rotulo_estado_turno(&turno.estado));
                if let Some(agente) = turno.agente {
                    ui.weak(format!("{agente:?}"));
                }
            });

            if !turno.diff.is_empty() {
                ui.collapsing("Diff do Turno", |ui| {
                    egui::ScrollArea::both().max_height(320.).show(ui, |ui| {
                        ui.monospace(&turno.diff);
                    });
                });
            }
            if !turno.resposta.is_empty() {
                visual::resposta(ui, &turno.resposta);
            } else if matches!(turno.estado, EstadoTurno::EmAndamento { .. }) {
                ui.weak("Aguardando resposta do Agente...");
            }

            for aprov in &turno.aprovacoes {
                ui.add_space(6.0);
                desenhar_aprovacao(ui, aprov, conectado, decisao_clicada);
            }

            if let EstadoTurno::Falhou { motivo } = &turno.estado {
                ui.add_space(4.0);
                ui.colored_label(
                    ui.visuals().error_fg_color,
                    format!("Falha no Turno: {motivo}"),
                );
            }
        });
    });
}

fn desenhar_aprovacao(
    ui: &mut egui::Ui,
    aprov: &AprovacaoUi,
    conectado: bool,
    decisao_clicada: &mut Option<(AprovacaoId, Decisao)>,
) {
    ui.push_id(&aprov.id.0, |ui| {
        egui::Frame::group(ui.style()).show(ui, |ui| {
            let titulo = match aprov.estado {
                EstadoAprovacao::Pendente { .. } => "Aprovação pendente",
                EstadoAprovacao::Decidida { .. } => "Aprovação decidida",
                EstadoAprovacao::Cancelada => "Aprovação cancelada",
            };
            ui.strong(titulo);
            ui.label(format!("Ferramenta: {}", aprov.ferramenta));
            ui.small(format!("ID: {}", aprov.id.0));
            ui.monospace(aprov.entrada_formatada());

            match &aprov.estado {
                EstadoAprovacao::Pendente { decisao_enviada } => {
                    ui.label("Sem prazo — aguardando sua decisão");
                    let pode_decidir = conectado && decisao_enviada.is_none();
                    ui.horizontal(|ui| {
                        if ui
                            .add_enabled(pode_decidir, egui::Button::new("Aprovar"))
                            .clicked()
                        {
                            *decisao_clicada = Some((aprov.id.clone(), Decisao::Aprovar));
                        }
                        if ui
                            .add_enabled(pode_decidir, egui::Button::new("Recusar"))
                            .clicked()
                        {
                            *decisao_clicada = Some((aprov.id.clone(), Decisao::Recusar));
                        }
                    });
                    if let Some((_, dec)) = decisao_enviada {
                        let txt = match dec {
                            Decisao::Aprovar => {
                                "Decisão enviada: aprovar (aguardando confirmação do daemon)"
                            }
                            Decisao::Recusar => {
                                "Decisão enviada: recusar (aguardando confirmação do daemon)"
                            }
                        };
                        ui.weak(txt);
                    }
                }
                EstadoAprovacao::Decidida { decisao, .. } => {
                    let rotulo = match decisao {
                        Decisao::Aprovar => "Aprovada",
                        Decisao::Recusar => "Recusada",
                    };
                    ui.strong(rotulo);
                }
                EstadoAprovacao::Cancelada => {
                    ui.weak("Cancelada");
                }
            }
        });
    });
}

const fn rotulo_estado_turno(estado: &EstadoTurno) -> &'static str {
    match estado {
        EstadoTurno::EmAndamento {
            interrupcao_solicitada: true,
        } => "Interrompendo...",
        EstadoTurno::EmAndamento {
            interrupcao_solicitada: false,
        } => "Em andamento",
        EstadoTurno::Concluido => "Concluído",
        EstadoTurno::Interrompido => "Interrompido",
        EstadoTurno::Falhou { .. } => "Falhou",
    }
}

fn desenhar_fila(ui: &mut egui::Ui, t: &mut EstadoThread) {
    if t.fila.is_empty() {
        return;
    }
    ui.heading("Fila desta Thread");
    let primeiro_vazio = t
        .fila
        .front()
        .is_some_and(|p| p.texto.trim().is_empty() && p.anexos.is_empty());
    if t.fila_pausada
        && ui
            .add_enabled(!primeiro_vazio, egui::Button::new("Retomar fila"))
            .on_disabled_hover_text("Preencha ou exclua o primeiro pedido para retomar.")
            .clicked()
    {
        t.fila_pausada = false;
        ui.ctx().request_repaint();
    }
    let mut mover = None;
    let mut remover = None;
    let n = t.fila.len();
    for (i, pedido) in t.fila.iter_mut().enumerate() {
        ui.push_id((&t.id.0, pedido.id), |ui| {
            pedido.anexos.retain(|anexo| {
                let remover_anexo = ui
                    .horizontal(|ui| {
                        let clique = Icone::Limpar
                            .botao(ui, &format!("Remover {} da fila", anexo.nome))
                            .clicked();
                        ui.small(format!("{} · {}", anexo.nome, anexo.mime));
                        clique
                    })
                    .inner;
                if remover_anexo {
                    t.fila_pausada = true;
                }
                !remover_anexo
            });
            ui.small(format!(
                "{} · {}",
                pedido.modelo.as_deref().unwrap_or("Modelo padrão"),
                pedido.esforco.map_or("Esforço padrão", Esforco::nome)
            ));
            ui.horizontal(|ui| {
                if Icone::Subir
                    .controle(ui, "Mover para cima", i > 0, false)
                    .clicked()
                {
                    mover = Some((i, i - 1));
                }
                if Icone::Descer
                    .controle(ui, "Mover para baixo", i + 1 < n, false)
                    .clicked()
                {
                    mover = Some((i, i + 1));
                }
                if Icone::Excluir.botao(ui, "Excluir").clicked() {
                    remover = Some(i);
                }
                let campo = ui.text_edit_multiline(&mut pedido.texto);
                if campo.changed() {
                    t.fila_pausada = true;
                }
            });
        });
    }
    if let Some((i, j)) = mover {
        t.fila.swap(i, j);
    }
    if let Some(i) = remover {
        t.fila.remove(i);
        if t.fila.is_empty() {
            t.fila_pausada = false;
        }
    }
}
