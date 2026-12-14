//! Primeira tela: configuração inicial de Agentes, no primeiro uso do app.
//!
//! Reproduz a régua de paridade (`docs/paridade/inventario/casca.json`, itens
//! casca.1–12, tema escuro): coluna de 720 px centrada, título em duas cores,
//! lista de Agentes, lista recolhível de outros Agentes e a faixa de início.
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
const BORDA: Color32 = Color32::from_rgb(0x1c, 0x1c, 0x1c);
const PRIMARIA: Color32 = Color32::from_rgb(0x34, 0x6b, 0xf1);
/// Opacidade dos botões desabilitados na régua.
const DESABILITADO: f32 = 0.64;

const LARGURA: f32 = 720.;
const MARGEM: f32 = 24.;
const TOPO: f32 = 80.;
/// Distância da coluna até a lista de Agentes.
const LISTA: f32 = 136.;
const LINHA_AGENTE: f32 = 47.5;
const LINHA_EXTRA: f32 = 36.;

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
}

struct Agente {
    nome: &'static str,
    icone: egui::ImageSource<'static>,
}

fn principais() -> [Agente; 3] {
    [
        Agente {
            nome: "Claude",
            icone: egui::include_image!("../../assets/agentes/claude.svg"),
        },
        Agente {
            nome: "Codex",
            icone: egui::include_image!("../../assets/agentes/codex.svg"),
        },
        Agente {
            nome: "Antigravity",
            icone: egui::include_image!("../../assets/agentes/antigravity.png"),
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

/// Texto com nó de acessibilidade, com a caixa de linha centrada em `centro_y`.
fn texto(ui: &mut egui::Ui, x: f32, centro_y: f32, conteudo: &str, fonte: FontId, cor: Color32) {
    let tamanho = medir(ui, conteudo, fonte.clone());
    let rect = Rect::from_min_size(Pos2::new(x, centro_y - tamanho.y / 2.), tamanho);
    ui.put(
        rect,
        egui::Label::new(egui::RichText::new(conteudo).font(fonte).color(cor)).selectable(false),
    );
}

/// Botão da régua: altura fixa, padding horizontal e raio de 8 px, alinhado à direita em `direita`.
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
    let (fundo, cor) = if primario {
        (PRIMARIA, Color32::WHITE)
    } else {
        (BOTAO, TEXTO)
    };
    let resposta = ui.put(
        rect,
        egui::Button::new(
            egui::RichText::new(rotulo)
                .font(fonte(tamanho, false))
                .color(cor),
        )
        .fill(fundo)
        .stroke(Stroke::new(1_f32, if primario { PRIMARIA } else { BORDA }))
        .corner_radius(8),
    );
    super::visual::rotulo(&resposta, nome);
    if resposta.has_focus() {
        anel(ui, rect, 3., 8.);
    }
    resposta
}

/// Anel de foco interno na cor primária.
fn anel(ui: &egui::Ui, rect: Rect, espessura: f32, raio: f32) {
    ui.painter().rect_stroke(
        rect.shrink(espessura / 2.),
        CornerRadius::from(raio),
        Stroke::new(espessura, PRIMARIA.gamma_multiply(0.5)),
        egui::StrokeKind::Middle,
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
            });
        acao
    }

    fn conteudo(&mut self, ui: &mut egui::Ui) -> Option<Acao> {
        let janela = ui.max_rect();
        let largura = LARGURA.min(janela.width() - 2. * MARGEM);
        let x = janela.left() + ((janela.width() - largura) / 2.).max(MARGEM);
        let direita = x + largura;
        let topo = janela.top() + TOPO;

        let topo = cabecalho(ui, x, direita, topo);
        let inicio = topo + 89.;
        agentes(ui, x, direita, inicio);
        let lista = x + LISTA;
        let mais = Rect::from_min_size(
            Pos2::new(lista, inicio + 3. * LINHA_AGENTE),
            vec2(direita - lista, 40.),
        );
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
                    Color32::WHITE.gamma_multiply(0.6),
                );
            }
            imagem(
                ui,
                egui::include_image!("../../assets/agentes/cinza/acp.svg"),
                Rect::from_min_size(
                    Pos2::new(rect.left() + 44. + largura + 132., rect.top() + 13.),
                    Vec2::splat(14.),
                ),
                Color32::WHITE.gamma_multiply(0.6),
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
            anel(ui, rect, 2., 6.);
        }
    }
}

/// Título em duas cores e "Configurar todos". Devolve o topo deslocado pelas linhas extras.
fn cabecalho(ui: &mut egui::Ui, x: f32, direita: f32, topo: f32) -> f32 {
    // Título em duas cores e "Configurar todos". O título quebra em linhas de 32 px
    // quando não cabe ao lado do botão, como o flex da régua.
    let todos = botao(
        ui,
        direita,
        topo + 2.,
        28.,
        9.,
        "Configurar todos",
        "Configurar todos",
        14.,
        false,
    );
    let mut job = egui::text::LayoutJob::default();
    let formato = |cor| egui::TextFormat {
        line_height: Some(32.),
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
    topo + altura - 32.
}

/// Rótulo "Agentes" e as três linhas de Agentes principais, com a linha de cima da seção.
fn agentes(ui: &mut egui::Ui, x: f32, direita: f32, inicio: f32) {
    // Seção de Agentes, entre duas linhas.
    ui.painter()
        .hline(x..=direita, inicio - 16.5, Stroke::new(1_f32, LINHA));
    texto(ui, x, inicio + 20., "Agentes", fonte(14., false), FRACO);
    let lista = x + LISTA;
    for (i, agente) in principais().into_iter().enumerate() {
        #[expect(clippy::cast_precision_loss, reason = "Três linhas.")]
        let linha = inicio + i as f32 * LINHA_AGENTE;
        imagem(
            ui,
            agente.icone,
            Rect::from_min_size(Pos2::new(lista + 1., linha + 14.75), Vec2::splat(18.)),
            Color32::WHITE,
        );
        texto(
            ui,
            lista + 32.,
            linha + 14.,
            agente.nome,
            fonte(14., false),
            TEXTO,
        );
        texto(
            ui,
            lista + 32.,
            linha + 33.75,
            "Não configurado",
            fonte(12., false),
            FRACO,
        );
        let nome = format!("Configurar {}", agente.nome);
        botao(
            ui,
            direita,
            linha + 12.25,
            24.,
            7.,
            "Configurar",
            &nome,
            12.,
            i == 0,
        );
    }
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
    let iniciar_largura = medir(ui, "Iniciar", fonte(14., false)).x + 24.;
    let iniciar = Rect::from_min_size(
        Pos2::new(direita - iniciar_largura, faixa),
        vec2(iniciar_largura, 32.),
    );
    ui.add_enabled_ui(false, |ui| {
        ui.put(
            iniciar,
            egui::Button::new(
                egui::RichText::new("Iniciar")
                    .font(fonte(14., false))
                    .color(Color32::WHITE),
            )
            .fill(PRIMARIA)
            .stroke(Stroke::new(1_f32, PRIMARIA))
            .corner_radius(8),
        );
    });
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
