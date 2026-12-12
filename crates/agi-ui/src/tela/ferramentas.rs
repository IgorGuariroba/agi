use super::{AppUi, EstadoApp, ThreadId, TransporteDaemon, terminal::Terminal};
use eframe::egui::{self, Key, Ui};
use std::{
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::mpsc::{self, Receiver},
};

#[derive(Debug, Default)]
pub(super) struct Ferramentas {
    pub aberto: bool,
    abas: Vec<Key>,
    ativa: Option<Key>,
    inferior: bool,
    expandida: bool,
    terminal: Terminal,
    projeto: Option<PathBuf>,
    pasta: PathBuf,
    arquivo: String,
    resultado: String,
    tarefa: Option<Receiver<String>>,
    ditado: Option<Receiver<String>>,
    paralelo: Option<ThreadId>,
    navegador: super::navegador::Navegador,
}
const ABAS: [(Key, &str); 8] = [
    (Key::B, "Navegador"),
    (Key::T, "Terminal"),
    (Key::F, "Arquivos"),
    (Key::D, "Diff"),
    (Key::P, "Pull request"),
    (Key::L, "Itens vinculados"),
    (Key::M, "Dispositivo"),
    (Key::S, "Chat paralelo"),
];

pub(super) fn pasta(app: &EstadoApp) -> Option<PathBuf> {
    let t = app.thread_ativa()?;
    app.projetos
        .iter()
        .find(|p| p.id == t.projeto)?
        .caminho
        .clone()
}

impl<T: TransporteDaemon> AppUi<T> {
    pub(super) fn painel_ferramentas(&mut self, ctx: &egui::Context) {
        if !self.ferramentas.aberto {
            return;
        }
        let inferior = self.ferramentas.inferior;
        let expandida = self.ferramentas.expandida;
        let mostrar = |ui: &mut Ui| {
            self.ferramentas.barra(ui);
            let local = (!self.remota()).then(|| pasta(&self.estado)).flatten();
            if self.ferramentas.projeto != local {
                self.ferramentas.projeto.clone_from(&local);
                self.ferramentas.pasta = local.clone().unwrap_or_default();
                self.ferramentas.arquivo.clear();
                self.ferramentas.tarefa = None;
                self.ferramentas.resultado.clear();
            }
            match self.ferramentas.ativa {
                None => self.ferramentas.menu(ui),
                Some(Key::B) => self.ferramentas.navegador.mostrar(ui),
                Some(Key::S) => self.paralelo(ui),
                Some(Key::L) => links(ui, &self.estado),
                Some(Key::D) => {
                    if self.remota() {
                        ui.label("Diff local indisponível via SSH");
                    } else {
                        self.ferramentas.ativa = None;
                        self.ferramentas.abas.retain(|a| *a != Key::D);
                        self.projetos.aberto = true;
                        self.ferramentas.aberto = false;
                        ui.ctx().request_repaint();
                    }
                }
                Some(Key::M) => self.ferramentas.dispositivo(ui),
                Some(k) => {
                    if let Some(p) = local {
                        match k {
                            Key::T => self.ferramentas.terminal.mostrar(ui, &p),
                            Key::F => self.ferramentas.arquivos(ui, &p, &mut self.estado),
                            _ => self.ferramentas.pr(ui, &p),
                        }
                    } else {
                        ui.label("Abra um projeto local para usar esta ferramenta.");
                    }
                }
            }
        };

        if expandida {
            egui::Window::new("Ferramentas ampliadas")
                .default_size(ctx.content_rect().size() * 0.85)
                .show(ctx, mostrar);
        } else if inferior {
            egui::TopBottomPanel::bottom("ferramentas")
                .resizable(true)
                .default_height(240.)
                .show(ctx, mostrar);
        } else {
            egui::SidePanel::right("ferramentas_lateral")
                .default_width(365.)
                .show(ctx, mostrar);
        }
    }

    fn paralelo(&mut self, ui: &mut Ui) {
        ui.menu_button("Escolher Thread", |ui| {
            for id in &self.estado.ordem_threads {
                if Some(id) != self.estado.thread_ativa.as_ref()
                    && ui
                        .button(self.estado.threads[id].titulo_exibido())
                        .clicked()
                {
                    self.ferramentas.paralelo = Some(id.clone());
                    ui.close();
                }
            }
        });
        if ui.button("Nova conversa paralela").clicked() {
            let anterior = self.estado.thread_ativa.clone();
            let projeto = self.estado.thread_ativa().map(|t| t.projeto.clone());
            if anterior.is_none() {
                self.estado.criar_thread_local(None);
            }
            let principal = self.estado.thread_ativa.clone();
            self.ferramentas.paralelo = Some(self.estado.criar_thread_local(projeto));
            self.estado.thread_ativa = principal;
        }
        let Some(id) = self
            .ferramentas
            .paralelo
            .clone()
            .filter(|id| Some(id) != self.estado.thread_ativa.as_ref())
        else {
            return;
        };
        let conectado = self.estado.conectado();
        let Some(t) = self.estado.threads.get_mut(&id) else {
            return;
        };
        if ui
            .link(t.titulo_exibido())
            .on_hover_text("Trocar com a conversa principal")
            .clicked()
        {
            self.ferramentas.paralelo = self.estado.thread_ativa.replace(id);
            return;
        }
        egui::ScrollArea::vertical()
            .id_salt("paralelo")
            .max_height((ui.available_height() - 105.).max(30.))
            .stick_to_bottom(true)
            .show(ui, |ui| {
                for turno in &t.turnos {
                    ui.strong(turno.pedido.as_deref().unwrap_or_default());
                    ui.label(&turno.resposta);
                }
                ui.weak(t.situacao().rotulo());
                if t.total_aprovacoes_pendentes() > 0 {
                    ui.label("Abra a conversa para revisar as aprovações.");
                }
            });
        ui.text_edit_multiline(&mut t.rascunho);
        if ui
            .add_enabled(
                conectado && !t.rascunho.trim().is_empty(),
                egui::Button::new("Enviar em paralelo"),
            )
            .clicked()
        {
            let texto = t.rascunho.clone();
            let modelo = (!t.modelo.is_empty()).then(|| t.modelo.clone());
            let esforco = t.esforco;
            if let Some(cmd) =
                self.estado
                    .preparar_envio_configurado(Some(id), &texto, modelo, esforco)
            {
                self.despachar(&cmd);
            }
        }
    }
}

fn links(ui: &mut Ui, app: &EstadoApp) {
    let mut urls = std::collections::BTreeSet::new();
    if let Some(t) = app.thread_ativa() {
        for turno in &t.turnos {
            for texto in [turno.pedido.as_deref().unwrap_or_default(), &turno.resposta] {
                for s in texto.split(|c: char| c.is_whitespace() || "()<>[]\"'`".contains(c)) {
                    if s.starts_with("https://") || s.starts_with("http://") {
                        urls.insert(s.trim_end_matches(['.', ',', ';']));
                    }
                }
            }
        }
    }
    if urls.is_empty() {
        ui.weak("Os links da conversa aparecerão aqui.");
    }
    egui::ScrollArea::vertical().show(ui, |ui| {
        for url in urls {
            ui.hyperlink(url);
        }
    });
}

impl Ferramentas {
    fn barra(&mut self, ui: &mut Ui) {
        ui.horizontal_wrapped(|ui| {
            for k in self.abas.clone() {
                let nome = ABAS.iter().find(|(a, _)| *a == k).map_or("", |(_, n)| *n);
                if ui.selectable_label(self.ativa == Some(k), nome).clicked() {
                    self.ativa = Some(k);
                }
                if ui
                    .small_button("×")
                    .on_hover_text(format!("Fechar {nome}"))
                    .clicked()
                {
                    self.abas.retain(|a| *a != k);
                    if self.ativa == Some(k) {
                        self.ativa = self.abas.last().copied();
                    }
                    if k == Key::B {
                        self.navegador = super::navegador::Navegador::default();
                    }
                    if k == Key::T {
                        self.terminal = Terminal::default();
                    }
                }
            }
            if ui.button("+").on_hover_text("Abrir ferramenta").clicked() {
                self.ativa = None;
            }
            ui.toggle_value(&mut self.inferior, "Embaixo");
            ui.toggle_value(&mut self.expandida, "Ampliar");
            if ui.button("Ocultar").clicked() {
                self.aberto = false;
            }
        });
        ui.separator();
    }

    fn menu(&mut self, ui: &mut Ui) {
        ui.heading("Abrir ferramenta");
        for (k, n) in ABAS {
            ui.horizontal(|ui| {
                if ui.button(n).clicked()
                    || (!ui.ctx().wants_keyboard_input()
                        && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, k)))
                {
                    if !self.abas.contains(&k) {
                        self.abas.push(k);
                    }
                    self.ativa = Some(k);
                }
                ui.weak(k.name());
            });
        }
    }

    fn arquivos(&mut self, ui: &mut Ui, raiz: &Path, app: &mut EstadoApp) {
        ui.label(self.pasta.display().to_string());
        if self.pasta != raiz && ui.button("↑ Pasta superior").clicked() {
            self.pasta.pop();
            self.arquivo.clear();
        }
        egui::ScrollArea::vertical()
            .max_height(ui.available_height() * 0.45)
            .show(ui, |ui| {
                let Ok(dir) = std::fs::read_dir(&self.pasta) else {
                    ui.label("Pasta indisponível");
                    return;
                };
                let mut itens: Vec<_> = dir.flatten().take(2000).collect();
                itens.sort_by_key(std::fs::DirEntry::file_name);
                for item in itens {
                    let Ok(tipo) = item.file_type() else { continue };
                    if tipo.is_symlink() {
                        continue;
                    }
                    let nome = item.file_name().to_string_lossy().into_owned();
                    if tipo.is_dir() {
                        if ui.link(format!("{nome}/")).clicked() {
                            self.pasta = item.path();
                            self.arquivo.clear();
                        }
                    } else if tipo.is_file() {
                        ui.horizontal(|ui| {
                            if ui
                                .small_button("@")
                                .on_hover_text("Referenciar no pedido")
                                .clicked()
                                && let Some(t) = app
                                    .thread_ativa
                                    .as_ref()
                                    .and_then(|id| app.threads.get_mut(id))
                            {
                                use std::fmt::Write;
                                let _ = write!(
                                    t.rascunho,
                                    " @{} ",
                                    item.path()
                                        .strip_prefix(raiz)
                                        .unwrap_or(&item.path())
                                        .display()
                                );
                            }
                            if ui.button(nome).clicked() {
                                self.arquivo =
                                    ler_arquivo(&item.path()).unwrap_or_else(|e| e.to_string());
                            }
                        });
                    }
                }
            });
        ui.separator();
        egui::ScrollArea::both().id_salt("conteudo").show(ui, |ui| {
            ui.monospace(&self.arquivo);
        });
    }

    fn executar(&mut self, ui: &Ui, mut cmd: Command) {
        let (tx, rx) = mpsc::channel();
        self.tarefa = Some(rx);
        let ctx = ui.ctx().clone();
        std::thread::spawn(move || {
            let resultado = cmd.stdin(Stdio::null()).output().map_or_else(
                |e| {
                    format!(
                        "Falha ao iniciar {} · {e}",
                        cmd.get_program().to_string_lossy()
                    )
                },
                |s| {
                    format!(
                        "{}\n{}",
                        String::from_utf8_lossy(&s.stdout),
                        String::from_utf8_lossy(&s.stderr)
                    )
                },
            );
            let _ = tx.send(resultado);
            ctx.request_repaint();
        });
    }
    fn saida(&mut self, ui: &mut Ui) {
        if let Some(rx) = &self.tarefa {
            if let Ok(s) = rx.try_recv() {
                self.resultado = s;
                self.tarefa = None;
            } else {
                ui.spinner();
            }
        }
        egui::ScrollArea::vertical().show(ui, |ui| {
            ui.label(&self.resultado);
        });
    }
    fn dispositivo(&mut self, ui: &mut Ui) {
        ui.label("Espelhe e controle um Android conectado via USB com scrcpy.");
        if ui.button("Conectar dispositivo").clicked() {
            self.executar(ui, Command::new("scrcpy"));
        }
        self.saida(ui);
    }
    fn pr(&mut self, ui: &mut Ui, p: &Path) {
        ui.label("Pull requests abertos neste repositório");
        if ui.button("Consultar pelo GitHub CLI").clicked() {
            let mut cmd = Command::new("gh");
            cmd.current_dir(p).env("GH_PROMPT_DISABLED","1").args(["pr","list","--limit","40","--json","number,title,url,headRefName,reviewDecision","--template","{{range .}}#{{.number}} · {{.title}}\n{{.headRefName}} · {{.reviewDecision}}\n{{.url}}\n\n{{end}}"]);
            self.executar(ui, cmd);
        }
        self.saida(ui);
    }
}
fn ler_arquivo(p: &Path) -> std::io::Result<String> {
    use std::io::Read;
    let mut texto = String::new();
    std::fs::File::open(p)?
        .take(256_000)
        .read_to_string(&mut texto)?;
    Ok(texto)
}

const COMANDOS: [(&str, Key); 8] = [
    ("/navegador", Key::B),
    ("/terminal", Key::T),
    ("/arquivos", Key::F),
    ("/diff", Key::D),
    ("/prs", Key::P),
    ("/links", Key::L),
    ("/dispositivo", Key::M),
    ("/paralelo", Key::S),
];

impl<T: TransporteDaemon> AppUi<T> {
    pub(super) fn comando_local(&mut self, texto: &str) -> bool {
        let Some((_, tecla)) = COMANDOS.iter().find(|(cmd, _)| *cmd == texto.trim()) else {
            return false;
        };
        self.abrir_aba(*tecla);
        self.rascunho().clear();
        true
    }
    fn abrir_aba(&mut self, k: Key) {
        self.projetos.aberto = false;
        self.ferramentas.aberto = true;
        self.ferramentas.ativa = Some(k);
        if !self.ferramentas.abas.contains(&k) {
            self.ferramentas.abas.push(k);
        }
    }
    fn rascunho(&mut self) -> &mut String {
        self.estado
            .thread_ativa
            .as_ref()
            .and_then(|id| self.estado.threads.get_mut(id))
            .map_or(&mut self.estado.rascunho_inicial, |t| &mut t.rascunho)
    }
    pub(super) fn auxiliares(&mut self, ui: &mut Ui, editor: &egui::Response) {
        ui.horizontal_wrapped(|ui| {
            if ui.button("@ Arquivos").clicked() {
                self.abrir_aba(Key::F);
            }
            ui.menu_button("$ Skills", |ui| {
                if self.remota() {
                    ui.label("Digite $nome para referenciar uma skill remota.");
                    return;
                }
                let mut dirs = Vec::new();
                if let Some(p) = pasta(&self.estado) {
                    dirs.push(p.join(".agents/skills"));
                    dirs.push(p.join(".claude/skills"));
                }
                if let Some(home) = std::env::var_os("HOME") {
                    dirs.push(PathBuf::from(home).join(".codex/skills"));
                }
                let mut nomes = std::collections::BTreeSet::new();
                for dir in dirs {
                    for item in std::fs::read_dir(dir).into_iter().flatten().flatten() {
                        if item.path().join("SKILL.md").is_file() {
                            nomes.insert(item.file_name().to_string_lossy().into_owned());
                        }
                    }
                }
                if nomes.is_empty() {
                    ui.weak("Nenhuma skill encontrada.");
                }
                egui::ScrollArea::vertical()
                    .max_height(220.)
                    .show(ui, |ui| {
                        for nome in nomes {
                            if ui.button(&nome).clicked() {
                                self.rascunho().push_str(" $");
                                self.rascunho().push_str(&nome);
                                self.rascunho().push(' ');
                                ui.close();
                                editor.request_focus();
                            }
                        }
                    });
            });
            ui.menu_button("/ Comandos", |ui| {
                for (nome, k) in COMANDOS {
                    if ui.button(nome).clicked() {
                        self.abrir_aba(k);
                        ui.close();
                    }
                }
            });
            if ui
                .button("Ditar")
                .on_hover_text("Iniciar ou parar o ditado do Omarchy no campo de pedido")
                .clicked()
            {
                editor.request_focus();
                let ctx = ui.ctx().clone();
                let (tx, rx) = mpsc::channel();
                self.ferramentas.ditado = Some(rx);
                std::thread::spawn(move || {
                    let res = Command::new("omarchy-dictation").arg("toggle").output();
                    let _ = tx.send(match res {
                        Ok(s) if s.status.success() => String::new(),
                        Ok(s) => {
                            format!("Falha no ditado · {}", String::from_utf8_lossy(&s.stderr))
                        }
                        Err(e) => format!("Ditado indisponível · omarchy-dictation · {e}"),
                    });
                    ctx.request_repaint();
                });
            }
            if let Some(rx) = &self.ferramentas.ditado
                && let Ok(msg) = rx.try_recv()
            {
                self.ferramentas.ditado = None;
                if !msg.is_empty() {
                    self.estado.registrar_aviso(msg);
                }
            }
        });
    }
}
