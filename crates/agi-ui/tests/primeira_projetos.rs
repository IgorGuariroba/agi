//! "Encontrar meus projetos" na primeira tela (paridade casca.40–45): histórico falso do
//! Claude Code e do Codex num HOME próprio e o Antigravity já conectado.

use std::os::unix::fs::PermissionsExt as _;
use std::path::Path;
use std::time::{Duration, Instant};

use agi_ui::atalhos::MapaAtalhos;
use agi_ui::tela::AppUi;
use agi_ui::transporte::TransporteMemoria;
use eframe::egui;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable as _};

type Resultado = Result<(), Box<dyn std::error::Error>>;

fn escrever(pasta: &Path, nome: &str, script: &str) -> Resultado {
    let caminho = pasta.join(nome);
    std::fs::write(&caminho, script)?;
    std::fs::set_permissions(&caminho, std::fs::Permissions::from_mode(0o755))?;
    Ok(())
}

/// Claude e Codex sem conta; Antigravity conectado, para a faixa Projetos aparecer.
fn agentes(bin: &Path) -> Resultado {
    std::fs::create_dir_all(bin)?;
    escrever(
        bin,
        "claude",
        "#!/bin/sh\n[ \"$1\" = --version ] && echo 9.9.9\nexit 1\n",
    )?;
    escrever(
        bin,
        "codex",
        "#!/bin/sh\n[ \"$1\" = --version ] && echo 0.1\nexit 1\n",
    )?;
    escrever(
        bin,
        "agy",
        "#!/bin/sh\n[ \"$1\" = --version ] && echo 1.5.30\nexit 0\n",
    )
}

fn git(pasta: &Path, args: &[&str]) {
    let ok = std::process::Command::new("git")
        .arg("-C")
        .arg(pasta)
        .args(args)
        .status()
        .is_ok_and(|s| s.success());
    assert!(ok, "git {args:?}");
}

/// alfa (Claude e Codex) e beta (Codex) com remoto git; gama (Claude) sem git.
fn historico(raiz: &Path) -> Resultado {
    let home = raiz.join("home");
    for (nome, url) in [
        ("alfa", Some("https://github.com/exemplo/alfa.git")),
        ("beta", Some("git@github.com:exemplo/beta.git")),
        ("gama", None),
    ] {
        let pasta = raiz.join("projetos").join(nome);
        std::fs::create_dir_all(&pasta)?;
        if let Some(url) = url {
            git(&pasta, &["init", "-q"]);
            git(&pasta, &["remote", "add", "origin", url]);
        }
    }
    let claude = home.join(".claude/projects/p");
    std::fs::create_dir_all(&claude)?;
    let codex = home.join(".codex/sessions/2026/12/13");
    std::fs::create_dir_all(&codex)?;
    for (i, (onde, nome)) in [
        (&claude, "gama"),
        (&codex, "beta"),
        (&claude, "alfa"),
        (&codex, "alfa"),
    ]
    .into_iter()
    .enumerate()
    {
        let cwd = raiz.join("projetos").join(nome);
        // Como na régua: as sessões do Claude têm mensagem; as do Codex, só metadados.
        let linha = if onde == &claude {
            serde_json::json!({"type": "user", "cwd": cwd, "sessionId": format!("s{i}"),
                "message": {"role": "user", "content": format!("olá {nome}")}})
        } else {
            serde_json::json!({"type": "session_meta", "payload": {"cwd": cwd}})
        };
        std::fs::write(
            onde.join(format!("rollout-{i}.jsonl")),
            format!("{linha}\n"),
        )?;
        // A mais recente por último: alfa fica no topo.
        std::thread::sleep(Duration::from_millis(20));
    }
    Ok(())
}

fn harness(raiz: &Path) -> Harness<'static, AppUi<TransporteMemoria>> {
    let mut app = AppUi::new(
        TransporteMemoria::new(true),
        MapaAtalhos::default(),
        Some(raiz.join("atalhos.json")),
    )
    .com_executaveis_de_agentes(raiz.join("bin"))
    .com_historico_de_agentes(raiz.join("home"));
    app.configurar_barra(raiz.join("barra.json"));
    Harness::builder()
        .with_max_steps(8)
        .with_size(egui::vec2(1440., 900.))
        .with_pixels_per_point(1.)
        .build_state(|ctx, app| app.desenhar(ctx), app)
}

fn esperar(h: &mut Harness<'static, AppUi<TransporteMemoria>>, rotulo: &str) {
    let limite = Instant::now() + Duration::from_secs(5);
    while h.query_by_label(rotulo).is_none() {
        assert!(Instant::now() < limite, "não apareceu {rotulo:?}");
        std::thread::sleep(Duration::from_millis(50));
        h.run();
    }
}

fn desabilitado(h: &Harness<'static, AppUi<TransporteMemoria>>, rotulo: &str) -> bool {
    h.get_by_label(rotulo).accesskit_node().is_disabled()
}

/// casca.44: início no Projeto importado, grupo Concluídas com as 2 Threads e toast de 360x46
/// dispensável.
fn conferir_inicio_e_toast(h: &mut Harness<'static, AppUi<TransporteMemoria>>) {
    // Migalhas e início: botão de nova conversa no Projeto, linha sem Projeto e o grupo
    // Concluídas com as 2 Threads importadas (o daemon as grava com um Turno concluído).
    let nova = h.get_by_label("Nova conversa em alfa").rect();
    assert!(
        (nova.min.x - 276.).abs() <= 2. && (nova.min.y - 19.).abs() <= 2.,
        "Nova conversa em alfa em {nova:?}"
    );
    // Título da página "Nova conversa" depois do botão, com separador "/" (14px, y≈15.2).
    let no_cabecalho = h
        .get_all_by_label("Nova conversa")
        .map(|n| n.rect())
        .find(|r| (r.min.x - 346.5).abs() <= 2. && (r.min.y - 15.2).abs() <= 2.);
    assert!(
        no_cabecalho.is_some(),
        "titulo Nova conversa fora de 346.5,15.2"
    );
    assert!(h.query_by_label("/").is_some(), "separador / ausente");
    assert!(h.query_by_label("ou comece sem um Projeto").is_some());
    assert!(h.query_by_label("Concluídas (2)").is_some());
    assert!(h.query_by_label("Importadas (2)").is_none());
    // Toast de 360x46 no canto superior direito, com botão de dispensar.
    let toast = h.get_by_label("Notificação: 2 conversas importadas").rect();
    assert!(
        (toast.width() - 360.).abs() < 1.5 && (toast.height() - 46.).abs() < 1.5,
        "toast {toast:?}"
    );
    assert!(
        (toast.max.x - 1408.).abs() < 1.5 && (toast.min.y - 84.).abs() < 1.5,
        "toast fora do canto {toast:?}"
    );
    // Borda em 37,37,37, como na régua.
    let borda = h.output().shapes.iter().any(|s| match &s.shape {
        egui::Shape::Rect(r) => {
            r.stroke.color == egui::Color32::from_gray(37)
                && (r.rect.size() - toast.size()).length() < 2.
        }
        _ => false,
    });
    assert!(borda, "borda do toast fora de 37,37,37");
    // Texto do toast a 1087,97 (14px); o dispensar é um ícone X sem texto visível.
    let texto = h.get_by_label("2 conversas importadas").rect();
    assert!(
        (texto.min.x - 1087.).abs() <= 2. && (texto.min.y - 97.).abs() <= 2.,
        "texto do toast em {texto:?}"
    );
    let dispensar = h.get_by_label("Dispensar");
    let centro = dispensar.rect().center();
    let x = h.output().shapes.iter().any(|s| match &s.shape {
        egui::Shape::Rect(r) => {
            r.fill == egui::Color32::from_gray(161)
                && (r.rect.size() - egui::vec2(12., 12.)).length() < 0.6
                && r.rect.center().distance(centro) < 1.
        }
        _ => false,
    });
    assert!(x, "X de dispensar não tem 12 px em cinza neutro");
    assert!(
        dispensar.accesskit_node().value().is_none(),
        "Dispensar com texto visível"
    );
    dispensar.click();
    h.run_steps(2);
    assert!(
        h.query_by_label("Notificação: 2 conversas importadas")
            .is_none()
    );
    assert!(h.query_by_label("Concluídas (2)").is_some());
}

/// Reabrir a tela a partir de barra.json: quando o daemon reenvia os Turnos concluídos das
/// Threads salvas, elas voltam a Concluídas (2), sem grupo Importadas.
fn reabrir_com_concluidas(raiz: &Path, salvo: &str) -> Resultado {
    let dados: serde_json::Value = serde_json::from_str(salvo)?;
    let concluidas: Vec<String> = dados["concluidas"]
        .as_array()
        .ok_or("concluidas ausente")?
        .iter()
        .map(|v| v.as_str().map(str::to_owned).ok_or("id inválido"))
        .collect::<Result<_, _>>()?;
    assert_eq!(concluidas.len(), 2, "{salvo}");
    let mut reaberta = harness(raiz);
    reaberta.run();
    for (i, id) in concluidas.iter().enumerate() {
        reaberta
            .state_mut()
            .estado_mut()
            .aplicar_evento(agi_protocolo::Evento {
                seq: agi_protocolo::Sequencia(i as u64 + 1),
                thread: agi_protocolo::ThreadId(id.clone()),
                corpo: agi_protocolo::CorpoEvento::TurnoConcluido,
            });
    }
    reaberta.run();
    assert!(reaberta.query_by_label("Concluídas (2)").is_some());
    assert!(reaberta.query_by_label("Importadas (2)").is_none());
    Ok(())
}

#[test]
fn encontrar_revisar_marcar_e_importar_os_projetos() {
    let raiz = tempfile::tempdir().unwrap();
    agentes(&raiz.path().join("bin")).unwrap();
    historico(raiz.path()).unwrap();
    let mut h = harness(raiz.path());
    h.run();
    esperar(&mut h, "Encontrar meus projetos");
    h.get_by_label("Encontrar meus projetos").click();
    h.run();
    // casca.40: título novo, "Revisar os 3" e só "Iniciar"; a caixa de estatísticas some.
    esperar(&mut h, "Revisar os 3");
    assert!(
        h.query_by_label("Importar Projetos e suas Threads")
            .is_some()
    );
    assert!(
        h.query_by_label("Do seu histórico do Claude Code e do Codex")
            .is_some()
    );
    assert!(h.query_by_label("Encontrar meus projetos").is_none());
    assert!(h.query_by_label("Iniciar").is_some());

    // casca.41: a revisão abre com nada marcado e "Outras pastas" recolhido.
    h.get_by_label("Revisar os 3").click();
    h.run();
    assert!(h.query_by_label("Ocultar").is_some());
    assert!(h.query_by_label("0 de 3 selecionados").is_some());
    assert!(desabilitado(&h, "Desmarcar todos"));
    for nome in ["exemplo/alfa", "exemplo/beta", "Outras pastas"] {
        assert!(h.query_by_label(nome).is_some(), "falta {nome:?}");
    }
    let gama = raiz.path().join("projetos/gama").display().to_string();
    assert!(h.query_by_label(&gama).is_none(), "Outras pastas aberto");

    // casca.42: expandir mostra a pasta sem git e não muda a seleção.
    h.get_by_label("Outras pastas").click();
    h.run();
    assert!(h.query_by_label(&gama).is_some());
    assert!(h.query_by_label("0 de 3 selecionados").is_some());

    // casca.43: "Marcar todos" troca o título e o botão do rodapé.
    h.get_by_label("Marcar todos").click();
    h.run();
    assert!(h.query_by_label("3 de 3 selecionados").is_some());
    assert!(
        h.query_by_label("Importar 3 Projetos e suas Threads")
            .is_some()
    );
    assert!(desabilitado(&h, "Marcar todos"));
    assert!(!desabilitado(&h, "Desmarcar todos"));
    h.get_by_label("exemplo/beta").click();
    h.run();
    assert!(h.query_by_label("2 de 3 selecionados").is_some());
    h.get_by_label("Importar 2 Projetos e começar").click();
    h.run();

    // casca.44: cada sessão com mensagem vira uma Thread pelo daemon, com aviso.
    let importadas: Vec<(String, String, String)> = h
        .state()
        .transporte()
        .comandos_enviados()
        .iter()
        .filter_map(|c| match c {
            agi_protocolo::Comando::ImportarThread {
                destino,
                sessao,
                pedido,
                ..
            } => Some((
                destino.pasta.as_ref()?.file_name()?.to_str()?.to_owned(),
                sessao.clone(),
                pedido.clone(),
            )),
            _ => None,
        })
        .collect();
    assert_eq!(
        importadas,
        [
            ("alfa".to_owned(), "s2".to_owned(), "olá alfa".to_owned()),
            ("gama".to_owned(), "s0".to_owned(), "olá gama".to_owned()),
        ]
    );
    // A primeira tela some e o app abre no Projeto mais recente.
    assert!(h.query_by_label("Revisar os 3").is_none());
    assert!(h.query_by_label("Ocultar").is_none());
    assert!(
        h.query_all_by_label("alfa").next().is_some(),
        "Projeto alfa ausente"
    );
    conferir_inicio_e_toast(&mut h);
    // Os Projetos importados ficam salvos com a barra lateral; o desmarcado, não.
    let salvo = std::fs::read_to_string(raiz.path().join("barra.json")).unwrap();
    let projetos = raiz.path().join("projetos");
    for (nome, importado) in [("alfa", true), ("gama", true), ("beta", false)] {
        let caminho = serde_json::to_string(&projetos.join(nome)).unwrap();
        assert_eq!(salvo.contains(&caminho), importado, "{nome} em {salvo}");
    }
    reabrir_com_concluidas(raiz.path(), &salvo).unwrap();
}

#[test]
fn sem_historico_a_faixa_projetos_some() {
    let raiz = tempfile::tempdir().unwrap();
    agentes(&raiz.path().join("bin")).unwrap();
    let mut h = harness(raiz.path());
    h.run();
    esperar(&mut h, "Encontrar meus projetos");
    h.get_by_label("Encontrar meus projetos").click();
    let limite = Instant::now() + Duration::from_secs(5);
    while h.query_by_label("Projetos").is_some() {
        assert!(Instant::now() < limite, "a faixa Projetos não sumiu");
        std::thread::sleep(Duration::from_millis(50));
        h.run();
    }
    // casca.45: sobra só "Iniciar", habilitado.
    assert!(h.query_by_label("Encontrar meus projetos").is_none());
    assert!(!desabilitado(&h, "Iniciar"));
}
