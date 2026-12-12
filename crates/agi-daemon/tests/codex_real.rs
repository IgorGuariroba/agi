//! Teste opcional com o Codex instalado e autenticado.
mod comum;
use agi_daemon::provedor::{EventoProvedor, PedidoTurno, Provedor, codex::Codex};
use std::time::Duration;
#[tokio::test]
#[ignore = "requer conta e rede"]
async fn conversa_e_retoma_sessao_real() {
    let dir = comum::DirTemp::novo();
    let mut sessao = None;
    for texto in [
        "Responda somente AGITESTE sem usar ferramentas.",
        "Repita sua última resposta sem usar ferramentas.",
    ] {
        let mut turno = Codex::default()
            .iniciar_turno(PedidoTurno {
                perfil: agi_protocolo::PerfilPermissao::default(),
                imagens: Vec::new(),
                projeto: dir.caminho("."),
                texto: texto.into(),
                sessao: sessao.clone(),
                modelo: None,
                esforco: Some(agi_protocolo::Esforco::Low),
            })
            .expect("inicia codex");
        let mut resposta = String::new();
        let mut identificada = false;
        loop {
            match tokio::time::timeout(Duration::from_secs(90), turno.proximo())
                .await
                .expect("prazo")
            {
                Some(EventoProvedor::SessaoIdentificada(id)) => {
                    if let Some(anterior) = &sessao {
                        assert_eq!(anterior, &id);
                    }
                    sessao = Some(id);
                    identificada = true;
                }
                Some(EventoProvedor::TextoParcial(s)) => resposta.push_str(&s),
                Some(EventoProvedor::Uso(_)) => {}
                Some(EventoProvedor::TurnoConcluido) => break,
                outro => panic!("evento inesperado {outro:?}"),
            }
        }
        assert!(identificada);
        assert_eq!(resposta.trim(), "AGITESTE");
    }
}
