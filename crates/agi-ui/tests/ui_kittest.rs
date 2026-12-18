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

/// Preferências já salvas: pula a configuração inicial de Agentes.
fn ja_usou_o_app(pasta: &std::path::Path) {
    let arquivo = pasta.join("dispositivo.json");
    if !arquivo.exists() {
        assert!(std::fs::write(arquivo, "{}").is_ok(), "preferências");
    }
}

fn criar_harness() -> Harness<'static, AppUi<TransporteMemoria>> {
    let app = AppUi::new(TransporteMemoria::new(true), MapaAtalhos::default(), None);
    criar_harness_com_app(app)
}

fn criar_harness_com_app(
    app: AppUi<TransporteMemoria>,
) -> Harness<'static, AppUi<TransporteMemoria>> {
    Harness::builder()
        // O carregamento assíncrono de imagens pode coincidir com o foco de um campo.
        .with_max_steps(8)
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
    assert!(harness.query_by_label("Enviar").is_none());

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

    assert!(harness.query_by_label("Interromper").is_none());
    assert!(harness.query_by_label("Concluído").is_some());
    assert_eq!(harness.state().estado().ultima_seq, Sequencia(4));
}

#[test]
fn acoes_de_resposta_preservam_a_origem_e_limitam_o_fork() {
    // O botão de ouvir só existe com um provedor de voz ativo.
    let pasta = tempfile::tempdir().expect("pasta");
    std::fs::write(
        pasta.path().join("dispositivo.json"),
        r#"{"voz":{"provedor":"Piper"}}"#,
    )
    .expect("preferências");
    let app = AppUi::new(
        TransporteMemoria::new(true),
        MapaAtalhos::default(),
        Some(pasta.path().join("atalhos.json")),
    );
    let mut h = criar_harness_com_app(app);
    for (i, texto) in ["primeira", "posterior"].into_iter().enumerate() {
        for (j, corpo) in [
            CorpoEvento::TurnoIniciado,
            CorpoEvento::TextoParcial {
                texto: texto.into(),
            },
            CorpoEvento::TurnoConcluido,
        ]
        .into_iter()
        .enumerate()
        {
            h.state_mut()
                .transporte_mut()
                .empurrar_evento(ev((i * 3 + j + 1) as u64, "t1", corpo));
        }
    }
    h.run();
    for nome in ["Copiar mensagem", "Ler em voz alta"] {
        assert_eq!(h.query_all_by_label(nome).count(), 2);
    }
    h.query_all_by_label("Responder a esta resposta")
        .next()
        .unwrap()
        .click();
    h.run();
    assert_eq!(
        h.state().estado().thread_ativa().unwrap().rascunho,
        "> primeira\n\n"
    );
    h.query_all_by_label("Criar fork a partir desta resposta")
        .next()
        .unwrap()
        .click();
    h.run_steps(5);
    let nova = h.state().estado().thread_ativa().unwrap();
    assert_ne!(nova.id.0, "t1");
    assert!(nova.rascunho.contains("primeira"));
    assert!(!nova.rascunho.contains("posterior"));
    assert_eq!(
        h.state().estado().threads[&ThreadId("t1".into())]
            .turnos
            .len(),
        2
    );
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
fn falha_persistente_oferece_recuperacao_sem_detalhes_tecnicos() {
    let mut harness = criar_harness();
    harness
        .state_mut()
        .transporte_mut()
        .empurrar_conexao(EstadoConexao::Reconectando {
            tentativa: 6,
            motivo: "/tmp/teste/agi/daemon.sock".into(),
        });
    harness.run();
    assert!(harness.query_by_label_contains("daemon.sock").is_none());
    harness.get_by_label("Tentar novamente").click();
    harness.run();
    assert_eq!(harness.state().transporte().reconexoes_solicitadas(), 1);
    harness
        .state_mut()
        .transporte_mut()
        .empurrar_conexao(EstadoConexao::Conectado);
    harness.run();
    assert!(harness.query_by_label("Tentar novamente").is_none());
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

    // Queda breve preserva o rascunho sem interromper a conversa.
    harness
        .state_mut()
        .transporte_mut()
        .empurrar_conexao(EstadoConexao::Reconectando {
            tentativa: 1,
            motivo: "queda simulada".into(),
        });
    harness.run();
    assert!(harness.query_by_label("Tentar novamente").is_none());
    assert!(harness.query_by_label_contains("queda simulada").is_none());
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

    assert!(harness.query_by_label("Tentar novamente").is_none());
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
                limite_ate: None,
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

    // Filtros de estado via popover no rodapé da barra lateral.
    harness.get_by_label("Filtros de estado").click();
    harness.run();
    harness.get_by_label("Aprovação (1)").click();
    harness.run();
    assert!(botao_thread_visivel(&harness, "Thread t1"));
    assert!(!botao_thread_visivel(&harness, "Thread t2"));

    harness.get_by_label("Filtros de estado").click();
    harness.run();
    harness.get_by_label("Falhas (1)").click();
    harness.run();
    assert!(botao_thread_visivel(&harness, "Thread t3"));
    assert!(!botao_thread_visivel(&harness, "Thread t1"));

    harness.get_by_label("Filtros de estado").click();
    harness.run();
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
    harness.get_by_label("Nova conversa").click();
    harness.run();
    assert_eq!(harness.state().estado().ordem_threads.len(), 4);
    harness.key_press(egui::Key::Enter);
    harness.run();
    assert_eq!(harness.state().estado().ordem_threads.len(), 5);
}

fn editar_atalho(harness: &mut Harness<'_, AppUi<TransporteMemoria>>, rotulo: &str, novo: &str) {
    if harness
        .query_by_role_and_label(Role::TextInput, rotulo)
        .is_none()
    {
        harness
            .get_by_role_and_label(Role::TextInput, "Pesquisar atalhos de teclado")
            .click();
        harness.run();
        harness
            .get_by_role_and_label(Role::TextInput, "Pesquisar atalhos de teclado")
            .type_text(rotulo);
        harness.run();
        harness.get_by_label(&format!("Editar {rotulo}")).click();
        harness.run();
    }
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
fn atalhos_integrados_mantem_navegacao_e_filtram_por_teclas() {
    let mut h = criar_harness();
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Comma);
    h.run();
    assert!(h.state().editor_atalhos_aberto());
    h.get_by_role_and_label(Role::TextInput, "Pesquisar atalhos de teclado")
        .click();
    h.run();
    h.get_by_role_and_label(Role::TextInput, "Pesquisar atalhos de teclado")
        .type_text("ctrl+k");
    h.run();
    assert!(h.query_by_label("Editar Paleta de comandos").is_some());
    assert!(h.query_by_label("Editar Voltar no histórico").is_none());
    h.get_by_label("Geral").click();
    h.run();
    assert!(!h.state().editor_atalhos_aberto());
    h.get_by_label("Atalhos de teclado").click();
    h.run();
    assert!(h.state().editor_atalhos_aberto());
    h.key_press(egui::Key::Escape);
    h.run();
    assert!(!h.state().editor_atalhos_aberto());
}

#[test]
fn atalhos_padrao_e_reconfiguracao_nas_configuracoes() {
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

    // Ctrl+Shift+Y aprova pendência ativa.
    harness.state_mut().transporte_mut().empurrar_evento(ev(
        2,
        &tid.0,
        pendente("a1", "Write", "z.txt"),
    ));
    harness.run();
    harness.key_press_modifiers(
        egui::Modifiers::COMMAND | egui::Modifiers::SHIFT,
        egui::Key::Y,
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
    harness.get_by_label("Configurações").click();
    harness.run();
    harness.get_by_label("Atalhos de teclado").click();
    harness.run();
    assert!(harness.state().editor_atalhos_aberto());

    let rotulo_nova = AcaoAtalho::NovaThread.rotulo();
    editar_atalho(&mut harness, rotulo_nova, "Ctrl+K");
    assert!(
        harness
            .query_by_label_contains("conflito de atalho")
            .is_some()
    );

    // Reconfigura Nova Thread para Ctrl+Shift+I.
    editar_atalho(&mut harness, rotulo_nova, "Ctrl+Shift+I");
    assert!(harness.query_by_label("Atalhos aplicados.").is_some());

    harness.get_by_label("Fechar configurações").click();
    harness.run();
    assert!(!harness.state().editor_atalhos_aberto());

    let antes = harness.state().estado().ordem_threads.len();
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::N);
    harness.run();
    assert_eq!(harness.state().estado().ordem_threads.len(), antes);

    harness.key_press_modifiers(
        egui::Modifiers::COMMAND | egui::Modifiers::SHIFT,
        egui::Key::I,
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
        ja_usou_o_app(&pasta);
        let app = AppUi::new(TransporteMemoria::new(true), mapa, Some(arquivo.clone()));
        criar_harness_com_app(app)
    };
    let mut janela = abrir();
    janela.get_by_label("Configurações").click();
    janela.run();
    janela.get_by_label("Atalhos de teclado").click();
    janela.run();
    editar_atalho(&mut janela, AcaoAtalho::NovaThread.rotulo(), "Ctrl+Shift+I");
    drop(janela);
    let mut janela = abrir();
    janela.key_press_modifiers(
        egui::Modifiers::COMMAND | egui::Modifiers::SHIFT,
        egui::Key::I,
    );
    janela.run();
    assert_eq!(janela.state().estado().ordem_threads.len(), 1);
    janela.get_by_label("Configurações").click();
    janela.run();
    janela.get_by_label("Atalhos de teclado").click();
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
    h.state_mut().estado_mut().modelo = "modelo-a".into();
    h.state_mut().estado_mut().esforco = Some(agi_protocolo::Esforco::High);
    h.get_by_role_and_label(Role::MultilineTextInput, "Pedido")
        .click();
    h.run();
    h.get_by_role_and_label(Role::MultilineTextInput, "Pedido")
        .type_text("depois");
    h.run();
    h.get_by_label("Enfileirar").click();
    h.run();
    assert!(h.query_by_label("Fila desta Thread").is_some());
    h.state_mut().estado_mut().modelo = "modelo-b".into();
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
            limite_ate: None,
            motivo: "erro".into(),
        },
    ));
    h.run();
    assert_eq!(h.state().transporte().comandos_enviados(), &[]);
    h.get_all_by_label("Mover para baixo")
        .next()
        .expect("mover")
        .click();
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
fn busca_modelo_e_seleciona_agente_no_primeiro_pedido() {
    let mut h = criar_harness();
    h.get_by_label("Modelo e esforço").click();
    h.run();
    h.get_by_role_and_label(Role::TextInput, "Pesquisar modelos")
        .type_text("sonn");
    h.run();
    assert!(h.query_by_label("haiku").is_none());
    h.get_by_label("sonnet").click();
    h.run();
    h.get_by_label("medium").click();
    h.run();
    let comando = enviar_um_pedido(&mut h);
    assert!(
        matches!(comando, Comando::EnviarNoProjeto {destino,modelo:Some(m),esforco:Some(agi_protocolo::Esforco::Medium),..} if destino.agente==Some(agi_protocolo::Agente::Claude) && m=="sonnet")
    );
}

#[test]
fn controles_de_modelo_e_esforco_definem_o_pedido() {
    let mut h = criar_harness();
    h.get_by_label("Modelo e esforço").click();
    h.run();
    h.get_by_label("Adicionar modelo").click();
    h.run();
    h.get_by_role_and_label(Role::TextInput, "Modelo").click();
    h.run();
    h.get_by_role_and_label(Role::TextInput, "Modelo")
        .type_text("opus");
    h.run();
    h.get_by_label("Usar modelo").click();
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
                esforco: None,
                inicio_unix_s: None,
                modelo: None,
                destino: agi_protocolo::Destino {
                    permissao: agi_protocolo::Permissao::Padrao,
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
                janela: None,
                cache: None,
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
fn conversa_exibe_codigo_sem_cercas_e_preserva_o_texto_seguinte() {
    let mut h = criar_harness();
    assert!(h.query_by_label("Em que vamos trabalhar?").is_some());
    assert!(h.query_by_label("Daemon: conectado").is_none());
    let transporte = h.state_mut().transporte_mut();
    transporte.empurrar_evento(ev(1, "t1", CorpoEvento::TurnoIniciado));
    transporte.empurrar_evento(ev(
        2,
        "t1",
        CorpoEvento::TextoParcial {
            texto: "Versão\n```sh\nagi --version\n```\nFim".into(),
        },
    ));
    h.run();
    assert!(h.query_by_label("agi --version").is_some());
    assert!(h.query_by_label("Copiar").is_some());
    assert!(h.query_by_label("Fim").is_some());
}

#[test]
fn icone_de_pasta_alterna_a_abertura_de_projeto() {
    let mut h = criar_harness();
    h.get_by_role_and_label(Role::Button, "Projetos").click();
    h.run();
    assert!(
        h.query_by_role_and_label(Role::Button, "Todos os projetos")
            .is_some()
    );
    assert!(h.query_by_label("Adicionar projeto").is_some());
    h.get_by_label("Adicionar projeto").click();
    h.run();
    assert!(h.query_by_label("Ambientes").is_some());
    h.key_press(egui::Key::Enter);
    h.run();
    assert!(h.query_by_label("Fontes").is_some());
    for fonte in [
        "Novo projeto",
        "Pasta local",
        "URL do Git",
        "Repositório do GitHub",
    ] {
        assert!(h.query_by_role_and_label(Role::Button, fonte).is_some());
    }
    h.key_press(egui::Key::Enter);
    h.run();
    h.event(egui::Event::Text("projeto-teste".into()));
    h.run();
    assert!(h.query_by_label("projeto-teste").is_some());
    h.get_by_label("Voltar no seletor").click();
    h.run();
    assert!(h.query_by_label("Fontes").is_some());
    h.key_press(egui::Key::Backspace);
    h.run();
    assert!(h.query_by_label("Ambientes").is_some());
    h.key_press(egui::Key::Escape);
    h.run();
    assert!(h.query_by_label("Ambientes").is_none());
}

#[test]
fn barra_lateral_v2_historico_prateleiras_concluidas_e_uso() {
    let mut h = criar_harness();
    for i in 1..=12_u64 {
        let tid = format!("c{i}");
        h.state_mut().transporte_mut().empurrar_evento(ev(
            i * 2 - 1,
            &tid,
            CorpoEvento::TurnoIniciado,
        ));
        h.state_mut().transporte_mut().empurrar_evento(ev(
            i * 2,
            &tid,
            CorpoEvento::TurnoConcluido,
        ));
    }
    h.state_mut()
        .transporte_mut()
        .empurrar_evento(ev(25, "ativa", CorpoEvento::TurnoIniciado));
    h.state_mut().transporte_mut().empurrar_evento(ev(
        26,
        "c1",
        CorpoEvento::Uso {
            entrada: 500,
            saida: 120,
            janela: None,
            cache: None,
        },
    ));
    h.run();

    // Marca as 12 threads como concluídas na barra lateral.
    for i in 1..=12_u64 {
        h.state_mut()
            .estado_mut()
            .concluir_thread(&ThreadId(format!("c{i}")));
    }
    h.run();

    // Trabalhando (1) e Concluídas (12) aparecem nas prateleiras inferiores.
    assert!(h.query_by_label("Trabalhando (1)").is_some());
    assert!(h.query_by_label("Concluídas (12)").is_some());

    // Expandir Concluídas exibe até 10 itens e botão "Mostrar mais 2".
    h.get_by_label("Concluídas (12)").click();
    h.run();
    assert!(h.query_by_label("Mostrar mais 2").is_some());
    h.get_by_label("Mostrar mais 2").click();
    h.run();
    assert!(h.query_by_label("Mostrar mais 2").is_none());

    // Navegação voltar / avançar no histórico.
    h.state_mut()
        .estado_mut()
        .selecionar_thread(&ThreadId("c1".into()));
    h.state_mut()
        .estado_mut()
        .selecionar_thread(&ThreadId("ativa".into()));
    h.run();
    h.get_by_label("Voltar").click();
    h.run();
    assert_eq!(h.state().estado().thread_ativa, Some(ThreadId("c1".into())));
    h.get_by_label("Avançar").click();
    h.run();
    assert_eq!(
        h.state().estado().thread_ativa,
        Some(ThreadId("ativa".into()))
    );

    // Popover Uso no rodapé exibe tokens agregados.
    h.get_by_label("Uso").click();
    h.run();
    assert!(h.query_by_label("Uso de tokens").is_some());
    assert!(h.query_by_label("Entrada: 500 · Saída: 120").is_some());
}

#[test]
fn hover_no_cartao_permite_clicar_concluir_e_mover_para_concluidas() {
    let mut h = criar_harness();
    h.state_mut()
        .transporte_mut()
        .empurrar_evento(ev(1, "t1", CorpoEvento::TurnoConcluido));
    h.run();

    // Passa o mouse sobre o cartão para exibir os botões rápidos (Adiar / Concluir).
    h.get_by_role_and_label(Role::Button, "Thread t1").hover();
    h.run();
    h.get_by_label("Concluir Thread t1").click();
    h.run();

    assert!(h.query_by_label("Concluídas (1)").is_some());
    assert!(
        h.state()
            .estado()
            .threads
            .get(&ThreadId("t1".into()))
            .expect("t1")
            .concluida_na_barra
    );
}

#[test]
fn barra_lateral_v2_projetos_adiar_reabrir_chips_e_rodape() {
    let mut h = criar_harness();
    let dir = tempfile::tempdir().expect("pasta projeto");
    let caminho = dir.path().display().to_string();

    // Abre popover Projetos, adiciona um projeto real e verifica chip de filtro.
    h.get_by_role_and_label(Role::Button, "Projetos").click();
    h.run();
    h.get_by_label("Adicionar projeto").click();
    h.run();
    h.key_press(egui::Key::Enter);
    h.run();
    h.key_press(egui::Key::ArrowDown);
    h.run();
    h.key_press(egui::Key::Enter);
    h.run();
    assert!(h.query_by_label("Diretórios").is_some());
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.run();
    h.event(egui::Event::Text(caminho));
    h.run();
    h.get_by_role_and_label(Role::Button, "Adicionar Enter")
        .click();
    let limite = std::time::Instant::now() + Duration::from_secs(3);
    while h.state().estado().filtro_projeto.is_none() && std::time::Instant::now() < limite {
        h.run_steps(1);
    }
    h.run();
    assert!(h.state().estado().filtro_projeto.is_some());

    // Limpa filtro de projeto pelo chip removível.
    let nome_curto = dir
        .path()
        .file_name()
        .expect("nome")
        .to_string_lossy()
        .into_owned();
    let limpar = format!("Limpar filtro {nome_curto}");
    h.get_by_label(&limpar).click();
    h.run();
    assert!(h.state().estado().filtro_projeto.is_none());

    // O cartão aparece quando a conversa deixa de ser um rascunho vazio.
    let ativa = h.state().estado().thread_ativa.clone().unwrap();
    h.state_mut()
        .estado_mut()
        .renomear_thread(&ativa, "Tarefa do projeto");
    h.run();
    // Adiar via botão rápido no hover move a thread para a prateleira Adiadas.
    let tid = h.state().estado().thread_ativa.clone().expect("ativa");
    let titulo = h
        .state()
        .estado()
        .thread_ativa()
        .expect("ativa")
        .titulo_exibido();
    h.get_by_role_and_label(Role::Button, titulo.as_str())
        .hover();
    h.run();
    let adiar = format!("Adiar {titulo}");
    h.get_by_label(&adiar).click();
    h.run();
    assert!(h.query_by_label("Adiadas (1)").is_some());

    // Expande Adiadas e reabre a thread via hover.
    h.get_by_label("Adiadas (1)").click();
    h.run();
    h.get_by_role_and_label(Role::Button, titulo.as_str())
        .hover();
    h.run();
    let reabrir = format!("Reabrir {titulo}");
    h.get_by_label(&reabrir).click();
    h.run();
    assert!(h.query_by_label("Adiadas (1)").is_none());
    assert!(
        h.state()
            .estado()
            .threads
            .get(&tid)
            .expect("thread")
            .adiada_ate_unix_s
            .is_none()
    );

    // Popover Uso sem turnos exibe estado vazio; botão Mudanças no Projeto alterna painel direito.
    h.get_by_label("Uso").click();
    h.run();
    assert!(
        h.query_by_label("Nenhum uso informado pelos Agentes ainda.")
            .is_some()
    );
    h.get_by_role_and_label(Role::Button, "Mudanças no Projeto")
        .click();
    h.run();

    // Ocultar e reabrir barra lateral pelos botões de topo.
    h.get_by_label("Barra lateral").click();
    h.run();
    assert!(!h.state().barra_lateral_visivel());
    h.get_by_label("Barra lateral").click();
    h.run();
    assert!(h.state().barra_lateral_visivel());
}

#[test]
fn anexos_arrastados_podem_ser_removidos_e_enviados_sem_texto() {
    let mut h = criar_harness();
    let dir = tempfile::tempdir().expect("pasta");
    let a = dir.path().join("exemplo um.txt");
    let b = dir.path().join("outro.png");
    for p in [&a, &b, &a] {
        std::fs::write(p, "teste").expect("arquivo");
        h.input_mut().dropped_files.push(egui::DroppedFile {
            path: Some(p.clone()),
            ..Default::default()
        });
    }
    h.run_steps(5);
    assert_eq!(h.query_all_by_label("exemplo um.txt").count(), 1);
    h.get_by_label("Remover outro.png").click();
    h.run_steps(5);
    h.get_by_label("Enviar").click();
    h.run_steps(5);
    assert!(
        matches!(h.state().transporte().comandos_enviados(),[Comando::EnviarMultimodal{anexos,..}] if anexos.len()==1 && anexos[0].nome=="exemplo um.txt" && anexos[0].dados.as_ref()=="teste")
    );
    assert_eq!(
        h.state()
            .estado()
            .thread_ativa()
            .expect("thread")
            .anexos
            .len(),
        0
    );
}

#[test]
fn anexo_ausente_bloqueia_envio_e_mantem_rascunho() {
    let mut h = criar_harness();
    let arquivo = tempfile::NamedTempFile::new().expect("arquivo");
    h.input_mut().dropped_files.push(egui::DroppedFile {
        path: Some(arquivo.path().to_path_buf()),
        ..Default::default()
    });
    h.run_steps(5);
    drop(arquivo);
    h.get_by_label("Enviar").click();
    h.run_steps(5);
    assert_eq!(h.state().transporte().comandos_enviados(), []);
    assert_eq!(
        h.state()
            .estado()
            .thread_ativa()
            .expect("thread")
            .anexos
            .len(),
        1
    );
    assert!(h.query_by_label_contains("arquivo ausente").is_some());
}

#[test]
fn remover_anexo_da_fila_preserva_o_pedido() {
    let mut h = harness_com_fila(&["analise"]);
    let estado = h.state_mut().estado_mut();
    let id = estado.thread_ativa.clone().expect("ativa");
    let t = estado.threads.get_mut(&id).expect("thread");
    t.fila[0]
        .anexos
        .push(agi_protocolo::Anexo::novo("nota.txt".into(), b"texto").expect("anexo"));
    h.run_steps(5);
    h.get_by_label("Remover nota.txt da fila").click();
    h.run_steps(5);
    let t = h.state().estado().thread_ativa().expect("thread");
    assert!(t.fila_pausada);
    assert_eq!(t.fila[0].anexos.len(), 0);
    assert_eq!(t.fila[0].texto, "analise");
}

#[test]
fn superficies_abrem_alternam_e_fecham_sem_perder_abas() {
    let mut h = criar_harness();
    h.get_by_label("Superfícies").click();
    h.run();
    h.get_by_label("Arquivos F").click();
    h.run();
    h.get_by_label("Abrir superfície").click();
    h.run();
    h.get_by_label("Diff D").click();
    h.run();
    h.get_by_label("Fechar Diff").click();
    h.run();
    h.get_by_label("Ampliar painel").click();
    h.run();
    h.get_by_label("Restaurar painel").click();
    h.run();
    h.get_by_label("Superfícies").click();
    h.run();
    assert!(h.query_by_label("Fechar Arquivos").is_none());
    h.get_by_label("Superfícies").click();
    h.run();
    h.get_by_label("Fechar Arquivos").click();
    h.run();
    assert!(h.query_by_label("Abrir uma superfície").is_some());
}

#[test]
fn superficies_chat_paralelo_preserva_conversa_e_rascunho() {
    let mut h = criar_harness();
    let principal = h.state_mut().estado_mut().criar_thread_local(None);
    h.state_mut()
        .estado_mut()
        .threads
        .get_mut(&principal)
        .expect("principal")
        .rascunho = "original".into();
    h.run();
    h.get_by_label("Superfícies").click();
    h.run();
    h.get_by_label("Chat paralelo S").click();
    h.run();
    let outra = h
        .state()
        .estado()
        .ordem_threads
        .last()
        .expect("paralela")
        .clone();
    assert_ne!(principal, outra);
    h.state_mut()
        .estado_mut()
        .threads
        .get_mut(&outra)
        .expect("paralela")
        .rascunho = "segundo pedido".into();
    h.run();
    h.get_by_label("Enviar no chat paralelo").click();
    h.run();
    let estado = h.state().estado();
    assert_eq!(estado.thread_ativa.as_ref(), Some(&principal));
    assert_eq!(estado.threads[&principal].rascunho, "original");
    assert_eq!(estado.threads[&outra].rascunho, "");
    assert_eq!(
        estado.threads[&outra]
            .pedidos_aguardando_inicio
            .front()
            .map(String::as_str),
        Some("segundo pedido")
    );
}

#[test]
fn superficies_atalho_do_seletor_abre_navegador() {
    let mut h = criar_harness();
    h.get_by_label("Superfícies").click();
    h.run();
    h.key_press(egui::Key::B);
    h.run();
    assert!(h.query_by_label("Fechar Navegador").is_some());
}

#[test]
fn detalhes_e_gaveta_sao_independentes_do_painel_direito() {
    let mut h = criar_harness();
    h.key_press_modifiers(
        egui::Modifiers::COMMAND | egui::Modifiers::SHIFT,
        egui::Key::B,
    );
    h.run();
    assert!(h.query_by_label("Linhagem").is_some());
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::J);
    h.run_steps(5);
    assert!(h.query_by_label("Ocultar terminal").is_some());
    assert!(h.query_by_label("Linhagem").is_some());
    h.get_by_label("Ocultar terminal").click();
    h.run_steps(4);
    assert!(h.query_by_label("Ocultar terminal").is_none());
    h.key_press_modifiers(
        egui::Modifiers::COMMAND | egui::Modifiers::ALT,
        egui::Key::B,
    );
    h.run_steps(5);
    assert!(h.query_by_label("Abrir uma superfície").is_some());
    assert!(h.query_by_label("Linhagem").is_none());
}

#[test]
fn seletor_de_aplicativos_move_atalho_para_a_escolha_atual() {
    let mut h = criar_harness();
    h.state_mut().estado_mut().abrir_projeto("/tmp".into());
    h.run_steps(5);
    h.get_by_label("Ambiente").click();
    h.run_steps(5);
    h.get_by_label("Escolher aplicativo").click();
    h.run_steps(5);
    assert!(h.query_by_label("Zed Ctrl+O").is_some());
    h.get_by_label_contains("Arquivos").click();
    h.run_steps(5);
    assert!(h.query_by_label("Abrir no Arquivos").is_some());
    h.get_by_label("Escolher aplicativo").click();
    h.run_steps(5);
    assert!(h.query_by_label("Arquivos Ctrl+O").is_some());
    h.get_by_label_contains("Zed").click();
    h.run_steps(5);
    assert!(h.query_by_label("Abrir no Zed").is_some());
}

#[test]
fn compositor_enter_envia_shift_enter_quebra_linha() {
    let mut h = criar_harness();
    digitar_em(&mut h, Role::MultilineTextInput, "Pedido", "primeira");
    h.key_press_modifiers(egui::Modifiers::SHIFT, egui::Key::Enter);
    h.run();
    h.get_by_label("Pedido").type_text("segunda");
    h.run();
    assert_eq!(h.state().transporte().comandos_enviados(), []);
    h.key_press(egui::Key::Enter);
    h.run();
    assert!(
        matches!(h.state().transporte().comandos_enviados(),[Comando::EnviarPedido{texto,..}] if texto=="primeira\nsegunda")
    );
}

#[test]
fn seletor_filtra_sem_trocar_de_agente_e_aplica_atalho() {
    let mut h = criar_harness();
    h.get_by_label("Modelo e esforço").click();
    h.run();
    h.get_by_label("Claude").click();
    h.run();
    assert_eq!(h.state().estado().modelo, "");
    assert!(h.query_by_label("sonnet").is_some());
    h.key_press_modifiers(egui::Modifiers::CTRL, egui::Key::Num2);
    h.run();
    assert_eq!(h.state().estado().modelo, "sonnet");
    assert!(h.query_by_label("Pesquisar modelos").is_none());
}

#[test]
fn permissao_do_compositor_exige_confirmacao_e_acompanha_apenas_a_conversa() {
    use agi_protocolo::Permissao;
    let mut h = criar_harness();
    h.get_by_label("Permissões da conversa").click();
    h.run();
    assert!(h.query_all_by_label("Supervisionado").next().is_some());
    assert!(h.query_by_label("Auto").is_some());
    h.get_by_label("Acesso total").click();
    h.run();
    h.get_by_label("Cancelar").click();
    h.run();
    h.get_by_label("Aceitar edições automaticamente").click();
    h.run();
    h.key_press(egui::Key::Escape);
    h.run();
    let cmd = enviar_um_pedido(&mut h);
    assert!(h.query_by_label("Permissões da conversa").is_none());
    assert!(
        matches!(cmd,Comando::EnviarNoProjeto{destino,..} if destino.permissao==Permissao::Edicao)
    );
    h.state_mut().estado_mut().criar_thread_local(None);
    assert_eq!(
        h.state().estado().thread_ativa().expect("nova").permissao,
        Permissao::Padrao
    );
}

#[test]
fn luna_para_haiku_mostra_transferencia_e_um_unico_aviso_de_limite() {
    use agi_protocolo::{Agente, Destino};
    let mut h = criar_harness();
    let inicio = |agente, modelo: &str, pedido: &str| CorpoEvento::TurnoNoProjeto {
        esforco: None,
        inicio_unix_s: None,
        destino: Destino {
            agente: Some(agente),
            ..Default::default()
        },
        modelo: Some(modelo.into()),
        pedido: pedido.into(),
    };
    for (i, corpo) in [
        inicio(Agente::Codex, "gpt-6-luna", "Memorize pêssego-731"),
        CorpoEvento::TextoParcial { texto: "OK".into() },
        CorpoEvento::TurnoConcluido,
    ]
    .into_iter()
    .enumerate()
    {
        h.state_mut()
            .transporte_mut()
            .empurrar_evento(ev(i as u64 + 1, "troca", corpo));
    }
    h.run();
    h.get_by_label("Modelo e esforço").click();
    h.run();
    h.get_by_label("haiku").click();
    h.run();
    assert!(
        h.query_by_label("Transferência de contexto pendente")
            .is_some()
    );
    let motivo = "You've hit your weekly limit · resets 9am (America/Sao_Paulo)";
    for (i, corpo) in [
        inicio(Agente::Claude, "haiku", "Qual foi a senha?"),
        CorpoEvento::TextoParcial {
            texto: motivo.into(),
        },
        CorpoEvento::TurnoFalhou {
            limite_ate: None,
            motivo: motivo.into(),
        },
    ]
    .into_iter()
    .enumerate()
    {
        h.state_mut()
            .transporte_mut()
            .empurrar_evento(ev(i as u64 + 4, "troca", corpo));
    }
    h.run();
    assert!(
        h.query_by_label("Transferência de contexto pendente")
            .is_none()
    );
    assert!(h.query_by_label("Transferência de contexto").is_some());
    assert!(h.query_by_label("Limite de uso atingido").is_some());
    assert!(h.query_by_label(motivo).is_none());
    assert_eq!(h.state().estado().threads.len(), 1);
}

#[test]
fn configuracoes_de_threads_salvam_modelo_e_esforco_e_restauram_padrao() {
    let dir = tempfile::tempdir().unwrap();
    let abrir = || {
        ja_usou_o_app(dir.path());
        let app = AppUi::new(
            TransporteMemoria::new(true),
            MapaAtalhos::default(),
            Some(dir.path().join("atalhos.json")),
        );
        criar_harness_com_app(app)
    };
    let mut h = abrir();
    assert_eq!(h.state().estado().modelo, "haiku");
    for nome in [
        "Configurações",
        "Threads",
        "Modelo padrão",
        "sonnet",
        "Esforço de Modelo padrão",
        "High",
        "Fechar configurações",
    ] {
        h.get_by_label(nome).click();
        if nome == "Modelo padrão" {
            // Simula as repinturas dos ícones durante a troca de foco sem
            // depender do escalonamento das threads de decodificação de PNG.
            let inicio = h.ctx.cumulative_frame_nr();
            h.ctx.on_end_pass(
                "ícones dos modelos",
                std::sync::Arc::new(move |ctx| {
                    if ctx.cumulative_frame_nr() < inicio + 6 {
                        ctx.request_repaint();
                    }
                }),
            );
        }
        h.run();
    }
    drop(h);
    let mut h = abrir();
    assert_eq!(h.state().estado().modelo, "sonnet");
    assert_eq!(
        h.state().estado().esforco,
        Some(agi_protocolo::Esforco::High)
    );
    h.get_by_label("Configurações").click();
    h.run();
    h.get_by_label("Threads").click();
    h.run();
    h.get_by_label("Restaurar Modelo").click();
    h.run();
    assert_eq!(h.state().estado().modelo, "haiku");
}

#[test]
fn engrenagem_abre_geral_e_busca_navega_para_threads() {
    let mut h = criar_harness();
    h.get_by_label("Configurações").click();
    h.run();
    for titulo in [
        "Notificações",
        "Barra lateral",
        "Restaurar padrões do dispositivo",
        "Agentes",
        "Código",
    ] {
        assert!(h.query_all_by_label(titulo).next().is_some(), "{titulo}");
    }
    digitar_em(&mut h, Role::TextInput, "Pesquisar configurações", "modelo");
    h.get_by_label("Modelo padrão").click();
    h.run();
    assert!(h.query_by_label("Novas threads").is_some());
    h.get_by_label("Fechar configurações").click();
    h.run();
    h.get_by_label("Configurações").click();
    h.run();
    assert!(h.query_by_label("Notificações").is_some());
}

#[test]
fn atalhos_de_paineis_e_modelos_respeitam_o_foco() {
    use egui::{Key, Modifiers as M};
    let mut h = criar_harness();
    let cmd = M::COMMAND;
    let shift = cmd | M::SHIFT;
    h.key_press_modifiers(cmd, Key::K);
    h.run();
    assert!(h.query_by_label("Pesquisar comandos").is_some());
    h.key_press(Key::Escape);
    h.run();
    assert!(h.query_by_label("Pesquisar comandos").is_none());
    h.key_press_modifiers(shift, Key::M);
    h.run();
    assert!(h.query_by_label("Pesquisar modelos").is_some());
    h.key_press_modifiers(shift, Key::ArrowUp);
    h.run();
    assert!(h.query_by_label("sonnet").is_some());
    h.key_press_modifiers(cmd, Key::Num2);
    h.run();
    assert_eq!(h.state().estado().modelo, "sonnet");
    h.key_press_modifiers(shift, Key::A);
    h.run();
    assert!(
        h.query_by_label("Aceitar edições automaticamente")
            .is_some()
    );
    h.key_press(Key::Escape);
    h.run();
    h.key_press_modifiers(cmd, Key::D);
    h.run();
    assert!(h.query_by_label("Fechar Diff").is_some());
    h.key_press_modifiers(cmd, Key::W);
    h.run();
    assert!(h.query_by_label("Fechar Diff").is_none());
    h.key_press_modifiers(shift, Key::T);
    h.run();
    assert!(h.query_by_label("Fechar Diff").is_some());
}

#[test]
fn troca_de_projeto_muda_atalhos_sem_afetar_as_outras_threads() {
    let dir = tempfile::tempdir().unwrap();
    ja_usou_o_app(dir.path());
    let mut app = AppUi::new(
        TransporteMemoria::new(true),
        MapaAtalhos::default(),
        Some(dir.path().join("atalhos.json")),
    );
    let projeto = ProjetoId("api".into());
    app.estado_mut().registrar_projeto(ProjetoResumo {
        id: projeto.clone(),
        nome: "Backend".into(),
        caminho: None,
    });
    let outra = app.estado_mut().criar_thread_local(None);
    let local = app.estado_mut().criar_thread_local(Some(projeto));
    let mut h = criar_harness_com_app(app);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Comma);
    h.run();
    h.get_by_label("Projeto das configurações").click();
    h.run();
    h.get_all_by_label("Backend").last().unwrap().click();
    h.run();
    editar_atalho(&mut h, AcaoAtalho::NovaThread.rotulo(), "Ctrl+I");
    h.get_by_label("Fechar configurações").click();
    h.run();
    assert_eq!(
        h.state()
            .atalhos()
            .combinacao(AcaoAtalho::NovaThread)
            .to_string(),
        "Ctrl+I"
    );
    h.state_mut().estado_mut().selecionar_thread(&outra);
    h.run();
    assert_eq!(
        h.state()
            .atalhos()
            .combinacao(AcaoAtalho::NovaThread)
            .to_string(),
        "Ctrl+N"
    );
    h.state_mut().estado_mut().selecionar_thread(&local);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::I);
    h.run();
    assert_eq!(h.state().estado().threads.len(), 3);
}

#[test]
fn pergunta_avanca_volta_e_envia_uma_unica_resposta_por_id() {
    let mut h = criar_harness();
    let tx = h.state_mut().transporte_mut();
    tx.empurrar_evento(ev(1, "luna", CorpoEvento::TurnoIniciado));
    tx.empurrar_evento(ev(2,"luna",CorpoEvento::AprovacaoPendente{
        aprovacao:AprovacaoId("perguntas".into()),
        ferramenta:"requestUserInput".into(),
        entrada:serde_json::json!({"questions":[
            {"id":"cor","question":"Qual cor?","options":[{"label":"Azul"},{"label":"Verde"}]},
            {"id":"ritmo","question":"Qual ritmo?","options":[{"label":"Calmo"},{"label":"Moderado"}]}
        ]})
    }));
    h.run();
    assert!(h.query_by_label("Aprovar").is_none());
    h.get_by_label_contains("Verde").click();
    h.run();
    h.get_by_label("Anterior").click();
    h.run();
    h.get_by_label("Próxima pergunta").click();
    h.run();
    assert_eq!(h.state().transporte().comandos_enviados(), &[]);
    h.get_by_label_contains("Moderado").click();
    h.run();
    let [
        Comando::Decidir {
            decisao: Decisao::Responder(r),
            ..
        },
    ] = h.state().transporte().comandos_enviados()
    else {
        panic!("esperava uma resposta")
    };
    assert_eq!(r["cor"], "Verde");
    assert_eq!(r["ritmo"], "Moderado");
}

#[test]
fn voz_abre_conexao_openrouter_e_permite_cancelar() {
    let mut h = criar_harness();
    for nome in ["Configurações", "Voz", "Desativado", "OpenRouter"] {
        h.get_by_label(nome).click();
        h.run_steps(5);
    }
    assert!(h.query_by_label("Entrar com o OpenRouter").is_some());
    assert!(
        h.get_by_label("Salvar e ativar")
            .accesskit_node()
            .is_disabled()
    );
    h.get_by_label("Cancelar").click();
    h.run_steps(5);
    assert!(h.query_by_label("Entrar com o OpenRouter").is_none());
    assert!(h.query_by_label("Desativado").is_some());
}

#[test]
fn primeiro_pedido_no_worktree_mantem_thread_e_oculta_seletores() {
    let dir = tempfile::tempdir().expect("pasta");
    let raiz = dir.path().join("repo");
    std::fs::create_dir(&raiz).expect("projeto");
    for args in [
        vec!["init", "-q", "-b", "principal"],
        vec![
            "-c",
            "user.name=Teste",
            "-c",
            "user.email=a@example.org",
            "commit",
            "-q",
            "--allow-empty",
            "-m",
            "inicio",
        ],
        vec!["branch", "alternativa"],
    ] {
        assert!(
            std::process::Command::new("git")
                .current_dir(&raiz)
                .args(args)
                .status()
                .expect("git")
                .success()
        );
    }
    let mut h = criar_harness();
    h.state_mut().abrir_checkout_inicial(&raiz);
    let id = h
        .state()
        .estado()
        .thread_ativa
        .clone()
        .expect("checkout inicial");
    for _ in 0..100 {
        h.step();
        if h.query_by_label("principal").is_some() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    h.run();
    h.get_by_label("Checkout atual").click();
    h.run();
    h.get_by_label("Novo worktree").click();
    h.run();
    h.get_by_label("principal").click();
    h.run();
    h.get_by_label("alternativa local").click();
    h.run();
    h.get_by_role_and_label(Role::MultilineTextInput, "Pedido")
        .click();
    h.run();
    h.get_by_role_and_label(Role::MultilineTextInput, "Pedido")
        .type_text("teste");
    h.run();
    h.get_by_label("Enviar").click();
    for _ in 0..100 {
        h.step();
        if !h.state().transporte().comandos_enviados().is_empty() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    h.run();
    assert!(
        matches!(h.state().transporte().comandos_enviados(),[Comando::EnviarNoProjeto{thread,destino,..}] if thread==&id && destino.pasta.as_ref().is_some_and(|p|p!=&raiz && p.join(".git").is_file()))
    );
    for nome in [
        "Novo worktree",
        "Checkout atual",
        "alternativa",
        "Permissões da conversa",
    ] {
        assert!(h.query_by_label(nome).is_none(), "{nome}");
    }
}

#[test]
fn novas_conversas_iniciam_com_acesso_total() {
    let config = tempfile::tempdir().expect("configuração");
    ja_usou_o_app(config.path());
    let app = AppUi::new(
        TransporteMemoria::new(true),
        MapaAtalhos::default(),
        Some(config.path().join("atalhos.json")),
    );
    let mut h = criar_harness_com_app(app);
    h.run();
    assert!(
        matches!(enviar_um_pedido(&mut h),Comando::EnviarNoProjeto{destino,..} if destino.permissao==agi_protocolo::Permissao::Total)
    );
    h.state_mut().estado_mut().criar_thread_local(None);
    assert_eq!(
        h.state().estado().thread_ativa().expect("nova").permissao,
        agi_protocolo::Permissao::Total
    );
}

#[test]
fn conversa_sem_repositorio_oferece_escolha_de_pasta_no_rodape() {
    let mut h = criar_harness();
    h.get_by_label("Checkout atual").click();
    h.run();
    assert!(h.query_by_label("Caminho do projeto").is_some());
    h.key_press(egui::Key::Escape);
    h.run();
    h.get_by_label("Escolher branch").click();
    h.run();
    assert!(h.query_by_label("Usar nesta conversa").is_some());
}

#[test]
fn inicio_sem_projeto_preserva_o_pedido_na_mesma_thread() {
    let mut h = criar_harness();
    let id = h.state_mut().estado_mut().abrir_projeto("/tmp".into());
    h.run_steps(5);
    assert!(h.query_all_by_label("tmp").next().is_some());
    digitar_em(&mut h, Role::MultilineTextInput, "Pedido", "meu pedido");
    h.get_by_label("ou comece sem um Projeto").click();
    h.run_steps(5);
    let estado = h.state().estado();
    assert_eq!(estado.thread_ativa.as_ref(), Some(&id));
    let thread = estado.thread_ativa().unwrap();
    assert_eq!(thread.projeto, ProjetoId::padrao());
    assert_eq!(thread.rascunho, "meu pedido");
    assert!(estado.filtro_projeto.is_none());
}

#[test]
fn menu_de_projetos_recebe_foco_e_reabre_sem_filtro_de_busca() {
    let mut h = criar_harness();
    h.get_by_role_and_label(Role::Button, "Projetos").click();
    h.run();
    h.event(egui::Event::Text("inexistente".into()));
    h.run();
    assert!(h.query_by_label("Nenhum projeto encontrado").is_some());
    h.key_press(egui::Key::Escape);
    h.run();
    assert!(h.query_by_label("Pesquisar projetos").is_none());
    h.get_by_role_and_label(Role::Button, "Projetos").click();
    h.run();
    assert!(h.query_by_label("Pesquisar projetos").is_some());
    assert!(h.query_by_label("Nenhum projeto encontrado").is_none());
}

#[test]
fn atalhos_de_nova_thread_distinguem_projeto_atual_do_filtro() {
    let mut h = criar_harness();
    let estado = h.state_mut().estado_mut();
    estado.abrir_projeto("/tmp".into());
    estado.filtro_projeto = Some(ProjetoId::padrao());
    h.run_steps(5);
    let modificadores = egui::Modifiers::COMMAND | egui::Modifiers::SHIFT;
    h.key_press_modifiers(modificadores, egui::Key::N);
    h.run();
    assert_eq!(
        h.state().estado().thread_ativa().unwrap().projeto,
        ProjetoId("/tmp".into())
    );
    h.key_press_modifiers(modificadores, egui::Key::O);
    h.run();
    assert_eq!(h.state().estado().ordem_threads.len(), 2);
    h.get_by_role_and_label(Role::Button, "Nenhum projeto")
        .click();
    h.run();
    assert_eq!(
        h.state().estado().thread_ativa().unwrap().projeto,
        ProjetoId::padrao()
    );
    assert_eq!(h.state().estado().ordem_threads.len(), 3);
}

#[test]
fn destino_de_clone_oferece_pastas_e_preserva_nome_do_repositorio() {
    let mut h = criar_harness();
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir(dir.path().join("destino")).unwrap();
    h.get_by_role_and_label(Role::Button, "Projetos").click();
    h.run();
    h.get_by_label("Adicionar projeto").click();
    h.run();
    h.key_press(egui::Key::Enter);
    h.run();
    h.get_by_role_and_label(Role::Button, "Repositório do GitHub")
        .click();
    h.run();
    h.event(egui::Event::Text("org/exemplo".into()));
    h.run();
    h.key_press(egui::Key::Enter);
    h.run_steps(4);
    assert!(
        h.query_by_label("https://github.com/org/exemplo.git")
            .is_some()
    );
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.run_steps(2);
    h.event(egui::Event::Text(format!(
        "{}/exemplo",
        dir.path().display()
    )));
    let limite = std::time::Instant::now() + Duration::from_secs(2);
    while h.query_by_role_and_label(Role::Button, "destino").is_none()
        && std::time::Instant::now() < limite
    {
        h.run_steps(1);
    }
    h.get_by_role_and_label(Role::Button, "destino").click();
    h.run_steps(4);
    let caminho = format!("{}/destino/exemplo", dir.path().display());
    assert_eq!(
        h.get_by_role_and_label(Role::TextInput, "Caminho do projeto")
            .value()
            .as_deref(),
        Some(caminho.as_str())
    );
    assert!(!dir.path().join("destino/exemplo").exists());
}
