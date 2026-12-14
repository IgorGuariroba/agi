use super::super::Icone;
use crate::atalhos::AcaoAtalho as A;
use eframe::egui::{self, Ui};
use serde_json::{Value, json};
use std::{
    io::{BufRead, BufReader, Write},
    process::{Command, Stdio},
    sync::mpsc::{self, Receiver, Sender},
};

type Quadro = Result<(String, egui::ColorImage), String>;
#[derive(Default)]
pub(super) struct Navegador {
    url: String,
    pendente: Option<A>,
    zoom: i8,
    busca: Option<String>,
    texto: String,
    canal: Option<(Sender<Value>, Receiver<Quadro>)>,
    imagem: Option<egui::TextureHandle>,
    ocupado: bool,
    erro: Option<String>,
}
impl std::fmt::Debug for Navegador {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Navegador").finish_non_exhaustive()
    }
}
fn executar(
    ctx: &egui::Context,
    entrada: &Receiver<Value>,
    saida: &Sender<Quadro>,
) -> Result<(), String> {
    let pasta = tempfile::tempdir().map_err(|e| e.to_string())?;
    let mut processo = Command::new("node");
    if std::env::var_os("NODE_PATH").is_none() {
        processo.env("NODE_PATH","/usr/lib/node_modules/@playwright/cli/node_modules:/usr/lib/node_modules:/usr/local/lib/node_modules");
    }
    let mut filho = processo
        .current_dir(pasta.path())
        .arg("-e")
        .arg(include_str!("navegador.cjs"))
        .arg(pasta.path())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|e| format!("Node.js indisponível: {e}"))?;
    let mut respostas = BufReader::new(filho.stdout.take().ok_or("Sem saída")?).lines();
    let mut enviar = filho.stdin.take().ok_or("Sem entrada")?;
    let resultado = (|| {
        for acao in entrada {
            writeln!(enviar, "{acao}").map_err(|e| e.to_string())?;
            let linha = respostas
                .next()
                .ok_or("Navegador encerrado. Confira Playwright e Chromium.")?
                .map_err(|e| e.to_string())?;
            let info: Value = serde_json::from_str(&linha).map_err(|e| e.to_string())?;
            let quadro = if let Some(url) = info["url"].as_str() {
                let img = image::open(pasta.path().join("pagina.png"))
                    .map_err(|e| e.to_string())?
                    .into_rgba8();
                Ok((
                    url.to_owned(),
                    egui::ColorImage::from_rgba_unmultiplied(
                        [img.width() as usize, img.height() as usize],
                        &img,
                    ),
                ))
            } else {
                Err(info["erro"]
                    .as_str()
                    .unwrap_or("Falha no navegador")
                    .to_owned())
            };
            if saida.send(quadro).is_err() {
                break;
            }
            ctx.request_repaint();
        }
        Ok(())
    })();
    drop(enviar);
    let _ = filho.wait();
    resultado
}
impl Navegador {
    fn enviar(&mut self, ui: &Ui, acao: Value) {
        let (tx, _) = self.canal.get_or_insert_with(|| {
            let (tx, rx) = mpsc::channel();
            let (saida, quadros) = mpsc::channel();
            let ctx = ui.ctx().clone();
            std::thread::spawn(move || {
                if let Err(e) = executar(&ctx, &rx, &saida) {
                    let _ = saida.send(Err(e));
                    ctx.request_repaint();
                }
            });
            (tx, quadros)
        });
        self.ocupado = tx.send(acao).is_ok();
        if !self.ocupado {
            self.erro = Some("Navegador encerrado. Tente novamente.".into());
            self.canal = None;
        }
    }
    pub(super) fn atalho(&mut self, a: A) {
        self.pendente = Some(a);
    }
    fn aplicar(&mut self, ui: &mut Ui, endereco: &egui::Response) -> Option<Value> {
        let tecla = self.pendente.take();
        match tecla {
            Some(A::Endereco) => endereco.request_focus(),
            Some(A::Localizar) => self.busca = Some(String::new()),
            Some(A::AtualizarPagina) => return Some(json!({"recarregar":true})),
            Some(a @ (A::Aumentar | A::MaisZoom | A::Diminuir | A::ZoomPadrao)) => {
                self.zoom = match a {
                    A::ZoomPadrao => 0,
                    A::Diminuir => (self.zoom - 1).max(-5),
                    _ => (self.zoom + 1).min(10),
                };
                return Some(json!({"zoom":1.+f32::from(self.zoom)*0.1}));
            }
            _ => {}
        }
        if let Some(texto) = &mut self.busca {
            let campo = ui.add(egui::TextEdit::singleline(texto).hint_text("Localizar na página"));
            if tecla == Some(A::Localizar) {
                campo.request_focus();
            }
            if campo.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                campo.request_focus();
                return Some(json!({"buscar":texto}));
            }
            if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                self.busca = None;
            }
        }
        None
    }
    fn receber(&mut self, ui: &mut Ui) {
        if let Some(res) = self.canal.as_ref().and_then(|(_, rx)| rx.try_recv().ok()) {
            self.ocupado = false;
            self.erro = None;
            match res {
                Ok((url, img)) => {
                    self.url = url;
                    self.imagem = Some(ui.ctx().load_texture(
                        "pagina",
                        img,
                        egui::TextureOptions::LINEAR,
                    ));
                }
                Err(e) => self.erro = Some(e),
            }
        }
    }
    pub(super) fn desenhar(&mut self, ui: &mut Ui) {
        self.receber(ui);
        let mut acao = None;
        ui.add_enabled_ui(!self.ocupado, |ui| {
            let endereco = ui
                .horizontal(|ui| {
                    if Icone::Voltar.botao(ui, "Voltar página").clicked() {
                        acao = Some(json!({"voltar":true}));
                    }
                    if Icone::Atualizar.botao(ui, "Capturar página").clicked() {
                        acao = Some(json!({}));
                    }
                    let r = ui.add(
                        egui::TextEdit::singleline(&mut self.url)
                            .desired_width((ui.available_width() - 52.).max(80.))
                            .hint_text("https://…"),
                    );
                    if ui.button("Ir").clicked()
                        || r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter))
                    {
                        acao = Some(json!({"url":self.url.trim()}));
                    }
                    r
                })
                .inner;
            acao = acao.take().or_else(|| self.aplicar(ui, &endereco));
            if let Some(img) = &self.imagem {
                ui.horizontal(|ui| {
                    for (icone, nome, delta) in [
                        (Icone::Subir, "Rolar acima", -650),
                        (Icone::Descer, "Rolar abaixo", 650),
                    ] {
                        if icone.botao(ui, nome).clicked() {
                            acao = Some(json!({"rolar":delta}));
                        }
                    }
                    ui.add(
                        egui::TextEdit::singleline(&mut self.texto)
                            .hint_text("Texto para o campo selecionado")
                            .desired_width((ui.available_width() - 80.).max(80.)),
                    );
                    if ui.button("Enviar").clicked() {
                        acao = Some(json!({"texto":std::mem::take(&mut self.texto)}));
                    }
                });
                let escala = (ui.available_width() / 800.)
                    .min(ui.available_height() / 900.)
                    .max(0.01);
                let r = ui.add(
                    egui::Image::new(img)
                        .fit_to_exact_size(img.size_vec2() * escala)
                        .sense(egui::Sense::click()),
                );
                if r.clicked()
                    && let Some(pos) = r.interact_pointer_pos()
                {
                    let p = (pos - r.rect.min) / escala;
                    acao = Some(json!({"x":p.x,"y":p.y}));
                }
            }
        });
        if let Some(a) = acao {
            self.enviar(ui, a);
        }
        if self.ocupado {
            ui.weak("Carregando…");
        }
        if let Some(e) = &self.erro {
            ui.weak(e);
        }
    }
}

pub(in crate::tela) fn artefato(ui: &mut Ui, p: &std::path::Path) {
    type Sessao = std::sync::Arc<std::sync::Mutex<Navegador>>;
    let id = ui.make_persistent_id(("artefato", p));
    let mut sessao = ui.data(|d| d.get_temp::<Sessao>(id));
    let nome = p.file_name().unwrap_or_default().to_string_lossy();
    if ui
        .button(format!(
            "{} · {nome}",
            if sessao.is_some() {
                "Fechar prévia"
            } else {
                "Visualizar HTML"
            }
        ))
        .clicked()
    {
        if sessao.is_some() {
            ui.data_mut(|d| d.remove::<Sessao>(id));
            return;
        }
        let Some(html) = crate::tela::midia::ler(p).and_then(|b| String::from_utf8(b).ok()) else {
            ui.weak("Artefato indisponível");
            return;
        };
        let mut navegador = Navegador::default();
        let imagens = imagens_locais(p, &html);
        navegador.enviar(ui, json!({"html":html,"imagens":imagens}));
        let novo = std::sync::Arc::new(std::sync::Mutex::new(navegador));
        ui.data_mut(|d| d.insert_temp(id, std::sync::Arc::clone(&novo)));
        sessao = Some(novo);
    }
    if let Some(s) = sessao
        && let Ok(mut n) = s.lock()
    {
        n.receber(ui);
        if let Some(img) = &n.imagem {
            let escala = (ui.available_width() / 800.).min(1.);
            let r = ui.add(
                egui::Image::new(img)
                    .fit_to_exact_size(img.size_vec2() * escala)
                    .sense(egui::Sense::click()),
            );
            if !n.ocupado
                && r.clicked()
                && let Some(pos) = r.interact_pointer_pos()
            {
                let ponto = (pos - r.rect.min) / escala;
                n.enviar(ui, json!({"x":ponto.x,"y":ponto.y}));
            }
        }
        if n.ocupado {
            ui.weak("Carregando…");
        }
        if let Some(erro) = &n.erro {
            ui.weak(erro);
        }
    }
}

fn imagens_locais(arquivo: &std::path::Path, html: &str) -> serde_json::Map<String, Value> {
    use base64::{Engine as _, engine::general_purpose::STANDARD};
    let mut mapa = serde_json::Map::new();
    let Some(pasta) = arquivo.parent().and_then(|p| p.canonicalize().ok()) else {
        return mapa;
    };
    let mut total = 0;
    for trecho in html.split("src=").skip(1).take(16) {
        let Some(aspas) = trecho.chars().next().filter(|c| matches!(c, '\'' | '"')) else {
            continue;
        };
        let Some((nome, _)) = trecho[1..].split_once(aspas) else {
            continue;
        };
        let Ok(p) = pasta.join(nome).canonicalize() else {
            continue;
        };
        if p.parent() != Some(&pasta) || p.extension().is_none_or(|e| e != "png") {
            continue;
        }
        if let Some(b) = crate::tela::midia::ler(&p)
            && b.starts_with(b"\x89PNG\r\n\x1a\n")
        {
            total += b.len();
            if total > agi_protocolo::anexo::MAX_TOTAL {
                break;
            }
            mapa.insert(
                format!("/{}", nome.trim_start_matches('/')),
                Value::String(STANDARD.encode(b)),
            );
        }
    }
    mapa
}
