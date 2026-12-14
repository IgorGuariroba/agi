//! Seletor de modelo. Filtrar o catálogo não troca o agente da conversa.
use super::{Esforco, EstadoApp, Icone, egui, visual};
use crate::preferencias::Escolha;
use agi_protocolo::{Agente, Permissao};
use egui::{
    Align2, Color32 as Cor, FontId, Key, Modifiers, Rect, Response, Sense, Stroke, Ui, vec2,
};
use std::path::{Path, PathBuf};

mod claude;
mod painel;

pub(super) const MODOS: [Permissao; 4] = [
    Permissao::Padrao,
    Permissao::Edicao,
    Permissao::Auto,
    Permissao::Total,
];
pub(super) fn nome_permissao(p: Permissao) -> &'static str {
    painel::modo(p).0
}
use painel::{botao_modelo, conteudo};

#[derive(Clone, Debug)]
struct Modelo {
    agente: Agente,
    id: String,
    nome: String,
    niveis: Vec<Esforco>,
    padrao: Option<Esforco>,
    acesso_standard: bool,
}
impl Modelo {
    fn novo(agente: Agente, id: &str, nome: &str) -> Self {
        Self {
            agente,
            id: id.into(),
            nome: nome.into(),
            niveis: vec![Esforco::Low, Esforco::Medium, Esforco::High],
            padrao: None,
            acesso_standard: false,
        }
    }
    fn curto(&self) -> String {
        self.nome
            .trim_start_matches("GPT-")
            .trim_start_matches("Claude ")
            .replace('-', " ")
    }
    fn chave(&self) -> String {
        format!("{:?}/{}", self.agente, self.id)
    }
}

fn nivel(s: &serde_json::Value) -> Option<Esforco> {
    Esforco::TODOS
        .into_iter()
        .find(|n| Some(n.nome()) == s.as_str())
}

fn catalogo() -> Option<Vec<Modelo>> {
    let pasta = std::env::var_os("CODEX_HOME")
        .map(PathBuf::from)
        .or_else(|| Some(PathBuf::from(std::env::var_os("HOME")?).join(".codex")))?;
    let dados = std::fs::read(pasta.join("models_cache.json")).ok()?;
    let cache: serde_json::Value = serde_json::from_slice(&dados).ok()?;
    Some(
        cache["models"]
            .as_array()?
            .iter()
            .filter(|m| m["visibility"] == "list")
            .filter_map(|m| {
                let id = m["slug"].as_str()?;
                let mut modelo =
                    Modelo::novo(Agente::Codex, id, m["display_name"].as_str().unwrap_or(id));
                if let Some(lista) = m["supported_reasoning_levels"].as_array() {
                    modelo.niveis = lista.iter().filter_map(|n| nivel(&n["effort"])).collect();
                }
                modelo.acesso_standard = m["available_access_programs"]["cyber"]
                    .as_array()
                    .is_some_and(|programas| programas.iter().any(|p| p == "standard"));
                modelo.padrao = nivel(&m["default_reasoning_level"]);
                Some(modelo)
            })
            .collect(),
    )
}

#[derive(Debug, Default, serde::Serialize, serde::Deserialize)]
struct Preferencias {
    favoritos: Vec<String>,
    personalizados: Vec<(Agente, String)>,
}

#[derive(Debug, Default, PartialEq, Eq)]
enum PainelAcesso {
    #[default]
    Fechado,
    Modos,
    Confirmar,
}

#[derive(Debug, Default)]
pub(super) struct Seletor {
    modelos: Vec<Modelo>,
    consulta_claude: Option<std::sync::mpsc::Receiver<claude::Catalogo>>,
    prefs: Preferencias,
    arquivo: Option<PathBuf>,
    filtro: Option<Agente>,
    busca: String,
    cursor: usize,
    personalizado: bool,
    nome: String,
    provedor: Option<Agente>,
    acesso: PainelAcesso,
    uso: bool,
}

fn agente(app: &EstadoApp) -> Option<Agente> {
    app.thread_ativa().map_or(app.agente_inicial, |t| t.agente)
}
fn livre(app: &EstadoApp) -> bool {
    app.thread_ativa()
        .is_none_or(|t| !t.turno_em_andamento() && t.envio.is_none() && t.fila.is_empty())
}
fn permissao(app: &mut EstadoApp) -> &mut Permissao {
    app.thread_ativa
        .as_ref()
        .and_then(|id| app.threads.get_mut(id))
        .map_or(&mut app.permissao_inicial, |t| &mut t.permissao)
}

impl Seletor {
    pub(super) fn novo(atalhos: Option<&Path>) -> Self {
        let arquivo = atalhos.map(|p| p.with_file_name("modelos.json"));
        let mut modelos = catalogo().unwrap_or_default();
        let mut favoritos: Vec<_> = modelos.iter().take(2).map(Modelo::chave).collect();
        for (id, nome) in [
            ("opus", "Claude Opus"),
            ("sonnet", "Claude Sonnet"),
            ("haiku", "Claude Haiku"),
        ] {
            let mut modelo = Modelo::novo(Agente::Claude, id, nome);
            modelo.padrao = Some(Esforco::Medium);
            favoritos.push(modelo.chave());
            modelos.push(modelo);
        }
        let prefs: Preferencias = arquivo
            .as_ref()
            .and_then(|p| std::fs::read(p).ok())
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or(Preferencias {
                favoritos,
                personalizados: vec![],
            });
        for (a, id) in &prefs.personalizados {
            modelos.push(Modelo::novo(*a, id, id));
        }
        Self {
            modelos,
            prefs,
            arquivo,
            ..Self::default()
        }
    }
    fn salvar(&self, app: &mut EstadoApp) {
        let Some(p) = &self.arquivo else { return };
        let gravar = || -> std::io::Result<()> {
            let Some(dir) = p.parent() else { return Ok(()) };
            std::fs::create_dir_all(dir)?;
            let tmp = tempfile::NamedTempFile::new_in(dir)?;
            serde_json::to_writer(tmp.as_file(), &self.prefs)?;
            tmp.persist(p)?;
            Ok(())
        };
        if let Err(e) = gravar() {
            app.registrar_aviso(format!("Falha ao salvar modelos: {e}"));
        }
    }
    fn atual(&self, app: &EstadoApp) -> Option<&Modelo> {
        self.modelos
            .iter()
            .find(|m| agente(app) == Some(m.agente) && m.id == app.modelo)
    }
    pub(super) fn transferencia(
        &self,
        ui: &mut Ui,
        anterior: &crate::estado::TurnoUi,
        agente: Option<Agente>,
        modelo: &str,
        pendente: bool,
    ) {
        let (Some(de), Some(para)) = (anterior.agente, agente) else {
            return;
        };
        if de == para {
            return;
        }
        let nome = |a, id: &str| {
            self.modelos
                .iter()
                .find(|m| m.agente == a && m.id == id)
                .map_or_else(
                    || {
                        if id.is_empty() {
                            format!("{a:?}")
                        } else {
                            id.to_owned()
                        }
                    },
                    Modelo::curto,
                )
        };
        let titulo = if pendente {
            "Transferência de contexto pendente"
        } else {
            "Transferência de contexto"
        };
        let cor = ui.visuals().weak_text_color();
        let itens = [
            (de, nome(de, anterior.modelo.as_deref().unwrap_or_default())),
            (para, nome(para, modelo)),
        ];
        let fonte = FontId::monospace(11.);
        let largura = |s: &str| {
            ui.painter()
                .layout_no_wrap(s.to_owned(), fonte.clone(), cor)
                .size()
                .x
        };
        let total = largura(titulo) + largura(&itens[0].1) + largura(&itens[1].1) + 72.;
        let linha = ((ui.available_width() - total) / 2.).max(0.);
        ui.add_space(48.);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 5.;
            let traco = |ui: &mut Ui| {
                let (r, _) = ui.allocate_exact_size(vec2(linha, 14.), Sense::hover());
                ui.painter().hline(
                    r.x_range(),
                    r.center().y,
                    ui.visuals().widgets.noninteractive.bg_stroke,
                );
            };
            traco(ui);
            ui.label(egui::RichText::new(titulo).font(fonte.clone()).color(cor));
            for (a, texto) in itens {
                if a == para {
                    ui.weak("→");
                }
                ui.add(painel::logo(Some(a), 14., cor));
                let tinta = if a == Agente::Claude {
                    Cor::from_rgb(220, 119, 80)
                } else {
                    cor
                };
                ui.label(egui::RichText::new(texto).font(fonte.clone()).color(tinta));
            }
            traco(ui);
        });
    }
    fn indices(&self) -> Vec<usize> {
        let busca = self.busca.trim().to_lowercase();
        let mut lista: Vec<_> = self
            .modelos
            .iter()
            .enumerate()
            .filter(|(_, m)| {
                self.filtro.map_or_else(
                    || !busca.is_empty() || self.prefs.favoritos.contains(&m.chave()),
                    |a| m.agente == a,
                ) && (m.nome.to_lowercase().contains(&busca)
                    || m.id.to_lowercase().contains(&busca))
            })
            .map(|(i, _)| i)
            .collect();
        if self.filtro.is_none() {
            lista.sort_by_key(|&i| {
                self.prefs
                    .favoritos
                    .iter()
                    .position(|f| *f == self.modelos[i].chave())
                    .unwrap_or(usize::MAX)
            });
        }
        lista
    }
    fn aplicar(app: &mut EstadoApp, origem: Option<Agente>, id: &str) -> bool {
        if !livre(app) && agente(app) != origem {
            return false;
        }
        if agente(app) != origem || app.modelo != id {
            app.esforco = None;
        }
        if let Some(t) = app
            .thread_ativa
            .as_ref()
            .and_then(|id| app.threads.get_mut(id))
        {
            if t.agente != origem || app.modelo != id {
                t.retomar_em = None;
            }
            t.agente = origem;
        } else {
            app.agente_inicial = origem;
        }
        app.alternativa_ativa = None;
        id.clone_into(&mut app.modelo);
        true
    }
    fn escolher(&self, app: &mut EstadoApp, i: usize) -> bool {
        let m = &self.modelos[i];
        Self::aplicar(app, Some(m.agente), &m.id)
    }
    fn reiniciar(&mut self) {
        self.filtro = None;
        self.busca.clear();
        self.cursor = 0;
        self.personalizado = false;
        self.acesso = PainelAcesso::Fechado;
        self.uso = false;
    }
    pub(super) fn atalho(&mut self, ctx: &egui::Context, modo: bool) {
        let id = egui::Id::new("menu_modelos");
        if egui::Popup::is_id_open(ctx, id) && (self.acesso == PainelAcesso::Modos) == modo {
            egui::Popup::close_id(ctx, id);
            return;
        }
        self.reiniciar();
        if modo {
            self.acesso = PainelAcesso::Modos;
        }
        egui::Popup::open_id(ctx, id);
    }
    pub(super) fn rodape(&mut self, ui: &mut Ui, app: &mut EstadoApp) {
        let largura = if *permissao(app) == Permissao::Edicao && ui.available_width() > 370. {
            276.
        } else {
            166.
        };
        let (r, _) = ui.allocate_exact_size(vec2(largura, 24.), Sense::hover());
        let controle = painel::controle_permissao(ui, r, *permissao(app), "Permissões da conversa");
        if controle.clicked() {
            self.reiniciar();
            self.acesso = PainelAcesso::Modos;
        }
        egui::Popup::menu(&controle)
            .align(egui::RectAlign::TOP_END)
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .width(280.)
            .show(|ui| {
                painel::opcoes_permissao(ui, self, app);
                if self.acesso == PainelAcesso::Fechado {
                    ui.close();
                }
            });
    }
    pub(super) fn mostrar(&mut self, ui: &mut Ui, app: &mut EstadoApp) {
        let botao = botao_modelo(ui, self.atual(app), app);
        let popup = egui::Popup::menu(&botao).id(egui::Id::new("menu_modelos"));
        if botao.clicked() {
            self.reiniciar();
            if let Some(atual) = self.atual(app) {
                let chave = atual.chave();
                self.cursor = self
                    .indices()
                    .iter()
                    .position(|&i| self.modelos[i].chave() == chave)
                    .unwrap_or(0);
            }
        }
        let tamanho = ui.ctx().content_rect().size();
        let largura = (tamanho.x - 20.).clamp(266., 552.);
        let altura = (tamanho.y - 28.).clamp(180., 391.);
        let frame = egui::Frame::NONE
            .fill(painel::fundo(ui))
            .stroke(Stroke::new(2_f32, ui.visuals().text_color()))
            .corner_radius(6);
        popup
            .align(egui::RectAlign::TOP_END)
            .gap(6.)
            .frame(frame)
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .width(largura)
            .show(|ui| {
                conteudo(ui, self, app, vec2(largura, altura), botao.clicked());
            });
    }
}

impl Seletor {
    fn procurar(&self, escolha: &Escolha) -> Option<&Modelo> {
        self.modelos
            .iter()
            .find(|m| m.agente == escolha.agente && m.id == escolha.modelo)
    }
    fn nome(&self, escolha: &Escolha) -> String {
        self.procurar(escolha)
            .map_or_else(|| escolha.modelo.clone(), Modelo::curto)
    }
    pub(super) fn configurar(&mut self, ui: &mut Ui, rotulo: &str, escolha: &mut Escolha) {
        if ui.layout().main_dir == egui::Direction::RightToLeft {
            self.configurar_esforco(ui, rotulo, escolha);
            self.configurar_modelo(ui, rotulo, escolha);
        } else {
            self.configurar_modelo(ui, rotulo, escolha);
            self.configurar_esforco(ui, rotulo, escolha);
        }
    }
    fn configurar_modelo(&mut self, ui: &mut Ui, rotulo: &str, escolha: &mut Escolha) {
        let botao = ui.add(
            egui::Button::image_and_text(
                painel::logo(Some(escolha.agente), 16., ui.visuals().text_color()),
                self.nome(escolha),
            )
            .min_size(vec2(0., 28.)),
        );
        visual::rotulo(&botao, rotulo);
        if botao.clicked() {
            self.reiniciar();
        }
        egui::Popup::menu(&botao)
            .align(egui::RectAlign::BOTTOM_END)
            .frame(
                egui::Frame::NONE
                    .fill(painel::fundo(ui))
                    .stroke(Stroke::new(2_f32, ui.visuals().text_color()))
                    .corner_radius(6),
            )
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .width(360.)
            .show(|ui| {
                if let Some(i) = painel::lista_configuracao(ui, self, escolha, botao.clicked()) {
                    let m = &self.modelos[i];
                    if m.agente != escolha.agente || m.id != escolha.modelo {
                        escolha.agente = m.agente;
                        escolha.modelo.clone_from(&m.id);
                        escolha.esforco = m
                            .padrao
                            .or_else(|| m.niveis.first().copied())
                            .unwrap_or(Esforco::Medium);
                    }
                    ui.close();
                }
            });
    }
    fn configurar_esforco(&self, ui: &mut Ui, rotulo: &str, escolha: &mut Escolha) {
        let m = self.procurar(escolha);
        let legenda = painel::legenda(escolha.esforco);
        let nome = if m.is_some_and(|v| v.acesso_standard) {
            format!("{legenda} · Standard")
        } else {
            legenda.into()
        };
        let botao = ui.add(
            egui::Button::image_and_text(
                Icone::Uso.imagem(14.).tint(ui.visuals().weak_text_color()),
                nome,
            )
            .min_size(vec2(0., 28.)),
        );
        visual::rotulo(&botao, &format!("Esforço de {rotulo}"));
        egui::Popup::menu(&botao)
            .align(egui::RectAlign::BOTTOM_END)
            .show(|ui| {
                ui.set_min_width(150.);
                for &n in m.map_or(&Esforco::TODOS[..3], |v| v.niveis.as_slice()) {
                    if ui
                        .selectable_value(&mut escolha.esforco, n, painel::legenda(n))
                        .clicked()
                    {
                        ui.close();
                    }
                }
                if m.is_some_and(|v| v.acesso_standard) {
                    ui.separator();
                    ui.weak("Cyber Access · Standard");
                }
            });
    }
    pub(super) fn aviso_alternativo(&self, ui: &mut Ui, app: &mut EstadoApp) {
        let Some((principal, fim, legenda)) = app.alternativa_ativa.clone() else {
            return;
        };
        let agora = crate::estado::agora_unix_s();
        if fim <= agora {
            app.atualizar_nova_thread();
            return;
        }
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_secs(fim - agora));
        egui::Frame::group(ui.style())
            .inner_margin(6)
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal_wrapped(|ui| {
                    let nome = self
                        .atual(app)
                        .map_or_else(|| app.modelo.clone(), Modelo::curto);
                    ui.label(format!("Usando {nome}"));
                    ui.weak(format!(
                        "{:?} atingiu o limite de uso · {legenda}",
                        principal.agente
                    ));
                    if ui
                        .small_button(format!("Usar {}", self.nome(&principal)))
                        .clicked()
                    {
                        Self::aplicar(app, Some(principal.agente), &principal.modelo);
                        app.esforco = Some(principal.esforco);
                    }
                    if Icone::Limpar
                        .botao(ui, "Dispensar aviso de limite")
                        .clicked()
                    {
                        app.alternativa_ativa = None;
                    }
                });
            });
    }
}
