//! Codex com "Chave de API" na primeira tela (paridade casca.20 e casca.19), com executáveis falsos.
//!
//! O campo da chave é de senha e não confirma nada nesta bancada: "Concluir" só envia a chave
//! depois que o campo tem texto, e os testes não o apertam.

use std::os::unix::fs::PermissionsExt as _;
use std::path::Path;
use std::time::{Duration, Instant};

use agi_ui::atalhos::MapaAtalhos;
use agi_ui::tela::AppUi;
use agi_ui::transporte::TransporteMemoria;
use eframe::egui;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable as _;

fn executaveis_falsos(pasta: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(pasta)?;
    let caminho = pasta.join("codex");
    // `--version` responde como o real; o login imprime um link e espera, sem rede.
    std::fs::write(
        &caminho,
        "#!/bin/sh\n[ \"$1\" = --version ] && { echo 'codex-cli 0.177.4'; exit 0; }\n\
         [ \"$2\" = status ] && exit 1\n\
         echo 'https://auth.openai.com/oauth/authorize?teste'\nsleep 0.5\nexit 0\n",
    )?;
    std::fs::set_permissions(&caminho, std::fs::Permissions::from_mode(0o755))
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

/// Roda quadros até `rotulo` aparecer: a versão do Agente chega numa thread.
fn esperar(h: &mut Harness<'static, AppUi<TransporteMemoria>>, rotulo: &str) {
    let limite = Instant::now() + Duration::from_secs(5);
    while h.query_by_label(rotulo).is_none() {
        assert!(Instant::now() < limite, "não apareceu {rotulo:?}");
        std::thread::sleep(Duration::from_millis(50));
        h.run();
    }
}

/// Abre o passo 2 do Codex e expande "Outras formas de entrar".
fn codex_com_outras_formas(h: &mut Harness<'static, AppUi<TransporteMemoria>>) {
    h.run();
    h.get_by_label("Configurar Codex").click();
    h.run();
    esperar(h, "Instalado · 0.177.4");
    h.get_by_label("Outras formas de entrar").click();
    h.run();
}

#[test]
fn codex_oferece_chave_de_api_e_terminal_em_outras_formas() {
    let pasta = tempfile::tempdir().unwrap();
    executaveis_falsos(&pasta.path().join("bin")).unwrap();
    let mut h = harness(pasta.path());
    codex_com_outras_formas(&mut h);
    // Ordem da régua: "API key" antes de "Use a terminal".
    assert!(
        h.query_by_label("Chave de API").is_some(),
        "falta 'Chave de API'"
    );
    assert!(h.query_by_label("Usar um terminal").is_some());
    assert!(h.query_by_label("Outras formas de entrar").is_none());
}

#[test]
fn chave_de_api_mostra_campo_de_senha_e_concluir() {
    let pasta = tempfile::tempdir().unwrap();
    executaveis_falsos(&pasta.path().join("bin")).unwrap();
    let mut h = harness(pasta.path());
    codex_com_outras_formas(&mut h);
    h.get_by_label("Chave de API").click();
    h.run();
    assert!(h.query_by_label("Entrar no Codex").is_some());
    assert!(
        h.query_by_label("Campo: Chave de API da OpenAI").is_some(),
        "falta o campo da chave"
    );
    assert!(h.query_by_label("Concluir").is_some(), "falta 'Concluir'");
    // Sem o link do navegador: o passo é a chave, não "Abrir auth.openai.com".
    assert!(h.query_by_label("Abrir auth.openai.com").is_none());
    assert!(h.query_by_label("Outras formas de entrar").is_some());
    // Com o campo, "Outras formas de entrar" abre "ChatGPT account" e "Usar um terminal".
    h.get_by_label("Outras formas de entrar").click();
    h.run();
    assert!(h.query_by_label("ChatGPT account").is_some());
    assert!(h.query_by_label("Usar um terminal").is_some());
}

#[test]
fn chatgpt_account_volta_ao_passo_de_entrada() {
    let pasta = tempfile::tempdir().unwrap();
    executaveis_falsos(&pasta.path().join("bin")).unwrap();
    let mut h = harness(pasta.path());
    codex_com_outras_formas(&mut h);
    h.get_by_label("Chave de API").click();
    h.run();
    h.get_by_label("Outras formas de entrar").click();
    h.run();
    h.get_by_label("ChatGPT account").click();
    h.run();
    assert!(h.query_by_label("Entrar em auth.openai.com").is_some());
    assert!(h.query_by_label("Abrir auth.openai.com").is_some());
    assert!(h.query_by_label("Campo: Chave de API da OpenAI").is_none());
}
