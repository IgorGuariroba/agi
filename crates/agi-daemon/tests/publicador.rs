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
}

#[tokio::test]
async fn sem_publicador_a_assinatura_entrega_o_restante_e_termina() {
    let publicador = Publicador::new(Diario::new());
    publicador
        .anexar(thread(), texto("histórico"))
        .await
        .expect("anexa");
    let mut assinatura = publicador.assinar(Sequencia(0)).await;
    publicador
        .anexar(thread(), texto("no canal"))
        .await
        .expect("anexa");

    drop(publicador);

    assert_eq!(
        proximo(&mut assinatura).await,
        Some(evento(1, texto("histórico")))
    );
    assert_eq!(
        proximo(&mut assinatura).await,
        Some(evento(2, texto("no canal")))
    );
    assert_eq!(proximo(&mut assinatura).await, None);
}
