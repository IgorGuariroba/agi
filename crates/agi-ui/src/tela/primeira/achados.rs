//! "Encontrar meus projetos" (casca.40–45): lê o histórico do Claude Code e do Codex numa
//! thread, mostra os achados agrupados pelo remoto git e importa os marcados como Projetos.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver};
use std::time::SystemTime;

use eframe::egui;
use egui::{Color32, CornerRadius, FontId, Pos2, Rect, Sense, Stroke, Vec2, vec2};

use super::super::historico::{self, Achado, Origem};
use super::{
    Acao, BORDA, FRACO, Icone, LINHA, PRIMARIA, TEXTO, anel, botao, fonte, imagem, medir,
    texto_linha,
};

/// Linhas de repositório, cabeçalho de "Outras pastas" e linhas de pasta (casca.41–42).
const LINHA_REPO: f32 = 34.;
const CABECALHO: f32 = 32.;
const LINHA_PASTA: f32 = 28.;
/// Altura máxima da lista antes de rolar (a régua não mostrou o limite com 3 pastas).
const LISTA_MAXIMA: f32 = 340.;
/// Do topo da faixa até a lista (casca.41: lista em y=464 com a faixa em 388,2).
const ATE_LISTA: f32 = 75.8;
/// Colunas à direita, medidas da borda direita da seção.
const FIM_CAMINHO: f32 = 190.4;
const ICONE_CLAUDE: f32 = 146.;
const ICONE_CODEX: f32 = 126.;
const FIM_SESSOES: f32 = 54.;
const FIM_TEMPO: f32 = 14.;

#[derive(Debug)]
enum Fase {
    Inicio,
    Buscando(Receiver<Vec<Achado>>),
    Achados(Vec<Achado>),
}

#[derive(Debug)]
pub(in crate::tela) struct Busca {
    fase: Fase,
    revisar: bool,
    outras: bool,
    marcados: BTreeSet<usize>,
    rolagem: f32,
}

impl Default for Busca {
    fn default() -> Self {
        Self {
            fase: Fase::Inicio,
            revisar: false,
            outras: false,
            marcados: BTreeSet::new(),
            rolagem: 0.,
        }
    }
}

impl Busca {
    /// Começa a leitura do histórico em `home`, sem travar a tela.
    pub(super) fn iniciar(&mut self, ctx: &egui::Context, home: PathBuf) {
        let (tx, rx) = mpsc::channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(historico::achar(&home));
            ctx.request_repaint();
        });
        self.fase = Fase::Buscando(rx);
    }

    /// `None` antes do clique e durante a leitura; depois, os achados.
    pub(super) fn achados(&mut self) -> Option<&[Achado]> {
        if let Fase::Buscando(rx) = &self.fase
            && let Ok(lista) = rx.try_recv()
        {
            self.fase = Fase::Achados(lista);
        }
        match &self.fase {
            Fase::Achados(lista) => Some(lista),
            _ => None,
        }
    }

    pub(super) fn buscando(&self) -> bool {
        matches!(self.fase, Fase::Buscando(_))
    }
}

/// Pasta de onde ler o histórico: a dos testes ou o HOME do usuário.
pub(super) fn home(teste: Option<&Path>) -> Option<PathBuf> {
    teste
        .map(Path::to_path_buf)
        .or_else(|| std::env::var_os("HOME").map(PathBuf::from))
}

fn plural(n: usize, um: &str, varios: &str) -> String {
    if n == 1 {
        format!("1 {um}")
    } else {
        format!("{n} {varios}")
    }
}

/// Faixa com os achados (casca.40–43). `topo` é o topo da faixa; devolve a ação do rodapé.
#[expect(
    clippy::too_many_lines,
    reason = "Uma faixa medida da régua, de cima a baixo."
)]
pub(super) fn faixa(
    ui: &mut egui::Ui,
    x: f32,
    lista_x: f32,
    direita: f32,
    topo: f32,
    busca: &mut Busca,
) -> Option<Acao> {
    let achados: Vec<Achado> = busca.achados().map_or_else(Vec::new, <[Achado]>::to_vec);
    let total = achados.len();
    let marcados = busca.marcados.len();
    let texto_x = lista_x + 32.;

    // Caixa geral: marca ou desmarca tudo.
    let geral = Rect::from_min_size(Pos2::new(lista_x + 2., topo + 14.), Vec2::splat(16.));
    if caixa(
        ui,
        geral,
        "Marcar todos os Projetos",
        marcados == total,
        true,
    )
    .clicked()
    {
        alternar_todos(busca, total);
    }
    let titulo = if marcados == 0 {
        "Importar Projetos e suas Threads".to_owned()
    } else {
        format!(
            "Importar {} e suas Threads",
            plural(marcados, "Projeto", "Projetos")
        )
    };
    texto_linha(
        ui,
        texto_x,
        topo + 14.,
        &titulo,
        fonte(14., false),
        TEXTO,
        20.,
    );
    texto_linha(
        ui,
        texto_x,
        topo + 32.,
        "Do seu histórico do Claude Code e do Codex",
        fonte(12., false),
        FRACO,
        16.,
    );
    let (rotulo, seta) = if busca.revisar {
        ("Ocultar".to_owned(), Icone::SetaCima)
    } else if total == 1 {
        ("Revisar 1".to_owned(), Icone::SetaBaixo)
    } else {
        (format!("Revisar os {total}"), Icone::SetaBaixo)
    };
    if fantasma_seta(ui, direita, topo + 10., &rotulo, seta).clicked() {
        busca.revisar = !busca.revisar;
    }

    let mut fim_conteudo = topo + 44.;
    if busca.revisar {
        let contagem = format!("{marcados} de {total} selecionados");
        let no = texto_linha(
            ui,
            lista_x + 2.,
            topo + 60.,
            &contagem,
            fonte(12., false),
            FRACO,
            16.,
        );
        ui.ctx().accesskit_node_builder(no.id, |n| {
            n.set_role(egui::accesskit::Role::Status);
            n.set_label(contagem.clone());
        });
        let nenhum = fantasma(
            ui,
            direita - 2.,
            topo + 48.,
            "Desmarcar todos",
            marcados > 0,
        );
        let todos = fantasma(
            ui,
            nenhum.rect.left() - 4.,
            topo + 48.,
            "Marcar todos",
            marcados < total,
        );
        if nenhum.clicked() {
            busca.marcados.clear();
        }
        if todos.clicked() {
            busca.marcados = (0..total).collect();
        }
        let topo_lista = topo + ATE_LISTA;
        let altura = lista(ui, lista_x, direita, topo_lista, &achados, busca);
        fim_conteudo = topo_lista + altura;
    }
    let linha2 = fim_conteudo + 16.5;
    ui.painter()
        .hline(x..=direita, linha2, Stroke::new(1_f32, LINHA));
    let rotulo = if marcados == 0 {
        "Iniciar".to_owned()
    } else {
        format!(
            "Importar {} e começar",
            plural(marcados, "Projeto", "Projetos")
        )
    };
    let iniciar = botao(
        ui,
        direita,
        linha2 + 24.5,
        32.,
        11.,
        &rotulo,
        &rotulo,
        14.,
        true,
    );
    if !iniciar.clicked() {
        return None;
    }
    if marcados == 0 {
        return Some(Acao::Iniciar);
    }
    Some(Acao::Importar(
        busca
            .marcados
            .iter()
            .filter_map(|&i| achados.get(i).map(|a| a.pasta.clone()))
            .collect(),
    ))
}

fn alternar_todos(busca: &mut Busca, total: usize) {
    if busca.marcados.len() == total {
        busca.marcados.clear();
    } else {
        busca.marcados = (0..total).collect();
    }
}

/// Lista com rolagem própria: repositórios, depois o grupo "Outras pastas". Devolve a altura.
#[expect(clippy::too_many_lines, reason = "Linhas e colunas medidas da régua.")]
fn lista(
    ui: &mut egui::Ui,
    lista_x: f32,
    direita: f32,
    topo: f32,
    achados: &[Achado],
    busca: &mut Busca,
) -> f32 {
    let repos: Vec<usize> = (0..achados.len())
        .filter(|&i| achados[i].remoto.is_some())
        .collect();
    let outras: Vec<usize> = (0..achados.len())
        .filter(|&i| achados[i].remoto.is_none())
        .collect();
    // Uma lista de pastas cabe com folga na precisão do f32.
    #[expect(clippy::cast_precision_loss, reason = "Poucas pastas.")]
    let (n_repos, n_outras) = (repos.len() as f32, outras.len() as f32);
    let mut conteudo = LINHA_REPO * n_repos;
    if !outras.is_empty() {
        conteudo += CABECALHO;
        if busca.outras {
            conteudo += LINHA_PASTA * n_outras;
        }
    }
    let altura = conteudo.min(LISTA_MAXIMA);
    let janela = Rect::from_min_max(
        Pos2::new(lista_x - 6., topo),
        Pos2::new(direita + 6., topo + altura),
    );
    let maximo = (conteudo - altura).max(0.);
    if ui.rect_contains_pointer(janela) {
        busca.rolagem -= ui.input(|i| i.smooth_scroll_delta.y);
    }
    busca.rolagem = busca.rolagem.clamp(0., maximo);
    let mut ui = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(janela)
            .id_salt("primeira_achados"),
    );
    ui.set_clip_rect(janela.intersect(ui.clip_rect()));
    let ui = &mut ui;
    let agora = SystemTime::now();
    let mut y = topo - busca.rolagem;
    for &i in &repos {
        let achado = &achados[i];
        let nome = achado.remoto.as_deref().unwrap_or_default();
        let quadro = Rect::from_min_size(Pos2::new(lista_x + 2., y + 8.), Vec2::splat(16.));
        if caixa(ui, quadro, nome, busca.marcados.contains(&i), true).clicked() {
            alternar(busca, i);
        }
        let centro = y + 16.2;
        nome_e_caminho(
            ui,
            lista_x + 28.,
            direita - FIM_CAMINHO,
            centro,
            nome,
            &achado.pasta,
        );
        for (origem, dx) in [(Origem::Claude, ICONE_CLAUDE), (Origem::Codex, ICONE_CODEX)] {
            if achado.origens.contains(&origem) {
                let fonte_icone = match origem {
                    Origem::Claude => egui::include_image!("../../../assets/agentes/claude.svg"),
                    Origem::Codex => egui::include_image!("../../../assets/agentes/codex.svg"),
                };
                let rect =
                    Rect::from_center_size(Pos2::new(direita - dx, centro), Vec2::splat(14.));
                let tint = if origem == Origem::Claude {
                    Color32::WHITE
                } else {
                    TEXTO
                };
                imagem(ui, fonte_icone, rect, tint);
            }
        }
        colunas(ui, direita, centro, achado, agora);
        y += LINHA_REPO;
    }
    if !outras.is_empty() {
        let todas = outras.iter().all(|i| busca.marcados.contains(i));
        let quadro = Rect::from_min_size(Pos2::new(lista_x + 2., y + 8.), Vec2::splat(16.));
        if caixa(ui, quadro, "Marcar Outras pastas", todas, true).clicked() {
            for &i in &outras {
                if todas {
                    busca.marcados.remove(&i);
                } else {
                    busca.marcados.insert(i);
                }
            }
        }
        let cabecalho = Rect::from_min_max(
            Pos2::new(lista_x + 28., y + 6.),
            Pos2::new(direita - FIM_TEMPO, y + 26.),
        );
        let resposta = ui
            .interact(cabecalho, ui.id().with("outras_pastas"), Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        resposta.widget_info(|| {
            egui::WidgetInfo::labeled(egui::WidgetType::Button, true, "Outras pastas")
        });
        if resposta.clicked() {
            busca.outras = !busca.outras;
        }
        let seta = if busca.outras {
            Icone::SetaBaixo
        } else {
            Icone::SetaDireita
        };
        let centro = y + 16.2;
        imagem(
            ui,
            seta.fonte_publica(),
            Rect::from_center_size(Pos2::new(lista_x + 35., centro), Vec2::splat(14.)),
            FRACO,
        );
        ui.painter().text(
            Pos2::new(lista_x + 48., centro),
            egui::Align2::LEFT_CENTER,
            "Outras pastas",
            fonte(14., false),
            FRACO,
        );
        ui.painter().text(
            Pos2::new(direita - FIM_TEMPO, centro),
            egui::Align2::RIGHT_CENTER,
            plural(outras.len(), "pasta", "pastas"),
            fonte(12., false),
            FRACO,
        );
        if resposta.has_focus() {
            anel(ui, cabecalho, 4.);
        }
        y += CABECALHO;
        if busca.outras {
            for &i in &outras {
                let achado = &achados[i];
                let rotulo = achado.pasta.display().to_string();
                let quadro =
                    Rect::from_min_size(Pos2::new(lista_x + 26., y + 6.), Vec2::splat(16.));
                if caixa(ui, quadro, &rotulo, busca.marcados.contains(&i), true).clicked() {
                    alternar(busca, i);
                }
                let centro = y + 14.;
                caminho(
                    ui,
                    lista_x + 52.,
                    direita - FIM_CAMINHO - 2.4,
                    centro,
                    &achado.pasta,
                    FontId::monospace(12.),
                    TEXTO,
                );
                colunas(ui, direita, centro, achado, agora);
                y += LINHA_PASTA;
            }
        }
    }
    altura
}

fn alternar(busca: &mut Busca, i: usize) {
    if !busca.marcados.remove(&i) {
        busca.marcados.insert(i);
    }
}

/// Número de sessões e tempo desde a última, alinhados à direita.
fn colunas(ui: &egui::Ui, direita: f32, centro: f32, achado: &Achado, agora: SystemTime) {
    let pintor = ui.painter();
    pintor.text(
        Pos2::new(direita - FIM_SESSOES, centro),
        egui::Align2::RIGHT_CENTER,
        achado.sessoes.to_string(),
        fonte(12., false),
        FRACO,
    );
    pintor.text(
        Pos2::new(direita - FIM_TEMPO, centro),
        egui::Align2::RIGHT_CENTER,
        historico::desde(achado.ultima, agora),
        fonte(12., false),
        FRACO,
    );
}

/// Nome do repositório e caminho dividem o espaço como o flex da régua: os dois encolhem na
/// proporção da largura natural, com "…" no fim do nome e no meio do caminho.
fn nome_e_caminho(ui: &mut egui::Ui, x: f32, fim: f32, centro: f32, nome: &str, pasta: &Path) {
    let fonte_nome = fonte(14., false);
    let mono = FontId::monospace(11.);
    let largura_nome = medir(ui, nome, fonte_nome.clone()).x;
    let largura_caminho = medir(ui, &pai_e_nome(pasta).0, mono.clone()).x;
    let disponivel = fim - x - 8.;
    let excesso = (largura_nome + largura_caminho - disponivel).max(0.);
    let soma = (largura_nome + largura_caminho).max(1.);
    let nome_max = largura_nome - excesso * largura_nome / soma;
    let visivel = cortar_fim(ui, nome, &fonte_nome, nome_max);
    ui.painter().text(
        Pos2::new(x, centro),
        egui::Align2::LEFT_CENTER,
        visivel,
        fonte_nome,
        TEXTO,
    );
    caminho(ui, x + nome_max + 8., fim, centro, pasta, mono, FRACO);
}

/// Caminho truncado no meio, com a pasta sempre visível no fim; o nó leva o caminho inteiro.
fn caminho(
    ui: &mut egui::Ui,
    x: f32,
    fim: f32,
    centro: f32,
    pasta: &Path,
    fonte_caminho: FontId,
    cor: Color32,
) {
    let completo = pasta.display().to_string();
    let rect = Rect::from_min_max(Pos2::new(x, centro - 8.), Pos2::new(fim, centro + 8.));
    let resposta = ui.interact(rect, ui.id().with(("caminho", &completo)), Sense::hover());
    resposta.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::Label, true, format!("Caminho {completo}"))
    });
    // A régua corta o pai com "…" até a coluna e põe o nome da pasta logo depois.
    let (pai, nome) = pai_e_nome(pasta);
    let pai = cortar_fim(ui, &pai, &fonte_caminho, fim - x);
    let largura_pai = medir(ui, &pai, fonte_caminho.clone()).x;
    let pintor = ui.painter();
    pintor.text(
        Pos2::new(x, centro),
        egui::Align2::LEFT_CENTER,
        pai,
        fonte_caminho.clone(),
        cor,
    );
    pintor.text(
        Pos2::new(x + largura_pai, centro),
        egui::Align2::LEFT_CENTER,
        nome,
        fonte_caminho,
        cor,
    );
}

/// O caminho até a pasta (com a barra final) e o nome dela.
fn pai_e_nome(pasta: &Path) -> (String, String) {
    let completo = pasta.display().to_string();
    let nome = pasta
        .file_name()
        .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
    let pai = completo
        .strip_suffix(nome.as_str())
        .unwrap_or(&completo)
        .to_owned();
    (pai, nome)
}

fn cortar_fim(ui: &egui::Ui, texto: &str, fonte: &FontId, largura: f32) -> String {
    if medir(ui, texto, fonte.clone()).x <= largura + 0.5 {
        return texto.to_owned();
    }
    let mut saida = String::new();
    for c in texto.chars() {
        saida.push(c);
        if medir(ui, &format!("{saida}…"), fonte.clone()).x > largura {
            saida.pop();
            break;
        }
    }
    format!("{saida}…")
}

/// Caixa de seleção da régua: 16 px, azul com check branco quando marcada.
fn caixa(
    ui: &mut egui::Ui,
    quadro: Rect,
    rotulo: &str,
    marcada: bool,
    ativa: bool,
) -> egui::Response {
    let resposta = ui
        .interact(
            quadro.expand(4.),
            ui.id().with(("caixa", rotulo)),
            Sense::click(),
        )
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    resposta.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::Checkbox, ativa, marcada, rotulo)
    });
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
        ui.painter()
            .rect_filled(quadro, CornerRadius::same(4), super::BOTAO);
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
    resposta
}

/// Botão fantasma de 24 px com o texto em branco; desabilitado, a 50%.
fn fantasma(
    ui: &mut egui::Ui,
    direita: f32,
    topo: f32,
    rotulo: &str,
    ativo: bool,
) -> egui::Response {
    let largura = medir(ui, rotulo, fonte(12., false)).x + 16.;
    let rect = Rect::from_min_size(Pos2::new(direita - largura, topo), vec2(largura, 24.));
    let sentido = if ativo {
        Sense::click()
    } else {
        Sense::hover()
    };
    let resposta = ui.interact(rect, ui.id().with(("fantasma", rotulo)), sentido);
    let resposta = if ativo {
        resposta.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        resposta
    };
    resposta.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, ativo, rotulo));
    if ativo && resposta.hovered() {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(8), super::BOTAO_HOVER);
    }
    let cor = if ativo {
        TEXTO
    } else {
        TEXTO.gamma_multiply(0.5)
    };
    ui.painter().text(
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

/// "Revisar os N" e "Ocultar": fantasma com seta de 14 px depois do texto.
fn fantasma_seta(
    ui: &mut egui::Ui,
    direita: f32,
    topo: f32,
    rotulo: &str,
    seta: Icone,
) -> egui::Response {
    let texto_largura = medir(ui, rotulo, fonte(12., false)).x;
    let largura = 8. + texto_largura + 2. + 14. + 8.;
    let rect = Rect::from_min_size(Pos2::new(direita - largura, topo), vec2(largura, 24.));
    let resposta = ui
        .interact(
            rect,
            ui.id().with(("fantasma_seta", "revisar")),
            Sense::click(),
        )
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    resposta.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, rotulo));
    let cor = if resposta.hovered() {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(8), super::BOTAO_HOVER);
        TEXTO
    } else {
        FRACO
    };
    ui.painter().text(
        Pos2::new(rect.left() + 8., rect.center().y),
        egui::Align2::LEFT_CENTER,
        rotulo,
        fonte(12., false),
        cor,
    );
    imagem(
        ui,
        seta.fonte_publica(),
        Rect::from_min_size(
            Pos2::new(rect.right() - 22., rect.top() + 5.),
            Vec2::splat(14.),
        ),
        cor,
    );
    if resposta.has_focus() {
        anel(ui, rect, 8.);
    }
    resposta
}
