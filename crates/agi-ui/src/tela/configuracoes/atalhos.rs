use super::{Align, Icone, Layout, RichText, Ui, egui, estilo_controles, grupo, vec2, visual};
use crate::atalhos::{AcaoAtalho as Acao, MapaAtalhos};
use crate::preferencias::{Escopo, Preferencias};
use Acao::{
    AbrirAtalhos, AbrirExternamente, AlternarBarraLateral, Ampliar, AprovarPendente, Arquivos,
    AtualizarPagina, Aumentar, AvancarThread, Concluir, CopiarReferencia, Detalhes, Diff, Diminuir,
    Dividir, DividirVertical, Endereco, EnviarPedido, Esforco, FecharPainel, FecharTerminal,
    FocarBusca, Gaveta, InterromperTurno, Ir1, Ir2, Ir3, Ir4, Ir5, Ir6, Ir7, Ir8, Ir9, Localizar,
    MaisZoom, Modelos, Modo, Navegador, NovaAlternativa, NovaLocal, NovaThread, NovoPainel,
    NovoTerminal, PesquisarProjeto, ProximaThread, Reabrir, RecusarPendente, SemProjeto,
    Superficies, TerminalAnterior, TerminalSeguinte, ThreadAnterior, Uso, VoltarThread, ZoomPadrao,
};
use std::path::Path;

#[derive(Debug, Default)]
pub(super) struct Editor {
    busca: String,
    escopo: Escopo,
    focar: bool,
    edicao: Option<(Option<Acao>, String)>,
    aviso: Option<Result<&'static str, String>>,
}

impl Editor {
    pub fn mostrar(
        &mut self,
        ui: &mut Ui,
        base: &mut MapaAtalhos,
        arquivo: Option<&Path>,
        prefs: &mut Preferencias,
        escopo: &Escopo,
    ) {
        if &self.escopo != escopo {
            self.escopo.clone_from(escopo);
            self.edicao = None;
            self.aviso = None;
            self.focar = false;
        }
        let mapa = match prefs.atalhos(base, escopo) {
            Ok(mapa) => mapa,
            Err(e) => {
                ui.colored_label(ui.visuals().error_fg_color, e.to_string());
                return;
            }
        };
        grupo(ui, "Atalhos de teclado", |ui| {
            ui.scope(|ui| {
                estilo_controles(ui);
                self.barra(ui, &mapa);
            });
            if let Some(novo) = self.editar(ui, &mapa) {
                self.resultado(
                    prefs.salvar_atalhos(base, arquivo, escopo, Some(novo)),
                    "Atalhos aplicados.",
                );
            }
            if let Some(aviso) = &self.aviso {
                match aviso {
                    Ok(msg) => {
                        ui.label(*msg);
                    }
                    Err(msg) => {
                        ui.colored_label(ui.visuals().error_fg_color, msg);
                    }
                }
            }
        });
        self.lista(ui, &mapa);
    }

    fn lista(&mut self, ui: &mut Ui, mapa: &MapaAtalhos) {
        let filtro = self.busca.trim().to_lowercase();
        let mut encontrou = false;

        for &(nome, acoes) in GRUPOS {
            let mut linhas = acoes
                .iter()
                .copied()
                .filter(|&acao| {
                    acao.rotulo().to_lowercase().contains(&filtro)
                        || mapa
                            .combinacao(acao)
                            .to_string()
                            .to_lowercase()
                            .contains(&filtro)
                })
                .peekable();
            if linhas.peek().is_none() {
                continue;
            }
            encontrou = true;
            grupo(ui, nome, |ui| {
                for (i, acao) in linhas.enumerate() {
                    if i > 0 {
                        ui.separator();
                    }
                    if linha(ui, acao, &mapa.combinacao(acao).to_string()) {
                        self.iniciar(ui, acao, mapa);
                    }
                }
            });
        }
        if !encontrou {
            ui.weak("Nenhum atalho encontrado");
        }
    }

    fn iniciar(&mut self, ui: &Ui, acao: Acao, mapa: &MapaAtalhos) {
        self.edicao = Some((Some(acao), mapa.combinacao(acao).to_string()));
        self.aviso = None;
        self.focar = true;
        ui.ctx().request_repaint();
    }

    fn barra(&mut self, ui: &mut Ui, mapa: &MapaAtalhos) {
        let largura = ui.available_width();
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().interact_size.y = 32.;
            let busca = ui.add(
                egui::TextEdit::singleline(&mut self.busca)
                    .margin(egui::Margin {
                        left: 28,
                        right: 8,
                        top: 7,
                        bottom: 7,
                    })
                    .desired_width(if largura < 510. {
                        largura - 40.
                    } else {
                        largura - 357.
                    })
                    .hint_text("Pesquisar atalhos de teclado"),
            );
            Icone::Busca
                .imagem(14.)
                .tint(ui.visuals().weak_text_color())
                .paint_at(
                    ui,
                    egui::Rect::from_center_size(
                        busca.rect.left_center() + vec2(15., 0.),
                        vec2(14., 14.),
                    ),
                );
            visual::rotulo(&busca, "Pesquisar atalhos de teclado");
            ui.menu_button("+ Adicionar atalho de teclado", |ui| {
                for acao in Acao::TODAS {
                    if ui.button(acao.rotulo()).clicked() {
                        self.iniciar(ui, acao, mapa);
                        ui.close();
                    }
                }
            });
            if Icone::Arquivos
                .botao(ui, "Editar atalhos em JSON")
                .clicked()
            {
                match mapa.serializar_json() {
                    Ok(texto) => {
                        self.edicao = Some((None, texto));
                        self.aviso = None;
                    }
                    Err(e) => self.aviso = Some(Err(e.to_string())),
                }
            }
        });
    }

    fn editar(&mut self, ui: &mut Ui, mapa: &MapaAtalhos) -> Option<MapaAtalhos> {
        let mut aplicar = false;
        let mut cancelar = false;
        if let Some((acao, texto)) = &mut self.edicao {
            ui.separator();
            let nome = acao.map_or("Atalhos em JSON", Acao::rotulo);
            ui.label(nome);
            let campo = if acao.is_some() {
                egui::TextEdit::singleline(texto).hint_text("Ctrl+Shift+N")
            } else {
                egui::TextEdit::multiline(texto)
                    .code_editor()
                    .desired_rows(12)
            };
            let r = ui.add(campo.desired_width(f32::INFINITY));
            visual::rotulo(&r, nome);
            if std::mem::take(&mut self.focar) {
                r.request_focus();
                r.scroll_to_me(Some(Align::Center));
            }
            if r.changed() {
                self.aviso = None;
            }
            ui.horizontal(|ui| {
                aplicar = ui.button("Aplicar").clicked();
                cancelar = ui.button("Cancelar").clicked();
            });
        }
        if cancelar {
            self.edicao = None;
            self.aviso = None;
        }
        if aplicar && let Some((acao, texto)) = &self.edicao {
            let candidato = if let Some(acao) = acao {
                let mut novo = mapa.clone();
                novo.aplicar_lote(&[(*acao, texto.clone())]).map(|()| novo)
            } else {
                MapaAtalhos::carregar_json(texto)
            };
            match candidato {
                Ok(novo) => return Some(novo),
                Err(e) => self.aviso = Some(Err(e.to_string())),
            }
        }
        None
    }

    pub fn resultado(&mut self, resultado: Result<(), String>, msg: &'static str) {
        if resultado.is_ok() {
            self.edicao = None;
        }
        self.aviso = Some(resultado.map(|()| msg));
    }
}

fn linha(ui: &mut Ui, acao: Acao, teclas: &str) -> bool {
    let quando = match acao {
        a if a.navegador() => "Navegador em foco",
        a if a.terminal() => "Terminal em foco",
        EnviarPedido => "Há um pedido para enviar",
        InterromperTurno => "Turno em andamento",
        AprovarPendente | RecusarPendente => "Aprovação pendente",
        NovoPainel | Ampliar | FecharPainel => "Painel direito aberto",
        Reabrir => "Há uma aba fechada",
        Concluir | CopiarReferencia => "Thread ativa",
        AbrirExternamente => "Projeto com pasta ativa",
        VoltarThread => "Há uma thread anterior no histórico",
        AvancarThread => "Há uma thread seguinte no histórico",
        ProximaThread | ThreadAnterior => "Há threads na lista",
        a if a.aceita_foco(true) => "Sempre",
        _ => "Fora do terminal",
    };
    let mut clicou = false;
    let largura = ui.available_width();
    ui.push_id(acao, |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.allocate_ui_with_layout(
                vec2((largura - 175.).max(largura.min(200.)), 63.),
                Layout::top_down(Align::Min),
                |ui| {
                    ui.add_space(8.);
                    ui.add(egui::Label::new(acao.rotulo()).wrap());
                    ui.label(RichText::new(format!("Quando  {quando}")).weak().size(12.));
                },
            );
            if ui.available_width() < 155. {
                ui.end_row();
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 4.;
                let grupo = ui.horizontal(|ui| {
                    for tecla in teclas.split('+').rev() {
                        egui::Frame::NONE
                            .fill(ui.visuals().faint_bg_color)
                            .corner_radius(4)
                            .inner_margin(egui::Margin::symmetric(5, 3))
                            .show(ui, |ui| {
                                ui.add(
                                    egui::Label::new(RichText::new(tecla).size(12.))
                                        .selectable(false),
                                );
                            });
                    }
                });
                let r = grupo.response.interact(egui::Sense::click());
                visual::rotulo(&r, &format!("Editar {}", acao.rotulo()));
                clicou = r.on_hover_text("Editar atalho").clicked();
            });
        });
    });
    clicou
}

const GRUPOS: &[(&str, &[Acao])] = &[
    (
        "Navegação",
        &[
            FocarBusca,
            AbrirExternamente,
            VoltarThread,
            AvancarThread,
            AlternarBarraLateral,
            Detalhes,
            Gaveta,
            Superficies,
            AbrirAtalhos,
        ],
    ),
    (
        "Threads",
        &[
            NovaThread,
            ProximaThread,
            ThreadAnterior,
            EnviarPedido,
            InterromperTurno,
        ],
    ),
    (
        "Painéis",
        &[
            Uso,
            Arquivos,
            Diff,
            Navegador,
            Ampliar,
            NovoPainel,
            FecharPainel,
            Reabrir,
        ],
    ),
    ("Compositor", &[Modelos, Modo, Esforco]),
    (
        "Navegar entre threads",
        &[
            NovaLocal,
            NovaAlternativa,
            SemProjeto,
            Concluir,
            CopiarReferencia,
            Ir1,
            Ir2,
            Ir3,
            Ir4,
            Ir5,
            Ir6,
            Ir7,
            Ir8,
            Ir9,
        ],
    ),
    (
        "Terminal",
        &[
            TerminalAnterior,
            TerminalSeguinte,
            Dividir,
            DividirVertical,
            NovoTerminal,
            FecharTerminal,
        ],
    ),
    (
        "Pesquisa e navegador",
        &[
            Localizar,
            PesquisarProjeto,
            AtualizarPagina,
            Endereco,
            Aumentar,
            MaisZoom,
            Diminuir,
            ZoomPadrao,
        ],
    ),
    ("Aprovações", &[AprovarPendente, RecusarPendente]),
];
