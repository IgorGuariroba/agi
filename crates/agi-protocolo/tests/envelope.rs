//! Seam: API pública de codificação do protocolo (ADR 0010).

use agi_protocolo::{
    AprovacaoId, Comando, ComandoId, CorpoEvento, Decisao, ErroProtocolo, Evento, Sequencia,
    ThreadId, codificar, decodificar,
};

#[test]
fn decisao_codifica_com_envelope_versionado_em_uma_linha() {
    let cmd = Comando::Decidir {
        comando: ComandoId("c1".into()),
        aprovacao: AprovacaoId("a1".into()),
        decisao: Decisao::Aprovar,
    };

    // Valor literal: a fonte de verdade é o contrato, não o próprio serializador.
    assert_eq!(
        codificar(&cmd).expect("codifica"),
        "{\"v\":1,\"dados\":{\"tipo\":\"decidir\",\"comando\":\"c1\",\"aprovacao\":\"a1\",\"decisao\":\"aprovar\"}}\n"
    );
}

#[test]
fn ida_e_volta_preserva_o_comando() {
    let cmd = Comando::Assinar {
        desde: Sequencia(5),
    };
    let linha = codificar(&cmd).expect("codifica");

    let volta: Comando = decodificar(&linha).expect("linha válida");

    assert!(matches!(
        volta,
        Comando::Assinar {
            desde: Sequencia(5)
        }
    ));
}

#[test]
fn evento_ida_e_volta_com_sequencia() {
    let ev = Evento {
        seq: Sequencia(9),
        thread: ThreadId("t1".into()),
        corpo: CorpoEvento::TextoParcial {
            texto: "olá".into(),
        },
    };
    let linha = codificar(&ev).expect("codifica");
    assert_eq!(linha.matches('\n').count(), 1, "uma quebra, no fim");

    let volta: Evento = decodificar(&linha).expect("linha válida");

    assert_eq!(volta.seq, Sequencia(9));
    assert_eq!(volta.thread, ThreadId("t1".into()));
    assert!(matches!(volta.corpo, CorpoEvento::TextoParcial { ref texto } if texto == "olá"));
}

#[test]
fn recusa_versao_que_nao_conhece() {
    let linha = "{\"v\":2,\"dados\":{\"tipo\":\"assinar\",\"desde\":0}}";

    let r: Result<Comando, _> = decodificar(linha);

    assert!(matches!(
        r,
        Err(ErroProtocolo::VersaoIncompativel { recebida: 2 })
    ));
}

#[test]
fn recusa_linha_que_nao_e_json() {
    let r: Result<Comando, _> = decodificar("{isto não é json");

    assert!(matches!(r, Err(ErroProtocolo::Json(_))));
}
