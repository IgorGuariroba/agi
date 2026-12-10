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
}

impl Daemon {
    async fn subir(corpos: Vec<CorpoEvento>) -> Self {
        Self::subir_com(Publicador::new(Diario::new()), corpos).await
    }

    async fn subir_com(publicador: Publicador, corpos: Vec<CorpoEvento>) -> Self {
        for corpo in corpos {
            publicador.anexar(thread(), corpo).await.expect("anexa");
        }
        let dir = DirTemp::novo();
        let ouvinte = UnixListener::bind(dir.caminho("d.sock")).expect("bind");
        tokio::spawn(Servidor::new(publicador.clone()).servir(ouvinte));
        Self { dir, publicador }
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
        let linha = tokio::time::timeout(Duration::from_secs(5), self.linhas.next_line())
            .await
            .expect("evento dentro do prazo")
            .expect("ler linha")
            .expect("conexão aberta");
        decodificar(&linha).expect("evento válido")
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

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn replay_concorrente_com_decisoes_de_outra_conexao_nao_tem_lacuna_nem_duplicata() {
    let pendentes = (0..100).map(|i| pendente(&format!("a{i}"))).collect();
    let daemon = Daemon::subir(pendentes).await;
    let mut decisora = daemon.conectar().await;
    let mut leitora = daemon.conectar().await;

    let decidir_tudo = async {
        for i in 0..100 {
            decisora
                .enviar(&decidir(
                    &format!("c{i}"),
                    &format!("a{i}"),
                    Decisao::Aprovar,
                ))
                .await;
        }
    };
    let ler_tudo = async {
        leitora.assinar(0).await;
        let mut recebidos = Vec::new();
        for _ in 0..200 {
            recebidos.push(leitora.receber().await);
        }
        recebidos
    };
    let ((), recebidos) = tokio::join!(decidir_tudo, ler_tudo);

    let seqs: Vec<u64> = recebidos.iter().map(|e| e.seq.0).collect();
    assert_eq!(seqs, (1..=200).collect::<Vec<u64>>());
    assert_eq!(recebidos[99], evento(100, pendente("a99")));
    // As decisões podem chegar em qualquer ordem entre si, mas cada uma uma vez só.
    let mut decididas: Vec<String> = recebidos[100..]
        .iter()
        .map(|e| match &e.corpo {
            CorpoEvento::AprovacaoDecidida { aprovacao, .. } => aprovacao.0.clone(),
            outro => panic!("esperava decisão, veio {outro:?}"),
        })
        .collect();
    decididas.sort();
    let mut esperadas: Vec<String> = (0..100).map(|i| format!("a{i}")).collect();
    esperadas.sort();
    assert_eq!(decididas, esperadas);
}

#[tokio::test]
async fn assinante_lento_alem_do_canal_recebe_tudo_pelo_replay() {
    let daemon = Daemon::subir_com(
        Publicador::com_capacidade(Diario::new(), 2),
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
