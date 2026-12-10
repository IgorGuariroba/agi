//! Seam: socket Unix do daemon (ADR 0010), visto de fora como a UI o vê.
#![expect(
    clippy::expect_used,
    reason = "auxiliares de teste fora de #[test]; falhar com mensagem é o desejado"
)]

mod comum;

use std::time::Duration;

use agi_daemon::diario::{Diario, ErroDiario};
use agi_daemon::publicador::Publicador;
use agi_daemon::servidor::Servidor;
use agi_protocolo::{
    AprovacaoId, Comando, ComandoId, CorpoEvento, Decisao, Evento, Sequencia, ThreadId, codificar,
    decodificar,
};
use comum::DirTemp;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader, Lines};
use tokio::net::unix::{OwnedReadHalf, OwnedWriteHalf};
use tokio::net::{UnixListener, UnixStream};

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

fn evento(seq: u64, corpo: CorpoEvento) -> Evento {
    Evento {
        seq: Sequencia(seq),
        thread: thread(),
        corpo,
    }
}

fn decidir(comando: &str, aprovacao: &str, decisao: Decisao) -> Comando {
    Comando::Decidir {
        comando: ComandoId(comando.into()),
        aprovacao: AprovacaoId(aprovacao.into()),
        decisao,
    }
}

fn decidida(seq: u64, aprovacao: &str, comando: &str, decisao: Decisao) -> Evento {
    evento(
        seq,
        CorpoEvento::AprovacaoDecidida {
            aprovacao: AprovacaoId(aprovacao.into()),
            comando: ComandoId(comando.into()),
            decisao,
        },
    )
}

/// Daemon de teste: servidor rodando num socket dentro de um `DirTemp`.
struct Daemon {
    dir: DirTemp,
    publicador: Publicador,
    servidor: tokio::task::JoinHandle<std::io::Result<()>>,
}

impl Daemon {
    async fn subir(corpos: Vec<CorpoEvento>) -> Self {
        Self::subir_com(
            Publicador::new(Diario::em_memoria().expect("diário em memória")),
            corpos,
        )
        .await
    }

    async fn subir_com(publicador: Publicador, corpos: Vec<CorpoEvento>) -> Self {
        for corpo in corpos {
            publicador.anexar(thread(), corpo).await.expect("anexa");
        }
        let dir = DirTemp::novo();
        let ouvinte = UnixListener::bind(dir.caminho("d.sock")).expect("bind");
        let servidor = tokio::spawn(Servidor::new(publicador.clone()).servir(ouvinte));
        Self {
            dir,
            publicador,
            servidor,
        }
    }

    /// Para o daemon (sem conexões abertas): sem servidor nem publicador, o
    /// diário fecha e libera o lock.
    async fn derrubar(self) {
        self.servidor.abort();
        let _ = self.servidor.await;
    }

    async fn conectar(&self) -> Cliente {
        let (leitura, escrita) = UnixStream::connect(self.dir.caminho("d.sock"))
            .await
            .expect("conectar")
            .into_split();
        Cliente {
            linhas: BufReader::new(leitura).lines(),
            escrita,
        }
    }
}

struct Cliente {
    linhas: Lines<BufReader<OwnedReadHalf>>,
    escrita: OwnedWriteHalf,
}

impl Cliente {
    async fn enviar(&mut self, cmd: &Comando) {
        self.enviar_bruto(codificar(cmd).expect("codifica").as_bytes())
            .await;
    }

    async fn enviar_bruto(&mut self, bytes: &[u8]) {
        self.escrita.write_all(bytes).await.expect("enviar");
    }

    async fn assinar(&mut self, desde: u64) {
        self.enviar(&Comando::Assinar {
            desde: Sequencia(desde),
        })
        .await;
    }

    async fn receber(&mut self) -> Evento {
        decodificar(&self.receber_linha().await).expect("evento válido")
    }

    async fn receber_linha(&mut self) -> String {
        tokio::time::timeout(Duration::from_secs(5), self.linhas.next_line())
            .await
            .expect("evento dentro do prazo")
            .expect("ler linha")
            .expect("conexão aberta")
    }
}

#[tokio::test]
async fn assinar_desde_zero_recebe_historico_em_ordem() {
    let daemon = Daemon::subir(vec![
        CorpoEvento::TurnoIniciado,
        texto("olá"),
        pendente("a1"),
    ])
    .await;
    let mut ui = daemon.conectar().await;

    // Uma linha inválida antes não derruba a conexão nem o daemon.
    ui.enviar_bruto(b"{isto n\xc3\xa3o \xc3\xa9 json\n").await;
    ui.assinar(0).await;

    assert_eq!(ui.receber().await, evento(1, CorpoEvento::TurnoIniciado));
    assert_eq!(ui.receber().await, evento(2, texto("olá")));
    assert_eq!(ui.receber().await, evento(3, pendente("a1")));
}

#[tokio::test]
async fn decidir_duas_vezes_publica_uma_unica_decisao() {
    let daemon = Daemon::subir(vec![pendente("a1"), pendente("a2")]).await;
    let mut ui = daemon.conectar().await;
    ui.assinar(2).await;

    ui.enviar(&decidir("c1", "a1", Decisao::Aprovar)).await;
    ui.enviar(&decidir("c2", "a1", Decisao::Recusar)).await;
    ui.enviar(&decidir("c3", "nunca-vista", Decisao::Aprovar))
        .await;
    // Marcador: cada comando é tratado em ordem, então o próximo evento
    // depois da decisão de a1 tem que ser o de a2, sem repetição no meio.
    ui.enviar(&decidir("c4", "a2", Decisao::Recusar)).await;

    assert_eq!(
        ui.receber().await,
        decidida(3, "a1", "c1", Decisao::Aprovar)
    );
    assert_eq!(
        ui.receber().await,
        decidida(4, "a2", "c4", Decisao::Recusar)
    );
}

#[tokio::test]
async fn evento_publicado_depois_de_conectar_chega_a_ui_inscrita() {
    let daemon = Daemon::subir(vec![CorpoEvento::TurnoIniciado]).await;
    let mut ui = daemon.conectar().await;
    ui.assinar(0).await;
    assert_eq!(ui.receber().await, evento(1, CorpoEvento::TurnoIniciado));

    daemon
        .publicador
        .anexar(thread(), texto("novo"))
        .await
        .expect("anexa");

    assert_eq!(ui.receber().await, evento(2, texto("novo")));
}

#[tokio::test]
async fn ui_que_reconecta_apos_a_decisao_nao_recebe_pendencia_reanunciada() {
    let daemon = Daemon::subir(vec![pendente("a1")]).await;
    let mut ui = daemon.conectar().await;
    ui.assinar(1).await;
    ui.enviar(&decidir("c1", "a1", Decisao::Aprovar)).await;
    assert_eq!(
        ui.receber().await,
        decidida(2, "a1", "c1", Decisao::Aprovar)
    );

    // O Provedor reanuncia a mesma aprovação (ex.: reenvio do CLI).
    let reanuncio = daemon.publicador.anexar(thread(), pendente("a1")).await;
    assert!(matches!(reanuncio, Err(ErroDiario::PendenciaRepetida)));
    daemon
        .publicador
        .anexar(thread(), texto("marcador"))
        .await
        .expect("anexa");

    let mut reaberta = daemon.conectar().await;
    reaberta.assinar(2).await;

    assert_eq!(reaberta.receber().await, evento(3, texto("marcador")));
}

#[tokio::test]
async fn linha_com_utf8_invalido_e_descartada_sem_fechar_a_conexao() {
    let daemon = Daemon::subir(vec![CorpoEvento::TurnoIniciado]).await;
    let mut ui = daemon.conectar().await;

    ui.enviar_bruto(b"\xff\xfe\x00{\"v\":1}\n").await;
    ui.assinar(0).await;

    assert_eq!(ui.receber().await, evento(1, CorpoEvento::TurnoIniciado));
}

/// Força a intercalação: as 100 decisões acontecem depois de a leitora ter
/// feito o snapshot do histórico e se inscrito (ela já recebeu a seq 1) e antes
/// de ela consumir o resto do replay. O marcador final prova que nada chega
/// depois da seq 200 além dele: sem lacuna, sem duplicata, sem sobra.
async fn decisoes_no_meio_do_replay(capacidade: usize) {
    let pendentes = (0..100).map(|i| pendente(&format!("a{i}"))).collect();
    let daemon = Daemon::subir_com(
        Publicador::com_capacidade(Diario::em_memoria().expect("diário em memória"), capacidade),
        pendentes,
    )
    .await;
    let mut leitora = daemon.conectar().await;
    leitora.assinar(0).await;
    assert_eq!(leitora.receber().await, evento(1, pendente("a0")));

    let mut decisora = daemon.conectar().await;
    decisora.assinar(100).await;
    for i in 0..100 {
        decisora
            .enviar(&decidir(
                &format!("c{i}"),
                &format!("a{i}"),
                Decisao::Aprovar,
            ))
            .await;
    }
    for i in 0..100 {
        assert_eq!(
            decisora.receber().await,
            decidida(
                101 + i,
                &format!("a{i}"),
                &format!("c{i}"),
                Decisao::Aprovar
            )
        );
    }
    daemon
        .publicador
        .anexar(thread(), texto("fim"))
        .await
        .expect("anexa");

    let mut esperados: Vec<Evento> = (1..100)
        .map(|i| evento(i + 1, pendente(&format!("a{i}"))))
        .collect();
    esperados.extend((0..100).map(|i| {
        decidida(
            101 + i,
            &format!("a{i}"),
            &format!("c{i}"),
            Decisao::Aprovar,
        )
    }));
    esperados.push(evento(201, texto("fim")));
    let mut recebidos = Vec::new();
    for _ in 0..esperados.len() {
        recebidos.push(leitora.receber().await);
    }
    assert_eq!(recebidos, esperados);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn decisoes_de_outra_conexao_no_meio_do_replay_sem_lacuna_nem_duplicata() {
    decisoes_no_meio_do_replay(1024).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn decisoes_no_meio_do_replay_com_canal_estourado_sem_lacuna_nem_duplicata() {
    decisoes_no_meio_do_replay(2).await;
}

#[tokio::test]
async fn assinante_lento_alem_do_canal_recebe_tudo_pelo_replay() {
    let daemon = Daemon::subir_com(
        Publicador::com_capacidade(Diario::em_memoria().expect("diário em memória"), 2),
        vec![CorpoEvento::TurnoIniciado],
    )
    .await;
    let mut ui = daemon.conectar().await;
    ui.assinar(0).await;
    assert_eq!(ui.receber().await, evento(1, CorpoEvento::TurnoIniciado));

    // Sem ceder a vez (runtime de uma thread), 50 eventos estouram o canal de 2.
    for i in 0..50 {
        daemon
            .publicador
            .anexar(thread(), texto(&format!("t{i}")))
            .await
            .expect("anexa");
    }

    for i in 0..50 {
        assert_eq!(ui.receber().await, evento(i + 2, texto(&format!("t{i}"))));
    }
}

#[tokio::test]
async fn shutdown_de_escrita_do_cliente_nao_corta_o_replay_pendente() {
    // ~5 KB por evento: os 100 (~500 KB) não cabem no buffer do socket, então
    // o servidor ainda está no meio do replay quando vê o EOF do cliente.
    let grande = |i: u64| texto(&format!("t{i}-{}", "x".repeat(5000)));
    let daemon = Daemon::subir((0..100).map(grande).collect()).await;
    let mut ui = daemon.conectar().await;
    ui.assinar(0).await;
    assert_eq!(ui.receber().await, evento(1, grande(0)));

    ui.escrita.shutdown().await.expect("shutdown(Write)");

    let mut recebidos = vec![evento(1, grande(0))];
    while let Some(linha) = tokio::time::timeout(Duration::from_secs(5), ui.linhas.next_line())
        .await
        .expect("dentro do prazo")
        .expect("ler linha")
    {
        recebidos.push(decodificar::<Evento>(&linha).expect("evento válido"));
    }
    let esperados: Vec<Evento> = (0..100).map(|i| evento(i + 1, grande(i))).collect();
    assert_eq!(recebidos.len(), 100, "os 100 e depois EOF");
    assert_eq!(recebidos, esperados);
}

#[tokio::test]
async fn shutdown_depois_de_receber_tudo_recebe_eof_sem_esperar_evento_novo() {
    let daemon = Daemon::subir(vec![CorpoEvento::TurnoIniciado]).await;
    let mut ui = daemon.conectar().await;
    ui.assinar(0).await;
    assert_eq!(ui.receber().await, evento(1, CorpoEvento::TurnoIniciado));

    ui.escrita.shutdown().await.expect("shutdown(Write)");

    let fim = tokio::time::timeout(Duration::from_secs(5), ui.linhas.next_line())
        .await
        .expect("EOF dentro do prazo")
        .expect("ler");
    assert_eq!(fim, None);
}

#[tokio::test]
async fn historico_sobrevive_a_reinicializacao_do_daemon() {
    let estado = DirTemp::novo();
    let arquivo = estado.caminho("diario.sqlite3");
    let abrir = || Publicador::new(Diario::abrir(&arquivo).expect("abre o diário"));
    let primeiro = Daemon::subir_com(
        abrir(),
        vec![CorpoEvento::TurnoIniciado, texto("olá"), pendente("a1")],
    )
    .await;
    primeiro.derrubar().await;

    let segundo = Daemon::subir_com(abrir(), vec![]).await;
    let mut ui = segundo.conectar().await;
    ui.assinar(0).await;

    assert_eq!(ui.receber().await, evento(1, CorpoEvento::TurnoIniciado));
    assert_eq!(ui.receber().await, evento(2, texto("olá")));
    assert_eq!(ui.receber().await, evento(3, pendente("a1")));
    // A Aprovação pendente continua pendente depois do reinício (ADR 0009).
    ui.enviar(&decidir("c1", "a1", Decisao::Aprovar)).await;
    assert_eq!(
        ui.receber().await,
        decidida(4, "a1", "c1", Decisao::Aprovar)
    );
}

/// O `serde_json` lê `51.248178375505404` como `51.24817837550541`: o que
/// sai ao vivo tem que ser o que o replay lê do banco, byte a byte.
#[tokio::test]
async fn entrega_ao_vivo_e_replay_mandam_a_mesma_linha() {
    let daemon = Daemon::subir(vec![CorpoEvento::TurnoIniciado]).await;
    let mut ao_vivo = daemon.conectar().await;
    ao_vivo.assinar(0).await;
    // Já inscrita: o próximo evento chega pelo canal, não pelo replay.
    assert_eq!(
        ao_vivo.receber().await,
        evento(1, CorpoEvento::TurnoIniciado)
    );
    let corpo = CorpoEvento::AprovacaoPendente {
        aprovacao: AprovacaoId("a1".into()),
        ferramenta: "Write".into(),
        entrada: serde_json::json!(51.248_178_375_505_404),
    };
    daemon
        .publicador
        .anexar(thread(), corpo)
        .await
        .expect("anexa");
    let linha_ao_vivo = ao_vivo.receber_linha().await;

    let mut replay = daemon.conectar().await;
    replay.assinar(1).await;

    assert_eq!(linha_ao_vivo, replay.receber_linha().await);
}
