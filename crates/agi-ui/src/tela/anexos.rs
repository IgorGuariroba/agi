//! Imagens do compositor e da fila.
use crate::estado::EstadoApp;
use agi_protocolo::{Imagem, MAX_BASE64, MAX_IMAGENS};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use eframe::egui;
use image::{DynamicImage, ImageReader, RgbaImage};
use std::{io::Cursor, path::Path};

fn ler(bytes: &[u8]) -> Option<DynamicImage> {
    if bytes.len() > 32 * 1024 * 1024 {
        return None;
    }
    let mut leitor = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    let mut limites = image::Limits::default();
    limites.max_image_width = Some(10000);
    limites.max_image_height = Some(10000);
    limites.max_alloc = Some(128 * 1024 * 1024);
    leitor.limits(limites);
    leitor.decode().ok()
}

fn arquivo(p: &Path) -> Option<DynamicImage> {
    let info = p.metadata().ok()?;
    if !info.is_file() || info.len() > 32 * 1024 * 1024 {
        return None;
    }
    ler(&std::fs::read(p).ok()?)
}

fn colar() -> Option<DynamicImage> {
    let dados = arboard::Clipboard::new().ok()?.get_image().ok()?;
    let img = RgbaImage::from_raw(
        dados.width.try_into().ok()?,
        dados.height.try_into().ok()?,
        dados.bytes.into_owned(),
    )?;
    Some(img.into())
}

fn adicionar(imagens: &mut Vec<Imagem>, img: Option<DynamicImage>) -> Result<(), &'static str> {
    if imagens.len() >= MAX_IMAGENS {
        return Err("Máximo de doze imagens por pedido.");
    }
    let img = img.ok_or("Não foi possível ler a imagem. Use PNG, JPEG ou WebP de até 32 MiB.")?;
    let img = if img.width().max(img.height()) > 1568 {
        img.thumbnail(1568, 1568)
    } else {
        img
    }
    .into_rgb8();
    let mut bytes = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut bytes, 90)
        .encode_image(&img)
        .map_err(|_| "Falha ao converter imagem.")?;
    let dados = STANDARD.encode(bytes);
    if dados.len() + imagens.iter().map(|i| i.0.len()).sum::<usize>() > MAX_BASE64 {
        return Err("Imagens acima do limite de 6 MiB em base64.");
    }
    imagens.push(Imagem(dados.into()));
    Ok(())
}

fn textura(ctx: &egui::Context, img: &Imagem) -> Option<egui::TextureHandle> {
    let id = egui::Id::new(("miniatura", &img.0));
    if let Some(t) = ctx.data(|d| d.get_temp(id)) {
        return Some(t);
    }
    let rgba = ler(&STANDARD.decode(img.0.as_bytes()).ok()?)?
        .thumbnail(112, 112)
        .to_rgba8();
    let cor = egui::ColorImage::from_rgba_unmultiplied(
        [rgba.width() as usize, rgba.height() as usize],
        rgba.as_raw(),
    );
    let t = ctx.load_texture("miniatura", cor, egui::TextureOptions::LINEAR);
    ctx.data_mut(|d| d.insert_temp(id, t.clone()));
    Some(t)
}

pub(super) fn miniaturas(ui: &mut egui::Ui, imagens: &mut Vec<Imagem>) -> bool {
    if imagens.is_empty() {
        return false;
    }
    let mut remover = None;
    ui.horizontal_wrapped(|ui| {
        for (n, img) in imagens.iter().enumerate() {
            ui.group(|ui| {
                if let Some(t) = textura(ui.ctx(), img) {
                    ui.image((t.id(), t.size_vec2() * 0.5));
                } else {
                    ui.label("Imagem inválida");
                }
                if ui
                    .small_button("×")
                    .on_hover_text(format!("Remover imagem {}", n + 1))
                    .clicked()
                {
                    remover = Some(n);
                }
            });
        }
    });
    if let Some(n) = remover {
        imagens.remove(n);
        true
    } else {
        false
    }
}

pub(super) fn compositor(ui: &mut egui::Ui, estado: &mut EstadoApp) -> bool {
    let imagens = match estado
        .thread_ativa
        .as_ref()
        .and_then(|id| estado.threads.get_mut(id))
    {
        Some(t) => &mut t.imagens,
        None => &mut estado.imagens_iniciais,
    };
    let mut erro = None;
    let mut anexar = |img| {
        if let Err(e) = adicionar(imagens, img) {
            erro = Some(e);
        }
    };
    for f in ui.input(|i| i.raw.dropped_files.clone()) {
        anexar(
            f.bytes
                .as_deref()
                .map_or_else(|| f.path.as_deref().and_then(arquivo), ler),
        );
    }
    ui.horizontal_wrapped(|ui| {
        if ui
            .button("Colar imagem")
            .on_hover_text("Ctrl+Shift+I")
            .clicked()
            || ui.input_mut(|i| {
                i.consume_key(egui::Modifiers::CTRL | egui::Modifiers::SHIFT, egui::Key::I)
            })
        {
            anexar(colar());
        }
        let id = ui.id().with("caminho_imagem");
        let mut caminho = ui
            .data_mut(|d| d.get_temp::<String>(id))
            .unwrap_or_default();
        ui.add(
            egui::TextEdit::singleline(&mut caminho)
                .hint_text("Caminho da imagem")
                .desired_width(180.0),
        );
        if ui
            .button("Anexar imagem")
            .on_hover_text("Ou arraste imagens para a janela")
            .clicked()
        {
            let img = arquivo(Path::new(caminho.trim()));
            if img.is_some() {
                caminho.clear();
            }
            anexar(img);
        }
        ui.data_mut(|d| d.insert_temp(id, caminho));
    });
    miniaturas(ui, imagens);
    let presentes = !imagens.is_empty();
    if let Some(e) = erro {
        estado.registrar_aviso(e);
    }
    presentes
}

#[cfg(test)]
mod testes {
    use super::*;

    fn png_valido(largura: u32, altura: u32) -> Vec<u8> {
        let img = RgbaImage::from_pixel(largura, altura, image::Rgba([20, 120, 220, 255]));
        let mut bytes = Vec::new();
        DynamicImage::ImageRgba8(img)
            .write_to(&mut Cursor::new(&mut bytes), image::ImageFormat::Png)
            .unwrap();
        bytes
    }

    #[test]
    fn ler_e_arquivo_validam_formato_e_caminho() {
        let png = png_valido(4, 4);
        assert!(ler(&png).is_some());
        assert!(ler(b"nao e imagem").is_none());

        let dir = tempfile::tempdir().unwrap();
        assert!(arquivo(dir.path()).is_none());
        let caminho = dir.path().join("exemplo.png");
        std::fs::write(&caminho, &png).unwrap();
        assert!(arquivo(&caminho).is_some());
        assert!(arquivo(&dir.path().join("ausente.png")).is_none());
    }

    #[test]
    fn adicionar_redimensiona_e_respeita_limites() {
        let mut lista = Vec::new();
        assert!(adicionar(&mut lista, None).is_err());

        // Imagem maior que 1568px é reduzida mantendo o fluxo JPEG em base64.
        let grande = DynamicImage::ImageRgba8(RgbaImage::new(1600, 100));
        adicionar(&mut lista, Some(grande)).unwrap();
        assert_eq!(lista.len(), 1);
        let decodificada = ler(&STANDARD.decode(lista[0].0.as_bytes()).unwrap()).unwrap();
        assert!(decodificada.width() <= 1568);

        while lista.len() < MAX_IMAGENS {
            adicionar(
                &mut lista,
                Some(DynamicImage::ImageRgba8(RgbaImage::new(2, 2))),
            )
            .unwrap();
        }
        assert!(
            adicionar(
                &mut lista,
                Some(DynamicImage::ImageRgba8(RgbaImage::new(2, 2)))
            )
            .is_err()
        );
    }
}
