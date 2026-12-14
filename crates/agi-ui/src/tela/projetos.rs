//! Projetos: pasta ativa, cópia isolada com git e scripts do projeto.

use super::{Icone, ThreadId};
mod inicio;
use crate::estado::EstadoApp;
use eframe::egui;
pub(super) use inicio::primeiro;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc::{self, Receiver};

#[test]
fn git_separa_mudancas_da_copia_isolada() -> Result<(), Box<dyn std::error::Error>> {
    let raiz = std::env::temp_dir().join(format!("agi-projeto-{}", std::process::id()));
    std::fs::create_dir(&raiz)?;
    git(&raiz, &["init", "-q"])?;
    git(
        &raiz,
        &[
            "-c",
            "user.name=Teste",
            "-c",
            "user.email=a@example.org",
            "commit",
            "--allow-empty",
            "-m",
            "inicio",
        ],
    )?;
    std::fs::write(raiz.join("novo"), "texto")?;
    assert!(git(&raiz, &["status", "--short"])?.contains("novo"));
    let copia = raiz.join("copia");
    isolar(&raiz, &copia, "HEAD")?;
    assert!(!git(&copia, &["status", "--short"])?.contains("novo"));
    assert!(isolar(&raiz, &copia, "HEAD").is_err());
    std::fs::remove_dir_all(raiz)?;
    Ok(())
}

pub(super) fn git(pasta: &Path, args: &[&str]) -> Result<String, String> {
    use std::io::Read;
    let mut filho = Command::new("git")
        .current_dir(pasta)
        .args(["--no-pager", "-c", "core.fsmonitor=false"])
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| e.to_string())?;
    let mut bytes = Vec::new();
    let leitura = filho
        .stdout
        .take()
        .ok_or("Git sem saída")?
        .take(256_001)
        .read_to_end(&mut bytes);
    let status = filho.wait().map_err(|e| e.to_string())?;
    leitura.map_err(|e| e.to_string())?;
    if bytes.len() > 256_000 {
        bytes.truncate(256_000);
        bytes.extend_from_slice("\n… saída limitada a 256 kB".as_bytes());
    } else if !status.success() {
        return Err(format!(
            "Falha ao executar git {}. Confira a pasta e o repositório.",
            args[0]
        ));
    }
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}
fn isolar(pasta: &Path, copia: &Path, base: &str) -> Result<(), String> {
    if !copia.is_absolute() || copia.exists() {
        return Err("Informe uma nova pasta com caminho absoluto.".into());
    }
    git(
        pasta,
        &[
            "worktree",
            "add",
            "--detach",
            "--",
            copia.to_str().ok_or("Caminho inválido")?,
            base,
        ],
    )?;
    Ok(())
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
enum Aplicativo {
    #[default]
    Zed,
    Arquivos,
}
impl Aplicativo {
    fn dados(self) -> (Icone, &'static str, &'static str) {
        match self {
            Self::Zed => (Icone::Zed, "Zed", "zeditor"),
            Self::Arquivos => (Icone::Gerenciador, "Arquivos", "xdg-open"),
        }
    }
}

pub(super) fn pasta_ativa(app: &EstadoApp) -> Option<&Path> {
    let t = app.thread_ativa()?;
    app.projetos
        .iter()
        .find(|p| p.id == t.projeto)?
        .caminho
        .as_deref()
}

#[derive(Debug, Default)]
pub(super) struct Projetos {
    pub aberto: bool,
    inicio: inicio::Inicio,
    aplicativo: Aplicativo,
    copia: String,
    origem: Option<PathBuf>,
    concluido: Option<agi_protocolo::Sequencia>,
    resultado: Resumo,
    busca: String,
    mensagem: Option<String>,
    script: String,
    scripts: std::collections::BTreeMap<PathBuf, Vec<String>>,
    maquina: String,
    acao: Option<Acao>,
    consulta: Option<Receiver<Result<Resumo, String>>>,
    criando: Option<Receiver<Result<PathBuf, String>>>,
}
pub(super) fn executar<T: Send + 'static>(
    ctx: &egui::Context,
    f: impl FnOnce() -> T + Send + 'static,
) -> Receiver<T> {
    let (tx, rx) = mpsc::channel();
    let ctx = ctx.clone();
    std::thread::spawn(move || {
        let _ = tx.send(f());
        ctx.request_repaint();
    });
    rx
}
impl Projetos {
    fn isolamento(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, pasta: &Path) {
        ui.collapsing("Thread isolada", |ui| {
            ui.weak("Worktree no HEAD atual, sem branch. A pasta permanece ao fechar.");
            ui.add(egui::TextEdit::singleline(&mut self.copia).hint_text("/nova/pasta"));
            if ui
                .add_enabled(self.criando.is_none(), egui::Button::new("Criar e abrir"))
                .clicked()
            {
                let copia = PathBuf::from(&self.copia);
                let origem = pasta.to_path_buf();
                self.criando = Some(executar(ctx, move || {
                    isolar(&origem, &copia, "HEAD")?;
                    Ok(copia)
                }));
            }
        });
    }
    pub fn desenhar(
        &mut self,
        ctx: &egui::Context,
        app: &mut EstadoApp,
        paralelo: Option<&(String, bool)>,
        atalho: crate::atalhos::CombinacaoTeclas,
    ) -> Option<Acao> {
        if let Some(res) = self.criando.as_ref().and_then(|rx| rx.try_recv().ok()) {
            self.criando = None;
            match res {
                Ok(p) => {
                    app.abrir_projeto(p);
                    self.copia.clear();
                }
                Err(e) => app.registrar_aviso(e),
            }
        }
        if self.maquina.is_empty() {
            self.maquina = super::barra_lateral::detectar_nome_ambiente();
        }
        let t = app.thread_ativa();
        let pasta = pasta_ativa(app).map(Path::to_owned);
        let seq = t
            .filter(|t| !t.turno_em_andamento())
            .map(|t| t.ultima_atividade_seq);
        if self.origem != pasta || (seq.is_some() && self.concluido != seq) {
            self.origem.clone_from(&pasta);
            self.concluido = seq;
            self.resultado = Resumo::default();
            self.busca.clear();
            self.mensagem = None;
            self.script.clear();
            self.consulta = pasta.clone().map(|p| executar(ctx, move || consultar(&p)));
        }
        if let Some(res) = self.consulta.as_ref().and_then(|rx| rx.try_recv().ok()) {
            self.consulta = None;
            match res {
                Ok(r) => self.resultado = r,
                Err(e) => self.mensagem = Some(e),
            }
        }
        if !self.aberto {
            return None;
        }
        let mut conteudo = |ui: &mut egui::Ui| {
            egui::ScrollArea::vertical()
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    egui::Frame::NONE
                        .stroke(ui.visuals().widgets.noninteractive.bg_stroke)
                        .corner_radius(6)
                        .inner_margin(egui::Margin::symmetric(13, 9))
                        .show(ui, |ui| {
                            ui.set_width(252.);
                            let tinta = ui.visuals().weak_text_color();
                            ui.visuals_mut().widgets.inactive.fg_stroke.color = tinta;
                            ui.spacing_mut().icon_spacing = 10.;
                            ui.spacing_mut().item_spacing = egui::vec2(6., 2.);
                            ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
                            ui.style_mut()
                                .text_styles
                                .insert(egui::TextStyle::Button, egui::FontId::monospace(13.));
                            self.cartao(ui, pasta.as_deref(), app, paralelo, atalho);
                        });
                });
        };
        if ctx.available_rect().width() < 730. {
            let mut aberto = true;
            egui::Window::new("Detalhes da thread")
                .open(&mut aberto)
                .resizable(false)
                .default_width(286.)
                .show(ctx, &mut conteudo);
            self.aberto = aberto;
        } else {
            egui::SidePanel::right("ambiente")
                .exact_width(304.)
                .resizable(false)
                .show_separator_line(false)
                .frame(
                    egui::Frame::NONE
                        .fill(ctx.style().visuals.panel_fill)
                        .inner_margin(egui::Margin::symmetric(12, 12)),
                )
                .show(ctx, conteudo);
        }
        self.acao.take()
    }
    pub(super) fn ambiente_rodape(&self, ui: &mut egui::Ui) {
        ui.add(
            Icone::Computador
                .imagem(12.)
                .tint(ui.visuals().weak_text_color()),
        );
        ui.label(egui::RichText::new(&self.maquina).size(12.).weak());
        ui.separator();
    }

    fn cartao(
        &mut self,
        ui: &mut egui::Ui,
        pasta: Option<&Path>,
        app: &EstadoApp,
        paralelo: Option<&(String, bool)>,
        atalho: crate::atalhos::CombinacaoTeclas,
    ) {
        let t = app.thread_ativa();
        let maquina = linha(ui, Icone::Computador, &self.maquina, "⌄");
        egui::Popup::menu(&maquina).show(|ui| {
            ui.weak("Este dispositivo");
            if let Some(p) = pasta
                && ui
                    .add(egui::Button::image_and_text(
                        Icone::Pasta.imagem(15.),
                        "Abrir pasta",
                    ))
                    .clicked()
            {
                self.abrir("xdg-open", p);
                ui.close();
            }
        });
        if primeiro(app) && pasta.is_some() {
            self.workspace(ui, app, true);
        }
        self.seletor(ui, pasta, atalho);
        self.scripts(ui, pasta);
        divisao(ui);
        self.controles_git(ui, pasta);
        divisao(ui);
        if !primeiro(app) || pasta.is_none() {
            ui.horizontal(|ui| {
                ui.weak("Linhagem");
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let r = Icone::MaisOpcoes.botao(ui, "Ver linhagem");
                    egui::Popup::menu(&r).width(248.).show(|ui| {
                        ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Wrap);
                        if let Some(t) = t {
                            ui.label(t.titulo_exibido());
                            ui.weak(format!("{} turnos", t.turnos.len()));
                            if let Some((nome, _)) = paralelo {
                                ui.label(format!("↳ {nome}"));
                            }
                        } else {
                            ui.weak("Nova conversa");
                        }
                        if let Some(p) = pasta {
                            ui.separator();
                            ui.weak(p.display().to_string());
                            self.isolamento(ui, &ui.ctx().clone(), p);
                        }
                    });
                });
            });
            divisao(ui);
        }
        if let Some((nome, ativo)) = paralelo {
            divisao(ui);
            ui.weak("Chats paralelos");
            if linha(
                ui,
                Icone::Chat,
                nome,
                if *ativo { "Ativo" } else { "Ocioso" },
            )
            .clicked()
            {
                self.acao = Some(Acao::Chat);
            }
        }
        ui.horizontal(|ui| {
            ui.add_space(5.);
            ui.weak("Limites");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.weak("Indisponível")
            });
        });
        if !primeiro(app) || pasta.is_none() {
            divisao(ui);
            contexto(ui, t);
        }
        if let Some(msg) = &self.mensagem {
            ui.add(egui::Label::new(msg).wrap());
        }
    }
    pub(super) fn abrir_selecionado(&mut self, pasta: &Path) {
        self.abrir(self.aplicativo.dados().2, pasta);
    }
    fn seletor(
        &mut self,
        ui: &mut egui::Ui,
        pasta: Option<&Path>,
        atalho: crate::atalhos::CombinacaoTeclas,
    ) {
        let (icone, nome, _) = self.aplicativo.dados();
        let largura = ui.available_width();
        let fundo = ui.painter().add(egui::Shape::Noop);
        let linha = ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 0.;
            let principal =
                egui::Button::image_and_text(icone.imagem(16.), format!("Abrir no {nome}"))
                    .image_tint_follows_text_color(true)
                    .frame_when_inactive(false)
                    .right_text("")
                    .min_size(egui::vec2(largura - 32., 30.));
            let resposta = ui.add_enabled(pasta.is_some(), principal);
            super::visual::rotulo(&resposta, &format!("Abrir no {nome}"));
            if resposta.on_hover_text(atalho.to_string()).clicked()
                && let Some(p) = pasta
            {
                self.abrir_selecionado(p);
            }
            let seta = ui.add(
                egui::Button::image(Icone::SetaBaixo.imagem(15.))
                    .image_tint_follows_text_color(true)
                    .frame_when_inactive(false)
                    .min_size(egui::vec2(32., 30.)),
            );
            super::visual::rotulo(&seta, "Escolher aplicativo");
            seta
        });
        let moldura = egui::Frame::popup(ui.style())
            .inner_margin(4)
            .corner_radius(5)
            .fill(ui.visuals().panel_fill)
            .stroke(egui::Stroke::new(1.5_f32, ui.visuals().weak_text_color()));
        let menu = egui::Popup::menu(&linha.inner);
        if menu.is_open() || ui.rect_contains_pointer(linha.response.rect) {
            ui.painter().set(
                fundo,
                egui::Shape::rect_filled(linha.response.rect, 5, ui.visuals().faint_bg_color),
            );
        }
        menu.anchor(linha.response.rect)
            .gap(4.)
            .width(largura)
            .frame(moldura)
            .show(|ui| {
                ui.spacing_mut().item_spacing.y = 0.;
                for app in [Aplicativo::Zed, Aplicativo::Arquivos] {
                    let (icone, nome, _) = app.dados();
                    let tecla = if self.aplicativo == app {
                        atalho.to_string()
                    } else {
                        String::new()
                    };
                    let botao = egui::Button::image_and_text(icone.imagem(16.), nome)
                        .image_tint_follows_text_color(true)
                        .frame_when_inactive(false)
                        .shortcut_text(tecla)
                        .min_size(egui::vec2(largura - 12., 28.));
                    if ui.add(botao).clicked() {
                        self.aplicativo = app;
                        ui.close();
                    }
                }
            });
    }
    fn scripts(&mut self, ui: &mut egui::Ui, pasta: Option<&Path>) {
        ui.add_enabled_ui(pasta.is_some(), |ui| {
            let Some(p) = pasta else {
                linha(ui, Icone::Mais, "Adicionar script do projeto", "");
                return;
            };
            let r = linha(ui, Icone::Mais, "Adicionar script do projeto", "");
            egui::Popup::menu(&r).width(240.).show(|ui| {
                ui.label("Comando do projeto");
                ui.add(egui::TextEdit::singleline(&mut self.script).hint_text("cargo test"));
                if ui
                    .add_enabled(
                        !self.script.trim().is_empty(),
                        egui::Button::new("Adicionar à sessão"),
                    )
                    .clicked()
                {
                    self.scripts
                        .entry(p.to_owned())
                        .or_default()
                        .push(std::mem::take(&mut self.script));
                    ui.close();
                }
            });
            if let Some(scripts) = self.scripts.get_mut(p) {
                scripts.retain(|cmd| {
                    ui.horizontal(|ui| {
                        if linha(ui, Icone::Terminal, cmd, "").clicked() {
                            self.acao = Some(Acao::Script(cmd.clone()));
                        }
                        !Icone::Limpar.botao(ui, "Remover script").clicked()
                    })
                    .inner
                });
            }
        });
    }
    fn abrir(&mut self, programa: &str, pasta: &Path) {
        match Command::new(programa).arg(pasta).spawn() {
            Ok(mut filho) => {
                std::thread::spawn(move || {
                    let _ = filho.wait();
                });
            }
            Err(e) => self.mensagem = Some(format!("{programa}: {e}")),
        }
    }
    pub(super) fn tem_checkout(&self) -> bool {
        !self.resultado.branch.is_empty()
    }
    fn seletor_branch(&mut self, ui: &mut egui::Ui) {
        let resumo = &self.resultado;
        let nome = if resumo.branch.is_empty() {
            if self.consulta.is_some() {
                "Consultando…"
            } else {
                "Sem repositório"
            }
        } else {
            &resumo.branch
        };
        let r = linha(ui, Icone::Git, nome, "⌄");
        self.menu_refs(&r, None);
    }
    fn menu_refs(&mut self, r: &egui::Response, thread: Option<&ThreadId>) {
        let resumo = &self.resultado;
        egui::Popup::menu(r)
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .width(250.)
            .show(|ui| {
                ui.horizontal(|ui| {
                    Icone::Busca.mostrar(ui);
                    ui.add(
                        egui::TextEdit::singleline(&mut self.busca)
                            .hint_text("Pesquisar refs…")
                            .desired_width(172.),
                    );
                    if Icone::Atualizar.botao(ui, "Atualizar Git").clicked() {
                        self.origem = None;
                    }
                });
                ui.separator();
                egui::ScrollArea::vertical()
                    .max_height(192.)
                    .show(ui, |ui| {
                        let filtro = self.busca.to_lowercase();
                        for (ref_git, remota) in &resumo.refs {
                            if !ref_git.to_lowercase().contains(&filtro) {
                                continue;
                            }
                            let atual = !remota && ref_git == &resumo.branch;
                            let tipo = if atual {
                                "atual"
                            } else if *remota {
                                "remoto"
                            } else {
                                "local"
                            };
                            let r = ui
                                .add(
                                    egui::Button::new(ref_git)
                                        .selected(atual)
                                        .frame_when_inactive(atual)
                                        .shortcut_text(tipo)
                                        .truncate()
                                        .min_size(egui::vec2(232., 26.)),
                                )
                                .on_hover_text(ref_git);
                            if r.clicked()
                                && let Some(id) = thread
                            {
                                self.inicio.escolhas.entry(id.clone()).or_default().base =
                                    (!atual).then(|| (ref_git.clone(), *remota));
                                ui.close();
                            } else if r.clicked() && !atual {
                                let opcao = if *remota { "--track " } else { "" };
                                self.acao = Some(Acao::Script(format!(
                                    "git switch {opcao}-- '{}'",
                                    ref_git.replace('\'', "'\"'\"'")
                                )));
                                ui.close();
                            }
                        }
                    });
            });
    }
    fn controles_git(&mut self, ui: &mut egui::Ui, pasta: Option<&Path>) {
        self.seletor_branch(ui);
        let resumo = &self.resultado;
        let publicar = !resumo.remoto && !resumo.branch.is_empty();
        let nome = if publicar {
            "Publicar repositório"
        } else {
            "Commit e push"
        };
        let r = linha(ui, Icone::Publicar, nome, "⌄");
        egui::Popup::menu(&r).show(|ui| {
            ui.weak("Preparar no terminal");
            if publicar
                && ui
                    .button("Publicar repositório privado no GitHub")
                    .clicked()
            {
                self.acao = Some(Acao::Script(
                    "gh repo create --private --source=. --remote=origin --push".into(),
                ));
                ui.close();
            }
            for (nome, cmd) in [
                ("Commit do índice", "git commit -m ''"),
                ("Push", "git push"),
                ("Commit e push", "git commit -m '' && git push"),
            ] {
                if ui
                    .add_enabled(!resumo.branch.is_empty(), egui::Button::new(nome))
                    .clicked()
                {
                    self.acao = Some(Acao::Script(cmd.into()));
                    ui.close();
                }
            }
        });
        let total = resumo.total();
        let botao = ui.horizontal(|ui| {
            let r = ui.add_sized(
                [ui.available_width() - 106., 30.],
                egui::Button::image_and_text(Icone::Diff.imagem(15.), "Alterações vs HEAD")
                    .image_tint_follows_text_color(true)
                    .frame_when_inactive(false)
                    .truncate(),
            );
            numeros(ui, total);
            r.clicked()
        });
        if botao.inner || botao.response.interact(egui::Sense::click()).clicked() {
            self.acao = Some(Acao::Diff);
        }
        dica(ui, &botao.response, |ui| {
            ui.weak("Arquivos rastreados vs HEAD");
            egui::Grid::new("categorias_git").show(ui, |ui| {
                for (categoria, n) in ["Código", "Testes", "Gerados", "Docs", "Total"]
                    .into_iter()
                    .zip(resumo.grupos.into_iter().chain([total]))
                {
                    ui.label(categoria);
                    numeros(ui, n);
                    ui.end_row();
                }
            });
        });
        if pasta.is_none() && ui.button("Abrir projeto…").clicked() {
            self.acao = Some(Acao::Arquivos);
        }
    }
}
#[derive(Debug)]
pub(super) enum Acao {
    Arquivos,
    Chat,
    Diff,
    Script(String),
}

fn dica(ui: &egui::Ui, r: &egui::Response, mostrar: impl FnOnce(&mut egui::Ui)) {
    if ui.rect_contains_pointer(r.rect) && !egui::Popup::is_any_open(ui.ctx()) {
        egui::Tooltip::for_widget(r).show(|ui| {
            ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
            mostrar(ui);
        });
    }
}
fn divisao(ui: &mut egui::Ui) {
    ui.add_space(5.);
    ui.separator();
    ui.add_space(6.);
}
fn linha(ui: &mut egui::Ui, icone: Icone, nome: &str, direita: &str) -> egui::Response {
    let mut b = egui::Button::image_and_text(icone.imagem(15.), nome)
        .image_tint_follows_text_color(true)
        .frame_when_inactive(false)
        .min_size(egui::vec2(0., 30.))
        .truncate();
    if !direita.is_empty() {
        b = b
            .right_text(direita)
            .min_size(egui::vec2(ui.available_width(), 30.));
    }
    ui.add(b)
}

fn agrupar(n: u64, separador: char) -> String {
    let mut texto = n.to_string();
    let mut i = texto.len();
    while i > 3 {
        i -= 3;
        texto.insert(i, separador);
    }
    texto
}
fn numeros(ui: &mut egui::Ui, (mais, menos): (u64, u64)) {
    if mais == 0 && menos == 0 {
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.weak("+0 -0");
        });
        return;
    }
    ui.colored_label(
        egui::Color32::from_rgb(43, 209, 159),
        format!("+{}", agrupar(mais, ',')),
    );
    ui.colored_label(
        ui.visuals().error_fg_color,
        format!("-{}", agrupar(menos, ',')),
    );
}

#[derive(Debug, Default)]
struct Resumo {
    branch: String,
    remoto: bool,
    refs: Vec<(String, bool)>,
    grupos: [(u64, u64); 4],
}
impl Resumo {
    fn total(&self) -> (u64, u64) {
        self.grupos
            .iter()
            .fold((0, 0), |(a, b), (x, y)| (a + x, b + y))
    }
    fn somar(&mut self, stats: &str) {
        for item in stats.split_terminator('\0') {
            let mut campos = item.splitn(3, '\t');
            let (Some(a), Some(b), Some(nome)) = (campos.next(), campos.next(), campos.next())
            else {
                continue;
            };
            let extensao = Path::new(nome)
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or_default();
            let grupo = if extensao.eq_ignore_ascii_case("lock")
                || nome.contains("__pycache__")
                || nome.contains(".generated.")
            {
                2
            } else if extensao.eq_ignore_ascii_case("md") || nome.starts_with("docs/") {
                3
            } else {
                usize::from(
                    nome.split('/')
                        .any(|n| matches!(n, "tests" | "test" | "__tests__"))
                        || nome.contains(".test.")
                        || nome.contains("_test."),
                )
            };
            self.grupos[grupo].0 += a.parse::<u64>().unwrap_or_default();
            self.grupos[grupo].1 += b.parse::<u64>().unwrap_or_default();
        }
    }
}
fn consultar(p: &Path) -> Result<Resumo, String> {
    let mut r = Resumo {
        branch: git(p, &["branch", "--show-current"])?.trim().to_owned(),
        remoto: !git(p, &["remote"])?.trim().is_empty(),
        ..Resumo::default()
    };
    if r.branch.is_empty() {
        git(p, &["rev-parse", "--short", "HEAD"])?
            .trim()
            .clone_into(&mut r.branch);
    }
    let refs = git(
        p,
        &[
            "for-each-ref",
            "--format=%(refname)",
            "refs/heads",
            "refs/remotes",
        ],
    )?;
    for linha in refs.lines() {
        if let Some(nome) = linha.strip_prefix("refs/heads/") {
            r.refs.push((nome.into(), false));
        }
        if let Some(nome) = linha.strip_prefix("refs/remotes/")
            && !nome.ends_with("/HEAD")
        {
            r.refs.push((nome.into(), true));
        }
    }
    r.refs
        .sort_by_key(|(nome, remoto)| (*remoto, nome != &r.branch));
    let mut args = vec![
        "diff",
        "--numstat",
        "-z",
        "--no-ext-diff",
        "--no-textconv",
        "--no-renames",
    ];
    if git(p, &["rev-parse", "--verify", "HEAD"]).is_ok() {
        args.push("HEAD");
    } else {
        args.push("--cached");
    }
    args.extend(["--", "."]);
    r.somar(&git(p, &args)?);
    Ok(r)
}

fn contexto(ui: &mut egui::Ui, t: Option<&crate::estado::EstadoThread>) {
    let uso = t.and_then(|t| {
        t.turnos
            .iter()
            .rev()
            .find_map(|turno| turno.uso.map(|u| (u, turno.janela, turno.cache)))
    });
    let Some(((entrada, saida), janela, cache)) = uso else {
        ui.horizontal(|ui| {
            ui.weak("Contexto");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.weak("Indisponível")
            });
        });
        return;
    };
    let total = entrada.saturating_add(saida);
    let limite = janela.filter(|n| *n > 0);
    let fracao = limite.map_or(0., |n| {
        let mil = u128::from(total.min(n)) * 1000 / u128::from(n);
        f32::from(u16::try_from(mil).unwrap_or(1000)) / 1000.
    });
    let curto = |n: u64| {
        if n >= 1000 {
            format!("{}k", n.saturating_add(500) / 1000)
        } else {
            n.to_string()
        }
    };
    let tokens = format!("Tokens · {entrada} entrada · {saida} saída");
    let r = ui
        .horizontal(|ui| {
            ui.weak("Contexto");
            ui.add(
                egui::ProgressBar::new(fracao)
                    .desired_width(82.)
                    .desired_height(4.)
                    .fill(ui.visuals().weak_text_color()),
            );
            ui.weak(limite.map_or_else(
                || curto(total),
                |n| format!("{} / {}", curto(total), curto(n)),
            ));
        })
        .response;
    super::visual::rotulo(&r, &tokens);
    dica(ui, &r, |ui| {
        if let Some(n) = limite {
            ui.label(format!("Contexto: {:.0}% usado", fracao * 100.));
            ui.label(format!(
                "{} de {} tokens",
                agrupar(total, '.'),
                agrupar(n, '.')
            ));
        }
        ui.label(format!(
            "Entrada: {}{}",
            agrupar(entrada, '.'),
            cache.map_or_else(String::new, |c| format!(", {} em cache", agrupar(c, '.')))
        ));
        ui.label(format!("Saída: {}", agrupar(saida, '.')));
    });
}

#[test]
fn resumo_do_git_separa_categorias_e_ignora_binarios() {
    let mut resumo = Resumo::default();
    resumo.somar(concat!(
        "9\t2\tsrc/app.rs\0",
        "-\t-\timg.png\0",
        "3\t1\tcrates/agi-ui/tests/ui.rs\0",
        "4\t0\tCargo.lock\0",
        "2\t1\tdocs/guia.md\0"
    ));
    assert_eq!(resumo.grupos, [(9, 2), (3, 1), (4, 0), (2, 1)]);
    assert_eq!(resumo.total(), (18, 4));
}
