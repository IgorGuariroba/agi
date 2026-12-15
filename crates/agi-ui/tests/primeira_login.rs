//! Login de Agente na primeira tela (paridade casca.14–17 e casca.28), com executáveis falsos.
//!
//! A tela usa uma pasta com `claude`, `codex`, `agy` e
//! `xdg-open` falsos: o `xdg-open` recusa links do Claude e aceita os do Codex.

use std::os::unix::fs::PermissionsExt as _;
use std::path::Path;
use std::time::{Duration, Instant};

use agi_ui::atalhos::MapaAtalhos;
use agi_ui::tela::AppUi;
use agi_ui::transporte::TransporteMemoria;
use eframe::egui;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable as _};

fn escrever(pasta: &Path, nome: &str, script: &str) -> std::io::Result<()> {
    let caminho = pasta.join(nome);
    std::fs::write(&caminho, script)?;
    std::fs::set_permissions(&caminho, std::fs::Permissions::from_mode(0o755))
}

/// Instala `claude`, `codex` e `xdg-open` falsos em `pasta`.
fn executaveis_falsos(pasta: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(pasta)?;
    // No terminal (stdin é tty) o login conclui e grava `logado`; pela tela, espera o navegador.
    escrever(
        pasta,
        "claude",
        "#!/bin/sh\nd=$(dirname \"$0\")\n\
         [ \"$1\" = --version ] && { echo '9.9.9 (Claude Code)'; exit 0; }\n\
         [ \"$2\" = status ] && { [ -e \"$d/logado\" ]; exit $?; }\n\
         if [ -t 0 ]; then echo 'Login successful.'; touch \"$d/logado\"; exit 0; fi\n\
         echo 'If the browser did not open, visit:'\n\
         echo 'https://claude.ai/oauth/authorize?z-teste'\nread linha\nexit 1\n",
    )?;
    escrever(
        pasta,
        "codex",
        "#!/bin/sh\n[ \"$1\" = --version ] && { echo 'codex-cli 0.177.4'; exit 0; }\n\
         [ \"$2\" = status ] && exit 1\n\
         echo 'https://auth.openai.com/oauth/authorize?teste'\nsleep 0.5\nexit 0\n",
    )?;
    // Como o `agy login --no-browser`: imprime o link do Google e espera o código no stdin.
    escrever(
        pasta,
        "agy",
        "#!/bin/sh\n[ \"$1\" = --version ] && { echo '1.5.30'; exit 0; }\n\
         [ \"$2\" = --status ] && { [ -e \"$(dirname \"$0\")/agy-logado\" ]; exit $?; }\n\
         echo 'Open this URL in a browser to sign in with Google:'\n\
         echo '  https://accounts.google.com/o/oauth2/auth?teste'\n\
         echo 'Paste the authorization code (or full callback URL) and press Enter:'\n\
         read codigo\n[ \"$codigo\" = 4/codigo-teste ] || exit 1\n\
         touch \"$(dirname \"$0\")/agy-logado\"\n",
    )?;
    escrever(
        pasta,
        "xdg-open",
        "#!/bin/sh\ncase \"$1\" in *claude*) exit 1;; esac\nexit 0\n",
    )
}

/// `config` precisa ter a pasta `bin` com os executáveis falsos.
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

/// Roda quadros até `rotulo` aparecer: o login acontece numa thread.
fn esperar(h: &mut Harness<'static, AppUi<TransporteMemoria>>, rotulo: &str) {
    let limite = Instant::now() + Duration::from_secs(5);
    while h.query_by_label(rotulo).is_none() {
        assert!(Instant::now() < limite, "não apareceu {rotulo:?}");
        std::thread::sleep(Duration::from_millis(50));
        h.run();
    }
}

#[test]
fn navegador_que_nao_abre_mostra_copiar_link_e_o_erro() {
    let pasta = tempfile::tempdir().unwrap();
    executaveis_falsos(&pasta.path().join("bin")).unwrap();
    let mut h = harness(pasta.path());
    h.run();
    h.get_by_label("Configurar Claude").click();
    h.run();
    h.get_by_label("Abrir claude.com").click();
    esperar(&mut h, "Copiar link");
    assert!(
        h.query_by_label(
            "Não foi possível abrir a página de login. Copie o link e abra no seu navegador."
        )
        .is_some()
    );
    assert!(h.query_by_label("Abrir claude.com").is_some());
    assert!(h.query_by_label("Outras formas de entrar").is_some());
}

#[test]
fn login_concluido_deixa_o_agente_pronto() {
    let pasta = tempfile::tempdir().unwrap();
    executaveis_falsos(&pasta.path().join("bin")).unwrap();
    let mut h = harness(pasta.path());
    h.run();
    h.get_by_label("Configurar Codex").click();
    h.run();
    esperar(&mut h, "Instalado · 0.177.4");
    h.get_by_label("Abrir auth.openai.com").click();
    esperar(&mut h, "Abrir de novo");
    assert!(
        h.query_by_label(
            "Termine de entrar em auth.openai.com. Esta página atualiza quando você terminar."
        )
        .is_some()
    );
    assert!(h.query_by_label("Copiar link").is_some());
    esperar(&mut h, "Pronto");
    assert!(h.query_by_label("Cancelar configuração: Codex").is_none());
    assert!(h.query_by_label("Configurar Codex").is_none());
    assert_eq!(h.query_all_by_label("Não configurado").count(), 2);
}

#[test]
fn outras_formas_de_entrar_oferecem_console_sso_e_terminal() {
    let pasta = tempfile::tempdir().unwrap();
    executaveis_falsos(&pasta.path().join("bin")).unwrap();
    let mut h = harness(pasta.path());
    h.run();
    h.get_by_label("Configurar Claude").click();
    h.run();
    h.get_by_label("Outras formas de entrar").click();
    h.run();
    for nome in ["Anthropic Console", "Login único", "Usar um terminal"] {
        assert!(h.query_by_label(nome).is_some(), "falta {nome:?}");
    }
    assert!(h.query_by_label("Outras formas de entrar").is_none());
    h.get_by_label("Anthropic Console").click();
    h.run();
    assert!(h.query_by_label("Entrar em platform.claude.com").is_some());
    assert!(h.query_by_label("Abrir platform.claude.com").is_some());
    assert!(h.query_by_label("Outras formas de entrar").is_some());
}

#[test]
fn login_pelo_terminal_roda_com_enter_e_deixa_o_agente_pronto() {
    let pasta = tempfile::tempdir().unwrap();
    executaveis_falsos(&pasta.path().join("bin")).unwrap();
    let mut h = harness(pasta.path());
    h.run();
    h.get_by_label("Configurar Claude").click();
    h.run();
    h.get_by_label("Outras formas de entrar").click();
    h.run();
    h.get_by_label("Usar um terminal").click();
    h.run();
    for nome in [
        "Revise o comando e pressione Enter para rodá-lo.",
        "Fechar",
        "Entrar no Claude",
        "Login interrompido.",
        "Recomeçar",
    ] {
        assert!(h.query_by_label(nome).is_some(), "falta {nome:?}");
    }
    esperar(&mut h, "Entrada do terminal: claude auth login");
    h.key_press(egui::Key::Enter);
    let limite = Instant::now() + Duration::from_secs(5);
    while !pasta.path().join("bin/logado").exists() {
        assert!(
            Instant::now() < limite,
            "o Enter não rodou o login no terminal"
        );
        std::thread::sleep(Duration::from_millis(50));
        h.run();
    }
    h.get_by_label("Fechar").click();
    h.run();
    esperar(&mut h, "Pronto");
    assert!(
        h.query_by_label("Revise o comando e pressione Enter para rodá-lo.")
            .is_none()
    );
}

#[test]
fn antigravity_tem_tres_passos_e_entra_pelo_google() {
    let pasta = tempfile::tempdir().unwrap();
    executaveis_falsos(&pasta.path().join("bin")).unwrap();
    let mut h = harness(pasta.path());
    h.run();
    h.get_by_label("Configurar Antigravity").click();
    h.run();
    esperar(&mut h, "Abrir accounts.google.com");
    for nome in [
        "Instalado · 1.5.30",
        "Passo 2 de 3",
        "Entrar em accounts.google.com",
        "Abrir accounts.google.com",
        "Colar o código",
    ] {
        assert!(h.query_by_label(nome).is_some(), "falta {nome:?}");
    }
    assert!(h.query_by_label("Outras formas de entrar").is_none());
    h.get_by_label("Abrir accounts.google.com").click();
    h.run();
    // casca.30: passo 2 concluído com a falha em cinza e só "Copiar link".
    esperar(
        &mut h,
        "Não foi possível abrir a página de login. Copie o link e abra no seu navegador.",
    );
    assert!(h.query_by_label("Abrir de novo").is_none());
    assert!(h.query_by_label("Copiar link").is_some());
    for nome in [
        "Passo 3 de 3",
        "Colar o código",
        "Código de accounts.google.com",
    ] {
        assert!(h.query_by_label(nome).is_some(), "falta {nome:?}");
    }
    assert!(
        h.query_by_label("Concluir")
            .is_some_and(|n| n.accesskit_node().is_disabled()),
        "Concluir habilitado com o campo vazio"
    );
    h.get_by_label("Código de accounts.google.com").click();
    h.run();
    h.get_by_label("Código de accounts.google.com")
        .type_text("4/codigo-teste");
    h.run();
    h.key_press(egui::Key::Enter);
    h.run();
    esperar(&mut h, "· Conta Google");
    assert!(h.query_by_label("Pronto").is_some());
    assert!(pasta.path().join("bin/agy-logado").exists());
    // casca.31: título "Tudo pronto." e a faixa Projetos de casca.29.
    assert!(h.query_by_label("Tudo pronto. 1 Agente pronto.").is_some());
    assert!(h.query_by_label("Iniciar sem Agente").is_none());
    assert!(h.query_by_label("Encontrar meus projetos").is_some());
    assert_eq!(
        h.get_by_label("Projetos").accesskit_node().role(),
        egui::accesskit::Role::Heading,
        "Projetos sem papel de heading"
    );
    // A régua devolve o foco (visível) a "Configurar todos" quando o cartão vira "Pronto".
    assert!(
        h.get_by_label("Configurar todos").is_focused(),
        "foco não voltou a Configurar todos"
    );
    assert!(
        !h.get_by_label("Iniciar").accesskit_node().is_disabled(),
        "Iniciar desabilitado com um Agente pronto"
    );
    h.get_by_label("Iniciar").click();
    h.run();
    assert!(
        h.query_by_label("Encontrar meus projetos").is_none(),
        "Iniciar não saiu da primeira tela"
    );
}

#[test]
fn abrir_e_copiar_link_mantem_o_foco_e_copiam_a_url() {
    let pasta = tempfile::tempdir().unwrap();
    executaveis_falsos(&pasta.path().join("bin")).unwrap();
    let mut h = harness(pasta.path());
    h.run();
    h.get_by_label("Configurar Claude").click();
    h.run();
    h.get_by_label("Abrir claude.com").click();
    esperar(&mut h, "Copiar link");
    // casca.17: o foco continua em "Abrir claude.com" depois do clique e da falha.
    assert!(h.get_by_label("Abrir claude.com").is_focused());
    h.get_by_label("Copiar link").click();
    h.step();
    let copiado = h.output().platform_output.commands.iter().any(|c| {
        matches!(c, egui::OutputCommand::CopyText(t) if t == "https://claude.ai/oauth/authorize?z-teste")
    });
    assert!(copiado, "Copiar link não copiou a URL");
}

#[test]
fn esc_no_terminal_mantem_o_foco_e_fechar_volta_a_iniciar_sem_agente() {
    let pasta = tempfile::tempdir().unwrap();
    executaveis_falsos(&pasta.path().join("bin")).unwrap();
    let mut h = harness(pasta.path());
    h.run();
    h.get_by_label("Configurar Claude").click();
    h.run();
    h.get_by_label("Outras formas de entrar").click();
    h.run();
    h.get_by_label("Usar um terminal").click();
    h.run();
    esperar(&mut h, "Entrada do terminal: claude auth login");
    assert!(
        h.get_by_label("Entrada do terminal: claude auth login")
            .is_focused()
    );
    h.key_press(egui::Key::Escape);
    h.run();
    assert!(
        h.get_by_label("Entrada do terminal: claude auth login")
            .is_focused(),
        "Esc tirou o foco do terminal"
    );
    h.get_by_label("Fechar").click();
    h.run();
    assert!(h.get_by_label("Iniciar sem Agente").is_focused());
}

#[test]
fn antigravity_ausente_roda_o_instalador_oficial() {
    let pasta = tempfile::tempdir().unwrap();
    let bin = pasta.path().join("bin");
    executaveis_falsos(&bin).unwrap();
    // Sem `agy`: o instalador (`curl … | bash`) o cria. `curl` e `bash` falsos vêm antes do PATH.
    let agy = std::fs::read_to_string(bin.join("agy")).unwrap();
    std::fs::remove_file(bin.join("agy")).unwrap();
    std::fs::write(bin.join("agy.novo"), agy).unwrap();
    escrever(&bin, "curl", "#!/bin/sh\nsleep 0.5\necho instalar\n").unwrap();
    escrever(
        &bin,
        "bash",
        "#!/bin/sh\ncat >/dev/null\nd=$(dirname \"$0\")\n\
         mv \"$d/agy.novo\" \"$d/agy\"\nchmod +x \"$d/agy\"\n",
    )
    .unwrap();
    let mut h = harness(pasta.path());
    h.run();
    h.get_by_label("Configurar Antigravity").click();
    h.run();
    for nome in [
        "Passo 1 de 2",
        "Instalar Antigravity",
        "Iniciando o instalador oficial…",
        "Entrar no Antigravity",
    ] {
        assert!(h.query_by_label(nome).is_some(), "falta {nome:?}");
    }
    h.get_by_label("Mostrar comando").click();
    h.run();
    assert!(
        h.query_by_label("$ curl -fsSL https://antigravity.google/cli/install.sh | bash")
            .is_some()
    );
    assert!(h.query_by_label("Ocultar comando").is_some());
    esperar(&mut h, "Abrir accounts.google.com");
    assert!(h.query_by_label("Instalado · 1.5.30").is_some());
    assert!(bin.join("agy").exists());
}
