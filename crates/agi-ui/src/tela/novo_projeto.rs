//! Seletor de ambiente, fonte e destino de um projeto.
mod destino;
mod disco;
use super::{AppUi, FocoPendente, Icone, TransporteDaemon, barra_lateral, egui, projetos, visual};
pub(super) use destino::DestinoThread;
use egui::{Key, Modifiers, RichText};
use std::{
    path::PathBuf,
    sync::mpsc::{Receiver, TryRecvError},
};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
enum Etapa {
    Ambiente,
    Fontes,
    Novo,
    Pasta,
    Git,
    Github,
    Destino,
}

impl Etapa {
    fn campo(self) -> &'static str {
        match self {
            Self::Ambiente | Self::Fontes => "Pesquisar...",
            Self::Novo => "Nome do projeto",
            Self::Pasta | Self::Destino => "Caminho do projeto",
            Self::Git => "Informe a URL de clone do Git",
            Self::Github => "Informe o repositório do GitHub (owner/repo)",
        }
    }
    fn acao(self) -> &'static str {
        match self {
            Self::Ambiente | Self::Fontes => "Selecionar",
            Self::Novo => "Criar",
            Self::Pasta => "Adicionar",
            Self::Git => "Continuar",
            Self::Github => "Procurar",
            Self::Destino => "Criar e clonar",
        }
    }
}

type Resultado<T> = Receiver<Result<T, String>>;
#[derive(Debug, Default)]
struct Pastas {
    raiz: PathBuf,
    nomes: Vec<String>,
    leitura: Option<Resultado<Vec<String>>>,
}

#[derive(Debug)]
pub(super) struct Seletor {
    etapa: Etapa,
    maquina: String,
    base: PathBuf,
    home: PathBuf,
    texto: String,
    origem: String,
    indice: usize,
    privado: bool,
    pastas: Pastas,
    tarefa: Option<Resultado<PathBuf>>,
    erro: Option<String>,
}

impl<T: TransporteDaemon> AppUi<T> {
    pub(super) fn selecionar_projeto(&mut self, ctx: &egui::Context) {
        let Some(mut seletor) = self.novo_projeto.take() else {
            return;
        };
        if let Some(rx) = &seletor.tarefa {
            match rx.try_recv() {
                Ok(Ok(pasta)) => {
                    if seletor.etapa == Etapa::Novo {
                        self.projeto_criado = Some((pasta.clone(), std::time::Instant::now()));
                    }
                    self.estado.abrir_projeto(pasta);
                    if seletor.etapa == Etapa::Novo {
                        self.estado.filtro_projeto = None;
                    }
                    self.aplicar_acoes_barra(&[barra_lateral::AcaoBarra::ProjetoAberto]);
                    ctx.request_repaint();
                    return;
                }
                Ok(Err(e)) => seletor.erro = Some(e),
                Err(TryRecvError::Disconnected) => {
                    seletor.erro = Some("Operação interrompida.".into());
                }
                Err(TryRecvError::Empty) => {}
            }
            if seletor.erro.is_some() {
                seletor.tarefa = None;
            }
        }
        if seletor.mostrar(ctx) {
            self.novo_projeto = Some(seletor);
        } else {
            self.foco_pendente = Some(FocoPendente::Compositor);
        }
    }
}

impl Seletor {
    pub(super) fn novo(pasta: &str) -> Self {
        let home = std::env::home_dir().unwrap_or_default();
        let base = if pasta.is_empty() {
            home.join(".agi/projects")
        } else {
            disco::expandir(pasta, &home)
        };
        Self {
            etapa: Etapa::Ambiente,
            maquina: barra_lateral::detectar_nome_ambiente(),
            base,
            home,
            texto: String::new(),
            origem: String::new(),
            indice: 0,
            privado: false,
            pastas: Pastas::default(),
            tarefa: None,
            erro: None,
        }
    }

    fn ir(&mut self, etapa: Etapa) {
        self.etapa = etapa;
        self.indice = 0;
        self.erro = None;
        self.texto = if etapa == Etapa::Pasta {
            "~/".into()
        } else {
            String::new()
        };
        self.privado = false;
    }

    fn voltar(&mut self) -> bool {
        self.ir(match self.etapa {
            Etapa::Ambiente => return false,
            Etapa::Fontes => Etapa::Ambiente,
            Etapa::Novo | Etapa::Pasta | Etapa::Git | Etapa::Github | Etapa::Destino => {
                Etapa::Fontes
            }
        });
        true
    }

    fn mostrar(&mut self, ctx: &egui::Context) -> bool {
        let modal = janela(ctx, "adicionar_projeto", |ui| {
            if self.tarefa.is_some() {
                ui.horizontal(|ui| {
                    ui.weak("Carregando…");
                    ui.label("Preparando projeto…");
                });
                return true;
            }
            self.conteudo(ui)
        });
        self.tarefa.is_some() || (modal.inner && !modal.should_close())
    }

    fn conteudo(&mut self, ui: &mut egui::Ui) -> bool {
        let etapa = self.etapa;
        let tecla = |key| ui.input_mut(|i| i.consume_key(Modifiers::NONE, key));
        let mut voltar = self.texto.is_empty() && tecla(Key::Backspace);
        let mut confirmar = tecla(Key::Enter);
        let baixo = tecla(Key::ArrowDown);
        let cima = tecla(Key::ArrowUp);
        ui.horizontal(|ui| {
            voltar |= Icone::Voltar.botao(ui, "Voltar no seletor").clicked();
            let pesquisa = matches!(etapa, Etapa::Ambiente | Etapa::Fontes);
            ui.spacing_mut().item_spacing.x = 0.;
            let largura = ui.available_width() - if pesquisa { 0. } else { 150. };
            let campo = ui.add(
                egui::TextEdit::singleline(&mut self.texto)
                    .id_salt(("entrada_projeto", etapa))
                    .hint_text(etapa.campo())
                    .frame(false)
                    .desired_width(largura.max(60.)),
            );
            visual::rotulo(&campo, etapa.campo());
            campo.request_focus();
            if campo.changed() {
                self.indice = 0;
                self.erro = None;
            }
            if !pesquisa {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let clicou = ui
                        .add_enabled(
                            !self.texto.trim().is_empty(),
                            egui::Button::new(etapa.acao()).shortcut_text("Enter"),
                        )
                        .clicked();
                    if clicou {
                        confirmar = true;
                        self.indice = 0;
                    }
                });
            }
        });
        if voltar {
            return self.voltar();
        }
        ui.add_space(14.);
        let mut proxima = None;
        let altura = (ui.ctx().content_rect().height() * 0.70 - 130.).max(80.);
        egui::ScrollArea::vertical()
            .id_salt(("etapa", etapa))
            .max_height(altura)
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.;
                match etapa {
                    Etapa::Ambiente | Etapa::Fontes => {
                        proxima = self.fontes(ui, cima, baixo, confirmar);
                        confirmar = false;
                    }
                    Etapa::Novo => {
                        navegar(&mut self.indice, 3, cima, baixo);
                        let escolha = confirmar && self.indice != 0;
                        proxima = self.novo_projeto(ui, escolha);
                        confirmar &= !escolha;
                    }
                    Etapa::Git | Etapa::Github => {
                        ui.add_space(24.);
                        let dica = if etapa == Etapa::Git {
                            "Informe uma URL de clone do Git e pressione Enter para continuar."
                        } else {
                            "Informe o caminho de um repositório e pressione Enter para procurá-lo."
                        };
                        ui.vertical_centered(|ui| {
                            ui.weak(dica);
                        });
                        ui.add_space(24.);
                    }
                    Etapa::Pasta | Etapa::Destino => {
                        if etapa == Etapa::Destino {
                            ui.weak("Repositório");
                            ui.add(egui::Label::new(&self.origem).truncate());
                            ui.add_space(12.);
                        }
                        if self.diretorios(ui, cima, baixo, confirmar) {
                            confirmar = false;
                        }
                    }
                }
            });
        if let Some(e) = &self.erro {
            ui.colored_label(ui.visuals().error_fg_color, e);
        }
        rodape(ui, etapa);
        if let Some(proxima) = proxima {
            self.ir(proxima);
        } else if confirmar && !self.texto.trim().is_empty() {
            self.confirmar(ui.ctx());
        }
        true
    }

    fn fontes(&mut self, ui: &mut egui::Ui, cima: bool, baixo: bool, enter: bool) -> Option<Etapa> {
        let ambiente = self.etapa == Etapa::Ambiente;
        ui.weak(if ambiente { "Ambientes" } else { "Fontes" });
        ui.add_space(8.);
        let filtro = self.texto.to_lowercase();
        let opcoes = [
            (
                Icone::Computador,
                self.maquina.as_str(),
                "Este dispositivo",
                Etapa::Fontes,
            ),
            (
                Icone::PastaGit,
                "Novo projeto",
                "Criar um novo repositório Git",
                Etapa::Novo,
            ),
            (
                Icone::PastaNova,
                "Pasta local",
                "Procurar uma pasta no disco",
                Etapa::Pasta,
            ),
            (
                Icone::Link,
                "URL do Git",
                "Clonar a partir de uma URL remota",
                Etapa::Git,
            ),
            (
                Icone::Github,
                "Repositório do GitHub",
                "Clonar do GitHub owner/repo",
                Etapa::Github,
            ),
        ];
        let itens: Vec<_> = opcoes
            .into_iter()
            .filter(|(_, nome, dica, etapa)| {
                ambiente == (*etapa == Etapa::Fontes)
                    && (nome.to_lowercase().contains(&filtro)
                        || dica.to_lowercase().contains(&filtro))
            })
            .collect();
        if itens.is_empty() {
            ui.weak("Nenhum resultado");
            return None;
        }
        navegar(&mut self.indice, itens.len(), cima, baixo);
        for (i, (icone, nome, dica, etapa)) in itens.into_iter().enumerate() {
            if linha(
                ui,
                icone,
                nome,
                dica,
                self.indice == i && (cima || baixo || self.indice != 0),
            )
            .clicked()
                || (enter && self.indice == i)
            {
                return Some(etapa);
            }
        }
        None
    }

    fn novo_projeto(&mut self, ui: &mut egui::Ui, escolher: bool) -> Option<Etapa> {
        let nome = self.texto.trim();
        ui.horizontal(|ui| {
            Icone::PastaGit.mostrar(ui);
            ui.add(
                egui::Label::new(if nome.is_empty() {
                    "Novo projeto"
                } else {
                    nome
                })
                .truncate(),
            );
        });
        let verbo = if nome.is_empty() { "Fica em" } else { "Cria" };
        ui.horizontal(|ui| {
            ui.add_space(28.);
            let caminho = if nome.is_empty() {
                self.base.clone()
            } else {
                self.base.join(nome)
            };
            let descricao = format!("{verbo} {} em {}", caminho.display(), self.maquina);
            ui.add(egui::Label::new(RichText::new(&descricao).weak().size(12.)).truncate())
                .on_hover_text(descricao);
        });
        ui.add_space(14.);
        ui.weak("Ambientes");
        ui.add_space(8.);
        linha_com_indicador(
            ui,
            Icone::Computador,
            &self.maquina,
            "Este dispositivo",
            false,
            "✓",
        );
        ui.add_space(16.);
        ui.weak("Opções");
        ui.add_space(6.);
        let publicar = linha_com_indicador(
            ui,
            Icone::Github,
            "Criar repositório privado no GitHub",
            "",
            self.indice == 1,
            if self.privado { "✓" } else { "□" },
        );
        publicar.ctx.accesskit_node_builder(publicar.id, |n| {
            n.set_role(egui::accesskit::Role::CheckBox);
            n.set_toggled(self.privado.into());
        });
        if publicar.clicked() || (escolher && self.indice == 1) {
            self.privado = !self.privado;
            self.indice = 0;
            return None;
        }
        let existente = linha_com_indicador(
            ui,
            Icone::PastaNova,
            "Adicionar projeto existente",
            "Abra uma pasta ou clone um re…",
            self.indice == 2,
            "›",
        );
        (existente.clicked() || escolher).then_some(Etapa::Fontes)
    }

    fn confirmar(&mut self, ctx: &egui::Context) {
        let texto = self.texto.trim();
        self.erro = None;
        match self.etapa {
            Etapa::Ambiente | Etapa::Fontes => (),
            Etapa::Novo => {
                let (base, nome, privado) = (self.base.clone(), texto.to_owned(), self.privado);
                self.tarefa = Some(projetos::executar(ctx, move || {
                    disco::criar(&base, &nome, privado)
                }));
            }
            Etapa::Git | Etapa::Github => match disco::origem(texto, self.etapa == Etapa::Github) {
                Ok((url, nome)) => {
                    self.origem = url;
                    self.ir(Etapa::Destino);
                    self.texto = format!("~/{nome}");
                }
                Err(e) => self.erro = Some(e),
            },
            Etapa::Pasta | Etapa::Destino => {
                let pasta = disco::expandir(texto, &self.home);
                let url = (self.etapa == Etapa::Destino).then(|| self.origem.clone());
                self.tarefa = Some(projetos::executar(ctx, move || {
                    disco::abrir(&pasta, url.as_deref())
                }));
            }
        }
    }
    fn diretorios(&mut self, ui: &mut egui::Ui, cima: bool, baixo: bool, enter: bool) -> bool {
        ui.weak(if self.etapa == Etapa::Destino {
            "Selecione onde clonar"
        } else {
            "Diretórios"
        });
        let (pai, filtro) = self
            .texto
            .rsplit_once('/')
            .map_or(("./".to_owned(), self.texto.as_str()), |(p, f)| {
                (format!("{p}/"), f)
            });
        let raiz = disco::expandir(&pai, &self.home);
        if self.pastas.raiz != raiz && self.pastas.leitura.is_none() {
            self.erro = None;
            self.pastas.raiz.clone_from(&raiz);
            self.pastas.nomes.clear();
            let pasta = raiz.clone();
            self.pastas.leitura = Some(projetos::executar(ui.ctx(), move || {
                disco::diretorios(&pasta)
            }));
        }
        if let Some(rx) = &self.pastas.leitura {
            match rx.try_recv() {
                Ok(Ok(nomes)) => self.pastas.nomes = nomes,
                Ok(Err(e)) => self.erro = Some(e),
                Err(TryRecvError::Disconnected) => self.erro = Some("Leitura interrompida".into()),
                Err(TryRecvError::Empty) => {
                    ui.weak("Carregando…");
                    return false;
                }
            }
            self.pastas.leitura = None;
            ui.ctx().request_repaint();
            if self.pastas.raiz != raiz {
                return false;
            }
        }
        // Ao clonar, o último componente é o nome da nova pasta, não uma busca.
        let (filtro, destino) = if self.etapa == Etapa::Destino {
            (String::new(), filtro)
        } else {
            (filtro.to_lowercase(), "")
        };
        let nomes: Vec<_> = self
            .pastas
            .nomes
            .iter()
            .filter(|n| {
                n.to_lowercase().starts_with(&filtro)
                    && (!n.starts_with('.') || filtro.starts_with('.'))
            })
            .collect();
        navegar(&mut self.indice, nomes.len() + 1, cima, baixo);
        for (i, nome) in nomes.into_iter().enumerate() {
            let ativo = self.indice == i + 1;
            let r = linha(ui, Icone::PastaFechada, nome, "", ativo);
            if ativo && (cima || baixo) {
                r.scroll_to_me(None);
            }
            if r.clicked() || (ativo && enter) {
                self.texto = format!("{pai}{nome}/{destino}");
                self.indice = 0;
                self.erro = None;
                return true;
            }
        }
        false
    }
}

fn navegar(indice: &mut usize, total: usize, cima: bool, baixo: bool) {
    if cima {
        *indice = (*indice + total - 1) % total;
    }
    if baixo {
        *indice = (*indice + 1) % total;
    }
}

fn linha(ui: &mut egui::Ui, icone: Icone, nome: &str, dica: &str, ativa: bool) -> egui::Response {
    linha_com_indicador(ui, icone, nome, dica, ativa, "")
}

fn linha_com_indicador(
    ui: &mut egui::Ui,
    icone: Icone,
    nome: &str,
    dica: &str,
    ativa: bool,
    direita: &str,
) -> egui::Response {
    let botao = egui::Button::new((
        icone.imagem(15.).tint(ui.visuals().weak_text_color()),
        RichText::new(nome).size(14.),
        RichText::new(dica).weak().size(12.),
    ))
    .frame_when_inactive(false)
    .right_text(RichText::new(direita).size(16.))
    .selected(ativa)
    .truncate()
    .min_size(egui::vec2(ui.available_width(), 32.));
    let r = ui.add(botao);
    visual::rotulo(&r, nome);
    r
}

fn rodape(ui: &mut egui::Ui, etapa: Etapa) {
    ui.add_space(1.);
    ui.separator();
    ui.horizontal_wrapped(|ui| {
        ui.add_space(3.);
        for (teclas, rotulo) in [
            ("↑ ↓", "Navegar"),
            ("Enter", etapa.acao()),
            ("Backspace", "Voltar"),
            ("Esc", "Fechar"),
        ] {
            ui.label(
                RichText::new(teclas)
                    .size(12.)
                    .background_color(ui.visuals().faint_bg_color),
            );
            ui.label(RichText::new(rotulo).weak().size(14.));
            ui.add_space(6.);
        }
    });
}

fn janela<R>(
    ctx: &egui::Context,
    nome: &str,
    conteudo: impl FnOnce(&mut egui::Ui) -> R,
) -> egui::ModalResponse<R> {
    let id = egui::Id::new(nome);
    let tela = ctx.content_rect();
    let area = egui::Modal::default_area(id).anchor(
        egui::Align2::CENTER_TOP,
        egui::vec2(0., tela.height() * 0.25),
    );
    let frame = egui::Frame::popup(&ctx.style())
        .inner_margin(12)
        .stroke(ctx.style().visuals.widgets.noninteractive.bg_stroke)
        .corner_radius(14)
        .fill(ctx.style().visuals.panel_fill);
    egui::Modal::new(id)
        .backdrop_color(ctx.style().visuals.panel_fill.gamma_multiply(0.80))
        .area(area)
        .frame(frame)
        .show(ctx, |ui| {
            ui.set_width((tela.width() - 56.).clamp(180., 550.));
            ui.style_mut()
                .text_styles
                .insert(egui::TextStyle::Body, egui::FontId::monospace(14.));
            ui.spacing_mut().item_spacing.x = 5.;
            ui.spacing_mut().icon_spacing = 8.;
            conteudo(ui)
        })
}
