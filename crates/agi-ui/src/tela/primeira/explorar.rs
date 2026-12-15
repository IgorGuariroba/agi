//! Diálogo "Adicionar Provedor" (casca.37–39), aberto por "Explorar" na primeira tela.
//!
//! Passo 1 ("Provedor"): Provedores nativos em grade, "Mais Provedores" e o Registro ACP
//! (baixado em segundo plano). Passo 2 ("Identidade") e passo 3 ("Configuração") são
//! placeholders: nada é gravado nesta fatia.

use std::fmt::Debug;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use eframe::egui;
use egui::{Color32, CornerRadius, Pos2, Rect, Sense, Stroke, StrokeKind, UiBuilder, vec2};
use serde::Deserialize;

use super::{
    BORDA, BOTAO, BOTAO_HOVER, FRACO, LINHA, PASSO_APAGADO, PRIMARIA, TEXTO, botao, fonte,
    icone_do_agente, imagem, medir,
};

/// Endereço do Registro ACP (catálogo de Agentes).
const URL_REGISTRO: &str = "https://cdn.agentclientprotocol.com/registry/v1/latest/registry.json";
/// Ids do Registro que já são Provedores nativos: não entram na lista.
const NATIVOS_NO_REGISTRO: [&str; 8] = [
    "antigravity-acp",
    "claude-acp",
    "codex-acp",
    "cursor",
    "grok-build",
    "opencode",
    "opencode-v2",
    "pi-acp",
];
/// Provedores nativos na grade (a ordem da régua) e os de "Mais Provedores".
const PRINCIPAIS: [&str; 7] = [
    "Codex",
    "Claude",
    "Grok Build",
    "OpenCode",
    "Antigravity",
    "Muse Code",
    "Pi",
];
const EXTRAS: [(&str, Option<&str>); 2] = [("fx", None), ("Kiro", Some("Acesso antecipado"))];

const LARGURA: f32 = 768.;
const ALTURA: f32 = 868.;
/// Padding horizontal do diálogo (24 px) mais a borda (1 px).
const MARGEM: f32 = 25.;
const CARTAO_LARGURA: f32 = 353.;
const CARTAO_ALTURA: f32 = 44.;
const PASSO_ALTURA: f32 = 36.;
const RODAPE_ALTURA: f32 = 28.;
const RODAPE_BASE: f32 = 17.;
const CARTAO_GAP: f32 = 12.;

/// Fonte do Registro ACP: a rede em produção, JSON fixo nos testes.
pub(super) trait FonteRegistro: Send + Sync + Debug {
    fn json(&self) -> Result<String, String>;
}

/// Lê o catálogo de `URL_REGISTRO` pela rede.
#[derive(Debug)]
pub(super) struct Cdn;

impl FonteRegistro for Cdn {
    fn json(&self) -> Result<String, String> {
        let agente = ureq::Agent::new_with_config(
            ureq::config::Config::builder()
                .timeout_global(Some(Duration::from_secs(20)))
                .build(),
        );
        let mut resposta = agente.get(URL_REGISTRO).call().map_err(|e| e.to_string())?;
        resposta
            .body_mut()
            .read_to_string()
            .map_err(|e| e.to_string())
    }
}

/// JSON fixo, para os testes.
#[derive(Debug)]
pub(super) struct Fixo(pub(super) String);

impl FonteRegistro for Fixo {
    fn json(&self) -> Result<String, String> {
        Ok(self.0.clone())
    }
}

#[derive(Deserialize)]
struct Catalogo {
    agents: Vec<Registrado>,
}

#[derive(Deserialize)]
struct Registrado {
    id: String,
    name: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    website: Option<String>,
    #[serde(default)]
    repository: Option<String>,
}

/// Agente do Registro ACP que ainda não é Provedor nativo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Entrada {
    id: String,
    nome: String,
    descricao: String,
    /// Site ("Sobre"); o repositório se não houver site.
    link: Option<String>,
}

/// Lista os compatíveis do catálogo JSON, na ordem do Registro.
fn compativeis(json: &str) -> Result<Vec<Entrada>, String> {
    let catalogo: Catalogo = serde_json::from_str(json).map_err(|e| e.to_string())?;
    Ok(catalogo
        .agents
        .into_iter()
        .filter(|a| !NATIVOS_NO_REGISTRO.contains(&a.id.as_str()))
        .map(|a| {
            let link = a
                .website
                .filter(|s| !s.is_empty())
                .or(a.repository)
                .filter(|s| !s.is_empty());
            Entrada {
                id: a.id,
                nome: a.name,
                descricao: a.description,
                link,
            }
        })
        .collect())
}

/// Busca sem diferenciar maiúsculas em nome e descrição.
fn filtrar<'a>(lista: &'a [Entrada], busca: &str) -> Vec<&'a Entrada> {
    let busca = busca.trim().to_lowercase();
    lista
        .iter()
        .filter(|e| {
            busca.is_empty()
                || e.nome.to_lowercase().contains(&busca)
                || e.descricao.to_lowercase().contains(&busca)
        })
        .collect()
}

#[derive(Debug, Default)]
enum Registro {
    #[default]
    Nao,
    Carregando,
    Pronto(Vec<Entrada>),
    Falhou,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Etapa {
    Provedor,
    Identidade,
    Configuracao,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Selecao {
    Provedor(&'static str),
    Registro(String),
}

/// O que o diálogo pediu à primeira tela.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Pedido {
    /// "Entrar no Codex": mesmo efeito do "Configurar" do Codex na primeira tela.
    EntrarCodex,
}

/// Ação de um botão do rodapé.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Acao {
    Cancelar,
    Manual,
    Entrar,
    Proximo,
    Voltar,
}

#[derive(Debug)]
pub(super) struct Explorar {
    aberto: bool,
    etapa: Etapa,
    selecao: Selecao,
    /// Grade de Provedores e "Mais Provedores" visíveis ("Mostrar menos" recolhe).
    expandido: bool,
    /// Formulário "Inserir manualmente" no lugar da lista do Registro.
    manual: bool,
    busca: String,
    manual_campos: [String; 4],
    rotulo: String,
    instancia: String,
    cor: String,
    maquina: String,
    /// Botão "Explorar", para devolver o foco ao fechar.
    retorno: Option<egui::Id>,
    fonte: Arc<dyn FonteRegistro>,
    registro: Arc<Mutex<Registro>>,
}

impl Default for Explorar {
    fn default() -> Self {
        Self {
            aberto: false,
            etapa: Etapa::Provedor,
            selecao: Selecao::Provedor("Codex"),
            expandido: true,
            manual: false,
            busca: String::new(),
            manual_campos: Default::default(),
            rotulo: String::new(),
            instancia: String::new(),
            cor: String::new(),
            maquina: String::new(),
            retorno: None,
            fonte: Arc::new(Cdn),
            registro: Arc::new(Mutex::new(Registro::Nao)),
        }
    }
}

impl Explorar {
    /// Troca a fonte do Registro (testes); vale para a próxima abertura.
    pub(super) fn usar_fonte(&mut self, fonte: Arc<dyn FonteRegistro>) {
        self.fonte = fonte;
    }

    /// Abre sempre no passo 1 com Codex marcado; o Registro só é baixado uma vez.
    pub(super) fn abrir(&mut self, ctx: &egui::Context, retorno: egui::Id) {
        self.aberto = true;
        self.retorno = Some(retorno);
        self.etapa = Etapa::Provedor;
        self.selecao = Selecao::Provedor("Codex");
        self.expandido = true;
        self.manual = false;
        self.busca.clear();
        self.maquina = super::super::barra_lateral::detectar_nome_ambiente();
        self.iniciar_registro(ctx);
    }

    fn iniciar_registro(&mut self, ctx: &egui::Context) {
        {
            let mut estado = self.registro.lock().unwrap_or_else(PoisonError::into_inner);
            if !matches!(*estado, Registro::Nao) {
                return;
            }
            *estado = Registro::Carregando;
        }
        let (fonte, registro, ctx) = (
            Arc::clone(&self.fonte),
            Arc::clone(&self.registro),
            ctx.clone(),
        );
        std::thread::spawn(move || {
            let estado = match fonte.json().and_then(|json| compativeis(&json)) {
                Ok(lista) => Registro::Pronto(lista),
                Err(_) => Registro::Falhou,
            };
            *registro.lock().unwrap_or_else(PoisonError::into_inner) = estado;
            ctx.request_repaint();
        });
    }

    fn fechar(&mut self, ctx: &egui::Context) {
        self.aberto = false;
        if let Some(id) = self.retorno.take() {
            ctx.memory_mut(|m| m.request_focus(id));
        }
    }

    /// Desenha o diálogo sobre a primeira tela. `None` quando fechado ou sem pedido.
    pub(super) fn desenhar(&mut self, ctx: &egui::Context) -> Option<Pedido> {
        if !self.aberto {
            return None;
        }
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.fechar(ctx);
            return None;
        }
        let tela = ctx.content_rect();
        let tamanho = vec2(
            LARGURA.min(tela.width() - 32.),
            ALTURA.min(tela.height() - 32.),
        );
        let dialogo = Rect::from_center_size(tela.center(), tamanho);
        let mut fechar = false;

        // Fundo: inerte para a tela de trás e fecha ao clicar; o diálogo, por cima, absorve os cliques.
        egui::Area::new(egui::Id::new("explorar_fundo"))
            .order(egui::Order::Foreground)
            .fixed_pos(tela.min)
            .show(ctx, |ui| {
                let resposta = ui.interact(tela, ui.id().with("fundo"), Sense::click());
                ui.painter()
                    .rect_filled(tela, CornerRadius::ZERO, Color32::from_black_alpha(160));
                if resposta.clicked() {
                    fechar = true;
                }
            });

        let mut pedido = None;
        egui::Area::new(egui::Id::new("explorar_dialogo"))
            .order(egui::Order::Foreground)
            .fixed_pos(dialogo.min)
            .show(ctx, |ui| {
                ui.ctx().accesskit_node_builder(ui.id(), |n| {
                    n.set_role(egui::accesskit::Role::Dialog);
                    n.set_label("Adicionar Provedor");
                });
                // Registrado antes dos filhos: o fundo do diálogo fica por baixo dos botões.
                ui.interact(dialogo, ui.id().with("corpo"), Sense::click());
                let p = ui.painter();
                p.rect_filled(
                    dialogo,
                    CornerRadius::same(16),
                    Color32::from_black_alpha(204),
                );
                p.rect_stroke(
                    dialogo,
                    CornerRadius::same(16),
                    Stroke::new(1_f32, Color32::from_white_alpha(20)),
                    StrokeKind::Inside,
                );
                self.cabecalho(ui, dialogo, &mut fechar);
                self.passos(ui, dialogo);
                let corpo = Rect::from_min_max(
                    Pos2::new(dialogo.left() + MARGEM, dialogo.top() + 148.),
                    Pos2::new(
                        dialogo.right() - MARGEM,
                        dialogo.bottom() - RODAPE_BASE - RODAPE_ALTURA - 16.,
                    ),
                );
                ui.scope_builder(UiBuilder::new().max_rect(corpo), |ui| {
                    self.corpo(ui);
                });
                self.rodape(ui, dialogo, &mut fechar, &mut pedido);
            });

        if fechar || pedido.is_some() {
            self.fechar(ctx);
        }
        pedido
    }

    fn cabecalho(&mut self, ui: &mut egui::Ui, d: Rect, fechar: &mut bool) {
        let pintor = ui.painter();
        let esq = d.left() + MARGEM;
        pintor.text(
            Pos2::new(esq, d.top() + 25.),
            egui::Align2::LEFT_TOP,
            "Adicionar Provedor",
            fonte(20., true),
            TEXTO,
        );
        pintor.text(
            Pos2::new(esq, d.top() + 60.5),
            egui::Align2::LEFT_TOP,
            format!(
                "Adicione uma conta ou configure um provedor em {}.",
                self.maquina
            ),
            fonte(14., false),
            FRACO,
        );
        // "Fechar": 32x32, canto superior direito.
        let x_rect = Rect::from_min_size(
            Pos2::new(d.right() - 9. - 32., d.top() + 9.),
            vec2(32., 32.),
        );
        let resposta = ui.interact(x_rect, ui.id().with("fechar"), Sense::click());
        resposta
            .widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, "Fechar"));
        let pintor = ui.painter();
        if resposta.hovered() {
            pintor.rect_filled(x_rect, CornerRadius::same(8), BOTAO_HOVER);
        }
        let centro = x_rect.center();
        let meio = 6.;
        for (de, ate) in [
            ((-meio, -meio), (meio, meio)),
            ((-meio, meio), (meio, -meio)),
        ] {
            pintor.line_segment(
                [
                    Pos2::new(centro.x + de.0, centro.y + de.1),
                    Pos2::new(centro.x + ate.0, centro.y + ate.1),
                ],
                Stroke::new(1.5_f32, TEXTO),
            );
        }
        if resposta.clicked() {
            *fechar = true;
        }
    }

    /// Faixa "1 Provedor · 2 Identidade · 3 Configuração"; o passo atual fica em destaque.
    fn passos(&self, ui: &mut egui::Ui, d: Rect) {
        let faixa =
            Rect::from_min_size(Pos2::new(d.left() + MARGEM, d.top() + 88.), vec2(718., 44.));
        let nomes = ["Provedor", "Identidade", "Configuração"];
        let atual = match self.etapa {
            Etapa::Provedor => 0,
            Etapa::Identidade => 1,
            Etapa::Configuracao => 2,
        };
        for (i, nome) in nomes.iter().enumerate() {
            let r = Rect::from_min_size(
                Pos2::new(
                    faixa.left() + 4. + f32::from(u8::try_from(i).unwrap_or(0)) * 238.,
                    faixa.top() + 4.,
                ),
                vec2(234., PASSO_ALTURA),
            );
            let rotulo = format!("{} {}", i + 1, nome);
            let resposta = ui.interact(r, ui.id().with(("passo", i)), Sense::hover());
            resposta.widget_info(|| {
                egui::WidgetInfo::labeled(
                    egui::WidgetType::Label,
                    true,
                    format!("{nome}, passo {}", i + 1),
                )
            });
            let p = ui.painter();
            let (fundo, cor) = if i == atual {
                (Color32::from_gray(17), TEXTO)
            } else {
                (Color32::TRANSPARENT, PASSO_APAGADO)
            };
            if i == atual {
                p.rect_filled(r, CornerRadius::same(8), fundo);
            }
            p.text(
                Pos2::new(r.left() + 10., r.center().y),
                egui::Align2::LEFT_CENTER,
                rotulo,
                fonte(16., false),
                cor,
            );
        }
    }

    fn corpo(&mut self, ui: &mut egui::Ui) {
        ui.spacing_mut().item_spacing = vec2(CARTAO_GAP, 8.);
        egui::ScrollArea::vertical()
            .id_salt("explorar_corpo")
            .auto_shrink([false, false])
            .show(ui, |ui| match self.etapa {
                Etapa::Provedor => self.passo_provedor(ui),
                Etapa::Identidade => self.passo_identidade(ui),
                Etapa::Configuracao => {
                    ui.label(
                        egui::RichText::new("Esta etapa ainda não está disponível.")
                            .font(fonte(14., false))
                            .color(FRACO),
                    );
                }
            });
    }

    fn passo_provedor(&mut self, ui: &mut egui::Ui) {
        if !self.expandido {
            let r = linha(ui, RODAPE_ALTURA);
            if botao(
                ui,
                r.right(),
                r.top(),
                RODAPE_ALTURA,
                9.,
                "Mostrar mais",
                "Mostrar mais",
                14.,
                false,
            )
            .clicked()
            {
                self.expandido = true;
            }
            return;
        }
        for par in PRINCIPAIS.chunks(2) {
            let r = linha(ui, CARTAO_ALTURA);
            for (col, nome) in par.iter().enumerate() {
                let rect = Rect::from_min_size(
                    Pos2::new(r.left() + coluna(col), r.top()),
                    vec2(CARTAO_LARGURA, CARTAO_ALTURA),
                );
                self.cartao(ui, rect, nome, None);
            }
        }
        let r = linha(ui, RODAPE_ALTURA);
        if botao(
            ui,
            r.right(),
            r.top(),
            RODAPE_ALTURA,
            9.,
            "Mostrar menos",
            "Mostrar menos",
            14.,
            false,
        )
        .clicked()
        {
            self.expandido = false;
        }

        texto_linha(ui, "Mais Provedores");
        let r = linha(ui, CARTAO_ALTURA);
        for (col, (nome, badge)) in EXTRAS.iter().enumerate() {
            let rect = Rect::from_min_size(
                Pos2::new(r.left() + coluna(col), r.top()),
                vec2(CARTAO_LARGURA, CARTAO_ALTURA),
            );
            self.cartao(ui, rect, nome, *badge);
        }

        divisor(ui, "Ou escolha no Registro ACP");
        self.barra_registro(ui);
        self.lista_registro(ui);
    }

    /// Cartão de um Provedor nativo: ícone, nome, selo azul quando marcado.
    fn cartao(&mut self, ui: &mut egui::Ui, rect: Rect, nome: &'static str, badge: Option<&str>) {
        let resposta = ui
            .interact(rect, ui.id().with(("cartao", nome)), Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        let ativo = self.selecao == Selecao::Provedor(nome);
        resposta.widget_info(|| {
            egui::WidgetInfo::selected(egui::WidgetType::Button, true, ativo, nome)
        });
        let cor_borda = if ativo { PRIMARIA } else { BORDA };
        let p = ui.painter();
        p.rect(
            rect,
            CornerRadius::same(8),
            if resposta.hovered() {
                BOTAO_HOVER
            } else {
                BOTAO
            },
            Stroke::new(1_f32, cor_borda),
            StrokeKind::Inside,
        );
        let icone = Rect::from_min_size(
            Pos2::new(rect.left() + 12., rect.center().y - 8.),
            vec2(16., 16.),
        );
        match icone_do_agente(nome) {
            Some(fonte_icone) => imagem(ui, fonte_icone, icone, Color32::WHITE),
            None => inicial(ui, icone, nome),
        }
        let p = ui.painter();
        p.text(
            Pos2::new(rect.left() + 40., rect.center().y),
            egui::Align2::LEFT_CENTER,
            nome,
            fonte(14., false),
            TEXTO,
        );
        if let Some(texto) = badge {
            let x = rect.left() + 40. + medir(ui, nome, fonte(14., false)).x + 8.;
            let largura = medir(ui, texto, fonte(10., false)).x + 12.;
            let caixa_badge =
                Rect::from_min_size(Pos2::new(x, rect.center().y - 8.), vec2(largura, 16.));
            let p = ui.painter();
            p.rect_filled(caixa_badge, CornerRadius::same(4), Color32::from_gray(24));
            p.text(
                caixa_badge.center(),
                egui::Align2::CENTER_CENTER,
                texto,
                fonte(10., false),
                FRACO,
            );
        }
        if ativo {
            let c = Pos2::new(rect.right() - 14., rect.center().y);
            let p = ui.painter();
            p.circle_filled(c, 8., PRIMARIA);
            let branco = Stroke::new(1.5_f32, Color32::WHITE);
            p.line_segment([c + vec2(-3.5, 0.), c + vec2(-1., 2.8)], branco);
            p.line_segment([c + vec2(-1., 2.8), c + vec2(3.5, -2.8)], branco);
        }
        if resposta.clicked() {
            self.selecao = Selecao::Provedor(nome);
        }
    }

    /// Busca, "Inserir manualmente" e "Comando ACP local".
    fn barra_registro(&mut self, ui: &mut egui::Ui) {
        let r = linha(ui, RODAPE_ALTURA);
        let direita = r.right();
        let comando = "Comando ACP local";
        let largura_comando = medir(ui, comando, fonte(14., false)).x + 2. * 9. + 2.;
        // Sem efeito nesta fatia: o comando local ainda não existe.
        botao(
            ui,
            direita,
            r.top(),
            RODAPE_ALTURA,
            9.,
            comando,
            comando,
            14.,
            false,
        );
        let manual = "Inserir manualmente";
        let rotulo_manual = if self.manual {
            "Lista do Registro"
        } else {
            manual
        };
        let largura_manual = medir(ui, rotulo_manual, fonte(14., false)).x + 2. * 9. + 2.;
        let esquerda_manual = direita - largura_comando - 8.;
        if botao(
            ui,
            esquerda_manual,
            r.top(),
            RODAPE_ALTURA,
            9.,
            rotulo_manual,
            rotulo_manual,
            14.,
            false,
        )
        .clicked()
        {
            self.manual = !self.manual;
        }
        // A busca ocupa o que sobra à esquerda dos dois botões.
        let busca = Rect::from_min_max(
            r.left_top(),
            Pos2::new(esquerda_manual - largura_manual - 8., r.bottom()),
        );
        let resposta = ui.put(
            busca,
            egui::TextEdit::singleline(&mut self.busca)
                .hint_text("Buscar agentes…")
                .font(fonte(14., false))
                .desired_width(busca.width()),
        );
        resposta.widget_info(|| {
            egui::WidgetInfo::labeled(egui::WidgetType::TextEdit, true, "Buscar agentes…")
        });
    }

    fn lista_registro(&mut self, ui: &mut egui::Ui) {
        if self.manual {
            self.formulario_manual(ui);
            return;
        }
        // Cópia da lista: o Registro pode ser trocado pela thread enquanto o quadro é desenhado.
        let (lista, contagem, vazio) = {
            let estado = self.registro.lock().unwrap_or_else(PoisonError::into_inner);
            match &*estado {
                Registro::Nao | Registro::Carregando => {
                    (Vec::new(), "Buscando no Registro ACP.".to_owned(), false)
                }
                Registro::Falhou => (
                    Vec::new(),
                    "Não foi possível consultar o Registro ACP.".to_owned(),
                    false,
                ),
                Registro::Pronto(todos) => {
                    let achados = filtrar(todos, &self.busca);
                    let contagem = match achados.len() {
                        1 => "1 agente compatível encontrado.".to_owned(),
                        n => format!("{n} agentes compatíveis encontrados."),
                    };
                    let vazio = achados.is_empty();
                    (achados.into_iter().cloned().collect(), contagem, vazio)
                }
            }
        };
        texto_linha(ui, &contagem);
        if vazio {
            ui.label(
                egui::RichText::new("Nenhum agente compatível encontrado")
                    .font(fonte(14., true))
                    .color(TEXTO),
            );
            texto_linha(ui, "Tente uma busca mais ampla.");
        }
        let ctx = ui.ctx().clone();
        for entrada in &lista {
            self.linha_agente(ui, &ctx, entrada);
        }
    }

    fn linha_agente(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, entrada: &Entrada) {
        let galley = ui.painter().layout(
            entrada.descricao.clone(),
            fonte(12., false),
            FRACO,
            718. - 36. - 260.,
        );
        let altura = (galley.size().y + 30.).max(56.);
        let r = linha(ui, altura);
        let selecionado = self.selecao == Selecao::Registro(entrada.id.clone());
        if selecionado {
            ui.painter().rect_filled(r, CornerRadius::same(8), BOTAO);
        }
        let inicial_rect =
            Rect::from_min_size(Pos2::new(r.left() + 4., r.top() + 6.), vec2(24., 24.));
        inicial(ui, inicial_rect, &entrada.nome);
        let x = r.left() + 36.;
        let p = ui.painter();
        p.text(
            Pos2::new(x, r.top() + 6.),
            egui::Align2::LEFT_TOP,
            &entrada.nome,
            fonte(14., false),
            TEXTO,
        );
        p.galley(Pos2::new(x, r.top() + 26.), galley, FRACO);

        let adicionar = "Adicionar";
        let rotulo_nome = format!("Adicionar {}", entrada.nome);
        let largura_adicionar = medir(ui, adicionar, fonte(12., false)).x + 2. * 7. + 2.;
        let resposta_adicionar = botao(
            ui,
            r.right() - 4.,
            r.top() + 6.,
            24.,
            7.,
            adicionar,
            &rotulo_nome,
            12.,
            false,
        );
        if resposta_adicionar.clicked() {
            self.selecao = Selecao::Registro(entrada.id.clone());
        }
        // "Sobre <nome>": abre o site (ou o repositório) no navegador.
        let sobre = "Sobre";
        let largura_sobre = medir(ui, sobre, fonte(12., false)).x;
        let rect_sobre = Rect::from_min_size(
            Pos2::new(
                r.right() - 4. - largura_adicionar - 16. - largura_sobre,
                r.top() + 6.,
            ),
            vec2(largura_sobre, 24.),
        );
        let resposta_sobre = ui
            .interact(
                rect_sobre,
                ui.id().with(("sobre", &entrada.id)),
                Sense::click(),
            )
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        resposta_sobre.widget_info(|| {
            egui::WidgetInfo::labeled(
                egui::WidgetType::Link,
                true,
                format!("Sobre {}", entrada.nome),
            )
        });
        ui.painter().text(
            rect_sobre.left_center(),
            egui::Align2::LEFT_CENTER,
            sobre,
            fonte(12., false),
            if resposta_sobre.hovered() {
                TEXTO
            } else {
                FRACO
            },
        );
        if resposta_sobre.clicked()
            && let Some(url) = &entrada.link
        {
            ctx.open_url(egui::OpenUrl::new_tab(url));
        }
        ui.painter()
            .hline(r.x_range(), r.bottom(), Stroke::new(1_f32, LINHA));
    }

    fn formulario_manual(&mut self, ui: &mut egui::Ui) {
        texto_linha(
            ui,
            "Informe um ID oficial do Registro e, se quiser, um executável local ou substituição de autenticação.",
        );
        let rotulos = [
            "Fonte ACP",
            "ID do agente no Registro",
            "Substituir executável",
            "Método de autenticação",
        ];
        for (rotulo, campo) in rotulos.iter().zip(self.manual_campos.iter_mut()) {
            ui.label(
                egui::RichText::new(*rotulo)
                    .font(fonte(14., false))
                    .color(TEXTO),
            );
            ui.add(
                egui::TextEdit::singleline(campo)
                    .font(fonte(14., false))
                    .desired_width(718.),
            );
        }
        let r = linha(ui, RODAPE_ALTURA);
        // Sem efeito nesta fatia: a busca manual ainda não consulta o Registro.
        botao(
            ui,
            r.right(),
            r.top(),
            RODAPE_ALTURA,
            9.,
            "Buscar no Registro",
            "Buscar no Registro",
            14.,
            false,
        );
    }

    fn passo_identidade(&mut self, ui: &mut egui::Ui) {
        campo(
            ui,
            "Rótulo",
            "Mostrado na lista de Provedores.",
            &mut self.rotulo,
        );
        campo(
            ui,
            "ID da instância",
            "Letras, dígitos, '-' ou '_'.",
            &mut self.instancia,
        );
        campo(
            ui,
            "Cor de destaque",
            "Marcador opcional mostrado no seletor.",
            &mut self.cor,
        );
    }

    /// Rodapé: com Codex marcado, "Entrar no Codex"; com outro, "Próximo". Passo 2: "Voltar" e "Próximo".
    fn rodape(
        &mut self,
        ui: &mut egui::Ui,
        d: Rect,
        fechar: &mut bool,
        pedido: &mut Option<Pedido>,
    ) {
        let topo = d.bottom() - RODAPE_BASE - RODAPE_ALTURA;
        let mut botoes: Vec<(&str, bool, Acao)> = match (self.etapa, &self.selecao) {
            (Etapa::Provedor, Selecao::Provedor("Codex")) => vec![
                ("Cancelar", false, Acao::Cancelar),
                ("Configurar manualmente", false, Acao::Manual),
                ("Entrar no Codex", true, Acao::Entrar),
            ],
            (Etapa::Provedor, _) => vec![
                ("Cancelar", false, Acao::Cancelar),
                ("Próximo", true, Acao::Proximo),
            ],
            (Etapa::Identidade, _) => vec![
                ("Voltar", false, Acao::Voltar),
                ("Próximo", true, Acao::Proximo),
            ],
            (Etapa::Configuracao, _) => vec![("Voltar", false, Acao::Voltar)],
        };
        // Os botões são alinhados à direita, do último para o primeiro.
        let mut cursor = d.right() - MARGEM;
        botoes.reverse();
        for (rotulo, primario, acao) in botoes {
            let largura = medir(ui, rotulo, fonte(14., false)).x + 2. * 9. + 2.;
            let resposta = botao(
                ui,
                cursor,
                topo,
                RODAPE_ALTURA,
                9.,
                rotulo,
                rotulo,
                14.,
                primario,
            );
            cursor -= largura + 8.;
            if !resposta.clicked() {
                continue;
            }
            match acao {
                Acao::Cancelar => *fechar = true,
                Acao::Entrar => *pedido = Some(Pedido::EntrarCodex),
                Acao::Manual => {}
                Acao::Proximo => self.avancar(),
                Acao::Voltar => self.voltar(),
            }
        }
    }

    fn avancar(&mut self) {
        match self.etapa {
            Etapa::Provedor => {
                let nome = match &self.selecao {
                    Selecao::Provedor(nome) => (*nome).to_owned(),
                    Selecao::Registro(id) => id.clone(),
                };
                self.instancia = nome
                    .to_lowercase()
                    .chars()
                    .map(|c| if c.is_alphanumeric() { c } else { '-' })
                    .collect();
                self.rotulo = nome;
                self.etapa = Etapa::Identidade;
            }
            Etapa::Identidade => self.etapa = Etapa::Configuracao,
            Etapa::Configuracao => {}
        }
    }

    fn voltar(&mut self) {
        self.etapa = match self.etapa {
            Etapa::Configuracao => Etapa::Identidade,
            _ => Etapa::Provedor,
        };
    }
}

/// Deslocamento horizontal da coluna `col` (0 ou 1) na grade de cartões.
fn coluna(col: usize) -> f32 {
    f32::from(u8::try_from(col).unwrap_or(0)) * (CARTAO_LARGURA + CARTAO_GAP)
}

/// Linha de largura total do corpo, com `altura` fixa.
fn linha(ui: &mut egui::Ui, altura: f32) -> Rect {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), altura), Sense::hover());
    r
}

fn texto_linha(ui: &mut egui::Ui, texto: &str) {
    ui.label(
        egui::RichText::new(texto)
            .font(fonte(12., false))
            .color(FRACO),
    );
}

/// Divisor com rótulo e uma linha até a direita.
fn divisor(ui: &mut egui::Ui, texto: &str) {
    let r = linha(ui, 20.);
    let p = ui.painter();
    let largura = medir(ui, texto, fonte(12., false)).x;
    p.text(
        Pos2::new(r.left(), r.center().y),
        egui::Align2::LEFT_CENTER,
        texto,
        fonte(12., false),
        FRACO,
    );
    p.hline(
        (r.left() + largura + 12.)..=r.right(),
        r.center().y,
        Stroke::new(1_f32, LINHA),
    );
}

/// Inicial do nome, num círculo: ícone de Agentes sem arte própria.
fn inicial(ui: &egui::Ui, rect: Rect, nome: &str) {
    let p = ui.painter();
    p.circle_filled(rect.center(), rect.width() / 2., BORDA);
    p.text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        nome.chars()
            .next()
            .unwrap_or('?')
            .to_uppercase()
            .to_string(),
        fonte(12., true),
        TEXTO,
    );
}

/// Campo da identidade: rótulo, caixa de texto e a dica abaixo.
fn campo(ui: &mut egui::Ui, rotulo: &str, dica: &str, valor: &mut String) {
    ui.label(
        egui::RichText::new(rotulo)
            .font(fonte(14., false))
            .color(TEXTO),
    );
    ui.add(
        egui::TextEdit::singleline(valor)
            .font(fonte(14., false))
            .desired_width(718.),
    );
    texto_linha(ui, dica);
}
