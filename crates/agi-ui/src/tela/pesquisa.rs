//! Pesquisa no projeto por nome de arquivo ou texto literal.

use super::{AcaoAtalho as A, AppUi, TransporteDaemon, egui, projetos, visual};
use std::{
    io::{BufRead, BufReader},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::mpsc::Receiver,
};

#[derive(Debug)]
enum Alvo {
    Arquivo(PathBuf),
    Turno(u64),
}
type Resultados = Vec<(String, Alvo)>;

#[derive(Debug)]
pub(super) struct Pesquisa {
    acao: A,
    texto: String,
    agendada: Option<f64>,
    leitura: Option<Receiver<Result<Resultados, String>>>,
    itens: Resultados,
    erro: Option<String>,
}
impl Pesquisa {
    pub fn nova(acao: A) -> Self {
        Self {
            acao,
            texto: String::new(),
            agendada: Some(0.),
            leitura: None,
            itens: vec![],
            erro: None,
        }
    }
    fn carregar(&mut self, ctx: &egui::Context, raiz: &Path) {
        if let Some(hora) = self.agendada {
            if ctx.input(|i| i.time) < hora {
                ctx.request_repaint_after(std::time::Duration::from_millis(100));
                return;
            }
            self.agendada = None;
            let raiz = raiz.to_owned();
            let consulta = self.texto.clone();
            let arquivos = self.acao == A::Arquivos;
            self.leitura = Some(projetos::executar(ctx, move || {
                buscar(&raiz, &consulta, arquivos)
            }));
        }
        if let Some(r) = self.leitura.as_ref().and_then(|rx| rx.try_recv().ok()) {
            self.leitura = None;
            match r {
                Ok(itens) => self.itens = itens,
                Err(e) => self.erro = Some(e),
            }
        }
    }
}

fn buscar(raiz: &Path, consulta: &str, arquivos: bool) -> Result<Resultados, String> {
    if !arquivos && consulta.trim().is_empty() {
        return Ok(vec![]);
    }
    let mut cmd = Command::new("rg");
    cmd.current_dir(raiz)
        .args(["--no-config", "--color=never"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped());
    if arquivos {
        cmd.arg("--files");
    } else {
        cmd.args([
            "-inH",
            "--max-columns=500",
            "--max-columns-preview",
            "--null",
            "-F",
            "--",
            consulta,
            ".",
        ]);
    }
    let mut filho = cmd
        .spawn()
        .map_err(|e| format!("Falha ao iniciar ripgrep. {e}"))?;
    let mut lista = Vec::new();
    let filtro = consulta.to_lowercase();
    if let Some(saida) = filho.stdout.take() {
        for linha in BufReader::new(saida).lines().map_while(Result::ok) {
            if arquivos && !linha.to_lowercase().contains(&filtro) {
                continue;
            }
            let caminho = linha.split('\0').next().unwrap_or_default();
            lista.push((linha.replace('\0', ":"), Alvo::Arquivo(caminho.into())));
            if lista.len() == 100 {
                let _ = filho.kill();
                break;
            }
        }
    }
    let status = filho.wait().map_err(|e| e.to_string())?;
    if lista.is_empty() && status.code() != Some(1) && !status.success() {
        return Err("Falha ao pesquisar no projeto.".into());
    }
    Ok(lista)
}

impl<T: TransporteDaemon> AppUi<T> {
    pub(super) fn pesquisar(&mut self, ctx: &egui::Context) {
        let Some(mut p) = self.pesquisa.take() else {
            return;
        };
        let raiz = projetos::pasta_ativa(&self.estado);
        let mut escolha = None;
        let modal = egui::Modal::new(egui::Id::new("pesquisa_projeto")).show(ctx, |ui| {
            ui.set_width((ctx.content_rect().width() - 48.).min(612.));
            let nome = match p.acao {
                A::Arquivos => "Pesquisar arquivos",
                A::Localizar => "Localizar na conversa",
                _ => "Pesquisar no projeto",
            };
            let r = ui.add(
                egui::TextEdit::singleline(&mut p.texto)
                    .hint_text(nome)
                    .desired_width(f32::INFINITY),
            );
            visual::rotulo(&r, nome);
            r.request_focus();
            if r.changed() {
                p.agendada = Some(ui.input(|i| i.time) + 0.15);
                p.leitura = None;
                p.itens.clear();
                p.erro = None;
            }
            if p.acao == A::Localizar {
                if p.agendada.take().is_some()
                    && let Some(t) = self.estado.thread_ativa()
                {
                    let busca = p.texto.to_lowercase();
                    for turno in &t.turnos {
                        for texto in [turno.pedido.as_deref().unwrap_or_default(), &turno.resposta]
                        {
                            if let Some(linha) =
                                texto.lines().find(|l| l.to_lowercase().contains(&busca))
                            {
                                p.itens.push((
                                    linha.chars().take(300).collect(),
                                    Alvo::Turno(turno.numero),
                                ));
                            }
                        }
                    }
                }
            } else if let Some(raiz) = raiz {
                p.carregar(ctx, raiz);
            } else {
                ui.weak("Abra uma pasta de projeto para pesquisar.");
                return;
            }
            if let Some(e) = &p.erro {
                ui.weak(e);
            } else if p.leitura.is_some() {
                ui.weak("Pesquisando…");
            } else if p.itens.is_empty() && !p.texto.is_empty() && p.agendada.is_none() {
                ui.weak("Nenhum resultado");
            }
            egui::ScrollArea::vertical()
                .max_height(380.)
                .show(ui, |ui| {
                    for (i, (linha, _)) in p.itens.iter().enumerate() {
                        if ui.button(linha).clicked()
                            || ui.input_mut(|i| {
                                i.consume_key(egui::Modifiers::NONE, egui::Key::Enter)
                            })
                        {
                            escolha = Some(i);
                        }
                    }
                });
        });
        if let Some(i) = escolha {
            match p.itens.swap_remove(i).1 {
                Alvo::Arquivo(caminho) => {
                    if let Some(raiz) = raiz {
                        self.superficies.visualizar(raiz.to_owned(), caminho);
                        self.projetos.aberto = false;
                    }
                }
                Alvo::Turno(n) => self.turno_busca = Some(n),
            }
            ctx.request_repaint();
        } else if !modal.should_close() {
            self.pesquisa = Some(p);
        }
    }
}

#[test]
fn pesquisa_de_arquivos_e_texto_literal() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("teste.txt"), "busca [literal]").unwrap();
    for (texto, arquivos) in [("TESTE", true), ("[literal]", false)] {
        let r = buscar(dir.path(), texto, arquivos).unwrap();
        assert_eq!(r.len(), 1);
        assert!(r[0].0.contains("teste.txt"));
    }
}
