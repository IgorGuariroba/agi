use base64::{Engine, engine::general_purpose::STANDARD};
use eframe::egui::{self, Event, Key};
use serde_json::{Value, json};
use std::{
    io::{BufRead, BufReader, Write},
    process::{Child, Command, Stdio},
    sync::mpsc::{self, Receiver, Sender},
    time::Duration,
};

type Resultado<T> = Result<T, Box<dyn std::error::Error>>;

struct Chrome {
    filho: Child,
    _perfil: tempfile::TempDir,
    respostas: Receiver<Value>,
    sessao: Option<String>,
    id: u64,
}

impl Drop for Chrome {
    fn drop(&mut self) {
        let _ = self.filho.kill();
        let _ = self.filho.wait();
    }
}

impl Chrome {
    fn abrir() -> Resultado<Self> {
        let perfil = tempfile::tempdir()?;
        // O protocolo DevTools usa descritores 3 e 4 e mensagens JSON terminadas em NUL.
        let mut filho = Command::new("sh")
            .args([
                "-c",
                r#"exec "$@" 3<&0 4>&1 </dev/null >/dev/null"#,
                "chrome",
            ])
            .arg(
                std::env::var_os("AGI_CHROME")
                    .unwrap_or_else(|| "/opt/google/chrome/chrome".into()),
            )
            .arg(format!("--user-data-dir={}", perfil.path().display()))
            .args([
                "--remote-debugging-pipe",
                "--headless",
                "--no-first-run",
                "--no-default-browser-check",
                "--disable-background-networking",
                "--disable-sync",
                "--disable-component-update",
                "--disable-default-apps",
                "about:blank",
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        let leitor = BufReader::new(filho.stdout.take().ok_or("Sem saída do Chrome")?);
        let (tx, respostas) = mpsc::channel();
        std::thread::spawn(move || {
            for linha in leitor.split(0).map_while(Result::ok) {
                if let Ok(valor) = serde_json::from_slice::<Value>(&linha)
                    && valor.get("id").is_some()
                    && tx.send(valor).is_err()
                {
                    break;
                }
            }
        });
        let mut chrome = Self {
            filho,
            _perfil: perfil,
            respostas,
            sessao: None,
            id: 0,
        };
        let alvos = chrome.enviar("Target.getTargets", json!({}))?;
        let alvo = alvos["targetInfos"]
            .as_array()
            .and_then(|lista| lista.iter().find(|a| a["type"] == "page"))
            .ok_or("Chrome sem aba")?;
        let resposta = chrome.enviar(
            "Target.attachToTarget",
            json!({"targetId": alvo["targetId"],"flatten":true}),
        )?;
        chrome.sessao = Some(
            resposta["sessionId"]
                .as_str()
                .ok_or("Chrome sem sessão")?
                .into(),
        );
        Ok(chrome)
    }

    fn enviar(&mut self, metodo: &str, params: Value) -> Resultado<Value> {
        self.id += 1;
        let mut mensagem = json!({"id":self.id,"method":metodo});
        mensagem["params"] = params;
        if let Some(sessao) = &self.sessao {
            mensagem["sessionId"] = json!(sessao);
        }
        let entrada = self.filho.stdin.as_mut().ok_or("Chrome fechado")?;
        write!(entrada, "{mensagem}\0")?;
        let mut resposta = self.respostas.recv_timeout(Duration::from_secs(10))?;
        if resposta["id"] != self.id || resposta.get("error").is_some() {
            return Err(resposta["error"].to_string().into());
        }
        Ok(resposta["result"].take())
    }

    fn quadro(&mut self) -> Resultado<(String, egui::ColorImage)> {
        let historico = self.enviar("Page.getNavigationHistory", json!({}))?;
        let indice = historico["currentIndex"].as_u64().unwrap_or_default();
        let url = historico["entries"][usize::try_from(indice)?]["url"]
            .as_str()
            .unwrap_or_default()
            .to_owned();
        let foto = self.enviar(
            "Page.captureScreenshot",
            json!({"format":"jpeg","quality":82}),
        )?;
        let bytes = STANDARD.decode(foto["data"].as_str().ok_or("Sem imagem")?)?;
        let rgb = image::load_from_memory(&bytes)?.into_rgb8();
        Ok((
            url,
            egui::ColorImage::from_rgb([rgb.width() as usize, rgb.height() as usize], &rgb),
        ))
    }
}

#[derive(Debug)]
enum Pedido {
    Comando(&'static str, Value),
    Quadro([u32; 2]),
}

struct Painel {
    tx: Sender<Pedido>,
    rx: Receiver<Result<(String, egui::ColorImage), String>>,
    textura: Option<egui::TextureHandle>,
    pendente: bool,
    url: String,
}

impl std::fmt::Debug for Painel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Painel").finish_non_exhaustive()
    }
}

fn executar(
    rx: Receiver<Pedido>,
    tx: &Sender<Result<(String, egui::ColorImage), String>>,
    ctx: &egui::Context,
) -> Resultado<()> {
    let mut chrome = Chrome::abrir()?;
    let mut tamanho = [0, 0];
    for pedido in rx {
        match pedido {
            Pedido::Comando(metodo, params) => {
                chrome.enviar(metodo, params)?;
            }
            Pedido::Quadro(novo) => {
                if tamanho != novo {
                    chrome.enviar("Emulation.setDeviceMetricsOverride",json!({"width":novo[0],"height":novo[1],"deviceScaleFactor":1,"mobile":false}))?;
                    tamanho = novo;
                }
                if tx.send(Ok(chrome.quadro()?)).is_err() {
                    break;
                }
                ctx.request_repaint_after(Duration::from_millis(65));
            }
        }
    }
    Ok(())
}

impl Painel {
    fn novo(ctx: egui::Context) -> Self {
        let (tx, pedidos) = mpsc::channel();
        let (quadros, rx) = mpsc::channel();
        std::thread::spawn(move || {
            if let Err(erro) = executar(pedidos, &quadros, &ctx) {
                let _ = quadros.send(Err(erro.to_string()));
                ctx.request_repaint();
            }
        });
        Self {
            tx,
            rx,
            textura: None,
            pendente: false,
            url: String::new(),
        }
    }

    fn comando(&self, metodo: &'static str, params: Value) {
        let _ = self.tx.send(Pedido::Comando(metodo, params));
    }

    fn entrada(&self, ui: &egui::Ui, r: &egui::Response) {
        if r.clicked() {
            r.request_focus();
        }
        if let Some(pos) = r.hover_pos() {
            let p = pos - r.rect.min;
            if r.clicked() {
                for tipo in ["mousePressed", "mouseReleased"] {
                    self.comando(
                        "Input.dispatchMouseEvent",
                        json!({"type":tipo,"x":p.x,"y":p.y,"button":"left","clickCount":1}),
                    );
                }
            }
            let delta = ui.input(|i| i.smooth_scroll_delta);
            if delta != egui::Vec2::ZERO {
                self.comando("Input.dispatchMouseEvent",json!({"type":"mouseWheel","x":p.x,"y":p.y,"deltaX":-delta.x,"deltaY":-delta.y}));
            }
        }
        if !r.has_focus() {
            return;
        }
        for evento in ui.input(|i| i.events.clone()) {
            match evento {
                Event::Text(texto) | Event::Paste(texto) => {
                    self.comando("Input.insertText", json!({"text":texto}));
                }
                Event::Key { key, pressed, .. } => {
                    let codigo = match key {
                        Key::Backspace => 8,
                        Key::Tab => 9,
                        Key::Enter => 13,
                        Key::Escape => 27,
                        Key::ArrowLeft => 37,
                        Key::ArrowUp => 38,
                        Key::ArrowRight => 39,
                        Key::ArrowDown => 40,
                        Key::Delete => 46,
                        _ => continue,
                    };
                    self.comando("Input.dispatchKeyEvent",json!({"type":if pressed {"keyDown"} else {"keyUp"},"key":key.name(),"windowsVirtualKeyCode":codigo,"text":if pressed && key==Key::Enter {"\r"} else {""}}));
                }
                _ => {}
            }
        }
    }
}

#[derive(Debug, Default)]
pub(super) struct Navegador {
    endereco: String,
    painel: Option<Painel>,
    erro: Option<String>,
}

impl Navegador {
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    pub(super) fn mostrar(&mut self, ui: &mut egui::Ui) {
        if let Some(erro) = &self.erro {
            ui.label(format!("Falha no navegador — {erro}"));
            if ui.button("Tentar novamente").clicked() {
                self.erro = None;
            }
            return;
        }
        ui.horizontal_wrapped(|ui| {
            let campo = ui.add(
                egui::TextEdit::singleline(&mut self.endereco)
                    .desired_width((ui.available_width() - 225.).max(90.))
                    .hint_text("http://localhost:3000"),
            );
            let ir = ui.button("Ir").clicked()
                || (campo.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)));
            if ui.button("Recarregar").clicked()
                && let Some(painel) = &self.painel
            {
                painel.comando("Page.reload", json!({}));
            }
            let abrir = ui.button("Abrir no navegador").clicked();
            if ir || abrir {
                let valor = self.endereco.trim();
                if valor.is_empty() {
                    return;
                }
                let url = if valor.starts_with("http://") || valor.starts_with("https://") {
                    valor.to_owned()
                } else {
                    format!("http://{valor}")
                };
                if abrir {
                    ui.ctx().open_url(egui::OpenUrl::new_tab(url));
                } else {
                    self.painel
                        .get_or_insert_with(|| Painel::novo(ui.ctx().clone()))
                        .comando("Page.navigate", json!({"url":url}));
                }
            }
        });
        let Some(painel) = self.painel.as_mut() else {
            ui.weak("Digite um endereço para iniciar o Chrome em um perfil temporário.");
            return;
        };
        if let Ok(resultado) = painel.rx.try_recv() {
            painel.pendente = false;
            match resultado {
                Ok((url, imagem)) => {
                    if url != painel.url && url != "about:blank" {
                        self.endereco.clone_from(&url);
                    }
                    painel.url = url;
                    if let Some(t) = &mut painel.textura {
                        t.set(imagem, egui::TextureOptions::LINEAR);
                    } else {
                        painel.textura = Some(ui.ctx().load_texture(
                            "navegador",
                            imagem,
                            egui::TextureOptions::LINEAR,
                        ));
                    }
                }
                Err(erro) => {
                    self.erro = Some(erro);
                    self.painel = None;
                    ui.ctx().request_repaint();
                    return;
                }
            }
        }
        let tamanho = ui
            .available_size()
            .floor()
            .clamp(egui::vec2(1., 1.), egui::vec2(4096., 4096.));
        if !painel.pendente {
            painel.pendente = painel
                .tx
                .send(Pedido::Quadro([tamanho.x as u32, tamanho.y as u32]))
                .is_ok();
        }
        if let Some(t) = &painel.textura {
            let resposta = ui.add(egui::Image::new((t.id(), tamanho)).sense(egui::Sense::click()));
            painel.entrada(ui, &resposta);
        } else {
            ui.spinner();
        }
    }
}
