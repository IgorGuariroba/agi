//! Ler em voz alta: o botão só existe com provedor ativo e o modelo local Piper é baixado de
//! verdade (aqui com `uv` e `curl` falsos numa pasta temporária, sem rede).
#![allow(
    clippy::unwrap_used,
    reason = "Auxiliares de teste: falhar com panic é o comportamento esperado."
)]

use std::os::unix::fs::PermissionsExt as _;
use std::path::Path;
use std::time::{Duration, Instant};

use agi_protocolo::{CorpoEvento, Evento, Sequencia, ThreadId};
use agi_ui::atalhos::MapaAtalhos;
use agi_ui::tela::AppUi;
use agi_ui::transporte::TransporteMemoria;
use eframe::egui;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable as _;

type H = Harness<'static, AppUi<TransporteMemoria>>;

fn escrever(pasta: &Path, nome: &str, script: &str) {
    let caminho = pasta.join(nome);
    std::fs::write(&caminho, script).unwrap();
    std::fs::set_permissions(&caminho, std::fs::Permissions::from_mode(0o755)).unwrap();
}

/// `uv venv <pasta>` cria o venv; `uv pip install --python <venv>/bin/python piper-tts` cria o
/// `piper`; `curl ... -o <arquivo> <url>` grava o arquivo. Cada chamada fica em `chamadas.log`.
fn executaveis_falsos(bin: &Path, uv_falha: bool) {
    std::fs::create_dir_all(bin).unwrap();
    let log = bin.join("chamadas.log");
    let uv = if uv_falha {
        "echo 'sem rede para o PyPI' >&2\nexit 1\n".to_owned()
    } else {
        "case \"$1\" in\n\
         venv) mkdir -p \"$2/bin\" && : > \"$2/bin/python\" && chmod +x \"$2/bin/python\";;\n\
         pip) d=$(dirname \"$4\"); : > \"$d/piper\"; chmod +x \"$d/piper\";;\n\
         esac\n"
            .to_owned()
    };
    escrever(
        bin,
        "uv",
        &format!("#!/bin/sh\necho \"uv $*\" >> '{}'\n{uv}", log.display()),
    );
    escrever(
        bin,
        "curl",
        &format!(
            "#!/bin/sh\necho \"curl $*\" >> '{}'\nwhile [ $# -gt 1 ]; do\n\
             [ \"$1\" = -o ] && saida=$2\nshift\ndone\nsleep 0.2\necho dados > \"$saida\"\n",
            log.display()
        ),
    );
}

fn evento(seq: u64, corpo: CorpoEvento) -> Evento {
    Evento {
        seq: Sequencia(seq),
        thread: ThreadId("t1".into()),
        corpo,
    }
}

/// App com `dispositivo.json` `{"voz":{"provedor": <provedor>}}` e uma resposta concluída.
fn harness(pasta: &Path, provedor: &str, uv_falha: bool) -> H {
    let config = pasta.join("config");
    std::fs::create_dir_all(&config).unwrap();
    std::fs::write(
        config.join("dispositivo.json"),
        format!("{{\"voz\":{{\"provedor\":\"{provedor}\"}}}}"),
    )
    .unwrap();
    executaveis_falsos(&pasta.join("bin"), uv_falha);
    let app = AppUi::new(
        TransporteMemoria::new(true),
        MapaAtalhos::default(),
        Some(config.join("atalhos.json")),
    )
    .com_voz_local(pasta.join("voz"), Some(pasta.join("bin")));
    let mut h = Harness::builder()
        .with_max_steps(8)
        .with_size(egui::vec2(1120., 720.))
        .build_state(|ctx, app| app.desenhar(ctx), app);
    for (i, corpo) in [
        CorpoEvento::TurnoIniciado,
        CorpoEvento::TextoParcial {
            texto: "resposta".into(),
        },
        CorpoEvento::TurnoConcluido,
    ]
    .into_iter()
    .enumerate()
    {
        h.state_mut()
            .transporte_mut()
            .empurrar_evento(evento(i as u64 + 1, corpo));
    }
    h.run();
    h
}

fn esperar(h: &mut H, rotulo: &str) {
    let limite = Instant::now() + Duration::from_secs(5);
    loop {
        let _ = h.run_ok();
        if h.query_by_label(rotulo).is_some() {
            return;
        }
        assert!(Instant::now() < limite, "não apareceu: {rotulo}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn abrir_voz(h: &mut H) {
    h.get_by_label("Configurações").click();
    h.run_steps(5);
    h.get_by_label("Voz").click();
    h.run_steps(5);
}

#[test]
fn botao_de_ouvir_some_com_provedor_desativado() {
    let pasta = tempfile::tempdir().unwrap();
    let h = harness(pasta.path(), "Desativado", false);
    assert!(h.query_by_label("Copiar mensagem").is_some());
    assert!(h.query_by_label("Ler em voz alta").is_none());
}

#[test]
fn botao_de_ouvir_aparece_com_piper() {
    let pasta = tempfile::tempdir().unwrap();
    let h = harness(pasta.path(), "Piper", false);
    assert!(h.query_by_label("Ler em voz alta").is_some());
}

#[test]
fn ouvir_sem_modelo_baixado_leva_ao_botao_baixar() {
    let pasta = tempfile::tempdir().unwrap();
    let mut h = harness(pasta.path(), "Piper", false);
    h.get_by_label("Ler em voz alta").click();
    h.run_steps(5);
    assert!(h.query_by_label("Baixar").is_some());
    assert!(
        h.query_by_label_contains("Baixado uma vez nesta máquina")
            .is_some()
    );
}

#[test]
fn baixar_instala_o_venv_e_o_modelo_e_chega_a_baixado() {
    let pasta = tempfile::tempdir().unwrap();
    let mut h = harness(pasta.path(), "Piper", false);
    abrir_voz(&mut h);
    assert!(h.query_by_label_contains("Uma voz em português").is_some());
    h.get_by_label("Baixar").click();
    esperar(&mut h, "Baixado");
    assert!(h.query_by_label("Baixar").is_none());

    let voz = pasta.path().join("voz");
    assert!(voz.join("venv/bin/piper").is_file());
    assert!(voz.join("pt_BR-faber-medium.onnx").is_file());
    assert!(voz.join("pt_BR-faber-medium.onnx.json").is_file());
    let log = std::fs::read_to_string(pasta.path().join("bin/chamadas.log")).unwrap();
    assert!(log.contains(&format!("uv venv {}", voz.join("venv").display())));
    assert!(log.contains("uv pip install --python"));
    assert!(log.contains("piper-tts"));
    assert!(log.contains(
        "https://huggingface.co/rhasspy/piper-voices/resolve/main/pt/pt_BR/faber/medium/pt_BR-faber-medium.onnx.json"
    ));
    // Instalado, o botão de ouvir da resposta não leva mais às Configurações.
    assert!(!voz.join("pt_BR-faber-medium.onnx.part").exists());
}

#[test]
fn falha_na_instalacao_aparece_na_tela_e_permite_tentar_de_novo() {
    let pasta = tempfile::tempdir().unwrap();
    let mut h = harness(pasta.path(), "Piper", true);
    abrir_voz(&mut h);
    h.get_by_label("Baixar").click();
    esperar(&mut h, "A instalação falhou em uv: sem rede para o PyPI");
    assert!(h.query_by_label("Baixar").is_some());
    assert!(!pasta.path().join("voz/venv/bin/piper").exists());
}

#[test]
fn falha_do_piper_mostra_o_motivo_no_aviso() {
    let pasta = tempfile::tempdir().unwrap();
    let mut h = harness(pasta.path(), "Piper", false);
    let voz = pasta.path().join("voz");
    std::fs::create_dir_all(voz.join("venv/bin")).unwrap();
    escrever(
        &voz.join("venv/bin"),
        "piper",
        "#!/bin/sh\necho 'modelo corrompido' >&2\nexit 3\n",
    );
    for nome in ["pt_BR-faber-medium.onnx", "pt_BR-faber-medium.onnx.json"] {
        std::fs::write(voz.join(nome), "x").unwrap();
    }
    h.get_by_label("Ler em voz alta").click();
    esperar(
        &mut h,
        "Falha na leitura: O Piper falhou: modelo corrompido. Confira o provedor em Configurações > Voz e o mpv.",
    );
}
