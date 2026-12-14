use super::super::{
    Icone,
    projetos::{executar, git},
};
use agi_protocolo::Sequencia;
use eframe::egui::{self, Ui};
use std::{
    io::Read,
    path::{Path, PathBuf},
    sync::mpsc::Receiver,
};

#[derive(Default, Debug)]
pub(super) struct Explorador {
    caminho: PathBuf,
    filtro: String,
    leitura: Option<Receiver<Result<Conteudo, String>>>,
    conteudo: Option<Result<Conteudo, String>>,
}
#[derive(Debug)]
enum Conteudo {
    Pasta(Vec<(PathBuf, bool)>),
    Texto(String),
}

fn ler(raiz: &Path, caminho: &Path) -> Result<Conteudo, String> {
    let alvo = raiz
        .join(caminho)
        .canonicalize()
        .map_err(|e| e.to_string())?;
    if !alvo.starts_with(raiz.canonicalize().map_err(|e| e.to_string())?) {
        return Err("Fora do projeto".into());
    }
    if alvo.is_dir() {
        let mut entradas = Vec::new();
        for item in std::fs::read_dir(alvo).map_err(|e| e.to_string())? {
            let item = item.map_err(|e| e.to_string())?;
            let tipo = item.file_type().map_err(|e| e.to_string())?;
            if tipo.is_dir() || tipo.is_file() {
                entradas.push((PathBuf::from(item.file_name()), tipo.is_dir()));
            }
        }
        entradas.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
        return Ok(Conteudo::Pasta(entradas));
    }
    if !alvo.is_file() {
        return Err("Arquivo indisponível".into());
    }
    let mut bytes = Vec::new();
    std::fs::File::open(alvo)
        .and_then(|f| f.take(256_001).read_to_end(&mut bytes))
        .map_err(|e| e.to_string())?;
    if bytes.contains(&0) {
        return Err("Arquivo binário".into());
    }
    if bytes.len() > 256_000 {
        bytes.extend_from_slice("\n… prévia limitada a 256 kB".as_bytes());
    }
    Ok(Conteudo::Texto(
        String::from_utf8_lossy(&bytes).into_owned(),
    ))
}
impl Explorador {
    pub(super) fn novo(caminho: PathBuf) -> Self {
        Self {
            caminho,
            ..Self::default()
        }
    }
    pub(super) fn desenhar(&mut self, ui: &mut Ui, raiz: &Path) {
        let mut atualizar = false;
        ui.horizontal(|ui| {
            if !self.caminho.as_os_str().is_empty()
                && Icone::Voltar.botao(ui, "Pasta anterior").clicked()
            {
                self.caminho.pop();
                self.filtro.clear();
                atualizar = true;
            }
            atualizar |= Icone::Atualizar.botao(ui, "Atualizar arquivos").clicked();
            ui.add(
                egui::TextEdit::singleline(&mut self.filtro)
                    .hint_text("Pesquisar arquivos")
                    .desired_width(f32::INFINITY),
            );
        });
        if !self.caminho.as_os_str().is_empty() {
            ui.weak(self.caminho.display().to_string());
        }
        if atualizar || (self.leitura.is_none() && self.conteudo.is_none()) {
            let raiz = raiz.to_owned();
            let caminho = self.caminho.clone();
            self.conteudo = None;
            self.leitura = Some(executar(ui.ctx(), move || ler(&raiz, &caminho)));
        }
        if let Some(res) = self.leitura.as_ref().and_then(|rx| rx.try_recv().ok()) {
            self.conteudo = Some(res);
            self.leitura = None;
        }
        let mut abrir = None;
        egui::ScrollArea::both()
            .id_salt(&self.caminho)
            .show(ui, |ui| match &self.conteudo {
                None => {
                    ui.weak("Carregando…");
                }
                Some(Err(e)) => {
                    ui.weak(e);
                }
                Some(Ok(Conteudo::Texto(s))) => {
                    ui.monospace(s);
                }
                Some(Ok(Conteudo::Pasta(entradas))) => {
                    let filtro = self.filtro.to_lowercase();
                    for (nome, pasta) in entradas {
                        let texto = nome.to_string_lossy();
                        if !texto.to_lowercase().contains(&filtro) {
                            continue;
                        }
                        let icone = if *pasta {
                            Icone::PastaFechada
                        } else {
                            Icone::Arquivos
                        };
                        if ui
                            .add(
                                egui::Button::image_and_text(icone.imagem(14.), texto)
                                    .image_tint_follows_text_color(true)
                                    .frame_when_inactive(false),
                            )
                            .clicked()
                        {
                            abrir = Some(nome.clone());
                        }
                    }
                }
            });
        if let Some(nome) = abrir {
            self.caminho.push(nome);
            self.filtro.clear();
            self.conteudo = None;
            ui.ctx().request_repaint();
        }
    }
}

#[derive(Default, Debug)]
pub(super) struct Mudancas {
    versao: Option<Sequencia>,
    lista: Vec<String>,
    consulta: Option<Receiver<Result<String, String>>>,
    erro: Option<String>,
    aberto: Option<String>,
    trecho: Option<Receiver<Result<String, String>>>,
    texto: String,
}
fn listar(raiz: &Path) -> Result<String, String> {
    let prefixo = git(raiz, &["rev-parse", "--show-prefix"])?;
    let status = git(
        raiz,
        &[
            "status",
            "--porcelain=v1",
            "--no-renames",
            "-z",
            "--untracked-files=all",
            "--",
            ".",
        ],
    )?;
    let mut lista = String::new();
    for linha in status.split_terminator('\0') {
        if let Some((tipo, nome)) = linha.split_at_checked(3)
            && let Some(nome) = nome.strip_prefix(prefixo.trim_end_matches('\n'))
        {
            lista.push_str(tipo);
            lista.push_str(nome);
            lista.push('\0');
        }
    }
    Ok(lista)
}
fn diferenca(raiz: &Path, linha: &str) -> Result<String, String> {
    let nome = linha.get(3..).ok_or("Caminho inválido")?;
    if linha.starts_with("?? ") {
        return match ler(raiz, Path::new(nome))? {
            Conteudo::Texto(s) => Ok(s.lines().fold(String::new(), |mut diff, l| {
                diff.push('+');
                diff.push_str(l);
                diff.push('\n');
                diff
            })),
            Conteudo::Pasta(_) => Ok("Pasta nova".into()),
        };
    }
    let caminho = format!(":(literal){nome}");
    let indice = git(
        raiz,
        &[
            "diff",
            "--no-ext-diff",
            "--no-textconv",
            "--cached",
            "--",
            &caminho,
        ],
    )?;
    let pasta = git(
        raiz,
        &["diff", "--no-ext-diff", "--no-textconv", "--", &caminho],
    )?;
    Ok(indice + &pasta)
}
impl Mudancas {
    pub(super) fn desenhar(&mut self, ui: &mut Ui, raiz: &Path, seq: Sequencia) {
        let atualizar = ui
            .horizontal(|ui| {
                ui.strong("Sem commit");
                Icone::Atualizar.botao(ui, "Atualizar diferenças").clicked()
            })
            .inner;
        if atualizar || self.versao != Some(seq) && self.consulta.is_none() {
            self.versao = Some(seq);
            let pasta = raiz.to_owned();
            self.consulta = Some(executar(ui.ctx(), move || listar(&pasta)));
        }
        if let Some(res) = self.consulta.as_ref().and_then(|rx| rx.try_recv().ok()) {
            self.consulta = None;
            self.erro = res.as_ref().err().cloned();
            self.lista = res
                .unwrap_or_default()
                .split_terminator('\0')
                .filter(|s| s.get(3..).is_some())
                .map(str::to_owned)
                .collect();
            self.trecho = None;
            if let Some(linha) = self.aberto.clone().filter(|s| self.lista.contains(s)) {
                self.carregar(ui, raiz, linha);
            } else {
                self.aberto = None;
            }
        }
        if let Some(res) = self.trecho.as_ref().and_then(|rx| rx.try_recv().ok()) {
            self.texto = res.unwrap_or_else(|e| e);
            self.trecho = None;
        }
        if let Some(e) = &self.erro {
            ui.weak(e);
            return;
        }
        if self.lista.is_empty() {
            ui.weak(if self.consulta.is_some() {
                "Consultando Git…"
            } else {
                "Nenhuma alteração"
            });
        }
        let mut clique = None;
        egui::ScrollArea::both().show(ui, |ui| {
            for linha in &self.lista {
                let ativa = self.aberto.as_ref() == Some(linha);
                if ui
                    .selectable_label(ativa, format!("{}  {linha}", if ativa { "⏷" } else { "⏵" }))
                    .clicked()
                {
                    clique = Some(linha.clone());
                }
                if ativa {
                    let contagem = |s: &str| {
                        self.texto
                            .lines()
                            .filter(|l| l.starts_with(s) && !l.starts_with(&s.repeat(3)))
                            .count()
                    };
                    ui.weak(format!("+{}  −{}", contagem("+"), contagem("-")));
                    for l in self.texto.lines() {
                        let cor = match l.as_bytes().first() {
                            Some(b'+') => egui::Color32::from_rgb(88, 190, 145),
                            Some(b'-') => ui.visuals().error_fg_color,
                            Some(b'@') => ui.visuals().hyperlink_color,
                            _ => ui.visuals().text_color(),
                        };
                        ui.label(egui::RichText::new(l).monospace().color(cor));
                    }
                }
            }
        });
        if let Some(linha) = clique {
            if self.aberto.as_ref() == Some(&linha) {
                self.aberto = None;
            } else {
                self.carregar(ui, raiz, linha);
            }
        }
    }
    fn carregar(&mut self, ui: &Ui, raiz: &Path, linha: String) {
        self.aberto = Some(linha.clone());
        self.texto = "Carregando…".into();
        let pasta = raiz.to_owned();
        self.trecho = Some(executar(ui.ctx(), move || diferenca(&pasta, &linha)));
    }
}

#[test]
fn superficies_diff_de_subpasta_e_arquivos_novos() -> Result<(), Box<dyn std::error::Error>> {
    let tmp = tempfile::tempdir()?;
    git(tmp.path(), &["init", "-q"])?;
    let raiz = tmp.path().join("sub");
    std::fs::create_dir(&raiz)?;
    let arquivo = raiz.join("dois nomes");
    std::fs::write(&arquivo, "primeiro\n")?;
    let status = listar(&raiz)?;
    assert_eq!(status, "?? dois nomes\0");
    assert_eq!(
        diferenca(&raiz, status.trim_end_matches('\0'))?,
        "+primeiro\n"
    );
    git(&raiz, &["add", "."])?;
    std::fs::write(&arquivo, "segundo\n")?;
    let status = listar(&raiz)?;
    let diff = diferenca(&raiz, status.trim_end_matches('\0'))?;
    assert!(diff.contains("+primeiro") && diff.contains("+segundo"));
    std::fs::write(raiz.join("bin"), [0, 1])?;
    assert!(ler(&raiz, Path::new("bin")).is_err());
    assert!(ler(&raiz, Path::new("..")).is_err());
    Ok(())
}

#[cfg(test)]
mod testes {
    use super::*;
    use egui_kittest::{Harness, kittest::Queryable as _};

    #[test]
    fn explorador_ordena_filtra_e_limita_a_previa() {
        let dir = tempfile::tempdir().unwrap();
        let raiz = dir.path();
        std::fs::create_dir(raiz.join("pasta")).unwrap();
        std::fs::write(raiz.join("a.txt"), "a".repeat(300_000)).unwrap();
        std::os::unix::fs::symlink("..", raiz.join("fora")).unwrap();
        assert!(ler(raiz, Path::new("fora")).is_err());
        let lista = ler(raiz, Path::new("")).unwrap();
        let Conteudo::Pasta(itens) = &lista else {
            panic!("esperava pasta")
        };
        assert_eq!(
            itens,
            &[
                (PathBuf::from("pasta"), true),
                (PathBuf::from("a.txt"), false)
            ]
        );
        let mut explorador = Explorador::novo(PathBuf::new());
        explorador.conteudo = Some(Ok(lista));
        let mut tela = Harness::new_ui_state(|ui, e| e.desenhar(ui, raiz), explorador);
        assert!(tela.query_by_label("pasta").is_some());
        tela.state_mut().filtro = "TXT".into();
        tela.step();
        assert!(tela.query_by_label("pasta").is_none());
        tela.get_by_label("a.txt").click();
        tela.step();
        assert_eq!(tela.state().caminho, Path::new("a.txt"));
        assert_eq!(tela.state().filtro, "");
        let Conteudo::Texto(texto) = ler(raiz, Path::new("a.txt")).unwrap() else {
            panic!("esperava texto")
        };
        assert!(texto.len() < 257_000 && texto.ends_with("prévia limitada a 256 kB"));
    }

    #[test]
    fn nova_consulta_descarta_diff_antigo_e_trata_falha() {
        let dir = tempfile::tempdir().unwrap();
        let (tx, rx) = std::sync::mpsc::channel();
        let painel = Mudancas {
            versao: Some(Sequencia(1)),
            consulta: Some(rx),
            aberto: Some(" M antigo".into()),
            ..Mudancas::default()
        };
        tx.send(Ok(" M atual\0".into())).unwrap();
        let mut tela =
            Harness::new_ui_state(|ui, p| p.desenhar(ui, dir.path(), Sequencia(1)), painel);
        assert!(tela.state().aberto.is_none());
        assert_eq!(tela.state().lista, [" M atual"]);
        let (tx, rx) = std::sync::mpsc::channel();
        tela.state_mut().aberto = Some(" M atual".into());
        tela.state_mut().trecho = Some(rx);
        tx.send(Ok("@@ teste\n-antigo\n+novo".into())).unwrap();
        tela.step();
        assert!(tela.query_by_label("+1  −1").is_some());
        assert!(tela.query_by_label("+novo").is_some());
        let (tx, rx) = std::sync::mpsc::channel();
        tela.state_mut().consulta = Some(rx);
        tx.send(Err("Consulta indisponível".into())).unwrap();
        tela.step();
        assert!(tela.state().aberto.is_none());
        assert_eq!(tela.state().lista, Vec::<String>::new());
        assert!(tela.query_by_label("Consulta indisponível").is_some());
    }
}
