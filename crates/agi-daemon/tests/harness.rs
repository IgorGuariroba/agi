//! Seam: registro e consulta de edições de harness pelo socket Unix (ADR 0010 / ADR 0011).
#![expect(
    clippy::expect_used,
    reason = "auxiliares de teste fora de #[test]; falhar com mensagem é o desejado"
)]

mod comum;

use std::path::Path;
use std::time::Duration;

use agi_daemon::diario::{Diario, EdicaoHarness};
use agi_daemon::publicador::Publicador;
use agi_daemon::servidor::Servidor;
use agi_protocolo::{
    Comando, ComandoId, RegistroEdicaoHarness, RespostaHarness, ResultadoHarness, Sequencia,
    codificar, decodificar,
};
use comum::DirTemp;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader, Lines};
use tokio::net::unix::{OwnedReadHalf, OwnedWriteHalf};
use tokio::net::{UnixListener, UnixStream};

struct Daemon {
    rt: tokio::runtime::Runtime,
    publicador: Publicador,
    servidor: tokio::task::JoinHandle<std::io::Result<()>>,
    caminho_socket: std::path::PathBuf,
}

impl Daemon {
    fn abrir(caminho_banco: &Path, caminho_socket: &Path) -> Self {
        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .expect("runtime tokio");
        let diario = Diario::abrir(caminho_banco).expect("abre sqlite");
        let publicador = Publicador::new(diario);
        let sock = caminho_socket.to_path_buf();
        let ouvinte = rt.block_on(async move { UnixListener::bind(&sock).expect("bind socket") });
        let servidor = rt.spawn(Servidor::new(publicador.clone()).servir(ouvinte));
        Self {
            rt,
            publicador,
            servidor,
            caminho_socket: caminho_socket.to_path_buf(),
        }
    }

    fn derrubar(self) {
        self.servidor.abort();
        let _ = self.rt.block_on(self.servidor);
        drop(self.publicador);
        drop(self.rt);
        let _ = std::fs::remove_file(&self.caminho_socket);
    }

    fn conectar(&self) -> Cliente {
        let sock = self.caminho_socket.clone();
        let stream = self
            .rt
            .block_on(async move { UnixStream::connect(&sock).await.expect("conectar") });
        let (leitura, escrita) = stream.into_split();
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
        let linha = codificar(cmd).expect("codifica");
        self.enviar_bruto(linha.as_bytes()).await;
    }

    async fn enviar_bruto(&mut self, bytes: &[u8]) {
        self.escrita.write_all(bytes).await.expect("envia");
    }

    async fn receber_resposta(&mut self) -> RespostaHarness {
        let linha = tokio::time::timeout(Duration::from_secs(5), self.linhas.next_line())
            .await
            .expect("resposta dentro do prazo")
            .expect("ler linha")
            .expect("conexão aberta");
        decodificar(&linha).expect("resposta harness válida")
    }

    async fn registrar(&mut self, comando: &str, registro: &EdicaoHarness) -> RespostaHarness {
        self.enviar(&Comando::RegistrarEdicaoHarness {
            comando: ComandoId(comando.into()),
            registro: Box::new(registro.clone()),
        })
        .await;
        self.receber_resposta().await
    }

    async fn listar(
        &mut self,
        comando: &str,
        problema_id: Option<&str>,
        split: Option<&str>,
    ) -> RespostaHarness {
        self.enviar(&Comando::ListarEdicoesHarness {
            comando: ComandoId(comando.into()),
            problema_id: problema_id.map(str::to_owned),
            split: split.map(str::to_owned),
            depois_de: 0,
        })
        .await;
        self.receber_resposta().await
    }
}

fn listadas(comando: &str, registros: Vec<(u64, EdicaoHarness)>) -> RespostaHarness {
    RespostaHarness {
        comando: ComandoId(comando.into()),
        resultado: ResultadoHarness::EdicoesListadas {
            registros: registros
                .into_iter()
                .map(|(seq, registro)| RegistroEdicaoHarness { seq, registro })
                .collect(),
            mais: false,
        },
    }
}

fn exemplo(problema_id: &str, split: &str, decisao: &str, timestamp: &str) -> EdicaoHarness {
    EdicaoHarness {
        problema_id: problema_id.into(),
        descricao: "O resumo do contexto perde critérios de aceite.".into(),
        edicao_proposta: "Copiar os critérios de aceite para o fim do resumo.".into(),
        justificativa: "Manter os critérios visíveis reduz omissões.".into(),
        resultado_previsto: "Reduzir omissões de 3 para 1 em 10 tarefas.".into(),
        resultado_observado: "1 de 10 tarefas omitiu um critério.".into(),
        decisao: decisao.into(),
        conjunto: "tarefas-de-resumo-v1".into(),
        split: split.into(),
        modelo: "modelo-de-exemplo-v1".into(),
        timestamp: timestamp.into(),
    }
}

#[test]
fn registra_e_lista_em_ordem_sem_entrar_no_diario_de_eventos() {
    let dir = DirTemp::novo();
    let daemon = Daemon::abrir(&dir.caminho("diario.sqlite"), &dir.caminho("daemon.sock"));
    let mut solicitante = daemon.conectar();
    let mut assinante = daemon.conectar();

    let e1 = exemplo("p-alpha", "evolve", "aceita", "2026-12-10T10:00:00Z");
    let e2 = exemplo("p-beta", "held-out", "rejeitada", "2026-12-10T11:00:00Z");

    daemon.rt.block_on(async {
        assinante
            .enviar(&Comando::Assinar {
                desde: Sequencia(0),
            })
            .await;
        // A assinatura precisa estar ativa antes de qualquer resposta privada.
        tokio::time::timeout(Duration::from_secs(5), async {
            while !daemon.publicador.tem_assinantes() {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        })
        .await
        .expect("assinatura ativa");

        assert_eq!(
            solicitante.registrar("r1", &e1).await,
            RespostaHarness {
                comando: ComandoId("r1".into()),
                resultado: ResultadoHarness::EdicaoRegistrada { seq: 1 },
            }
        );
        assert_eq!(
            solicitante.registrar("r2", &e2).await,
            RespostaHarness {
                comando: ComandoId("r2".into()),
                resultado: ResultadoHarness::EdicaoRegistrada { seq: 2 },
            }
        );

        // Nada entrou no diário de Eventos e o assinante não recebeu respostas privadas.
        assert_eq!(daemon.publicador.ultima().await, Sequencia(0));
        let silencio =
            tokio::time::timeout(Duration::from_millis(100), assinante.linhas.next_line()).await;
        assert!(
            silencio.is_err(),
            "assinante não deve receber respostas privadas"
        );

        assert_eq!(
            solicitante.listar("l-evolve", None, None).await,
            listadas("l-evolve", vec![(1, e1)]),
            "held-out só com pedido explícito"
        );
        assert_eq!(
            solicitante
                .listar("l-held-out", None, Some("held-out"))
                .await,
            listadas("l-held-out", vec![(2, e2)])
        );
    });

    drop(solicitante);
    drop(assinante);
    daemon.derrubar();
}

#[test]
fn pagina_a_listagem_pelo_socket() {
    let dir = DirTemp::novo();
    let daemon = Daemon::abrir(&dir.caminho("diario.sqlite"), &dir.caminho("daemon.sock"));
    let mut cliente = daemon.conectar();
    let registro = exemplo("p-alpha", "evolve", "aceita", "2026-01-15T10:30:00Z");

    daemon.rt.block_on(async {
        for i in 1..=51 {
            cliente.registrar(&format!("r{i}"), &registro).await;
        }
        let mut seqs = Vec::new();
        for (depois_de, esperado_mais) in [(0, true), (50, false)] {
            cliente
                .enviar(&Comando::ListarEdicoesHarness {
                    comando: ComandoId(format!("l{depois_de}")),
                    problema_id: None,
                    split: None,
                    depois_de,
                })
                .await;
            let ResultadoHarness::EdicoesListadas { registros, mais } =
                cliente.receber_resposta().await.resultado
            else {
                panic!("esperava listagem");
            };
            assert_eq!(mais, esperado_mais);
            seqs.extend(registros.iter().map(|r| r.seq));
        }
        assert_eq!(seqs, (1..=51).collect::<Vec<_>>());
    });

    drop(cliente);
    daemon.derrubar();
}

#[test]
fn filtra_por_problema_e_split() {
    let dir = DirTemp::novo();
    let daemon = Daemon::abrir(&dir.caminho("diario.sqlite"), &dir.caminho("daemon.sock"));
    let mut cliente = daemon.conectar();

    let e1 = exemplo("p-alpha", "evolve", "aceita", "2026-12-10T10:00:00Z");
    let e2 = exemplo("p-alpha", "held-out", "rejeitada", "2026-12-10T11:00:00Z");
    let e3 = exemplo("p-beta", "evolve", "aceita", "2026-12-10T12:00:00Z");

    daemon.rt.block_on(async {
        for (cid, reg) in [("r1", &e1), ("r2", &e2), ("r3", &e3)] {
            let _ = cliente.registrar(cid, reg).await;
        }

        assert_eq!(
            cliente.listar("l-prob", Some("p-alpha"), None).await,
            listadas("l-prob", vec![(1, e1.clone())])
        );

        assert_eq!(
            cliente.listar("l-evolve", None, Some("evolve")).await,
            RespostaHarness {
                comando: ComandoId("l-evolve".into()),
                resultado: ResultadoHarness::EdicoesListadas {
                    registros: vec![
                        RegistroEdicaoHarness {
                            seq: 1,
                            registro: e1,
                        },
                        RegistroEdicaoHarness {
                            seq: 3,
                            registro: e3,
                        },
                    ],
                    mais: false,
                },
            }
        );

        assert_eq!(
            cliente
                .listar("l-ambos", Some("p-alpha"), Some("held-out"))
                .await,
            RespostaHarness {
                comando: ComandoId("l-ambos".into()),
                resultado: ResultadoHarness::EdicoesListadas {
                    registros: vec![RegistroEdicaoHarness {
                        seq: 2,
                        registro: e2,
                    }],
                    mais: false,
                },
            }
        );
    });

    drop(cliente);
    daemon.derrubar();
}

#[test]
fn recusa_registro_e_filtro_invalidos_sem_derrubar_conexao() {
    let dir = DirTemp::novo();
    let daemon = Daemon::abrir(&dir.caminho("diario.sqlite"), &dir.caminho("daemon.sock"));
    let mut cliente = daemon.conectar();

    let valido = exemplo("p-alpha", "evolve", "aceita", "2026-12-10T10:00:00Z");
    daemon.rt.block_on(async {
        let _ = cliente.registrar("r-ok", &valido).await;

        let mut ts_invalido = valido.clone();
        ts_invalido.timestamp = "2026-+1-10T12:30:00Z".into();
        let resp_ts = cliente.registrar("r-ts-ruim", &ts_invalido).await;
        assert_eq!(resp_ts.comando, ComandoId("r-ts-ruim".into()));
        assert!(
            matches!(
                resp_ts.resultado,
                ResultadoHarness::Recusado { ref motivo } if motivo.contains("timestamp")
            ),
            "motivo inesperado: {resp_ts:?}"
        );

        let resp_split = cliente.listar("l-split-ruim", None, Some("ambos")).await;
        assert_eq!(resp_split.comando, ComandoId("l-split-ruim".into()));
        assert!(
            matches!(
                resp_split.resultado,
                ResultadoHarness::Recusado { ref motivo } if motivo.contains("split")
            ),
            "motivo inesperado: {resp_split:?}"
        );

        // JSON malformado / campo desconhecido não derruba a conexão.
        cliente
            .enviar_bruto(
                b"{\"v\":1,\"dados\":{\"tipo\":\"registrar_edicao_harness\",\"comando\":\"x\",\"registro\":{\"extra\":1}}}\n",
            )
            .await;

        assert_eq!(
            cliente.listar("l-apos-erros", None, None).await,
            RespostaHarness {
                comando: ComandoId("l-apos-erros".into()),
                resultado: ResultadoHarness::EdicoesListadas {
                    registros: vec![RegistroEdicaoHarness {
                        seq: 1,
                        registro: valido,
                    }],
                    mais: false,
                },
            }
        );
    });

    drop(cliente);
    daemon.derrubar();
}

#[test]
fn persiste_edicoes_e_sequencia_ao_reabrir_daemon() {
    let dir = DirTemp::novo();
    let banco = dir.caminho("diario.sqlite");
    let e1 = exemplo("p-alpha", "evolve", "aceita", "2026-12-10T10:00:00Z");
    let e2 = exemplo("p-beta", "held-out", "rejeitada", "2026-12-10T11:00:00Z");

    {
        let daemon = Daemon::abrir(&banco, &dir.caminho("daemon1.sock"));
        let mut cliente = daemon.conectar();
        daemon.rt.block_on(async {
            let _ = cliente.registrar("r1", &e1).await;
            let _ = cliente.registrar("r2", &e2).await;
        });
        drop(cliente);
        daemon.derrubar();
    }

    let daemon2 = Daemon::abrir(&banco, &dir.caminho("daemon2.sock"));
    let mut cliente2 = daemon2.conectar();
    daemon2.rt.block_on(async {
        assert_eq!(
            cliente2.listar("l-reaberto", None, None).await,
            listadas("l-reaberto", vec![(1, e1)])
        );
        assert_eq!(
            cliente2.listar("l-held-out", None, Some("held-out")).await,
            listadas("l-held-out", vec![(2, e2)])
        );

        let e3 = exemplo("p-gamma", "evolve", "rejeitada", "2024-02-29T23:59:59Z");
        assert_eq!(
            cliente2.registrar("r3", &e3).await,
            RespostaHarness {
                comando: ComandoId("r3".into()),
                resultado: ResultadoHarness::EdicaoRegistrada { seq: 3 },
            }
        );
    });

    drop(cliente2);
    daemon2.derrubar();
}
