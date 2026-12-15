//! Desfoque do fundo atrás do diálogo (o `backdrop-filter` da régua).
//!
//! O egui não lê o quadro já pintado, mas as formas da primeira tela ainda estão na camada de
//! fundo quando o diálogo é desenhado. Elas são trocadas por cópias deslocadas, com pesos
//! gaussianos e alfa zero (cor pré-multiplicada com alfa zero soma no destino): a soma das
//! cópias é a convolução da tela, já multiplicada pelo véu.

use eframe::egui;
use egui::{Color32, LayerId, epaint, vec2};

/// Amostras de cada lado do centro, por eixo.
const RAIO: i8 = 4;
/// Distância entre amostras, em pontos.
const PASSO: f32 = 2.;
/// Desvio-padrão da gaussiana, em pontos.
const SIGMA: f32 = 4.9;
/// Fração da luz da primeira tela que atravessa o véu.
const VEU: f32 = 0.287;

/// Substitui o que a camada de fundo pintou neste quadro pela versão desfocada e escurecida.
pub(super) fn desfocar_fundo(ctx: &egui::Context) {
    let formas = ctx.graphics_mut(|g| std::mem::take(g.entry(LayerId::background())));
    let gauss = |i: i8| (-(f32::from(i) * PASSO).powi(2) / (2. * SIGMA * SIGMA)).exp();
    let norma: f32 = (-RAIO..=RAIO).map(gauss).sum();
    // O preenchimento da tela fica de fora da soma: é uniforme (o desfoque não o muda) e precisa
    // continuar opaco, por baixo das cópias aditivas.
    let tela = ctx.content_rect();
    let mut base = Color32::BLACK;
    let formas: Vec<_> = formas
        .all_entries()
        .filter(|f| match &f.shape {
            epaint::Shape::Rect(r) if r.fill.is_opaque() && r.rect.contains_rect(tela) => {
                base = parcela(r.fill, 0., VEU).to_opaque();
                false
            }
            _ => true,
        })
        .cloned()
        .collect();
    let mut saida = vec![(tela, epaint::Shape::rect_filled(tela, 0., base))];
    let mut antes = 0.;
    for y in -RAIO..=RAIO {
        for x in -RAIO..=RAIO {
            let depois = antes + VEU * gauss(x) * gauss(y) / (norma * norma);
            let desvio = vec2(f32::from(x), f32::from(y)) * PASSO;
            for forma in &formas {
                let mut copia = forma.shape.clone();
                epaint::shape_transform::adjust_colors(&mut copia, move |cor| {
                    if *cor != Color32::PLACEHOLDER {
                        *cor = parcela(*cor, antes, depois);
                    }
                });
                copia.translate(desvio);
                saida.push((forma.clip_rect.expand(f32::from(RAIO) * PASSO), copia));
            }
            antes = depois;
        }
    }
    ctx.graphics_mut(|g| {
        let fundo = g.entry(LayerId::background());
        for (recorte, forma) in saida {
            fundo.add(recorte, forma);
        }
    });
}

/// Parte aditiva de `cor` entre os pesos acumulados `antes` e `depois`. Arredondar o acumulado,
/// e não cada peso, faz as amostras somarem o valor certo apesar dos 8 bits por canal.
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "O produto de um canal por um peso em 0..=1 cabe em u8."
)]
fn parcela(cor: Color32, antes: f32, depois: f32) -> Color32 {
    let canal = |c: u8| {
        ((f32::from(c) * depois).round() - (f32::from(c) * antes).round()).clamp(0., 255.) as u8
    };
    Color32::from_rgba_premultiplied(canal(cor.r()), canal(cor.g()), canal(cor.b()), 0)
}
