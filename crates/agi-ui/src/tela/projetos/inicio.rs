use super::{
    EstadoApp, Icone, Path, PathBuf, Projetos, Receiver, ThreadId, egui, executar, git, isolar,
    pasta_ativa,
};

pub(in crate::tela) fn primeiro(app: &EstadoApp) -> bool {
    app.thread_ativa()
        .is_none_or(|t| t.turnos.is_empty() && t.envio.is_none() && t.fila.is_empty())
}

#[derive(Debug, Default, Clone)]
pub(super) struct Escolha {
    isolada: bool,
    pub(super) base: Option<(String, bool)>,
}

#[derive(Debug)]
struct Preparo {
    id: ThreadId,
    origem: PathBuf,
    texto: String,
    anexos: Vec<PathBuf>,
    resultado: Receiver<Result<PathBuf, String>>,
}

#[derive(Debug, Default)]
pub(super) struct Inicio {
    pub(super) escolhas: std::collections::HashMap<ThreadId, Escolha>,
    pendente: Option<Preparo>,
}

impl Escolha {
    fn aplicar(&self, pasta: &Path) -> Result<PathBuf, String> {
        if self.isolada {
            let nome = pasta
                .file_name()
                .ok_or("Projeto sem nome")?
                .to_string_lossy();
            let instante = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_err(|e| e.to_string())?
                .as_nanos();
            let copia = pasta.with_file_name(format!("{nome}-agi-{instante}"));
            let base = self.base.as_ref().map_or_else(
                || "HEAD".into(),
                |(nome, remota)| {
                    format!("refs/{}/{nome}", if *remota { "remotes" } else { "heads" })
                },
            );
            isolar(pasta, &copia, &base)?;
            return Ok(copia);
        }
        if let Some((nome, remota)) = &self.base {
            if *remota {
                git(pasta, &["switch", "--track", "--", nome])?;
            } else {
                git(pasta, &["switch", "--", nome])?;
            }
        }
        Ok(pasta.to_owned())
    }
}

impl Projetos {
    pub(in crate::tela) fn limpar_escolha(&mut self, id: &ThreadId) {
        self.inicio.escolhas.remove(id);
    }

    pub(in crate::tela) fn preparando(&self, app: &EstadoApp) -> bool {
        self.inicio
            .pendente
            .as_ref()
            .is_some_and(|p| Some(&p.id) == app.thread_ativa.as_ref())
    }
    pub(in crate::tela) fn preparar(&mut self, ctx: &egui::Context, app: &EstadoApp) -> bool {
        if !primeiro(app) {
            return false;
        }
        let (Some(id), Some(t), Some(pasta)) =
            (&app.thread_ativa, app.thread_ativa(), pasta_ativa(app))
        else {
            return false;
        };
        let Some(escolha) = self.inicio.escolhas.get(id).cloned() else {
            return false;
        };
        if !escolha.isolada && escolha.base.is_none() {
            return false;
        }
        if self.inicio.pendente.is_some() {
            return true;
        }
        let origem = pasta.to_owned();
        self.inicio.pendente = Some(Preparo {
            id: id.clone(),
            origem: origem.clone(),
            texto: t.rascunho.clone(),
            anexos: t.anexos.clone(),
            resultado: executar(ctx, move || escolha.aplicar(&origem)),
        });
        true
    }
    pub(in crate::tela) fn pronto(&mut self, app: &mut EstadoApp) -> bool {
        let Some(p) = self.inicio.pendente.as_ref() else {
            return false;
        };
        let resultado = match p.resultado.try_recv() {
            Ok(r) => r,
            Err(std::sync::mpsc::TryRecvError::Empty) => return false,
            Err(_) => Err("Preparo do checkout interrompido.".into()),
        };
        let Some(p) = self.inicio.pendente.take() else {
            return false;
        };
        self.origem = None;
        let pasta = match resultado {
            Ok(p) => p,
            Err(e) => {
                app.registrar_aviso(e);
                return false;
            }
        };
        self.inicio.escolhas.remove(&p.id);
        let ativa = app.thread_ativa.as_ref() == Some(&p.id);
        let Some(t) = app.threads.get(&p.id) else {
            return false;
        };
        if !t.turnos.is_empty()
            || t.envio.is_some()
            || !t.fila.is_empty()
            || !app
                .projetos
                .iter()
                .any(|proj| proj.id == t.projeto && proj.caminho.as_ref() == Some(&p.origem))
        {
            return false;
        }
        let enviar = ativa && t.rascunho == p.texto && t.anexos == p.anexos;
        if pasta != p.origem {
            let projeto = app.incluir_pasta(pasta);
            app.associar_thread_projeto(&p.id, projeto.clone());
            if ativa && app.filtro_projeto.is_some() {
                app.filtro_projeto = Some(projeto);
            }
        }
        if !enviar {
            app.registrar_aviso("Checkout pronto. Revise e envie o rascunho.");
        }
        enviar
    }
    pub(in crate::tela) fn workspace(&mut self, ui: &mut egui::Ui, app: &EstadoApp, painel: bool) {
        let Some(id) = &app.thread_ativa else {
            return;
        };
        let isolada = self.inicio.escolhas.get(id).is_some_and(|e| e.isolada);
        let nome = if isolada {
            "Novo worktree"
        } else {
            "Checkout atual"
        };
        let mut controle = botao(ui, Icone::PastaFechada, nome);
        if painel {
            controle = controle
                .right_text("⌄")
                .min_size(egui::vec2(ui.available_width(), 30.));
        }
        let r = ui.add_enabled(!self.resultado.branch.is_empty(), controle);
        if painel {
            super::super::visual::rotulo(&r, "Checkout do ambiente");
        }
        egui::Popup::menu(&r).show(|ui| {
            ui.weak("Workspace");
            for (valor, nome, dica) in [
                (
                    false,
                    "Checkout atual",
                    "Troca a branch nesta pasta ao enviar.",
                ),
                (
                    true,
                    "Novo worktree",
                    "Cria uma pasta ao lado do projeto, em HEAD destacado na referência escolhida.",
                ),
            ] {
                if ui
                    .selectable_label(isolada == valor, nome)
                    .on_hover_text(dica)
                    .clicked()
                {
                    self.inicio.escolhas.entry(id.clone()).or_default().isolada = valor;
                    ui.close();
                }
            }
        });
    }
    pub(in crate::tela) fn branch_inicial(&mut self, ui: &mut egui::Ui, app: &EstadoApp) {
        let Some(id) = &app.thread_ativa else {
            return;
        };
        let nome = self
            .inicio
            .escolhas
            .get(id)
            .and_then(|e| e.base.as_ref())
            .map_or(&self.resultado.branch, |b| &b.0);
        if nome.is_empty() || ui.available_width() < 48. {
            return;
        }
        let r = ui
            .add(botao(ui, Icone::Git, nome).truncate())
            .on_hover_text(nome);
        self.menu_refs(&r, Some(id));
    }
}
fn botao(ui: &egui::Ui, icone: Icone, nome: &str) -> egui::Button<'static> {
    egui::Button::image_and_text(
        icone.imagem(13.).tint(ui.visuals().weak_text_color()),
        egui::RichText::new(nome).weak(),
    )
    .frame_when_inactive(false)
}

#[test]
fn worktree_usa_base_escolhida_sem_trocar_checkout() -> Result<(), Box<dyn std::error::Error>> {
    let raiz = std::env::temp_dir().join(format!("agi-base-{}", std::process::id()));
    std::fs::create_dir(&raiz)?;
    git(&raiz, &["init", "-q", "-b", "principal"])?;
    for msg in ["inicio", "segundo"] {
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
                msg,
            ],
        )?;
    }
    git(&raiz, &["branch", "base", "HEAD~1"])?;
    let mut escolha = Escolha {
        isolada: true,
        base: Some(("base".into(), false)),
    };
    let copia = escolha.aplicar(&raiz)?;
    assert_eq!(
        git(&copia, &["rev-parse", "HEAD"])?,
        git(&raiz, &["rev-parse", "base"])?
    );
    assert_eq!(
        git(&raiz, &["branch", "--show-current"])?.trim(),
        "principal"
    );
    escolha.isolada = false;
    assert_eq!(escolha.aplicar(&raiz)?, raiz);
    assert_eq!(git(&raiz, &["branch", "--show-current"])?.trim(), "base");
    std::fs::remove_dir_all(copia)?;
    std::fs::remove_dir_all(raiz)?;
    Ok(())
}
