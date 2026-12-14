use super::{Agente, Seletor, egui};
use crate::tela::projetos::executar;
use std::io::Write;
use std::process::{Command, Stdio};

pub(super) type Catalogo = std::collections::HashMap<String, String>;

// O alias enviado ao agente permanece o mesmo. Apenas o nome vem do SDK.
fn nomes(saida: &[u8]) -> Catalogo {
    saida
        .split(|&b| b == b'\n')
        .filter_map(|linha| serde_json::from_slice::<serde_json::Value>(linha).ok())
        .find_map(|evento| {
            let resposta = &evento["response"];
            if evento["type"] != "control_response" || resposta["request_id"] != "catalogo" {
                return None;
            }
            Some(
                resposta["response"]["models"]
                    .as_array()?
                    .iter()
                    .filter_map(|m| {
                        let nome = m["displayName"].as_str()?.trim();
                        (!nome.is_empty())
                            .then_some((m["value"].as_str()?.to_owned(), nome.to_owned()))
                    })
                    .collect(),
            )
        })
        .unwrap_or_default()
}

fn consultar() -> std::io::Result<Catalogo> {
    let mut cli = Command::new("timeout")
        .args([
            "-k",
            "1s",
            "10s",
            "claude",
            "-p",
            "--input-format",
            "stream-json",
            "--output-format",
            "stream-json",
            "--verbose",
            "--no-session-persistence",
            "--strict-mcp-config",
            "--disable-slash-commands",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    if let Some(mut entrada) = cli.stdin.take() {
        let _ = writeln!(
            entrada,
            r#"{{"type":"control_request","request_id":"catalogo","request":{{"subtype":"initialize"}}}}"#
        );
    }
    Ok(nomes(&cli.wait_with_output()?.stdout))
}

impl Seletor {
    pub(in crate::tela) fn consultar_claude(&mut self, ctx: &egui::Context) {
        self.consulta_claude = Some(executar(ctx, || consultar().unwrap_or_default()));
    }
    pub(in crate::tela) fn atualizar_claude(&mut self) {
        let Some(dados) = self
            .consulta_claude
            .as_ref()
            .and_then(|rx| rx.try_recv().ok())
        else {
            return;
        };
        self.consulta_claude = None;
        for m in &mut self.modelos {
            if m.agente == Agente::Claude
                && let Some(nome) = dados.get(&m.id)
            {
                m.nome = format!("Claude {}", nome.trim_start_matches("Claude "));
            }
        }
    }
}

#[test]
fn versao_do_alias_no_compositor_preserva_id() {
    let dados=nomes(br#"{"type":"system"}
{"type":"control_response","response":{"request_id":"catalogo","response":{"models":[{"value":"haiku","displayName":"Haiku 5.5"},{"value":"claude-haiku-4-5","displayName":"Haiku 4.5"}]}}}"#);
    let mut s = Seletor::novo(None);
    let (tx, rx) = std::sync::mpsc::channel();
    tx.send(dados).expect("catálogo");
    s.consulta_claude = Some(rx);
    s.atualizar_claude();
    let m = s.modelos.iter().find(|m| m.id == "haiku").expect("alias");
    assert_eq!(m.curto(), "Haiku 5.5");
    assert_eq!(m.nome, "Claude Haiku 5.5");
}
