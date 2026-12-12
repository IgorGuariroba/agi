#![no_main]

use agi_protocolo::{Comando, CorpoEvento, Evento, RespostaHarness, codificar, decodificar};
use libfuzzer_sys::fuzz_target;

fn validar_evento_recodificado(original: &Evento, volta: &Evento) {
    assert_eq!(volta.seq, original.seq);
    assert_eq!(volta.thread, original.thread);
    match (&original.corpo, &volta.corpo) {
        (
            CorpoEvento::AprovacaoPendente {
                aprovacao: a_id,
                ferramenta: a_ferr,
                ..
            },
            CorpoEvento::AprovacaoPendente {
                aprovacao: b_id,
                ferramenta: b_ferr,
                ..
            },
        ) => {
            // Valores `serde_json::Value` com floats podem variar em 1 ULP no roundtrip.
            assert_eq!(a_id, b_id);
            assert_eq!(a_ferr, b_ferr);
        }
        _ => assert_eq!(original.corpo, volta.corpo),
    }
}

fuzz_target!(|dados: &[u8]| {
    let Ok(texto) = std::str::from_utf8(dados) else {
        return;
    };

    if let Ok(cmd) = decodificar::<Comando>(texto) {
        let linha = codificar(&cmd).expect("comando decodificado precisa codificar");
        assert!(linha.ends_with('\n'));
        assert_eq!(linha.matches('\n').count(), 1);
        let volta: Comando = decodificar(&linha).expect("linha recodificada precisa decodificar");
        assert_eq!(cmd, volta);
    }

    if let Ok(ev) = decodificar::<Evento>(texto) {
        let linha = codificar(&ev).expect("evento decodificado precisa codificar");
        assert!(linha.ends_with('\n'));
        assert_eq!(linha.matches('\n').count(), 1);
        let volta: Evento = decodificar(&linha).expect("evento recodificado precisa decodificar");
        validar_evento_recodificado(&ev, &volta);
    }

    if let Ok(resp) = decodificar::<RespostaHarness>(texto) {
        let linha = codificar(&resp).expect("resposta decodificada precisa codificar");
        assert!(linha.ends_with('\n'));
        assert_eq!(linha.matches('\n').count(), 1);
        let volta: RespostaHarness =
            decodificar(&linha).expect("resposta recodificada precisa decodificar");
        assert_eq!(resp, volta);
    }
});
