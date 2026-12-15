//! Primeira tela: configuração inicial de Agentes (paridade casca.1–12, tema escuro).

use std::path::Path;

use agi_ui::atalhos::MapaAtalhos;
use agi_ui::tela::AppUi;
use agi_ui::transporte::TransporteMemoria;
use eframe::egui;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable as _};

/// Sem executáveis de Agentes (pasta vazia): nada depende do que está instalado na máquina.
fn app(config: Option<&Path>) -> AppUi<TransporteMemoria> {
    let app = AppUi::new(
        TransporteMemoria::new(true),
        MapaAtalhos::default(),
        config.map(|c| c.join("atalhos.json")),
    );
    match config {
        Some(c) => app.com_executaveis_de_agentes(c.join("sem-agentes")),
        None => app,
    }
}

fn harness(app: AppUi<TransporteMemoria>) -> Harness<'static, AppUi<TransporteMemoria>> {
    Harness::builder()
        .with_max_steps(8)
        .with_size(egui::vec2(1440., 900.))
        .with_pixels_per_point(1.)
        .build_state(|ctx, app| app.desenhar(ctx), app)
}

fn perto(obtido: f32, esperado: f32, tolerancia: f32, o_que: &str) {
    assert!(
        (obtido - esperado).abs() <= tolerancia,
        "{o_que}: obtido {obtido}, esperado {esperado} ± {tolerancia}"
    );
}

#[test]
fn primeiro_uso_mostra_a_configuracao_de_agentes_sem_a_barra_lateral() {
    let pasta = tempfile::tempdir().unwrap();
    let mut h = harness(app(Some(pasta.path())));
    h.run();
    for nome in [
        "Configure os Agentes. Instale, entre, cole código.",
        "Configurar todos",
        "Agentes",
        "Claude",
        "Codex",
        "Antigravity",
        "Configurar Claude",
        "Configurar Codex",
        "Configurar Antigravity",
        "Adicionar mais Agentes",
        "Projetos · depois do primeiro Agente pronto",
        "Iniciar sem Agente",
        "Iniciar",
    ] {
        assert!(h.query_by_label(nome).is_some(), "falta {nome:?}");
    }
    assert_eq!(h.query_all_by_label("Não configurado").count(), 3);
    assert!(
        h.query_by_label("Configurações").is_none(),
        "a barra lateral não aparece"
    );
    assert!(h.get_by_label("Iniciar").accesskit_node().is_disabled());
}

#[test]
fn sem_arquivo_de_preferencias_o_app_abre_direto_na_conversa() {
    let mut h = harness(app(None));
    h.run();
    assert!(h.query_by_label("Iniciar sem Agente").is_none());
}

#[test]
fn iniciar_sem_agente_abre_o_app_e_persiste_apos_reinicio() {
    let pasta = tempfile::tempdir().unwrap();
    let mut h = harness(app(Some(pasta.path())));
    h.run();
    h.get_by_label("Iniciar sem Agente").click();
    h.run();
    assert!(h.query_by_label("Iniciar sem Agente").is_none());
    assert!(h.query_by_label("Configurações").is_some());
    drop(h);

    let mut h = harness(app(Some(pasta.path())));
    h.run();
    assert!(h.query_by_label("Iniciar sem Agente").is_none());
}

#[test]
fn quem_ja_usava_o_app_nao_ve_a_primeira_tela() {
    let pasta = tempfile::tempdir().unwrap();
    std::fs::write(pasta.path().join("dispositivo.json"), r#"{"escala":100}"#).unwrap();
    let mut h = harness(app(Some(pasta.path())));
    h.run();
    assert!(h.query_by_label("Iniciar sem Agente").is_none());
}

#[test]
fn adicionar_mais_agentes_alterna_a_lista_pelo_teclado() {
    let pasta = tempfile::tempdir().unwrap();
    let mut h = harness(app(Some(pasta.path())));
    h.run();
    assert!(h.query_by_label("Ativar: fx").is_none());
    h.get_by_label("Adicionar mais Agentes").focus();
    h.run();
    h.key_press(egui::Key::Enter);
    h.run();
    for nome in [
        "Ativar: fx",
        "Ativar: Grok Build",
        "Ativar: Kiro",
        "Ativar: Muse Code",
        "Ativar: OpenCode",
        "Ativar: Pi",
        "Mais Agentes no Registro ACP",
        "Explorar",
    ] {
        assert!(h.query_by_label(nome).is_some(), "falta {nome:?}");
    }
    h.key_press(egui::Key::Escape);
    h.run();
    assert!(h.query_by_label("Ativar: fx").is_some(), "Esc não recolhe");
    assert!(
        h.get_by_label("Adicionar mais Agentes").is_focused(),
        "Esc tirou o foco"
    );
    h.key_press(egui::Key::Enter);
    h.run();
    assert!(h.query_by_label("Ativar: fx").is_none());
}

#[test]
fn tab_percorre_os_controles_na_ordem_da_regua() {
    let pasta = tempfile::tempdir().unwrap();
    let mut h = harness(app(Some(pasta.path())));
    h.run();
    for nome in [
        "Configurar todos",
        "Configurar Claude",
        "Configurar Codex",
        "Configurar Antigravity",
        "Adicionar mais Agentes",
        "Iniciar sem Agente",
    ] {
        h.key_press(egui::Key::Tab);
        h.run();
        assert!(
            h.get_by_label(nome).is_focused(),
            "foco esperado em {nome:?}"
        );
    }
    // Depois do último controle, o Tab sai para o corpo da página; o seguinte recomeça.
    h.key_press(egui::Key::Tab);
    h.run();
    assert!(!h.get_by_label("Iniciar sem Agente").is_focused());
    assert!(!h.get_by_label("Configurar todos").is_focused());
    h.key_press(egui::Key::Tab);
    h.run();
    assert!(h.get_by_label("Configurar todos").is_focused());
}

#[test]
fn geometria_em_1440_segue_a_regua() {
    let pasta = tempfile::tempdir().unwrap();
    let mut h = harness(app(Some(pasta.path())));
    h.run();
    let r = |nome: &str| h.get_by_label(nome).rect();
    let titulo = r("Configure os Agentes. Instale, entre, cole código.");
    perto(titulo.min.x, 360., 2., "título x");
    perto(titulo.center().y, 96., 2., "título centro y");
    let todos = r("Configurar todos");
    perto(todos.max.x, 1080., 2., "Configurar todos direita");
    perto(todos.min.y, 82., 2., "Configurar todos y");
    perto(todos.height(), 28., 2., "Configurar todos altura");
    perto(r("Agentes").min.x, 360., 2., "rótulo Agentes x");
    for (nome, topo) in [("Configurar Claude", 181.2), ("Configurar Codex", 228.8)] {
        let b = r(nome);
        perto(b.max.x, 1080., 2., nome);
        perto(b.min.y, topo, 2., nome);
        perto(b.height(), 24., 2., nome);
    }
    perto(r("Claude").min.x, 528., 2., "nome Claude x");
    let mais = r("Adicionar mais Agentes");
    perto(mais.min.x, 496., 2., "Adicionar mais x");
    perto(mais.min.y, 311.5, 2., "Adicionar mais y");
    perto(mais.width(), 584., 2., "Adicionar mais largura");
    perto(mais.height(), 40., 2., "Adicionar mais altura");
    let iniciar = r("Iniciar");
    perto(iniciar.max.x, 1080., 2., "Iniciar direita");
    perto(iniciar.min.y, 392.5, 2., "Iniciar y");
    perto(iniciar.height(), 32., 2., "Iniciar altura");
    // A largura de "Iniciar" depende do texto; o espaço de 12 px até ele é fixo.
    perto(
        r("Iniciar sem Agente").max.x,
        iniciar.min.x - 12.,
        2.,
        "Iniciar sem Agente direita",
    );
    perto(
        r("Iniciar sem Agente").min.y,
        396.5,
        2.,
        "Iniciar sem Agente y",
    );
}

#[test]
fn configurar_claude_abre_o_cartao_no_passo_2_e_cancelar_volta() {
    let pasta = tempfile::tempdir().unwrap();
    let mut h = harness(app(Some(pasta.path())));
    h.run();
    h.get_by_label("Configurar Claude").click();
    h.run();
    for nome in [
        "Cancelar configuração: Claude",
        "Passo 2 de 2",
        "Entrar em claude.com",
        "Abrir claude.com",
        "Outras formas de entrar",
        "Configurar Codex",
        "Configurar Antigravity",
    ] {
        assert!(h.query_by_label(nome).is_some(), "falta {nome:?}");
    }
    assert!(h.query_by_label("Configurar Claude").is_none());
    assert_eq!(h.query_all_by_label("Não configurado").count(), 2);

    let r = |nome: &str| h.get_by_label(nome).rect();
    let cancelar = r("Cancelar configuração: Claude");
    perto(cancelar.max.x, 1080., 2., "Cancelar direita");
    perto(cancelar.min.y, 181.2, 2., "Cancelar y");
    perto(cancelar.height(), 24., 2., "Cancelar altura");
    perto(r("Passo 2 de 2").min.x, 528., 2., "Passo x");
    perto(r("Passo 2 de 2").center().y, 202.75, 2., "Passo centro y");
    perto(
        r("Entrar em claude.com").min.x,
        560.,
        2.,
        "título do passo x",
    );
    perto(
        r("Entrar em claude.com").min.y,
        252.5,
        2.,
        "título do passo y",
    );
    let abrir = r("Abrir claude.com");
    perto(abrir.min.x, 560., 2., "Abrir x");
    // As ações ficam 8 px abaixo do parágrafo: em pt-BR ele cabe numa linha (a régua, em
    // inglês, quebra em duas e põe o botão em y=322,5).
    let texto = r("Isto abre claude.com numa nova aba. Entre com sua conta e volte aqui.");
    perto(texto.height(), 20., 0.5, "parágrafo de uma linha");
    perto(abrir.min.y, texto.max.y + 8., 1., "Abrir y");
    perto(
        r("Outras formas de entrar").min.x,
        abrir.max.x + 12.,
        2.,
        "Outras x",
    );
    perto(r("Configurar Codex").min.y, 350.8, 2., "Codex desce 122 px");
    perto(
        r("Adicionar mais Agentes").min.y,
        433.5,
        2.,
        "Adicionar mais desce",
    );

    h.get_by_label("Cancelar configuração: Claude").click();
    h.run();
    assert!(h.query_by_label("Configurar Claude").is_some());
    assert!(h.query_by_label("Passo 2 de 2").is_none());
    assert_eq!(h.query_all_by_label("Não configurado").count(), 3);
}

#[test]
fn configurar_todos_poe_os_agentes_em_fila_e_se_desabilita() {
    let pasta = tempfile::tempdir().unwrap();
    let mut h = harness(app(Some(pasta.path())));
    h.run();
    h.get_by_label("Configurar todos").click();
    h.run();
    assert!(h.query_by_label("Cancelar configuração: Claude").is_some());
    assert_eq!(h.query_all_by_label("Instalado · a seguir").count(), 2);
    assert!(h.query_by_label("Configurar Codex").is_none());
    assert!(h.query_by_label("Configurar Antigravity").is_none());
    assert!(
        h.get_by_label("Configurar todos")
            .accesskit_node()
            .is_disabled()
    );

    // Cancelar com a fila ativa passa ao próximo Agente (casca.18).
    h.get_by_label("Cancelar configuração: Claude").click();
    h.run();
    assert!(h.query_by_label("Cancelar configuração: Codex").is_some());
    assert_eq!(h.query_all_by_label("Instalado · a seguir").count(), 1);
    h.get_by_label("Cancelar configuração: Codex").click();
    h.run();
    h.get_by_label("Cancelar configuração: Antigravity").click();
    h.run();
    assert_eq!(h.query_all_by_label("Não configurado").count(), 3);
    assert!(
        !h.get_by_label("Configurar todos")
            .accesskit_node()
            .is_disabled()
    );
}

#[test]
fn papeis_de_acessibilidade_e_caixas_de_linha_seguem_a_regua() {
    use egui::accesskit::Role;
    let pasta = tempfile::tempdir().unwrap();
    let mut h = harness(app(Some(pasta.path())));
    h.run();
    assert_eq!(
        h.get_by_label("Agentes").accesskit_node().role(),
        Role::Heading
    );
    let agentes = h.get_by_label("Agentes").rect();
    perto(agentes.min.y, 169., 1., "Agentes y");
    perto(agentes.height(), 40., 1., "Agentes altura");
    assert_eq!(
        h.get_by_label("Boas-vindas").accesskit_node().role(),
        Role::Main
    );
    for nome in ["Claude", "Codex", "Antigravity"] {
        perto(h.get_by_label(nome).rect().height(), 20., 0.5, nome);
    }
    perto(
        h.get_by_label("Projetos · depois do primeiro Agente pronto")
            .rect()
            .height(),
        20.,
        0.5,
        "faixa Projetos",
    );
}
