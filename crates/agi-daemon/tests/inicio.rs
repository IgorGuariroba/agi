//! Seam: partida do daemon (`inicio::iniciar`), com o lock de instância que
//! as versões antigas (diário JSON Lines) e a atual compartilham.

mod comum;

use agi_daemon::diario::{Diario, ErroDiario};
use agi_daemon::inicio::iniciar;
use agi_protocolo::{CorpoEvento, Evento, Sequencia, ThreadId, codificar};
use comum::DirTemp;

/// Um daemon antigo segura `<socket>.lock` (a guarda de instância das duas
/// versões) e pode voltar a gravar no `diario.jsonl` a qualquer momento: sem
/// a guarda, a importação não pode acontecer, ou o banco fica sem o que o
/// antigo gravar depois.
#[tokio::test]
async fn sem_a_guarda_de_instancia_o_jsonl_nao_e_importado() -> Result<(), ErroDiario> {
    let dir = DirTemp::novo();
    let sock = dir.caminho("d.sock");
    let arquivo = dir.caminho("diario.sqlite3");
    let legado = dir.caminho("diario.jsonl");
    std::fs::write(
        &legado,
        codificar(&Evento {
            seq: Sequencia(1),
            thread: ThreadId("t1".into()),
            corpo: CorpoEvento::TurnoIniciado,
        })?,
    )?;
    let antigo = std::fs::File::create(dir.caminho("d.sock.lock"))?;
    antigo.lock()?;

    let r = iniciar(&sock, &arquivo, &legado).await;

    let erro = r.err().map(|e| e.to_string());
    assert!(
        erro.as_deref()
            .is_some_and(|e| e.contains("outra instância")),
        "{erro:?}"
    );
    drop(antigo);
    assert_eq!(
        Diario::abrir(&arquivo)?.ultima(),
        Sequencia(0),
        "importou sem a guarda de instância"
    );
    Ok(())
}
