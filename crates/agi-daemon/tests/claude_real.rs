//! E2E real do adaptador Claude: dirige o `claude` CLI instalado (com conta e
//! rede) pelo mesmo caminho do daemon. Ignorado por padrão; rode com
//!
//! ```sh
//! AGI_E2E_REAL=1 cargo test -p agi-daemon --test claude_real -- --ignored --test-threads=1
//! ```
//!
//! `AGI_CLAUDE_MODELO` troca o **Modelo** (padrão `haiku`, o mais barato).
#![expect(
    clippy::expect_used,
    reason = "auxiliares de teste fora de #[test]; falhar com mensagem é o desejado"
)]

mod comum;

use std::path::Path;
use std::time::Duration;

use agi_daemon::provedor::claude::Claude;
use agi_daemon::provedor::{EventoProvedor, PedidoTurno, Provedor, Turno};
use agi_protocolo::{AprovacaoId, Decisao};
use comum::DirTemp;

const PRAZO_EVENTO: Duration = Duration::from_secs(120);

fn habilitado() -> bool {
    if std::env::var_os("AGI_E2E_REAL").is_some() {
        return true;
    }
    eprintln!("AGI_E2E_REAL ausente: E2E real pulado");
    false
}

fn provedor() -> Claude {
    let modelo = std::env::var("AGI_CLAUDE_MODELO").unwrap_or_else(|_| "haiku".into());
    Claude::padrao().com_modelo(modelo)
}

fn iniciar(projeto: &Path, texto: &str) -> Turno {
    provedor()
        .iniciar_turno(PedidoTurno {
            permissao: agi_protocolo::Permissao::Padrao,
            anexos: Vec::new(),
            projeto: projeto.to_path_buf(),
            texto: texto.into(),
            sessao: None,
            modelo: Some(std::env::var("AGI_CLAUDE_MODELO").unwrap_or_else(|_| "haiku".into())),
            esforco: None,
        })
        .expect("inicia o claude real")
}

async fn proximo(turno: &mut Turno) -> Option<EventoProvedor> {
    tokio::time::timeout(PRAZO_EVENTO, turno.proximo())
        .await
        .expect("evento do claude real dentro do prazo")
}

/// Consome eventos decidindo cada aprovação com `decisao`; devolve todos os
/// eventos e as ferramentas que pediram aprovação.
async fn dirigir(turno: &mut Turno, decisao: Decisao) -> (Vec<EventoProvedor>, Vec<String>) {
    let mut eventos = Vec::new();
    let mut ferramentas = Vec::new();
    while let Some(ev) = proximo(turno).await {
        if let EventoProvedor::AprovacaoPendente {
            aprovacao,
            ferramenta,
            ..
        } = &ev
        {
            ferramentas.push(ferramenta.clone());
            decidir(turno, aprovacao, decisao.clone()).await;
        }
        eventos.push(ev);
    }
    (eventos, ferramentas)
}

async fn decidir(turno: &Turno, aprovacao: &AprovacaoId, decisao: Decisao) {
    turno
        .decidir(aprovacao, decisao)
        .await
        .expect("decisão entregue ao claude real");
}

fn texto(eventos: &[EventoProvedor]) -> String {
    eventos
        .iter()
        .filter_map(|e| match e {
            EventoProvedor::TextoParcial(t) => Some(t.as_str()),
            _ => None,
        })
        .collect()
}

fn ultimo(eventos: &[EventoProvedor]) -> &EventoProvedor {
    eventos.last().expect("ao menos o evento final")
}

#[tokio::test]
#[ignore = "E2E real: requer claude CLI autenticado e rede (AGI_E2E_REAL=1)"]
async fn real_texto_simples_streaming_sessao_e_uso() {
    if !habilitado() {
        return;
    }
    let dir = DirTemp::novo();
    let mut turno = iniciar(
        &dir.caminho("."),
        "Responda exatamente com a palavra PINGUIM e nada mais. Não use ferramentas.",
    );
    let (eventos, ferramentas) = dirigir(&mut turno, Decisao::Recusar).await;

    assert!(ferramentas.is_empty(), "{ferramentas:?}");
    assert!(
        matches!(eventos.first(), Some(EventoProvedor::SessaoIdentificada(_))),
        "{eventos:?}"
    );
    assert!(texto(&eventos).contains("PINGUIM"), "{eventos:?}");
    assert!(
        eventos.iter().any(|e| matches!(e, EventoProvedor::Uso(_))),
        "{eventos:?}"
    );
    assert_eq!(ultimo(&eventos), &EventoProvedor::TurnoConcluido);
}

const PEDIDO_ESCRITA: &str = "Use a ferramenta Write para criar o arquivo prova.txt \
no diretório atual com o conteúdo exato `ok-agi`. Não use nenhuma outra ferramenta. \
Se a ferramenta for recusada, apenas responda RECUSADO.";

#[tokio::test]
#[ignore = "E2E real: requer claude CLI autenticado e rede (AGI_E2E_REAL=1)"]
async fn real_aprovar_write_cria_arquivo() {
    if !habilitado() {
        return;
    }
    let dir = DirTemp::novo();
    let mut turno = iniciar(&dir.caminho("."), PEDIDO_ESCRITA);
    let (eventos, ferramentas) = dirigir(&mut turno, Decisao::Aprovar).await;

    assert!(ferramentas.iter().any(|f| f == "Write"), "{ferramentas:?}");
    assert_eq!(ultimo(&eventos), &EventoProvedor::TurnoConcluido);
    let conteudo = std::fs::read_to_string(dir.caminho("prova.txt")).expect("arquivo criado");
    assert_eq!(conteudo.trim(), "ok-agi");
}

#[tokio::test]
#[ignore = "E2E real: requer claude CLI autenticado e rede (AGI_E2E_REAL=1)"]
async fn real_recusar_write_nao_cria_arquivo() {
    if !habilitado() {
        return;
    }
    let dir = DirTemp::novo();
    let mut turno = iniciar(&dir.caminho("."), PEDIDO_ESCRITA);
    let (eventos, ferramentas) = dirigir(&mut turno, Decisao::Recusar).await;

    assert!(ferramentas.iter().any(|f| f == "Write"), "{ferramentas:?}");
    assert!(
        matches!(
            ultimo(&eventos),
            EventoProvedor::TurnoConcluido | EventoProvedor::TurnoFalhou { .. }
        ),
        "{eventos:?}"
    );
    assert!(
        !dir.caminho("prova.txt").exists(),
        "recusa teve efeito no disco"
    );
}

#[tokio::test]
#[ignore = "E2E real: requer claude CLI autenticado e rede (AGI_E2E_REAL=1)"]
async fn real_interromper_durante_aprovacao_libera_turno_sem_efeito() {
    if !habilitado() {
        return;
    }
    let dir = DirTemp::novo();
    let mut turno = iniciar(&dir.caminho("."), PEDIDO_ESCRITA);
    let mut eventos = Vec::new();
    while let Some(ev) = proximo(&mut turno).await {
        let pendente = matches!(ev, EventoProvedor::AprovacaoPendente { .. });
        eventos.push(ev);
        if pendente {
            turno.interromper().await.expect("interrompe");
        }
    }

    assert!(
        eventos
            .iter()
            .any(|e| matches!(e, EventoProvedor::AprovacaoCancelada { .. })),
        "{eventos:?}"
    );
    assert_eq!(ultimo(&eventos), &EventoProvedor::TurnoInterrompido);
    assert!(
        !dir.caminho("prova.txt").exists(),
        "interrupção teve efeito"
    );
}
