//! Seam: `Publicador` e `Assinatura`, sem socket.
#![expect(
    clippy::expect_used,
    reason = "apoio de teste fora de #[test]; falhar com mensagem é o desejado"
)]

use std::time::Duration;

use agi_daemon::diario::Diario;
use agi_daemon::publicador::{Assinatura, Publicador};
use agi_protocolo::{CorpoEvento, Evento, Sequencia, ThreadId};

fn thread() -> ThreadId {
    ThreadId("t1".into())
}

fn texto(t: &str) -> CorpoEvento {
    CorpoEvento::TextoParcial { texto: t.into() }
}

fn evento(seq: u64, corpo: CorpoEvento) -> Evento {
    Evento {
        seq: Sequencia(seq),
        thread: thread(),
        corpo,
    }
}

async fn proximo(a: &mut Assinatura) -> Option<Evento> {
    tokio::time::timeout(Duration::from_secs(5), a.proximo())
        .await
        .expect("a assinatura não pode ficar presa")
        .expect("replay do diário")
}

#[tokio::test]
async fn sem_publicador_a_assinatura_entrega_historico_e_canal_estourado_e_termina() {
    let publicador =
        Publicador::com_capacidade(Diario::em_memoria().expect("diário em memória"), 1);
    publicador
        .anexar(thread(), texto("histórico"))
        .await
        .expect("anexa");
    let mut assinatura = publicador.assinar(Sequencia(0)).await.expect("assina");
    // Três eventos num canal de 1: dois são descartados (Lagged).
    for t in ["a", "b", "c"] {
        publicador.anexar(thread(), texto(t)).await.expect("anexa");
    }

    drop(publicador);

    let mut recebidos = Vec::new();
    while let Some(ev) = proximo(&mut assinatura).await {
        recebidos.push(ev);
    }
    assert_eq!(
        recebidos,
        vec![
            evento(1, texto("histórico")),
            evento(2, texto("a")),
            evento(3, texto("b")),
            evento(4, texto("c")),
        ]
    );
}

#[tokio::test]
async fn lagged_com_publicador_vivo_repoe_e_continua_assinando() {
    let publicador =
        Publicador::com_capacidade(Diario::em_memoria().expect("diário em memória"), 1);
    let mut assinatura = publicador.assinar(Sequencia(0)).await.expect("assina");
    for t in ["a", "b", "c", "d", "e"] {
        publicador.anexar(thread(), texto(t)).await.expect("anexa");
    }

    for (seq, t) in [(1, "a"), (2, "b"), (3, "c"), (4, "d"), (5, "e")] {
        assert_eq!(proximo(&mut assinatura).await, Some(evento(seq, texto(t))));
    }
    publicador
        .anexar(thread(), texto("depois"))
        .await
        .expect("anexa");

    assert_eq!(
        proximo(&mut assinatura).await,
        Some(evento(6, texto("depois")))
    );
}

#[tokio::test]
async fn canal_estourado_e_publicador_descartado_ainda_entregam_tudo_e_terminam() {
    let publicador =
        Publicador::com_capacidade(Diario::em_memoria().expect("diário em memória"), 1);
    let mut assinatura = publicador.assinar(Sequencia(0)).await.expect("assina");
    publicador
        .anexar(thread(), texto("um"))
        .await
        .expect("anexa");
    publicador
        .anexar(thread(), texto("dois"))
        .await
        .expect("anexa");

    drop(publicador);

    assert_eq!(proximo(&mut assinatura).await, Some(evento(1, texto("um"))));
    assert_eq!(
        proximo(&mut assinatura).await,
        Some(evento(2, texto("dois")))
    );
    assert_eq!(proximo(&mut assinatura).await, None);
}

#[tokio::test]
async fn informa_se_ha_assinantes_ativos() {
    let publicador =
        Publicador::com_capacidade(Diario::em_memoria().expect("diário em memória"), 1);
    assert!(!publicador.tem_assinantes());

    let assinatura = publicador.assinar(Sequencia(0)).await.expect("assina");
    assert!(publicador.tem_assinantes());

    drop(assinatura);
    assert!(!publicador.tem_assinantes());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn produtores_concorrentes_entregam_a_mesma_ordem_a_todos_os_assinantes() {
    let p = Publicador::com_capacidade(Diario::em_memoria().expect("diário"), 2);
    let mut a = p.assinar(Sequencia(0)).await.expect("assinatura");
    let mut b = p.assinar(Sequencia(0)).await.expect("assinatura");
    let mut produtores = tokio::task::JoinSet::new();
    for i in 0..4 {
        let publicador = p.clone();
        produtores.spawn(async move {
            for j in 0..16 {
                publicador
                    .anexar(thread(), texto(&format!("{i}/{j}")))
                    .await
                    .expect("commit");
            }
        });
    }
    while let Some(resultado) = produtores.join_next().await {
        resultado.expect("produtor");
    }
    let historico = p.historico().await.expect("replay");
    assert_eq!(historico.len(), 64);
    drop(p);
    for esperado in historico {
        assert_eq!(proximo(&mut a).await.as_ref(), Some(&esperado));
        assert_eq!(proximo(&mut b).await.as_ref(), Some(&esperado));
    }
    assert_eq!(proximo(&mut a).await, None);
    assert_eq!(proximo(&mut b).await, None);
}
