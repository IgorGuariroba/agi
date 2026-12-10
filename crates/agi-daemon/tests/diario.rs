//! Seam: API pública do `Diario` (ADR 0010): sequência sem lacuna, replay e
//! decisão idempotente de Aprovação pendente.

mod comum;

use comum::DirTemp;

use agi_daemon::diario::{Diario, ErroCancelamento, ErroDecisao, ErroDiario, Resultado};
use agi_protocolo::{AprovacaoId, ComandoId, CorpoEvento, Decisao, Evento, Sequencia, ThreadId};

type R = Result<(), ErroDiario>;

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

fn cancelada(aprovacao: &str) -> CorpoEvento {
    CorpoEvento::AprovacaoCancelada {
        aprovacao: AprovacaoId(aprovacao.into()),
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
fn replay_desde_zero_devolve_todos_em_ordem() -> R {
    let mut diario = Diario::new();
    diario.anexar(thread(), CorpoEvento::TurnoIniciado)?;
    diario.anexar(thread(), texto("olá"))?;
    diario.anexar(thread(), CorpoEvento::TurnoConcluido)?;

    assert_eq!(
        diario.desde(Sequencia(0)),
        vec![
            evento(1, CorpoEvento::TurnoIniciado),
            evento(2, texto("olá")),
            evento(3, CorpoEvento::TurnoConcluido),
        ]
    );
    Ok(())
}

#[test]
fn replay_parcial_nao_tem_lacuna_nem_duplicata() -> R {
    let mut diario = Diario::new();
    diario.anexar(thread(), CorpoEvento::TurnoIniciado)?;
    diario.anexar(thread(), texto("a"))?;
    diario.anexar(thread(), texto("b"))?;

    assert_eq!(
        diario.desde(Sequencia(1)),
        vec![evento(2, texto("a")), evento(3, texto("b"))]
    );

    let quarta = diario.anexar(thread(), CorpoEvento::TurnoConcluido)?;

    assert_eq!(quarta, Sequencia(4));
    assert_eq!(
        diario.desde(Sequencia(3)),
        vec![evento(4, CorpoEvento::TurnoConcluido)]
    );
    Ok(())
}

#[test]
fn reenviar_a_decisao_gera_um_unico_registro() -> R {
    let mut diario = Diario::new();
    diario.anexar(thread(), CorpoEvento::TurnoIniciado)?;
    diario.anexar(thread(), pendente("a1"))?;

    let primeira = diario.decidir(cmd("c1"), &apr("a1"), Decisao::Aprovar)?;
    let reenvio = diario.decidir(cmd("c1"), &apr("a1"), Decisao::Aprovar)?;

    assert_eq!(primeira, Resultado::Registrada(Sequencia(3)));
    assert_eq!(reenvio, Resultado::Repetida);
    assert_eq!(
        diario.desde(Sequencia(2)),
        vec![evento(3, decidida("a1", "c1", Decisao::Aprovar))]
    );
    Ok(())
}

#[test]
fn decisao_posterior_nao_troca_a_primeira() -> R {
    let mut diario = Diario::new();
    diario.anexar(thread(), pendente("a1"))?;
    diario.decidir(cmd("c1"), &apr("a1"), Decisao::Aprovar)?;

    let outra = diario.decidir(cmd("c2"), &apr("a1"), Decisao::Recusar)?;

    assert_eq!(outra, Resultado::Repetida);
    assert_eq!(
        diario.desde(Sequencia(1)),
        vec![evento(2, decidida("a1", "c1", Decisao::Aprovar))]
    );
    Ok(())
}

#[test]
fn decidir_aprovacao_desconhecida_e_erro_sem_evento() -> R {
    let mut diario = Diario::new();
    diario.anexar(thread(), CorpoEvento::TurnoIniciado)?;

    let r = diario.decidir(cmd("c1"), &apr("nunca-vista"), Decisao::Aprovar);

    assert!(matches!(
        r,
        Err(ErroDiario::Decisao(ErroDecisao::AprovacaoDesconhecida))
    ));
    assert_eq!(diario.desde(Sequencia(1)), vec![]);
    Ok(())
}

#[test]
fn chamada_recriada_no_resume_exige_nova_decisao() -> R {
    let mut diario = Diario::new();
    diario.anexar(thread(), pendente("a1"))?;
    diario.decidir(cmd("c1"), &apr("a1"), Decisao::Aprovar)?;
    // Após `--resume`, o CLI recria a mesma chamada (mesmos argumentos) com id novo.
    diario.anexar(thread(), pendente("a2"))?;

    let nova = diario.decidir(cmd("c2"), &apr("a2"), Decisao::Recusar)?;

    assert_eq!(nova, Resultado::Registrada(Sequencia(4)));
    assert_eq!(
        diario.desde(Sequencia(3)),
        vec![evento(4, decidida("a2", "c2", Decisao::Recusar))]
    );
    Ok(())
}

#[test]
fn decidir_aprovacao_cancelada_e_erro_sem_evento() -> R {
    let mut diario = Diario::new();
    diario.anexar(thread(), pendente("a1"))?;
    diario.anexar(thread(), cancelada("a1"))?;

    let r = diario.decidir(cmd("c1"), &apr("a1"), Decisao::Aprovar);

    assert!(matches!(
        r,
        Err(ErroDiario::Decisao(ErroDecisao::AprovacaoCancelada))
    ));
    assert_eq!(diario.desde(Sequencia(2)), vec![]);
    Ok(())
}

#[test]
fn anexar_decisao_direto_e_recusado_para_nao_contornar_decidir() -> R {
    let mut diario = Diario::new();
    diario.anexar(thread(), pendente("a1"))?;

    let r = diario.anexar(thread(), decidida("a1", "c1", Decisao::Aprovar));

    assert!(matches!(r, Err(ErroDiario::DecisaoSoPorDecidir)));
    // A aprovação continua pendente e aceita a decisão de verdade.
    assert_eq!(
        diario.decidir(cmd("c2"), &apr("a1"), Decisao::Recusar)?,
        Resultado::Registrada(Sequencia(2))
    );
    Ok(())
}

#[test]
fn reanunciar_aprovacao_ja_decidida_nao_reabre_nem_republica() -> R {
    let mut diario = Diario::new();
    diario.anexar(thread(), pendente("a1"))?;
    diario.decidir(cmd("c1"), &apr("a1"), Decisao::Aprovar)?;

    let r = diario.anexar(thread(), pendente("a1"));

    assert!(matches!(r, Err(ErroDiario::PendenciaRepetida)));
    assert_eq!(diario.desde(Sequencia(2)), vec![]);
    assert_eq!(
        diario.decidir(cmd("c2"), &apr("a1"), Decisao::Recusar)?,
        Resultado::Repetida
    );
    Ok(())
}

#[test]
fn reabrir_o_arquivo_preserva_eventos_seqs_e_decisoes() -> R {
    let dir = DirTemp::novo();
    let arquivo = dir.caminho("diario.jsonl");
    {
        let mut diario = Diario::abrir(&arquivo)?;
        diario.anexar(thread(), CorpoEvento::TurnoIniciado)?;
        diario.anexar(thread(), pendente("a1"))?;
        diario.decidir(cmd("c1"), &apr("a1"), Decisao::Aprovar)?;
    }

    let mut diario = Diario::abrir(&arquivo)?;

    assert_eq!(
        diario.desde(Sequencia(0)),
        vec![
            evento(1, CorpoEvento::TurnoIniciado),
            evento(2, pendente("a1")),
            evento(3, decidida("a1", "c1", Decisao::Aprovar)),
        ]
    );
    assert_eq!(
        diario.decidir(cmd("c2"), &apr("a1"), Decisao::Recusar)?,
        Resultado::Repetida
    );
    assert_eq!(
        diario.anexar(thread(), CorpoEvento::TurnoConcluido)?,
        Sequencia(4)
    );
    Ok(())
}

#[test]
fn linha_incompleta_no_fim_e_descartada_sem_panico() -> R {
    let dir = DirTemp::novo();
    let arquivo = dir.caminho("diario.jsonl");
    {
        let mut diario = Diario::abrir(&arquivo)?;
        diario.anexar(thread(), CorpoEvento::TurnoIniciado)?;
    }
    // Queda no meio da escrita: a última linha ficou sem o `\n`.
    let mut f = std::fs::OpenOptions::new().append(true).open(&arquivo)?;
    std::io::Write::write_all(&mut f, b"{\"v\":1,\"dados\":{\"seq\":2,")?;
    drop(f);

    {
        let mut diario = Diario::abrir(&arquivo)?;
        assert_eq!(
            diario.desde(Sequencia(0)),
            vec![evento(1, CorpoEvento::TurnoIniciado)]
        );
        assert_eq!(diario.anexar(thread(), texto("depois"))?, Sequencia(2));
    }
    // O resto truncado não contamina o próximo evento gravado.
    assert_eq!(
        Diario::abrir(&arquivo)?.desde(Sequencia(0)),
        vec![
            evento(1, CorpoEvento::TurnoIniciado),
            evento(2, texto("depois"))
        ]
    );
    Ok(())
}

#[test]
fn linha_completa_corrompida_no_meio_e_erro_sem_panico() -> R {
    let dir = DirTemp::novo();
    let arquivo = dir.caminho("diario.jsonl");
    std::fs::write(
        &arquivo,
        "isto não é json\n{\"v\":1,\"dados\":{\"seq\":1,\"thread\":\"t1\",\"tipo\":\"turno_iniciado\"}}\n",
    )?;

    let r = Diario::abrir(&arquivo);

    assert!(matches!(r, Err(ErroDiario::Corrompido { linha: 1, .. })));
    Ok(())
}

#[test]
fn linha_vazia_completa_no_meio_e_corrompida() -> R {
    let dir = DirTemp::novo();
    let arquivo = dir.caminho("diario.jsonl");
    std::fs::write(
        &arquivo,
        "{\"v\":1,\"dados\":{\"seq\":1,\"thread\":\"t1\",\"tipo\":\"turno_iniciado\"}}\n\n",
    )?;

    let r = Diario::abrir(&arquivo);

    assert!(matches!(r, Err(ErroDiario::Corrompido { linha: 2, .. })));
    Ok(())
}

#[test]
fn cancelar_aprovacao_ja_decidida_e_recusado_sem_evento() -> R {
    let mut diario = Diario::new();
    diario.anexar(thread(), pendente("a1"))?;
    diario.decidir(cmd("c1"), &apr("a1"), Decisao::Aprovar)?;

    let r = diario.anexar(thread(), cancelada("a1"));

    assert!(matches!(
        r,
        Err(ErroDiario::Cancelamento(ErroCancelamento::JaDecidida))
    ));
    assert_eq!(diario.desde(Sequencia(2)), vec![]);
    Ok(())
}

#[test]
fn cancelar_em_outra_thread_e_recusado_e_a_aprovacao_segue_pendente() -> R {
    let mut diario = Diario::new();
    diario.anexar(thread(), pendente("a1"))?;

    let r = diario.anexar(ThreadId("t2".into()), cancelada("a1"));

    assert!(matches!(
        r,
        Err(ErroDiario::Cancelamento(ErroCancelamento::ThreadErrada))
    ));
    assert_eq!(diario.desde(Sequencia(1)), vec![]);
    assert_eq!(
        diario.decidir(cmd("c1"), &apr("a1"), Decisao::Aprovar)?,
        Resultado::Registrada(Sequencia(2))
    );
    Ok(())
}

#[test]
fn cancelar_desconhecida_ou_ja_cancelada_e_recusado() -> R {
    let mut diario = Diario::new();
    diario.anexar(thread(), pendente("a1"))?;
    diario.anexar(thread(), cancelada("a1"))?;

    let de_novo = diario.anexar(thread(), cancelada("a1"));
    let desconhecida = diario.anexar(thread(), cancelada("nunca-vista"));

    assert!(matches!(
        de_novo,
        Err(ErroDiario::Cancelamento(ErroCancelamento::JaCancelada))
    ));
    assert!(matches!(
        desconhecida,
        Err(ErroDiario::Cancelamento(
            ErroCancelamento::AprovacaoDesconhecida
        ))
    ));
    assert_eq!(diario.desde(Sequencia(2)), vec![]);
    Ok(())
}

#[test]
fn segunda_abertura_do_mesmo_diario_falha_enquanto_a_primeira_vive() -> R {
    let dir = DirTemp::novo();
    let arquivo = dir.caminho("diario.jsonl");
    let primeira = Diario::abrir(&arquivo)?;

    let segunda = Diario::abrir(&arquivo);

    assert!(matches!(segunda, Err(ErroDiario::EmUso)), "{segunda:?}");
    drop(primeira);
    assert!(Diario::abrir(&arquivo).is_ok(), "liberado ao fechar");
    Ok(())
}

const VAR_FILHO: &str = "AGI_TESTE_DIARIO_FILHO";

/// Processo filho do teste abaixo: abre o diário, avisa e segura até o pai
/// fechar o stdin. Fora desse papel (variável ausente), não faz nada.
#[test]
#[ignore = "processo filho de segunda_abertura_em_outro_processo_falha_com_em_uso"]
fn filho_segura_o_diario() -> R {
    use std::io::{BufRead, Write};

    let Some(caminho) = std::env::var_os(VAR_FILHO) else {
        return Ok(());
    };
    let _diario = Diario::abrir(std::path::Path::new(&caminho))?;
    let mut saida = std::io::stdout();
    writeln!(saida, "AGI_FILHO_PRONTO")?;
    saida.flush()?;
    let mut linha = String::new();
    std::io::stdin().lock().read_line(&mut linha)?;
    Ok(())
}

#[test]
fn segunda_abertura_em_outro_processo_falha_com_em_uso() -> R {
    use std::io::BufRead;
    use std::process::{Command, Stdio};

    let dir = DirTemp::novo();
    let arquivo = dir.caminho("diario.jsonl");
    let mut filho = Command::new(std::env::current_exe()?)
        .args([
            "--ignored",
            "--exact",
            "filho_segura_o_diario",
            "--nocapture",
        ])
        .env(VAR_FILHO, &arquivo)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let saida = filho.stdout.take().expect("stdout do filho");
    // Mantido vivo até o fim: fechar o pipe cedo daria EPIPE no filho.
    let mut linhas = std::io::BufReader::new(saida).lines().map_while(Result::ok);
    let pronto = linhas.any(|l| l == "AGI_FILHO_PRONTO");
    assert!(pronto, "o filho não chegou a abrir o diário");

    let r = Diario::abrir(&arquivo);

    assert!(matches!(r, Err(ErroDiario::EmUso)), "{r:?}");
    drop(filho.stdin.take());
    linhas.for_each(drop);
    assert!(filho.wait()?.success());
    assert!(
        Diario::abrir(&arquivo).is_ok(),
        "liberado quando o filho sai"
    );
    Ok(())
}
