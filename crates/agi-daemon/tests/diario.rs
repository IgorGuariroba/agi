//! Seam: API pública do `Diario` (ADR 0010): sequência sem lacuna, replay e
//! decisão idempotente de Aprovação pendente.

use agi_daemon::diario::{Diario, ErroDecisao, Resultado};
use agi_protocolo::{AprovacaoId, ComandoId, CorpoEvento, Decisao, Evento, Sequencia, ThreadId};

fn thread() -> ThreadId {
    ThreadId("t1".into())
}

fn texto(t: &str) -> CorpoEvento {
    CorpoEvento::TextoParcial { texto: t.into() }
}

fn pendente(aprovacao: &str) -> CorpoEvento {
    CorpoEvento::AprovacaoPendente {
        aprovacao: AprovacaoId(aprovacao.into()),
        ferramenta: "Write".into(),
        entrada: serde_json::json!({"file_path": "teste.txt"}),
    }
}

fn decidida(aprovacao: &str, comando: &str, decisao: Decisao) -> CorpoEvento {
    CorpoEvento::AprovacaoDecidida {
        aprovacao: AprovacaoId(aprovacao.into()),
        comando: ComandoId(comando.into()),
        decisao,
    }
}

fn cmd(id: &str) -> ComandoId {
    ComandoId(id.into())
}

fn apr(id: &str) -> AprovacaoId {
    AprovacaoId(id.into())
}

fn evento(seq: u64, corpo: CorpoEvento) -> Evento {
    Evento {
        seq: Sequencia(seq),
        thread: thread(),
        corpo,
    }
}

#[test]
fn replay_desde_zero_devolve_todos_em_ordem() {
    let mut diario = Diario::new();
    diario.anexar(thread(), CorpoEvento::TurnoIniciado);
    diario.anexar(thread(), texto("olá"));
    diario.anexar(thread(), CorpoEvento::TurnoConcluido);

    assert_eq!(
        diario.desde(Sequencia(0)),
        vec![
            evento(1, CorpoEvento::TurnoIniciado),
            evento(2, texto("olá")),
            evento(3, CorpoEvento::TurnoConcluido),
        ]
    );
}

#[test]
fn replay_parcial_nao_tem_lacuna_nem_duplicata() {
    let mut diario = Diario::new();
    diario.anexar(thread(), CorpoEvento::TurnoIniciado);
    diario.anexar(thread(), texto("a"));
    diario.anexar(thread(), texto("b"));

    assert_eq!(
        diario.desde(Sequencia(1)),
        vec![evento(2, texto("a")), evento(3, texto("b"))]
    );

    let quarta = diario.anexar(thread(), CorpoEvento::TurnoConcluido);

    assert_eq!(quarta, Sequencia(4));
    assert_eq!(
        diario.desde(Sequencia(3)),
        vec![evento(4, CorpoEvento::TurnoConcluido)]
    );
}

#[test]
fn reenviar_a_decisao_gera_um_unico_registro() {
    let mut diario = Diario::new();
    diario.anexar(thread(), CorpoEvento::TurnoIniciado);
    diario.anexar(thread(), pendente("a1"));

    let primeira = diario.decidir(cmd("c1"), &apr("a1"), Decisao::Aprovar);
    let reenvio = diario.decidir(cmd("c1"), &apr("a1"), Decisao::Aprovar);

    assert_eq!(primeira, Ok(Resultado::Registrada(Sequencia(3))));
    assert_eq!(reenvio, Ok(Resultado::Repetida));
    assert_eq!(
        diario.desde(Sequencia(2)),
        vec![evento(3, decidida("a1", "c1", Decisao::Aprovar))]
    );
}

#[test]
fn decisao_posterior_nao_troca_a_primeira() {
    let mut diario = Diario::new();
    diario.anexar(thread(), pendente("a1"));
    diario
        .decidir(cmd("c1"), &apr("a1"), Decisao::Aprovar)
        .expect("conhecida");

    let outra = diario.decidir(cmd("c2"), &apr("a1"), Decisao::Recusar);

    assert_eq!(outra, Ok(Resultado::Repetida));
    assert_eq!(
        diario.desde(Sequencia(1)),
        vec![evento(2, decidida("a1", "c1", Decisao::Aprovar))]
    );
}

#[test]
fn decidir_aprovacao_desconhecida_e_erro_sem_evento() {
    let mut diario = Diario::new();
    diario.anexar(thread(), CorpoEvento::TurnoIniciado);

    let r = diario.decidir(cmd("c1"), &apr("nunca-vista"), Decisao::Aprovar);

    assert_eq!(r, Err(ErroDecisao::AprovacaoDesconhecida));
    assert_eq!(diario.desde(Sequencia(1)), vec![]);
}

#[test]
fn chamada_recriada_no_resume_exige_nova_decisao() {
    let mut diario = Diario::new();
    diario.anexar(thread(), pendente("a1"));
    diario
        .decidir(cmd("c1"), &apr("a1"), Decisao::Aprovar)
        .expect("conhecida");
    // Após `--resume`, o CLI recria a mesma chamada (mesmos argumentos) com id novo.
    diario.anexar(thread(), pendente("a2"));

    let nova = diario.decidir(cmd("c2"), &apr("a2"), Decisao::Recusar);

    assert_eq!(nova, Ok(Resultado::Registrada(Sequencia(4))));
    assert_eq!(
        diario.desde(Sequencia(3)),
        vec![evento(4, decidida("a2", "c2", Decisao::Recusar))]
    );
}

#[test]
fn reanunciar_aprovacao_ja_decidida_nao_reabre_a_decisao() {
    let mut diario = Diario::new();
    diario.anexar(thread(), pendente("a1"));
    diario
        .decidir(cmd("c1"), &apr("a1"), Decisao::Aprovar)
        .expect("conhecida");
    diario.anexar(thread(), pendente("a1"));

    let depois = diario.decidir(cmd("c2"), &apr("a1"), Decisao::Recusar);

    assert_eq!(depois, Ok(Resultado::Repetida));
}
