//! Seam: socket Unix do daemon (ADR 0010), visto de fora como a UI o vê.
#![expect(
    clippy::expect_used,
    reason = "auxiliares de teste fora de #[test]; falhar com mensagem é o desejado"
)]

use std::path::PathBuf;
use std::time::Duration;

use agi_daemon::diario::Diario;
use agi_daemon::servidor::Servidor;
use agi_protocolo::{
    AprovacaoId, Comando, ComandoId, CorpoEvento, Decisao, Evento, Sequencia, ThreadId, codificar,
    decodificar,
};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader, Lines};
use tokio::net::UnixStream;
use tokio::net::unix::{OwnedReadHalf, OwnedWriteHalf};

/// Diretório temporário próprio, para não tocar o `XDG_RUNTIME_DIR` real.
struct DirTemp(PathBuf);

impl DirTemp {
    fn novo(nome: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("agi-teste-{nome}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("criar diretório temporário");
        Self(dir)
    }
}

impl Drop for DirTemp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn thread() -> ThreadId {
    ThreadId("t1".into())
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

struct Cliente {
    linhas: Lines<BufReader<OwnedReadHalf>>,
    escrita: OwnedWriteHalf,
}

impl Cliente {
    async fn conectar(diario: Diario, dir: &DirTemp) -> Self {
        let caminho = dir.0.join("daemon.sock");
        let ouvinte = tokio::net::UnixListener::bind(&caminho).expect("bind");
        tokio::spawn(Servidor::new(diario).servir(ouvinte));
        let (leitura, escrita) = UnixStream::connect(&caminho)
            .await
            .expect("conectar")
            .into_split();
        Self {
            linhas: BufReader::new(leitura).lines(),
            escrita,
        }
    }

    async fn enviar(&mut self, cmd: &Comando) {
        self.escrita
            .write_all(codificar(cmd).expect("codifica").as_bytes())
            .await
            .expect("enviar");
    }

    async fn enviar_bruto(&mut self, linha: &str) {
        self.escrita
            .write_all(linha.as_bytes())
            .await
            .expect("enviar");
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
    let dir = DirTemp::novo("replay");
    let mut diario = Diario::new();
    diario
        .anexar(thread(), CorpoEvento::TurnoIniciado)
        .expect("anexa");
    diario
        .anexar(
            thread(),
            CorpoEvento::TextoParcial {
                texto: "olá".into(),
            },
        )
        .expect("anexa");
    diario.anexar(thread(), pendente("a1")).expect("anexa");
    let mut ui = Cliente::conectar(diario, &dir).await;

    // Uma linha inválida antes não derruba a conexão nem o daemon.
    ui.enviar_bruto("{isto não é json\n").await;
    ui.enviar(&Comando::Assinar {
        desde: Sequencia(0),
    })
    .await;

    assert_eq!(ui.receber().await, evento(1, CorpoEvento::TurnoIniciado));
    assert_eq!(
        ui.receber().await,
        evento(
            2,
            CorpoEvento::TextoParcial {
                texto: "olá".into()
            }
        )
    );
    assert_eq!(ui.receber().await, evento(3, pendente("a1")));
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

#[tokio::test]
async fn decidir_duas_vezes_publica_uma_unica_decisao() {
    let dir = DirTemp::novo("decidir");
    let mut diario = Diario::new();
    diario.anexar(thread(), pendente("a1")).expect("anexa");
    diario.anexar(thread(), pendente("a2")).expect("anexa");
    let mut ui = Cliente::conectar(diario, &dir).await;
    ui.enviar(&Comando::Assinar {
        desde: Sequencia(2),
    })
    .await;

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
