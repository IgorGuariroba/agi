//! Diálogo "Adicionar Provedor" aberto por "Explorar" (paridade casca.37–39), com o Registro
//! ACP trocado por JSON fixo: nada depende da rede nem do que está instalado na máquina.

use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use agi_ui::atalhos::MapaAtalhos;
use agi_ui::tela::{AppUi, InstaladorFalso};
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
    {"id": "amp-acp", "name": "Amp", "description": "Assistente de terminal", "repository": "https://example.com/amp", "icon": "https://cdn.example.com/amp-acp.svg"},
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
    assert!(h.query_by_label("Configurar manual").is_some());
    assert!(h.query_by_label("Próximo").is_none());

    h.get_by_role_and_label(Role::Button, "Grok Build").click();
    h.run();
    assert!(h.query_by_label("Entrar no Codex").is_none());
    assert!(h.query_by_label("Configurar manual").is_none());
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

/// Registro com distribuições: npx (Nova), binary (Stakpak) e uvx (Uvx Agente), para o fluxo
/// "Adicionar" (casca.50–51). A instalação é falsa: nada é baixado nem executado.
const REGISTRO_INSTALAVEL: &str = r#"{
  "version": "1.0.0",
  "agents": [
    {"id": "nova", "name": "Nova", "version": "1.1.71", "description": "Agente npx",
     "repository": "https://example.com/nova", "website": "https://nova.example.com",
     "distribution": {"npx": {"package": "@compass-ai/nova@1.1.71"}}},
    {"id": "stakpak", "name": "Stakpak", "version": "0.3.88", "description": "Agente binário",
     "repository": "https://example.com/stakpak",
     "distribution": {"binary": {
        "linux-x86_64": {"archive": "https://example.invalid/stakpak.tar.gz", "cmd": "./stakpak"},
        "linux-aarch64": {"archive": "https://example.invalid/stakpak-arm.tar.gz", "cmd": "./stakpak"}}}},
    {"id": "uvxagente", "name": "Uvx Agente", "version": "2.0.0", "description": "Agente uvx",
     "distribution": {"uvx": {"package": "uvx-agent-pkg"}}}
  ]
}"#;

fn app_instalavel(config: &Path, falso: InstaladorFalso) -> AppUi<TransporteMemoria> {
    AppUi::new(
        TransporteMemoria::new(true),
        MapaAtalhos::default(),
        Some(config.join("atalhos.json")),
    )
    .com_executaveis_de_agentes(config.join("sem-agentes"))
    .com_registro_acp_fixo(REGISTRO_INSTALAVEL)
    .com_instalador_falso(falso)
}

/// Abre o diálogo e espera o Registro instalável.
fn abrir_instalavel(h: &mut Harness<'static, AppUi<TransporteMemoria>>) {
    if h.query_by_label("Explorar").is_none() {
        h.get_by_label("Adicionar mais Agentes").click();
        h.run();
    }
    h.get_by_label("Explorar").click();
    h.run();
    assert!(
        esperar(h, "Adicionar Nova"),
        "o Registro não chegou à lista"
    );
}

/// Quadros até `rotulo` aparecer (no máximo ~5 s); a thread da instalação escreve no meio.
fn esperar(h: &mut Harness<'static, AppUi<TransporteMemoria>>, rotulo: &str) -> bool {
    for _ in 0..500 {
        h.run();
        if h.query_by_label(rotulo).is_some() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    false
}

/// Rola o corpo do diálogo até o fim, onde ficam os botões do formulário "Comando ACP local".
fn rolar_ate_o_fim(h: &mut Harness<'static, AppUi<TransporteMemoria>>) {
    let pos = egui::pos2(720., 480.);
    h.event(egui::Event::PointerMoved(pos));
    h.event(egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: egui::vec2(0., -5000.),
        modifiers: egui::Modifiers::NONE,
    });
    h.run();
    h.run();
}

/// Troca o texto do campo `rotulo` (selecionar tudo e digitar).
fn preencher(h: &mut Harness<'static, AppUi<TransporteMemoria>>, rotulo: &str, valor: &str) {
    preencher_nome(h, &format!("Campo: {rotulo}"), valor);
}

/// Troca o texto do campo de nome acessível `nome`.
fn preencher_nome(h: &mut Harness<'static, AppUi<TransporteMemoria>>, nome: &str, valor: &str) {
    h.get_by_role_and_label(Role::TextInput, nome).click();
    h.run();
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.run();
    h.get_by_role_and_label(Role::TextInput, nome)
        .type_text(valor);
    h.run();
}

/// `agentes.json` gravado na pasta de configuração do teste.
fn agentes_json(config: &Path) -> serde_json::Value {
    let texto = std::fs::read_to_string(config.join("agentes.json")).unwrap_or_default();
    // Sem arquivo, vira `Null`: a asserção que vem depois falha com a chave procurada.
    serde_json::from_str(&texto).unwrap_or_default()
}

/// Espera o toast de instância e confere o texto dele.
fn toast_de_instancia(h: &mut Harness<'static, AppUi<TransporteMemoria>>, texto: &str) {
    assert!(
        esperar(h, "Instância de Provedor adicionada"),
        "sem toast de instância"
    );
    assert!(h.query_by_label(texto).is_some(), "toast sem {texto:?}");
}

#[test]
fn grok_build_sem_configuracao_grava_a_instancia_e_mostra_o_cartao() {
    let pasta = tempfile::tempdir().unwrap();
    let mut h = harness(app_instalavel(pasta.path(), InstaladorFalso::default()));
    h.run();
    abrir_instalavel(&mut h);
    h.get_by_role_and_label(Role::Button, "Grok Build").click();
    h.run();
    h.get_by_label("Próximo").click();
    h.run();
    preencher(&mut h, "Rótulo", "Grok extra");
    preencher(&mut h, "ID da instância", "grok_extra");
    h.get_by_label("Próximo").click();
    h.run();
    let mensagem = h.get_by_label(
        "Este driver não tem configuração obrigatória. Você pode adicionar a instância agora.",
    );
    // Corpo entre os divisores: do topo +145 ao fundo -61 do diálogo centrado na janela
    // (900 px), ou seja, centro do corpo = centro da janela + 42 px (casca.46).
    let centro_do_corpo = 450. + 42.;
    assert!(
        (mensagem.rect().center().y - centro_do_corpo).abs() <= 2.5,
        "mensagem fora do centro do corpo: {:?}",
        mensagem.rect()
    );
    h.get_by_label("Adicionar instância").click();
    h.run();

    assert!(h.query_by_label("Adicionar Provedor").is_none(), "fechou");
    toast_de_instancia(&mut h, "Instância Grok Build 'grok_extra' foi adicionada.");
    let dados = agentes_json(pasta.path());
    let grok = &dados["instancias"]["grok_extra"];
    assert_eq!(grok["driver"], "cursor");
    assert_eq!(grok["nome_exibicao"], "Grok extra");
    assert_eq!(grok["ativo"], true);
    assert!(grok.get("config").is_none(), "sem campos, sem config");
    assert!(
        h.query_by_label("Grok extra").is_some(),
        "cartão na primeira tela"
    );
    assert!(h.query_by_label("Entrar: Grok extra").is_some());
}

#[test]
fn pi_grava_caminho_e_argumentos_do_passo_3() {
    let pasta = tempfile::tempdir().unwrap();
    let mut h = harness(app_instalavel(pasta.path(), InstaladorFalso::default()));
    h.run();
    abrir_instalavel(&mut h);
    h.get_by_role_and_label(Role::Button, "Pi").click();
    h.run();
    h.get_by_label("Próximo").click();
    h.run();
    h.get_by_label("Próximo").click();
    h.run();
    // O executável precisa existir para o Pi virar cartão (casca.48).
    let bin = pasta.path().join("pi-bin");
    std::fs::write(&bin, "").unwrap();
    let bin = bin.to_string_lossy().into_owned();
    preencher(&mut h, "Caminho do binário", &bin);
    preencher(&mut h, "Argumentos de inicialização", "--verbose");
    h.get_by_label("Adicionar instância").click();
    h.run();

    toast_de_instancia(&mut h, "Instância Pi 'pi' foi adicionada.");
    let dados = agentes_json(pasta.path());
    assert_eq!(dados["instancias"]["pi"]["driver"], "pi");
    assert_eq!(dados["instancias"]["pi"]["config"]["binaryPath"], bin);
    assert_eq!(
        dados["instancias"]["pi"]["config"]["launchArgs"],
        "--verbose"
    );
    assert!(h.query_by_label("Entrar: Pi").is_some(), "cartão Pi");
}

#[test]
fn configurar_manualmente_do_codex_usa_o_primeiro_id_livre_e_quatro_campos() {
    let pasta = tempfile::tempdir().unwrap();
    let mut h = harness(app_instalavel(pasta.path(), InstaladorFalso::default()));
    h.run();
    abrir_instalavel(&mut h);
    h.get_by_label("Configurar manual").click();
    h.run();
    assert!(h.query_by_label("Rótulo").is_some(), "passo 2 'Identidade'");
    h.get_by_label("Próximo").click();
    h.run();
    for rotulo in [
        "Caminho do binário",
        "Caminho do CODEX_HOME",
        "Caminho do home de sombra",
        "Argumentos de inicialização",
    ] {
        let nome = format!("Campo: {rotulo}");
        assert!(
            h.query_by_role_and_label(Role::TextInput, &nome).is_some(),
            "falta o campo {rotulo:?}"
        );
    }
    preencher(&mut h, "Caminho do binário", "/opt/codex");
    h.get_by_label("Adicionar instância").click();
    h.run();

    toast_de_instancia(&mut h, "Instância Codex 'codex_2' foi adicionada.");
    let dados = agentes_json(pasta.path());
    let codex = &dados["instancias"]["codex_2"];
    assert_eq!(codex["driver"], "codex");
    assert_eq!(codex["nome_exibicao"], "Codex");
    assert_eq!(codex["config"]["setupMode"], "existing");
    assert_eq!(codex["config"]["binaryPath"], "/opt/codex");
    assert!(h.query_by_label("Codex 2").is_some(), "cartão numerado");
}

#[test]
fn id_invalido_ou_repetido_nao_grava_e_mostra_o_erro_no_rodape() {
    let pasta = tempfile::tempdir().unwrap();
    let mut h = harness(app_instalavel(pasta.path(), InstaladorFalso::default()));
    h.run();
    abrir_instalavel(&mut h);
    h.get_by_role_and_label(Role::Button, "Grok Build").click();
    h.run();
    h.get_by_label("Próximo").click();
    h.run();
    preencher(&mut h, "ID da instância", "com espaço");
    h.get_by_label("Próximo").click();
    h.run();
    assert!(
        h.query_by_label("Use letras, dígitos, '-' ou '_' no ID.")
            .is_some(),
        "ID inválido"
    );
    preencher(&mut h, "ID da instância", "grok-1");
    h.get_by_label("Próximo").click();
    h.run();
    h.get_by_label("Adicionar instância").click();
    h.run();
    assert!(esperar(&mut h, "Instância de Provedor adicionada"));

    abrir_instalavel(&mut h);
    h.get_by_role_and_label(Role::Button, "Grok Build").click();
    h.run();
    h.get_by_label("Próximo").click();
    h.run();
    preencher(&mut h, "ID da instância", "grok-1");
    h.get_by_label("Próximo").click();
    h.run();
    assert!(
        h.query_by_label("Já existe uma instância com este ID.")
            .is_some(),
        "ID repetido"
    );
    assert!(
        h.query_by_role_and_label(Role::Heading, "Adicionar Provedor")
            .is_some(),
        "segue aberto"
    );
}

#[test]
fn cor_de_destaque_do_passo_2_vai_para_o_arquivo() {
    let pasta = tempfile::tempdir().unwrap();
    let mut h = harness(app_instalavel(pasta.path(), InstaladorFalso::default()));
    h.run();
    abrir_instalavel(&mut h);
    h.get_by_role_and_label(Role::Button, "Pi").click();
    h.run();
    h.get_by_label("Próximo").click();
    h.run();
    // As cores ficam num popup aberto pelo "+" (casca.51).
    assert!(
        h.query_by_label("Cor #00d492").is_none(),
        "cores só no popup"
    );
    h.get_by_label("Escolher cor de destaque").click();
    h.run();
    h.get_by_label("Cor #00d492").click();
    h.run();
    assert!(
        h.query_by_label("Cor #fb414a").is_none(),
        "popup fecha ao escolher"
    );
    h.get_by_label("Próximo").click();
    h.run();
    h.get_by_label("Adicionar instância").click();
    h.run();
    toast_de_instancia(&mut h, "Instância Pi 'pi' foi adicionada.");
    assert_eq!(
        agentes_json(pasta.path())["instancias"]["pi"]["cor"],
        "#00d492"
    );
}

#[test]
fn comando_acp_local_exige_executavel_e_grava_argumentos_e_variaveis() {
    let pasta = tempfile::tempdir().unwrap();
    let mut h = harness(app_instalavel(pasta.path(), InstaladorFalso::default()));
    h.run();
    abrir_instalavel(&mut h);
    h.get_by_label("Comando ACP local").click();
    h.run();
    h.get_by_label("Próximo").click();
    h.run();
    assert!(
        h.query_by_label("O executável é obrigatório.").is_some(),
        "executável obrigatório"
    );
    preencher(&mut h, "Executável", "dsh");
    h.get_by_label("Adicionar argumento").click();
    h.run();
    rolar_ate_o_fim(&mut h);
    h.get_by_label("Adicionar variável").click();
    h.run();
    h.run();
    rolar_ate_o_fim(&mut h);
    preencher_nome(&mut h, "Nome da variável 1", "API_KEY");
    preencher_nome(&mut h, "Valor da variável 1", "segredo");
    h.get_by_label("Próximo").click();
    h.run();
    assert!(
        h.query_by_role_and_label(Role::TextInput, "Campo: Rótulo")
            .is_some(),
        "passo 2 'Identidade'"
    );
    h.get_by_label("Adicionar instância").click();
    h.run();

    toast_de_instancia(
        &mut h,
        "Instância ACP Registry 'acpRegistry_local_acp' foi adicionada.",
    );
    let dados = agentes_json(pasta.path());
    let local = &dados["instancias"]["acpRegistry_local_acp"];
    assert_eq!(local["driver"], "acpRegistry");
    assert_eq!(local["nome_exibicao"], "Local ACP");
    assert_eq!(local["config"]["source"], "local");
    assert_eq!(local["config"]["commandPath"], "dsh");
    assert_eq!(local["config"]["commandArgs"], serde_json::json!([""]));
    assert_eq!(local["config"]["env"]["API_KEY"], "segredo");

    // 'dsh' não existe: a instância não vira cartão; vai à grade com "Configurar" (casca.52).
    assert!(
        h.query_by_label("Entrar: Local ACP").is_none(),
        "sem cartão sem executável"
    );
    // Na grade, em ordem alfabética: entre Kiro (mesma linha, coluna da esquerda) e Muse Code.
    let local = h.get_by_label("Configurar: Local ACP").rect();
    let kiro = h.get_by_label("Ativar: Kiro").rect();
    let muse = h.get_by_label("Ativar: Muse Code").rect();
    assert!(
        (kiro.top() - local.top()).abs() < 0.5 && kiro.left() < local.left(),
        "Local ACP depois de Kiro"
    );
    assert!(muse.top() > local.top(), "Local ACP antes de Muse Code");
    h.get_by_label("Configurar: Local ACP").click();
    h.run();
    assert_eq!(
        h.get_by_label("Nome de exibição").value().as_deref(),
        Some("Local ACP"),
        "Configurar leva a Configurações > Provedores com a instância"
    );
}

#[test]
fn adicionar_npx_prepara_o_agente_e_pular_por_agora_fecha() {
    let pasta = tempfile::tempdir().unwrap();
    let mut h = harness(app_instalavel(pasta.path(), InstaladorFalso::default()));
    h.run();
    abrir_instalavel(&mut h);
    h.get_by_label("Adicionar Nova").click();
    h.run();
    assert!(
        esperar(&mut h, "Continuar para entrar"),
        "passo 2 do Agente"
    );
    assert!(h.query_by_label("v1.1.71 · npx").is_some());
    assert!(h.query_by_label("Docs").is_some() && h.query_by_label("Source").is_some());
    let instalado = pasta.path().join("acp").join("nova").join("pacote.txt");
    assert_eq!(
        std::fs::read_to_string(instalado).unwrap(),
        "@compass-ai/nova@1.1.71",
        "npm instala o pacote do Registro na pasta do Agente"
    );

    h.get_by_label("Continuar para entrar").click();
    assert!(esperar(&mut h, "Pular por agora"), "passo 3 'Entrar'");
    let dados = agentes_json(pasta.path());
    let nova = &dados["instancias"]["acpRegistry_nova"];
    assert_eq!(nova["driver"], "acpRegistry");
    assert_eq!(nova["nome_exibicao"], "Nova");
    assert_eq!(nova["config"]["agentId"], "nova");
    assert_eq!(nova["config"]["distribution"], "npx");

    h.get_by_label("Pular por agora").click();
    h.run();
    assert!(h.query_by_label("Adicionar Provedor").is_none(), "fechou");
    assert!(
        h.query_by_label("Nova").is_some(),
        "cartão Nova na primeira tela"
    );
}

#[test]
fn entrar_no_passo_3_do_agente_fecha_o_diálogo_e_abre_o_provedor() {
    let pasta = tempfile::tempdir().unwrap();
    let mut h = harness(app_instalavel(pasta.path(), InstaladorFalso::default()));
    h.run();
    abrir_instalavel(&mut h);
    h.get_by_label("Adicionar Nova").click();
    h.run();
    assert!(esperar(&mut h, "Continuar para entrar"));
    h.get_by_label("Continuar para entrar").click();
    assert!(esperar(&mut h, "Entrar em Nova"));
    h.get_by_label("Entrar em Nova").click();
    h.run();
    assert!(h.query_by_label("Adicionar Provedor").is_none(), "fechou");
}

#[test]
fn adicionar_binary_baixa_o_agente_e_mostra_a_versao_do_registro() {
    let pasta = tempfile::tempdir().unwrap();
    let mut h = harness(app_instalavel(pasta.path(), InstaladorFalso::default()));
    h.run();
    abrir_instalavel(&mut h);
    h.get_by_label("Adicionar Stakpak").click();
    h.run();
    assert!(
        esperar(&mut h, "Continuar para entrar"),
        "passo 2 do Agente"
    );
    assert!(h.query_by_label("v0.3.88 · binary").is_some());
    assert!(
        pasta.path().join("acp/stakpak/stakpak").is_file(),
        "o binário foi extraído na pasta do Agente"
    );
}

#[test]
fn adicionar_uvx_vai_direto_ao_passo_2_com_o_pacote() {
    let pasta = tempfile::tempdir().unwrap();
    let mut h = harness(app_instalavel(pasta.path(), InstaladorFalso::default()));
    h.run();
    abrir_instalavel(&mut h);
    h.get_by_label("Adicionar Uvx Agente").click();
    h.run();
    assert!(esperar(&mut h, "Continuar para entrar"));
    h.get_by_label("Continuar para entrar").click();
    assert!(esperar(&mut h, "Pular por agora"));
    let dados = agentes_json(pasta.path());
    let uvx = &dados["instancias"]["acpRegistry_uvxagente"];
    assert_eq!(uvx["config"]["distribution"], "uvx");
    assert_eq!(uvx["config"]["executablePath"], "uvx");
    assert_eq!(
        uvx["config"]["arguments"],
        serde_json::json!(["uvx-agent-pkg"])
    );
}

#[test]
fn falha_na_instalacao_aparece_no_dialogo_sem_gravar() {
    let pasta = tempfile::tempdir().unwrap();
    let falso = InstaladorFalso {
        erro: Some("npm falhou".to_owned()),
        ..InstaladorFalso::default()
    };
    let mut h = harness(app_instalavel(pasta.path(), falso));
    h.run();
    abrir_instalavel(&mut h);
    h.get_by_label("Adicionar Nova").click();
    h.run();
    assert!(esperar(&mut h, "npm falhou"), "erro no diálogo");
    assert!(
        h.query_by_label("Adicionar Nova").is_some(),
        "volta à lista"
    );
    assert!(!pasta.path().join("agentes.json").exists(), "nada gravado");
}

#[test]
fn inserir_manualmente_procura_o_id_no_registro_e_instala() {
    let pasta = tempfile::tempdir().unwrap();
    let mut h = harness(app_instalavel(pasta.path(), InstaladorFalso::default()));
    h.run();
    abrir_instalavel(&mut h);
    h.get_by_label("Inserir manualmente").click();
    h.run();
    preencher(&mut h, "ID do agente no Registro", "zzz");
    h.get_by_label("Próximo").click();
    h.run();
    assert!(
        h.query_by_label("Nenhum agente com o ID 'zzz' no Registro.")
            .is_some(),
        "ID desconhecido"
    );
    preencher(&mut h, "ID do agente no Registro", "nova");
    h.get_by_label("Próximo").click();
    h.run();
    // Passo 2 sem baixar nada (casca.53): Rótulo vazio e ID 'acpRegistry_custom'.
    assert!(
        h.query_by_label("Continuar para entrar").is_some(),
        "passo 2 do agente achado"
    );
    assert!(
        !pasta.path().join("agentes.json").exists(),
        "nada gravado ainda"
    );
    // Concluir: instala e grava a instância.
    h.get_by_label("Continuar para entrar").click();
    h.run();
    h.get_by_label("Adicionar instância").click();
    h.run();
    toast_de_instancia(
        &mut h,
        "Instância ACP Registry 'acpRegistry_custom' foi adicionada.",
    );
    let dados = agentes_json(pasta.path());
    assert_eq!(
        dados["instancias"]["acpRegistry_custom"]["config"]["agentId"],
        "nova"
    );
}

#[test]
fn buscar_no_registro_volta_a_lista_do_formulario_manual() {
    let pasta = tempfile::tempdir().unwrap();
    let mut h = harness(app_instalavel(pasta.path(), InstaladorFalso::default()));
    h.run();
    abrir_instalavel(&mut h);
    h.get_by_label("Inserir manualmente").click();
    h.run();
    assert!(h.query_by_label("Adicionar Nova").is_none());
    h.get_by_label("Buscar no Registro").click();
    h.run();
    h.run();
    assert!(h.query_by_label("ID do agente no Registro").is_none());
    assert!(
        h.query_by_label("Adicionar Nova").is_some(),
        "lista de volta"
    );
}

/// SVG de teste: o retângulo usa `currentColor`, como os logos reais do Registro.
const SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10 10"><rect width="10" height="10" fill="currentColor"/></svg>"#;

#[test]
fn linha_do_registro_desenha_o_logo_injetado_e_sem_logo_mantem_a_inicial() {
    let pasta = tempfile::tempdir().unwrap();
    let app = AppUi::new(
        TransporteMemoria::new(true),
        MapaAtalhos::default(),
        Some(pasta.path().join("atalhos.json")),
    )
    .com_executaveis_de_agentes(pasta.path().join("sem-agentes"))
    .com_registro_acp_fixo_com_logo(REGISTRO, SVG);
    let mut h = harness(app);
    h.run();
    abrir(&mut h);

    // O logo chega em segundo plano: espera o quadro que o desenha.
    let mut desenhado = false;
    for _ in 0..500 {
        h.run();
        if h.query_by_label("Logo de Amp").is_some() {
            desenhado = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(desenhado, "o logo do Amp não foi desenhado");
    // Caixa de 24 px, na posição da régua (casca.37: Amp em 361..385, 611..635).
    // O botão "Adicionar" fica 15,5 px abaixo do topo da linha; o logo, 6,5 px.
    let caixa = h.get_by_label("Logo de Amp").rect();
    let botao = h.get_by_label("Adicionar Amp").rect();
    assert!(
        (caixa.min - egui::pos2(361., botao.min.y - 9.)).length() <= 1.
            && (caixa.size() - egui::vec2(24., 24.)).length() < 0.5,
        "logo do Amp em {caixa:?}"
    );
    // Kilo não tem `icon` no Registro: continua com a inicial.
    assert!(h.query_by_label("Logo de Kilo").is_none());
}

/// O controle `rotulo` está desabilitado no quadro atual (casca.50: bloqueio durante a instalação).
fn desabilitado(h: &Harness<'static, AppUi<TransporteMemoria>>, rotulo: &str) -> bool {
    let controle = h.query_by_label(rotulo);
    assert!(controle.is_some(), "sem controle {rotulo:?}");
    controle.is_some_and(|c| c.accesskit_node().is_disabled())
}

#[test]
fn durante_a_instalacao_so_configurar_manualmente_e_entrar_no_codex_seguem_ativos() {
    let pasta = tempfile::tempdir().unwrap();
    let portao = Arc::new(Mutex::new(()));
    let falso = InstaladorFalso {
        portao: Some(Arc::clone(&portao)),
        ..InstaladorFalso::default()
    };
    let mut h = harness(app_instalavel(pasta.path(), falso));
    h.run();
    abrir_instalavel(&mut h);
    // O instalador espera este portão: a instalação fica "Preparando" enquanto a checagem roda.
    let segura = portao
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    h.get_by_label("Adicionar Nova").click();
    h.run();
    assert!(
        h.query_by_label("Preparando Nova").is_some(),
        "instalação em andamento"
    );

    assert!(
        h.get_by_role_and_label(Role::TextInput, "Buscar agentes…")
            .accesskit_node()
            .is_disabled(),
        "busca bloqueada"
    );
    assert!(
        desabilitado(&h, "Inserir manualmente"),
        "Inserir manualmente bloqueado"
    );
    assert!(
        desabilitado(&h, "Comando ACP local"),
        "Comando ACP local bloqueado"
    );
    assert!(desabilitado(&h, "Cancelar"), "Cancelar bloqueado");
    assert!(
        !desabilitado(&h, "Configurar manual"),
        "Configurar manual ativo"
    );
    assert!(
        !desabilitado(&h, "Entrar no Codex"),
        "Entrar no Codex ativo"
    );

    drop(segura);
    assert!(
        esperar(&mut h, "Continuar para entrar"),
        "instalação concluída"
    );
}

#[test]
fn busca_alinha_com_os_cartoes_e_cabe_antes_de_inserir_manualmente() {
    let pasta = tempfile::tempdir().unwrap();
    let mut h = harness(app(pasta.path()));
    h.run();
    abrir(&mut h);
    let cartao = h.get_by_role_and_label(Role::Button, "Codex").rect();
    let busca = h.get_by_label("Buscar agentes…").rect();
    let inserir = h.get_by_label("Inserir manualmente").rect();
    assert!(
        (busca.left() - cartao.left()).abs() <= 1.,
        "busca fora do x dos cartões"
    );
    assert!(
        busca.right() + 4. <= inserir.left(),
        "busca sobrepõe 'Inserir manualmente'"
    );
}

/// Codex marcado: o rodapé do passo 1 oferece "Entrar no Codex" só com o Codex selecionado.
fn codex_marcado(h: &Harness<'static, AppUi<TransporteMemoria>>) -> bool {
    h.query_by_label("Entrar no Codex").is_some()
}

#[test]
fn formularios_tiram_a_marcacao_dos_provedores_e_buscar_nao_restaura() {
    let pasta = tempfile::tempdir().unwrap();
    let mut h = harness(app_instalavel(pasta.path(), InstaladorFalso::default()));
    h.run();
    abrir_instalavel(&mut h);
    assert!(codex_marcado(&h), "Codex começa marcado");
    h.get_by_label("Inserir manualmente").click();
    h.run();
    assert!(!codex_marcado(&h), "manual sem cartão marcado");
    h.get_by_label("Buscar no Registro").click();
    h.run();
    h.run();
    assert!(
        !codex_marcado(&h),
        "Buscar volta sem cartão marcado (casca.53)"
    );
    h.get_by_label("Comando ACP local").click();
    h.run();
    assert!(!codex_marcado(&h), "local sem cartão marcado");
}

#[test]
fn fonte_acp_troca_o_formulario_pelo_menu() {
    let pasta = tempfile::tempdir().unwrap();
    let mut h = harness(app_instalavel(pasta.path(), InstaladorFalso::default()));
    h.run();
    abrir_instalavel(&mut h);
    h.get_by_label("Comando ACP local").click();
    h.run();
    assert!(h.query_by_label("Executável").is_some());
    h.get_by_role(Role::ComboBox).click();
    h.run();
    h.get_by_label("Registro ACP").click();
    h.run();
    h.run();
    assert!(h.query_by_label("Executável").is_none(), "volta à lista");
    assert!(h.query_by_label("Buscar agentes…").is_some());
}

#[test]
fn grok_build_com_id_cursor_vira_cartao_e_sai_da_grade() {
    let pasta = tempfile::tempdir().unwrap();
    let mut h = harness(app_instalavel(pasta.path(), InstaladorFalso::default()));
    h.run();
    abrir_instalavel(&mut h);
    h.get_by_role_and_label(Role::Button, "Grok Build").click();
    h.run();
    h.get_by_label("Próximo").click();
    h.run();
    // ID padrão 'cursor' (sem editar): a instância vira cartão e Grok Build sai da grade.
    h.get_by_label("Próximo").click();
    h.run();
    h.get_by_label("Adicionar instância").click();
    h.run();
    toast_de_instancia(&mut h, "Instância Grok Build 'cursor' foi adicionada.");
    assert!(
        h.query_by_label("Entrar: Grok Build").is_some(),
        "cartão do Grok Build na lista"
    );
    assert!(
        h.query_by_label("Ativar: Grok Build").is_none()
            && h.query_by_label("Configurar: Grok Build").is_none(),
        "Grok Build fora da grade"
    );
}

fn confere(h: &Harness<'static, AppUi<TransporteMemoria>>, nomes: &[&str]) {
    for nome in nomes {
        assert!(h.query_by_label(nome).is_some(), "falta {nome:?}");
    }
}

/// casca.46/48/49: os passos concluídos dizem a escolha no nome acessível.
#[test]
fn stepper_nomeia_o_provedor_e_o_rotulo_concluidos() {
    let pasta = tempfile::tempdir().unwrap();
    let mut h = harness(app_instalavel(pasta.path(), InstaladorFalso::default()));
    h.run();
    abrir_instalavel(&mut h);
    h.get_by_role_and_label(Role::Button, "Grok Build").click();
    h.run();
    confere(&h, &["Provedor, passo 1", "Identidade, passo 2"]);
    h.get_by_label("Próximo").click();
    h.run();
    confere(
        &h,
        &["Provedor, passo 1, Grok Build", "Identidade, passo 2"],
    );
    preencher(&mut h, "Rótulo", "Grok extra");
    preencher(&mut h, "ID da instância", "grok_extra");
    h.get_by_label("Próximo").click();
    h.run();
    confere(
        &h,
        &[
            "Provedor, passo 1, Grok Build",
            "Identidade, passo 2, Grok extra",
            "Configuração, passo 3",
        ],
    );
}

/// casca.50/51: com Agente do Registro, o passo 1 leva o nome do Agente.
#[test]
fn stepper_nomeia_o_agente_do_registro() {
    let pasta = tempfile::tempdir().unwrap();
    let mut h = harness(app_instalavel(pasta.path(), InstaladorFalso::default()));
    h.run();
    abrir_instalavel(&mut h);
    h.get_by_label("Adicionar Nova").click();
    assert!(esperar(&mut h, "Continuar para entrar"));
    confere(&h, &["Provedor, passo 1, Nova", "Identidade, passo 2"]);
    h.get_by_label("Continuar para entrar").click();
    h.run();
    confere(
        &h,
        &["Provedor, passo 1, Nova", "Identidade, passo 2, Nova"],
    );
}

/// casca.52: "Comando ACP local" é a escolha do passo 1.
#[test]
fn stepper_nomeia_o_comando_acp_local() {
    let pasta = tempfile::tempdir().unwrap();
    let mut h = harness(app_instalavel(pasta.path(), InstaladorFalso::default()));
    h.run();
    abrir_instalavel(&mut h);
    h.get_by_label("Comando ACP local").click();
    h.run();
    preencher(&mut h, "Executável", "dsh");
    h.get_by_label("Próximo").click();
    h.run();
    confere(
        &h,
        &[
            "Provedor, passo 1, Comando ACP local",
            "Identidade, passo 2",
        ],
    );
}

/// casca.53: o passo 1 leva o ID digitado; com o Rótulo vazio o passo 2 fica sem sufixo.
#[test]
fn stepper_nomeia_o_id_manual_e_omite_o_rotulo_vazio() {
    let pasta = tempfile::tempdir().unwrap();
    let mut h = harness(app_instalavel(pasta.path(), InstaladorFalso::default()));
    h.run();
    abrir_instalavel(&mut h);
    h.get_by_label("Inserir manualmente").click();
    h.run();
    preencher(&mut h, "ID do agente no Registro", "nova");
    h.get_by_label("Próximo").click();
    h.run();
    confere(&h, &["Provedor, passo 1, nova", "Identidade, passo 2"]);
    h.get_by_label("Continuar para entrar").click();
    h.run();
    confere(&h, &["Provedor, passo 1, nova", "Identidade, passo 2"]);
    assert!(
        h.query_all_by_label_contains("Identidade, passo 2,")
            .next()
            .is_none()
    );
}

/// casca.37/39/53: a lista do Registro rola em área própria de 256 px; o corpo do diálogo
/// não cresce com o número de agentes.
#[test]
fn lista_do_registro_rola_em_area_propria() {
    let agentes: Vec<String> = (0..38)
        .map(|i| format!(r#"{{"id":"a{i}","name":"Agente {i:02}","description":"d"}}"#))
        .collect();
    let json = format!(
        r#"{{"version":"1","agents":[{{"id":"kilo","name":"Kilo","description":"k"}},{}]}}"#,
        agentes.join(",")
    );
    let pasta = tempfile::tempdir().unwrap();
    let mut h = harness(
        AppUi::new(
            TransporteMemoria::new(true),
            MapaAtalhos::default(),
            Some(pasta.path().join("atalhos.json")),
        )
        .com_executaveis_de_agentes(pasta.path().join("sem-agentes"))
        .com_registro_acp_fixo(&json),
    );
    h.run();
    abrir(&mut h);
    // show_rows: só as linhas visíveis existem (256 px / 62 px, mais a parcial).
    assert!(h.query_by_label("Adicionar Agente 00").is_some());
    assert!(h.query_by_label("Adicionar Agente 20").is_none());
}

/// casca.53: depois de "Buscar no Registro" e de "Próximo" sem agente, o corpo segue rolado 53 px.
#[test]
fn buscar_no_registro_mantem_a_rolagem_do_formulario() {
    let agentes: Vec<String> = (0..38)
        .map(|i| format!(r#"{{"id":"a{i}","name":"Agente {i:02}","description":"d"}}"#))
        .collect();
    let json = format!(
        r#"{{"version":"1","agents":[{{"id":"kilo","name":"Kilo","description":"k"}},{}]}}"#,
        agentes.join(",")
    );
    let pasta = tempfile::tempdir().unwrap();
    let mut h = harness(
        AppUi::new(
            TransporteMemoria::new(true),
            MapaAtalhos::default(),
            Some(pasta.path().join("atalhos.json")),
        )
        .com_executaveis_de_agentes(pasta.path().join("sem-agentes"))
        .com_registro_acp_fixo(&json),
    );
    h.run();
    abrir(&mut h);
    let topo = h.get_by_label("Buscar agentes…").rect().top();
    h.get_by_label("Inserir manualmente").click();
    h.run();
    h.run();
    h.get_by_label("Buscar no Registro").click();
    h.run();
    h.run();
    let rolado = h.get_by_label("Buscar agentes…").rect().top();
    assert!(
        (topo - rolado - 53.).abs() < 2.,
        "após buscar: {topo} → {rolado}"
    );
    h.get_by_label("Próximo").click();
    h.run();
    h.run();
    let depois = h.get_by_label("Buscar agentes…").rect().top();
    assert!(
        (topo - depois - 53.).abs() < 2.,
        "após próximo: {topo} → {depois}"
    );
    // O erro é parágrafo do corpo rolável, abaixo da lista (topo da busca + 32 + 256 + 8)
    // e abaixo da dobra, sob o rodapé.
    let erro = h
        .get_by_label("Selecione um ACP ou configure um manualmente.")
        .rect();
    let busca = h.get_by_label("Buscar agentes…").rect();
    assert!(erro.top() > busca.bottom() + 256., "erro em {erro:?}");
    assert!(
        (erro.left() - 361.).abs() < 1.
            && (erro.top() - 819.5).abs() < 1.
            && (erro.height() - 16.).abs() < 0.5,
        "régua 361,819.5 718x16; AGI {erro:?}"
    );
}
