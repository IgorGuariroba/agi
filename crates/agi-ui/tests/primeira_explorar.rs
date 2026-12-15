//! Diálogo "Adicionar Provedor" aberto por "Explorar" (paridade casca.37–39), com o Registro
//! ACP trocado por JSON fixo: nada depende da rede nem do que está instalado na máquina.

use std::path::Path;
use std::time::Duration;

use agi_ui::atalhos::MapaAtalhos;
use agi_ui::tela::AppUi;
use agi_ui::transporte::TransporteMemoria;
use eframe::egui;
use eframe::egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable as _};

/// Registro falso: três compatíveis (Kilo entre eles) e um já nativo (`codex-acp`), que some.
const REGISTRO: &str = r#"{
  "version": "1.0.0",
  "agents": [
    {"id": "codex-acp", "name": "Codex ACP", "description": "Nativo", "repository": "https://example.com/codex"},
    {"id": "kilo", "name": "Kilo", "description": "Agente de código aberto", "repository": "https://example.com/kilo", "website": "https://kilo.example.com"},
    {"id": "amp-acp", "name": "Amp", "description": "Assistente de terminal", "repository": "https://example.com/amp"},
    {"id": "auggie", "name": "Auggie CLI", "description": "Ferramenta de linha de comando", "repository": "https://example.com/auggie"}
  ]
}"#;

fn app(config: &Path) -> AppUi<TransporteMemoria> {
    AppUi::new(
        TransporteMemoria::new(true),
        MapaAtalhos::default(),
        Some(config.join("atalhos.json")),
    )
    .com_executaveis_de_agentes(config.join("sem-agentes"))
    .com_registro_acp_fixo(REGISTRO)
}

fn harness(app: AppUi<TransporteMemoria>) -> Harness<'static, AppUi<TransporteMemoria>> {
    Harness::builder()
        .with_max_steps(8)
        .with_size(egui::vec2(1440., 900.))
        .with_pixels_per_point(1.)
        .build_state(|ctx, app| app.desenhar(ctx), app)
}

/// Espera a thread do Registro terminar e mostra o resultado no quadro.
fn esperar_registro(h: &mut Harness<'static, AppUi<TransporteMemoria>>) -> bool {
    for _ in 0..500 {
        h.run();
        if h.query_by_label("Adicionar Kilo").is_some() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    false
}

fn abrir(h: &mut Harness<'static, AppUi<TransporteMemoria>>) {
    // "Explorar" fica na grade de "Adicionar mais Agentes", expandida só sob demanda.
    if h.query_by_label("Explorar").is_none() {
        h.get_by_label("Adicionar mais Agentes").click();
        h.run();
    }
    h.get_by_label("Explorar").click();
    h.run();
    assert!(esperar_registro(h), "o Registro não chegou à lista");
}

fn clicar_fundo(h: &mut Harness<'static, AppUi<TransporteMemoria>>) {
    let pos = egui::pos2(100., 450.);
    h.event(egui::Event::PointerMoved(pos));
    h.event(egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed: true,
        modifiers: egui::Modifiers::NONE,
    });
    h.event(egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed: false,
        modifiers: egui::Modifiers::NONE,
    });
    h.run();
}

#[test]
fn explorar_abre_e_os_quatro_modos_fecham_e_devolvem_o_foco() {
    let pasta = tempfile::tempdir().unwrap();
    let mut h = harness(app(pasta.path()));
    h.run();

    for modo in 0..4 {
        abrir(&mut h);
        assert!(
            h.query_by_role_and_label(Role::Heading, "Adicionar Provedor")
                .is_some(),
            "modo {modo}: abriu"
        );
        match modo {
            0 => h.key_press(egui::Key::Escape),
            1 => clicar_fundo(&mut h),
            2 => h.get_by_label("Fechar").click(),
            _ => h.get_by_label("Cancelar").click(),
        }
        h.run();
        assert!(
            h.query_by_label("Adicionar Provedor").is_none(),
            "modo {modo}: fechou"
        );
        assert!(
            h.query_by_label("Configure os Agentes. Instale, entre, cole código.")
                .is_some()
        );
        assert!(
            h.get_by_label("Explorar").accesskit_node().is_focused(),
            "modo {modo}: foco volta a Explorar"
        );
    }
}

#[test]
fn reabrir_recomeca_no_passo_1_com_codex_marcado() {
    let pasta = tempfile::tempdir().unwrap();
    let mut h = harness(app(pasta.path()));
    h.run();
    abrir(&mut h);
    h.get_by_role_and_label(Role::Button, "Grok Build").click();
    h.run();
    h.get_by_label("Próximo").click();
    h.run();
    assert!(h.query_by_label("Rótulo").is_some());
    h.key_press(egui::Key::Escape);
    h.run();

    abrir(&mut h);
    assert!(h.query_by_label("Rótulo").is_none(), "volta ao passo 1");
    assert!(
        h.query_by_label("Entrar no Codex").is_some(),
        "Codex marcado"
    );
}

#[test]
fn contagem_e_busca_seguem_o_registro_falso() {
    let pasta = tempfile::tempdir().unwrap();
    let mut h = harness(app(pasta.path()));
    h.run();
    abrir(&mut h);
    // Sem busca digitada, a contagem fica oculta (casca.39).
    assert!(
        h.query_by_label("3 agentes compatíveis encontrados.")
            .is_none()
    );
    assert!(h.query_by_label("Adicionar Amp").is_some());
    assert!(
        h.query_by_label("Adicionar Codex ACP").is_none(),
        "nativo fica de fora"
    );

    h.get_by_label("Buscar agentes…").click();
    h.run();
    h.get_by_label("Buscar agentes…").type_text("KILO");
    h.run();
    assert!(
        h.query_by_label("1 agente compatível encontrado.")
            .is_some()
    );
    assert!(h.query_by_label("Adicionar Kilo").is_some());
    assert!(h.query_by_label("Adicionar Amp").is_none());

    h.get_by_label("Buscar agentes…").click();
    h.run();
    h.get_by_label("Buscar agentes…").type_text("zzzqq");
    h.run();
    assert!(
        h.query_by_label("0 agentes compatíveis encontrados.")
            .is_some()
    );
    assert!(
        h.query_by_label("Nenhum agente compatível encontrado")
            .is_some()
    );
    assert!(h.query_by_label("Tente uma busca mais ampla.").is_some());
}

#[test]
fn rodape_muda_com_a_selecao_e_proximo_abre_identidade() {
    let pasta = tempfile::tempdir().unwrap();
    let mut h = harness(app(pasta.path()));
    h.run();
    abrir(&mut h);
    assert!(h.query_by_label("Configurar manualmente").is_some());
    assert!(h.query_by_label("Próximo").is_none());

    h.get_by_role_and_label(Role::Button, "Grok Build").click();
    h.run();
    assert!(h.query_by_label("Entrar no Codex").is_none());
    assert!(h.query_by_label("Configurar manualmente").is_none());
    assert!(h.query_by_label("Próximo").is_some());

    h.get_by_label("Próximo").click();
    h.run();
    for nome in [
        "Identidade, passo 2",
        "Rótulo",
        "ID da instância",
        "Cor de destaque",
        "Voltar",
        "Próximo",
    ] {
        assert!(h.query_by_label(nome).is_some(), "falta {nome:?}");
    }
    assert!(h.query_by_label("Entrar no Codex").is_none());
}

#[test]
fn inserir_manualmente_troca_a_lista_pelo_formulario() {
    let pasta = tempfile::tempdir().unwrap();
    let mut h = harness(app(pasta.path()));
    h.run();
    abrir(&mut h);
    h.get_by_label("Inserir manualmente").click();
    h.run();
    h.run();
    assert!(
        h.query_by_label("ID do agente no Registro").is_some(),
        "mostra o formulário"
    );
    assert!(h.query_by_label("Adicionar Kilo").is_none());
    assert!(h.query_by_label("ID do agente no Registro").is_some());
}
