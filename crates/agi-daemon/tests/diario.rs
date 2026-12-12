//! Seam: API pública do `Diario` (ADR 0008 e 0010): sequência sem lacuna,
//! replay, decisão idempotente de Aprovação pendente e histórico no SQLite
//! que sobrevive à reabertura e à queda do daemon.

mod comum;

use comum::DirTemp;

use agi_daemon::diario::{
    Diario, ErroCancelamento, ErroDecisao, ErroDiario, ProvedorId, Resultado, SessaoCliId,
};
use agi_daemon::ouvinte::{self, GuardaInstancia};
use agi_protocolo::{AprovacaoId, ComandoId, CorpoEvento, Decisao, Evento, Sequencia, ThreadId};

type R = Result<(), ErroDiario>;

fn thread() -> ThreadId {
    ThreadId("t1".into())
}

#[test]
fn erros_do_diario_exibem_mensagem_e_causa() {
    use std::error::Error;

    let causa = std::io::Error::other("disco indisponível");
    let erro = ErroDiario::Io(causa);
    assert_eq!(erro.to_string(), "E/S do diário: disco indisponível");
    assert_eq!(
        erro.source().expect("causa de E/S").to_string(),
        "disco indisponível"
    );

    let sqlite = rusqlite::Error::InvalidQuery;
    let protocolo = agi_protocolo::ErroProtocolo::VersaoIncompativel { recebida: 99 };
    for (erro, causa) in [
        (
            ErroDiario::Sqlite(rusqlite::Error::InvalidQuery),
            sqlite.to_string(),
        ),
        (
            ErroDiario::Protocolo(agi_protocolo::ErroProtocolo::VersaoIncompativel {
                recebida: 99,
            }),
            protocolo.to_string(),
        ),
        (
            ErroDiario::Indeterminado {
                seq: Sequencia(1),
                causa: Some(rusqlite::Error::InvalidQuery),
            },
            sqlite.to_string(),
        ),
    ] {
        assert_eq!(erro.source().expect("causa original").to_string(), causa);
    }
    let erro = ErroDiario::Decisao(ErroDecisao::AprovacaoDesconhecida);
    assert_eq!(erro.to_string(), "aprovação desconhecida");
    assert!(erro.source().is_none());

    let erro = ErroDiario::Indeterminado {
        seq: Sequencia(7),
        causa: None,
    };
    assert_eq!(
        erro.to_string(),
        "não se sabe se o evento 7 foi gravado; o diário não aceita gravações até ser reaberto"
    );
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

fn claude() -> ProvedorId {
    ProvedorId("claude".into())
}

fn codex() -> ProvedorId {
    ProvedorId("codex".into())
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
    let mut diario = Diario::em_memoria()?;
    diario.anexar(thread(), CorpoEvento::TurnoIniciado)?;
    diario.anexar(thread(), texto("olá"))?;
    diario.anexar(thread(), CorpoEvento::TurnoConcluido)?;

    assert_eq!(
        diario.desde(Sequencia(0))?,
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
    let mut diario = Diario::em_memoria()?;
    diario.anexar(thread(), CorpoEvento::TurnoIniciado)?;
    diario.anexar(thread(), texto("a"))?;
    diario.anexar(thread(), texto("b"))?;

    assert_eq!(
        diario.desde(Sequencia(1))?,
        vec![evento(2, texto("a")), evento(3, texto("b"))]
    );

    let quarta = diario.anexar(thread(), CorpoEvento::TurnoConcluido)?;

    assert_eq!(quarta, Sequencia(4));
    assert_eq!(
        diario.desde(Sequencia(3))?,
        vec![evento(4, CorpoEvento::TurnoConcluido)]
    );
    Ok(())
}

#[test]
fn reenviar_a_decisao_gera_um_unico_registro() -> R {
    let mut diario = Diario::em_memoria()?;
    diario.anexar(thread(), CorpoEvento::TurnoIniciado)?;
    diario.anexar(thread(), pendente("a1"))?;

    let primeira = diario.decidir(cmd("c1"), &apr("a1"), Decisao::Aprovar)?;
    let reenvio = diario.decidir(cmd("c1"), &apr("a1"), Decisao::Aprovar)?;

    assert_eq!(primeira, Resultado::Registrada(Sequencia(3)));
    assert_eq!(reenvio, Resultado::Repetida);
    assert_eq!(
        diario.desde(Sequencia(2))?,
        vec![evento(3, decidida("a1", "c1", Decisao::Aprovar))]
    );
    Ok(())
}

#[test]
fn decisao_posterior_nao_troca_a_primeira() -> R {
    let mut diario = Diario::em_memoria()?;
    diario.anexar(thread(), pendente("a1"))?;
    diario.decidir(cmd("c1"), &apr("a1"), Decisao::Aprovar)?;

    let outra = diario.decidir(cmd("c2"), &apr("a1"), Decisao::Recusar)?;

    assert_eq!(outra, Resultado::Repetida);
    assert_eq!(
        diario.desde(Sequencia(1))?,
        vec![evento(2, decidida("a1", "c1", Decisao::Aprovar))]
    );
    Ok(())
}

#[test]
fn decidir_aprovacao_desconhecida_e_erro_sem_evento() -> R {
    let mut diario = Diario::em_memoria()?;
    diario.anexar(thread(), CorpoEvento::TurnoIniciado)?;

    let r = diario.decidir(cmd("c1"), &apr("nunca-vista"), Decisao::Aprovar);

    assert!(matches!(
        r,
        Err(ErroDiario::Decisao(ErroDecisao::AprovacaoDesconhecida))
    ));
    assert_eq!(diario.desde(Sequencia(1))?, vec![]);
    Ok(())
}

#[test]
fn chamada_recriada_no_resume_exige_nova_decisao() -> R {
    let mut diario = Diario::em_memoria()?;
    diario.anexar(thread(), pendente("a1"))?;
    diario.decidir(cmd("c1"), &apr("a1"), Decisao::Aprovar)?;
    // Após `--resume`, o CLI recria a mesma chamada (mesmos argumentos) com id novo.
    diario.anexar(thread(), pendente("a2"))?;

    let nova = diario.decidir(cmd("c2"), &apr("a2"), Decisao::Recusar)?;

    assert_eq!(nova, Resultado::Registrada(Sequencia(4)));
    assert_eq!(
        diario.desde(Sequencia(3))?,
        vec![evento(4, decidida("a2", "c2", Decisao::Recusar))]
    );
    Ok(())
}

#[test]
fn decidir_aprovacao_cancelada_e_erro_sem_evento() -> R {
    let mut diario = Diario::em_memoria()?;
    diario.anexar(thread(), pendente("a1"))?;
    diario.anexar(thread(), cancelada("a1"))?;

    let r = diario.decidir(cmd("c1"), &apr("a1"), Decisao::Aprovar);

    assert!(matches!(
        r,
        Err(ErroDiario::Decisao(ErroDecisao::AprovacaoCancelada))
    ));
    assert_eq!(diario.desde(Sequencia(2))?, vec![]);
    Ok(())
}

#[test]
fn anexar_decisao_direto_e_recusado_para_nao_contornar_decidir() -> R {
    let mut diario = Diario::em_memoria()?;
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
    let mut diario = Diario::em_memoria()?;
    diario.anexar(thread(), pendente("a1"))?;
    diario.decidir(cmd("c1"), &apr("a1"), Decisao::Aprovar)?;

    let r = diario.anexar(thread(), pendente("a1"));

    assert!(matches!(r, Err(ErroDiario::PendenciaRepetida)));
    assert_eq!(diario.desde(Sequencia(2))?, vec![]);
    assert_eq!(
        diario.decidir(cmd("c2"), &apr("a1"), Decisao::Recusar)?,
        Resultado::Repetida
    );
    Ok(())
}

#[test]
fn reabrir_o_banco_preserva_eventos_seqs_e_decisoes() -> R {
    let dir = DirTemp::novo();
    let arquivo = dir.caminho("diario.sqlite3");
    {
        let mut diario = Diario::abrir(&arquivo)?;
        diario.anexar(thread(), CorpoEvento::TurnoIniciado)?;
        diario.anexar(thread(), pendente("a1"))?;
        diario.decidir(cmd("c1"), &apr("a1"), Decisao::Aprovar)?;
    }

    let mut diario = Diario::abrir(&arquivo)?;

    assert_eq!(
        diario.desde(Sequencia(0))?,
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
fn o_diario_em_disco_e_um_banco_sqlite() -> R {
    let dir = DirTemp::novo();
    let arquivo = dir.caminho("diario.sqlite3");
    {
        let mut diario = Diario::abrir(&arquivo)?;
        diario.anexar(thread(), CorpoEvento::TurnoIniciado)?;
    }

    let bytes = std::fs::read(&arquivo)?;

    // ADR 0008: o histórico mora no SQLite do daemon, não num formato próprio.
    assert!(bytes.starts_with(b"SQLite format 3\0"), "cabeçalho SQLite");
    Ok(())
}

#[test]
fn banco_novo_e_wal_ficam_so_com_o_dono() -> R {
    use std::os::unix::fs::PermissionsExt;

    let dir = DirTemp::novo();
    let arquivo = dir.caminho("diario.sqlite3");
    let mut diario = Diario::abrir(&arquivo)?;
    diario.anexar(thread(), CorpoEvento::TurnoIniciado)?;

    for nome in ["diario.sqlite3", "diario.sqlite3-wal"] {
        let modo = std::fs::metadata(dir.caminho(nome))?.permissions().mode() & 0o777;
        assert_eq!(modo, 0o600, "{nome}");
    }
    Ok(())
}

/// Guarda de instância de um socket no diretório do teste, exigida pela
/// importação.
fn guarda(dir: &DirTemp) -> Result<GuardaInstancia, ErroDiario> {
    Ok(ouvinte::travar(&dir.caminho("d.sock"))?)
}

/// Diário JSON Lines das versões anteriores com estes eventos (uma linha
/// cada) e, no fim, `resto` sem `\n` (queda no meio de uma escrita).
fn escrever_legado(caminho: &std::path::Path, eventos: &[Evento], resto: &str) -> R {
    let mut texto = String::new();
    for ev in eventos {
        texto.push_str(&agi_protocolo::codificar(ev)?);
    }
    texto.push_str(resto);
    std::fs::write(caminho, texto)?;
    Ok(())
}

#[test]
fn primeira_abertura_importa_o_diario_jsonl_preservando_sequencias() -> R {
    let dir = DirTemp::novo();
    let arquivo = dir.caminho("diario.sqlite3");
    let legado = dir.caminho("diario.jsonl");
    let antigos = vec![
        evento(1, CorpoEvento::TurnoIniciado),
        evento(2, pendente("a1")),
        evento(3, decidida("a1", "c1", Decisao::Aprovar)),
        evento(4, pendente("a2")),
    ];
    escrever_legado(&legado, &antigos, r#"{"v":1,"dados":{"seq":5"#)?;
    {
        let mut diario = Diario::abrir_importando(&arquivo, &legado, &guarda(&dir)?)?;

        assert_eq!(diario.desde(Sequencia(0))?, antigos);
        assert_eq!(
            diario.decidir(cmd("c2"), &apr("a1"), Decisao::Recusar)?,
            Resultado::Repetida
        );
        assert_eq!(
            diario.decidir(cmd("c3"), &apr("a2"), Decisao::Aprovar)?,
            Resultado::Registrada(Sequencia(5))
        );
    }

    // Já importado: o banco tem eventos, então não importa de novo.
    let diario = Diario::abrir_importando(&arquivo, &legado, &guarda(&dir)?)?;

    assert_eq!(diario.ultima(), Sequencia(5));
    assert_eq!(diario.desde(Sequencia(0))?.len(), 5);
    Ok(())
}

/// A importação acontece uma vez, mesmo sem linhas completas: reiniciar
/// antes do primeiro evento novo não relê o arquivo antigo.
#[test]
fn importacao_sem_linhas_completas_nao_se_repete() -> R {
    for resto in ["", r#"{"v":1,"dados":{"seq":1"#] {
        let dir = DirTemp::novo();
        let arquivo = dir.caminho("diario.sqlite3");
        let legado = dir.caminho("diario.jsonl");
        escrever_legado(&legado, &[], resto)?;
        let primeira = Diario::abrir_importando(&arquivo, &legado, &guarda(&dir)?)?;
        assert_eq!(primeira.ultima(), Sequencia(0));
        drop(primeira);
        escrever_legado(&legado, &[evento(1, CorpoEvento::TurnoIniciado)], "")?;

        let reaberto = Diario::abrir_importando(&arquivo, &legado, &guarda(&dir)?)?;

        assert_eq!(
            reaberto.ultima(),
            Sequencia(0),
            "reimportou com resto {resto:?}"
        );
    }
    Ok(())
}

#[test]
fn diario_jsonl_corrompido_nao_importa_nada() -> R {
    let dir = DirTemp::novo();
    let arquivo = dir.caminho("diario.sqlite3");
    let legado = dir.caminho("diario.jsonl");
    escrever_legado(
        &legado,
        &[evento(1, CorpoEvento::TurnoIniciado)],
        "isto não é json\n",
    )?;

    let r = Diario::abrir_importando(&arquivo, &legado, &guarda(&dir)?);

    assert!(
        matches!(r, Err(ErroDiario::LegadoCorrompido { linha: 2, .. })),
        "{r:?}"
    );
    assert_eq!(Diario::abrir(&arquivo)?.ultima(), Sequencia(0));
    Ok(())
}

#[test]
fn diario_jsonl_preso_por_daemon_antigo_e_em_uso() -> R {
    let dir = DirTemp::novo();
    let legado = dir.caminho("diario.jsonl");
    escrever_legado(&legado, &[evento(1, CorpoEvento::TurnoIniciado)], "")?;
    let antigo = std::fs::File::open(&legado)?;
    antigo.lock()?;

    let r = Diario::abrir_importando(&dir.caminho("diario.sqlite3"), &legado, &guarda(&dir)?);

    assert!(matches!(r, Err(ErroDiario::EmUso)), "{r:?}");
    Ok(())
}

/// Mesmo com a importação já registrada no banco, um `diario.jsonl` preso por
/// outro processo (daemon antigo vivo, com outro socket) impede a abertura:
/// senão os dois rodariam, e o que o antigo gravasse nunca chegaria ao banco.
#[test]
fn jsonl_preso_depois_da_importacao_ainda_e_em_uso() -> R {
    let dir = DirTemp::novo();
    let arquivo = dir.caminho("diario.sqlite3");
    let legado = dir.caminho("diario.jsonl");
    escrever_legado(&legado, &[evento(1, CorpoEvento::TurnoIniciado)], "")?;
    drop(Diario::abrir_importando(&arquivo, &legado, &guarda(&dir)?)?);
    let antigo = std::fs::File::open(&legado)?;
    antigo.lock()?;

    let r = Diario::abrir_importando(&arquivo, &legado, &guarda(&dir)?);

    assert!(matches!(r, Err(ErroDiario::EmUso)), "{r:?}");
    Ok(())
}

/// Com o `diario.jsonl` preso, nada é importado nem a importação é marcada
/// como concluída: solto o arquivo, a próxima abertura importa tudo o que ele
/// tiver, inclusive o que o dono gravou nesse meio-tempo.
#[test]
fn jsonl_preso_nao_marca_a_importacao() -> R {
    let dir = DirTemp::novo();
    let arquivo = dir.caminho("diario.sqlite3");
    let legado = dir.caminho("diario.jsonl");
    let antigos = vec![
        evento(1, CorpoEvento::TurnoIniciado),
        evento(2, CorpoEvento::TurnoConcluido),
    ];
    escrever_legado(&legado, &antigos[..1], "")?;
    let antigo = std::fs::File::open(&legado)?;
    antigo.lock()?;

    let r = Diario::abrir_importando(&arquivo, &legado, &guarda(&dir)?);

    assert!(matches!(r, Err(ErroDiario::EmUso)), "{r:?}");
    escrever_legado(&legado, &antigos, "")?;
    drop(antigo);
    let diario = Diario::abrir_importando(&arquivo, &legado, &guarda(&dir)?)?;
    assert_eq!(diario.desde(Sequencia(0))?, antigos);
    Ok(())
}

/// Sem `diario.jsonl`, o daemon o cria (0600) e o mantém travado enquanto o
/// diário viver: um daemon antigo que suba depois não encontra arquivo livre
/// para criar e gravar.
#[test]
fn jsonl_ausente_e_criado_e_fica_travado() -> R {
    use std::os::unix::fs::PermissionsExt;

    let dir = DirTemp::novo();
    let legado = dir.caminho("diario.jsonl");

    let diario = Diario::abrir_importando(&dir.caminho("diario.sqlite3"), &legado, &guarda(&dir)?)?;

    let modo = std::fs::metadata(&legado)?.permissions().mode() & 0o777;
    assert_eq!(modo, 0o600);
    assert!(matches!(
        std::fs::File::open(&legado)?.try_lock_shared(),
        Err(std::fs::TryLockError::WouldBlock)
    ));
    drop(diario);
    assert!(std::fs::File::open(&legado)?.try_lock().is_ok());
    Ok(())
}

/// Um `diario.jsonl` já existente em modo 0400 (legado somente leitura) não
/// impede a abertura: o daemon trava o arquivo só para leitura, sem exigir
/// escrita, e a importação segue normalmente.
#[test]
fn jsonl_somente_leitura_nao_impede_a_abertura() -> R {
    use std::os::unix::fs::PermissionsExt;

    let dir = DirTemp::novo();
    let arquivo = dir.caminho("diario.sqlite3");
    let legado = dir.caminho("diario.jsonl");
    let antigos = vec![evento(1, CorpoEvento::TurnoIniciado)];
    escrever_legado(&legado, &antigos, "")?;
    std::fs::set_permissions(&legado, std::fs::Permissions::from_mode(0o400))?;

    let diario = Diario::abrir_importando(&arquivo, &legado, &guarda(&dir)?)?;

    assert_eq!(diario.desde(Sequencia(0))?, antigos);
    Ok(())
}

const VAR_ANTIGO: &str = "AGI_TESTE_DAEMON_ANTIGO";

/// Processo filho que faz o que o daemon antigo (JSON Lines) faz ao abrir e
/// gravar: abre com `append`, toma o flock exclusivo sem esperar e só então
/// acrescenta uma linha.
#[test]
#[ignore = "processo filho: simula o daemon antigo"]
fn filho_daemon_antigo_grava_no_jsonl() -> R {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;

    let Some(caminho) = std::env::var_os(VAR_ANTIGO) else {
        return Ok(());
    };
    let mut arquivo = std::fs::OpenOptions::new()
        .read(true)
        .append(true)
        .create(true)
        .mode(0o600)
        .open(&caminho)?;
    let resposta = match arquivo.try_lock() {
        Ok(()) => {
            let linha = agi_protocolo::codificar(&evento(99, CorpoEvento::TurnoIniciado))?;
            arquivo.write_all(linha.as_bytes())?;
            "AGI_ANTIGO_GRAVOU"
        }
        Err(std::fs::TryLockError::WouldBlock) => "AGI_ANTIGO_EM_USO",
        Err(std::fs::TryLockError::Error(e)) => return Err(e.into()),
    };
    writeln!(std::io::stdout(), "{resposta}")?;
    Ok(())
}

/// Depois da importação, um daemon antigo que suba com outro socket (outro
/// `XDG_RUNTIME_DIR`, mesmo `XDG_STATE_HOME`) falha ao travar o
/// `diario.jsonl` e não grava nada nele enquanto o diário novo viver.
#[test]
fn daemon_antigo_nao_grava_no_jsonl_depois_da_importacao() -> R {
    let dir = DirTemp::novo();
    let legado = dir.caminho("diario.jsonl");
    escrever_legado(&legado, &[evento(1, CorpoEvento::TurnoIniciado)], "")?;
    let antes = std::fs::read(&legado)?;
    let diario = Diario::abrir_importando(&dir.caminho("diario.sqlite3"), &legado, &guarda(&dir)?)?;

    let saida = std::process::Command::new(std::env::current_exe()?)
        .args([
            "--ignored",
            "--exact",
            "filho_daemon_antigo_grava_no_jsonl",
            "--nocapture",
            "--quiet",
        ])
        .env(VAR_ANTIGO, &legado)
        .stderr(std::process::Stdio::null())
        .output()?;

    let resposta = String::from_utf8_lossy(&saida.stdout)
        .lines()
        .find(|l| l.starts_with("AGI_ANTIGO_"))
        .map(str::to_owned);
    assert_eq!(resposta.as_deref(), Some("AGI_ANTIGO_EM_USO"));
    assert_eq!(std::fs::read(&legado)?, antes, "o daemon antigo gravou");
    assert_eq!(diario.ultima(), Sequencia(1));
    Ok(())
}

#[test]
fn sem_diario_jsonl_abre_vazio() -> R {
    let dir = DirTemp::novo();

    let diario = Diario::abrir_importando(
        &dir.caminho("diario.sqlite3"),
        &dir.caminho("diario.jsonl"),
        &guarda(&dir)?,
    )?;

    assert_eq!(diario.ultima(), Sequencia(0));
    Ok(())
}

#[test]
fn id_de_sessao_da_cli_sobrevive_a_reabertura_e_fica_fora_do_historico() -> R {
    let dir = DirTemp::novo();
    let arquivo = dir.caminho("diario.sqlite3");
    {
        let mut diario = Diario::abrir(&arquivo)?;
        diario.anexar(thread(), CorpoEvento::TurnoIniciado)?;
        diario.guardar_sessao_cli(&thread(), &claude(), &SessaoCliId("s-velha".into()))?;
        // O CLI devolve outro id ao retomar: o novo substitui o anterior.
        diario.guardar_sessao_cli(&thread(), &claude(), &SessaoCliId("s-nova".into()))?;
    }

    let diario = Diario::abrir(&arquivo)?;

    assert_eq!(
        diario.sessao_cli(&thread(), &claude())?,
        Some(SessaoCliId("s-nova".into()))
    );
    assert_eq!(diario.sessao_cli(&ThreadId("t2".into()), &claude())?, None);
    assert_eq!(
        diario.desde(Sequencia(0))?,
        vec![evento(1, CorpoEvento::TurnoIniciado)],
        "a sessão não é evento de Turno"
    );
    Ok(())
}

/// A Thread troca de Agente (ADR 0008): o id do novo CLI não apaga o do
/// anterior, que continua valendo para um `--resume` nele.
#[test]
fn ids_de_sessao_de_provedores_diferentes_convivem_na_mesma_thread() -> R {
    let mut diario = Diario::em_memoria()?;

    diario.guardar_sessao_cli(&thread(), &claude(), &SessaoCliId("s-claude".into()))?;
    diario.guardar_sessao_cli(&thread(), &codex(), &SessaoCliId("s-codex".into()))?;

    assert_eq!(
        diario.sessao_cli(&thread(), &claude())?,
        Some(SessaoCliId("s-claude".into()))
    );
    assert_eq!(
        diario.sessao_cli(&thread(), &codex())?,
        Some(SessaoCliId("s-codex".into()))
    );
    assert_eq!(
        diario.sessao_cli(&thread(), &ProvedorId("gemini".into()))?,
        None
    );
    Ok(())
}

#[test]
fn arquivo_que_nao_e_sqlite_e_erro_sem_panico() -> R {
    let dir = DirTemp::novo();
    let arquivo = dir.caminho("diario.sqlite3");
    std::fs::write(&arquivo, "isto não é um banco SQLite.\n".repeat(20))?;

    let r = Diario::abrir(&arquivo);

    assert!(matches!(r, Err(ErroDiario::Sqlite(_))), "{r:?}");
    Ok(())
}

#[test]
fn esquema_desconhecido_e_recusado_sem_alterar_o_banco() -> R {
    let dir = DirTemp::novo();
    let arquivo = dir.caminho("diario.sqlite3");
    let banco = rusqlite::Connection::open(&arquivo).map_err(ErroDiario::Sqlite)?;
    banco
        .execute_batch("PRAGMA user_version = 99; CREATE TABLE futura (x INTEGER);")
        .map_err(ErroDiario::Sqlite)?;
    drop(banco);

    let r = Diario::abrir(&arquivo);

    assert!(
        matches!(r, Err(ErroDiario::EsquemaDesconhecido { versao: 99 })),
        "{r:?}"
    );
    let banco = rusqlite::Connection::open(&arquivo).map_err(ErroDiario::Sqlite)?;
    let modo: String = banco
        .pragma_query_value(None, "journal_mode", |r| r.get(0))
        .map_err(ErroDiario::Sqlite)?;
    assert_eq!(modo, "delete", "o banco de outra versão não pode virar WAL");
    Ok(())
}

#[test]
fn evento_ilegivel_no_banco_e_corrompido_sem_panico() -> R {
    let dir = DirTemp::novo();
    let arquivo = dir.caminho("diario.sqlite3");
    {
        let mut diario = Diario::abrir(&arquivo)?;
        diario.anexar(thread(), CorpoEvento::TurnoIniciado)?;
    }
    // Dano feito por fora do daemon (edição manual, disco).
    let banco = rusqlite::Connection::open(&arquivo).map_err(ErroDiario::Sqlite)?;
    banco
        .execute(
            "INSERT INTO eventos (seq, thread, evento) VALUES (2, 't1', 'isto não é json')",
            [],
        )
        .map_err(ErroDiario::Sqlite)?;
    drop(banco);

    let r = Diario::abrir(&arquivo);

    assert!(
        matches!(r, Err(ErroDiario::Corrompido { linha: 2, .. })),
        "{r:?}"
    );
    Ok(())
}

/// Grava `sql` no banco por fora do daemon (edição manual, disco) e tenta
/// reabrir o diário.
fn reabrir_apos_dano(sql: &str) -> Result<Result<Diario, ErroDiario>, ErroDiario> {
    let dir = DirTemp::novo();
    let arquivo = dir.caminho("diario.sqlite3");
    {
        let mut diario = Diario::abrir(&arquivo)?;
        diario.anexar(thread(), CorpoEvento::TurnoIniciado)?;
    }
    let banco = rusqlite::Connection::open(&arquivo).map_err(ErroDiario::Sqlite)?;
    banco.execute_batch(sql).map_err(ErroDiario::Sqlite)?;
    drop(banco);
    Ok(Diario::abrir(&arquivo))
}

#[test]
fn linha_com_seq_zero_e_corrompida_mesmo_fora_do_replay() -> R {
    let r = reabrir_apos_dano(
        "INSERT INTO eventos (seq, thread, evento) VALUES (0, 't1', 'isto não é json')",
    )?;

    assert!(
        matches!(r, Err(ErroDiario::Corrompido { linha: 0, .. })),
        "{r:?}"
    );
    Ok(())
}

/// `i64::MIN` é o menor `seq` possível: a carga não pode ter limite
/// inferior que o deixe de fora sem falhar.
#[test]
fn linha_com_seq_minimo_e_corrompida() -> R {
    let r = reabrir_apos_dano(
        "INSERT INTO eventos (seq, thread, evento) \
         VALUES (-9223372036854775808, 't1', 'isto não é json')",
    )?;

    assert!(
        matches!(r, Err(ErroDiario::Corrompido { linha: 0, .. })),
        "{r:?}"
    );
    Ok(())
}

#[test]
fn evento_com_utf8_invalido_e_corrompido_com_a_linha() -> R {
    let r = reabrir_apos_dano(
        "INSERT INTO eventos (seq, thread, evento) VALUES (2, 't1', CAST(x'ff7b' AS TEXT))",
    )?;

    assert!(
        matches!(r, Err(ErroDiario::Corrompido { linha: 2, .. })),
        "{r:?}"
    );
    Ok(())
}

/// O `serde_json` grava JSON aninhado sem limite, mas o lê com limite de
/// recursão: um evento assim, se gravado, impediria todas as aberturas.
#[test]
fn evento_que_o_protocolo_nao_le_de_volta_e_recusado_sem_gastar_sequencia() -> R {
    let dir = DirTemp::novo();
    let arquivo = dir.caminho("diario.sqlite3");
    let mut entrada = serde_json::json!(0);
    for _ in 0..140 {
        entrada = serde_json::Value::Array(vec![entrada]);
    }
    {
        let mut diario = Diario::abrir(&arquivo)?;
        diario.anexar(thread(), CorpoEvento::TurnoIniciado)?;

        let r = diario.anexar(
            thread(),
            CorpoEvento::AprovacaoPendente {
                aprovacao: apr("a1"),
                ferramenta: "Write".into(),
                entrada,
            },
        );

        assert!(matches!(r, Err(ErroDiario::Protocolo(_))), "{r:?}");
        assert_eq!(diario.ultima(), Sequencia(1));
        assert_eq!(diario.anexar(thread(), texto("depois"))?, Sequencia(2));
    }

    let diario = Diario::abrir(&arquivo)?;

    assert_eq!(
        diario.desde(Sequencia(0))?,
        vec![
            evento(1, CorpoEvento::TurnoIniciado),
            evento(2, texto("depois"))
        ]
    );
    Ok(())
}

#[test]
fn cancelar_aprovacao_ja_decidida_e_recusado_sem_evento() -> R {
    let mut diario = Diario::em_memoria()?;
    diario.anexar(thread(), pendente("a1"))?;
    diario.decidir(cmd("c1"), &apr("a1"), Decisao::Aprovar)?;

    let r = diario.anexar(thread(), cancelada("a1"));

    assert!(matches!(
        r,
        Err(ErroDiario::Cancelamento(ErroCancelamento::JaDecidida))
    ));
    assert_eq!(diario.desde(Sequencia(2))?, vec![]);
    Ok(())
}

#[test]
fn cancelar_em_outra_thread_e_recusado_e_a_aprovacao_segue_pendente() -> R {
    let mut diario = Diario::em_memoria()?;
    diario.anexar(thread(), pendente("a1"))?;

    let r = diario.anexar(ThreadId("t2".into()), cancelada("a1"));

    assert!(matches!(
        r,
        Err(ErroDiario::Cancelamento(ErroCancelamento::ThreadErrada))
    ));
    assert_eq!(diario.desde(Sequencia(1))?, vec![]);
    assert_eq!(
        diario.decidir(cmd("c1"), &apr("a1"), Decisao::Aprovar)?,
        Resultado::Registrada(Sequencia(2))
    );
    Ok(())
}

#[test]
fn cancelar_desconhecida_ou_ja_cancelada_e_recusado() -> R {
    let mut diario = Diario::em_memoria()?;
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
    assert_eq!(diario.desde(Sequencia(2))?, vec![]);
    Ok(())
}

#[test]
fn segunda_abertura_do_mesmo_diario_falha_enquanto_a_primeira_vive() -> R {
    let dir = DirTemp::novo();
    let arquivo = dir.caminho("diario.sqlite3");
    let primeira = Diario::abrir(&arquivo)?;

    let segunda = Diario::abrir(&arquivo);

    assert!(matches!(segunda, Err(ErroDiario::EmUso)), "{segunda:?}");
    drop(primeira);
    assert!(Diario::abrir(&arquivo).is_ok(), "liberado ao fechar");
    Ok(())
}

const VAR_FILHO: &str = "AGI_TESTE_DIARIO_FILHO";

/// Processo filho dos testes abaixo: abre o diário, grava um Turno e o id de
/// sessão da CLI, avisa e segura até o pai fechar o stdin (ou matá-lo). Fora
/// desse papel (variável ausente), não faz nada.
#[test]
#[ignore = "processo filho dos testes de outro processo e de queda do daemon"]
fn filho_grava_e_segura_o_diario() -> R {
    use std::io::{BufRead, Write};

    let Some(caminho) = std::env::var_os(VAR_FILHO) else {
        return Ok(());
    };
    let mut diario = Diario::abrir(std::path::Path::new(&caminho))?;
    diario.anexar(thread(), CorpoEvento::TurnoIniciado)?;
    diario.anexar(thread(), texto("antes da queda"))?;
    diario.guardar_sessao_cli(&thread(), &claude(), &SessaoCliId("s1".into()))?;
    let mut saida = std::io::stdout();
    writeln!(saida, "AGI_FILHO_PRONTO")?;
    saida.flush()?;
    let mut linha = String::new();
    std::io::stdin().lock().read_line(&mut linha)?;
    Ok(())
}

type Saida = std::io::Lines<std::io::BufReader<std::process::ChildStdout>>;

/// Sobe o filho acima com o diário em `arquivo` e espera ele avisar que gravou.
fn subir_filho(arquivo: &std::path::Path) -> std::io::Result<(std::process::Child, Saida)> {
    use std::io::BufRead;
    use std::process::{Command, Stdio};

    let mut filho = Command::new(std::env::current_exe()?)
        .args([
            "--ignored",
            "--exact",
            "filho_grava_e_segura_o_diario",
            "--nocapture",
            "--quiet",
        ])
        .env(VAR_FILHO, arquivo)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let saida = filho
        .stdout
        .take()
        .ok_or_else(|| std::io::Error::other("filho sem stdout"))?;
    // Mantido vivo pelo chamador: fechar o pipe cedo daria EPIPE no filho.
    let mut linhas = std::io::BufReader::new(saida).lines();
    let pronto = linhas
        .by_ref()
        .map_while(Result::ok)
        .any(|l| l == "AGI_FILHO_PRONTO");
    assert!(pronto, "o filho não chegou a gravar no diário");
    Ok((filho, linhas))
}

#[test]
fn segunda_abertura_em_outro_processo_falha_com_em_uso() -> R {
    let dir = DirTemp::novo();
    let arquivo = dir.caminho("diario.sqlite3");
    let (mut filho, linhas) = subir_filho(&arquivo)?;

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

const VAR_FILHO_TENTA: &str = "AGI_TESTE_DIARIO_FILHO_TENTA";

/// Processo filho: só tenta abrir o diário e diz se conseguiu.
#[test]
#[ignore = "processo filho do teste de lock entre processos"]
fn filho_tenta_abrir_o_diario() -> R {
    use std::io::Write;

    let Some(caminho) = std::env::var_os(VAR_FILHO_TENTA) else {
        return Ok(());
    };
    let resposta = match Diario::abrir(std::path::Path::new(&caminho)) {
        Ok(_) => "AGI_FILHO_ABRIU".to_owned(),
        Err(ErroDiario::EmUso) => "AGI_FILHO_EM_USO".to_owned(),
        Err(e) => format!("AGI_FILHO_ERRO {e}"),
    };
    writeln!(std::io::stdout(), "{resposta}")?;
    Ok(())
}

/// Resultado de outro processo tentar abrir o diário em `arquivo`.
fn outro_processo_tenta_abrir(arquivo: &std::path::Path) -> std::io::Result<String> {
    let saida = std::process::Command::new(std::env::current_exe()?)
        .args([
            "--ignored",
            "--exact",
            "filho_tenta_abrir_o_diario",
            "--nocapture",
            "--quiet",
        ])
        .env(VAR_FILHO_TENTA, arquivo)
        .stderr(std::process::Stdio::null())
        .output()?;
    Ok(String::from_utf8_lossy(&saida.stdout)
        .lines()
        .find(|l| l.starts_with("AGI_FILHO_"))
        .unwrap_or("sem resposta do filho")
        .to_owned())
}

/// Fechar um descritor do arquivo fora do SQLite solta os locks POSIX do
/// processo inteiro: a reabertura recusada no mesmo processo não pode
/// liberar o histórico para outra instância.
#[test]
fn reabertura_recusada_no_mesmo_processo_nao_solta_o_lock() -> R {
    let dir = DirTemp::novo();
    let arquivo = dir.caminho("diario.sqlite3");
    let mut primeira = Diario::abrir(&arquivo)?;
    primeira.anexar(thread(), CorpoEvento::TurnoIniciado)?;
    assert_eq!(outro_processo_tenta_abrir(&arquivo)?, "AGI_FILHO_EM_USO");

    let segunda = Diario::abrir(&arquivo);

    assert!(matches!(segunda, Err(ErroDiario::EmUso)), "{segunda:?}");
    assert_eq!(outro_processo_tenta_abrir(&arquivo)?, "AGI_FILHO_EM_USO");
    assert_eq!(
        primeira.anexar(thread(), CorpoEvento::TurnoConcluido)?,
        Sequencia(2)
    );
    Ok(())
}

#[test]
fn historico_e_sessao_sobrevivem_a_queda_abrupta_do_daemon() -> R {
    let dir = DirTemp::novo();
    let arquivo = dir.caminho("diario.sqlite3");
    let (mut filho, _linhas) = subir_filho(&arquivo)?;

    // SIGKILL: sem destrutores, sem fechar o banco. Só cobre a queda do
    // processo: o WAL fica no cache do kernel, então `synchronous=NORMAL`
    // também passaria. A durabilidade contra queda de energia (`FULL`) não
    // é verificada aqui.
    filho.kill()?;
    filho.wait()?;
    let mut diario = Diario::abrir(&arquivo)?;

    assert_eq!(
        diario.desde(Sequencia(0))?,
        vec![
            evento(1, CorpoEvento::TurnoIniciado),
            evento(2, texto("antes da queda")),
        ]
    );
    assert_eq!(
        diario.sessao_cli(&thread(), &claude())?,
        Some(SessaoCliId("s1".into()))
    );
    assert_eq!(
        diario.anexar(thread(), CorpoEvento::TurnoConcluido)?,
        Sequencia(3)
    );
    Ok(())
}

#[test]
fn linha_vazia_final_do_legado_nao_e_cauda_incompleta() -> R {
    let dir = DirTemp::novo();
    let legado = dir.caminho("diario.jsonl");
    escrever_legado(&legado, &[evento(1, CorpoEvento::TurnoIniciado)], "\n")?;
    let r = Diario::abrir_importando(&dir.caminho("diario.sqlite3"), &legado, &guarda(&dir)?);
    assert!(
        matches!(r, Err(ErroDiario::LegadoCorrompido { linha: 2, .. })),
        "{r:?}"
    );
    Ok(())
}

#[test]
fn falha_de_criacao_nao_e_confundida_com_banco_existente() {
    let dir = DirTemp::novo();
    // Com a barra final o lock fica em .abertura dentro do diretório, mas
    // a criação do banco falha com EISDIR mesmo com privilégios de root.
    let resultado = Diario::abrir(&dir.caminho(""));
    assert!(
        matches!(&resultado, Err(ErroDiario::Io(e)) if e.kind() == std::io::ErrorKind::IsADirectory),
        "{resultado:?}"
    );
}

#[test]
fn legado_com_link_invalido_nao_cria_destino_nem_mascara_erro_de_leitura() -> R {
    let dir = DirTemp::novo();
    let legado = dir.caminho("legado");
    let destino = dir.caminho("ausente");
    let banco = dir.caminho("banco");
    let instancia = guarda(&dir)?;
    std::os::unix::fs::symlink(&destino, &legado)?;
    assert!(Diario::abrir_importando(&banco, &legado, &instancia).is_err());
    assert!(!destino.exists());
    std::fs::remove_file(&legado)?;
    std::os::unix::fs::symlink(&legado, &legado)?;
    let esperado = std::fs::File::open(&legado)
        .expect_err("ciclo")
        .raw_os_error();
    let r = Diario::abrir_importando(&banco, &legado, &instancia);
    assert!(
        matches!(r,Err(ErroDiario::Io(ref e)) if e.raw_os_error()==esperado),
        "{r:?}"
    );
    Ok(())
}
