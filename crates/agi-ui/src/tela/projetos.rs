use super::Icone;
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
    let copia = raiz.join("copia");
    isolar(&raiz, &copia)?;
    assert!(!consultar(&copia)?.contains("novo"));
    assert!(isolar(&raiz, &copia).is_err());
    std::fs::remove_dir_all(raiz)?;
    Ok(())
}

fn git(pasta: &Path, args: &[&str]) -> Result<String, String> {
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
fn isolar(pasta: &Path, copia: &Path) -> Result<(), String> {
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
            "HEAD",
        ],
    )?;
    Ok(())
}

#[derive(Debug, Default)]
pub(super) struct Projetos {
    pub aberto: bool,
    mostrar_pasta: bool,
    pasta: String,
    copia: String,
    origem: Option<PathBuf>,
    concluido: Option<agi_protocolo::Sequencia>,
    resultado: String,
    consulta: Option<Receiver<Result<String, String>>>,
    criando: Option<Receiver<Result<PathBuf, String>>>,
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
    pub fn botao_pasta(&mut self, ui: &mut egui::Ui) {
        if Icone::Pasta
            .controle(ui, "Abrir projeto", true, self.mostrar_pasta)
            .clicked()
        {
            self.mostrar_pasta = !self.mostrar_pasta;
        }
    }
    pub fn abrir(&mut self, ui: &mut egui::Ui, app: &mut EstadoApp) {
        if self.mostrar_pasta {
            ui.add(egui::TextEdit::singleline(&mut self.pasta).hint_text("/caminho/do/projeto"));
            if ui.button("Abrir em nova Thread").clicked() {
                match std::fs::canonicalize(&self.pasta) {
                    Ok(pasta) if pasta.is_dir() => {
                        app.abrir_projeto(pasta);
                        app.busca.clear();
                        self.pasta.clear();
                        self.mostrar_pasta = false;
                        self.aberto = true;
                    }
                    _ => app.registrar_aviso("Escolha uma pasta existente."),
                }
            }
        }
    }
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
                    isolar(&origem, &copia)?;
                    Ok(copia)
                }));
            }
        });
    }
    pub fn desenhar(&mut self, ctx: &egui::Context, app: &mut EstadoApp) {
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
        if !self.aberto {
            self.origem = None;
            return;
        }
        if ctx.available_rect().width() < 740. {
            let mut aberto = true;
            egui::Window::new("Ambiente")
                .open(&mut aberto)
                .default_width(290.)
                .vscroll(true)
                .show(ctx, |ui| self.conteudo(ui, ctx, app));
            self.aberto = aberto;
        } else {
            egui::SidePanel::right("ambiente")
                .default_width(260.)
                .max_width(ctx.available_rect().width() - 460.)
                .frame(super::visual::lateral(ctx))
                .show(ctx, |ui| self.conteudo(ui, ctx, app));
        }
    }
    fn conteudo(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, app: &EstadoApp) {
        ui.horizontal(|ui| {
            Icone::Computador.mostrar(ui);
            ui.strong("Ambiente local");
        });
        ui.separator();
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
        self.isolamento(ui, ctx, &pasta);
        ui.separator();
        let atualizar = ui
            .horizontal(|ui| {
                Icone::Git.mostrar(ui);
                ui.strong("Mudanças no Projeto");
                Icone::Atualizar.botao(ui, "Atualizar Git").clicked()
            })
            .inner;
        let atualizado = (!t.turno_em_andamento()).then_some(t.ultima_atividade_seq);
        if atualizar
            || self.origem.as_ref() != Some(&pasta)
            || (atualizado.is_some() && atualizado != self.concluido)
        {
            self.concluido = atualizado;
            self.origem = Some(pasta.clone());
            self.resultado.clear();
            self.consulta = Some(executar(ctx, move || consultar(&pasta)));
        }
        if let Some(res) = self.consulta.as_ref().and_then(|rx| rx.try_recv().ok()) {
            self.resultado = res.unwrap_or_else(|e| e);
            self.consulta = None;
        }
        if self.consulta.is_some() {
            ui.spinner();
        }
        egui::ScrollArea::both().show(ui, |ui| {
            for linha in self.resultado.lines() {
                let cor = if linha.starts_with("## ") {
                    ui.visuals().hyperlink_color
                } else if linha.starts_with('+') {
                    egui::Color32::from_rgb(103, 194, 157)
                } else if linha.starts_with('-') {
                    ui.visuals().error_fg_color
                } else {
                    ui.visuals().text_color()
                };
                ui.colored_label(cor, linha.strip_prefix("## ").unwrap_or(linha));
            }
        });
    }
}
