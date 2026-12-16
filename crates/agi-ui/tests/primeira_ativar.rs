//! "Ativar" dos outros Agentes na primeira tela (paridade casca.32–36).
//!
//! Com o executável instalado, o Agente vira cartão com o status consultado e "Entrar"; sem ele,
//! o botão vira "Configurar". A escolha persiste em `agentes.json`.

use std::os::unix::fs::PermissionsExt as _;
use std::path::Path;

use agi_ui::atalhos::MapaAtalhos;
use agi_ui::tela::AppUi;
use agi_ui::transporte::TransporteMemoria;
use eframe::egui;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable as _;

/// Pasta `bin` com só o `pi` instalado entre os outros Agentes.
fn executaveis(config: &Path) -> std::io::Result<()> {
    let bin = config.join("bin");
    std::fs::create_dir_all(&bin)?;
    let pi = bin.join("pi");
    std::fs::write(&pi, "#!/bin/sh\nexit 1\n")?;
    std::fs::set_permissions(&pi, std::fs::Permissions::from_mode(0o755))
}

fn harness(config: &Path) -> Harness<'static, AppUi<TransporteMemoria>> {
    let app = AppUi::new(
        TransporteMemoria::new(true),
        MapaAtalhos::default(),
        Some(config.join("atalhos.json")),
    )
    .com_executaveis_de_agentes(config.join("bin"));
    Harness::builder()
        .with_max_steps(8)
        .with_size(egui::vec2(1440., 900.))
        .with_pixels_per_point(1.)
        .build_state(|ctx, app| app.desenhar(ctx), app)
}

#[test]
fn ativar_instalado_vira_cartao_e_ausente_vira_configurar() {
    let pasta = tempfile::tempdir().unwrap();
    executaveis(pasta.path()).unwrap();
    let mut h = harness(pasta.path());
    h.run();
    h.get_by_label("Adicionar mais Agentes").click();
    h.run();
    h.get_by_label("Ativar: Pi").click();
    h.run();
    assert!(h.query_by_label("Ativar: Pi").is_none());
    assert!(h.query_by_label("Não autenticado · pi").is_some());
    assert!(h.query_by_label("Entrar: Pi").is_some());
    h.get_by_label("Ativar: Kiro").click();
    h.run();
    assert!(h.query_by_label("Ativar: Kiro").is_none());
    assert!(h.query_by_label("Configurar: Kiro").is_some());
    // A grade continua expandida e reflui sem o Pi.
    assert!(h.query_by_label("Ativar: fx").is_some());
    // O Grok Build entra pela conta, sem executável: vira cartão.
    h.get_by_label("Ativar: Grok Build").click();
    h.run();
    assert!(h.query_by_label("Entrar: Grok Build").is_some());
    assert!(h.query_by_label("Não autenticado").is_some());
    assert!(h.query_by_label("Não verificado").is_none());
}

#[test]
fn ativados_persistem_em_nova_abertura() {
    let pasta = tempfile::tempdir().unwrap();
    executaveis(pasta.path()).unwrap();
    {
        let mut h = harness(pasta.path());
        h.run();
        h.get_by_label("Adicionar mais Agentes").click();
        h.run();
        h.get_by_label("Ativar: Pi").click();
        h.run();
        h.get_by_label("Ativar: Kiro").click();
        h.run();
    }
    assert!(pasta.path().join("agentes.json").exists());
    let mut h = harness(pasta.path());
    h.run();
    // O cartão aparece com a lista recolhida; o "Configurar" do Kiro, ao expandir.
    assert!(h.query_by_label("Entrar: Pi").is_some());
    assert!(h.query_by_label("Configurar: Kiro").is_none());
    h.get_by_label("Adicionar mais Agentes").click();
    h.run();
    assert!(h.query_by_label("Configurar: Kiro").is_some());
    assert!(h.query_by_label("Ativar: fx").is_some());
}

#[test]
fn entrar_abre_configuracoes_de_provedores() {
    let pasta = tempfile::tempdir().unwrap();
    executaveis(pasta.path()).unwrap();
    let mut h = harness(pasta.path());
    h.run();
    h.get_by_label("Adicionar mais Agentes").click();
    h.run();
    h.get_by_label("Ativar: Pi").click();
    h.run();
    h.get_by_label("Entrar: Pi").click();
    h.run();
    assert!(
        h.query_by_label("Entrar: Pi").is_none(),
        "a primeira tela não saiu"
    );
    assert!(h.query_by_label("Caminho do executável").is_some());
}

#[test]
fn ativar_pelo_teclado_com_enter_e_espaco() {
    let pasta = tempfile::tempdir().unwrap();
    executaveis(pasta.path()).unwrap();
    let mut h = harness(pasta.path());
    h.run();
    h.get_by_label("Adicionar mais Agentes").click();
    h.run();
    // Com o foco no botão, Enter ativa como o clique (casca.35).
    h.get_by_label("Ativar: Grok Build").focus();
    h.run();
    assert!(h.get_by_label("Ativar: Grok Build").is_focused());
    h.key_press(egui::Key::Enter);
    h.run();
    assert!(h.query_by_label("Ativar: Grok Build").is_none());
    assert!(h.query_by_label("Não autenticado").is_some());
    // Espaço ativa o botão focado; o Kiro, sem executável, vira "Configurar".
    h.get_by_label("Ativar: Kiro").focus();
    h.run();
    h.key_press(egui::Key::Space);
    h.run();
    assert!(h.query_by_label("Ativar: Kiro").is_none());
    assert!(h.query_by_label("Configurar: Kiro").is_some());
}

#[test]
fn tab_segue_do_botao_clicado_e_do_anterior_quando_o_agente_sai_da_grade() {
    let pasta = tempfile::tempdir().unwrap();
    executaveis(pasta.path()).unwrap();
    let mut h = harness(pasta.path());
    h.run();
    // O clique dá o foco a "Adicionar mais Agentes"; o Tab segue para o primeiro da grade.
    h.get_by_label("Adicionar mais Agentes").click();
    h.run();
    h.key_press(egui::Key::Tab);
    h.run();
    assert!(h.get_by_label("Ativar: fx").is_focused());
    // Grok Build sai da grade (vira cartão): o foco fica no anterior, sem anel, e o Tab
    // seguinte cai no próximo da grade (Kiro), como na régua.
    h.get_by_label("Ativar: Grok Build").focus();
    h.run();
    h.key_press(egui::Key::Enter);
    h.run();
    assert!(h.query_by_label("Ativar: Grok Build").is_none());
    h.key_press(egui::Key::Tab);
    h.run();
    assert!(h.get_by_label("Ativar: Kiro").is_focused());
}
