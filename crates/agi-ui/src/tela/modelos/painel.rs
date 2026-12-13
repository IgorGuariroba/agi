use super::{
    Agente, Align2, Cor, Esforco, EstadoApp, FontId, Icone, Key, Modelo, Modifiers, PainelAcesso,
    Permissao, Rect, Response, Seletor, Sense, Stroke, Ui, agente, egui, livre, permissao, vec2,
    visual,
};

fn cor(ui: &Ui, t: f32) -> Cor {
    ui.visuals()
        .panel_fill
        .lerp_to_gamma(ui.visuals().text_color(), t)
}
pub(super) fn fundo(ui: &Ui) -> Cor {
    if ui.visuals().dark_mode {
        Cor::from_rgb(29, 34, 49)
    } else {
        ui.visuals().window_fill
    }
}
fn texto(ui: &Ui, r: Rect, s: &str, tam: f32, c: Cor) {
    ui.painter()
        .with_clip_rect(ui.clip_rect().intersect(r))
        .text(
            r.left_center(),
            Align2::LEFT_CENTER,
            s,
            FontId::monospace(tam),
            c,
        );
}
pub(super) fn logo(a: Option<Agente>, tam: f32, cor: Cor) -> egui::Image<'static> {
    let fonte = match a {
        Some(Agente::Codex) => egui::include_image!("../../../assets/modelos/codex.png"),
        Some(Agente::Claude) => egui::include_image!("../../../assets/modelos/claude.png"),
        None => egui::include_image!("../../../assets/modelos/estrela.png"),
    };
    let tinta = if a == Some(Agente::Claude) {
        Cor::from_rgb(220, 119, 80)
    } else {
        cor
    };
    egui::Image::new(fonte)
        .fit_to_exact_size(vec2(tam, tam))
        .tint(tinta)
}
fn icone(ui: &Ui, r: Rect, imagem: &egui::Image<'_>, tam: f32) {
    imagem.paint_at(ui, Rect::from_center_size(r.center(), vec2(tam, tam)));
}
fn botao(ui: &mut Ui, r: Rect, nome: &str) -> Response {
    let resp = ui.interact(r, ui.make_persistent_id(nome), Sense::click());
    visual::rotulo(&resp, nome);
    if resp.hovered() {
        ui.painter().rect_filled(r, 4, cor(ui, 0.13));
    }
    resp
}
fn linha(ui: &Ui, a: egui::Pos2, b: egui::Pos2) {
    ui.painter()
        .line_segment([a, b], Stroke::new(1_f32, cor(ui, 0.10)));
}
pub(super) fn legenda(n: Esforco) -> &'static str {
    match n {
        Esforco::Low => "Low",
        Esforco::Medium => "Medium",
        Esforco::High => "High",
        Esforco::XHigh => "Extra High",
        Esforco::Max => "Max",
        Esforco::Ultra => "Ultra",
        Esforco::Persistent => "persistent",
    }
}

pub(super) fn botao_modelo(ui: &mut Ui, m: Option<&Modelo>, app: &EstadoApp) -> Response {
    let mut s = m.map_or_else(
        || {
            if app.modelo.is_empty() {
                match agente(app) {
                    Some(Agente::Claude) => "Claude".into(),
                    Some(Agente::Codex) => "Codex".into(),
                    None => "Modelo padrão".into(),
                }
            } else {
                app.modelo.clone()
            }
        },
        Modelo::curto,
    );
    if let Some(n) = app.esforco.or_else(|| m.and_then(|m| m.padrao)) {
        s.push(' ');
        s.push_str(legenda(n));
    }
    let texto = egui::RichText::new(s).monospace().size(14.);
    let mut b = egui::Button::new(texto.clone());
    if let Some(a) = agente(app) {
        b = egui::Button::image_and_text(logo(Some(a), 17., ui.visuals().weak_text_color()), texto);
    }
    let resp = ui.add(
        b.truncate()
            .frame_when_inactive(false)
            .min_size(vec2(0., 28.)),
    );
    visual::rotulo(&resp, "Modelo e esforço");
    resp
}

pub(super) fn conteudo(
    ui: &mut Ui,
    s: &mut Seletor,
    app: &mut EstadoApp,
    tam: egui::Vec2,
    abrindo: bool,
) {
    let (r, _) = ui.allocate_exact_size(tam, Sense::hover());
    let compacto = tam.x < 430.;
    let lateral = if compacto { 34. } else { 44. };
    let meio = if compacto {
        tam.x * 0.61
    } else {
        tam.x * 0.655
    };
    let base = tam.y - 44.;
    let rodape = base - 48.;
    let p = |x, y| r.min + vec2(x, y);
    let area = |x, y, w, h| Rect::from_min_size(p(x, y), vec2(w, h));
    linha(ui, p(lateral, 0.), p(lateral, base));
    linha(ui, p(meio, 0.), p(meio, base));
    linha(ui, p(0., base), p(tam.x, base));
    linha(ui, p(lateral, rodape), p(meio, rodape));
    barra(ui, s, app, area(0., 0., lateral, base));
    let recuo = if compacto { 4. } else { 12. };
    let esquerda = area(lateral + recuo, 0., meio - lateral - 2. * recuo, rodape);
    if s.personalizado {
        personalizar(ui, s, app, esquerda);
    } else {
        pesquisa(ui, s, esquerda, abrindo);
        let lista = Rect::from_min_max(esquerda.min + vec2(0., 52.), esquerda.max - vec2(0., 10.));
        modelos(ui, s, app, lista);
    }
    esforco(
        ui,
        s,
        app,
        area(meio + recuo, 0., tam.x - meio - 2. * recuo, base),
    );
    rodape_uso(
        ui,
        s,
        app,
        area(lateral + recuo, rodape, esquerda.width(), 48.),
    );
    let b = area((tam.x - 165.).max(0.), base + 5., 156., 34.);
    if controle_permissao(ui, b, *permissao(app), "Permissões").clicked() {
        s.acesso = if s.acesso == PainelAcesso::Fechado {
            PainelAcesso::Modos
        } else {
            PainelAcesso::Fechado
        };
    }
    if s.acesso != PainelAcesso::Fechado {
        painel_permissao(ui, s, app, r);
    }
}

fn filtros(ui: &mut Ui, s: &mut Seletor, r: Rect) {
    let mudar = ui.input_mut(|i| {
        let m = Modifiers::COMMAND | Modifiers::SHIFT;
        if i.consume_key(m, Key::ArrowUp) {
            -1
        } else {
            i32::from(i.consume_key(m, Key::ArrowDown))
        }
    });
    if mudar != 0 {
        let filtros = [None, Some(Agente::Codex), Some(Agente::Claude)];
        let atual = filtros.iter().position(|f| *f == s.filtro).unwrap_or(0);
        s.filtro = filtros[(atual + if mudar > 0 { 1 } else { 2 }) % filtros.len()];
        s.busca.clear();
        s.cursor = 0;
        s.personalizado = false;
    }
    for (a, nome, y) in [
        (None, "Favoritos", 22.),
        (Some(Agente::Codex), "Codex", 67.),
        (Some(Agente::Claude), "Claude", 107.),
    ] {
        let area = Rect::from_center_size(r.center_top() + vec2(0., y), vec2(r.width() - 6., 36.));
        if botao(ui, area, nome).on_hover_text(nome).clicked() {
            s.filtro = a;
            s.busca.clear();
            s.cursor = 0;
            s.personalizado = false;
        }
        if s.filtro == a && !s.personalizado {
            ui.painter().rect_filled(
                Rect::from_center_size(area.right_center() - vec2(2., 0.), vec2(3., 20.)),
                2,
                Cor::from_rgb(207, 155, 231),
            );
        }
        icone(ui, area, &logo(a, 21., ui.visuals().text_color()), 21.);
    }
}
fn barra(ui: &mut Ui, s: &mut Seletor, app: &EstadoApp, r: Rect) {
    filtros(ui, s, r);
    let b = Rect::from_center_size(r.center_bottom() - vec2(0., 22.), vec2(30., 32.));
    if botao(ui, b, "Adicionar modelo")
        .on_hover_text("Adicionar modelo")
        .clicked()
    {
        s.personalizado = !s.personalizado;
        s.provedor = s.filtro.or_else(|| agente(app));
        s.nome.clear();
    }
    icone(
        ui,
        b,
        &Icone::Mais.imagem(18.).tint(ui.visuals().weak_text_color()),
        18.,
    );
}

fn filho(ui: &mut Ui, r: Rect) -> Ui {
    let mut filho = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(r)
            .layout(egui::Layout::top_down(egui::Align::LEFT)),
    );
    filho.set_clip_rect(r.intersect(ui.clip_rect()));
    filho
}
fn pesquisa(ui: &mut Ui, s: &mut Seletor, r: Rect, abrindo: bool) {
    let faixa = r.with_max_y(r.top() + 42.);
    icone(
        ui,
        faixa.with_max_x(r.left() + 16.),
        &Icone::Busca.imagem(15.).tint(cor(ui, 0.55)),
        15.,
    );
    let campo = ui.put(
        faixa.with_min_x(r.left() + 20.).shrink2(vec2(0., 8.)),
        egui::TextEdit::singleline(&mut s.busca)
            .id_salt("busca_modelos")
            .font(FontId::monospace(14.))
            .frame(false)
            .margin(0)
            .hint_text("Pesquisar modelos…"),
    );
    visual::rotulo(&campo, "Pesquisar modelos");
    if abrindo {
        campo.request_focus();
    }
    if campo.changed() {
        s.cursor = 0;
    }
    let c = if campo.has_focus() {
        ui.visuals().hyperlink_color
    } else {
        cor(ui, 0.10)
    };
    ui.painter()
        .hline(faixa.x_range(), faixa.bottom(), Stroke::new(1_f32, c));
}
fn personalizar(ui: &mut Ui, s: &mut Seletor, app: &mut EstadoApp, r: Rect) {
    let mut ui = filho(ui, r);
    ui.add_space(10.);
    ui.label("Modelo personalizado");
    ui.horizontal_wrapped(|ui| {
        for (a, n) in [
            (None, "Padrão"),
            (Some(Agente::Codex), "Codex"),
            (Some(Agente::Claude), "Claude"),
        ] {
            ui.selectable_value(&mut s.provedor, a, n);
        }
    });
    let campo =
        ui.add(egui::TextEdit::singleline(&mut s.nome).hint_text("Identificador do modelo"));
    visual::rotulo(&campo, "Modelo");
    let id = s.nome.trim();
    if ui
        .add_enabled(
            !id.is_empty() && (livre(app) || agente(app) == s.provedor),
            egui::Button::new("Usar modelo"),
        )
        .clicked()
    {
        if let Some(a) = s.provedor
            && !s.modelos.iter().any(|m| m.agente == a && m.id == id)
        {
            s.modelos.push(Modelo::novo(a, id, id));
            s.prefs.personalizados.push((a, id.to_owned()));
            s.salvar(app);
        }
        Seletor::aplicar(app, s.provedor, id);
        s.personalizado = false;
        s.filtro = s.provedor;
        s.busca.clear();
    }
    if ui.button("Restaurar padrão").clicked() && Seletor::aplicar(app, s.provedor, "") {
        app.esforco = None;
        s.personalizado = false;
    }
}

fn teclado(ui: &Ui, s: &mut Seletor, lista: &[usize]) -> (Option<usize>, bool) {
    let mut rolar = false;
    let acao = ui.input_mut(|i| {
        for (k, key) in [
            Key::Num1,
            Key::Num2,
            Key::Num3,
            Key::Num4,
            Key::Num5,
            Key::Num6,
            Key::Num7,
            Key::Num8,
            Key::Num9,
        ]
        .into_iter()
        .enumerate()
        {
            if i.consume_key(Modifiers::COMMAND, key) || i.consume_key(Modifiers::CTRL, key) {
                return lista.get(k).copied();
            }
        }
        if i.consume_key(Modifiers::NONE, Key::ArrowDown) {
            s.cursor = (s.cursor + 1).min(lista.len().saturating_sub(1));
            rolar = true;
        }
        if i.consume_key(Modifiers::NONE, Key::ArrowUp) {
            s.cursor = s.cursor.saturating_sub(1);
            rolar = true;
        }
        if i.consume_key(Modifiers::NONE, Key::Enter) {
            return lista.get(s.cursor).copied();
        }
        None
    });
    (acao, rolar)
}
fn modelos(ui: &mut Ui, s: &mut Seletor, app: &mut EstadoApp, area: Rect) {
    let lista = s.indices();
    let (atalho, rolar) = teclado(ui, s, &lista);
    if let Some(i) = atalho
        && s.escolher(app, i)
    {
        ui.close();
        return;
    }
    let mut corpo = filho(ui, area);
    corpo.spacing_mut().item_spacing.y = 2.;
    let mut escolha = None;
    egui::ScrollArea::vertical()
        .id_salt(("modelos", &s.busca, format!("{:?}", s.filtro)))
        .auto_shrink([false, false])
        .max_height(area.height())
        .show(&mut corpo, |ui| {
            if lista.is_empty() {
                ui.weak(if s.filtro.is_none() && s.busca.is_empty() {
                    "Marque modelos com a estrela nas abas dos provedores."
                } else {
                    "Nenhum modelo encontrado"
                });
            }
            for (k, &i) in lista.iter().enumerate() {
                let m = &s.modelos[i];
                let habilitado = livre(app) || agente(app) == Some(m.agente);
                let (rect, _) =
                    ui.allocate_exact_size(vec2(ui.available_width(), 32.), Sense::hover());
                if rolar && s.cursor == k {
                    ui.scroll_to_rect(rect, None);
                }
                if !ui.is_rect_visible(rect) {
                    continue;
                }
                if ui.rect_contains_pointer(rect)
                    && ui.input(|i| i.pointer.delta() != egui::Vec2::ZERO)
                {
                    s.cursor = k;
                }
                let ativo = agente(app) == Some(m.agente) && app.modelo == m.id;
                let favorito = s.prefs.favoritos.contains(&m.chave());
                if s.cursor == k {
                    ui.painter().rect_filled(rect, 4, cor(ui, 0.11));
                }
                let atalho = if rect.width() > 215. && k < 9 {
                    56.
                } else {
                    0.
                };
                let estrela = rect
                    .with_max_x(rect.right() - atalho)
                    .with_min_x(rect.right() - atalho - 24.);
                let resp = ui.interact(
                    rect.with_max_x(estrela.left()),
                    ui.make_persistent_id(("modelo", i)),
                    Sense::click(),
                );
                visual::rotulo(&resp, &m.id);
                if habilitado && resp.clicked() {
                    escolha = Some(i);
                }
                if !habilitado {
                    resp.on_hover_text("Aguarde o fim do turno e da fila para trocar de agente.");
                }
                desenhar_modelo(ui, rect.with_max_x(estrela.left()), m, ativo, habilitado);
                favoritar(ui, s, app, i, estrela, favorito, s.cursor == k);
                if atalho > 0. {
                    let pill = rect.with_min_x(estrela.right() + 3.).shrink2(vec2(1., 6.));
                    ui.painter().rect_filled(pill, 4, cor(ui, 0.12));
                    texto(
                        ui,
                        pill.shrink(3.),
                        &format!("Ctrl+{}", k + 1),
                        12.,
                        ui.visuals().weak_text_color(),
                    );
                }
            }
        });
    if let Some(i) = escolha {
        s.escolher(app, i);
    }
}

fn esforco(ui: &mut Ui, s: &Seletor, app: &mut EstadoApp, r: Rect) {
    let m = s.atual(app);
    let cab = r.with_max_y(r.top() + 42.);
    let fraco = ui.visuals().weak_text_color();
    texto(ui, cab, "Reasoning", 14., fraco);
    if let Some(m) = m
        && r.width() > 145.
    {
        texto(ui, cab.with_min_x(r.left() + 92.), &m.curto(), 12., fraco);
    }
    linha(ui, cab.left_bottom(), cab.right_bottom());
    let mut corpo = filho(ui, r.with_min_y(cab.bottom() + 8.));
    corpo.spacing_mut().item_spacing.y = 2.;
    let niveis = m.map_or(&Esforco::TODOS[..3], |m| m.niveis.as_slice());
    let padrao = m.and_then(|m| m.padrao);
    let mut fechou = false;
    egui::ScrollArea::vertical()
        .id_salt("esforcos")
        .auto_shrink([false, false])
        .show(&mut corpo, |ui| {
            for &n in niveis {
                let (area, _) =
                    ui.allocate_exact_size(vec2(ui.available_width(), 32.), Sense::hover());
                let b = botao(ui, area, n.nome());
                texto(
                    ui,
                    area.shrink(4.),
                    legenda(n),
                    14.,
                    ui.visuals().text_color(),
                );
                if app.esforco.or(padrao) == Some(n) {
                    icone(
                        ui,
                        area.with_min_x(area.right() - 25.),
                        &Icone::Check.imagem(14.).tint(ui.visuals().text_color()),
                        14.,
                    );
                } else if padrao == Some(n) && area.width() > 130. {
                    texto(
                        ui,
                        area.with_min_x(area.right() - 52.),
                        "Padrão",
                        12.,
                        fraco,
                    );
                }
                if b.clicked() {
                    app.esforco = Some(n);
                    fechou = true;
                }
            }
            ui.separator();
            if m.is_some_and(|m| m.acesso_standard) {
                let (r, _) =
                    ui.allocate_exact_size(vec2(ui.available_width(), 40.), Sense::hover());
                let b = botao(ui, r, "Cyber Access");
                texto(ui, r.translate(vec2(4., -9.)), "Cyber Access", 12., fraco);
                texto(
                    ui,
                    r.translate(vec2(4., 9.)),
                    "Standard",
                    14.,
                    ui.visuals().text_color(),
                );
                icone(
                    ui,
                    r.with_min_x(r.right() - 18.),
                    &Icone::SetaDireita.imagem(13.).tint(fraco),
                    13.,
                );
                egui::Popup::menu(&b).width(186.).show(|ui| {
                    ui.label("Cyber Access");
                    ui.separator();
                    ui.horizontal(|ui| {
                        Icone::Check.mostrar(ui);
                        ui.label("Standard");
                    });
                    ui.weak("Disponível para este modelo na conta do Codex.");
                });
            }
            if ui.small_button("Usar padrão").clicked() {
                app.esforco = None;
                fechou = true;
            }
        });
    if fechou {
        ui.close();
    }
}

fn rodape_uso(ui: &mut Ui, s: &mut Seletor, app: &EstadoApp, r: Rect) {
    let c = ui.visuals().weak_text_color();
    let origem = agente(app);
    let nome = match origem {
        Some(Agente::Codex) => "Codex",
        Some(Agente::Claude) => "Claude",
        None => "Agente padrão",
    };
    let bot = r
        .with_min_x((r.right() - 115.).max(r.left()))
        .shrink2(vec2(0., 7.));
    if r.width() > 195. {
        icone(ui, r.with_max_x(r.left() + 16.), &logo(origem, 13., c), 13.);
        texto(
            ui,
            r.with_min_x(r.left() + 22.).with_max_x(bot.left()),
            nome,
            12.,
            c,
        );
    }
    if botao(ui, bot, "Ver uso").clicked() {
        s.uso = !s.uso;
    }
    texto(ui, bot.shrink(4.), "Ver uso", 12., c);
    icone(
        ui,
        bot.with_min_x(bot.right() - 20.),
        &Icone::Uso.imagem(14.).tint(c),
        14.,
    );
    if s.uso {
        let uso = app.resumo_uso();
        let area = r.with_min_y(r.top() - 57.).with_max_y(r.top());
        ui.interact(area, ui.id().with("uso_modelos"), Sense::click());
        ui.painter().rect_filled(area, 5, ui.visuals().panel_fill);
        texto(
            ui,
            area.translate(vec2(6., -10.)),
            &format!("Entrada  {}", uso.entrada_total),
            12.,
            c,
        );
        texto(
            ui,
            area.translate(vec2(6., 10.)),
            &format!("Saída    {}", uso.saida_total),
            12.,
            c,
        );
    }
}
fn modo(p: Permissao) -> (&'static str, &'static str, Icone) {
    match p {
        Permissao::Padrao => ("Padrão", "Usa as aprovações normais do agente.", Icone::Bot),
        Permissao::Leitura => (
            "Somente leitura",
            "Codex somente leitura ou Claude em modo de plano.",
            Icone::Arquivos,
        ),
        Permissao::Edicao => (
            "Editar projeto",
            "Permite editar os arquivos do projeto.",
            Icone::Nova,
        ),
        Permissao::Total => (
            "Acesso total",
            "Permite comandos e edições sem perguntar.",
            Icone::Terminal,
        ),
    }
}
pub(super) fn controle_permissao(ui: &mut Ui, r: Rect, p: Permissao, rotulo: &str) -> Response {
    let (nome, _, icone_modo) = modo(p);
    let resposta = botao(ui, r, rotulo);
    let c = if p == Permissao::Total {
        ui.visuals().warn_fg_color
    } else {
        ui.visuals().weak_text_color()
    };
    ui.painter().text(
        r.right_center() - vec2(18., 0.),
        Align2::RIGHT_CENTER,
        nome,
        FontId::monospace(12.),
        c,
    );
    let w = ui
        .painter()
        .layout_no_wrap(nome.into(), FontId::monospace(12.), c)
        .size()
        .x;
    icone(
        ui,
        Rect::from_center_size(r.right_center() - vec2(w + 32., 0.), vec2(15., 15.)),
        &icone_modo.imagem(14.).tint(c),
        14.,
    );
    icone(
        ui,
        r.with_min_x(r.right() - 16.),
        &Icone::SetaBaixo.imagem(13.).tint(c),
        13.,
    );
    resposta
}
fn painel_permissao(ui: &mut Ui, s: &mut Seletor, app: &mut EstadoApp, r: Rect) {
    let area = Rect::from_min_max(
        r.right_bottom() - vec2(310_f32.min(r.width() - 4.), 191.),
        r.right_bottom() - vec2(8., 42.),
    );
    let mut painel = filho(ui, area);
    painel.interact(area, painel.id().with("fundo_permissoes"), Sense::click());
    egui::Frame::NONE
        .fill(ui.visuals().panel_fill)
        .stroke(Stroke::new(2_f32, ui.visuals().text_color()))
        .corner_radius(6)
        .inner_margin(10)
        .show(&mut painel, |ui| {
            ui.set_width(area.width() - 24.);
            ui.weak("Permissões");
            let atual = permissao(app);
            let mut ver = if s.acesso == PainelAcesso::Confirmar {
                Permissao::Total
            } else {
                *atual
            };
            ui.horizontal(|ui| {
                let w = (ui.available_width() - 3. * ui.spacing().item_spacing.x) / 4.;
                for p in [
                    Permissao::Leitura,
                    Permissao::Edicao,
                    Permissao::Padrao,
                    Permissao::Total,
                ] {
                    let (nome, _, icone) = modo(p);
                    let b = ui.add_sized(
                        [w, 27.],
                        egui::Button::image(icone.imagem(15.).tint(ui.visuals().text_color()))
                            .selected(*atual == p),
                    );
                    visual::rotulo(&b, nome);
                    if b.hovered() {
                        ver = p;
                    }
                    if b.clicked() {
                        if p == Permissao::Total {
                            s.acesso = PainelAcesso::Confirmar;
                        } else {
                            *atual = p;
                            s.acesso = PainelAcesso::Fechado;
                        }
                    }
                }
            });
            if s.acesso == PainelAcesso::Confirmar {
                ui.colored_label(
                    ui.visuals().warn_fg_color,
                    "Comandos e edições sem aprovação nesta conversa.",
                );
                ui.horizontal(|ui| {
                    if ui.button("Confirmar acesso total").clicked() {
                        *atual = Permissao::Total;
                        s.acesso = PainelAcesso::Fechado;
                    }
                    if ui.button("Cancelar").clicked() {
                        s.acesso = PainelAcesso::Modos;
                    }
                });
            } else {
                let (nome, descricao, _) = modo(ver);
                ui.label(nome);
                ui.weak(descricao);
            }
        });
}

fn desenhar_modelo(ui: &Ui, rect: Rect, m: &Modelo, ativo: bool, habilitado: bool) {
    let c = if habilitado {
        ui.visuals().text_color()
    } else {
        cor(ui, 0.47)
    };
    icone(
        ui,
        rect.with_max_x(rect.left() + 30.),
        &logo(Some(m.agente), 17., c),
        17.,
    );
    let label = rect
        .with_min_x(rect.left() + 32.)
        .with_max_x(rect.right() - if ativo { 16. } else { 0. });
    texto(ui, label, &m.nome, 14., c);
    if ativo {
        let w = ui
            .painter()
            .layout_no_wrap(m.nome.clone(), FontId::monospace(14.), c)
            .size()
            .x;
        icone(
            ui,
            Rect::from_center_size(
                label.left_center() + vec2((w + 12.).min(label.width() + 8.), 0.),
                vec2(14., 14.),
            ),
            &Icone::Check.imagem(13.).tint(c),
            13.,
        );
    }
}

fn favoritar(
    ui: &mut Ui,
    s: &mut Seletor,
    app: &mut EstadoApp,
    i: usize,
    estrela: Rect,
    favorito: bool,
    realce: bool,
) {
    let m = &s.modelos[i];
    let nome = format!("Favoritar {}", m.nome);
    let fav = botao(ui, estrela, &nome);
    if favorito || fav.hovered() || realce {
        icone(
            ui,
            estrela,
            &logo(
                None,
                13.,
                if favorito {
                    Cor::from_rgb(212, 175, 133)
                } else {
                    cor(ui, 0.38)
                },
            ),
            13.,
        );
    }
    if fav.clicked() {
        if favorito {
            s.prefs.favoritos.retain(|f| *f != m.chave());
        } else {
            s.prefs.favoritos.push(m.chave());
        }
        s.salvar(app);
    }
}

pub(super) fn lista_configuracao(
    ui: &mut Ui,
    s: &mut Seletor,
    escolha: &crate::preferencias::Escolha,
    abrindo: bool,
) -> Option<usize> {
    let (r, _) = ui.allocate_exact_size(vec2(360., 300.), Sense::hover());
    let faixa = r.with_max_x(r.left() + 44.);
    linha(ui, faixa.right_top(), faixa.right_bottom());
    filtros(ui, s, faixa);
    let corpo = r
        .with_min_x(faixa.right() + 12.)
        .with_max_x(r.right() - 12.);
    pesquisa(ui, s, corpo, abrindo);
    let mut lista_ui = filho(ui, corpo.with_min_y(corpo.top() + 52.));
    let lista = s.indices();
    let (mut selecionado, rolar) = teclado(ui, s, &lista);
    egui::ScrollArea::vertical()
        .id_salt(("preferencias", &s.busca, format!("{:?}", s.filtro)))
        .show(&mut lista_ui, |ui| {
            ui.spacing_mut().item_spacing.y = 2.;
            if lista.is_empty() {
                ui.weak("Nenhum modelo encontrado");
            }
            for (k, &i) in lista.iter().enumerate() {
                let m = &s.modelos[i];
                let (rect, resp) =
                    ui.allocate_exact_size(vec2(ui.available_width(), 32.), Sense::click());
                visual::rotulo(&resp, &m.id);
                if resp.hovered() && ui.input(|i| i.pointer.delta() != egui::Vec2::ZERO) {
                    s.cursor = k;
                }
                if s.cursor == k {
                    if rolar {
                        ui.scroll_to_rect(rect, None);
                    }
                    ui.painter().rect_filled(rect, 4, cor(ui, 0.11));
                }
                if resp.clicked() {
                    selecionado = Some(i);
                }
                let ativo = escolha.agente == m.agente && escolha.modelo == m.id;
                desenhar_modelo(ui, rect.with_max_x(rect.right() - 55.), m, ativo, true);
                if k < 9 {
                    texto(
                        ui,
                        rect.with_min_x(rect.right() - 51.),
                        &format!("Ctrl+{}", k + 1),
                        12.,
                        ui.visuals().weak_text_color(),
                    );
                }
            }
        });
    selecionado
}
