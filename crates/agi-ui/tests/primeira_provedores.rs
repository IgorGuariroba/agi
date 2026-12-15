//! Configurações > Provedores como página real (paridade casca.32–34), com executáveis falsos.
//!
//! A lista traz Claude e Codex sempre, mais os Agentes ativados na primeira tela. O painel do
//! selecionado mostra o status consultado no executável, o nome e o caminho (persistidos em
//! `agentes.json`).

use std::os::unix::fs::PermissionsExt as _;
use std::path::Path;
use std::time::{Duration, Instant};

use agi_ui::atalhos::MapaAtalhos;
use agi_ui::tela::AppUi;
use agi_ui::transporte::TransporteMemoria;
use eframe::egui;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable as _;

fn escrever(pasta: &Path, nome: &str, script: &str) -> std::io::Result<()> {
    let caminho = pasta.join(nome);
    std::fs::write(&caminho, script)?;
    std::fs::set_permissions(&caminho, std::fs::Permissions::from_mode(0o755))
}

/// `claude` entra na conta quando `logado` existe; `codex` nunca entra; `pi` está instalado sem
/// como consultar a conta. `kiro-cli` não existe.
fn executaveis(pasta: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(pasta)?;
    escrever(
        pasta,
        "claude",
        "#!/bin/sh\nd=$(dirname \"$0\")\n\
         [ \"$1\" = --version ] && { echo '2.1.347 (Claude Code)'; exit 0; }\n\
         [ \"$2\" = status ] && { [ -e \"$d/logado\" ]; exit $?; }\nexit 1\n",
    )?;
    escrever(
        pasta,
        "codex",
        "#!/bin/sh\n[ \"$1\" = --version ] && { echo 'codex-cli 0.177.4'; exit 0; }\n\
         [ \"$2\" = status ] && exit 1\nexit 1\n",
    )?;
    escrever(pasta, "pi", "#!/bin/sh\nexit 1\n")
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

/// Roda quadros até rótulo aparecer: o status é consultado numa thread.
fn esperar(h: &mut Harness<'static, AppUi<TransporteMemoria>>, rotulo: &str) {
    let limite = Instant::now() + Duration::from_secs(5);
    loop {
        h.run();
        if h.query_by_label(rotulo).is_some() {
            return;
        }
        assert!(Instant::now() < limite, "não apareceu: {rotulo}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Ativa Pi e Kiro na primeira tela e abre "Entrar: Pi" (página Provedores com Pi).
fn abrir_provedores_pelo_pi(h: &mut Harness<'static, AppUi<TransporteMemoria>>) {
    h.run();
    h.get_by_label("Adicionar mais Agentes").click();
    h.run();
    h.get_by_label("Ativar: Pi").click();
    h.run();
    h.get_by_label("Ativar: Kiro").click();
    h.run();
    h.get_by_label("Entrar: Pi").click();
    h.run();
}

#[test]
fn lista_traz_claude_codex_e_ativados_com_status_consultado() {
    let pasta = tempfile::tempdir().unwrap();
    executaveis(&pasta.path().join("bin")).unwrap();
    let mut h = harness(pasta.path());
    abrir_provedores_pelo_pi(&mut h);
    // Claude: executável presente e sem login. O detalhe mostra o status do selecionado.
    h.get_by_label("Claude").click();
    esperar(&mut h, "Não autenticado · Claude Code não está conectado.");
    assert!(h.query_by_label("Codex").is_some());
    assert!(h.query_by_label("Pi").is_some());
    assert!(h.query_by_label("Kiro").is_some());
    // Kiro não está instalado: "Não encontrado" com o texto da régua.
    h.get_by_label("Kiro").click();
    h.run();
    assert!(
        h.query_by_label(
            "Não encontrado · Kiro CLI (`kiro-cli`) não está instalado ou não está no PATH."
        )
        .is_some()
    );
    assert_eq!(
        h.get_by_label("Caminho do executável").value().as_deref(),
        Some("kiro-cli")
    );
}

#[test]
fn claude_logado_fica_pronto() {
    let pasta = tempfile::tempdir().unwrap();
    executaveis(&pasta.path().join("bin")).unwrap();
    std::fs::write(pasta.path().join("bin").join("logado"), "").unwrap();
    let mut h = harness(pasta.path());
    abrir_provedores_pelo_pi(&mut h);
    h.get_by_label("Claude").click();
    esperar(&mut h, "Pronto");
}

#[test]
fn entrar_abre_a_pagina_com_o_agente_selecionado() {
    let pasta = tempfile::tempdir().unwrap();
    executaveis(&pasta.path().join("bin")).unwrap();
    let mut h = harness(pasta.path());
    abrir_provedores_pelo_pi(&mut h);
    // O Pi está instalado sem comando de status: sem login, o painel mostra "Não autenticado · pi".
    esperar(&mut h, "Não autenticado · pi");
    assert_eq!(
        h.get_by_label("Caminho do executável").value().as_deref(),
        Some("pi")
    );
    assert_eq!(
        h.get_by_label("Nome de exibição").value().as_deref(),
        Some("Pi")
    );
    assert!(h.query_by_label("+ Adicionar Provedor").is_some());
}

#[test]
fn cartao_da_primeira_tela_mostra_nao_autenticado_com_o_executavel() {
    let pasta = tempfile::tempdir().unwrap();
    executaveis(&pasta.path().join("bin")).unwrap();
    let mut h = harness(pasta.path());
    h.run();
    h.get_by_label("Adicionar mais Agentes").click();
    h.run();
    h.get_by_label("Ativar: Pi").click();
    h.run();
    assert!(h.query_by_label("Entrar: Pi").is_some());
    assert!(h.query_by_label("Não autenticado · pi").is_some());
    assert!(h.query_by_label("Não verificado").is_none());
}

#[test]
fn nome_e_caminho_persistem_em_agentes_json() {
    let pasta = tempfile::tempdir().unwrap();
    executaveis(&pasta.path().join("bin")).unwrap();
    {
        let mut h = harness(pasta.path());
        abrir_provedores_pelo_pi(&mut h);
        h.get_by_label("Nome de exibição").click();
        h.get_by_label("Nome de exibição").type_text(" local");
        h.run();
        h.get_by_label("Caminho do executável").click();
        h.get_by_label("Caminho do executável").type_text("-x");
        h.run();
    }
    let dados = std::fs::read_to_string(pasta.path().join("agentes.json")).unwrap();
    assert!(dados.contains("Pi local"), "{dados}");
    assert!(dados.contains("pi-x"), "{dados}");
    let mut h = harness(pasta.path());
    h.run();
    h.get_by_label("Adicionar mais Agentes").click();
    h.run();
    h.get_by_label("Configurar: Kiro").click();
    h.run();
    assert!(h.query_by_label("Pi local").is_some());
    h.get_by_label("Pi local").click();
    h.run();
    assert_eq!(
        h.get_by_label("Caminho do executável").value().as_deref(),
        Some("pi-x")
    );
}

/// `ativo` da instância `id` em `agentes.json` (ausente conta como desligada).
fn ativo_gravado(pasta: &Path, id: &str) -> bool {
    let texto = std::fs::read_to_string(pasta.join("agentes.json")).unwrap_or_default();
    let dados: serde_json::Value = serde_json::from_str(&texto).unwrap_or_default();
    dados["instancias"][id]["ativo"].as_bool().unwrap_or(false)
}

#[test]
fn interruptor_da_instancia_grava_ativo_e_desligada_some_da_primeira_tela() {
    let pasta = tempfile::tempdir().unwrap();
    executaveis(&pasta.path().join("bin")).unwrap();
    std::fs::write(
        pasta.path().join("agentes.json"),
        r#"{"instancias":{"grok_extra":{"driver":"cursor","nome_exibicao":"Grok extra","ativo":true}}}"#,
    )
    .unwrap();
    {
        let mut h = harness(pasta.path());
        h.run();
        assert!(
            h.query_by_label("Entrar: Grok extra").is_some(),
            "cartão ligado"
        );
        h.get_by_label("Entrar: Grok extra").click();
        h.run();
        // Desliga pelo interruptor "Ativar": grava `ativo: false` e a linha continua na lista.
        h.get_by_label("Ativar Grok extra").click();
        h.run();
        assert!(
            !ativo_gravado(pasta.path(), "grok_extra"),
            "desligada no arquivo"
        );
        assert!(
            h.query_by_label("Ativar Grok extra").is_some(),
            "linha segue na lista"
        );
        // E religa: o arquivo volta a `ativo: true`.
        h.get_by_label("Ativar Grok extra").click();
        h.run();
        assert!(
            ativo_gravado(pasta.path(), "grok_extra"),
            "religada no arquivo"
        );
        h.get_by_label("Ativar Grok extra").click();
        h.run();
    }
    // Numa nova abertura, a instância desligada não aparece na primeira tela.
    let mut h = harness(pasta.path());
    h.run();
    assert!(!ativo_gravado(pasta.path(), "grok_extra"));
    assert!(
        h.query_by_label("Entrar: Grok extra").is_none(),
        "some da primeira tela"
    );
    assert!(
        h.query_by_label("Grok extra").is_none(),
        "nem como linha da lista"
    );
}
