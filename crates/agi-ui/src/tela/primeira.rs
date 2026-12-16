//! Primeira tela: configuração inicial de Agentes, no primeiro uso do app.
//!
//! Reproduz a régua de paridade (`docs/paridade/inventario/casca.json`, itens
//! casca.1–12, tema escuro): coluna de 720 px centrada, título em duas cores,
//! lista de Agentes, lista recolhível de outros Agentes e a faixa de início.
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use eframe::egui;
use egui::{Color32, CornerRadius, FontFamily, FontId, Pos2, Rect, Sense, Stroke, Vec2, vec2};

use super::agentes;
use super::login_agente::{self, EstadoInstalacao, Fase, Login};
use super::lucide::Icone;

mod achados;
mod explorar;
pub use explorar::InstaladorFalso;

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
/// Segmento da barra de um passo que ainda não começou (branco a 8%).
const SEGMENTO_FUTURO: Color32 = Color32::from_gray(20);
/// Passo que ainda não começou: a régua o desenha a 45% de opacidade (título, número e borda
/// do selo já compostos sobre o fundo preto).
const PASSO_APAGADO: Color32 = Color32::from_gray(111);
const NUMERO_APAGADO: Color32 = Color32::from_gray(72);
const SELO_APAGADO: Color32 = Color32::from_gray(9);
/// Campo do código: fundo branco a 3,5% e borda branca a 11% sobre o preto.
const CAMPO_FUNDO: Color32 = Color32::from_gray(9);
const CAMPO_BORDA: Color32 = Color32::from_gray(28);
/// Largura do formulário do código (campo + "Concluir").
const FORMULARIO_CODIGO: f32 = 448.;
/// Mensagem de erro do passo de login.
const ERRO: Color32 = Color32::from_rgb(0xfb, 0x41, 0x4a);
/// Opacidade dos botões desabilitados na régua.
/// Erro quando o navegador não abre a página de login (`casca.17`).
const FALHA_AO_ABRIR: &str =
    "Não foi possível abrir a página de login. Copie o link e abra no seu navegador.";
const DESABILITADO: f32 = 0.64;
/// Instalador oficial do Antigravity, como a régua mostra em "Mostrar comando".
const INSTALADOR_ANTIGRAVITY: &str = "curl -fsSL https://antigravity.google/cli/install.sh | bash";
/// Pedido de foco para "Iniciar sem Agente" no próximo quadro (depois de "Fechar").
const FOCAR_SEM_AGENTE: &str = "primeira_focar_sem_agente";
/// Pedido de foco em "Configurar todos" para o quadro seguinte (cartão que virou "Pronto").
const FOCAR_TODOS: &str = "primeira_focar_todos";
/// Cursor de bloco do terminal embutido, como o da régua.
const CURSOR_TERMINAL: Color32 = Color32::from_rgb(0xb4, 0xcb, 0xff);
/// Texto do botão primário desabilitado, como a régua compõe (#a3a3a3).
const TEXTO_PRIMARIO_DESABILITADO: Color32 = Color32::from_rgb(0xa3, 0xa3, 0xa3);
/// Opacidade dos ícones da linha recolhida: pico #999999 sobre o fundo, como a régua.
const ICONE_RECOLHIDO: f32 = 0.60;

const LARGURA: f32 = 720.;
const MARGEM: f32 = 24.;
const TOPO: f32 = 80.;
/// Distância da coluna até a lista de Agentes.
const LISTA: f32 = 136.;
const LINHA_AGENTE: f32 = 47.5;
const LINHA_EXTRA: f32 = 36.;
/// Distância do topo da linha do Agente até a lista de passos do cartão em andamento.
const PASSOS: f32 = 47.5;
/// Espaço entre o fim da lista de passos e o próximo Agente.
/// Altura de uma linha do terminal embutido (a caixa da entrada na régua).
const LINHA_TERMINAL: f32 = 18.;
const DEPOIS_PASSOS: f32 = 12.;

const TITULO: &str = "Configure os Agentes.";
const SUBTITULO: &str = " Instale, entre, cole código.";
const PASTAS_LIBERATION: [&str; 3] = [
    "/usr/share/fonts/liberation",
    "/usr/share/fonts/truetype/liberation",
    "/usr/share/fonts/truetype/liberation2",
];
pub(super) const SANS: &str = "agi-sans";
const SANS_NEGRITO: &str = "agi-sans-negrito";

/// O que o usuário pediu nesta tela.
pub(super) enum Acao {
    IniciarSemAgente,
    /// "Iniciar" com ao menos um Agente pronto.
    Iniciar,
    /// "Entrar" ou "Configurar" de um Agente ativado: Configurações > Provedores, com o Agente
    /// (nome de [`outros`]) selecionado.
    Provedores(String),
    /// "Importar N Projetos e começar": os achados marcados, do mais recente ao mais antigo.
    Importar(Vec<super::historico::Achado>),
    /// Toast de uma instância criada em "Adicionar Provedor": título e texto.
    Notificar(String, String),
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
    /// Login em andamento do Agente em `configurando`.
    login: Option<Login>,
    /// Agentes que já entraram na conta nesta tela.
    prontos: [bool; 3],
    /// Pasta dos executáveis dos Agentes no lugar do `PATH` (testes).
    pasta: Option<PathBuf>,
    /// HOME de onde ler o histórico do Claude Code e do Codex (testes); senão, `$HOME`.
    historico: Option<PathBuf>,
    /// "Encontrar meus projetos" (casca.40–45).
    busca: achados::Busca,
    /// Agentes que o próprio executável diz estarem com a conta conectada.
    conectados: Arc<Mutex<[bool; 3]>>,
    /// Estado do passo de login do cartão em andamento.
    passo: Passo,
    /// Outros Agentes ativados, na ordem dos cliques (índices de [`outros`]).
    ativados: Vec<usize>,
    /// Onde os ativados persistem (`agentes.json`).
    arquivo_agentes: Option<PathBuf>,
    /// Diálogo "Adicionar Provedor" (casca.37–39), aberto por "Explorar".
    explorar: explorar::Explorar,
}

/// Executável de cada um de [`outros`], buscado no `PATH` ao ativar. O Grok Build entra pela
/// conta, sem programa local (`None`): vira cartão sempre, como na régua.
pub(super) const EXECUTAVEIS_OUTROS: [Option<&str>; 6] = [
    Some("fx"),
    None,
    Some("kiro-cli"),
    Some("muse"),
    Some("opencode"),
    Some("pi"),
];

/// Escolhas no passo de login do cartão em andamento; some quando o cartão fecha.
#[derive(Debug, Default)]
struct Passo {
    /// "Outras formas de entrar" abertas.
    outras_abertas: bool,
    /// Método escolhido em "Outras formas de entrar" (Console ou SSO).
    metodo: Option<Metodo>,
    /// Login interrompido ao abrir o terminal ("Login interrompido.").
    parado: bool,
    /// Terminal embutido do login.
    terminal: Option<login_agente::TerminalLogin>,
    /// O terminal acabou de abrir e recebe o foco no próximo quadro.
    focar_terminal: bool,
    /// Código colado no passo 3 (Antigravity).
    codigo: String,
    /// Chave de API digitada em "Chave de API" (Codex); só sai daqui pelo "Concluir".
    chave: String,
    /// Passo 1 (Antigravity): versão lida ou instalador oficial em andamento.
    instalacao: Option<login_agente::Instalacao>,
}

impl PrimeiraTela {
    /// Guarda os Agentes ativados em `arquivo` (`agentes.json`), como a régua guarda na home.
    pub(super) fn guardar_ativados_em(&mut self, arquivo: PathBuf) {
        let lido = agentes::ler(&arquivo);
        self.explorar.usar_arquivo(arquivo.clone());
        self.arquivo_agentes = Some(arquivo);
        self.ativados = lido
            .ativados
            .iter()
            .filter_map(|n| outros().iter().position(|(nome, _, _)| nome == n))
            .collect();
    }

    fn ativar(&mut self, i: usize) {
        if self.ativados.contains(&i) {
            return;
        }
        self.ativados.push(i);
        if let Some(arquivo) = &self.arquivo_agentes {
            // Relê o arquivo: as personalizações dos Provedores ficam como estão.
            let mut dados = agentes::ler(arquivo);
            dados.ativados = self
                .ativados
                .iter()
                .map(|&j| outros()[j].0.to_owned())
                .collect();
            let _ = agentes::gravar(arquivo, &dados);
        }
    }

    /// O outro Agente `i` pode entrar na conta: sem executável próprio, ou com ele na pasta
    /// de teste ou no `PATH`.
    fn instalado(&self, i: usize) -> bool {
        let Some(nome) = EXECUTAVEIS_OUTROS[i] else {
            return true;
        };
        self.pasta.as_ref().is_some_and(|p| p.join(nome).is_file())
            || std::env::var_os("PATH")
                .is_some_and(|path| std::env::split_paths(&path).any(|d| d.join(nome).is_file()))
    }

    /// Outros Agentes ativados e instalados: viram cartões na lista Agentes.
    fn cartoes(&self) -> Vec<usize> {
        self.ativados
            .iter()
            .copied()
            .filter(|&i| self.instalado(i))
            .collect()
    }

    /// Busca os executáveis dos Agentes em `pasta` em vez do `PATH` (testes).
    pub(super) fn usar_executaveis(&mut self, pasta: PathBuf) {
        self.pasta = Some(pasta);
    }

    /// Lê o histórico dos Agentes em `home` em vez do `$HOME` (testes).
    pub(super) fn usar_historico(&mut self, home: PathBuf) {
        self.historico = Some(home);
    }

    /// Lê o Registro ACP deste JSON em vez da rede (testes).
    pub(super) fn usar_registro_fixo(&mut self, json: String, svg: Option<Vec<u8>>) {
        self.explorar
            .usar_fonte(std::sync::Arc::new(explorar::Fixo(json, svg)));
    }

    /// Instala os Agentes do Registro com `falso` em vez de npm e da rede (testes).
    pub(super) fn usar_instalador_falso(&mut self, falso: InstaladorFalso) {
        self.explorar.usar_instalador(std::sync::Arc::new(falso));
    }
}

struct Agente {
    nome: &'static str,
    icone: egui::ImageSource<'static>,
    executavel: &'static str,
    /// Site onde o usuário entra na conta do Agente.
    login: &'static str,
    /// Argumentos do executável para entrar na conta; vazio enquanto o fluxo não existe.
    entrar: &'static [&'static str],
    /// Argumentos que saem com código 0 quando o Agente já entrou na conta.
    status: &'static [&'static str],
    /// Métodos em "Outras formas de entrar".
    outras: &'static [(&'static str, Metodo)],
    /// O login devolve um código para colar no passo 3 ("Colar o código").
    codigo: bool,
    /// Tipo de conta mostrado depois de "Pronto" ("· Conta Google").
    conta: Option<&'static str>,
    /// Instalador oficial (`sh -c`), rodado no passo 1 quando o executável falta.
    instalador: Option<&'static str>,
}

/// Outra forma de entrar na conta do Agente.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Metodo {
    Console,
    Sso,
    Terminal,
    /// "Chave de API": campo de senha e "Concluir" no lugar do link (Codex, casca.20).
    ChaveApi,
    /// `ChatGPT account`: volta ao passo de entrada pelo navegador.
    Conta,
}

fn principais() -> [Agente; 3] {
    [
        Agente {
            nome: "Claude",
            icone: egui::include_image!("../../assets/agentes/claude.svg"),
            executavel: "claude",
            login: "claude.com",
            entrar: &["auth", "login"],
            status: &["auth", "status"],
            outras: &[
                ("Anthropic Console", Metodo::Console),
                ("Login único", Metodo::Sso),
                ("Usar um terminal", Metodo::Terminal),
            ],
            codigo: false,
            conta: None,
            instalador: None,
        },
        Agente {
            nome: "Codex",
            icone: egui::include_image!("../../assets/agentes/codex.svg"),
            executavel: "codex",
            login: "auth.openai.com",
            entrar: &["login"],
            status: &["login", "status"],
            outras: &[
                ("Chave de API", Metodo::ChaveApi),
                ("Usar um terminal", Metodo::Terminal),
            ],
            codigo: false,
            conta: None,
            instalador: None,
        },
        Agente {
            nome: "Antigravity",
            icone: egui::include_image!("../../assets/agentes/antigravity.png"),
            executavel: "agy",
            login: "accounts.google.com",
            // Sem navegador: o `agy` imprime o link e espera o código do Google no stdin.
            entrar: &["login", "--no-browser"],
            status: &["login", "--status"],
            outras: &[],
            codigo: true,
            conta: Some("Conta Google"),
            instalador: Some(INSTALADOR_ANTIGRAVITY),
        },
    ]
}

/// Outros Agentes, na ordem da grade: ícone colorido e ícone da faixa recolhida.
/// Ícone do Agente `nome` (principal ou outro), para a lista de Provedores.
pub(super) fn icone_do_agente(nome: &str) -> Option<egui::ImageSource<'static>> {
    principais()
        .into_iter()
        .find(|a| a.nome == nome)
        .map(|a| a.icone)
        .or_else(|| {
            outros()
                .into_iter()
                .find(|(n, _, _)| *n == nome)
                .map(|(_, icone, _)| icone)
        })
}

pub(super) fn outros() -> [(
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
    botao_de_largura(
        ui, direita, topo, largura, altura, rotulo, nome, tamanho, primario,
    )
}

/// Botão de largura dada: o rodapé fixa a largura de quem a régua mede (casca.37).
#[expect(clippy::too_many_arguments, reason = "Cada medida vem da régua.")]
pub(super) fn botao_de_largura(
    ui: &mut egui::Ui,
    direita: f32,
    topo: f32,
    largura: f32,
    altura: f32,
    rotulo: &str,
    nome: &str,
    tamanho: f32,
    primario: bool,
) -> egui::Response {
    let rect = Rect::from_min_size(Pos2::new(direita - largura, topo), vec2(largura, altura));
    let ativo = ui.is_enabled();
    let resposta = ui
        .interact(rect, ui.id().with(("botao", nome)), Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    resposta.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, ativo, nome));
    let mostrar_anel = foco_do_clique(ui, &resposta);
    // Desabilitado, o botão não reage ao hover: a régua não troca a cor (casca.22).
    let hover = ativo && resposta.hovered();
    // Num `Ui` desabilitado o próprio pintor esmaece tudo a `disabled_alpha` (64%).
    let cor = |c: Color32| c;
    let pintor = ui.painter();
    let raio = CornerRadius::same(8);
    let cima = (rect.left() + 8.)..=(rect.right() - 8.);
    if primario {
        let fundo = if hover { PRIMARIA_HOVER } else { PRIMARIA };
        // Desabilitado, a régua tira a sombra (box-shadow none).
        if ativo {
            pintor.hline(
                cima.clone(),
                rect.bottom() + 0.5,
                Stroke::new(1_f32, cor(SOMBRA)),
            );
        }
        pintor.rect_filled(rect, raio, cor(fundo));
        if ativo {
            pintor.hline(cima, rect.top() + 1.5, Stroke::new(1_f32, cor(BRILHO)));
        }
    } else {
        fundo_secundario(pintor, rect, hover);
    }
    // A régua esmaece o botão inteiro já composto: o texto branco desabilitado
    // vira #a3a3a3 opaco, e não branco translúcido sobre o azul translúcido.
    let (texto_pintor, cor_texto) = if primario && !ativo {
        let mut opaco = pintor.clone();
        opaco.set_opacity(1.);
        (opaco, TEXTO_PRIMARIO_DESABILITADO)
    } else {
        (
            pintor.clone(),
            cor(if primario { Color32::WHITE } else { TEXTO }),
        )
    };
    texto_pintor.text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        rotulo,
        fonte(tamanho, false),
        cor_texto,
    );
    if mostrar_anel {
        anel(ui, rect, 8.);
    }
    resposta
}

/// Fundo do botão secundário: preto 9%, borda de duas cores e hover.
fn fundo_secundario(pintor: &egui::Painter, rect: Rect, hover: bool) {
    let raio = CornerRadius::same(8);
    pintor.rect_filled(rect, raio, if hover { BOTAO_HOVER } else { BOTAO });
    pintor.rect_stroke(
        rect,
        raio,
        Stroke::new(1_f32, BORDA),
        egui::StrokeKind::Inside,
    );
    pintor.hline(
        (rect.left() + 8.)..=(rect.right() - 8.),
        rect.top() + 0.5,
        Stroke::new(1_f32, BORDA_TOPO),
    );
}

/// Botão secundário de 24 px com ícone de 14 px à esquerda ("Copiar link"): ícone a 6 px da
/// borda, 4 px até o texto e 8 px depois dele (7 de padding e 1 de borda).
fn botao_icone(
    ui: &mut egui::Ui,
    esquerda: f32,
    topo: f32,
    icone: Icone,
    rotulo: &str,
) -> egui::Response {
    let texto_largura = medir(ui, rotulo, fonte(12., false)).x;
    let largura = 6. + 14. + 4. + texto_largura + 8.;
    let rect = Rect::from_min_size(Pos2::new(esquerda, topo), vec2(largura, 24.));
    let resposta = ui
        .interact(rect, ui.id().with(("botao", rotulo)), Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    resposta.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, rotulo));
    fundo_secundario(ui.painter(), rect, resposta.hovered());
    imagem(
        ui,
        icone.fonte_publica(),
        Rect::from_min_size(
            Pos2::new(rect.left() + 6., rect.top() + 5.),
            Vec2::splat(14.),
        ),
        FRACO,
    );
    ui.painter().text(
        Pos2::new(rect.left() + 24., rect.center().y),
        egui::Align2::LEFT_CENTER,
        rotulo,
        fonte(12., false),
        TEXTO,
    );
    if resposta.has_focus() {
        anel(ui, rect, 8.);
    }
    resposta
}

/// Botão fantasma da régua (o "Fechar" do terminal): sem fundo nem borda, texto cinza;
/// no hover, o fundo dos botões secundários.
fn botao_fantasma(ui: &mut egui::Ui, direita: f32, topo: f32, rotulo: &str) -> egui::Response {
    let largura = medir(ui, rotulo, fonte(12., false)).x + 16.;
    let rect = Rect::from_min_size(Pos2::new(direita - largura, topo), vec2(largura, 24.));
    let resposta = ui
        .interact(rect, ui.id().with(("fantasma", rotulo)), Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    resposta.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, rotulo));
    let pintor = ui.painter();
    if resposta.hovered() {
        pintor.rect_filled(rect, CornerRadius::same(8), BOTAO_HOVER);
    }
    let cor = if resposta.hovered() { TEXTO } else { FRACO };
    pintor.text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        rotulo,
        fonte(12., false),
        cor,
    );
    if resposta.has_focus() {
        anel(ui, rect, 8.);
    }
    resposta
}

/// Anel de foco da régua: 1 px na cor do fundo e 2 px na cor primária, dentro da borda.
/// O clique dá foco ao botão, como no navegador, mas o anel só aparece no foco pelo
/// teclado (`:focus-visible`). Devolve se o anel deve ser pintado.
fn foco_do_clique(ui: &egui::Ui, resposta: &egui::Response) -> bool {
    let chave = egui::Id::new("primeira_foco_do_clique");
    if resposta.clicked() {
        resposta.request_focus();
        foco_sem_anel(ui.ctx(), resposta.id);
    }
    if ui.input(|i| i.key_pressed(egui::Key::Tab)) {
        ui.data_mut(|d| d.remove::<egui::Id>(chave));
    }
    resposta.has_focus() && ui.data(|d| d.get_temp::<egui::Id>(chave)) != Some(resposta.id)
}

/// Chave do último anel de foco pintado; a bancada de paridade a lê (`anel_de_foco`).
const ANEL_PINTADO: &str = "primeira_anel_pintado";

/// Registra que um anel de foco foi pintado neste quadro (todo anel de foco passa por aqui).
fn registrar_anel(ui: &egui::Ui, rect: Rect) {
    ui.data_mut(|d| d.insert_temp(egui::Id::new(ANEL_PINTADO), rect));
}

/// Retira o retângulo do anel de foco pintado desde a última chamada. A bancada de paridade
/// (exemplo `paridade`) chama antes e depois de um quadro para saber se o anel aparece,
/// como `:focus-visible` na régua.
#[must_use]
pub fn anel_de_foco(ctx: &egui::Context) -> Option<Rect> {
    let id = egui::Id::new(ANEL_PINTADO);
    ctx.data_mut(|d| {
        let rect = d.get_temp::<Rect>(id);
        d.remove::<Rect>(id);
        rect
    })
}

/// Marca `id` como focado pelo ponteiro: sem anel até o próximo Tab.
fn foco_sem_anel(ctx: &egui::Context, id: egui::Id) {
    ctx.data_mut(|d| d.insert_temp(egui::Id::new("primeira_foco_do_clique"), id));
}

/// Na régua, Esc não muda o foco; o egui o solta. Devolve o foco ao último controle.
fn manter_foco_no_esc(ui: &egui::Ui) {
    let chave = egui::Id::new("primeira_ultimo_foco");
    let focado = ui.memory(egui::Memory::focused);
    if let Some(id) = focado {
        ui.data_mut(|d| d.insert_temp(chave, id));
    } else if ui.input(|i| i.key_pressed(egui::Key::Escape))
        && let Some(id) = ui.data(|d| d.get_temp::<egui::Id>(chave))
    {
        ui.memory_mut(|m| m.request_focus(id));
    } else {
        ui.data_mut(|d| d.remove::<egui::Id>(chave));
    }
}

fn anel(ui: &egui::Ui, rect: Rect, raio: f32) {
    registrar_anel(ui, rect);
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
                        let caminho =
                            login_agente::executavel(self.pasta.as_deref(), agente.executavel);
                        ler_versao(ctx, &self.versoes, i, caminho);
                        self.reler(ctx, i);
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
        match self.explorar.desenhar(ctx) {
            // "Entrar no Codex" faz o que o "Configurar" do Codex faz na lista.
            Some(explorar::Pedido::EntrarCodex) => {
                if let Some(i) = principais().iter().position(|a| a.nome == "Codex") {
                    self.configurando = Some(i);
                }
            }
            Some(explorar::Pedido::Adicionada { titulo, texto }) => {
                acao = acao.or(Some(Acao::Notificar(titulo, texto)));
            }
            Some(explorar::Pedido::Entrar(id)) => acao = acao.or(Some(Acao::Provedores(id))),
            None => {}
        }
        acao
    }

    fn conteudo(&mut self, ui: &mut egui::Ui) -> Option<Acao> {
        let janela = ui.max_rect();
        let largura = LARGURA.min(janela.width() - 2. * MARGEM);
        let x = janela.left() + ((janela.width() - largura) / 2.).max(MARGEM);
        let direita = x + largura;
        let topo = janela.top() + TOPO;

        manter_foco_no_esc(ui);
        let prontos = (0..3).filter(|&i| self.pronto(i)).count();
        let (topo, todos) = cabecalho(ui, x, direita, topo, !self.fila, prontos);
        if todos {
            self.fila = true;
            self.configurando = Some(0);
        }
        self.marcar_conectados();
        let inicio = topo + 89.;
        let fim_agentes = self.agentes(ui, x, direita, inicio);
        let cartoes = self.cartoes();
        let dados = self.arquivo_agentes.as_deref().map_or_default(agentes::ler);
        let pasta = self.pasta.clone();
        let (fim_agentes, mut pedido) =
            cartoes_ativados(ui, x + LISTA, direita, fim_agentes, &cartoes, |i| {
                let (nome, _, _) = &outros()[i];
                let caminho = dados
                    .provedores
                    .get(*nome)
                    .and_then(|p| p.caminho.as_deref());
                agentes::situacao_outro(pasta.as_deref(), nome, EXECUTAVEIS_OUTROS[i], caminho)
                    .texto
            });
        // Instância com executável presente vira cartão; sem ele, vai para a grade (casca.52).
        let ativas = instancias_ativas(&dados.instancias);
        let (de_cartao, de_grade): (Vec<&InstanciaAtiva>, Vec<&InstanciaAtiva>) = ativas
            .iter()
            .partition(|i| cartao_da_instancia(i, pasta.as_deref()));
        let (fim_agentes, de_instancia) =
            cartoes_instancias(ui, x + LISTA, direita, fim_agentes, &de_cartao);
        pedido = pedido.or(de_instancia);
        let lista = x + LISTA;
        let mais = Rect::from_min_size(Pos2::new(lista, fim_agentes), vec2(direita - lista, 40.));
        self.adicionar_mais(ui, mais);
        let mut fim = mais.bottom();
        if self.expandido {
            // Na grade ficam os que não viraram cartão; ativado sem executável vira "Configurar".
            // Com a instância "cursor" (Grok Build) vira cartão: sai da grade (casca.47).
            let grok_no_cartao = de_cartao
                .iter()
                .any(|i| i.driver == "cursor" && i.id == "cursor");
            let mut itens: Vec<ItemGrade> = (0..outros().len())
                .filter(|&i| !cartoes.contains(&i))
                .filter(|&i| !(grok_no_cartao && outros()[i].0 == "Grok Build"))
                .map(|i| {
                    let (nome, icone, _) = &outros()[i];
                    let ativado = self.ativados.contains(&i);
                    ItemGrade {
                        nome: (*nome).to_owned(),
                        icone: Some(icone.clone()),
                        ativado,
                        clique: if ativado {
                            CliqueGrade::Configurar((*nome).to_owned())
                        } else {
                            CliqueGrade::Ativar(i)
                        },
                    }
                })
                .collect();
            itens.extend(de_grade.iter().map(|i| ItemGrade {
                nome: i.nome.clone(),
                icone: None,
                ativado: true,
                clique: CliqueGrade::Configurar(i.id.clone()),
            }));
            itens.sort_by_key(|i| i.nome.to_lowercase());
            let (novo_fim, clique) = grade(ui, lista, direita, fim, &itens);
            fim = novo_fim;
            match clique {
                Some(CliqueGrade::Ativar(i)) => self.ativar(i),
                Some(CliqueGrade::Configurar(id)) => pedido = Some(Acao::Provedores(id)),
                Some(CliqueGrade::Explorar) => {
                    let retorno = ui.id().with(("botao", "Explorar"));
                    self.explorar.abrir(ui.ctx(), retorno);
                }
                None => {}
            }
        }
        if self.passo.terminal.is_some() {
            fim = self.painel_terminal(ui, lista, direita, fim);
        }

        let focar_sem = ui
            .data_mut(|d| d.remove_temp::<bool>(egui::Id::new(FOCAR_SEM_AGENTE)))
            .unwrap_or(false);
        let busca = Projetos {
            busca: &mut self.busca,
            home: achados::home(self.historico.as_deref()),
        };
        pedido.or(faixa(ui, x, direita, fim, prontos, focar_sem, busca))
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
            // Como no navegador, o clique dá o foco ao controle: o Tab segue dele (casca.35).
            resposta.request_focus();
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
            registrar_anel(ui, rect);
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
        // O "Configurar" primário é o do primeiro Agente ainda não pronto (casca.28).
        let primeiro = (0..3).find(|&i| !self.pronto(i));
        for (i, agente) in principais().into_iter().enumerate() {
            let em_andamento = self.configurando == Some(i);
            imagem(
                ui,
                agente.icone.clone(),
                Rect::from_min_size(Pos2::new(lista + 1., linha + 14.75), Vec2::splat(18.)),
                Color32::WHITE,
            );
            // Como o flex da régua, o nome ocupa a linha até 12 px antes do botão.
            let pronto = self.pronto(i);
            // Na fila ficam só os Agentes depois do que está em andamento.
            let na_fila = !pronto && self.fila && self.configurando.is_some_and(|c| i > c);
            let botao_largura = match (em_andamento, na_fila || pronto) {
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
            if pronto {
                linha_pronta(ui, lista, linha, agente.conta);
                // A conta ("· Conta Google") tem caixa de 19,5 px: a linha cresce 3,5 px.
                linha += LINHA_AGENTE + 3.5;
                continue;
            }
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
                primeiro == Some(i) && self.configurando.is_none(),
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
        if let Some(fim) = self.instalar_e_preparar(ui, lista, direita, linha, i, agente) {
            return fim + DEPOIS_PASSOS;
        }
        let fase = self.login.as_ref().map(Login::fase);
        // Com a página do Google aberta, o passo 3 ("Colar o código") é o atual.
        let colando = agente.codigo && matches!(fase, Some(Fase::Aguardando { aberto: true, .. }));
        progresso(
            ui,
            lista + 32.,
            linha + 33.75,
            2 + u8::from(agente.codigo),
            2 + u8::from(colando),
        );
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
        let versao = self.versoes.lock().map_or(None, |v| v[i].clone());
        let vista = Vista {
            fase: fase.as_ref(),
            login: if self.passo.metodo == Some(Metodo::Console) {
                "platform.claude.com"
            } else {
                agente.login
            },
            parado: self.passo.parado,
            outras_abertas: self.passo.outras_abertas,
            metodo: self.passo.metodo,
        };
        let chave = (self.passo.metodo == Some(Metodo::ChaveApi)).then_some(&mut self.passo.chave);
        let (acao, mut fim) = passos(
            ui,
            lista + 32.,
            direita,
            linha + PASSOS,
            agente,
            versao.as_deref(),
            vista,
            chave,
        );
        if agente.codigo {
            let campo = colando.then_some(&mut self.passo.codigo);
            let (concluir, fim_codigo) = passo_do_codigo(ui, lista + 32., fim + 12., agente, campo);
            fim = fim_codigo;
            if concluir
                && let Some(login) = &self.login
                && login.enviar(self.passo.codigo.trim())
            {
                self.passo.codigo.clear();
            }
        }
        if cancelar.clicked() {
            self.proximo(i);
            self.reler(ui.ctx(), i);
        } else if fase == Some(Fase::Pronto) {
            self.prontos[i] = true;
            self.proximo(i);
            // O controle focado some com o cartão; a régua leva o foco visível a
            // "Configurar todos" (casca.31).
            if self.configurando.is_none() {
                ui.data_mut(|d| d.insert_temp(egui::Id::new(FOCAR_TODOS), true));
                ui.ctx().request_repaint();
            }
        } else if let Some(acao) = acao {
            self.agir(ui.ctx(), acao, agente);
        }
        fim + DEPOIS_PASSOS
    }

    /// Encerra o cartão `i` e, com "Configurar todos", passa ao próximo Agente da fila.
    fn proximo(&mut self, i: usize) {
        self.login = None;
        self.passo = Passo::default();
        let seguinte = (i + 1..3).find(|&j| !self.pronto(j));
        self.configurando = if self.fila { seguinte } else { None };
        if self.configurando.is_none() {
            self.fila = false;
        }
    }

    /// O Agente `i` entrou na conta nesta tela ou já estava conectado.
    fn pronto(&self, i: usize) -> bool {
        self.prontos[i] || self.conectados.lock().is_ok_and(|c| c[i])
    }

    /// Pergunta ao executável, sem travar a tela, se o Agente `i` está com a conta conectada.
    fn reler(&self, ctx: &egui::Context, i: usize) {
        let Some(agente) = principais().into_iter().nth(i) else {
            return;
        };
        let caminho = login_agente::executavel(self.pasta.as_deref(), agente.executavel);
        let (ctx, conectados) = (ctx.clone(), Arc::clone(&self.conectados));
        std::thread::spawn(move || {
            let sim = login_agente::conectado(&caminho, agente.status);
            if let Ok(mut c) = conectados.lock() {
                c[i] = sim;
            }
            ctx.request_repaint();
        });
    }

    /// Um Agente em andamento que ficou conectado (pelo terminal, por exemplo) fica pronto.
    fn marcar_conectados(&mut self) {
        if let Some(i) = self.configurando
            && self.passo.terminal.is_none()
            && self.pronto(i)
        {
            self.prontos[i] = true;
            self.proximo(i);
        }
    }

    /// Passo 1 do Antigravity (instalar) e a espera pelo link ("Preparando a página de
    /// login…"), como a régua em casca.21. Devolve o fim do cartão enquanto um deles está
    /// na tela; `None` quando o passo de login já pode aparecer.
    fn instalar_e_preparar(
        &mut self,
        ui: &mut egui::Ui,
        lista: f32,
        direita: f32,
        linha: f32,
        i: usize,
        agente: &Agente,
    ) -> Option<f32> {
        let instalador = agente.instalador?;
        let caminho = login_agente::executavel(self.pasta.as_deref(), agente.executavel);
        let pasta = self.pasta.clone();
        let estado = self
            .passo
            .instalacao
            .get_or_insert_with(|| {
                login_agente::Instalacao::iniciar(ui.ctx(), caminho, instalador, pasta)
            })
            .estado();
        let instalado = match estado {
            EstadoInstalacao::Instalado(versao) => {
                if let Ok(mut v) = self.versoes.lock() {
                    v[i] = Some(versao.clone());
                }
                Some(versao)
            }
            _ => None,
        };
        if instalado.is_some() && self.login.is_none() && !self.passo.parado {
            self.iniciar_login(ui.ctx(), agente, false);
        }
        let preparando = self.login.as_ref().map(Login::fase) == Some(Fase::Preparando);
        if instalado.is_some() && !preparando {
            return None;
        }
        progresso(
            ui,
            lista + 32.,
            linha + 33.75,
            2,
            if instalado.is_some() { 2 } else { 1 },
        );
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
        let fim = passo_instalar(
            ui,
            lista + 32.,
            direita,
            linha + PASSOS,
            agente,
            instalado.as_deref(),
            estado_falhou(self.passo.instalacao.as_ref()),
        );
        if cancelar.clicked() {
            self.proximo(i);
            self.reler(ui.ctx(), i);
        }
        Some(fim)
    }

    fn iniciar_login(&mut self, ctx: &egui::Context, agente: &Agente, abrir: bool) {
        if agente.entrar.is_empty() {
            return;
        }
        let caminho = login_agente::executavel(self.pasta.as_deref(), agente.executavel);
        let mut argumentos: Vec<String> = agente.entrar.iter().map(|&a| a.to_owned()).collect();
        match self.passo.metodo {
            Some(Metodo::Console) => argumentos.push("--console".to_owned()),
            Some(Metodo::Sso) => argumentos.push("--sso".to_owned()),
            _ => {}
        }
        self.passo.parado = false;
        self.login = Some(Login::iniciar(
            ctx,
            caminho,
            argumentos,
            self.pasta.clone(),
            abrir,
        ));
    }

    fn agir(&mut self, ctx: &egui::Context, acao: AcaoPasso, agente: &Agente) {
        match acao {
            // Com o link já pronto (Antigravity), só abre; senão, roda o login e abre.
            AcaoPasso::Abrir => {
                if let Some(login) = &self.login
                    && matches!(login.fase(), Fase::Link { .. })
                {
                    login.abrir_de_novo();
                } else {
                    self.iniciar_login(ctx, agente, true);
                }
            }
            AcaoPasso::AbrirDeNovo => {
                if let Some(login) = &self.login {
                    login.abrir_de_novo();
                }
            }
            AcaoPasso::Copiar => {
                if let Some(Fase::Aguardando { url, .. } | Fase::Link { url }) =
                    self.login.as_ref().map(Login::fase)
                {
                    ctx.copy_text(url);
                }
            }
            AcaoPasso::Recomecar => {
                self.login = None;
                self.passo.parado = false;
            }
            AcaoPasso::Outras => self.passo.outras_abertas = true,
            AcaoPasso::EnviarChave => {
                let chave = std::mem::take(&mut self.passo.chave);
                if !chave.trim().is_empty() {
                    enviar_chave(self.pasta.as_deref(), agente, chave.trim().to_owned());
                }
            }
            AcaoPasso::Metodo(metodo) => {
                self.passo.outras_abertas = false;
                self.login = None;
                match metodo {
                    Metodo::Console | Metodo::ChaveApi => {
                        self.passo.metodo = Some(metodo);
                        self.passo.parado = false;
                    }
                    Metodo::Sso => {
                        self.passo.metodo = Some(metodo);
                        self.iniciar_login(ctx, agente, true);
                    }
                    Metodo::Conta => {
                        self.passo.metodo = None;
                        self.passo.parado = false;
                    }
                    Metodo::Terminal => {
                        self.passo.parado = true;
                        let comando = format!("{} {}", agente.executavel, agente.entrar.join(" "));
                        self.passo.terminal = login_agente::TerminalLogin::iniciar(
                            ctx,
                            &comando,
                            self.pasta.as_deref(),
                        )
                        .ok();
                        self.passo.focar_terminal = true;
                    }
                }
            }
        }
    }

    /// Terminal embutido abaixo da lista: cabeçalho, "Fechar" e a tela do shell. Devolve o fim.
    fn painel_terminal(&mut self, ui: &mut egui::Ui, lista: f32, direita: f32, fim: f32) -> f32 {
        let painel = Rect::from_min_max(
            Pos2::new(lista + 1., fim + 16.),
            Pos2::new(direita - 1., fim + 16. + 295.),
        );
        let pintor = ui.painter();
        pintor.rect_filled(
            painel,
            CornerRadius::same(8),
            Color32::from_black_alpha(153),
        );
        pintor.rect_stroke(
            painel,
            CornerRadius::same(8),
            Stroke::new(1_f32, Color32::from_white_alpha(20)),
            egui::StrokeKind::Inside,
        );
        texto_linha(
            ui,
            painel.left() + 12.,
            painel.top() + 18.5,
            "Revise o comando e pressione Enter para rodá-lo.",
            fonte(11., false),
            FRACO,
            16.,
        );
        let fechar = botao_fantasma(ui, painel.right() - 12., painel.top() + 6.5, "Fechar");
        ui.painter().hline(
            painel.left() + 1.0..=painel.right() - 1.,
            painel.top() + 37.5,
            Stroke::new(1_f32, Color32::from_white_alpha(20)),
        );
        let area = Rect::from_min_max(
            Pos2::new(painel.left() + 4., painel.top() + 42.),
            Pos2::new(painel.right() - 12., painel.bottom() - 12.),
        );
        self.tela_terminal(ui, area);
        if fechar.clicked() {
            self.passo.terminal = None;
            // Devolve o foco a "Iniciar sem Agente", como a régua.
            ui.data_mut(|d| d.insert_temp(egui::Id::new(FOCAR_SEM_AGENTE), true));
            if let Some(i) = self.configurando {
                self.reler(ui.ctx(), i);
            }
        }
        painel.bottom()
    }

    /// Tela do shell: mostra o conteúdo e, com foco, envia o teclado ao terminal.
    fn tela_terminal(&mut self, ui: &mut egui::Ui, area: Rect) {
        let Some(terminal) = self.passo.terminal.as_mut() else {
            return;
        };
        let id = ui.id().with("terminal_login");
        let resposta = ui.interact(area, id, Sense::click());
        let comando = terminal.comando().to_owned();
        let conteudo = terminal.conteudo();
        resposta.widget_info(|| {
            let mut info = egui::WidgetInfo::labeled(
                egui::WidgetType::TextEdit,
                true,
                format!("Entrada do terminal: {comando}"),
            );
            info.current_text_value = Some(conteudo.clone());
            info
        });
        if resposta.clicked() || std::mem::take(&mut self.passo.focar_terminal) {
            resposta.request_focus();
        }
        if resposta.has_focus() || ui.memory(|m| m.has_focus(id)) {
            ui.memory_mut(|m| {
                m.set_focus_lock_filter(
                    id,
                    egui::EventFilter {
                        tab: true,
                        horizontal_arrows: true,
                        vertical_arrows: true,
                        // Esc vai ao shell e o foco fica no terminal, como na régua.
                        escape: true,
                    },
                );
            });
            for evento in ui.input(|i| i.events.clone()) {
                if let Some(bytes) = bytes_do_evento(&evento) {
                    terminal.digitar(&bytes);
                }
            }
        }
        let fonte_mono = FontId::monospace(12.);
        let celula = vec2(medir(ui, "M", fonte_mono.clone()).x, LINHA_TERMINAL);
        for (n, linha) in conteudo.lines().enumerate() {
            #[expect(clippy::cast_precision_loss, reason = "Poucas linhas.")]
            let y = area.top() + n as f32 * celula.y;
            ui.painter().text(
                Pos2::new(area.left(), y + celula.y / 2.),
                egui::Align2::LEFT_CENTER,
                linha,
                fonte_mono.clone(),
                TEXTO,
            );
        }
        // Cursor de bloco, como o do terminal da régua.
        if let Some((linha, coluna)) = terminal.cursor() {
            let canto = area.min + vec2(f32::from(coluna) * celula.x, f32::from(linha) * celula.y);
            ui.painter()
                .rect_filled(Rect::from_min_size(canto, celula), 0., CURSOR_TERMINAL);
        }
    }
}

/// Título em duas cores e "Configurar todos". Devolve o topo deslocado pelas linhas extras e
/// se "Configurar todos" foi clicado.
fn cabecalho(
    ui: &mut egui::Ui,
    x: f32,
    direita: f32,
    topo: f32,
    todos_ativo: bool,
    prontos: usize,
) -> (f32, bool) {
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
    // Com um Agente pronto, a régua troca o título: "You're set. 1 agent ready." (casca.28).
    let (texto_titulo, subtitulo) = if prontos == 0 {
        (TITULO.to_owned(), SUBTITULO.to_owned())
    } else if prontos == 1 {
        ("Tudo pronto.".to_owned(), " 1 Agente pronto.".to_owned())
    } else {
        (
            "Tudo pronto.".to_owned(),
            format!(" {prontos} Agentes prontos."),
        )
    };
    job.append(&texto_titulo, 0., formato(TEXTO));
    job.append(&subtitulo, 0., formato(FRACO));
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
        n.set_label(format!("{texto_titulo}{subtitulo}"));
    });
    if ui.data_mut(|d| d.remove_temp::<bool>(egui::Id::new(FOCAR_TODOS))) == Some(true) {
        todos.request_focus();
    }
    (topo + altura - 32., todos.clicked())
}

/// Estado de "Encontrar meus projetos" e de onde ler o histórico.
struct Projetos<'a> {
    busca: &'a mut achados::Busca,
    home: Option<PathBuf>,
}

/// Linha de baixo da seção e a faixa com "Iniciar sem Agente" e "Iniciar".
fn faixa(
    ui: &mut egui::Ui,
    x: f32,
    direita: f32,
    fim: f32,
    prontos: usize,
    focar_sem: bool,
    busca: Projetos<'_>,
) -> Option<Acao> {
    // Faixa de início.
    let linha_fim = fim + 16.5;
    ui.painter()
        .hline(x..=direita, linha_fim, Stroke::new(1_f32, LINHA));
    if prontos > 0 {
        return projetos(ui, x, direita, linha_fim, busca);
    }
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
    // Id fixo: o foco sobrevive quando o terminal some e a contagem de widgets muda.
    let resposta = ui
        .scope_builder(
            egui::UiBuilder::new()
                .id_salt("primeira_iniciar_sem_agente")
                .global_scope(true),
            |ui| {
                ui.put(
                    sem_rect,
                    egui::Button::new(
                        egui::RichText::new(sem)
                            .font(fonte(16., false))
                            .color(FRACO),
                    )
                    .frame(false),
                )
            },
        )
        .inner
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    if focar_sem {
        resposta.request_focus();
    }
    // Depois do último controle, o Tab vai ao corpo da página (nada focado), e não de
    // volta a "Configurar todos": um alvo invisível recebe o foco e o devolve na hora.
    let corpo = ui.interact(
        Rect::from_min_size(sem_rect.right_bottom(), Vec2::ZERO),
        egui::Id::new("primeira_corpo"),
        Sense::focusable_noninteractive(),
    );
    if corpo.has_focus() {
        corpo.surrender_focus();
    }
    if resposta.has_focus() {
        registrar_anel(ui, sem_rect);
        ui.painter().rect_stroke(
            sem_rect,
            CornerRadius::ZERO,
            Stroke::new(2_f32, PRIMARIA),
            egui::StrokeKind::Outside,
        );
    }
    resposta.clicked().then_some(Acao::IniciarSemAgente)
}

/// Seção Projetos com um Agente pronto (casca.29): trazer os projetos, a caixa das
/// estatísticas de uso e só "Iniciar", habilitado.
#[expect(
    clippy::too_many_lines,
    reason = "Uma faixa medida da régua, de cima a baixo."
)]
fn projetos(
    ui: &mut egui::Ui,
    x: f32,
    direita: f32,
    linha: f32,
    projetos: Projetos<'_>,
) -> Option<Acao> {
    let achados = projetos
        .busca
        .achados()
        .map(<[super::historico::Achado]>::len);
    // casca.45: sem nada no histórico, a faixa some e sobra só "Iniciar".
    if achados == Some(0) {
        let iniciar = botao(
            ui,
            direita,
            linha + 24.5,
            32.,
            11.,
            "Iniciar",
            "Iniciar",
            14.,
            true,
        );
        return iniciar.clicked().then_some(Acao::Iniciar);
    }
    let topo = linha + 16.;
    let titulo = texto_linha(ui, x, topo + 20., "Projetos", fonte(14., false), FRACO, 40.);
    ui.ctx().accesskit_node_builder(titulo.id, |n| {
        n.set_role(egui::accesskit::Role::Heading);
        n.set_level(2);
        n.set_label("Projetos");
    });
    let lista = x + LISTA;
    if achados.is_some() {
        return achados::faixa(ui, x, lista, direita, topo, projetos.busca);
    }
    imagem(
        ui,
        Icone::PastaBusca.fonte_publica(),
        Rect::from_min_size(Pos2::new(lista + 2., topo + 22.), Vec2::splat(16.)),
        FRACO,
    );
    let texto_x = lista + 32.;
    let encontrar = botao(
        ui,
        direita,
        topo + 16.,
        28.,
        9.,
        "Encontrar meus projetos",
        "Encontrar meus projetos",
        14.,
        false,
    );
    if encontrar.clicked()
        && !projetos.busca.buscando()
        && let Some(home) = projetos.home
    {
        projetos.busca.iniciar(ui.ctx(), home);
    }
    texto_linha(
        ui,
        texto_x,
        topo + 14.,
        "Traga seus projetos",
        fonte(14., false),
        TEXTO,
        20.,
    );
    let largura = encontrar.rect.left() - 12. - texto_x;
    let job = egui::text::LayoutJob {
        wrap: egui::text::TextWrapping {
            max_width: largura,
            ..Default::default()
        },
        ..egui::text::LayoutJob::single_section(
            "O AGI pode ler o histórico de sessões do Claude Code e do Codex para achar as \
             pastas em que você trabalhou e os remotos git delas."
                .to_owned(),
            egui::TextFormat {
                line_height: Some(16.),
                ..egui::TextFormat::simple(fonte(12., false), FRACO)
            },
        )
    };
    let altura = ui.fonts_mut(|f| f.layout_job(job.clone())).size().y;
    ui.scope_builder(
        egui::UiBuilder::new()
            .max_rect(Rect::from_min_size(
                Pos2::new(texto_x, topo + 24.),
                vec2(largura, altura),
            ))
            .layout(egui::Layout::top_down(egui::Align::Min)),
        |ui| ui.add(egui::Label::new(job).selectable(false).wrap()),
    );
    let caixa_topo = topo + 24. + altura.max(32.) + 4.;
    caixa_estatisticas(ui, lista, texto_x, direita, caixa_topo);
    let linha2 = caixa_topo + 28. + 16.5;
    ui.painter()
        .hline(x..=direita, linha2, Stroke::new(1_f32, LINHA));
    let iniciar = botao(
        ui,
        direita,
        linha2 + 24.5,
        32.,
        11.,
        "Iniciar",
        "Iniciar",
        14.,
        true,
    );
    // Depois do último controle, o Tab sai para o corpo da página.
    let corpo = ui.interact(
        Rect::from_min_size(iniciar.rect.right_bottom(), Vec2::ZERO),
        egui::Id::new("primeira_corpo"),
        Sense::focusable_noninteractive(),
    );
    if corpo.has_focus() {
        corpo.surrender_focus();
    }
    iniciar.clicked().then_some(Acao::Iniciar)
}

/// Caixa "Mostrar também meus dados de uso…", marcada por padrão como na régua.
fn caixa_estatisticas(ui: &mut egui::Ui, lista: f32, texto_x: f32, direita: f32, caixa_topo: f32) {
    let chave = egui::Id::new("primeira_estatisticas_de_uso");
    let mut marcada = ui.data(|d| d.get_temp::<bool>(chave)).unwrap_or(true);
    let rotulo = "Mostrar também meus dados de uso desses Agentes, que leem o login deles \
                  para checar limites";
    let linha_caixa = Rect::from_min_max(
        Pos2::new(lista, caixa_topo),
        Pos2::new(direita, caixa_topo + 28.),
    );
    let resposta = ui
        .interact(linha_caixa, chave, Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    resposta.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::Checkbox, true, marcada, rotulo)
    });
    if resposta.clicked() {
        marcada = !marcada;
        ui.data_mut(|d| d.insert_temp(chave, marcada));
    }
    let quadro = Rect::from_min_size(Pos2::new(texto_x + 2., caixa_topo + 6.), Vec2::splat(16.));
    if marcada {
        ui.painter()
            .rect_filled(quadro, CornerRadius::same(4), PRIMARIA);
        imagem(
            ui,
            Icone::Check.fonte_publica(),
            quadro.shrink(2.),
            Color32::WHITE,
        );
    } else {
        ui.painter().rect_stroke(
            quadro,
            CornerRadius::same(4),
            Stroke::new(1_f32, BORDA),
            egui::StrokeKind::Inside,
        );
    }
    if resposta.has_focus() {
        anel(ui, quadro.expand(2.), 6.);
    }
    ui.painter().text(
        Pos2::new(texto_x + 32., caixa_topo + 14.),
        egui::Align2::LEFT_CENTER,
        rotulo,
        fonte(12., false),
        FRACO,
    );
}

/// Na régua, "Entrar" e "Configurar" são links (`<a>`) com cara de botão.
fn como_link(ui: &egui::Ui, resposta: &egui::Response) {
    ui.ctx().accesskit_node_builder(resposta.id, |n| {
        n.set_role(egui::accesskit::Role::Link);
    });
}

/// O que foi clicado na grade de outros Agentes. `Configurar` leva a Configurações > Provedores
/// com o Agente (ou a instância, pelo id) selecionado.
#[derive(Clone)]
enum CliqueGrade {
    Ativar(usize),
    Configurar(String),
    Explorar,
}

/// Um item da grade: Agente nativo (com ícone) ou instância sem executável (com a inicial).
struct ItemGrade {
    nome: String,
    icone: Option<egui::ImageSource<'static>>,
    ativado: bool,
    clique: CliqueGrade,
}

/// Instância ativa de "Adicionar Provedor" (casca.47): id, nome de exibição com número
/// ("Codex 2") e o executável que precisa existir para ela virar cartão.
struct InstanciaAtiva {
    id: String,
    /// Id interno do driver (`cursor` para o Grok Build): escolhe o logo do cartão.
    driver: String,
    nome: String,
    executavel: Option<String>,
}

/// Instâncias ativas, na ordem do id. Desligadas ("ativo": false) ficam de fora.
fn instancias_ativas(
    instancias: &std::collections::BTreeMap<String, agentes::Instancia>,
) -> Vec<InstanciaAtiva> {
    let mut vistos: std::collections::BTreeMap<&str, usize> = std::collections::BTreeMap::new();
    if !instancias.is_empty() {
        vistos.insert("codex", 1);
    }
    instancias
        .iter()
        .filter(|(_, i)| i.ativo)
        .map(|(id, i)| {
            let vez = vistos.entry(i.driver.as_str()).or_insert(0);
            *vez += 1;
            let nome = match *vez {
                1 => i.nome_exibicao.clone(),
                n => format!("{} {n}", i.nome_exibicao),
            };
            InstanciaAtiva {
                id: id.clone(),
                driver: i.driver.clone(),
                nome,
                executavel: executavel_da_instancia(i),
            }
        })
        .collect()
}

/// Executável da instância: o caminho configurado ou o padrão do driver. `None` para o Grok
/// Build, que entra pela conta e não tem programa local.
fn executavel_da_instancia(instancia: &agentes::Instancia) -> Option<String> {
    let campo = |chave: &str| {
        instancia
            .config
            .get(chave)
            .and_then(|v| v.as_str())
            .map(str::to_owned)
    };
    match instancia.driver.as_str() {
        "pi" => Some(campo("binaryPath").unwrap_or_else(|| "pi".to_owned())),
        "codex" => Some(campo("binaryPath").unwrap_or_else(|| "codex".to_owned())),
        "acpRegistry" => campo("commandPath").or_else(|| campo("executablePath")),
        _ => None,
    }
}

/// Vira cartão quando o executável existe (ou não há executável a checar).
fn cartao_da_instancia(instancia: &InstanciaAtiva, pasta: Option<&std::path::Path>) -> bool {
    instancia
        .executavel
        .as_deref()
        .is_none_or(|alvo| agentes::achar(pasta, alvo).is_some())
}

/// Inicial do nome num disco cinza: ícone das instâncias, que não têm logo.
fn inicial_no_disco(ui: &egui::Ui, rect: Rect, nome: &str) {
    ui.painter()
        .circle_filled(rect.center(), 9., Color32::from_gray(30));
    ui.painter().text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        nome.chars()
            .next()
            .unwrap_or('?')
            .to_uppercase()
            .to_string(),
        fonte(10., false),
        TEXTO,
    );
}

/// Cartões dos outros Agentes ativados e instalados, abaixo dos principais (casca.32 e
/// casca.34): ícone, nome, o status (`estado`) e o link "Entrar". Devolve a próxima linha e,
/// com "Entrar", o pedido de abrir Configurações > Provedores.
fn cartoes_ativados(
    ui: &mut egui::Ui,
    lista: f32,
    direita: f32,
    topo: f32,
    cartoes: &[usize],
    estado: impl Fn(usize) -> String,
) -> (f32, Option<Acao>) {
    let mut linha = topo;
    let mut pedido = None;
    for &i in cartoes {
        let (nome, icone, _) = &outros()[i];
        imagem(
            ui,
            icone.clone(),
            Rect::from_min_size(Pos2::new(lista + 1., linha + 14.75), Vec2::splat(18.)),
            Color32::WHITE,
        );
        let entrar = medir(ui, "Entrar", fonte(12., false)).x + 16.;
        texto_caixa(
            ui,
            Rect::from_min_max(
                Pos2::new(lista + 32., linha + 4.),
                Pos2::new(direita - entrar - 12., linha + 24.),
            ),
            nome,
            fonte(14., false),
            TEXTO,
        );
        texto(
            ui,
            lista + 32.,
            linha + 33.75,
            &estado(i),
            fonte(12., false),
            FRACO,
        );
        let resposta = botao(
            ui,
            direita,
            linha + 12.25,
            24.,
            7.,
            "Entrar",
            &format!("Entrar: {nome}"),
            12.,
            false,
        );
        como_link(ui, &resposta);
        if resposta.clicked() {
            pedido = Some(Acao::Provedores((*nome).to_owned()));
        }
        linha += LINHA_AGENTE;
    }
    (linha, pedido)
}

/// Cartões das instâncias ativas criadas em "Adicionar Provedor" (casca.47): nome, "Não
/// autenticado" e "Entrar", que abre Configurações > Provedores com a instância. Como na régua,
/// o nome ganha número a partir da segunda instância do mesmo driver ("Codex 2"); o "Codex"
/// nativo conta como a primeira.
fn cartoes_instancias(
    ui: &mut egui::Ui,
    lista: f32,
    direita: f32,
    topo: f32,
    instancias: &[&InstanciaAtiva],
) -> (f32, Option<Acao>) {
    let mut linha = topo;
    let mut pedido = None;
    for instancia in instancias {
        let nome = instancia.nome.clone();
        let icone = Rect::from_min_size(Pos2::new(lista + 1., linha + 14.75), Vec2::splat(18.));
        // Instância do Grok Build (`cursor`): logo do Agente; as outras, inicial no disco.
        match icone_do_agente("Grok Build").filter(|_| instancia.driver == "cursor") {
            Some(logo) => imagem(ui, logo, icone, Color32::WHITE),
            None => inicial_no_disco(ui, icone, &nome),
        }
        let entrar = medir(ui, "Entrar", fonte(12., false)).x + 16.;
        texto_caixa(
            ui,
            Rect::from_min_max(
                Pos2::new(lista + 32., linha + 4.),
                Pos2::new(direita - entrar - 12., linha + 24.),
            ),
            &nome,
            fonte(14., false),
            TEXTO,
        );
        texto(
            ui,
            lista + 32.,
            linha + 33.75,
            "Não autenticado",
            fonte(12., false),
            FRACO,
        );
        let resposta = botao(
            ui,
            direita,
            linha + 12.25,
            24.,
            7.,
            "Entrar",
            &format!("Entrar: {nome}"),
            12.,
            false,
        );
        como_link(ui, &resposta);
        if resposta.clicked() {
            pedido = Some(Acao::Provedores(instancia.id.clone()));
        }
        linha += LINHA_AGENTE;
    }
    (linha, pedido)
}

/// Grade dos outros Agentes em duas colunas e a linha do Registro ACP. Ativado sem executável
/// mostra "Configurar" no lugar de "Ativar".
fn grade(
    ui: &mut egui::Ui,
    lista: f32,
    direita: f32,
    topo: f32,
    itens: &[ItemGrade],
) -> (f32, Option<CliqueGrade>) {
    let coluna = (direita - lista - 32.) / 2.;
    let mut clique = None;
    // Botão desenhado logo antes do atual: para onde o foco vai ao ativar o atual.
    let mut anterior: Option<egui::Id> = None;
    for (posicao, item) in itens.iter().enumerate() {
        let nome = item.nome.as_str();
        #[expect(clippy::cast_precision_loss, reason = "Poucos itens na grade.")]
        let (linha, col) = ((posicao / 2) as f32, (posicao % 2) as f32);
        let esquerda = lista + col * (coluna + 32.);
        let y = topo + linha * LINHA_EXTRA;
        let logo = Rect::from_min_size(Pos2::new(esquerda + 2., y + 10.5), Vec2::splat(16.));
        match &item.icone {
            Some(icone) => imagem(ui, icone.clone(), logo, Color32::WHITE),
            None => inicial_no_disco(ui, logo, nome),
        }
        texto(ui, esquerda + 32., y + 18., nome, fonte(14., false), TEXTO);
        let rotulo = if item.ativado { "Configurar" } else { "Ativar" };
        let resposta = botao(
            ui,
            esquerda + coluna,
            y + 6.5,
            24.,
            7.,
            rotulo,
            &format!("{rotulo}: {nome}"),
            12.,
            false,
        );
        if item.ativado {
            como_link(ui, &resposta);
        }
        if resposta.clicked() {
            clique = Some(item.clique.clone());
            if let (CliqueGrade::Ativar(_), Some(id)) = (&item.clique, anterior) {
                // Ativar troca o botão por um link (outro elemento): na régua o foco se perde
                // e o Tab seguinte cai no próximo da grade (casca.35). Aqui o foco vai ao anterior,
                // sem anel, e o Tab segue dele.
                ui.memory_mut(|m| m.request_focus(id));
                foco_sem_anel(ui.ctx(), id);
            }
        }
        anterior = Some(resposta.id);
    }
    #[expect(clippy::cast_precision_loss, reason = "Seis Agentes.")]
    let y = topo + itens.len().div_ceil(2) as f32 * LINHA_EXTRA;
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
    if botao(
        ui,
        direita,
        y + 6.,
        24.,
        7.,
        "Explorar",
        "Explorar",
        12.,
        false,
    )
    .clicked()
    {
        clique = Some(CliqueGrade::Explorar);
    }
    (y + LINHA_EXTRA, clique)
}

/// "Passo 2 de 2" e a barra de progresso de dois segmentos, centrados em `centro_y`.
fn progresso(ui: &mut egui::Ui, x: f32, centro_y: f32, total: u8, atual: u8) {
    let rotulo = format!("Passo {atual} de {total}");
    let largura = texto_linha(ui, x, centro_y, &rotulo, fonte(12., false), FRACO, 19.5)
        .rect
        .width();
    let inicio = x + largura + 12.;
    // Feito, atual e, no Antigravity, o passo do código ainda por vir.
    for i in 0..total {
        let cor = match (i + 1).cmp(&atual) {
            std::cmp::Ordering::Less => SEGMENTO_FEITO,
            std::cmp::Ordering::Equal => TEXTO,
            std::cmp::Ordering::Greater => SEGMENTO_FUTURO,
        };
        let esquerda = inicio + f32::from(i) * 18.;
        ui.painter().rect_filled(
            Rect::from_min_size(Pos2::new(esquerda, centro_y - 1.), vec2(16., 2.)),
            CornerRadius::same(1),
            cor,
        );
    }
}

/// Subtítulo do Agente pronto: check e "Pronto" em verde.
fn linha_pronta(ui: &mut egui::Ui, lista: f32, linha: f32, conta: Option<&str>) {
    imagem(
        ui,
        Icone::Check.fonte_publica(),
        Rect::from_min_size(Pos2::new(lista + 32., linha + 26.75), Vec2::splat(14.)),
        CONCLUIDO,
    );
    let pronto = texto_linha(
        ui,
        lista + 52.,
        linha + 33.75,
        "Pronto",
        fonte(12., false),
        CONCLUIDO,
        caixa(12.),
    );
    if let Some(conta) = conta {
        texto(
            ui,
            pronto.rect.right() + 6.,
            linha + 33.75,
            &format!("· {conta}"),
            fonte(12., false),
            FRACO,
        );
    }
}

/// O que o usuário pediu no passo de login.
#[derive(Clone, Copy, PartialEq, Eq)]
enum AcaoPasso {
    Abrir,
    AbrirDeNovo,
    Copiar,
    Outras,
    Recomecar,
    Metodo(Metodo),
    /// "Concluir" do formulário da chave de API.
    EnviarChave,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tipo {
    Primario,
    Secundario,
    Link,
}

/// Linha de ações do passo, da esquerda para a direita com 12 px entre elas.
fn acoes(
    ui: &mut egui::Ui,
    x: f32,
    topo: f32,
    itens: &[(Tipo, String, AcaoPasso)],
    icone_copiar: Icone,
) -> Option<AcaoPasso> {
    let mut esquerda = x;
    let mut escolhida = None;
    for &(tipo, ref rotulo, acao) in itens {
        let resposta = if tipo == Tipo::Link {
            link(ui, Pos2::new(esquerda, topo + 2.), rotulo)
        } else if acao == AcaoPasso::Copiar {
            botao_icone(ui, esquerda, topo, icone_copiar, rotulo)
        } else {
            let largura = medir(ui, rotulo, fonte(12., false)).x + 16.;
            botao(
                ui,
                esquerda + largura,
                topo,
                24.,
                7.,
                rotulo,
                rotulo,
                12.,
                tipo == Tipo::Primario,
            )
        };
        if resposta.clicked() {
            escolhida = Some(acao);
        }
        esquerda = resposta.rect.right() + 12.;
    }
    escolhida
}

/// Link sem moldura de 14 px, cinza, com a caixa de linha de 20 px.
fn link(ui: &mut egui::Ui, canto: Pos2, rotulo: &str) -> egui::Response {
    let rect = Rect::from_min_size(canto, vec2(medir(ui, rotulo, fonte(14., false)).x, 20.));
    let resposta = ui
        .interact(rect, ui.id().with(("link", rotulo)), Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    resposta.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, rotulo));
    ui.painter().text(
        rect.left_center(),
        egui::Align2::LEFT_CENTER,
        rotulo,
        fonte(14., false),
        FRACO,
    );
    if resposta.has_focus() {
        anel(ui, rect.expand(2.), 4.);
    }
    resposta
}

/// Parágrafo cinza de 14/20 px que quebra na largura `largura`.
fn paragrafo(ui: &mut egui::Ui, canto: Pos2, largura: f32, conteudo: String) -> f32 {
    let job = egui::text::LayoutJob {
        wrap: egui::text::TextWrapping {
            max_width: largura,
            ..Default::default()
        },
        ..egui::text::LayoutJob::single_section(
            conteudo,
            egui::TextFormat {
                line_height: Some(20.),
                ..egui::TextFormat::simple(fonte(14., false), FRACO)
            },
        )
    };
    let tamanho = ui.fonts_mut(|f| f.layout_job(job.clone())).size();
    // Layout à esquerda: com o `put`, o layout centrado alinharia e justificaria cada linha.
    ui.scope_builder(
        egui::UiBuilder::new()
            .max_rect(Rect::from_min_size(canto, vec2(largura, tamanho.y)))
            .layout(egui::Layout::top_down(egui::Align::Min)),
        |ui| ui.add(egui::Label::new(job).selectable(false).wrap()),
    );
    tamanho.y
}

/// Textos e ações do passo de login em cada fase.
struct Conteudo {
    titulo: String,
    explicacao: String,
    itens: Vec<(Tipo, String, AcaoPasso)>,
    /// Segunda linha de ações: as "Outras formas de entrar".
    metodos: Vec<(Tipo, String, AcaoPasso)>,
    erro: bool,
}

/// O que o passo de login mostra: fase do processo, domínio do método e "Outras formas".
#[derive(Clone, Copy)]
struct Vista<'a> {
    fase: Option<&'a Fase>,
    login: &'a str,
    parado: bool,
    outras_abertas: bool,
    metodo: Option<Metodo>,
}

fn conteudo_passo(agente: &Agente, vista: Vista<'_>) -> Conteudo {
    if vista.metodo == Some(Metodo::ChaveApi) {
        // Como na régua (casca.20): o link "Outras formas de entrar" dá lugar, na mesma linha, a
        // "ChatGPT account" e "Usar um terminal" quando abertas.
        let mut metodos = Vec::new();
        let mut itens = vec![(
            Tipo::Link,
            "Outras formas de entrar".to_owned(),
            AcaoPasso::Outras,
        )];
        if vista.outras_abertas {
            itens.clear();
            metodos = vec![
                (
                    Tipo::Secundario,
                    "ChatGPT account".to_owned(),
                    AcaoPasso::Metodo(Metodo::Conta),
                ),
                (
                    Tipo::Secundario,
                    "Usar um terminal".to_owned(),
                    AcaoPasso::Metodo(Metodo::Terminal),
                ),
            ];
        }
        return Conteudo {
            titulo: format!("Entrar no {}", agente.nome),
            explicacao: String::new(),
            itens,
            metodos,
            erro: false,
        };
    }
    let mut conteudo = if vista.parado {
        interrompido(agente)
    } else {
        conteudo_fase(agente, vista)
    };
    let outras = |c: &mut Conteudo| c.itens.retain(|(_, _, a)| *a != AcaoPasso::Outras);
    if agente.outras.is_empty() {
        outras(&mut conteudo);
    } else if vista.outras_abertas {
        outras(&mut conteudo);
        conteudo.metodos = agente
            .outras
            .iter()
            .map(|&(rotulo, metodo)| {
                (
                    Tipo::Secundario,
                    rotulo.to_owned(),
                    AcaoPasso::Metodo(metodo),
                )
            })
            .collect();
    }
    // Antigravity com a página do Google "aberta" (casca.30): a régua dá o passo 2 por
    // concluído, mostra a falha ao abrir em cinza e só "Copiar link".
    if pagina_do_codigo_aberta(agente, vista) {
        FALHA_AO_ABRIR.clone_into(&mut conteudo.explicacao);
        conteudo.itens.retain(|(_, _, a)| *a == AcaoPasso::Copiar);
    }
    conteudo
}

/// O Agente devolve um código e a página de login já abriu: o passo 3 está ativo.
fn pagina_do_codigo_aberta(agente: &Agente, vista: Vista<'_>) -> bool {
    agente.codigo
        && !vista.parado
        && matches!(vista.fase, Some(Fase::Aguardando { aberto: true, .. }))
}

/// Login interrompido ao abrir o terminal.
fn interrompido(agente: &Agente) -> Conteudo {
    Conteudo {
        titulo: format!("Entrar no {}", agente.nome),
        explicacao: "Login interrompido.".to_owned(),
        itens: vec![
            (Tipo::Primario, "Recomeçar".to_owned(), AcaoPasso::Recomecar),
            (
                Tipo::Link,
                "Outras formas de entrar".to_owned(),
                AcaoPasso::Outras,
            ),
        ],
        metodos: Vec::new(),
        erro: false,
    }
}

fn conteudo_fase(agente: &Agente, vista: Vista<'_>) -> Conteudo {
    let login = vista.login;
    let fase = vista.fase;
    let abrir = format!("Abrir {login}");
    let (titulo, explicacao, itens, erro) = match fase {
        Some(Fase::Falhou) => (
            format!("Entrar no {}", agente.nome),
            format!(
                "O login no {} não foi concluído. Comece de novo.",
                agente.nome
            ),
            vec![
                (Tipo::Primario, "Recomeçar".to_owned(), AcaoPasso::Recomecar),
                (
                    Tipo::Link,
                    "Outras formas de entrar".to_owned(),
                    AcaoPasso::Outras,
                ),
            ],
            false,
        ),
        Some(Fase::Aguardando { aberto: true, .. }) => (
            format!("Entrar em {login}"),
            format!("Termine de entrar em {login}. Esta página atualiza quando você terminar."),
            vec![
                (
                    Tipo::Link,
                    "Abrir de novo".to_owned(),
                    AcaoPasso::AbrirDeNovo,
                ),
                (
                    Tipo::Secundario,
                    "Copiar link".to_owned(),
                    AcaoPasso::Copiar,
                ),
                (
                    Tipo::Link,
                    "Outras formas de entrar".to_owned(),
                    AcaoPasso::Outras,
                ),
            ],
            false,
        ),
        Some(Fase::Aguardando { aberto: false, .. }) => (
            format!("Entrar em {login}"),
            format!("Isto abre {login} numa nova aba. Entre com sua conta e volte aqui."),
            vec![
                (Tipo::Primario, abrir, AcaoPasso::AbrirDeNovo),
                (
                    Tipo::Secundario,
                    "Copiar link".to_owned(),
                    AcaoPasso::Copiar,
                ),
                (
                    Tipo::Link,
                    "Outras formas de entrar".to_owned(),
                    AcaoPasso::Outras,
                ),
            ],
            true,
        ),
        _ => (
            format!("Entrar em {login}"),
            format!("Isto abre {login} numa nova aba. Entre com sua conta e volte aqui."),
            vec![
                (Tipo::Primario, abrir, AcaoPasso::Abrir),
                (
                    Tipo::Link,
                    "Outras formas de entrar".to_owned(),
                    AcaoPasso::Outras,
                ),
            ],
            false,
        ),
    };
    Conteudo {
        titulo,
        explicacao,
        itens,
        metodos: Vec::new(),
        erro,
    }
}

/// Lista numerada do cartão em andamento: instalado e entrar na conta. Devolve a ação pedida
/// e o fim da lista.
#[allow(clippy::too_many_arguments)] // espelha a régua: cada argumento é um dado da tela
fn passos(
    ui: &mut egui::Ui,
    lista: f32,
    direita: f32,
    topo: f32,
    agente: &Agente,
    versao: Option<&str>,
    vista: Vista<'_>,
    chave: Option<&mut String>,
) -> (Option<AcaoPasso>, f32) {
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
    if agente.codigo && matches!(vista.fase, Some(Fase::Aguardando { aberto: true, .. })) {
        // Página do Google aberta: o passo 2 está feito e a vez é do código.
        imagem(
            ui,
            Icone::Check.fonte_publica(),
            Rect::from_min_size(Pos2::new(lista + 3., passo + 3.), Vec2::splat(14.)),
            CONCLUIDO,
        );
    } else {
        selo_atual(ui, Pos2::new(lista, passo), "2");
    }
    let largura = direita - texto_x;
    let Conteudo {
        titulo,
        explicacao,
        itens,
        metodos,
        erro,
    } = conteudo_passo(agente, vista);
    // Na régua, o "Copiar link" do passo concluído (casca.30) leva o check.
    let icone_copiar = if pagina_do_codigo_aberta(agente, vista) {
        Icone::Check
    } else {
        Icone::Copiar
    };
    texto_linha(
        ui,
        texto_x,
        passo + 10.,
        &titulo,
        fonte(14., false),
        TEXTO,
        20.,
    );
    if let Some(campo) = chave {
        return passo_chave(ui, texto_x, passo, direita, campo, &itens, &metodos);
    }
    // Como na régua, as ações vêm 8 px abaixo do parágrafo, que quebra conforme o idioma.
    let linha_acoes =
        passo + 22. + paragrafo(ui, Pos2::new(texto_x, passo + 22.), largura, explicacao) + 8.;
    let mut fim = linha_acoes + 24.;
    let mut acao = acoes(ui, texto_x, linha_acoes, &itens, icone_copiar);
    if !metodos.is_empty() {
        acao = acao.or(acoes(
            ui,
            texto_x,
            linha_acoes + 32.,
            &metodos,
            icone_copiar,
        ));
        fim += 32.;
    }
    if erro {
        let aviso = texto_linha(
            ui,
            texto_x,
            linha_acoes + 36.,
            FALHA_AO_ABRIR,
            fonte(12., false),
            ERRO,
            16.,
        );
        // Como na régua, leitores de tela anunciam a falha (`role="alert"`).
        ui.ctx().accesskit_node_builder(aviso.id, |n| {
            n.set_role(egui::accesskit::Role::Alert);
            n.set_label(FALHA_AO_ABRIR);
        });
        fim = fim.max(linha_acoes + 44.);
    }
    (acao, fim)
}

/// Passo da chave de API (casca.20): rótulo, campo de senha de 518 px com borda branca a 8%,
/// "Concluir" secundário de 28 px e "Outras formas de entrar" 16 px abaixo, como na régua.
/// Devolve a ação escolhida e o fim do passo.
fn passo_chave(
    ui: &mut egui::Ui,
    texto_x: f32,
    passo: f32,
    direita: f32,
    campo: &mut String,
    itens: &[(Tipo, String, AcaoPasso)],
    metodos: &[(Tipo, String, AcaoPasso)],
) -> (Option<AcaoPasso>, f32) {
    const ROTULO: &str = "Chave de API da OpenAI";
    // O rótulo da régua envolve o campo: caixa de 53 px que começa 28 px abaixo do passo.
    ui.put(
        Rect::from_min_size(
            Pos2::new(texto_x, passo + 28.),
            vec2(direita - texto_x, 53.),
        ),
        egui::Label::new(
            egui::RichText::new(ROTULO)
                .font(fonte(14., false))
                .color(TEXTO),
        )
        .selectable(false),
    );
    let moldura = Rect::from_min_max(
        Pos2::new(texto_x + 1., passo + 54.),
        Pos2::new(direita - 1., passo + 80.),
    );
    let resposta = ui.put(
        moldura.shrink(1.),
        egui::TextEdit::singleline(campo)
            .password(true)
            .frame(false)
            .margin(vec2(9., 0.))
            .vertical_align(egui::Align::Center)
            .font(fonte(14., false))
            .text_color(TEXTO)
            .desired_width(f32::INFINITY),
    );
    // Borda branca a 8%; com o foco, o anel primário de 2 px, como nos demais controles.
    let (cor, espessura) = if resposta.has_focus() {
        (PRIMARIA, 2_f32)
    } else {
        (Color32::from_white_alpha(20), 1_f32)
    };
    ui.painter().rect_stroke(
        moldura,
        CornerRadius::same(8),
        Stroke::new(espessura, cor),
        egui::StrokeKind::Inside,
    );
    // O nome do campo é distinto do rótulo visível, como em "Campo: Rótulo" (casca.47).
    let campo_nome = format!("Campo: {ROTULO}");
    ui.ctx()
        .accesskit_node_builder(resposta.id, |n| n.set_label(campo_nome.as_str()));
    let largura_concluir = medir(ui, "Concluir", fonte(14., false)).x + 2. * 9. + 2.;
    let concluir = botao(
        ui,
        texto_x + largura_concluir,
        passo + 89.,
        28.,
        9.,
        "Concluir",
        "Concluir",
        14.,
        false,
    );
    // Uma linha só: o link ou, abertas as formas, os métodos que o substituem.
    let linha_links = passo + 131.;
    let fila = if metodos.is_empty() { itens } else { metodos };
    let mut acao = acoes(ui, texto_x, linha_links, fila, Icone::Copiar);
    let fim = linha_links + 24.;
    if concluir.clicked() {
        acao = Some(AcaoPasso::EnviarChave);
    }
    (acao, fim)
}

/// "Concluir" da chave de API: entrega a chave ao `<executável> login --with-api-key` pela
/// entrada padrão, numa thread, para a tela não esperar o Agente. A chave não vai na linha de
/// comando.
fn enviar_chave(pasta: Option<&std::path::Path>, agente: &Agente, chave: String) {
    use std::io::Write as _;
    let executavel = login_agente::executavel(pasta, agente.executavel);
    let mut argumentos: Vec<String> = agente.entrar.iter().map(|&a| a.to_owned()).collect();
    argumentos.push("--with-api-key".to_owned());
    std::thread::spawn(move || {
        let filho = std::process::Command::new(executavel)
            .args(&argumentos)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn();
        if let Ok(mut filho) = filho {
            if let Some(mut entrada) = filho.stdin.take() {
                let _ = writeln!(entrada, "{chave}");
            }
            let _ = filho.wait();
        }
    });
}

/// Selo branco com o número do passo atual.
fn selo_atual(ui: &egui::Ui, canto: Pos2, numero: &str) {
    let selo = Rect::from_min_size(canto, Vec2::splat(20.));
    ui.painter().circle_filled(selo.center(), 10., TEXTO);
    ui.painter().text(
        selo.center(),
        egui::Align2::CENTER_CENTER,
        numero,
        fonte(12., true),
        FUNDO,
    );
}

fn estado_falhou(instalacao: Option<&login_agente::Instalacao>) -> bool {
    instalacao.is_some_and(|i| i.estado() == EstadoInstalacao::Falhou)
}

/// Passo 1 ativo: "Instalar …", o instalador em andamento (ou a falha) e o comando.
fn passo_um_instalando(
    ui: &mut egui::Ui,
    lista: f32,
    direita: f32,
    topo: f32,
    agente: &Agente,
    falhou: bool,
) -> f32 {
    let texto_x = lista + 32.;
    selo_atual(ui, Pos2::new(lista, topo), "1");
    texto_linha(
        ui,
        texto_x,
        topo + 10.,
        &format!("Instalar {}", agente.nome),
        fonte(14., false),
        TEXTO,
        20.,
    );
    let explicacao = if falhou {
        "Não foi possível instalar. Rode o comando num terminal e volte aqui."
    } else {
        "Iniciando o instalador oficial…"
    };
    let largura = direita - texto_x;
    let altura = paragrafo(
        ui,
        Pos2::new(texto_x, topo + 22.),
        largura,
        explicacao.to_owned(),
    );
    let linha = topo + 22. + altura + 8.;
    let chave = egui::Id::new("primeira_mostrar_comando");
    let mut mostrar = ui.data(|d| d.get_temp::<bool>(chave)).unwrap_or(false) || falhou;
    let rotulo = if mostrar {
        "Ocultar comando"
    } else {
        "Mostrar comando"
    };
    let largura_botao = medir(ui, rotulo, fonte(12., false)).x + 16.;
    if botao(
        ui,
        texto_x + largura_botao,
        linha,
        24.,
        7.,
        rotulo,
        rotulo,
        12.,
        false,
    )
    .clicked()
    {
        mostrar = !mostrar;
        ui.data_mut(|d| d.insert_temp(chave, mostrar));
    }
    let mut fim = linha + 24.;
    if mostrar && let Some(comando) = agente.instalador {
        texto_linha(
            ui,
            texto_x,
            fim + 8. + 10.,
            &format!("$ {comando}"),
            FontId::monospace(12.),
            TEXTO,
            20.,
        );
        fim += 28.;
    }
    fim + 12.
}

/// Passos 1 e 2 enquanto o Agente instala (`instalado` vazio) ou o login prepara o link.
fn passo_instalar(
    ui: &mut egui::Ui,
    lista: f32,
    direita: f32,
    topo: f32,
    agente: &Agente,
    instalado: Option<&str>,
    falhou: bool,
) -> f32 {
    let texto_x = lista + 32.;
    let passo2 = if let Some(versao) = instalado {
        imagem(
            ui,
            Icone::Check.fonte_publica(),
            Rect::from_min_size(Pos2::new(lista + 3., topo + 7.), Vec2::splat(14.)),
            CONCLUIDO,
        );
        texto(
            ui,
            texto_x,
            topo + 14.,
            &format!("Instalado · {versao}"),
            fonte(14., false),
            TEXTO,
        );
        topo + 36.
    } else {
        passo_um_instalando(ui, lista, direita, topo, agente, falhou)
    };
    // Passo 2: apagado durante a instalação; depois, à espera do link.
    let rotulo = format!("Entrar no {}", agente.nome);
    if instalado.is_some() {
        selo_atual(ui, Pos2::new(lista, passo2), "2");
        texto_linha(
            ui,
            texto_x,
            passo2 + 10.,
            &rotulo,
            fonte(14., false),
            TEXTO,
            20.,
        );
        let altura = paragrafo(
            ui,
            Pos2::new(texto_x, passo2 + 22.),
            direita - texto_x,
            "Preparando a página de login…".to_owned(),
        );
        return passo2 + 22. + altura;
    }
    let selo = Rect::from_min_size(Pos2::new(lista, passo2), Vec2::splat(20.));
    ui.painter()
        .circle(selo.center(), 9.5, FUNDO, Stroke::new(1_f32, SELO_APAGADO));
    ui.painter().text(
        selo.center(),
        egui::Align2::CENTER_CENTER,
        "2",
        fonte(12., false),
        NUMERO_APAGADO,
    );
    texto_linha(
        ui,
        texto_x,
        passo2 + 10.,
        &rotulo,
        fonte(14., false),
        PASSO_APAGADO,
        20.,
    );
    passo2 + 20.
}

/// Passo 3 do Antigravity: apagado até a página do Google abrir; depois, o campo do código
/// e "Concluir" (`campo` presente). Devolve se o código foi enviado e o fim do passo.
fn passo_do_codigo(
    ui: &mut egui::Ui,
    lista: f32,
    topo: f32,
    agente: &Agente,
    campo: Option<&mut String>,
) -> (bool, f32) {
    let texto_x = lista + 32.;
    let Some(codigo) = campo else {
        let selo = Rect::from_min_size(Pos2::new(lista, topo), Vec2::splat(20.));
        ui.painter()
            .circle(selo.center(), 9.5, FUNDO, Stroke::new(1_f32, SELO_APAGADO));
        ui.painter().text(
            selo.center(),
            egui::Align2::CENTER_CENTER,
            "3",
            fonte(12., false),
            NUMERO_APAGADO,
        );
        texto_linha(
            ui,
            texto_x,
            topo + 10.,
            "Colar o código",
            fonte(14., false),
            PASSO_APAGADO,
            20.,
        );
        return (false, topo + 20.);
    };
    selo_atual(ui, Pos2::new(lista, topo), "3");
    texto_linha(
        ui,
        texto_x,
        topo + 10.,
        "Colar o código",
        fonte(14., false),
        TEXTO,
        20.,
    );
    let explicacao = format!(
        "{} mostra um código quando você terminar. Cole aqui.",
        agente.login
    );
    let linha = topo
        + 22.
        + texto_linha(
            ui,
            texto_x,
            topo + 32.,
            &explicacao,
            fonte(14., false),
            FRACO,
            20.,
        )
        .rect
        .height()
        + 8.;
    // Formulário de 448 px: campo com moldura e "Concluir" primário de 28 px, 8 px à direita.
    let direita = texto_x + FORMULARIO_CODIGO;
    let largura_concluir = medir(ui, "Concluir", fonte(14., false)).x + 2. * 9. + 2.;
    let moldura = Rect::from_min_max(
        Pos2::new(texto_x, linha),
        Pos2::new(direita - largura_concluir - 8., linha + 28.),
    );
    ui.painter()
        .rect_filled(moldura, CornerRadius::same(8), CAMPO_FUNDO);
    ui.painter().rect_stroke(
        moldura,
        CornerRadius::same(8),
        Stroke::new(1_f32, CAMPO_BORDA),
        egui::StrokeKind::Inside,
    );
    let rotulo = format!("Código de {}", agente.login);
    let resposta = ui.put(
        moldura.shrink(1.),
        egui::TextEdit::singleline(codigo)
            .frame(false)
            .margin(vec2(9., 0.))
            .vertical_align(egui::Align::Center)
            .font(fonte(14., false))
            .text_color(TEXTO)
            .hint_text(egui::RichText::new(&rotulo).color(FRACO))
            .desired_width(f32::INFINITY),
    );
    ui.ctx()
        .accesskit_node_builder(resposta.id, |n| n.set_label(rotulo.as_str()));
    let enter = resposta.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
    let preenchido = !codigo.trim().is_empty();
    let concluir = ui
        .add_enabled_ui(preenchido, |ui| {
            botao(
                ui, direita, linha, 28., 9., "Concluir", "Concluir", 14., true,
            )
        })
        .inner;
    (preenchido && (enter || concluir.clicked()), linha + 28.)
}

/// Bytes que uma tecla ou texto do egui envia ao terminal.
fn bytes_do_evento(evento: &egui::Event) -> Option<Vec<u8>> {
    use egui::Key;
    match evento {
        egui::Event::Text(t) | egui::Event::Paste(t) => Some(t.as_bytes().to_vec()),
        egui::Event::Key {
            key,
            pressed: true,
            modifiers,
            ..
        } => {
            let seq: &[u8] = match key {
                Key::C if modifiers.ctrl => b"\x03",
                Key::D if modifiers.ctrl => b"\x04",
                Key::Enter => b"\r",
                Key::Backspace => b"\x7f",
                Key::Tab => b"\t",
                Key::Escape => b"\x1b",
                Key::ArrowUp => b"\x1b[A",
                Key::ArrowDown => b"\x1b[B",
                Key::ArrowRight => b"\x1b[C",
                Key::ArrowLeft => b"\x1b[D",
                _ => return None,
            };
            Some(seq.to_vec())
        }
        _ => None,
    }
}

/// Lê a versão do Agente instalado sem travar a tela (`<executável> --version`).
fn ler_versao(
    ctx: &egui::Context,
    versoes: &Arc<Mutex<[Option<String>; 3]>>,
    i: usize,
    executavel: PathBuf,
) {
    let (ctx, versoes) = (ctx.clone(), Arc::clone(versoes));
    std::thread::spawn(move || {
        let versao = login_agente::versao(&executavel);
        if let Ok(mut v) = versoes.lock() {
            v[i] = versao;
        }
        ctx.request_repaint();
    });
}
