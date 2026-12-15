//! Primeira tela: configuração inicial de Agentes, no primeiro uso do app.
//!
//! Reproduz a régua de paridade (`docs/paridade/inventario/casca.json`, itens
//! casca.1–12, tema escuro): coluna de 720 px centrada, título em duas cores,
//! lista de Agentes, lista recolhível de outros Agentes e a faixa de início.
use std::sync::{Arc, Mutex};

use eframe::egui;
use egui::{Color32, CornerRadius, FontFamily, FontId, Pos2, Rect, Sense, Stroke, Vec2, vec2};

use super::lucide::Icone;

const FUNDO: Color32 = Color32::from_rgb(0, 0, 0);
const TEXTO: Color32 = Color32::from_rgb(0xf5, 0xf5, 0xf5);
const FRACO: Color32 = Color32::from_rgb(0xa1, 0xa1, 0xa1);
/// `FRACO` com 60% de opacidade sobre o fundo.
const APAGADO: Color32 = Color32::from_rgb(0x60, 0x60, 0x60);
const LINHA: Color32 = Color32::from_rgb(0x14, 0x14, 0x14);
const BOTAO: Color32 = Color32::from_rgb(0x09, 0x09, 0x09);
const BOTAO_HOVER: Color32 = Color32::from_rgb(0x12, 0x12, 0x12);
/// Borda dos botões secundários: lados e base, e a linha de cima mais clara.
const BORDA: Color32 = Color32::from_rgb(0x24, 0x24, 0x24);
const BORDA_TOPO: Color32 = Color32::from_rgb(0x31, 0x31, 0x31);
const PRIMARIA: Color32 = Color32::from_rgb(0x34, 0x6b, 0xf1);
/// Primária a 90% no hover, brilho interno de cima e sombra de baixo do botão primário.
const PRIMARIA_HOVER: Color32 = Color32::from_rgb(0x2f, 0x60, 0xd9);
const BRILHO: Color32 = Color32::from_rgb(0x54, 0x83, 0xf3);
const SOMBRA: Color32 = Color32::from_rgb(0x08, 0x13, 0x2a);
/// Passo concluído: check e segmento da barra de progresso.
const CONCLUIDO: Color32 = Color32::from_rgb(0x00, 0xd4, 0x92);
const SEGMENTO_FEITO: Color32 = Color32::from_rgb(0x00, 0xbc, 0x7d);
/// Opacidade dos botões desabilitados na régua.
const DESABILITADO: f32 = 0.64;
/// Opacidade dos ícones da linha recolhida: pico #999999 sobre o fundo, como a régua.
const ICONE_RECOLHIDO: f32 = 0.57;

const LARGURA: f32 = 720.;
const MARGEM: f32 = 24.;
const TOPO: f32 = 80.;
/// Distância da coluna até a lista de Agentes.
const LISTA: f32 = 136.;
const LINHA_AGENTE: f32 = 47.5;
const LINHA_EXTRA: f32 = 36.;
/// Distância do topo da linha do Agente até a lista de passos do cartão em andamento.
const PASSOS: f32 = 47.5;
/// Altura da lista de passos (dois passos) e o espaço até o próximo Agente.
const LISTA_PASSOS: f32 = 130.;
const DEPOIS_PASSOS: f32 = 12.;

const TITULO: &str = "Configure os Agentes.";
const SUBTITULO: &str = " Instale, entre, cole código.";
const PASTAS_LIBERATION: [&str; 3] = [
    "/usr/share/fonts/liberation",
    "/usr/share/fonts/truetype/liberation",
    "/usr/share/fonts/truetype/liberation2",
];
const SANS: &str = "agi-sans";
const SANS_NEGRITO: &str = "agi-sans-negrito";

/// O que o usuário pediu nesta tela.
pub(super) enum Acao {
    IniciarSemAgente,
}

#[derive(Debug, Default)]
pub(super) struct PrimeiraTela {
    expandido: bool,
    /// Agente cujo cartão está em andamento ("Passo 2 de 2").
    configurando: Option<usize>,
    /// Versão de cada Agente principal, lida do executável instalado.
    versoes: Arc<Mutex<[Option<String>; 3]>>,
    versoes_lidas: bool,
    /// "Configurar todos": os outros Agentes esperam a vez ("Instalado · a seguir").
    fila: bool,
}

struct Agente {
    nome: &'static str,
    icone: egui::ImageSource<'static>,
    executavel: &'static str,
    /// Site onde o usuário entra na conta do Agente.
    login: &'static str,
}

fn principais() -> [Agente; 3] {
    [
        Agente {
            nome: "Claude",
            icone: egui::include_image!("../../assets/agentes/claude.svg"),
            executavel: "claude",
            login: "claude.com",
        },
        Agente {
            nome: "Codex",
            icone: egui::include_image!("../../assets/agentes/codex.svg"),
            executavel: "codex",
            login: "auth.openai.com",
        },
        Agente {
            nome: "Antigravity",
            icone: egui::include_image!("../../assets/agentes/antigravity.png"),
            executavel: "agy",
            login: "accounts.google.com",
        },
    ]
}

/// Outros Agentes, na ordem da grade: ícone colorido e ícone da faixa recolhida.
fn outros() -> [(
    &'static str,
    egui::ImageSource<'static>,
    egui::ImageSource<'static>,
); 6] {
    [
        (
            "fx",
            egui::include_image!("../../assets/agentes/fx.svg"),
            egui::include_image!("../../assets/agentes/cinza/fx.svg"),
        ),
        (
            "Grok Build",
            egui::include_image!("../../assets/agentes/grok.svg"),
            egui::include_image!("../../assets/agentes/cinza/grok.svg"),
        ),
        (
            "Kiro",
            egui::include_image!("../../assets/agentes/kiro.svg"),
            egui::include_image!("../../assets/agentes/cinza/kiro.svg"),
        ),
        (
            "Muse Code",
            egui::include_image!("../../assets/agentes/muse.svg"),
            egui::include_image!("../../assets/agentes/cinza/muse.svg"),
        ),
        (
            "OpenCode",
            egui::include_image!("../../assets/agentes/opencode.svg"),
            egui::include_image!("../../assets/agentes/cinza/opencode.svg"),
        ),
        (
            "Pi",
            egui::include_image!("../../assets/agentes/pi.svg"),
            egui::include_image!("../../assets/agentes/cinza/pi.svg"),
        ),
    ]
}

/// Registra a fonte sem serifa da régua. Devolve `true` quando ela já está em uso.
fn fontes(ctx: &egui::Context) -> bool {
    let pronta = ctx.fonts(|f| {
        f.definitions()
            .families
            .contains_key(&FontFamily::Name(SANS_NEGRITO.into()))
    });
    if !pronta {
        for (nome, arquivo) in [
            (SANS, "LiberationSans-Regular.ttf"),
            (SANS_NEGRITO, "LiberationSans-Bold.ttf"),
        ] {
            // Arch e Debian/Ubuntu instalam a Liberation Sans em pastas diferentes.
            let dados = PASTAS_LIBERATION
                .iter()
                .find_map(|pasta| std::fs::read(format!("{pasta}/{arquivo}")).ok())
                .or_else(|| {
                    egui::FontDefinitions::default()
                        .font_data
                        .get("Ubuntu-Light")
                        .map(|f| f.font.to_vec())
                })
                .unwrap_or_default();
            ctx.add_font(egui::epaint::text::FontInsert::new(
                nome,
                egui::FontData::from_owned(dados),
                vec![egui::epaint::text::InsertFontFamily {
                    family: FontFamily::Name(nome.into()),
                    priority: egui::epaint::text::FontPriority::Highest,
                }],
            ));
        }
        ctx.request_repaint();
    }
    pronta
}

fn fonte(tamanho: f32, negrito: bool) -> FontId {
    FontId::new(
        tamanho,
        FontFamily::Name(if negrito { SANS_NEGRITO } else { SANS }.into()),
    )
}

fn medir(ui: &egui::Ui, texto: &str, fonte: FontId) -> Vec2 {
    ui.fonts_mut(|f| f.layout_no_wrap(texto.to_owned(), fonte, TEXTO).size())
}

/// Caixa de linha da régua para cada tamanho de fonte (`line-height` do CSS).
fn caixa(tamanho: f32) -> f32 {
    if tamanho <= 12. {
        19.5
    } else {
        tamanho * 10. / 7.
    }
}

/// Texto com nó de acessibilidade, com a caixa de linha da régua centrada em `centro_y`.
fn texto(ui: &mut egui::Ui, x: f32, centro_y: f32, conteudo: &str, fonte: FontId, cor: Color32) {
    let altura = caixa(fonte.size);
    texto_linha(ui, x, centro_y, conteudo, fonte, cor, altura);
}

/// Texto alinhado à esquerda numa caixa fixa, com nó de acessibilidade do tamanho da caixa.
fn texto_caixa(ui: &mut egui::Ui, rect: Rect, conteudo: &str, fonte: FontId, cor: Color32) {
    let resposta = ui.interact(rect, ui.id().with(("texto", conteudo)), Sense::hover());
    resposta.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Label, true, conteudo));
    ui.painter().text(
        rect.left_center(),
        egui::Align2::LEFT_CENTER,
        conteudo,
        fonte,
        cor,
    );
}

/// Texto com a caixa de linha `altura`, centrado verticalmente em `centro_y`.
fn texto_linha(
    ui: &mut egui::Ui,
    x: f32,
    centro_y: f32,
    conteudo: &str,
    fonte: FontId,
    cor: Color32,
    altura: f32,
) -> egui::Response {
    let largura = medir(ui, conteudo, fonte.clone()).x;
    ui.put(
        Rect::from_center_size(Pos2::new(x + largura / 2., centro_y), vec2(largura, altura)),
        egui::Label::new(egui::RichText::new(conteudo).font(fonte).color(cor)).selectable(false),
    )
}

/// Botão da régua: altura fixa, padding horizontal e raio de 8 px, alinhado à direita em `direita`.
/// Desenhado à mão para ter hover, borda de duas cores, brilho e sombra do primário e o anel
/// de foco da régua; num `Ui` desabilitado, o pintor o deixa a 64% de opacidade e sem interação.
#[expect(clippy::too_many_arguments, reason = "Cada medida vem da régua.")]
fn botao(
    ui: &mut egui::Ui,
    direita: f32,
    topo: f32,
    altura: f32,
    padding: f32,
    rotulo: &str,
    nome: &str,
    tamanho: f32,
    primario: bool,
) -> egui::Response {
    let largura = medir(ui, rotulo, fonte(tamanho, false)).x + 2. * padding + 2.;
    let rect = Rect::from_min_size(Pos2::new(direita - largura, topo), vec2(largura, altura));
    let ativo = ui.is_enabled();
    let resposta = ui
        .interact(rect, ui.id().with(("botao", nome)), Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    resposta.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, ativo, nome));
    // Num `Ui` desabilitado o próprio pintor esmaece tudo a `disabled_alpha` (64%).
    let cor = |c: Color32| c;
    let pintor = ui.painter();
    let raio = CornerRadius::same(8);
    let cima = (rect.left() + 8.)..=(rect.right() - 8.);
    if primario {
        let fundo = if resposta.hovered() {
            PRIMARIA_HOVER
        } else {
            PRIMARIA
        };
        pintor.hline(
            cima.clone(),
            rect.bottom() + 0.5,
            Stroke::new(1_f32, cor(SOMBRA)),
        );
        pintor.rect_filled(rect, raio, cor(fundo));
        pintor.hline(cima, rect.top() + 1.5, Stroke::new(1_f32, cor(BRILHO)));
    } else {
        let fundo = if resposta.hovered() {
            BOTAO_HOVER
        } else {
            BOTAO
        };
        pintor.rect_filled(rect, raio, cor(fundo));
        pintor.rect_stroke(
            rect,
            raio,
            Stroke::new(1_f32, cor(BORDA)),
            egui::StrokeKind::Inside,
        );
        pintor.hline(cima, rect.top() + 0.5, Stroke::new(1_f32, cor(BORDA_TOPO)));
    }
    pintor.text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        rotulo,
        fonte(tamanho, false),
        cor(if primario { Color32::WHITE } else { TEXTO }),
    );
    if resposta.has_focus() {
        anel(ui, rect, 8.);
    }
    resposta
}

/// Anel de foco da régua: 1 px na cor do fundo e 2 px na cor primária, dentro da borda.
fn anel(ui: &egui::Ui, rect: Rect, raio: f32) {
    let pintor = ui.painter();
    pintor.rect_stroke(
        rect.shrink(1.),
        CornerRadius::from(raio - 1.),
        Stroke::new(1_f32, FUNDO),
        egui::StrokeKind::Inside,
    );
    pintor.rect_stroke(
        rect.shrink(2.),
        CornerRadius::from(raio - 2.),
        Stroke::new(2_f32, PRIMARIA),
        egui::StrokeKind::Inside,
    );
}

fn imagem(ui: &egui::Ui, fonte: egui::ImageSource<'static>, rect: Rect, tint: Color32) {
    egui::Image::new(fonte)
        .fit_to_exact_size(rect.size())
        .tint(tint)
        .paint_at(ui, rect);
}

impl PrimeiraTela {
    pub(super) fn desenhar(&mut self, ctx: &egui::Context) -> Option<Acao> {
        let mut acao = None;
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(FUNDO))
            .show(ctx, |ui| {
                if !fontes(ctx) {
                    return;
                }
                if !self.versoes_lidas {
                    self.versoes_lidas = true;
                    for (i, agente) in principais().into_iter().enumerate() {
                        ler_versao(ctx, &self.versoes, i, agente.executavel);
                    }
                }
                let estilo = ui.style_mut();
                for w in [
                    &mut estilo.visuals.widgets.inactive,
                    &mut estilo.visuals.widgets.hovered,
                    &mut estilo.visuals.widgets.active,
                ] {
                    w.expansion = 0.;
                }
                estilo.visuals.selection.stroke = Stroke::NONE;
                estilo.visuals.disabled_alpha = DESABILITADO;
                acao = self.conteudo(ui);
                ui.ctx().accesskit_node_builder(ui.id(), |n| {
                    n.set_role(egui::accesskit::Role::Main);
                    n.set_label("Boas-vindas");
                });
            });
        acao
    }

    fn conteudo(&mut self, ui: &mut egui::Ui) -> Option<Acao> {
        let janela = ui.max_rect();
        let largura = LARGURA.min(janela.width() - 2. * MARGEM);
        let x = janela.left() + ((janela.width() - largura) / 2.).max(MARGEM);
        let direita = x + largura;
        let topo = janela.top() + TOPO;

        let (topo, todos) = cabecalho(ui, x, direita, topo, !self.fila);
        if todos {
            self.fila = true;
            self.configurando = Some(0);
        }
        let inicio = topo + 89.;
        let fim_agentes = self.agentes(ui, x, direita, inicio);
        let lista = x + LISTA;
        let mais = Rect::from_min_size(Pos2::new(lista, fim_agentes), vec2(direita - lista, 40.));
        self.adicionar_mais(ui, mais);
        let mut fim = mais.bottom();
        if self.expandido {
            fim = grade(ui, lista, direita, fim);
        }

        faixa(ui, x, direita, fim)
    }

    fn adicionar_mais(&mut self, ui: &mut egui::Ui, rect: Rect) {
        let id = ui.id().with("adicionar_mais_agentes");
        let resposta = ui
            .interact(rect, id, Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        resposta.widget_info(|| {
            egui::WidgetInfo::labeled(egui::WidgetType::Button, true, "Adicionar mais Agentes")
        });
        let expandido = self.expandido;
        ui.ctx()
            .accesskit_node_builder(id, |n| n.set_expanded(expandido));
        if resposta.clicked() {
            self.expandido = !self.expandido;
        }
        let cor = if resposta.hovered() { TEXTO } else { FRACO };
        imagem(
            ui,
            Icone::Mais.fonte_publica(),
            Rect::from_min_size(
                Pos2::new(rect.left() + 2., rect.top() + 12.),
                Vec2::splat(16.),
            ),
            FRACO,
        );
        let rotulo = "Adicionar mais Agentes";
        let largura = medir(ui, rotulo, fonte(14., false)).x;
        ui.painter().text(
            Pos2::new(rect.left() + 32., rect.center().y),
            egui::Align2::LEFT_CENTER,
            rotulo,
            fonte(14., false),
            cor,
        );
        if !self.expandido {
            for (i, (_, _, cinza)) in outros().into_iter().enumerate() {
                #[expect(clippy::cast_precision_loss, reason = "Seis ícones.")]
                let deslocamento = i as f32 * 22.;
                imagem(
                    ui,
                    cinza,
                    Rect::from_min_size(
                        Pos2::new(rect.left() + 44. + largura + deslocamento, rect.top() + 13.),
                        Vec2::splat(14.),
                    ),
                    Color32::WHITE.gamma_multiply(ICONE_RECOLHIDO),
                );
            }
            imagem(
                ui,
                egui::include_image!("../../assets/agentes/cinza/acp.svg"),
                Rect::from_min_size(
                    Pos2::new(rect.left() + 44. + largura + 132., rect.top() + 13.),
                    Vec2::splat(14.),
                ),
                Color32::WHITE.gamma_multiply(ICONE_RECOLHIDO),
            );
        }
        let seta = if self.expandido {
            Icone::SetaCima
        } else {
            Icone::SetaBaixo
        };
        imagem(
            ui,
            seta.fonte_publica(),
            Rect::from_min_size(
                Pos2::new(rect.right() - 16., rect.top() + 12.),
                Vec2::splat(16.),
            ),
            FRACO,
        );
        if resposta.has_focus() {
            ui.painter().rect_stroke(
                rect,
                CornerRadius::same(6),
                Stroke::new(2_f32, PRIMARIA),
                egui::StrokeKind::Inside,
            );
        }
    }

    /// Rótulo "Agentes" e as três linhas de Agentes principais, com a linha de cima da seção.
    /// Devolve o topo de "Adicionar mais Agentes".
    fn agentes(&mut self, ui: &mut egui::Ui, x: f32, direita: f32, inicio: f32) -> f32 {
        ui.painter()
            .hline(x..=direita, inicio - 16.5, Stroke::new(1_f32, LINHA));
        let titulo = texto_linha(
            ui,
            x,
            inicio + 20.,
            "Agentes",
            fonte(14., false),
            FRACO,
            40.,
        );
        ui.ctx().accesskit_node_builder(titulo.id, |n| {
            n.set_role(egui::accesskit::Role::Heading);
            n.set_level(2);
            n.set_label("Agentes");
        });
        let lista = x + LISTA;
        let mut linha = inicio;
        for (i, agente) in principais().into_iter().enumerate() {
            let em_andamento = self.configurando == Some(i);
            imagem(
                ui,
                agente.icone.clone(),
                Rect::from_min_size(Pos2::new(lista + 1., linha + 14.75), Vec2::splat(18.)),
                Color32::WHITE,
            );
            // Como o flex da régua, o nome ocupa a linha até 12 px antes do botão.
            let na_fila = !em_andamento && self.fila && self.configurando.is_some();
            let botao_largura = match (em_andamento, na_fila) {
                (true, _) => medir(ui, "Cancelar", fonte(12., false)).x + 16. + 12.,
                (false, true) => 0.,
                (false, false) => medir(ui, "Configurar", fonte(12., false)).x + 16. + 12.,
            };
            texto_caixa(
                ui,
                Rect::from_min_max(
                    Pos2::new(lista + 32., linha + 4.),
                    Pos2::new(direita - botao_largura, linha + 24.),
                ),
                agente.nome,
                fonte(14., false),
                TEXTO,
            );
            if na_fila {
                texto(
                    ui,
                    lista + 32.,
                    linha + 33.75,
                    "Instalado · a seguir",
                    fonte(12., false),
                    FRACO,
                );
                linha += LINHA_AGENTE;
                continue;
            }
            if em_andamento {
                linha = self.em_andamento(ui, lista, direita, linha, i, &agente);
                continue;
            }
            texto(
                ui,
                lista + 32.,
                linha + 33.75,
                "Não configurado",
                fonte(12., false),
                FRACO,
            );
            let nome = format!("Configurar {}", agente.nome);
            let configurar = botao(
                ui,
                direita,
                linha + 12.25,
                24.,
                7.,
                "Configurar",
                &nome,
                12.,
                i == 0 && self.configurando.is_none(),
            );
            if configurar.clicked() {
                self.configurando = Some(i);
            }
            linha += LINHA_AGENTE;
        }
        linha
    }

    /// Cartão em andamento: progresso, "Cancelar" e a lista de passos. Devolve a próxima linha.
    fn em_andamento(
        &mut self,
        ui: &mut egui::Ui,
        lista: f32,
        direita: f32,
        linha: f32,
        i: usize,
        agente: &Agente,
    ) -> f32 {
        progresso(ui, lista + 32., linha + 33.75);
        let nome = format!("Cancelar configuração: {}", agente.nome);
        let cancelar = botao(
            ui,
            direita,
            linha + 12.25,
            24.,
            7.,
            "Cancelar",
            &nome,
            12.,
            false,
        );
        if cancelar.clicked() {
            self.configurando = None;
            self.fila = false;
        }
        let versao = self.versoes.lock().map_or(None, |v| v[i].clone());
        passos(
            ui,
            lista + 32.,
            direita,
            linha + PASSOS,
            agente,
            versao.as_deref(),
        );
        linha + LINHA_AGENTE + LISTA_PASSOS + DEPOIS_PASSOS
    }
}

/// Título em duas cores e "Configurar todos". Devolve o topo deslocado pelas linhas extras e
/// se "Configurar todos" foi clicado.
fn cabecalho(ui: &mut egui::Ui, x: f32, direita: f32, topo: f32, todos_ativo: bool) -> (f32, bool) {
    // Título em duas cores e "Configurar todos". O título quebra em linhas de 32 px
    // quando não cabe ao lado do botão, como o flex da régua.
    let todos = ui
        .add_enabled_ui(todos_ativo, |ui| {
            botao(
                ui,
                direita,
                topo + 2.,
                28.,
                9.,
                "Configurar todos",
                "Configurar todos",
                14.,
                false,
            )
        })
        .inner;
    let mut job = egui::text::LayoutJob::default();
    let formato = |cor| egui::TextFormat {
        line_height: Some(32.),
        // Tracking apertado do título da régua (-0,025em).
        extra_letter_spacing: -0.6,
        ..egui::TextFormat::simple(fonte(24., true), cor)
    };
    job.append(TITULO, 0., formato(TEXTO));
    job.append(SUBTITULO, 0., formato(FRACO));
    job.wrap.max_width = todos.rect.left() - 16. - x;
    let galley = ui.fonts_mut(|f| f.layout_job(job.clone()));
    let altura = galley.size().y.max(32.);
    let titulo = ui.put(
        Rect::from_min_size(Pos2::new(x, topo), vec2(galley.size().x, altura)),
        egui::Label::new(job).selectable(false).wrap(),
    );
    ui.ctx().accesskit_node_builder(titulo.id, |n| {
        n.set_role(egui::accesskit::Role::Heading);
        n.set_level(1);
        n.set_label(format!("{TITULO}{SUBTITULO}"));
    });
    (topo + altura - 32., todos.clicked())
}

/// Linha de baixo da seção e a faixa com "Iniciar sem Agente" e "Iniciar".
fn faixa(ui: &mut egui::Ui, x: f32, direita: f32, fim: f32) -> Option<Acao> {
    // Faixa de início.
    let linha_fim = fim + 16.5;
    ui.painter()
        .hline(x..=direita, linha_fim, Stroke::new(1_f32, LINHA));
    let faixa = linha_fim + 24.;
    texto(
        ui,
        x,
        faixa + 16.,
        "Projetos · depois do primeiro Agente pronto",
        fonte(14., false),
        APAGADO,
    );
    // Desabilitado: o botão inteiro a 64% de opacidade, texto incluído.
    let iniciar = ui
        .add_enabled_ui(false, |ui| {
            botao(
                ui, direita, faixa, 32., 11., "Iniciar", "Iniciar", 14., true,
            )
        })
        .inner
        .rect;
    let sem = "Iniciar sem Agente";
    let tamanho = medir(ui, sem, fonte(16., false));
    let sem_rect = Rect::from_min_size(
        Pos2::new(iniciar.left() - 12. - tamanho.x, faixa + 4.),
        vec2(tamanho.x, 24.),
    );
    let resposta = ui
        .put(
            sem_rect,
            egui::Button::new(
                egui::RichText::new(sem)
                    .font(fonte(16., false))
                    .color(FRACO),
            )
            .frame(false),
        )
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    if resposta.has_focus() {
        ui.painter().rect_stroke(
            sem_rect,
            CornerRadius::ZERO,
            Stroke::new(2_f32, PRIMARIA),
            egui::StrokeKind::Outside,
        );
    }
    resposta.clicked().then_some(Acao::IniciarSemAgente)
}

/// Grade de outros Agentes em duas colunas e a linha do Registro ACP. Devolve a base.
fn grade(ui: &mut egui::Ui, lista: f32, direita: f32, topo: f32) -> f32 {
    let coluna = (direita - lista - 32.) / 2.;
    for (i, (nome, icone, _)) in outros().into_iter().enumerate() {
        #[expect(clippy::cast_precision_loss, reason = "Seis Agentes.")]
        let (linha, col) = ((i / 2) as f32, (i % 2) as f32);
        let esquerda = lista + col * (coluna + 32.);
        let y = topo + linha * LINHA_EXTRA;
        imagem(
            ui,
            icone,
            Rect::from_min_size(Pos2::new(esquerda + 2., y + 10.5), Vec2::splat(16.)),
            Color32::WHITE,
        );
        texto(ui, esquerda + 32., y + 18., nome, fonte(14., false), TEXTO);
        botao(
            ui,
            esquerda + coluna,
            y + 6.5,
            24.,
            7.,
            "Ativar",
            &format!("Ativar: {nome}"),
            12.,
            false,
        );
    }
    let y = topo + 3. * LINHA_EXTRA;
    imagem(
        ui,
        egui::include_image!("../../assets/agentes/acp.svg"),
        Rect::from_min_size(Pos2::new(lista + 2., y + 10.5), Vec2::splat(16.)),
        Color32::WHITE,
    );
    texto(
        ui,
        lista + 32.,
        y + 18.,
        "Mais Agentes no Registro ACP",
        fonte(14., false),
        FRACO,
    );
    botao(
        ui,
        direita,
        y + 6.,
        24.,
        7.,
        "Explorar",
        "Explorar",
        12.,
        false,
    );
    y + LINHA_EXTRA
}

/// "Passo 2 de 2" e a barra de progresso de dois segmentos, centrados em `centro_y`.
fn progresso(ui: &mut egui::Ui, x: f32, centro_y: f32) {
    let rotulo = "Passo 2 de 2";
    let largura = texto_linha(ui, x, centro_y, rotulo, fonte(12., false), FRACO, 19.5)
        .rect
        .width();
    let inicio = x + largura + 12.;
    for (i, cor) in [SEGMENTO_FEITO, TEXTO].into_iter().enumerate() {
        #[expect(clippy::cast_precision_loss, reason = "Dois segmentos.")]
        let esquerda = inicio + i as f32 * 18.;
        ui.painter().rect_filled(
            Rect::from_min_size(Pos2::new(esquerda, centro_y - 1.), vec2(16., 2.)),
            CornerRadius::same(1),
            cor,
        );
    }
}

/// Lista numerada do cartão em andamento: instalado e entrar na conta.
fn passos(
    ui: &mut egui::Ui,
    lista: f32,
    direita: f32,
    topo: f32,
    agente: &Agente,
    versao: Option<&str>,
) {
    let texto_x = lista + 32.;
    imagem(
        ui,
        Icone::Check.fonte_publica(),
        Rect::from_min_size(Pos2::new(lista + 3., topo + 7.), Vec2::splat(14.)),
        CONCLUIDO,
    );
    let instalado = versao.map_or_else(|| "Instalado".to_owned(), |v| format!("Instalado · {v}"));
    texto(
        ui,
        texto_x,
        topo + 14.,
        &instalado,
        fonte(14., false),
        TEXTO,
    );

    let passo = topo + 36.;
    let selo = Rect::from_min_size(Pos2::new(lista, passo), Vec2::splat(20.));
    ui.painter().circle_filled(selo.center(), 10., TEXTO);
    ui.painter().text(
        selo.center(),
        egui::Align2::CENTER_CENTER,
        "2",
        fonte(12., true),
        FUNDO,
    );
    texto_linha(
        ui,
        texto_x,
        passo + 10.,
        &format!("Entrar em {}", agente.login),
        fonte(14., false),
        TEXTO,
        20.,
    );
    let explicacao = format!(
        "Isto abre {} numa nova aba. Entre com sua conta e volte aqui.",
        agente.login
    );
    let largura = direita - texto_x;
    let job = egui::text::LayoutJob {
        wrap: egui::text::TextWrapping {
            max_width: largura,
            ..Default::default()
        },
        ..egui::text::LayoutJob::single_section(
            explicacao,
            egui::TextFormat {
                line_height: Some(20.),
                ..egui::TextFormat::simple(fonte(14., false), FRACO)
            },
        )
    };
    // O retângulo tem o tamanho do texto: maior, o `put` centralizaria o rótulo.
    let tamanho = ui.fonts_mut(|f| f.layout_job(job.clone())).size();
    ui.put(
        Rect::from_min_size(Pos2::new(texto_x, passo + 22.), tamanho),
        egui::Label::new(job).selectable(false).wrap(),
    );

    let acoes = passo + 70.;
    let abrir_rotulo = format!("Abrir {}", agente.login);
    let abrir_largura = medir(ui, &abrir_rotulo, fonte(12., false)).x + 16.;
    let abrir = botao(
        ui,
        texto_x + abrir_largura,
        acoes,
        24.,
        7.,
        &abrir_rotulo,
        &abrir_rotulo,
        12.,
        true,
    );
    let outras = "Outras formas de entrar";
    let tamanho = medir(ui, outras, fonte(14., false));
    // Link sem moldura: a caixa é a linha de 20 px do texto.
    let rect = Rect::from_min_size(
        Pos2::new(abrir.rect.right() + 12., acoes + 2.),
        vec2(tamanho.x, 20.),
    );
    let resposta = ui
        .interact(rect, ui.id().with("outras_formas"), Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    resposta.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, outras));
    ui.painter().text(
        rect.left_center(),
        egui::Align2::LEFT_CENTER,
        outras,
        fonte(14., false),
        FRACO,
    );
    if resposta.has_focus() {
        anel(ui, rect.expand(2.), 4.);
    }
}

/// Lê a versão do Agente instalado sem travar a tela (`<executável> --version`).
fn ler_versao(
    ctx: &egui::Context,
    versoes: &Arc<Mutex<[Option<String>; 3]>>,
    i: usize,
    executavel: &'static str,
) {
    let (ctx, versoes) = (ctx.clone(), Arc::clone(versoes));
    std::thread::spawn(move || {
        let versao = std::process::Command::new(executavel)
            .arg("--version")
            .output()
            .ok()
            .filter(|saida| saida.status.success())
            .and_then(|saida| {
                String::from_utf8_lossy(&saida.stdout)
                    .split_whitespace()
                    .next()
                    .map(str::to_owned)
            });
        if let Ok(mut v) = versoes.lock() {
            v[i] = versao;
        }
        ctx.request_repaint();
    });
}
