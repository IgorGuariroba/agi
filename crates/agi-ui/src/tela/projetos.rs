use crate::estado::EstadoApp;
use eframe::egui;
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
    assert!(consultar(&raiz)?.contains("novo"));
    git(&raiz, &["tag", "inicio"])?;
    git(&raiz, &["add", "novo"])?;
    git(
        &raiz,
        &[
            "-c",
            "user.name=Teste",
            "-c",
            "user.email=a@example.org",
            "commit",
            "-m",
            "segundo",
        ],
    )?;
    assert!(acoes::comparar(&raiz, "refs/tags/inicio", "HEAD")?.contains("+texto"));
    assert!(acoes::comparar(&raiz, "--help", "HEAD").is_err());
    std::fs::write(
        raiz.join("package.json"),
        r#"{"scripts":{"teste":"echo teste"}}"#,
    )?;
    assert_eq!(
        acoes::scripts(&raiz),
        vec![("teste".to_owned(), "echo teste".to_owned())]
    );
    let copia = raiz.join("copia com espaço");
    isolar(&raiz, &copia, "inicio")?;
    assert!(acoes::copias(&raiz)?.contains(&copia));
    assert!(!copia.join("novo").exists());
    assert!(!consultar(&copia)?.contains("novo"));
    assert!(isolar(&raiz, &copia, "HEAD").is_err());
    std::fs::remove_dir_all(raiz)?;
    Ok(())
}

fn git(pasta: &Path, args: &[&str]) -> Result<String, String> {
    let mut cmd = Command::new("git");
    cmd.current_dir(pasta)
        .env("GIT_TERMINAL_PROMPT", "0")
        .args([
            "--no-pager",
            "-c",
            "core.fsmonitor=false",
            "-c",
            "color.ui=false",
        ])
        .args(args);
    acoes::comando(cmd)
}
fn consultar(pasta: &Path) -> Result<String, String> {
    let status = git(pasta, &["status", "--short", "--branch"])?;
    let mut texto = status;
    for (titulo, args) in [
        (
            "No índice",
            vec!["diff", "--cached", "--no-ext-diff", "--no-textconv"],
        ),
        ("Na pasta", vec!["diff", "--no-ext-diff", "--no-textconv"]),
    ] {
        let diff = git(pasta, &args)?;
        if !diff.is_empty() {
            use std::fmt::Write;
            let _ = write!(texto, "\n{titulo}\n{diff}");
        }
    }
    Ok(texto)
}

#[derive(Debug, Default)]
pub(super) struct Projetos {
    pub aberto: bool,
    pasta: String,
    copia: String,
    origem: Option<PathBuf>,
    thread: Option<agi_protocolo::ThreadId>,
    concluido: Option<agi_protocolo::Sequencia>,
    resultado: String,
    consulta: Option<Receiver<Painel>>,
    painel: Painel,
    acao: Option<Receiver<Result<Resposta, String>>>,
    busca: String,
    base: String,
    destino: String,
    mensagem: String,
    script: String,
    nome_script: String,
    lado: bool,
    aviso: String,
}
fn executar<T: Send + 'static>(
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
    pub fn abrir(&mut self, ui: &mut egui::Ui, app: &mut EstadoApp) {
        ui.collapsing("Abrir projeto", |ui| {
            ui.add(egui::TextEdit::singleline(&mut self.pasta).hint_text("/caminho/do/projeto"));
            if ui.button("Abrir em nova Thread").clicked() {
                match std::fs::canonicalize(&self.pasta) {
                    Ok(pasta) if pasta.is_dir() => {
                        app.abrir_projeto(pasta);
                        app.busca.clear();
                        self.pasta.clear();
                        self.aberto = true;
                    }
                    _ => app.registrar_aviso("Escolha uma pasta existente."),
                }
            }
        });
    }
    pub fn desenhar(&mut self, ctx: &egui::Context, app: &mut EstadoApp) {
        if self.thread != app.thread_ativa {
            self.acao = None;
            self.consulta = None;
            self.origem = None;
        }
        self.receber(app);
        if !self.aberto {
            return;
        }
        egui::SidePanel::right("ambiente")
            .default_width(310.)
            .show(ctx, |ui| {
                ui.heading("Ambiente local");
                let Some(t) = app.thread_ativa() else {
                    ui.weak("Selecione uma Thread.");
                    return;
                };
                ui.collapsing(format!("Contexto · {} turnos", t.turnos.len()), |ui| {
                    ui.weak("Últimos pedidos da Thread");
                    for turno in t.turnos.iter().rev().take(3) {
                        if let Some(pedido) = &turno.pedido {
                            ui.label(format!(
                                "#{} · {}",
                                turno.numero,
                                pedido.chars().take(100).collect::<String>()
                            ));
                        }
                    }
                });
                if let Some((entrada, saida)) = t.turnos.last().and_then(|turno| turno.uso) {
                    ui.label(format!("Tokens · {entrada} entrada · {saida} saída"));
                } else {
                    ui.weak("Uso ainda não informado pelo agente");
                }
                let Some(pasta) = app
                    .projetos
                    .iter()
                    .find(|p| p.id == t.projeto)
                    .and_then(|p| p.caminho.clone())
                else {
                    ui.weak("Pasta padrão do daemon. Abra um projeto para consultar o Git.");
                    return;
                };
                ui.label(pasta.display().to_string());
                ui.strong("Mudanças no Projeto");
                let atualizado = (!t.turno_em_andamento()).then_some(t.ultima_atividade_seq);
                if self.origem.as_ref() != Some(&pasta) {
                    *self = Self {
                        aberto: true,
                        origem: Some(pasta.clone()),
                        base: "HEAD".into(),
                        destino: "HEAD".into(),
                        thread: app.thread_ativa.clone(),
                        ..Self::default()
                    };
                    self.atualizar(ctx, pasta.clone());
                }
                if atualizado.is_some()
                    && atualizado != self.concluido
                    && self.consulta.is_none()
                    && self.acao.is_none()
                {
                    self.atualizar(ctx, pasta.clone());
                }
                if self.consulta.is_some() {
                    self.concluido = atualizado;
                }
                if self.consulta.is_some() || self.acao.is_some() {
                    ui.spinner();
                }
                egui::ScrollArea::vertical().show(ui, |ui| {
                    ui.add_enabled_ui(self.acao.is_none() && self.consulta.is_none(), |ui| {
                        self.controles(ui, &pasta);
                    });
                    ui.label(&self.aviso);
                    ui.horizontal(|ui| {
                        ui.selectable_value(&mut self.lado, false, "Unificado");
                        ui.selectable_value(&mut self.lado, true, "Lado a lado");
                    });
                    egui::ScrollArea::horizontal().show(ui, |ui| {
                        if self.lado {
                            colunas(ui, &self.resultado);
                        } else {
                            ui.monospace(&self.resultado);
                        }
                    });
                });
            });
    }
    fn atualizar(&mut self, ctx: &egui::Context, pasta: PathBuf) {
        self.consulta = Some(executar(ctx, move || Painel {
            refs: git(
                &pasta,
                &[
                    "for-each-ref",
                    "--format=%(refname)",
                    "refs/heads",
                    "refs/remotes",
                    "refs/tags",
                ],
            )
            .unwrap_or_default()
            .lines()
            .map(str::to_owned)
            .collect(),
            copias: acoes::copias(&pasta).unwrap_or_default(),
            scripts: acoes::scripts(&pasta),
            status: consultar(&pasta).unwrap_or_else(|e| e),
        }));
    }
    fn receber(&mut self, app: &mut EstadoApp) {
        if let Some(res) = receber(&mut self.consulta) {
            match res {
                Ok(mut painel) => {
                    self.resultado = std::mem::take(&mut painel.status);
                    self.painel = painel;
                }
                Err(e) => self.aviso = e,
            }
        }
        if let Some(res) = receber(&mut self.acao) {
            match res.and_then(std::convert::identity) {
                Ok(Resposta::Atualizar(s)) => {
                    self.aviso = s;
                    self.concluido = None;
                }
                Ok(Resposta::Abrir(p)) => {
                    app.abrir_projeto(p);
                    self.copia.clear();
                    self.origem = None;
                }
                Ok(Resposta::Texto(s)) => self.resultado = s,
                Ok(Resposta::Commit(s, status)) => {
                    self.mensagem.clear();
                    self.aviso = s;
                    self.resultado = status;
                }
                Err(e) => self.aviso = e,
            }
        }
    }
    fn referencias(&mut self, ui: &mut egui::Ui, pasta: &Path) {
        let ctx = ui.ctx().clone();
        ui.collapsing("Branches e referências", |ui| {
            ui.add(egui::TextEdit::singleline(&mut self.busca).hint_text("Buscar branch ou tag"));
            let filtro = self.busca.to_lowercase();
            egui::ScrollArea::vertical()
                .max_height(140.)
                .show(ui, |ui| {
                    for nome in self
                        .painel
                        .refs
                        .iter()
                        .filter(|n| n.to_lowercase().contains(&filtro))
                    {
                        ui.horizontal(|ui| {
                            if ui.button("De").clicked() {
                                self.base.clone_from(nome);
                            }
                            if ui.button("Até").clicked() {
                                self.destino.clone_from(nome);
                            }
                            if let Some(branch) = nome.strip_prefix("refs/heads/")
                                && ui
                                    .button("Usar")
                                    .on_hover_text("Trocar a branch da pasta atual")
                                    .clicked()
                            {
                                let (p, b) = (pasta.to_owned(), branch.to_owned());
                                self.acao = Some(executar(&ctx, move || {
                                    git(&p, &["switch", "--no-guess", "--", &b])?;
                                    Ok(Resposta::Atualizar(format!("Branch atual · {b}")))
                                }));
                            }
                            ui.label(nome);
                        });
                    }
                });
        });
        ui.horizontal(|ui| {
            ui.label("De");
            ui.text_edit_singleline(&mut self.base);
        });
        ui.horizontal(|ui| {
            ui.label("Até");
            ui.text_edit_singleline(&mut self.destino);
        });
        if ui.button("Comparar referências").clicked() {
            let (p, de, ate) = (pasta.to_owned(), self.base.clone(), self.destino.clone());
            self.acao = Some(executar(&ctx, move || {
                acoes::comparar(&p, &de, &ate).map(Resposta::Texto)
            }));
        }
    }
    fn scripts(&mut self, ui: &mut egui::Ui, pasta: &Path) {
        let ctx = ui.ctx().clone();
        ui.collapsing("Scripts do projeto", |ui| {
            ui.collapsing("Adicionar script do projeto", |ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut self.nome_script).hint_text("Nome do script"),
                );
                ui.add(egui::TextEdit::singleline(&mut self.script).hint_text("Comando npm"));
                let nome = self.nome_script.trim();
                let valido = !nome.is_empty()
                    && !nome.starts_with('-')
                    && nome
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b":_-".contains(&b))
                    && !self.script.trim().is_empty()
                    && !self.painel.scripts.iter().any(|(n, _)| n == nome);
                if ui
                    .add_enabled(valido, egui::Button::new("Adicionar ao package.json"))
                    .clicked()
                {
                    let (p, n, script) = (pasta.to_owned(), nome.to_owned(), self.script.clone());
                    self.acao = Some(executar(&ctx, move || {
                        if !p.join("package.json").is_file() {
                            return Err("O projeto precisa de um package.json.".into());
                        }
                        let mut cmd = Command::new("npm");
                        cmd.current_dir(p)
                            .args(["pkg", "set", &format!("scripts.{n}={script}")]);
                        acoes::comando(cmd)?;
                        Ok(Resposta::Atualizar(format!("Script {n} adicionado.")))
                    }));
                }
            });
            if self.painel.scripts.is_empty() {
                ui.weak("Nenhum script em package.json.");
            }
            for (nome, script) in &self.painel.scripts {
                ui.monospace(script);
                if ui.button(format!("Executar npm run {nome}")).clicked() {
                    let (p, n) = (pasta.to_owned(), nome.clone());
                    self.acao = Some(executar(&ctx, move || {
                        let mut cmd = Command::new("npm");
                        cmd.current_dir(p).args(["run", "--", &n]);
                        acoes::comando(cmd)
                            .map(|s| Resposta::Texto(format!("Script concluído.\n{s}")))
                    }));
                }
            }
        });
    }
    fn controles(&mut self, ui: &mut egui::Ui, pasta: &Path) {
        let ctx = ui.ctx().clone();
        ui.horizontal_wrapped(|ui| {
            if ui.button("Atualizar Git").clicked() {
                self.aviso.clear();
                self.atualizar(&ctx, pasta.to_owned());
            }
            for (nome, programa) in [("Zed", "zed"), ("Abrir pasta", "xdg-open")] {
                if ui.button(nome).clicked() {
                    let p = pasta.to_owned();
                    self.acao = Some(executar(&ctx, move || {
                        acoes::abrir(&p, programa)?;
                        Ok(Resposta::Texto(format!("{programa} iniciado.")))
                    }));
                }
            }
        });
        self.referencias(ui, pasta);
        ui.collapsing("Thread isolada", |ui| {
            for caminho in &self.painel.copias {
                if ui
                    .button(format!("Reutilizar {}", caminho.display()))
                    .clicked()
                {
                    let p = caminho.clone();
                    self.acao = Some(executar(&ctx, move || {
                        git(&p, &["rev-parse", "--show-toplevel"])?;
                        Ok(Resposta::Abrir(p))
                    }));
                }
            }
            ui.weak(format!(
                "Nova worktree em {}, sem branch. A pasta permanece ao fechar.",
                self.base
            ));
            ui.add(egui::TextEdit::singleline(&mut self.copia).hint_text("/nova/pasta"));
            if ui.button("Criar e abrir").clicked() {
                let (p, c, base) = (
                    pasta.to_owned(),
                    PathBuf::from(&self.copia),
                    self.base.clone(),
                );
                self.acao = Some(executar(&ctx, move || {
                    isolar(&p, &c, &base)?;
                    Ok(Resposta::Abrir(c))
                }));
            }
        });
        ui.collapsing("Commit", |ui| {
            ui.add(egui::TextEdit::multiline(&mut self.mensagem).hint_text("Mensagem do commit"));
            if ui
                .add_enabled(
                    !self.mensagem.trim().is_empty(),
                    egui::Button::new("Commit das mudanças no índice"),
                )
                .clicked()
            {
                let (p, msg) = (pasta.to_owned(), self.mensagem.clone());
                self.acao = Some(executar(&ctx, move || {
                    let s = git(&p, &["commit", "-m", &msg])?;
                    Ok(Resposta::Commit(s, consultar(&p).unwrap_or_else(|e| e)))
                }));
            }
        });
        self.scripts(ui, pasta);
        ui.separator();
        if self.acao.is_some() {
            self.aviso.clear();
        }
    }
}

mod acoes;
use acoes::isolar;
#[derive(Debug, Default)]
struct Painel {
    refs: Vec<String>,
    copias: Vec<PathBuf>,
    scripts: Vec<(String, String)>,
    status: String,
}
#[derive(Debug)]
enum Resposta {
    Abrir(PathBuf),
    Atualizar(String),
    Texto(String),
    Commit(String, String),
}
fn receber<T>(slot: &mut Option<Receiver<T>>) -> Option<Result<T, String>> {
    let res = match slot.as_ref()?.try_recv() {
        Ok(v) => Ok(v),
        Err(mpsc::TryRecvError::Empty) => return None,
        Err(mpsc::TryRecvError::Disconnected) => Err("Operação interrompida.".into()),
    };
    *slot = None;
    Some(res)
}

fn colunas(ui: &mut egui::Ui, diff: &str) {
    let (mut antes, mut depois) = (String::new(), String::new());
    let mut removidas = Vec::new();
    let mut novas = Vec::new();
    for linha in diff.lines().chain(std::iter::once("")) {
        if linha.starts_with('-') {
            removidas.push(linha);
            continue;
        }
        if linha.starts_with('+') {
            novas.push(linha);
            continue;
        }
        for i in 0..removidas.len().max(novas.len()) {
            antes.push_str(removidas.get(i).unwrap_or(&""));
            antes.push('\n');
            depois.push_str(novas.get(i).unwrap_or(&""));
            depois.push('\n');
        }
        removidas.clear();
        novas.clear();
        for texto in [&mut antes, &mut depois] {
            texto.push_str(linha);
            texto.push('\n');
        }
    }
    ui.horizontal_top(|ui| {
        ui.monospace(antes);
        ui.separator();
        ui.monospace(depois);
    });
}

#[test]
fn selecionar_referencia_nao_executa_comando() {
    use egui_kittest::{Harness, kittest::Queryable as _};
    let mut projeto = Projetos::default();
    projeto.painel.refs.push("refs/heads/minha".into());
    {
        let mut tela = Harness::new_ui(|ui| projeto.referencias(ui, Path::new(".")));
        tela.get_by_label("Branches e referências").click();
        tela.run();
        tela.get_by_role_and_label(egui::accesskit::Role::Button, "De")
            .click();
        tela.run();
    }
    assert_eq!(projeto.base, "refs/heads/minha");
    assert!(projeto.acao.is_none());
}
