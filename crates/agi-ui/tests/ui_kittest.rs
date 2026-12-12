//! Testes headless de UI com `egui_kittest` (Q.5, M1.5, M1.6, M2.1 e M2.7).

use std::time::Duration;

use agi_protocolo::{AprovacaoId, Comando, CorpoEvento, Decisao, Evento, Sequencia, ThreadId};
use agi_ui::atalhos::{AcaoAtalho, MapaAtalhos};
use agi_ui::estado::{EstadoConexao, ProjetoId, ProjetoResumo};
use agi_ui::tela::AppUi;
use agi_ui::transporte::{ConfigConexao, TransporteMemoria, TransporteSocket};
use eframe::egui;
use eframe::egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable as _};

fn ev(seq: u64, thread: &str, corpo: CorpoEvento) -> Evento {
    Evento {
        seq: Sequencia(seq),
        thread: ThreadId(thread.into()),
        corpo,
    }
}

fn pendente(id: &str, ferramenta: &str, arquivo: &str) -> CorpoEvento {
    CorpoEvento::AprovacaoPendente {
        aprovacao: AprovacaoId(id.into()),
        ferramenta: ferramenta.into(),
        entrada: serde_json::json!({"file_path": arquivo}),
    }
}

fn criar_harness() -> Harness<'static, AppUi<TransporteMemoria>> {
    let app = AppUi::new(TransporteMemoria::new(true), MapaAtalhos::default(), None);
    Harness::builder()
        .with_size(egui::vec2(1120.0, 720.0))
        .build_state(|ctx, app| app.desenhar(ctx), app)
}

#[test]
fn tela_atualizacoes_abre_e_exibe_indisponibilidade_como_falha_visivel() {
    let mut harness = criar_harness();
    harness.get_by_label("Atualizações").click();
    harness.run();
    assert!(
        harness
            .query_by_label("Atualizador indisponível.")
            .is_some()
    );
}

#[test]
fn streaming_mostra_texto_parcial_antes_do_fim_do_turno() {
    let mut harness = criar_harness();
    harness
        .state_mut()
        .transporte_mut()
        .empurrar_evento(ev(1, "t1", CorpoEvento::TurnoIniciado));
    harness.state_mut().transporte_mut().empurrar_evento(ev(
        2,
        "t1",
        CorpoEvento::TextoParcial {
            texto: "Analisando ".into(),
        },
    ));
    harness.run();

    assert!(harness.query_by_label("Analisando ").is_some());
    assert!(
        !harness
            .get_by_label("Interromper")
            .accesskit_node()
            .is_disabled()
    );
    assert!(
        harness
            .get_by_label("Enviar")
            .accesskit_node()
            .is_disabled()
    );

    harness.state_mut().transporte_mut().empurrar_evento(ev(
        3,
        "t1",
        CorpoEvento::TextoParcial {
            texto: "arquivos...".into(),
        },
    ));
    harness.run();
    assert!(harness.query_by_label("Analisando arquivos...").is_some());

    harness
        .state_mut()
        .transporte_mut()
        .empurrar_evento(ev(4, "t1", CorpoEvento::TurnoConcluido));
    harness.run();

    assert!(
        harness
            .get_by_label("Interromper")
            .accesskit_node()
            .is_disabled()
    );
    assert!(harness.query_by_label("Concluído").is_some());
    assert!(harness.query_by_label("seq 4").is_some());
}

#[test]
fn enviar_pedido_envia_comando_e_limpa_compositor() {
    let mut harness = criar_harness();

    let campo = harness.get_by_role_and_label(Role::MultilineTextInput, "Pedido");
    campo.click();
    harness.run();
    harness
        .get_by_role_and_label(Role::MultilineTextInput, "Pedido")
        .type_text("Corrigir erro no parser");
    harness.run();

    assert!(
        !harness
            .get_by_label("Enviar")
            .accesskit_node()
            .is_disabled()
    );
    harness.get_by_label("Enviar").click();
    harness.run();

    let enviados = harness.state().transporte().comandos_enviados();
    assert_eq!(enviados.len(), 1);
    assert!(matches!(
        &enviados[0],
        Comando::EnviarPedido { texto, .. } if texto == "Corrigir erro no parser"
    ));

    let valor = harness
        .get_by_role_and_label(Role::MultilineTextInput, "Pedido")
        .value();
    assert_eq!(valor.as_deref(), Some(""));
    assert!(
        harness
            .query_by_label("Enviado ao daemon — aguardando início do Turno")
            .is_some()
    );
    assert!(
        harness
            .query_all_by_label("Corrigir erro no parser")
            .count()
            >= 1
    );
}

#[test]
fn interromper_turno_envia_comando_e_libera_thread() {
    let mut harness = criar_harness();
    harness
        .state_mut()
        .transporte_mut()
        .empurrar_evento(ev(1, "t1", CorpoEvento::TurnoIniciado));
    harness.run();

    harness.get_by_label("Interromper").click();
    harness.run();

    let enviados = harness.state().transporte().comandos_enviados();
    assert_eq!(enviados.len(), 1);
    assert!(matches!(
        &enviados[0],
        Comando::Interromper { thread, .. } if thread == &ThreadId("t1".into())
    ));
    assert!(
        harness
            .get_by_label("Interromper")
            .accesskit_node()
            .is_disabled()
    );
    assert!(harness.query_by_label("Interrompendo...").is_some());

    harness.state_mut().transporte_mut().empurrar_evento(ev(
        2,
        "t1",
        CorpoEvento::TurnoInterrompido,
    ));
    harness.run();

    assert!(harness.query_by_label("Interrompido").is_some());
    harness
        .get_by_role_and_label(Role::MultilineTextInput, "Pedido")
        .click();
    harness.run();
    harness
        .get_by_role_and_label(Role::MultilineTextInput, "Pedido")
        .type_text("Novo pedido");
    harness.run();
    assert!(
        !harness
            .get_by_label("Enviar")
            .accesskit_node()
            .is_disabled()
    );
}

#[test]
fn aprovar_pendencia_envia_decisao_unica_e_atualiza_cartao() {
    let mut harness = criar_harness();
    harness
        .state_mut()
        .transporte_mut()
        .empurrar_evento(ev(1, "t1", CorpoEvento::TurnoIniciado));
    harness.state_mut().transporte_mut().empurrar_evento(ev(
        2,
        "t1",
        pendente("a1", "Write", "x.txt"),
    ));
    harness.run();

    assert!(harness.query_all_by_label("Aprovação pendente").count() >= 1);
    assert!(harness.query_by_label("Ferramenta: Write").is_some());
    assert!(harness.query_by_label_contains("x.txt").is_some());
    assert!(
        harness
            .query_by_label("Sem prazo — aguardando sua decisão")
            .is_some()
    );
    assert_eq!(harness.query_all_by_label("Aprovar").count(), 1);

    harness.get_by_label("Aprovar").click();
    harness.run();

    // Segundo clique ou clique em Recusar deve ser ignorado porque botões ficam desabilitados.
    assert!(
        harness
            .get_by_label("Aprovar")
            .accesskit_node()
            .is_disabled()
    );
    assert!(
        harness
            .get_by_label("Recusar")
            .accesskit_node()
            .is_disabled()
    );

    let enviados = harness.state().transporte().comandos_enviados();
    assert_eq!(enviados.len(), 1);
    let Comando::Decidir {
        comando: cmd_id,
        aprovacao,
        decisao,
    } = enviados[0].clone()
    else {
        panic!("esperado Comando::Decidir");
    };
    assert_eq!(aprovacao, AprovacaoId("a1".into()));
    assert_eq!(decisao, Decisao::Aprovar);

    harness.state_mut().transporte_mut().empurrar_evento(ev(
        3,
        "t1",
        CorpoEvento::AprovacaoDecidida {
            aprovacao,
            comando: cmd_id,
            decisao: Decisao::Aprovar,
        },
    ));
    harness.run();

    assert!(harness.query_by_label("Aprovada").is_some());
    assert_eq!(harness.query_all_by_label("Aprovar").count(), 0);
}

#[test]
fn recusar_pendencia_envia_decisao_recusar() {
    let mut harness = criar_harness();
    harness
        .state_mut()
        .transporte_mut()
        .empurrar_evento(ev(1, "t1", CorpoEvento::TurnoIniciado));
    harness.state_mut().transporte_mut().empurrar_evento(ev(
        2,
        "t1",
        pendente("a2", "Bash", "apagar.sh"),
    ));
    harness.run();

    harness.get_by_label("Recusar").click();
    harness.run();

    let enviados = harness.state().transporte().comandos_enviados();
    assert_eq!(enviados.len(), 1);
    let Comando::Decidir {
        comando: cmd_id,
        aprovacao,
        decisao,
    } = enviados[0].clone()
    else {
        panic!("esperado Comando::Decidir");
    };
    assert_eq!(aprovacao, AprovacaoId("a2".into()));
    assert_eq!(decisao, Decisao::Recusar);

    harness.state_mut().transporte_mut().empurrar_evento(ev(
        3,
        "t1",
        CorpoEvento::AprovacaoDecidida {
            aprovacao,
            comando: cmd_id,
            decisao: Decisao::Recusar,
        },
    ));
    harness.run();

    assert!(harness.query_by_label("Recusada").is_some());
}

#[test]
fn reconexao_e_replay_sem_duplicata_e_aprovacao_unica() {
    let mut harness = criar_harness();
    harness
        .state_mut()
        .transporte_mut()
        .empurrar_evento(ev(1, "t1", CorpoEvento::TurnoIniciado));
    harness.state_mut().transporte_mut().empurrar_evento(ev(
        2,
        "t1",
        CorpoEvento::TextoParcial {
            texto: "Parte 1 ".into(),
        },
    ));
    harness.state_mut().transporte_mut().empurrar_evento(ev(
        3,
        "t1",
        pendente("a1", "Write", "doc.md"),
    ));
    harness.run();

    harness
        .get_by_role_and_label(Role::MultilineTextInput, "Pedido")
        .click();
    harness.run();
    harness
        .get_by_role_and_label(Role::MultilineTextInput, "Pedido")
        .type_text("rascunho preservado");
    harness.run();

    // Clica em Aprovar antes da queda (decisão em voo sem confirmação do daemon).
    harness.get_by_label("Aprovar").click();
    harness.run();
    let comando_original = match &harness.state().transporte().comandos_enviados()[0] {
        Comando::Decidir { comando, .. } => comando.clone(),
        other => panic!("esperado Decidir, recebido {other:?}"),
    };
    harness.state_mut().transporte_mut().limpar_comandos();

    // Queda simulada preserva rascunho e exibe faixa de reconexão.
    harness
        .state_mut()
        .transporte_mut()
        .empurrar_conexao(EstadoConexao::Reconectando {
            tentativa: 1,
            motivo: "queda simulada".into(),
        });
    harness.run();
    assert!(
        harness
            .query_by_label_contains("Desconectado do daemon")
            .is_some()
    );
    assert_eq!(
        harness
            .get_by_role_and_label(Role::MultilineTextInput, "Pedido")
            .value()
            .as_deref(),
        Some("rascunho preservado")
    );

    // Reconecta e recebe replay sobreposto (seq 2 e 3 duplicadas) + seq 4 novo.
    harness
        .state_mut()
        .transporte_mut()
        .empurrar_conexao(EstadoConexao::Conectado);
    harness.state_mut().transporte_mut().empurrar_evento(ev(
        2,
        "t1",
        CorpoEvento::TextoParcial {
            texto: "Parte 1 ".into(),
        },
    ));
    harness.state_mut().transporte_mut().empurrar_evento(ev(
        3,
        "t1",
        pendente("a1", "Write", "doc.md"),
    ));
    harness.state_mut().transporte_mut().empurrar_evento(ev(
        4,
        "t1",
        CorpoEvento::TextoParcial {
            texto: "Parte 2".into(),
        },
    ));
    harness.run();

    assert!(harness.query_by_label("Parte 1 Parte 2").is_some());
    assert_eq!(harness.query_all_by_label("Aprovar").count(), 1);
    assert_eq!(
        harness.state().transporte().ultima_seq_registrada(),
        Sequencia(4)
    );
    // Decisão em voo é reenviada com o mesmo ComandoId idempotente ao reconectar.
    assert!(matches!(
        harness.state().transporte().comandos_enviados(),
        [Comando::Decidir { comando, .. }] if comando == &comando_original
    ));

    // Lacuna de sequência (salta para seq 10) aciona reconexão.
    harness
        .state_mut()
        .transporte_mut()
        .empurrar_evento(ev(10, "t1", CorpoEvento::TurnoConcluido));
    harness.run();
    assert_eq!(harness.state().transporte().reconexoes_solicitadas(), 1);
    assert!(
        harness
            .query_by_label_contains("Lacuna de eventos")
            .is_some()
    );
}

fn digitar_em(
    harness: &mut Harness<'_, AppUi<TransporteMemoria>>,
    role: Role,
    rotulo: &str,
    texto: &str,
) {
    harness.get_by_role_and_label(role, rotulo).click();
    harness.run();
    harness.get_by_role_and_label(role, rotulo).type_text(texto);
    harness.run();
}

fn botao_thread_visivel(harness: &Harness<'_, AppUi<TransporteMemoria>>, titulo: &str) -> bool {
    harness
        .query_by_role_and_label(Role::Button, titulo)
        .is_some()
}

#[test]
fn barra_lateral_multiplas_threads_busca_e_filtros_de_estado() {
    let mut harness = criar_harness();
    harness
        .state_mut()
        .estado_mut()
        .registrar_projeto(ProjetoResumo {
            id: ProjetoId("backend".into()),
            nome: "Backend".into(),
            caminho: None,
        });
    let eventos = [
        ev(1, "t1", CorpoEvento::TurnoIniciado),
        ev(2, "t1", pendente("a1", "Write", "a.rs")),
        ev(3, "t2", CorpoEvento::TurnoIniciado),
        ev(
            4,
            "t2",
            CorpoEvento::TextoParcial {
                texto: "otimizando consulta".into(),
            },
        ),
        ev(
            5,
            "t3",
            CorpoEvento::TurnoFalhou {
                motivo: "erro no teste".into(),
            },
        ),
        ev(6, "t4", CorpoEvento::TurnoConcluido),
    ];
    for e in eventos {
        harness.state_mut().transporte_mut().empurrar_evento(e);
    }
    harness.run();

    harness
        .state_mut()
        .estado_mut()
        .associar_thread_projeto(&ThreadId("t3".into()), ProjetoId("backend".into()));
    harness.run();

    // Rascunho é preservado por Thread ao alternar na barra lateral.
    digitar_em(&mut harness, Role::MultilineTextInput, "Pedido", "nota t1");
    harness
        .get_by_role_and_label(Role::Button, "Thread t2")
        .click();
    harness.run();
    assert_eq!(
        harness
            .get_by_role_and_label(Role::MultilineTextInput, "Pedido")
            .value()
            .as_deref(),
        Some("")
    );

    harness
        .get_by_role_and_label(Role::Button, "Thread t1")
        .click();
    harness.run();
    assert_eq!(
        harness
            .get_by_role_and_label(Role::MultilineTextInput, "Pedido")
            .value()
            .as_deref(),
        Some("nota t1")
    );

    // Filtros de estado.
    harness.get_by_label("Aprovação (1)").click();
    harness.run();
    assert!(botao_thread_visivel(&harness, "Thread t1"));
    assert!(!botao_thread_visivel(&harness, "Thread t2"));

    harness.get_by_label("Falhas (1)").click();
    harness.run();
    assert!(botao_thread_visivel(&harness, "Thread t3"));
    assert!(!botao_thread_visivel(&harness, "Thread t1"));

    harness.get_by_label("Todas (4)").click();
    harness.run();

    // Busca textual + botão Limpar.
    digitar_em(&mut harness, Role::TextInput, "Buscar threads", "consulta");
    assert!(botao_thread_visivel(&harness, "Thread t2"));
    assert!(!botao_thread_visivel(&harness, "Thread t1"));

    harness.get_by_label("Limpar").click();
    harness.run();
    assert!(botao_thread_visivel(&harness, "Thread t1"));

    // Botão + Nova thread.
    harness.get_by_label("+ Nova thread").click();
    harness.run();
    assert_eq!(harness.state().estado().ordem_threads.len(), 5);
}

fn editar_atalho(harness: &mut Harness<'_, AppUi<TransporteMemoria>>, rotulo: &str, novo: &str) {
    harness
        .get_by_role_and_label(Role::TextInput, rotulo)
        .click();
    harness.run();
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    harness.run();
    harness
        .get_by_role_and_label(Role::TextInput, rotulo)
        .type_text(novo);
    harness.run();
    harness.get_by_label("Aplicar").click();
    harness.run();
}

#[test]
fn atalhos_padrao_e_reconfiguracao_na_janela_de_atalhos() {
    let mut harness = criar_harness();

    // Ctrl+N cria Thread local e foca compositor.
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::N);
    harness.run();
    assert_eq!(harness.state().estado().ordem_threads.len(), 1);

    // Ctrl+B alterna visibilidade da barra lateral.
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::B);
    harness.run();
    assert!(!harness.state().barra_lateral_visivel());
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::B);
    harness.run();
    assert!(harness.state().barra_lateral_visivel());

    // Digitar e usar Ctrl+Enter envia pedido sem inserir quebra de linha.
    harness
        .get_by_role_and_label(Role::MultilineTextInput, "Pedido")
        .click();
    harness.run();
    harness
        .get_by_role_and_label(Role::MultilineTextInput, "Pedido")
        .type_text("via atalho");
    harness.run();
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Enter);
    harness.run();
    assert!(matches!(
        harness.state().transporte().comandos_enviados().last(),
        Some(Comando::EnviarPedido { texto, .. }) if texto == "via atalho"
    ));

    // Esc interrompe Turno ativo na thread selecionada.
    let tid = harness
        .state()
        .estado()
        .thread_ativa
        .clone()
        .expect("thread ativa");
    harness
        .state_mut()
        .transporte_mut()
        .empurrar_evento(ev(1, &tid.0, CorpoEvento::TurnoIniciado));
    harness.run();
    harness.key_press(egui::Key::Escape);
    harness.run();
    assert!(matches!(
        harness.state().transporte().comandos_enviados().last(),
        Some(Comando::Interromper { thread, .. }) if thread == &tid
    ));

    // Ctrl+Shift+A aprova pendência ativa.
    harness.state_mut().transporte_mut().empurrar_evento(ev(
        2,
        &tid.0,
        pendente("a1", "Write", "z.txt"),
    ));
    harness.run();
    harness.key_press_modifiers(
        egui::Modifiers::COMMAND | egui::Modifiers::SHIFT,
        egui::Key::A,
    );
    harness.run();
    assert!(matches!(
        harness.state().transporte().comandos_enviados().last(),
        Some(Comando::Decidir {
            decisao: Decisao::Aprovar,
            ..
        })
    ));

    // Abre janela de configuração de atalhos e rejeita conflito.
    harness.get_by_label("Atalhos").click();
    harness.run();
    assert!(harness.state().editor_atalhos_aberto());

    let rotulo_nova = AcaoAtalho::NovaThread.rotulo();
    editar_atalho(&mut harness, rotulo_nova, "Ctrl+K");
    assert!(
        harness
            .query_by_label_contains("conflito de atalho")
            .is_some()
    );

    // Reconfigura Nova Thread para Ctrl+Shift+N.
    editar_atalho(&mut harness, rotulo_nova, "Ctrl+Shift+N");
    assert!(harness.query_by_label("Atalhos aplicados.").is_some());

    harness.get_by_label("Fechar").click();
    harness.run();
    assert!(!harness.state().editor_atalhos_aberto());

    let antes = harness.state().estado().ordem_threads.len();
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::N);
    harness.run();
    assert_eq!(harness.state().estado().ordem_threads.len(), antes);

    harness.key_press_modifiers(
        egui::Modifiers::COMMAND | egui::Modifiers::SHIFT,
        egui::Key::N,
    );
    harness.run();
    assert_eq!(harness.state().estado().ordem_threads.len(), antes + 1);
}

#[test]
fn drop_do_transporte_socket_nao_trava_mesmo_sem_servidor() {
    let caminho = std::env::temp_dir().join(format!("agi-drop-{}", std::process::id()));
    let transporte = TransporteSocket::conectar(
        ConfigConexao {
            caminho_socket: caminho,
            backoff_inicial: Duration::from_millis(200),
            backoff_maximo: Duration::from_millis(500),
        },
        std::sync::Arc::new(|| {}),
    );
    let inicio = std::time::Instant::now();
    drop(transporte);
    assert!(inicio.elapsed() < Duration::from_secs(1));
}

#[test]
fn atalhos_persistem_ao_reabrir_e_restaurar_padroes() {
    let pasta = std::env::temp_dir().join(format!(
        "agi-atalhos-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("relógio")
            .as_nanos()
    ));
    std::fs::create_dir(&pasta).expect("pasta exclusiva");
    let arquivo = pasta.join("atalhos.json");
    let abrir = || {
        let mapa = MapaAtalhos::carregar_arquivo(&arquivo).expect("configuração válida");
        let app = AppUi::new(TransporteMemoria::new(true), mapa, Some(arquivo.clone()));
        Harness::builder()
            .with_size(egui::vec2(1120.0, 720.0))
            .build_state(|ctx, app| app.desenhar(ctx), app)
    };
    let mut janela = abrir();
    janela.get_by_label("Atalhos").click();
    janela.run();
    editar_atalho(&mut janela, AcaoAtalho::NovaThread.rotulo(), "Ctrl+Shift+N");
    drop(janela);
    let mut janela = abrir();
    janela.key_press_modifiers(
        egui::Modifiers::COMMAND | egui::Modifiers::SHIFT,
        egui::Key::N,
    );
    janela.run();
    assert_eq!(janela.state().estado().ordem_threads.len(), 1);
    janela.get_by_label("Atalhos").click();
    janela.run();
    janela.get_by_label("Restaurar padrões").click();
    janela.run();
    drop(janela);
    let janela = abrir();
    for acao in AcaoAtalho::TODAS {
        assert_eq!(
            janela.state().atalhos().combinacao(acao),
            MapaAtalhos::default().combinacao(acao)
        );
    }
    std::fs::remove_dir_all(pasta).expect("limpa configuração temporária");
}

#[test]
fn fila_preserva_opcoes_e_so_envia_uma_vez_apos_reconectar() {
    let mut h = criar_harness();
    h.state_mut()
        .transporte_mut()
        .empurrar_evento(ev(1, "fila", CorpoEvento::TurnoIniciado));
    h.run();
    h.state_mut()
        .estado_mut()
        .threads
        .get_mut(&agi_protocolo::ThreadId("fila".into()))
        .unwrap()
        .modelo = "modelo-a".into();
    h.state_mut()
        .estado_mut()
        .threads
        .get_mut(&agi_protocolo::ThreadId("fila".into()))
        .unwrap()
        .esforco = Some(agi_protocolo::Esforco::High);
    h.get_by_role_and_label(Role::MultilineTextInput, "Pedido")
        .click();
    h.run();
    h.get_by_role_and_label(Role::MultilineTextInput, "Pedido")
        .type_text("depois");
    h.run();
    h.get_by_label("Enfileirar").click();
    h.run();
    assert!(h.query_by_label("Fila desta Thread").is_some());
    h.state_mut()
        .estado_mut()
        .threads
        .get_mut(&agi_protocolo::ThreadId("fila".into()))
        .unwrap()
        .modelo = "modelo-b".into();
    h.state_mut()
        .transporte_mut()
        .empurrar_conexao(EstadoConexao::Conectando);
    h.state_mut()
        .transporte_mut()
        .empurrar_evento(ev(2, "fila", CorpoEvento::TurnoConcluido));
    h.run();
    assert_eq!(h.state().transporte().comandos_enviados(), &[]);
    h.state_mut()
        .transporte_mut()
        .empurrar_conexao(EstadoConexao::Conectado);
    h.run();
    h.state_mut()
        .transporte_mut()
        .empurrar_evento(ev(2, "fila", CorpoEvento::TurnoConcluido));
    h.run();
    assert!(
        matches!(h.state().transporte().comandos_enviados(),[Comando::EnviarPedidoConfigurado{texto,modelo:Some(m),esforco:Some(agi_protocolo::Esforco::High),..}] if texto=="depois" && m=="modelo-a")
    );
}

#[test]
fn fila_pausa_em_falha_e_permite_reordenar_excluir_e_retomar() {
    let mut h = criar_harness();
    h.state_mut()
        .transporte_mut()
        .empurrar_evento(ev(1, "fila", CorpoEvento::TurnoIniciado));
    h.run();
    for pedido in ["primeiro", "segundo"] {
        assert!(
            h.state_mut()
                .estado_mut()
                .preparar_envio_pedido(None, pedido)
                .is_none()
        );
    }
    h.state_mut().transporte_mut().empurrar_evento(ev(
        2,
        "fila",
        CorpoEvento::TurnoFalhou {
            motivo: "erro".into(),
        },
    ));
    h.run();
    assert_eq!(h.state().transporte().comandos_enviados(), &[]);
    h.get_all_by_label("↓").next().expect("mover").click();
    h.run();
    assert_eq!(
        h.state().estado().thread_ativa().expect("ativa").fila[0].texto,
        "segundo"
    );
    h.get_all_by_label("Excluir")
        .next()
        .expect("excluir")
        .click();
    h.run();
    h.get_by_label("Retomar fila").click();
    h.run();
    assert!(
        matches!(h.state().transporte().comandos_enviados(),[Comando::EnviarPedido{texto,..}] if texto=="primeiro")
    );
}

#[test]
fn recusa_devolve_o_pedido_a_fila_pausada_e_ignora_outro_comando() {
    let mut h = criar_harness();
    h.state_mut().estado_mut().modelo = "modelo-a".into();
    h.get_by_role_and_label(Role::MultilineTextInput, "Pedido")
        .click();
    h.run();
    h.get_by_role_and_label(Role::MultilineTextInput, "Pedido")
        .type_text("recusado");
    h.run();
    h.get_by_label("Enviar").click();
    h.run();
    let [
        Comando::EnviarPedidoConfigurado {
            comando, thread, ..
        },
    ] = h.state().transporte().comandos_enviados()
    else {
        panic!("esperava um pedido configurado");
    };
    let recusa = |recusado| agi_protocolo::PedidoRecusado {
        recusado,
        thread: thread.clone(),
        motivo: "daemon encerrando".into(),
    };
    let (alheia, propria) = (
        recusa(agi_protocolo::ComandoId("outro".into())),
        recusa(comando.clone()),
    );

    h.state_mut().transporte_mut().empurrar_recusa(alheia);
    h.run();
    let t = h.state().estado().thread_ativa().expect("ativa");
    assert!(t.fila.is_empty());
    assert_eq!(t.pedidos_aguardando_inicio.len(), 1);

    h.state_mut().transporte_mut().empurrar_recusa(propria);
    h.run();
    let t = h.state().estado().thread_ativa().expect("ativa");
    assert_eq!(t.pedidos_aguardando_inicio.len(), 0);
    assert!(t.fila_pausada);
    assert_eq!(t.fila[0].texto, "recusado");
    assert_eq!(t.fila[0].modelo.as_deref(), Some("modelo-a"));
    // Pausada: nada é reenviado sem o usuário retomar.
    assert_eq!(h.state().transporte().comandos_enviados().len(), 1);
}

fn enviar_um_pedido(h: &mut Harness<'_, AppUi<TransporteMemoria>>) -> Comando {
    h.get_by_role_and_label(Role::MultilineTextInput, "Pedido")
        .click();
    h.run();
    h.get_by_role_and_label(Role::MultilineTextInput, "Pedido")
        .type_text("meu pedido");
    h.run();
    h.get_by_label("Enviar").click();
    h.run();
    h.state().transporte().comandos_enviados()[0].clone()
}

#[test]
fn recusa_apos_turno_de_outro_cliente_nao_perde_o_pedido() {
    let mut h = criar_harness();
    let Comando::EnviarPedido {
        comando, thread, ..
    } = enviar_um_pedido(&mut h)
    else {
        panic!("esperava EnviarPedido");
    };
    // Outro cliente iniciou um Turno antes; o evento dele chega primeiro.
    h.state_mut()
        .transporte_mut()
        .empurrar_evento(ev(1, &thread.0, CorpoEvento::TurnoIniciado));
    h.state_mut()
        .transporte_mut()
        .empurrar_recusa(agi_protocolo::PedidoRecusado {
            recusado: comando,
            thread,
            motivo: "já existe um Turno ativo".into(),
        });
    h.run();
    let t = h.state().estado().thread_ativa().expect("ativa");
    assert_eq!(t.fila.len(), 1);
    assert_eq!(t.fila[0].texto, "meu pedido");
    assert!(t.fila_pausada);
    assert_eq!(t.turnos[0].pedido, None, "o Turno é de outro pedido");
}

#[test]
fn aviso_repetido_de_nao_envio_devolve_o_pedido_uma_unica_vez() {
    let mut h = criar_harness();
    let comando = enviar_um_pedido(&mut h);
    for _ in 0..2 {
        h.state_mut()
            .transporte_mut()
            .empurrar_nao_enviado(comando.clone(), "daemon desconectado");
    }
    h.run();
    let t = h.state().estado().thread_ativa().expect("ativa");
    assert_eq!(t.fila.len(), 1);
    assert_eq!(t.pedidos_aguardando_inicio.len(), 0);

    // Retomado com outro comando, o aviso atrasado do primeiro é ignorado.
    h.get_by_label("Retomar fila").click();
    h.run();
    assert_eq!(h.state().transporte().comandos_enviados().len(), 2);
    h.state_mut()
        .transporte_mut()
        .empurrar_nao_enviado(comando, "atrasado");
    h.run();
    let t = h.state().estado().thread_ativa().expect("ativa");
    assert!(t.fila.is_empty());
    assert_eq!(t.pedidos_aguardando_inicio.len(), 1);
}

fn harness_com_fila(pedidos: &[&str]) -> Harness<'static, AppUi<TransporteMemoria>> {
    let mut h = criar_harness();
    h.state_mut()
        .transporte_mut()
        .empurrar_evento(ev(1, "fila", CorpoEvento::TurnoIniciado));
    h.run();
    for pedido in pedidos {
        let cmd = h
            .state_mut()
            .estado_mut()
            .preparar_envio_pedido(None, pedido);
        assert!(cmd.is_none(), "com Turno ativo o pedido espera na Fila");
    }
    h.run();
    h
}

#[test]
fn excluir_no_quadro_em_que_o_turno_conclui_nao_apaga_o_pedido_seguinte() {
    let mut h = harness_com_fila(&["primeiro", "segundo"]);
    h.get_all_by_label("Excluir")
        .next()
        .expect("excluir")
        .click();
    h.state_mut()
        .transporte_mut()
        .empurrar_evento(ev(2, "fila", CorpoEvento::TurnoConcluido));
    h.run();
    // O primeiro já tinha saído quando o clique terminou: o segundo, que tomou
    // o lugar dele na tela, não pode ser apagado.
    assert!(
        matches!(h.state().transporte().comandos_enviados(), [Comando::EnviarPedido { texto, .. }] if texto == "primeiro")
    );
    let t = h.state().estado().thread_ativa().expect("ativa");
    assert_eq!(t.fila.len(), 1);
    assert_eq!(t.fila[0].texto, "segundo");
}

#[test]
fn evento_final_repetido_nao_envia_o_segundo_pedido_da_fila() {
    let mut h = harness_com_fila(&["primeiro", "segundo"]);
    for _ in 0..2 {
        h.state_mut()
            .transporte_mut()
            .empurrar_evento(ev(2, "fila", CorpoEvento::TurnoConcluido));
        h.run();
    }
    assert_eq!(h.state().transporte().comandos_enviados().len(), 1);
    assert_eq!(
        h.state().estado().thread_ativa().expect("ativa").fila.len(),
        1
    );
}

#[test]
fn recusa_de_envio_ja_atribuido_sobrevive_a_envios_seguintes() {
    let mut h = harness_com_fila(&["primeiro", "segundo"]);
    let concluir = |h: &mut Harness<'_, AppUi<TransporteMemoria>>, seq| {
        h.state_mut().transporte_mut().empurrar_evento(ev(
            seq,
            "fila",
            CorpoEvento::TurnoConcluido,
        ));
        h.run();
    };
    let iniciar = |h: &mut Harness<'_, AppUi<TransporteMemoria>>, seq| {
        h.state_mut()
            .transporte_mut()
            .empurrar_evento(ev(seq, "fila", CorpoEvento::TurnoIniciado));
        h.run();
    };
    // "primeiro" sai e é atribuído a um Turno alheio; "segundo" sai depois.
    concluir(&mut h, 2);
    iniciar(&mut h, 3);
    concluir(&mut h, 4);
    iniciar(&mut h, 5);
    let Comando::EnviarPedido {
        comando, thread, ..
    } = h.state().transporte().comandos_enviados()[0].clone()
    else {
        panic!("esperava EnviarPedido");
    };
    h.state_mut()
        .transporte_mut()
        .empurrar_recusa(agi_protocolo::PedidoRecusado {
            recusado: comando,
            thread,
            motivo: "ocupada".into(),
        });
    h.run();
    let t = h.state().estado().thread_ativa().expect("ativa");
    assert_eq!(t.fila[0].texto, "primeiro");
    assert_eq!(t.turnos[1].pedido, None);
    assert_eq!(t.turnos[2].pedido.as_deref(), Some("segundo"));
}

#[test]
fn controles_de_modelo_e_esforco_definem_o_pedido() {
    let mut h = criar_harness();
    h.get_by_role_and_label(Role::TextInput, "Modelo").click();
    h.run();
    h.get_by_role_and_label(Role::TextInput, "Modelo")
        .type_text("opus");
    h.run();
    h.get_by_role_and_label(Role::ComboBox, "Esforço").click();
    h.run();
    h.get_by_label("high").click();
    h.run();
    let comando = enviar_um_pedido(&mut h);
    assert!(
        matches!(&comando, Comando::EnviarPedidoConfigurado { modelo: Some(m), esforco: Some(agi_protocolo::Esforco::High), .. } if m == "opus"),
        "{comando:?}"
    );
}

#[test]
fn pedido_vazio_que_chega_a_frente_pausa_a_fila_em_vez_de_trava_la() {
    let mut h = harness_com_fila(&["primeiro", "segundo"]);
    let id = h.state().estado().thread_ativa().expect("ativa").id.clone();
    h.state_mut()
        .estado_mut()
        .threads
        .get_mut(&id)
        .expect("thread")
        .fila[1]
        .texto
        .clear();
    for (seq, corpo) in [
        (2, CorpoEvento::TurnoConcluido),
        (3, CorpoEvento::TurnoIniciado),
        (4, CorpoEvento::TurnoConcluido),
    ] {
        h.state_mut()
            .transporte_mut()
            .empurrar_evento(ev(seq, "fila", corpo));
        h.run();
    }
    assert_eq!(h.state().transporte().comandos_enviados().len(), 1);
    assert!(
        h.state()
            .estado()
            .thread_ativa()
            .expect("ativa")
            .fila_pausada
    );
    assert!(h.query_by_label("Retomar fila").is_some());
}

#[test]
fn ambiente_e_diff_reconstroem_dados_do_turno() {
    let mut h = criar_harness();
    for (seq, corpo) in [
        (
            1,
            CorpoEvento::TurnoNoProjeto {
                destino: agi_protocolo::Destino {
                    perfil: agi_protocolo::PerfilPermissao::default(),
                    pasta: Some("/tmp".into()),
                    agente: Some(agi_protocolo::Agente::Claude),
                },
                pedido: "Ajustar a lista".into(),
            },
        ),
        (
            2,
            CorpoEvento::Diff {
                texto: "+ item novo".into(),
            },
        ),
        (
            3,
            CorpoEvento::Uso {
                entrada: 12,
                saida: 7,
            },
        ),
        (4, CorpoEvento::TurnoConcluido),
    ] {
        h.state_mut()
            .transporte_mut()
            .empurrar_evento(ev(seq, "teste", corpo));
    }
    h.run_steps(6);
    h.get_by_label("Ambiente").click();
    h.run_steps(6);
    assert!(h.query_by_label("Tokens · 12 entrada · 7 saída").is_some());
    h.get_by_label("Diff do Turno").click();
    h.run_steps(6);
    assert!(h.query_by_label("+ item novo").is_some());
}

#[test]
fn abre_ferramentas_e_volta_ao_chat_sem_perder_rascunho() {
    let mut h = criar_harness();
    h.state_mut().estado_mut().rascunho_inicial = "texto".into();
    h.get_by_label("Ferramentas").click();
    h.run();
    h.get_by_label("Navegador").click();
    h.run();
    assert!(h.query_by_label("Abrir no navegador").is_some());
    h.get_by_label("Ferramentas").click();
    h.run();
    assert!(h.query_by_label("Abrir no navegador").is_none());
    assert_eq!(h.state().estado().rascunho_inicial, "texto");
}

#[test]
fn atalhos_dos_cinco_modelos_favoritos() {
    let mut h = criar_harness();
    for (i, tecla) in [
        egui::Key::Num1,
        egui::Key::Num2,
        egui::Key::Num3,
        egui::Key::Num4,
        egui::Key::Num5,
    ]
    .into_iter()
    .enumerate()
    {
        let nome = format!("favorito-{i}");
        h.state_mut()
            .estado_mut()
            .favoritos
            .push((None, nome.clone()));
        h.key_press_modifiers(egui::Modifiers::CTRL, tecla);
        h.run();
        assert_eq!(h.state().estado().modelo, nome);
    }
}

#[test]
fn adiar_e_retomar_preserva_o_rascunho() {
    let mut h = criar_harness();
    let id = h.state_mut().estado_mut().criar_thread_local(None);
    h.state_mut()
        .estado_mut()
        .threads
        .get_mut(&id)
        .unwrap()
        .rascunho = "meu pedido".into();
    h.run();
    h.get_by_label("Adiar").click();
    h.run();
    assert!(h.query_by_label("Adiadas (1)").is_some());
    h.get_by_label("Retomar").click();
    h.run();
    assert!(h.query_by_label("Rascunhos (1)").is_some());
    assert_eq!(h.state().estado().threads[&id].rascunho, "meu pedido");
}

#[test]
fn comando_local_nao_vira_pedido_do_agente() {
    let mut h = criar_harness();
    digitar_em(&mut h, Role::MultilineTextInput, "Pedido", "/arquivos");
    h.get_by_label("Enviar").click();
    h.run();
    assert!(h.query_by_label("Arquivos").is_some());
    assert_eq!(h.state().transporte().comandos_enviados(), []);
}

#[test]
fn pedido_com_dez_imagens_mantem_ordem_e_destino() {
    use agi_protocolo::Imagem;
    let mut h = criar_harness();
    let estado = h.state_mut().estado_mut();
    let id = estado.abrir_projeto("/tmp/projeto".into());
    let imagens: Vec<_> = (0..10).map(|n| Imagem(format!("/9j/{n}").into())).collect();
    estado
        .threads
        .get_mut(&id)
        .unwrap()
        .imagens
        .clone_from(&imagens);
    let cmd = estado.preparar_envio_pedido(Some(id), "");
    assert!(
        matches!(cmd,Some(Comando::EnviarComImagens{imagens:ref dados,destino:Some(ref d),..}) if *dados==imagens && d.pasta.as_deref()==Some(std::path::Path::new("/tmp/projeto")))
    );
}

#[test]
fn preferencias_por_maquina_nao_restauram_acesso_total() {
    use agi_protocolo::{Agente, PerfilPermissao};
    let pasta = tempfile::tempdir().unwrap();
    let arquivo = pasta.path().join("filas.json");
    let mut h = criar_harness();
    h.state_mut().configurar_filas(arquivo.clone());
    let e = h.state_mut().estado_mut();
    e.favoritos.push((Some(Agente::Codex), "meu-modelo".into()));
    let id = e.criar_thread_local(None);
    e.threads.get_mut(&id).unwrap().perfil = PerfilPermissao::AcessoTotal;
    h.run();
    let mut outra = criar_harness();
    outra.state_mut().configurar_filas(arquivo);
    assert_eq!(
        outra.state().estado().favoritos,
        h.state().estado().favoritos
    );
    outra.state_mut().estado_mut().criar_thread_local(None);
    assert_eq!(
        outra.state().estado().thread_ativa().unwrap().perfil,
        PerfilPermissao::Supervisionado
    );
}

#[test]
fn ferramentas_navega_abas_arquivos_links_paralelo_e_modos() {
    let pasta = tempfile::tempdir().unwrap();
    let sub = pasta.path().join("src");
    std::fs::create_dir_all(&sub).unwrap();
    std::fs::write(sub.join("lib.rs"), "pub fn soma() -> i32 { 42 }\n").unwrap();
    std::fs::create_dir_all(pasta.path().join(".agents/skills/revisar")).unwrap();
    std::fs::write(pasta.path().join(".agents/skills/revisar/SKILL.md"), "# ok").unwrap();

    let mut h = criar_harness();
    let id = h
        .state_mut()
        .estado_mut()
        .abrir_projeto(pasta.path().to_path_buf());
    h.state_mut().transporte_mut().empurrar_evento(ev(
        1,
        &id.0,
        CorpoEvento::TurnoNoProjeto {
            destino: agi_protocolo::Destino {
                pasta: Some(pasta.path().to_path_buf()),
                ..Default::default()
            },
            pedido: "Ver https://exemplo.org/docs.".into(),
        },
    ));
    h.state_mut().transporte_mut().empurrar_evento(ev(
        2,
        &id.0,
        CorpoEvento::TextoParcial {
            texto: "Veja http://localhost:3000/status".into(),
        },
    ));
    h.state_mut()
        .transporte_mut()
        .empurrar_evento(ev(3, &id.0, CorpoEvento::TurnoConcluido));
    h.run();

    // Abre Ferramentas e navega por Itens vinculados.
    h.get_by_label("Ferramentas").click();
    h.run();
    h.get_by_label("Itens vinculados").click();
    h.run();
    assert!(h.query_by_label("https://exemplo.org/docs").is_some());
    assert!(h.query_by_label("http://localhost:3000/status").is_some());

    // Abre Arquivos via botão "+" -> Arquivos, entra em subpasta, referencia e lê arquivo.
    h.get_by_label("+").click();
    h.run();
    h.get_by_label("Arquivos").click();
    h.run();
    h.get_by_label("src/").click();
    h.run();
    h.get_by_label("@").click();
    h.run();
    assert!(
        h.state().estado().threads[&id]
            .rascunho
            .contains("@src/lib.rs")
    );
    h.get_by_label("lib.rs").click();
    h.run();
    assert!(h.query_by_label_contains("pub fn soma()").is_some());
    h.get_by_label("↑ Pasta superior").click();
    h.run();

    // Abre Terminal PTY no projeto local.
    h.get_by_label("+").click();
    h.run();
    h.get_by_label("Terminal").click();
    h.run();

    // Abre Navegador, Pull request, Dispositivo e alterna modos Embaixo / Ampliar.
    for aba in ["Navegador", "Pull request", "Dispositivo"] {
        h.get_by_label("+").click();
        h.run();
        h.get_by_label(aba).click();
        h.run();
    }
    assert!(h.query_by_label("Conectar dispositivo").is_some());
    h.get_by_label("Embaixo").click();
    h.run();
    h.get_by_label("Ampliar").click();
    h.run();
    h.get_by_label("Ampliar").click();
    h.run();
    h.get_by_label("Embaixo").click();
    h.run();

    // Abre menu $ Skills e insere a skill do projeto no rascunho.
    h.get_by_label("$ Skills").click();
    h.run();
    h.get_by_label("revisar").click();
    h.run();
    assert!(
        h.state().estado().threads[&id]
            .rascunho
            .contains("$revisar")
    );

    // Fecha abas com × e oculta o painel.
    loop {
        let clicou = if let Some(fechar) = h.query_all_by_label("×").next() {
            fechar.click();
            true
        } else {
            false
        };
        if !clicou {
            break;
        }
        h.run();
    }
    h.get_by_label("Ocultar").click();
    h.run();
    assert!(h.query_by_label("Ocultar").is_none());
}

#[test]
fn ferramentas_chat_paralelo_e_menu_comandos() {
    let mut h = criar_harness();
    let id = h.state_mut().estado_mut().criar_thread_local(None);
    h.run();

    // Abre Chat paralelo pelo menu / Comandos.
    h.get_by_label("/ Comandos").click();
    h.run();
    h.get_by_label("/paralelo").click();
    h.run();

    // Cria conversa paralela, escreve rascunho e envia em paralelo.
    h.get_by_label("Nova conversa paralela").click();
    h.run();
    assert!(h.query_by_label("Enviar em paralelo").is_some());
    let paralela = h
        .state()
        .estado()
        .ordem_threads
        .iter()
        .find(|t| **t != id)
        .unwrap()
        .clone();
    h.state_mut()
        .estado_mut()
        .threads
        .get_mut(&paralela)
        .unwrap()
        .rascunho = "pedido paralelo".into();
    h.run();
    h.get_by_label("Enviar em paralelo").click();
    h.run();
    assert_ne!(h.state().transporte().comandos_enviados(), []);

    // Abre e fecha o menu Escolher Thread, depois abre /links.
    h.get_by_label("Escolher Thread").click();
    h.run();
    h.get_by_label("Escolher Thread").click();
    h.run();
    h.get_by_label("/ Comandos").click();
    h.run();
    h.get_by_label("/links").click();
    h.run();
    assert!(
        h.query_by_label("Os links da conversa aparecerão aqui.")
            .is_some()
    );
}

#[test]
fn anexos_na_ui_exibe_miniatura_e_remove() {
    use agi_protocolo::Imagem;
    use base64::{Engine as _, engine::general_purpose::STANDARD};

    let mut bytes = Vec::new();
    let img = image::RgbaImage::from_pixel(4, 4, image::Rgba([80, 160, 240, 255]));
    image::DynamicImage::ImageRgba8(img)
        .write_to(
            &mut std::io::Cursor::new(&mut bytes),
            image::ImageFormat::Png,
        )
        .unwrap();
    let valida = Imagem(STANDARD.encode(bytes).into());
    let invalida = Imagem("invalido".into());

    let mut h = criar_harness();
    let id = h.state_mut().estado_mut().criar_thread_local(None);
    h.state_mut()
        .estado_mut()
        .threads
        .get_mut(&id)
        .unwrap()
        .imagens = vec![valida, invalida];
    h.run();
    assert!(h.query_by_label("Imagem inválida").is_some());
    assert_eq!(h.state().estado().threads[&id].imagens.len(), 2);

    // Clica em × para remover a primeira imagem.
    h.get_all_by_label("×").next().unwrap().click();
    h.run();
    assert_eq!(h.state().estado().threads[&id].imagens.len(), 1);
}

#[test]
fn ambiente_git_lista_branches_diff_e_scripts() {
    use std::process::Command;

    let pasta = tempfile::tempdir().unwrap();
    let git = |args: &[&str]| {
        let mut cmd = Command::new("git");
        cmd.current_dir(pasta.path())
            .env_remove("GIT_DIR")
            .env_remove("GIT_WORK_TREE")
            .env_remove("GIT_INDEX_FILE")
            .args(args);
        assert!(cmd.status().unwrap().success(), "git {args:?}");
    };
    git(&["init", "-b", "main"]);
    git(&["config", "user.name", "Teste"]);
    git(&["config", "user.email", "teste@example.com"]);
    std::fs::write(pasta.path().join("README.md"), "linha 1\n").unwrap();
    std::fs::write(
        pasta.path().join("package.json"),
        r#"{"scripts":{"test":"echo ok"}}"#,
    )
    .unwrap();
    git(&["add", "."]);
    git(&["commit", "-m", "inicial"]);
    git(&["branch", "outra"]);
    std::fs::write(pasta.path().join("README.md"), "linha 1\nlinha 2\n").unwrap();

    let mut h = criar_harness();
    h.state_mut()
        .estado_mut()
        .abrir_projeto(pasta.path().to_path_buf());
    h.run();
    h.get_by_label("Ambiente").click();
    // Aguarda coleta em thread secundária do painel de Ambiente (com spinner ativo).
    for _ in 0..80 {
        h.step();
        if h.query_by_label_contains("README.md").is_some() {
            break;
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    h.run();
    assert!(h.query_by_label_contains("main").is_some());
    assert!(h.query_by_label_contains("README.md").is_some());
    if let Some(btn) = h.query_by_label("Colunas") {
        btn.click();
        h.run();
    }
}

#[test]
fn modo_remoto_restringe_ferramentas_locais() {
    let mut h = criar_harness();
    h.state_mut().marcar_remota();
    h.run();
    assert!(h.query_by_label("Ambiente").is_none());

    h.get_by_label("$ Skills").click();
    h.run();
    assert!(
        h.query_by_label("Digite $nome para referenciar uma skill remota.")
            .is_some()
    );

    h.get_by_label("Ferramentas").click();
    h.run();
    h.get_by_label("Diff").click();
    h.run();
    assert!(
        h.query_by_label("Diff local indisponível via SSH")
            .is_some()
    );
}
