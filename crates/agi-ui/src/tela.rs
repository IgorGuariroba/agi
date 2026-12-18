//! Camada visual em `egui` para M1.5, barra lateral M2.1 e atalhos M2.7.

pub use primeira::{InstaladorFalso, anel_de_foco};
use std::path::PathBuf;
mod agentes;
mod atualizacoes;
mod barra_lateral;
mod configuracoes;
mod entrada;
mod historico;
mod login_agente;
mod lucide;
mod midia;
mod modelo_voz;
mod modelos;
mod novo_projeto;
mod paleta;
mod perguntas;
mod pesquisa;
mod primeira;
mod projetos;
mod sugestoes;
mod superficies;
mod voz;
use lucide::Icone;
pub mod visual;
use atualizacoes::Painel;

use agi_protocolo::{AprovacaoId, Comando, ComandoId, Decisao, Esforco, ThreadId};
use eframe::egui;

use crate::atalhos::{AcaoAtalho, MapaAtalhos};
use crate::dispositivo::ProvedorVoz;
use crate::estado::{
    AprovacaoUi, EstadoApp, EstadoAprovacao, EstadoConexao, EstadoThread, EstadoTurno,
    ResultadoAplicacao, TurnoUi, id_do_pedido,
};
use crate::transporte::{MensagemTransporte, TransporteDaemon};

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
    globais: MapaAtalhos,
    novo_projeto: Option<novo_projeto::Seletor>,
    destino_thread: Option<novo_projeto::DestinoThread>,
    projeto_criado: Option<(PathBuf, std::time::Instant)>,
    paleta: Option<String>,
    pesquisa: Option<pesquisa::Pesquisa>,
    voz: Option<voz::Leitura>,
    turno_busca: Option<u64>,
    sugestoes: sugestoes::Sugestoes,
    seletor: modelos::Seletor,
    configuracoes: configuracoes::Painel,
    entrada: entrada::Entrada,
    projetos: projetos::Projetos,
    superficies: superficies::Painel,
    gaveta: superficies::terminais::Terminais,
    gaveta_aberta: bool,
    barra_lateral: barra_lateral::BarraLateral,
    barra_lateral_visivel: bool,
    foco_pendente: Option<FocoPendente>,
    conectado_antes: bool,
    atualizacoes: Painel,
    filas: Option<crate::filas::ArquivoFilas>,
    barra_persistencia: Option<crate::barra_estado::ArquivoBarra>,
    primeira: primeira::PrimeiraTela,
    /// Toast "N conversas importadas" (casca.44) ou de instância criada, até ser dispensado.
    toast_importacao: Option<Toast>,
}

/// Toast no canto superior direito: título e, opcionalmente, um texto abaixo (casca.47).
#[derive(Clone, Debug)]
struct Toast {
    titulo: String,
    texto: Option<String>,
}

impl<T: TransporteDaemon> AppUi<T> {
    /// Busca os executáveis dos Agentes (e o `xdg-open`) em `pasta` em vez do `PATH`.
    #[must_use]
    pub fn com_executaveis_de_agentes(mut self, pasta: PathBuf) -> Self {
        self.configuracoes.usar_pasta_de_agentes(pasta.clone());
        self.primeira.usar_executaveis(pasta);
        self
    }

    /// Lê o histórico do Claude Code e do Codex em `home` em vez do `$HOME`.
    #[must_use]
    pub fn com_historico_de_agentes(mut self, home: PathBuf) -> Self {
        self.primeira.usar_historico(home);
        self
    }

    /// Guarda o modelo de voz local em `pasta` e procura `uv` e `curl` em `executaveis` (testes).
    #[must_use]
    pub fn com_voz_local(mut self, pasta: PathBuf, executaveis: Option<PathBuf>) -> Self {
        self.configuracoes.usar_voz_local(pasta, executaveis);
        self
    }

    /// Instala os Agentes do Registro com `falso` em vez de npm e da rede (testes).
    #[must_use]
    pub fn com_instalador_falso(mut self, falso: InstaladorFalso) -> Self {
        self.primeira.usar_instalador_falso(falso);
        self
    }

    /// Lê o Registro ACP deste JSON em vez da rede (testes do diálogo "Adicionar Provedor").
    #[must_use]
    pub fn com_registro_acp_fixo(self, json: &str) -> Self {
        self.com_registro_acp_fixo_e_logo(json, None)
    }

    /// Como `com_registro_acp_fixo`, mas todo logo do Registro vem deste SVG.
    #[must_use]
    pub fn com_registro_acp_fixo_com_logo(self, json: &str, svg: &[u8]) -> Self {
        self.com_registro_acp_fixo_e_logo(json, Some(svg.to_vec()))
    }

    fn com_registro_acp_fixo_e_logo(mut self, json: &str, svg: Option<Vec<u8>>) -> Self {
        self.primeira.usar_registro_fixo(json.to_owned(), svg);
        self
    }

    /// Cria a interface com o transporte, mapa de atalhos e caminho opcional de
    /// persistência em disco.
    #[must_use]
    pub fn new(transporte: T, atalhos: MapaAtalhos, caminho_atalhos: Option<PathBuf>) -> Self {
        let mut estado = EstadoApp::new();
        let mut configuracoes = configuracoes::Painel::default();
        let mut primeira = primeira::PrimeiraTela::default();
        if let Some(p) = &caminho_atalhos {
            primeira.guardar_ativados_em(p.with_file_name("agentes.json"));
            configuracoes.usar_agentes(p.with_file_name("agentes.json"));
        }

        if let Some(p) = caminho_atalhos
            .as_ref()
            .map(|p| p.with_file_name("dispositivo.json"))
        {
            let primeiro_uso = !p.exists();
            match crate::dispositivo::Dispositivo::carregar(&p) {
                Ok(d) => {
                    estado.dispositivo = d;
                    estado.dispositivo.inicio_concluido = !primeiro_uso;
                    configuracoes.arquivo = Some(p);
                }
                Err(e) => estado
                    .registrar_aviso(format!("Erro ao carregar preferências do dispositivo. {e}")),
            }
        }
        if caminho_atalhos.is_some() {
            estado.preferencias = crate::preferencias::Preferencias::carregar(
                caminho_atalhos.as_deref(),
                barra_lateral::detectar_nome_ambiente(),
            );
            estado.aplicar_padroes(None);
        }
        let seletor = modelos::Seletor::novo(caminho_atalhos.as_deref());
        configuracoes.arquivo_atalhos = caminho_atalhos;
        Self {
            configuracoes,
            estado,
            transporte,
            globais: atalhos.clone(),
            novo_projeto: None,
            destino_thread: None,
            projeto_criado: None,
            paleta: None,
            pesquisa: None,
            voz: None,
            turno_busca: None,
            atalhos,
            sugestoes: sugestoes::Sugestoes::default(),
            seletor,
            entrada: entrada::Entrada::default(),
            projetos: projetos::Projetos::default(),
            superficies: superficies::Painel::default(),
            gaveta: superficies::terminais::Terminais::default(),
            gaveta_aberta: false,
            barra_lateral: barra_lateral::BarraLateral::default(),
            barra_lateral_visivel: true,
            foco_pendente: Some(FocoPendente::Compositor),
            conectado_antes: false,
            atualizacoes: Painel::default(),
            filas: None,
            barra_persistencia: None,
            primeira,
            toast_importacao: None,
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

    /// Usa a raiz do checkout de lançamento se não houver conversa restaurada.
    pub fn abrir_checkout_inicial(&mut self, pasta: &std::path::Path) {
        if self.estado.thread_ativa.is_some() {
            return;
        }
        let selecionada = self
            .estado
            .projetos
            .iter()
            .find(|p| Some(&p.id) == self.estado.filtro_projeto.as_ref())
            .and_then(|p| p.caminho.as_deref());
        if let Ok(raiz) = projetos::git(
            selecionada.unwrap_or(pasta),
            &["rev-parse", "--show-toplevel"],
        ) {
            let raiz = PathBuf::from(raiz.trim_end());
            if raiz.is_dir() {
                let projeto = self.estado.incluir_pasta(raiz);
                self.estado.criar_thread_local(Some(projeto));
                self.projetos.aberto = true;
            }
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
    pub fn editor_atalhos_aberto(&self) -> bool {
        self.configuracoes.atalhos_abertos()
    }

    /// Drena todas as mensagens pendentes do transporte e atualiza o estado.
    pub fn processar_transporte(&mut self) {
        self.drenar(None);
    }

    fn drenar(&mut self, foco: Option<bool>) {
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
                MensagemTransporte::Evento(evento) => self.receber_evento(evento, foco),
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

    fn receber_evento(&mut self, evento: agi_protocolo::Evento, foco: Option<bool>) {
        use agi_protocolo::CorpoEvento;
        let thread = evento.thread.clone();
        let concluido = matches!(evento.corpo, CorpoEvento::TurnoConcluido);
        let mensagem = match &evento.corpo {
            CorpoEvento::TurnoConcluido => Some("Thread concluída"),
            CorpoEvento::TurnoFalhou { .. } => Some("Falha na thread"),
            CorpoEvento::AprovacaoPendente { .. } => Some("Aprovação pendente"),
            _ => None,
        };
        match self.estado.aplicar_evento(evento) {
            ResultadoAplicacao::Aplicado => {
                self.transporte
                    .registrar_sequencia_aplicada(self.estado.ultima_seq);
                if let Some(mensagem) = mensagem
                    && let Some(foco) = foco
                    && let Some(t) = self.estado.threads.get(&thread)
                    && t.turno_local()
                {
                    if concluido {
                        self.sugestoes.iniciar(t, &self.estado);
                    }
                    if !foco && self.configuracoes.arquivo.is_some() {
                        self.estado.dispositivo.notificar(mensagem);
                    } else if foco
                        && self.estado.dispositivo.no_app
                        && self.estado.thread_ativa.as_ref() != Some(&thread)
                    {
                        self.estado
                            .registrar_aviso(format!("{mensagem} · {}", t.titulo_exibido()));
                    }
                }
            }
            ResultadoAplicacao::Duplicado => (),
            ResultadoAplicacao::Lacuna { .. } => self.transporte.reconectar_agora(),
        }
    }

    /// Consulta os nomes dos modelos sem iniciar um turno.
    pub fn consultar_modelos_claude(&mut self, ctx: &egui::Context) {
        self.seletor.consultar_claude(ctx);
    }

    /// Processa novidades do daemon, atalhos e desenha todos os painéis.
    pub fn desenhar(&mut self, ctx: &egui::Context) {
        visual::configurar(ctx);
        self.seletor.atualizar_claude();
        let escala = f32::from(self.estado.dispositivo.escala.clamp(80, 140)) / 100.;
        if (ctx.zoom_factor() - escala).abs() > 0.001 {
            ctx.set_zoom_factor(escala);
        }
        self.drenar(Some(ctx.input(|i| i.focused)));
        if !self.estado.dispositivo.inicio_concluido {
            self.desenhar_primeira(ctx);
            // O toast de instância criada na primeira tela (casca.47) também aparece aqui.
            self.desenhar_toast(ctx);
            return;
        }
        self.entrada.atualizar(ctx, &mut self.estado);
        self.atualizar_atalhos();
        if !self.configuracoes.aberto
            && self.novo_projeto.is_none()
            && self.destino_thread.is_none()
            && self.paleta.is_none()
            && self.pesquisa.is_none()
        {
            self.processar_atalhos(ctx);
        }

        // A barra lateral ocupa toda a altura da janela (de cima a baixo), como no T3 Code.
        if self.barra_lateral_visivel {
            let mut focar_busca = self.foco_pendente == Some(FocoPendente::Busca);
            self.barra_lateral.indicador = self.atualizacoes.indicador();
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
        if self.projetos.pronto(&mut self.estado) {
            self.enviar_pedido_ativo(ctx);
        }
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
            self.desenhar_gaveta(ctx);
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
        self.desenhar_configuracoes(ctx);
        self.paleta(ctx);
        self.pesquisar(ctx);
        self.selecionar_projeto(ctx);
        self.selecionar_destino(ctx);
        self.confirmar_criacao(ctx);
        self.desenhar_toast(ctx);
    }
    /// Primeira tela (configuração inicial de Agentes).
    fn desenhar_primeira(&mut self, ctx: &egui::Context) {
        // "Entrar"/"Configurar" de um Agente ativado abre Configurações > Provedores por
        // cima da primeira tela; fechar volta a ela, como o "voltar" da régua.
        if self.configuracoes.aberto {
            self.desenhar_configuracoes(ctx);
            return;
        }
        match self.primeira.desenhar(ctx) {
            Some(primeira::Acao::IniciarSemAgente | primeira::Acao::Iniciar) => {
                self.concluir_inicio();
            }
            Some(primeira::Acao::Provedores(id)) => self.configuracoes.abrir_provedores(Some(&id)),
            Some(primeira::Acao::Notificar(titulo, texto)) => {
                self.toast_importacao = Some(Toast {
                    titulo,
                    texto: Some(texto),
                });
            }
            Some(primeira::Acao::Importar(achados)) => self.importar_projetos(&achados),
            None => {}
        }
    }

    /// "Importar N Projetos e começar" (casca.44): cada pasta vira um Projeto e cada sessão
    /// com mensagem vira uma Thread pelo daemon; o app abre o Projeto mais recente.
    fn importar_projetos(&mut self, achados: &[historico::Achado]) {
        let mut importadas = 0_usize;
        for achado in achados {
            self.estado.incluir_pasta(achado.pasta.clone());
            for sessao in &achado.importaveis {
                let agente = match sessao.origem {
                    historico::Origem::Claude => agi_protocolo::Agente::Claude,
                    historico::Origem::Codex => agi_protocolo::Agente::Codex,
                };
                let inicio = sessao
                    .quando
                    .duration_since(std::time::UNIX_EPOCH)
                    .ok()
                    .map(|d| d.as_secs());
                let (thread, comando) = self.estado.comando_importar(
                    sessao.pasta.clone(),
                    agente,
                    sessao.id.clone(),
                    sessao.pedido.clone(),
                    sessao.resposta.clone(),
                    inicio,
                );
                match self.transporte.enviar(comando) {
                    Ok(()) => {
                        importadas += 1;
                        self.estado
                            .registrar_importada(&thread, achado.pasta.clone());
                    }
                    Err(e) => self
                        .estado
                        .registrar_aviso(format!("Uma Thread não foi importada: {e}")),
                }
            }
        }
        // Abre o Projeto mais recente sem filtrar a barra lateral: as Threads importadas
        // continuam todas em Concluídas (casca.44).
        if let Some(achado) = achados.first() {
            let projeto = self.estado.incluir_pasta(achado.pasta.clone());
            self.estado.criar_thread_local(Some(projeto));
        }
        if importadas > 0 {
            let titulo = if importadas == 1 {
                "1 conversa importada".to_owned()
            } else {
                format!("{importadas} conversas importadas")
            };
            self.toast_importacao = Some(Toast {
                titulo,
                texto: None,
            });
        }
        self.concluir_inicio();
    }

    /// Toast de 360x46 no canto superior direito, com ícone X para dispensar (casca.44). Texto a
    /// x=1087 (39px da borda) e y=97 (13px do topo), 14px; sombra da régua em duas camadas.
    #[expect(clippy::too_many_lines, reason = "Toast da régua num só desenho.")]
    fn desenhar_toast(&mut self, ctx: &egui::Context) {
        let Some(toast) = self.toast_importacao.clone() else {
            return;
        };
        let texto = toast.titulo.clone();
        // Fonte sans da régua (não a monoespaçada) e texto inteiro: o corpo quebra linhas e a
        // caixa cresce (casca.47). Sucesso: "+" verde à esquerda do título.
        let fonte = egui::FontId::new(14., egui::FontFamily::Name(primeira::SANS.into()));
        let largura_texto = 360. - 39. - 50.;
        let largura_corpo = 360. - 2. * 15.;
        let canto = ctx.content_rect().right_top() + egui::vec2(-32. - 360., 84.);
        let mut dispensar = false;
        egui::Area::new(egui::Id::new("toast_importacao"))
            .fixed_pos(canto)
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                let corpo = toast.texto.as_ref().map(|c| {
                    ui.painter().layout(
                        c.clone(),
                        fonte.clone(),
                        egui::Color32::from_rgb(161, 161, 161),
                        largura_corpo,
                    )
                });
                let altura = match &corpo {
                    Some(galeria) => 35. + galeria.size().y.max(20.) + 13.,
                    None => 46.,
                };
                let caixa_rect = egui::Rect::from_min_size(canto, egui::vec2(360., altura));
                // Registrado antes dos filhos: o fundo não rouba o clique do botão (armadilha 5).
                let caixa = ui.interact(
                    caixa_rect,
                    egui::Id::new("toast_importacao_caixa"),
                    egui::Sense::click(),
                );
                visual::rotulo(&caixa, &format!("Notificação: {texto}"));
                // A régua tem 0 20px 25px -5px e 0 8px 10px -6px, alfa 0.25; o egui não tem
                // spread negativo, então a sombra é aproximada sem expandir a caixa.
                for (dy, blur) in [(20_i8, 25_u8), (8, 10)] {
                    let sombra = egui::Shadow {
                        offset: [0, dy],
                        blur,
                        spread: 0,
                        color: egui::Color32::from_black_alpha(64),
                    };
                    ui.painter().add(sombra.as_shape(caixa_rect, 8));
                }
                ui.painter()
                    .rect_filled(caixa_rect, 8., egui::Color32::from_rgb(15, 15, 15));
                ui.painter().rect_stroke(
                    caixa_rect,
                    8.,
                    egui::Stroke::new(1_f32, egui::Color32::from_rgb(37, 37, 37)),
                    egui::StrokeKind::Inside,
                );
                let icone = egui::Rect::from_min_size(
                    caixa_rect.min + egui::vec2(13., 13.),
                    egui::vec2(16., 16.),
                );
                lucide::Icone::Confirmado
                    .imagem(16.)
                    .tint(egui::Color32::from_rgb(0x00, 0xd4, 0x92))
                    .paint_at(ui, icone);
                let texto_rect = egui::Rect::from_min_size(
                    caixa_rect.min + egui::vec2(39., 13.),
                    egui::vec2(largura_texto, 20.),
                );
                // Título do toast: heading de nível 2, como o `h2` da régua.
                // À esquerda: o `put` centralizaria o título na caixa (casca.47).
                let titulo = ui
                    .scope_builder(
                        egui::UiBuilder::new()
                            .max_rect(texto_rect)
                            .layout(egui::Layout::top_down(egui::Align::LEFT)),
                        |ui| {
                            ui.add(
                                egui::Label::new(
                                    egui::RichText::new(&texto)
                                        .font(fonte.clone())
                                        .line_height(Some(20.))
                                        .color(egui::Color32::from_rgb(245, 245, 245)),
                                )
                                .wrap(),
                            )
                        },
                    )
                    .inner;
                ui.ctx().accesskit_node_builder(titulo.id, |n| {
                    n.set_role(egui::accesskit::Role::Heading);
                    n.set_level(2);
                    n.set_label(texto.clone());
                });
                if let Some(corpo) = &toast.texto {
                    // Alinhado à esquerda: o layout herdado da caixa esticava as palavras.
                    ui.scope_builder(
                        egui::UiBuilder::new()
                            .max_rect(egui::Rect::from_min_size(
                                caixa_rect.min + egui::vec2(15., 35.),
                                egui::vec2(largura_corpo, altura - 48.),
                            ))
                            .layout(egui::Layout::top_down(egui::Align::LEFT)),
                        |ui| {
                            ui.add(
                                egui::Label::new(
                                    egui::RichText::new(corpo)
                                        .font(fonte.clone())
                                        .color(egui::Color32::from_rgb(161, 161, 161)),
                                )
                                .wrap(),
                            );
                        },
                    );
                }
                // Com texto, a régua põe o X num círculo sobre o canto da caixa (casca.47).
                let x_rect = if toast.texto.is_some() {
                    let centro = caixa_rect.right_top() + egui::vec2(-7., 7.);
                    ui.painter().circle(
                        centro,
                        11.5,
                        egui::Color32::from_rgb(15, 15, 15),
                        egui::Stroke::new(1_f32, egui::Color32::from_rgb(30, 30, 30)),
                    );
                    egui::Rect::from_center_size(centro, egui::vec2(23., 23.))
                } else {
                    egui::Rect::from_min_size(
                        egui::pos2(caixa_rect.max.x - 12. - 26., caixa_rect.min.y + 10.),
                        egui::vec2(26., 26.),
                    )
                };
                // X de 12 px (traço visível de ~7,5 px) no cinza neutro da régua.
                let resposta = ui.interact(
                    x_rect,
                    egui::Id::new("toast_importacao_dispensar"),
                    egui::Sense::click(),
                );
                visual::rotulo(&resposta, "Dispensar");
                let cor = if resposta.hovered() { 245 } else { 161 };
                lucide::Icone::Limpar
                    .imagem(12.)
                    .tint(egui::Color32::from_gray(cor))
                    .paint_at(
                        ui,
                        egui::Rect::from_center_size(x_rect.center(), egui::vec2(12., 12.)),
                    );
                dispensar = resposta.on_hover_text("Dispensar").clicked();
            });
        if dispensar {
            self.toast_importacao = None;
        }
    }

    /// Sai da primeira tela e guarda a escolha para os próximos inícios.
    fn concluir_inicio(&mut self) {
        self.estado.dispositivo.inicio_concluido = true;
        if let Some(arquivo) = &self.configuracoes.arquivo
            && let Err(e) = self.estado.dispositivo.salvar(arquivo)
        {
            self.estado.registrar_aviso(format!(
                "Não foi possível salvar as preferências do dispositivo. A configuração inicial volta no próximo início: {e}"
            ));
        }
        self.foco_pendente = Some(FocoPendente::Compositor);
    }

    fn desenhar_gaveta(&mut self, ctx: &egui::Context) {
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
                    if let Some(pasta) = pasta
                        && self.gaveta.desenhar(ui, &pasta)
                    {
                        self.gaveta_aberta = false;
                    }
                });
        }
    }
    fn desenhar_configuracoes(&mut self, ctx: &egui::Context) {
        if self.configuracoes.aberto {
            match self.configuracoes.desenhar(
                ctx,
                &mut self.estado,
                &mut self.seletor,
                &mut self.globais,
            ) {
                Some(configuracoes::Destino::Atualizacoes) => self.atualizacoes.aberta = true,
                None => (),
            }
        }
        self.atualizacoes.desenhar(ctx, &self.estado);
    }

    fn atualizar_atalhos(&mut self) {
        let projeto = self
            .estado
            .thread_ativa()
            .map(|t| &t.projeto)
            .or(self.estado.filtro_projeto.as_ref());
        let escopo = self.estado.escopo(projeto);
        self.atalhos = self
            .estado
            .preferencias
            .atalhos(&self.globais, &escopo)
            .unwrap_or_else(|_| self.globais.clone());
    }

    fn processar_atalhos(&mut self, ctx: &egui::Context) {
        let terminal = (self.gaveta_aberta && self.gaveta.tem_foco(ctx))
            || self.superficies.foco_terminal(ctx);
        let painel = self.superficies.tem_foco(ctx);
        let popup = egui::Popup::is_any_open(ctx);
        let em_campo_texto = ctx.wants_keyboard_input();
        if let Some(acao) = self.atalhos.consumir_acao(ctx, em_campo_texto, |acao| {
            acao.aceita_foco(terminal)
                && (!popup
                    || matches!(
                        acao,
                        AcaoAtalho::Modelos | AcaoAtalho::Modo | AcaoAtalho::Esforco
                    ))
                && (acao.navegador()
                    || acao == AcaoAtalho::Localizar
                    || terminal
                    || !painel
                    || matches!(
                        acao,
                        AcaoAtalho::Detalhes
                            | AcaoAtalho::Gaveta
                            | AcaoAtalho::Superficies
                            | AcaoAtalho::AbrirExternamente
                            | AcaoAtalho::Ampliar
                            | AcaoAtalho::FecharPainel
                            | AcaoAtalho::NovoPainel
                            | AcaoAtalho::Reabrir
                            | AcaoAtalho::Navegador
                            | AcaoAtalho::Diff
                            | AcaoAtalho::Arquivos
                    ))
                && self.pode_executar_atalho(acao)
        }) {
            if acao.terminal() {
                if self.superficies.foco_terminal(ctx) {
                    self.superficies.terminal.atalho(acao);
                } else {
                    self.gaveta.atalho(acao);
                }
            } else {
                self.executar_acao_atalho(ctx, acao);
            }
        }
    }

    fn pode_executar_atalho(&self, acao: AcaoAtalho) -> bool {
        let conectado = self.estado.conectado();
        let ativa = self.estado.thread_ativa();
        match acao {
            a if a.navegador() => self.superficies.navegador_ativo(),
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
            AcaoAtalho::Ampliar | AcaoAtalho::NovoPainel | AcaoAtalho::FecharPainel => {
                self.superficies.aberto
            }
            AcaoAtalho::CopiarReferencia | AcaoAtalho::Concluir => ativa.is_some(),
            AcaoAtalho::ProximaThread | AcaoAtalho::ThreadAnterior => {
                !self.estado.threads_filtradas().is_empty()
            }
            AcaoAtalho::AbrirExternamente => projetos::pasta_ativa(&self.estado).is_some(),
            AcaoAtalho::VoltarThread => self.estado.pode_voltar(),
            AcaoAtalho::AvancarThread => self.estado.pode_avancar(),
            _ => true,
        }
    }

    fn selecionar_por_indice(&mut self, indice: usize) {
        if let Some(id) = self.estado.threads_filtradas().get(indice) {
            self.estado.selecionar_thread(id);
        }
    }

    fn abrir_projeto_externamente(&mut self) {
        if let Some(pasta) = projetos::pasta_ativa(&self.estado) {
            self.projetos.abrir_selecionado(pasta);
        }
    }

    fn nova_thread_por_atalho(&mut self, acao: AcaoAtalho) {
        if acao == AcaoAtalho::NovaAlternativa {
            self.destino_thread = Some(novo_projeto::DestinoThread::default());
            return;
        }
        let projeto = if acao == AcaoAtalho::SemProjeto {
            self.estado.filtro_projeto = None;
            Some(crate::estado::ProjetoId::padrao())
        } else if acao == AcaoAtalho::NovaLocal {
            self.estado
                .thread_ativa()
                .map(|t| t.projeto.clone())
                .or_else(|| self.estado.filtro_projeto.clone())
        } else {
            self.estado
                .filtro_projeto
                .clone()
                .or_else(|| self.estado.thread_ativa().map(|t| t.projeto.clone()))
        };
        self.estado.criar_thread_local(projeto);
        self.foco_pendente = Some(FocoPendente::Compositor);
    }

    fn executar_acao_atalho(&mut self, ctx: &egui::Context, acao: AcaoAtalho) {
        use AcaoAtalho::{
            AtualizarPagina, Aumentar, Diminuir, Dividir, DividirVertical, Endereco,
            FecharTerminal, MaisZoom, NovoTerminal, TerminalAnterior, TerminalSeguinte, ZoomPadrao,
        };
        match acao {
            TerminalAnterior | TerminalSeguinte | Dividir | DividirVertical | NovoTerminal
            | FecharTerminal => (),
            AtualizarPagina | Endereco | Aumentar | MaisZoom | Diminuir | ZoomPadrao => {
                self.superficies.atalho_web(acao);
            }
            AcaoAtalho::Localizar
                if self.superficies.navegador_ativo() && self.superficies.tem_foco(ctx) =>
            {
                self.superficies.atalho_web(acao);
            }
            AcaoAtalho::Arquivos | AcaoAtalho::PesquisarProjeto | AcaoAtalho::Localizar => {
                self.pesquisa = Some(pesquisa::Pesquisa::nova(acao));
            }
            AcaoAtalho::AbrirExternamente => self.abrir_projeto_externamente(),
            AcaoAtalho::Detalhes => {
                self.projetos.aberto = !self.projetos.aberto;
                self.superficies.aberto = false;
            }
            AcaoAtalho::Gaveta => {
                self.gaveta_aberta = !self.gaveta_aberta;
                if self.gaveta_aberta {
                    self.gaveta.focar();
                }
            }
            AcaoAtalho::Superficies => {
                self.superficies.aberto = !self.superficies.aberto;
                self.projetos.aberto = false;
            }
            AcaoAtalho::EnviarPedido => self.enviar_pedido_ativo(ctx),
            AcaoAtalho::InterromperTurno => self.interromper_turno_ativo(),
            AcaoAtalho::AprovarPendente => self.decidir_aprovacao_ativa(Decisao::Aprovar),
            AcaoAtalho::RecusarPendente => self.decidir_aprovacao_ativa(Decisao::Recusar),
            AcaoAtalho::Modelos | AcaoAtalho::Modo | AcaoAtalho::Esforco => {
                self.seletor.atalho(ctx, acao == AcaoAtalho::Modo);
            }
            AcaoAtalho::Uso => {
                self.barra_lateral_visivel = true;
                self.barra_lateral.alternar_uso();
            }
            AcaoAtalho::Concluir | AcaoAtalho::CopiarReferencia => {
                if let Some(id) = self.estado.thread_ativa.clone() {
                    if acao == AcaoAtalho::Concluir {
                        self.estado.concluir_thread(&id);
                    } else {
                        ctx.copy_text(id.0);
                    }
                }
            }
            AcaoAtalho::Diff
            | AcaoAtalho::Navegador
            | AcaoAtalho::NovoPainel
            | AcaoAtalho::Ampliar
            | AcaoAtalho::FecharPainel
            | AcaoAtalho::Reabrir => {
                self.projetos.aberto = false;
                self.superficies.alternar(acao);
            }
            AcaoAtalho::SemProjeto
            | AcaoAtalho::NovaThread
            | AcaoAtalho::NovaLocal
            | AcaoAtalho::NovaAlternativa => self.nova_thread_por_atalho(acao),
            AcaoAtalho::FocarBusca => self.paleta = Some(String::new()),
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
                self.configuracoes.abrir_atalhos();
            }
            AcaoAtalho::Ir1 => self.selecionar_por_indice(0),
            AcaoAtalho::Ir2 => self.selecionar_por_indice(1),
            AcaoAtalho::Ir3 => self.selecionar_por_indice(2),
            AcaoAtalho::Ir4 => self.selecionar_por_indice(3),
            AcaoAtalho::Ir5 => self.selecionar_por_indice(4),
            AcaoAtalho::Ir6 => self.selecionar_por_indice(5),
            AcaoAtalho::Ir7 => self.selecionar_por_indice(6),
            AcaoAtalho::Ir8 => self.selecionar_por_indice(7),
            AcaoAtalho::Ir9 => self.selecionar_por_indice(8),
        }
    }

    fn aplicar_acoes_barra(&mut self, acoes: &[barra_lateral::AcaoBarra]) {
        for &acao in acoes {
            match acao {
                barra_lateral::AcaoBarra::OcultarBarra => {
                    self.barra_lateral_visivel = false;
                }
                barra_lateral::AcaoBarra::NovaThread { no_projeto_atual } => {
                    self.nova_thread_por_atalho(if no_projeto_atual {
                        AcaoAtalho::NovaLocal
                    } else {
                        AcaoAtalho::NovaAlternativa
                    });
                }
                barra_lateral::AcaoBarra::AbrirConfiguracoes => {
                    self.configuracoes.aberto = true;
                }
                barra_lateral::AcaoBarra::AlternarAmbiente => {
                    self.projetos.aberto = !self.projetos.aberto;
                    self.superficies.aberto = false;
                }
                barra_lateral::AcaoBarra::AbrirAtualizacoes => {
                    self.atualizacoes.abrir_pelo_atalho();
                }
                barra_lateral::AcaoBarra::Reconectar => {
                    self.transporte.reconectar_agora();
                }
                barra_lateral::AcaoBarra::AdicionarProjeto => {
                    self.novo_projeto = Some(novo_projeto::Seletor::novo(
                        &self.estado.padroes(None).pasta,
                    ));
                }
                barra_lateral::AcaoBarra::ProjetoAberto => {
                    self.projetos.aberto = !self.superficies.aberto;
                    self.foco_pendente = Some(FocoPendente::Compositor);
                }
            }
        }
    }

    fn enviar_pedido_ativo(&mut self, ctx: &egui::Context) {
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
        if (texto.trim().is_empty() && anexos.is_empty())
            || self.projetos.preparar(ctx, &self.estado)
        {
            return;
        }
        let modelo =
            (!self.estado.modelo.trim().is_empty()).then(|| self.estado.modelo.trim().to_owned());
        let esforco = self.estado.esforco;
        if let Some(cmd) = self
            .estado
            .preparar_envio_com_anexos(thread, &texto, modelo, esforco, anexos)
        {
            self.despachar(cmd);
        }
    }

    fn despachar_filas(&mut self, ctx: &egui::Context) {
        if !self.estado.conectado() {
            return;
        }
        for indice in 0..self.estado.ordem_threads.len() {
            let id = &self.estado.ordem_threads[indice];
            let Some(t) = self.estado.threads.get(id) else {
                continue;
            };
            if t.retomar_em.is_none() && t.fila.is_empty() {
                continue;
            }
            let id = id.clone();
            if let Some(ate) = t.retomar_em {
                ctx.request_repaint_after(std::time::Duration::from_secs(
                    ate.saturating_sub(crate::estado::agora_unix_s()),
                ));
            }
            let pausada = |e: &EstadoApp| e.threads.get(&id).is_some_and(|t| t.fila_pausada);
            let antes = pausada(&self.estado);
            let comando = self.estado.proximo_da_fila(&id);
            if comando.is_some() || pausada(&self.estado) != antes {
                ctx.request_repaint();
            }
            if let Some(cmd) = comando {
                self.despachar(cmd);
            }
        }
    }

    fn despachar(&mut self, cmd: Comando) {
        if let Some((_, thread)) = id_do_pedido(&cmd)
            && let Some(t) = self.estado.threads.get_mut(thread)
        {
            // A recuperação de falhas imediatas também consulta o envio.
            t.envio = Some(cmd.clone());
            if let Err(erro) = self.transporte.enviar(cmd)
                && let Some((id, thread)) = t.envio.as_ref().and_then(id_do_pedido)
            {
                let (id, thread) = (id.clone(), thread.clone());
                self.devolver_pedido(&thread, &id, &erro);
            }
        } else if let Err(erro) = self.transporte.enviar(cmd) {
            self.estado
                .registrar_aviso(format!("Falha ao enviar comando: {erro}"));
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
            .filter(|a| a.ferramenta != "requestUserInput")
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
                self.executar_acao_atalho(ui.ctx(), acao);
            }
        }
    }
    fn desenhar_barra_superior(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::top("barra_superior")
            .exact_height(52.)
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
                        let novo = projetos::primeiro(&self.estado) && t.titulo.is_none();
                        (
                            self.estado.nome_curto_projeto(&t.projeto).to_owned(),
                            if novo {
                                "Nova conversa".to_owned()
                            } else {
                                t.titulo_exibido()
                            },
                            t.projeto.clone(),
                            novo,
                        )
                    });
                    if let Some((projeto_curto, titulo_thread, projeto, novo)) = cabecalho {
                        ui.style_mut()
                            .text_styles
                            .insert(egui::TextStyle::Body, egui::FontId::monospace(14.));
                        ui.add_space(8.);
                        if novo {
                            // Migalhas de uma thread nova (casca.44): selo e "alfa" formam o botão
                            // de nova conversa, medido em x=276, y=19 (14px/500, #a1a1a1).
                            ui.add_space(8.);
                            let grupo = ui.horizontal(|ui| {
                                barra_lateral::desenhar_selo_projeto(
                                    ui,
                                    &projeto_curto,
                                    14.0,
                                    false,
                                );
                                ui.add(egui::Label::new(
                                    egui::RichText::new(&projeto_curto)
                                        .size(14.)
                                        .strong()
                                        .color(egui::Color32::from_rgb(161, 161, 161)),
                                ));
                            });
                            // Caixa de 14px centralizada na barra de 52px: y=19, como na régua.
                            let linha = grupo.response.rect;
                            let caixa = egui::Rect::from_center_size(
                                linha.center(),
                                egui::vec2(linha.width(), 14.),
                            );
                            let resp = ui.interact(
                                caixa,
                                ui.id().with("nova_conversa_projeto"),
                                egui::Sense::click(),
                            );
                            visual::rotulo(&resp, &format!("Nova conversa em {projeto_curto}"));
                            if resp.clicked() {
                                self.estado.criar_thread_local(Some(projeto));
                                self.foco_pendente = Some(FocoPendente::Compositor);
                            }
                            titulo_nova_conversa(ui, linha.center().y, linha.max.x);
                        } else {
                            barra_lateral::desenhar_selo_projeto(ui, &projeto_curto, 14.0, false);
                            ui.weak(&projeto_curto);
                            ui.add_space(5.);
                            ui.weak("/");
                            ui.add_space(5.);
                            let largura = (ui.available_width() - 274.).max(40.);
                            ui.allocate_ui(egui::vec2(largura, 24.), |ui| {
                                ui.add(egui::Label::new(titulo_thread).truncate());
                            });
                        }
                    } else {
                        ui.weak("Nova thread");
                    }

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        self.controles_paineis(ui);
                        if !self.barra_lateral_visivel {
                            if Icone::Configuracao.botao(ui, "Configurações").clicked() {
                                self.configuracoes.aberto = true;
                            }
                            if self.atualizacoes.indicador().botao(ui) {
                                self.atualizacoes.abrir_pelo_atalho();
                            }
                        }
                    });
                });
            });
    }

    fn campo_pedido(&mut self, ui: &mut egui::Ui, salt_thread: &str, foco: egui::Id) -> bool {
        let sugestao = self.sugestoes.atual(ui, &self.estado);
        let rascunho = match self
            .estado
            .thread_ativa
            .as_ref()
            .and_then(|id| self.estado.threads.get_mut(id))
        {
            Some(t) => &mut t.rascunho,
            None => &mut self.estado.rascunho_inicial,
        };

        if let Some(texto) = sugestao
            && rascunho.is_empty()
            && ui.memory(|m| m.has_focus(foco))
            && !egui::Popup::is_any_open(ui.ctx())
            && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Tab))
        {
            texto.clone_into(rascunho);
            let mut estado = egui::TextEdit::load_state(ui.ctx(), foco).unwrap_or_default();
            estado
                .cursor
                .set_char_range(Some(egui::text::CCursorRange::one(
                    egui::text::CCursor::new(texto.chars().count()),
                )));
            estado.store(ui.ctx(), foco);
        }
        let resp_pedido = egui::ScrollArea::vertical()
            .id_salt(("rascunho", salt_thread))
            .max_height(115.)
            .show(ui, |ui| {
                ui.add(
                    egui::TextEdit::multiline(rascunho)
                        .id(foco)
                        .frame(false)
                        .return_key(egui::KeyboardShortcut::new(
                            egui::Modifiers::SHIFT,
                            egui::Key::Enter,
                        ))
                        .margin(egui::Margin::symmetric(4, 0))
                        .hint_text(sugestao.map_or_else(
                            || {
                                "Pergunte qualquer coisa. @ arquivos, $ skills, / comandos"
                                    .to_owned()
                            },
                            |s| format!("{s}   [Tab]"),
                        ))
                        .font(egui::FontId::monospace(14.))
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
    fn desenhar_perguntas(&mut self, ui: &mut egui::Ui) -> bool {
        use perguntas::Controle;
        let Some(a) = self
            .estado
            .thread_ativa()
            .and_then(EstadoThread::aprovacao_pendente_ativa)
            .filter(|a| a.ferramenta == "requestUserInput")
            .cloned()
        else {
            return false;
        };
        let mut envio = None;
        let mut parar = false;
        let conectado = self.estado.conectado();
        visual::coluna(ui, |ui| {
            entrada::listar(ui, &mut self.estado);
            envio = perguntas::formulario(ui, &a, conectado, |ui, controle| match controle {
                Controle::Anexar => self.entrada.clipe(ui, &mut self.estado),
                Controle::Parar => {
                    parar = botao_turno(
                        ui,
                        Icone::Parar,
                        "Interromper",
                        conectado,
                        egui::Color32::from_rgb(207, 124, 159),
                    )
                    .clicked();
                }
                Controle::Modelo => {
                    self.entrada.controles(ui, &mut self.estado);
                    if ui.available_width() > 155. {
                        self.seletor.mostrar(ui, &mut self.estado);
                    }
                }
            });
        });
        if parar {
            self.interromper_turno_ativo();
        } else if let Some(d) = envio {
            self.enviar_decisao(&a.id, d);
        }
        true
    }
    fn barra_de_leitura(&mut self, ui: &mut egui::Ui) {
        if let Some(leitura) = &mut self.voz
            && leitura.barra(ui)
        {
            self.voz = None;
        }
    }

    fn desenhar_compositor(&mut self, ui: &mut egui::Ui) {
        self.barra_de_leitura(ui);
        if self.desenhar_perguntas(ui) {
            return;
        }
        let conectado = self.estado.conectado();
        let thread = self.estado.thread_ativa();
        let turno_ativo = thread.is_some_and(EstadoThread::turno_em_andamento);
        let interrupcao_solicitada = thread.is_some_and(EstadoThread::interrupcao_solicitada);
        let salt_thread = self
            .estado
            .thread_ativa
            .as_ref()
            .map_or_else(String::new, |id| id.0.clone());

        let mut clicou_enviar = false;
        let mut clicou_interromper = false;

        visual::coluna(ui, |ui| {
            let foco = ui.make_persistent_id(("foco_pedido", &salt_thread));
            let ativo = ui.memory(|m| m.has_focus(foco));
            let enviar_por_enter = ativo
                && !egui::Popup::is_any_open(ui.ctx())
                && ui.input(|i| i.events.iter().any(enter_sem_modificadores));
            if let Some(t) = self
                .estado
                .thread_ativa
                .as_ref()
                .and_then(|id| self.estado.threads.get_mut(id))
            {
                desenhar_limite(ui, t);
            }
            self.seletor.aviso_alternativo(ui, &mut self.estado);
            moldura_compositor(ui, ativo).show(ui, |ui| {
                entrada::listar(ui, &mut self.estado);
                let rascunho_vazio = self.campo_pedido(ui, &salt_thread, foco)
                    && self
                        .estado
                        .thread_ativa()
                        .is_none_or(|t| t.anexos.is_empty());
                ui.add_space(-6.0);
                ui.allocate_ui_with_layout(
                    egui::vec2(ui.available_width(), 32.),
                    egui::Layout::left_to_right(egui::Align::Center),
                    |ui| {
                        self.entrada.clipe(ui, &mut self.estado);
                        ui.with_layout(
                            egui::Layout::right_to_left(egui::Align::Center).with_main_wrap(true),
                            |ui| {
                                if turno_ativo && rascunho_vazio {
                                    clicou_interromper = botao_turno(
                                        ui,
                                        Icone::Parar,
                                        "Interromper",
                                        conectado && !interrupcao_solicitada,
                                        ui.visuals().error_fg_color,
                                    )
                                    .on_hover_text("Interromper")
                                    .clicked();
                                } else {
                                    let acao = if turno_ativo { "Enfileirar" } else { "Enviar" };
                                    let habilitado = conectado && !rascunho_vazio;
                                    let cor = if habilitado && ui.visuals().dark_mode {
                                        egui::Color32::from_rgb(209, 154, 232)
                                    } else {
                                        ui.visuals().hyperlink_color
                                    };
                                    clicou_enviar =
                                        botao_turno(ui, Icone::Subir, acao, habilitado, cor)
                                            .on_hover_text(format!(
                                                "{acao} (Enter ou {})",
                                                self.atalhos.combinacao(AcaoAtalho::EnviarPedido)
                                            ))
                                            .clicked()
                                            || (habilitado && enviar_por_enter);
                                    if turno_ativo {
                                        clicou_interromper = Icone::Parar
                                            .controle(
                                                ui,
                                                "Interromper",
                                                conectado && !interrupcao_solicitada,
                                                false,
                                            )
                                            .clicked();
                                    }
                                }
                                self.entrada.controles(ui, &mut self.estado);
                                self.seletor.mostrar(ui, &mut self.estado);
                            },
                        );
                    },
                );
            });
            self.rodape_compositor(ui);
        });
        if clicou_enviar {
            self.enviar_pedido_ativo(ui.ctx());
        }
        if clicou_interromper {
            self.interromper_turno_ativo();
        }
    }

    fn escolher_checkout(&mut self, ui: &mut egui::Ui, icone: Icone, nome: &str) {
        let r = ui.add(
            egui::Button::image_and_text(
                icone.imagem(13.).tint(ui.visuals().weak_text_color()),
                egui::RichText::new(nome).weak(),
            )
            .frame_when_inactive(false)
            .truncate(),
        );
        egui::Popup::menu(&r)
            .width(310.)
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .show(|ui| {
                ui.weak("Escolha um projeto Git para usar checkout, worktree e branch.");
                let mut pasta = None;
                for projeto in &self.estado.projetos {
                    if let Some(caminho) = &projeto.caminho
                        && ui
                            .button(&projeto.nome)
                            .on_hover_text(caminho.display().to_string())
                            .clicked()
                    {
                        pasta = Some(caminho.clone());
                    }
                }
                if let Some(pasta) = pasta.or_else(|| {
                    self.barra_lateral
                        .escolher_pasta(ui, &mut self.estado, "Usar nesta conversa")
                }) {
                    if projetos::git(&pasta, &["rev-parse", "--show-toplevel"]).is_err() {
                        self.estado
                            .registrar_aviso("Escolha uma pasta de um repositório Git.");
                        return;
                    }
                    if let Some(id) = self.estado.thread_ativa.clone() {
                        let projeto = self.estado.incluir_pasta(pasta);
                        self.estado.associar_thread_projeto(&id, projeto.clone());
                        self.estado.filtro_projeto = Some(projeto);
                        self.estado.atualizar_nova_thread();
                    } else {
                        self.estado.abrir_projeto(pasta);
                    }
                    self.foco_pendente = Some(FocoPendente::Compositor);
                    ui.close();
                }
            });
    }

    fn rodape_compositor(&mut self, ui: &mut egui::Ui) {
        if !projetos::primeiro(&self.estado) {
            return;
        }
        ui.allocate_ui_with_layout(
            egui::vec2(ui.available_width(), 24.),
            egui::Layout::left_to_right(egui::Align::Center),
            |ui| {
                if self.projetos.preparando(&self.estado) {
                    ui.weak("Preparando checkout…");
                    return;
                }
                if ui.available_width() > 580. {
                    ui.add_space(10.);
                    self.projetos.ambiente_rodape(ui);
                }
                let git = self.projetos.tem_checkout();
                if git {
                    self.projetos.workspace(ui, &self.estado, false);
                } else {
                    self.escolher_checkout(ui, Icone::PastaFechada, "Checkout atual");
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    self.seletor.rodape(ui, &mut self.estado);
                    if git {
                        self.projetos.branch_inicial(ui, &self.estado);
                    } else {
                        self.escolher_checkout(ui, Icone::Git, "Escolher branch");
                    }
                });
            },
        );
    }

    fn desenhar_historico(
        &mut self,
        ui: &mut egui::Ui,
        decisao_clicada: &mut Option<(AprovacaoId, Decisao)>,
    ) -> Option<(ComandoId, ThreadId)> {
        let conectado = self.estado.conectado();
        let id = self.estado.thread_ativa.as_ref()?;
        let thread = self.estado.threads.get_mut(id)?;
        let mut recuperar = None;
        let mut resposta_clicada = None;
        visual::coluna(ui, |ui| {
            egui::ScrollArea::vertical()
                .id_salt(("historico_thread", &thread.id.0))
                .auto_shrink([false, false])
                .stick_to_bottom(true)
                .show(ui, |ui| {
                    let mut anterior = None;
                    for (indice, turno) in thread.turnos.iter().enumerate() {
                        if self.turno_busca == Some(turno.numero) {
                            ui.scroll_to_cursor(Some(egui::Align::Min));
                            self.turno_busca = None;
                        }
                        if let Some(de) = anterior {
                            self.seletor.transferencia(
                                ui,
                                de,
                                turno.agente,
                                turno.modelo.as_deref().unwrap_or_default(),
                                false,
                            );
                        }
                        anterior = Some(turno);
                        let ouvindo = botao_ouvir(
                            self.voz.as_ref(),
                            self.estado.dispositivo.voz.provedor,
                            &thread.id,
                            turno.numero,
                        );
                        let mut acao = None;
                        desenhar_turno(ui, turno, conectado, decisao_clicada, ouvindo, &mut acao);
                        if let Some(acao) = acao {
                            resposta_clicada = Some((indice, acao));
                        }
                        ui.add_space(8.0);
                    }
                    if let Some(de) = anterior {
                        self.seletor.transferencia(
                            ui,
                            de,
                            thread.agente,
                            &self.estado.modelo,
                            true,
                        );
                    }
                    desenhar_fila(ui, thread);
                    recuperar = desenhar_envios_pendentes(ui, thread);
                });
        });
        if let Some((indice, acao)) = resposta_clicada {
            let id = id.clone();
            self.acao_resposta(&id, indice, acao);
        }
        recuperar
    }

    fn desenhar_inicio(&mut self, ui: &mut egui::Ui) {
        ui.add_space((ui.available_height() * 0.45 - 117.).max(0.));
        let mut area = ui.available_rect_before_wrap();
        let margem = ((area.width() - 640.) / 2.).max(0.);
        let ajuste = if self.projetos.aberto {
            margem.min(13.)
        } else {
            0.
        };
        area.min.x += margem + ajuste;
        area.max.x -= margem - ajuste;
        ui.scope_builder(egui::UiBuilder::new().max_rect(area), |ui| {
            let projeto = self
                .estado
                .thread_ativa()
                .filter(|t| t.projeto != crate::estado::ProjetoId::padrao())
                .map(|t| self.estado.nome_curto_projeto(&t.projeto));
            let nomes: Vec<String> = self
                .estado
                .projetos
                .iter()
                .filter(|p| p.id != crate::estado::ProjetoId::padrao())
                .map(|p| p.nome.clone())
                .collect();
            let ids: Vec<crate::estado::ProjetoId> = self
                .estado
                .projetos
                .iter()
                .filter(|p| p.id != crate::estado::ProjetoId::padrao())
                .map(|p| p.id.clone())
                .collect();
            let preparando = self.projetos.preparando(&self.estado);
            let escolha = ui
                .add_enabled_ui(!preparando, |ui| visual::inicio(ui, projeto, &nomes))
                .inner;
            if let Some(escolha) = escolha
                && let Some(id) = self.estado.thread_ativa.clone()
            {
                match escolha {
                    visual::Inicio::SemProjeto => {
                        self.projetos.limpar_escolha(&id);
                        self.estado
                            .associar_thread_projeto(&id, crate::estado::ProjetoId::padrao());
                        self.estado.filtro_projeto = None;
                    }
                    visual::Inicio::Projeto(i) => {
                        self.estado.associar_thread_projeto(&id, ids[i].clone());
                    }
                }
                self.estado.atualizar_nova_thread();
                self.foco_pendente = Some(FocoPendente::Compositor);
            }
            ui.add_space(10.);
            self.desenhar_compositor(ui);
        });
    }

    fn desenhar_painel_central(&mut self, ctx: &egui::Context) {
        let inicio = projetos::primeiro(&self.estado);
        if !inicio {
            egui::TopBottomPanel::bottom("compositor_thread")
                .min_height(142.)
                .show_separator_line(false)
                .frame(
                    egui::Frame::NONE
                        .fill(ctx.style().visuals.panel_fill)
                        .inner_margin(egui::Margin::symmetric(16, 12)),
                )
                .show(ctx, |ui| self.desenhar_compositor(ui));
        }
        let mut decisao_clicada: Option<(AprovacaoId, Decisao)> = None;
        let mut limpar_avisos = false;
        let mut recuperar = None;
        if let Some(leitura) = &mut self.voz
            && let Some(ok) = leitura.terminou(ctx)
        {
            if !ok {
                let aviso = match leitura.ultimo_erro() {
                    Some(erro) => format!(
                        "Falha na leitura: {erro}. Confira o provedor em Configurações > Voz e o mpv."
                    ),
                    None => "Falha na leitura. Confira o provedor em Configurações > Voz e o mpv."
                        .to_owned(),
                };
                self.estado.registrar_aviso(aviso);
            }
            self.voz = None;
        }

        egui::CentralPanel::default().show(ctx, |ui| {
            self.desenhar_faixas_aviso(ui, &mut limpar_avisos);

            if inicio {
                self.desenhar_inicio(ui);
                return;
            }
            recuperar = self.desenhar_historico(ui, &mut decisao_clicada);
        });

        if let Some((id, thread)) = recuperar.as_ref() {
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

    fn acao_resposta(&mut self, id: &ThreadId, indice: usize, acao: AcaoResposta) {
        let Some(thread) = self.estado.threads.get_mut(id) else {
            return;
        };
        let Some(turno) = thread.turnos.get(indice) else {
            return;
        };
        match acao {
            AcaoResposta::Ouvir => {
                self.voz = None;
                let provedor = self.estado.dispositivo.voz.provedor;
                if provedor == ProvedorVoz::Piper && !self.configuracoes.voz_local_instalada() {
                    // O modelo ainda não foi baixado: leva ao botão "Baixar".
                    self.configuracoes.abrir_voz();
                    return;
                }
                match voz::Leitura::iniciar(
                    thread.id.clone(),
                    turno.numero,
                    &turno.resposta,
                    &self.estado.dispositivo.voz,
                    self.configuracoes.pasta_de_voz(),
                ) {
                    Ok(v) => self.voz = Some(v),
                    Err(e) => self
                        .estado
                        .registrar_aviso(format!("Não foi possível iniciar a leitura. {e}")),
                }
            }
            AcaoResposta::Parar => self.voz = None,
            AcaoResposta::Responder => {
                let mut texto = String::new();
                citar(&mut texto, &turno.resposta);
                texto.push_str(&thread.rascunho);
                thread.rascunho = texto;
                self.foco_pendente = Some(FocoPendente::Compositor);
            }
            AcaoResposta::Fork => {
                let projeto = thread.projeto.clone();
                let agente = turno.agente.or(thread.agente);
                let titulo = format!("Fork de {}", thread.titulo_exibido());
                let mut texto = String::from("Histórico da conversa para contexto:\n\n");
                for anterior in &thread.turnos[..=indice] {
                    if let Some(pedido) = &anterior.pedido {
                        texto.push_str("Usuário\n");
                        citar(&mut texto, pedido);
                    }
                    texto.push_str("Agente\n");
                    citar(&mut texto, &anterior.resposta);
                }
                texto.push_str("Continuando a conversa:\n");
                let nova = self.estado.criar_thread_local(Some(projeto));
                if let Some(t) = self.estado.threads.get_mut(&nova) {
                    t.agente = agente;
                    t.titulo = Some(titulo);
                    t.rascunho = texto;
                    self.foco_pendente = Some(FocoPendente::Compositor);
                }
            }
        }
    }

    fn desenhar_faixas_aviso(&mut self, ui: &mut egui::Ui, limpar_avisos: &mut bool) {
        match &self.estado.conexao {
            // Com o backoff padrão, a sexta falha ocorre após cerca de 4 s.
            EstadoConexao::Reconectando { tentativa: 6.., .. } => {
                ui.horizontal_wrapped(|ui| {
                    ui.label("Não foi possível conectar ao AGI.");
                    if ui.button("Tentar novamente").clicked() {
                        self.transporte.reconectar_agora();
                    }
                });
                if crate::caminhos::caminho_socket(std::env::var_os("XDG_RUNTIME_DIR"))
                    .is_ok_and(|p| p != crate::transporte::socket_da_sessao())
                {
                    ui.weak("Para usar a sessão principal, abra o AGI pelo menu de aplicativos.");
                }
            }
            EstadoConexao::ErroConfiguracao(_) => {
                ui.label(
                    "Não foi possível localizar a sessão. Abra o AGI pelo menu de aplicativos.",
                );
            }
            _ => {}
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
}

impl<T: TransporteDaemon + 'static> eframe::App for AppUi<T> {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.desenhar(ctx);
    }
}

fn cabecalho_turno(ui: &mut egui::Ui, turno: &TurnoUi) {
    use crate::estado::{agora_unix_s, formatar_duracao};
    match turno.estado {
        EstadoTurno::EmAndamento {
            interrupcao_solicitada: false,
        } => {
            let rotulo = turno.inicio_unix_s.map_or_else(
                || "Trabalhando".to_owned(),
                |t| format!("Trabalhando há {}", formatar_duracao(t, agora_unix_s())),
            );
            ui.weak(rotulo);
            ui.separator();
        }
        EstadoTurno::Concluido if turno.duracao_s.is_some_and(|s| s >= 5) => {
            ui.weak(format!(
                "Trabalhou por {}",
                formatar_duracao(0, turno.duracao_s.unwrap_or_default())
            ));
            ui.separator();
        }
        EstadoTurno::Concluido if turno.modelo.is_some() => {}
        _ => {
            ui.label(rotulo_estado_turno(&turno.estado));
        }
    }
}
/// O botão de ler em voz alta de uma resposta. Sem provedor de voz ativo, não há botão.
#[derive(Clone, Copy)]
enum BotaoOuvir {
    Oculto,
    Ler,
    Parar,
}

fn botao_ouvir(
    voz: Option<&voz::Leitura>,
    provedor: ProvedorVoz,
    thread: &ThreadId,
    numero: u64,
) -> BotaoOuvir {
    if voz.is_some_and(|v| v.thread == *thread && v.numero == numero) {
        BotaoOuvir::Parar
    } else if provedor == ProvedorVoz::Desativado {
        BotaoOuvir::Oculto
    } else {
        BotaoOuvir::Ler
    }
}

#[derive(Clone, Copy)]
enum AcaoResposta {
    Fork,
    Responder,
    Ouvir,
    Parar,
}

fn citar(destino: &mut String, texto: &str) {
    for linha in texto.lines() {
        destino.push_str("> ");
        destino.push_str(linha);
        destino.push('\n');
    }
    destino.push('\n');
}

fn botoes_resposta(
    ui: &mut egui::Ui,
    turno: &TurnoUi,
    ouvindo: BotaoOuvir,
    acao: &mut Option<AcaoResposta>,
) {
    ui.horizontal(|ui| {
        if Icone::Copiar.botao(ui, "Copiar mensagem").clicked() {
            ui.ctx().copy_text(turno.resposta.clone());
        }
        if Icone::Git
            .botao(ui, "Criar fork a partir desta resposta")
            .clicked()
        {
            *acao = Some(AcaoResposta::Fork);
        }
        if Icone::Responder
            .botao(ui, "Responder a esta resposta")
            .clicked()
        {
            *acao = Some(AcaoResposta::Responder);
        }
        let (icone, nome, comando) = match ouvindo {
            BotaoOuvir::Oculto => return,
            BotaoOuvir::Parar => (Icone::Parar, "Parar leitura", AcaoResposta::Parar),
            BotaoOuvir::Ler => (Icone::Ouvir, "Ler em voz alta", AcaoResposta::Ouvir),
        };
        if icone.botao(ui, nome).clicked() {
            *acao = Some(comando);
        }
    });
}

fn desenhar_turno(
    ui: &mut egui::Ui,
    turno: &TurnoUi,
    conectado: bool,
    decisao_clicada: &mut Option<(AprovacaoId, Decisao)>,
    ouvindo: BotaoOuvir,
    acao: &mut Option<AcaoResposta>,
) {
    ui.push_id(turno.numero, |ui| {
        ui.vertical(|ui| {
            ui.style_mut()
                .text_styles
                .insert(egui::TextStyle::Body, egui::FontId::monospace(14.));
            ui.add_space(if turno.numero == 1 { 26. } else { 14. });
            if let Some(pedido) = &turno.pedido {
                midia::enviados(ui, &turno.anexos);
                let pedido = midia::sem_resumo(pedido, &turno.anexos);
                if !pedido.is_empty() || turno.anexos.iter().any(|a| a.mime.starts_with("audio/")) {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                        let largura = ui.available_width() * 0.80;
                        let texto = ui.painter().layout(
                            pedido.to_owned(),
                            egui::FontId::monospace(14.),
                            ui.visuals().text_color(),
                            (largura - 28.).max(1.),
                        );
                        let minimo = if turno.anexos.is_empty() { 0. } else { 260. };
                        ui.set_max_width(largura.min((texto.size().x + 28.).max(minimo)));
                        egui::Frame::NONE
                            .fill(ui.visuals().faint_bg_color)
                            .stroke(ui.visuals().widgets.noninteractive.bg_stroke)
                            .corner_radius(7)
                            .inner_margin(12)
                            .show(ui, |ui| {
                                ui.vertical(|ui| {
                                    for a in &turno.anexos {
                                        if a.mime.starts_with("audio/") {
                                            midia::audio(ui, a);
                                        }
                                    }
                                    if !pedido.is_empty() {
                                        ui.add(
                                            egui::Label::new(pedido)
                                                .wrap()
                                                .halign(egui::Align::Min),
                                        );
                                    }
                                });
                            });
                    });
                }
                ui.add_space(36.);
            }
            if let Some(motivo) = turno.limite() {
                if !turno.resposta.trim().is_empty() && turno.resposta.trim() != motivo.trim() {
                    visual::resposta(ui, &turno.resposta);
                }
                return;
            }
            cabecalho_turno(ui, turno);

            if !turno.diff.is_empty() {
                ui.collapsing("Diff do Turno", |ui| {
                    egui::ScrollArea::both().max_height(320.).show(ui, |ui| {
                        ui.monospace(&turno.diff);
                    });
                });
            }
            for a in &turno.aprovacoes {
                if a.ferramenta == "requestUserInput" {
                    perguntas::resumo(ui, a);
                }
            }
            if !turno.resposta.is_empty() {
                visual::resposta(ui, &turno.resposta);
                if matches!(turno.estado, EstadoTurno::Concluido) {
                    botoes_resposta(ui, turno, ouvindo, acao);
                }
            } else if matches!(turno.estado, EstadoTurno::EmAndamento { .. })
                && turno.aprovacoes.is_empty()
            {
                ui.weak("Pensando");
            }

            for aprov in &turno.aprovacoes {
                if aprov.ferramenta == "requestUserInput" {
                    continue;
                }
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
                            Decisao::Responder(_) => "Enviando respostas…",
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
                        Decisao::Responder(_) => "Respondida",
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

fn desenhar_limite(ui: &mut egui::Ui, t: &mut EstadoThread) {
    let Some(turno) = t.turnos.last().filter(|turno| turno.agente == t.agente) else {
        return;
    };
    let Some(motivo) = turno.limite() else { return };
    let agora = crate::estado::agora_unix_s();
    if turno
        .renovacao
        .as_ref()
        .is_some_and(|(ate, _)| *ate <= agora)
    {
        return;
    }
    let pode_retomar = t.pode_retomar();
    egui::Frame::group(ui.style())
        .inner_margin(6)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                ui.label(egui::RichText::new("Limite de uso atingido").size(12.))
                    .on_hover_text(motivo);
                if let Some((ate, legenda)) = &turno.renovacao {
                    ui.weak(legenda);
                    ui.ctx()
                        .request_repaint_after(std::time::Duration::from_secs(
                            ate.saturating_sub(agora),
                        ));
                    if t.retomar_em.is_some() {
                        if ui.small_button("Cancelar retomada").clicked() {
                            t.retomar_em = None;
                        }
                    } else if pode_retomar
                        && ui
                            .small_button("Retomar na renovação")
                            .on_hover_text("Reenvia o pedido original uma vez com o AGI aberto.")
                            .clicked()
                    {
                        t.retomar_em = Some(*ate);
                    }
                    if ui.small_button("Adiar até a renovação").clicked() {
                        t.adiada_ate_unix_s = Some(*ate);
                    }
                } else if let Some((_, horario)) = motivo.split_once("resets ") {
                    ui.weak(format!("Renova às {horario}"));
                }
            });
        });
}

fn desenhar_envios_pendentes(
    ui: &mut egui::Ui,
    thread: &EstadoThread,
) -> Option<(ComandoId, ThreadId)> {
    let mut recuperar = None;
    for (idx, pedido) in thread.pedidos_aguardando_inicio.iter().enumerate() {
        ui.push_id(("aguardando", idx), |ui| {
            egui::Frame::group(ui.style()).show(ui, |ui| {
                ui.weak("Enviado ao daemon — aguardando início do Turno");
                ui.label(pedido);
                if let Some((id, thread)) = thread.envio.as_ref().and_then(id_do_pedido)
                    && ui
                        .button("Recuperar na fila")
                        .on_hover_text("Confira se o daemon recebeu o pedido antes de reenviar.")
                        .clicked()
                {
                    recuperar = Some((id.clone(), thread.clone()));
                }
            });
        });
    }
    recuperar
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

fn botao_turno(
    ui: &mut egui::Ui,
    icone: Icone,
    acao: &str,
    ativo: bool,
    cor: egui::Color32,
) -> egui::Response {
    let tinta = if ativo {
        ui.visuals().panel_fill
    } else {
        ui.visuals().weak_text_color()
    };
    let fundo = if ativo {
        cor
    } else {
        ui.visuals().faint_bg_color
    };
    let resp = ui.add_enabled(
        ativo,
        egui::Button::image(icone.imagem(16.).tint(tinta))
            .fill(fundo)
            .corner_radius(16)
            .min_size(egui::vec2(32., 32.)),
    );
    visual::rotulo(&resp, acao);
    resp
}

fn moldura_compositor(ui: &egui::Ui, ativo: bool) -> egui::Frame {
    egui::Frame::NONE
        .inner_margin(egui::Margin {
            left: 12,
            right: 9,
            top: 16,
            bottom: 8,
        })
        .corner_radius(6)
        .stroke(if ativo {
            egui::Stroke::new(1.0_f32, ui.visuals().hyperlink_color)
        } else {
            ui.visuals().window_stroke
        })
        .fill(ui.visuals().window_fill)
}

fn enter_sem_modificadores(evento: &egui::Event) -> bool {
    matches!(evento,egui::Event::Key{key:egui::Key::Enter,pressed:true,repeat:false,modifiers,..} if modifiers.is_none())
}

/// "/" e título "Nova conversa" depois do botão de nova conversa, em x=346.5 (casca.44): a régua
/// mede o título em y=15.2 com 21.6px de altura.
fn titulo_nova_conversa(ui: &mut egui::Ui, meio: f32, fim_botao: f32) {
    let barra = egui::Rect::from_min_size(
        egui::pos2(fim_botao + 8., meio - 10.8),
        egui::vec2(9., 21.6),
    );
    ui.put(
        barra,
        egui::Label::new(
            egui::RichText::new("/")
                .size(14.)
                .color(egui::Color32::from_rgb(161, 161, 161)),
        ),
    );
    let largura_titulo = (ui.max_rect().right() - 346.5 - 24.).max(40.);
    let titulo = egui::Rect::from_min_size(
        egui::pos2(346.5, meio - 10.8),
        egui::vec2(largura_titulo, 21.6),
    );
    ui.put(
        titulo,
        egui::Label::new(
            egui::RichText::new("Nova conversa")
                .size(14.)
                .strong()
                .color(egui::Color32::from_rgb(245, 245, 245)),
        )
        .truncate(),
    );
}
