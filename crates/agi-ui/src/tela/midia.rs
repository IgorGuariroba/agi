//! Anexos de mídia: leitura, miniaturas e anexos já enviados.

use super::egui;
use agi_protocolo::Anexo;
use base64::{Engine as _, engine::general_purpose::STANDARD};
use std::{
    io::Write,
    path::Path,
    process::{Command, Stdio},
    sync::{Arc, Mutex},
};

pub(super) fn sem_resumo<'a>(pedido: &'a str, anexos: &[Anexo]) -> &'a str {
    if anexos.is_empty() {
        return pedido;
    }
    pedido
        .strip_suffix(&agi_protocolo::anexo::resumo("", anexos))
        .unwrap_or(pedido)
        .trim_end()
}

fn extensao(p: &Path) -> String {
    p.extension()
        .unwrap_or_default()
        .to_string_lossy()
        .to_ascii_lowercase()
}
pub(super) fn ler(p: &Path) -> Option<Vec<u8>> {
    let m = p.metadata().ok()?;
    if !m.is_file() || m.len() > agi_protocolo::anexo::MAX_ARQUIVO as u64 {
        return None;
    }
    std::fs::read(p).ok()
}
fn imagem(
    ui: &mut egui::Ui,
    id: egui::Id,
    largura: f32,
    dados: impl FnOnce() -> Option<Vec<u8>>,
) -> bool {
    let textura = ui
        .data(|d| d.get_temp::<Option<egui::TextureHandle>>(id))
        .unwrap_or_else(|| {
            let t = dados().and_then(|bytes| {
                let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes))
                    .with_guessed_format()
                    .ok()?;
                let mut limites = image::Limits::default();
                limites.max_image_width = Some(8192);
                limites.max_image_height = Some(8192);
                limites.max_alloc = Some(96 * 1024 * 1024);
                reader.limits(limites);
                let img = reader.decode().ok()?.thumbnail(1200, 900).to_rgba8();
                Some(ui.ctx().load_texture(
                    "anexo",
                    egui::ColorImage::from_rgba_unmultiplied(
                        [img.width() as usize, img.height() as usize],
                        &img,
                    ),
                    egui::TextureOptions::default(),
                ))
            });
            ui.data_mut(|d| d.insert_temp(id, t.clone()));
            t
        });
    let Some(t) = textura else { return false };
    let r = ui.add(
        egui::Image::new(&t)
            .max_size(egui::vec2(largura.min(ui.available_width()), largura))
            .corner_radius(8)
            .sense(egui::Sense::click()),
    );
    let abrir = id.with("ampliar");
    if r.clicked() {
        ui.data_mut(|d| d.insert_temp(abrir, true));
    }
    if ui.data(|d| d.get_temp::<bool>(abrir).unwrap_or_default()) {
        let mut aberto = true;
        egui::Window::new("Imagem")
            .id(abrir)
            .open(&mut aberto)
            .show(ui.ctx(), |ui| {
                ui.add(egui::Image::new(&t).max_size(ui.ctx().content_rect().size() * 0.8));
            });
        if !aberto {
            ui.data_mut(|d| d.remove::<bool>(abrir));
        }
    }
    true
}

pub(super) fn miniatura(ui: &mut egui::Ui, p: &Path, largura: f32) -> bool {
    if !matches!(
        extensao(p).as_str(),
        "jpg" | "jpeg" | "png" | "gif" | "webp"
    ) {
        return false;
    }
    let id = egui::Id::new(("imagem", p, p.metadata().and_then(|m| m.modified()).ok()));
    imagem(ui, id, largura, || ler(p))
}

pub(super) fn enviados(ui: &mut egui::Ui, anexos: &[Anexo]) {
    for a in anexos.iter().filter(|a| !a.mime.starts_with("audio/")) {
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
            if a.mime.starts_with("image/")
                && imagem(ui, egui::Id::new(("foto", &a.dados)), 308., || {
                    STANDARD.decode(a.dados.as_bytes()).ok()
                })
            {
                return;
            }
            egui::Frame::group(ui.style())
                .corner_radius(8)
                .show(ui, |ui| {
                    ui.vertical(|ui| {
                        ui.label(&a.nome);
                        ui.weak(format!(
                            "{} · {} B",
                            extensao(Path::new(&a.nome)).to_uppercase(),
                            if a.mime == "text/plain" {
                                a.dados.len()
                            } else {
                                a.dados.trim_end_matches('=').len() * 3 / 4
                            }
                        ));
                        if a.mime == "text/plain" {
                            ui.collapsing("Conteúdo", |ui| {
                                egui::ScrollArea::vertical()
                                    .max_height(180.)
                                    .show(ui, |ui| {
                                        ui.monospace(a.dados.as_ref());
                                    });
                            });
                        }
                    });
                });
        });
    }
}

struct Tocando(std::process::Child);
impl Drop for Tocando {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}
type Player = Arc<Mutex<Tocando>>;

fn tocar(ui: &mut egui::Ui, nome: &str, bytes: impl FnOnce() -> Option<Vec<u8>>) {
    let id = ui.make_persistent_id(("som", nome, ui.next_auto_id()));
    let ativo = ui.data(|d| d.get_temp::<Player>(id)).is_some_and(|p| {
        p.lock()
            .is_ok_and(|mut p| matches!(p.0.try_wait(), Ok(None)))
    });
    if ativo {
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(150));
    } else {
        ui.data_mut(|d| d.remove::<Player>(id));
    }
    if ui
        .link(format!("{}  {nome}", if ativo { "■" } else { "▶" }))
        .clicked()
    {
        ui.data_mut(|d| d.remove::<Player>(id));
        if !ativo {
            let processo = bytes().and_then(|b| {
                let mut filho = Command::new("mpv")
                    .args([
                        "--no-config",
                        "--no-video",
                        "--really-quiet",
                        "--load-unsafe-playlists=no",
                        "--",
                        "-",
                    ])
                    .stdin(Stdio::piped())
                    .spawn()
                    .ok()?;
                let mut stdin = filho.stdin.take()?;
                std::thread::spawn(move || {
                    let _ = stdin.write_all(&b);
                });
                Some(Arc::new(Mutex::new(Tocando(filho))))
            });
            if let Some(p) = processo {
                ui.data_mut(|d| d.insert_temp(id, p));
            } else {
                ui.weak("Não foi possível reproduzir o áudio com mpv.");
            }
        }
    }
}
pub(super) fn audio(ui: &mut egui::Ui, a: &Anexo) {
    let mut nome = a.nome.clone();
    if a.mime == "audio/wav"
        && let Some(segundos) = duracao_wav(a)
    {
        use std::fmt::Write as _;
        let _ = write!(nome, "  {}:{:02}", segundos / 60, segundos % 60);
    }
    tocar(ui, &nome, || STANDARD.decode(a.dados.as_bytes()).ok());
}

fn duracao_wav(a: &Anexo) -> Option<u32> {
    let bytes = STANDARD
        .decode(a.dados.as_bytes().get(..a.dados.len().min(4096))?)
        .ok()?;
    let numero = |i: usize| Some(u32::from_le_bytes(bytes.get(i..i + 4)?.try_into().ok()?));
    let mut i = 12;
    let mut taxa = None;
    while let Some(tipo) = bytes.get(i..i + 4) {
        let tamanho = numero(i + 4)?;
        if tipo == b"fmt " && tamanho >= 16 {
            taxa = numero(i + 16);
        }
        if tipo == b"data" {
            return tamanho.checked_div(taxa?);
        }
        i += 8 + tamanho as usize + (tamanho % 2) as usize;
    }
    None
}

fn link(s: &str) -> Option<(&str, &Path, &str)> {
    s.match_indices("](").find_map(|(pos, _)| {
        let (prefixo, _) = s[..pos].rsplit_once('[')?;
        let (arquivo, depois) = s[pos + 2..].split_once(')')?;
        let p = Path::new(arquivo);
        if !p.is_absolute()
            || !matches!(
                extensao(p).as_str(),
                "png" | "jpg" | "jpeg" | "webp" | "gif" | "mp3" | "wav" | "html" | "htm"
            )
        {
            return None;
        }
        Some((prefixo.strip_suffix('!').unwrap_or(prefixo), p, depois))
    })
}
pub(super) fn texto(ui: &mut egui::Ui, mut s: &str) {
    while let Some((antes, p, depois)) = link(s) {
        if !antes.trim().is_empty() {
            ui.label(antes.trim_end());
        }
        let nome = p.file_name().unwrap_or_default().to_string_lossy();
        match extensao(p).as_str() {
            "wav" | "mp3" => tocar(ui, &nome, || ler(p)),
            "html" | "htm" => super::superficies::navegador::artefato(ui, p),
            _ => {
                if !miniatura(ui, p, 680.) {
                    ui.weak(format!("Imagem indisponível · {nome}"));
                }
            }
        }
        s = depois.trim_start_matches('\n');
    }
    if !s.is_empty() {
        ui.label(s);
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    #[test]
    fn separa_conteudo_sem_perder_marcadores_digitados() {
        let a = [Anexo::novo("demo.html".into(), b"<p>Oi</p>").unwrap()];
        let texto = "Oi\n[Anexo: anotação]";
        assert_eq!(
            sem_resumo(&agi_protocolo::anexo::resumo(texto, &a), &a),
            texto
        );
        assert_eq!(sem_resumo("[Anexo: demo.html]", &a), "");
        assert_eq!(sem_resumo(texto, &[]), texto);
    }
    #[test]
    fn reconhece_midia_local_sem_abrir_links_remotos() {
        assert!(link("![foto](https://example.org/a.png)").is_none());
        assert!(link("[link](/tmp/teste.rs)").is_none());
        assert_eq!(
            link("Oi ![foto](/tmp/a b.png) fim"),
            Some(("Oi ", Path::new("/tmp/a b.png"), " fim"))
        );
    }
}

#[cfg(test)]
mod testes_recursos {
    use super::*;
    use egui_kittest::{Harness, kittest::Queryable as _};

    #[test]
    fn miniatura_reutiliza_textura_e_rejeita_previa_grande() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("foto.png");
        image::RgbaImage::new(12, 16).save(&p).unwrap();
        let id = egui::Id::new("teste de cache");
        let mut leituras = 0;
        let mut tela = Harness::new_ui(|ui| {
            assert!(miniatura(ui, &p, 80.));
            assert!(imagem(ui, id, 80., || {
                leituras += 1;
                ler(&p)
            }));
        });
        tela.step();
        tela.step();
        drop(tela);
        assert_eq!(leituras, 1);
        assert!(ler(dir.path()).is_none());
        let grande = dir.path().join("grande.png");
        std::fs::File::create(&grande)
            .unwrap()
            .set_len(5 * 1024 * 1024)
            .unwrap();
        assert!(ler(&grande).is_none());
    }

    #[test]
    fn anexos_invalidos_mostram_nome_sem_interromper_o_texto() {
        let anexos = [
            Anexo::novo("foto.png".into(), b"\x89PNG\r\n\x1a\n").unwrap(),
            Anexo::novo("nota.txt".into(), b"texto").unwrap(),
            Anexo::novo("anexo.pdf".into(), b"%PDF-1.7").unwrap(),
        ];
        let dir = tempfile::tempdir().unwrap();
        let resposta = format!("Antes ![img]({}/ausente.png)\nDepois", dir.path().display());
        let tela = Harness::new_ui(|ui| {
            enviados(ui, &anexos);
            texto(ui, &resposta);
        });
        for nome in [
            "foto.png",
            "nota.txt",
            "anexo.pdf",
            "Antes",
            "Imagem indisponível · ausente.png",
            "Depois",
        ] {
            assert!(tela.query_by_label(nome).is_some(), "{nome}");
        }
    }

    #[test]
    fn duracao_de_audio_trata_taxa_zero_e_cabecalho_truncado() {
        let mut bytes = b"RIFF\0\0\0\0WAVEfmt ".to_vec();
        bytes.extend(16_u32.to_le_bytes());
        bytes.extend([0; 16]);
        bytes.extend(b"data");
        bytes.extend(61_000_u32.to_le_bytes());
        let anexo = |dados: &[u8]| Anexo::novo("voz.wav".into(), dados).unwrap();
        assert_eq!(duracao_wav(&anexo(&bytes)), None);
        bytes[28..32].copy_from_slice(&1000_u32.to_le_bytes());
        assert_eq!(duracao_wav(&anexo(&bytes[..42])), None);
        let wav = anexo(&bytes);
        assert_eq!(duracao_wav(&wav), Some(61));
        let tela = Harness::new_ui(|ui| audio(ui, &wav));
        assert!(tela.query_by_label("▶  voz.wav  1:01").is_some());
    }
}
