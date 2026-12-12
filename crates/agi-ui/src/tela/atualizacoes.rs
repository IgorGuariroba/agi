//! Configuração do atualizador e acompanhamento da troca conjunta da UI e do daemon.
use crate::estado::EstadoApp;
use agi_atualizacao::{
    Canal, ControladorAtualizacaoUi as Controle, EtapaAtualizacao as Etapa,
    FaseUiAtualizacao as Fase, SituacaoAtualizacao,
};
use eframe::egui;
use std::sync::{Arc, mpsc};

#[derive(Debug, Default)]
pub(super) struct Painel {
    pub(super) aberta: bool,
    controle: Option<Arc<Controle>>,
    carregando: Option<mpsc::Receiver<Result<Controle, String>>>,
    cancelando: Option<mpsc::Receiver<Result<bool, String>>>,
    erro: Option<String>,
    reinicio_solicitado: bool,
    fechando: bool,
}

impl Painel {
    pub(super) fn iniciar(&mut self, ctx: &egui::Context) {
        let (tx, rx) = mpsc::channel();
        self.carregando = Some(rx);
        let tela = ctx.clone();
        std::thread::spawn(move || {
            let resultado = Controle::padrao().map_err(|e| e.to_string());
            let _ = tx.send(resultado);
            tela.request_repaint();
        });
    }

    fn receber(&mut self, ctx: &egui::Context) {
        if let Some(rx) = &self.carregando
            && let Some(resultado) = receber(rx)
        {
            self.carregando = None;
            match resultado {
                Ok(c) => {
                    let tela = ctx.clone();
                    self.controle = Some(Arc::new(c.com_callback_mudanca(Arc::new(move || {
                        tela.request_repaint();
                    }))));
                    self.erro = None;
                }
                Err(e) => self.erro = Some(e),
            }
        }
        if let Some(rx) = &self.cancelando
            && let Some(resultado) = receber(rx)
        {
            self.cancelando = None;
            self.aberta = true;
            self.erro = match resultado {
                Ok(true) => {
                    self.reinicio_solicitado = false;
                    None
                }
                Ok(false) => Some(
                    "Não havia agendamento para cancelar. Confira se a instalação já começou."
                        .into(),
                ),
                Err(mensagem) => Some(mensagem),
            };
        }
    }

    pub(super) fn desenhar(&mut self, ctx: &egui::Context, app: &EstadoApp) {
        self.receber(ctx);
        if self.fechando {
            return;
        }
        if !self.aberta && !self.reinicio_solicitado {
            return;
        }
        let controle = self.controle.clone();
        let estado = controle.as_ref().map(|c| c.estado());
        let ocupado = app
            .threads
            .values()
            .any(|t| t.turno_em_andamento() || t.total_aprovacoes_pendentes() > 0);
        let rascunho = !app.imagens_iniciais.is_empty()
            || !app.rascunho_inicial.is_empty()
            || app.threads.values().any(|t| {
                !t.imagens.is_empty()
                    || !t.rascunho.is_empty()
                    || !t.fila.is_empty()
                    || !t.pedidos_aguardando_inicio.is_empty()
            });
        if self.reinicio_solicitado
            && let (Some(c), Some(e)) = (&controle, &estado)
        {
            match e.fase {
                Fase::ProntaParaReiniciarUi { .. } => {
                    self.reinicio_solicitado = false;
                    self.aberta = true;
                    if !ocupado && !rascunho {
                        self.reiniciar(c, ctx);
                        return;
                    }
                }
                Fase::Erro { .. } => {
                    self.reinicio_solicitado = false;
                    self.aberta = true;
                }
                _ => {}
            }
        }
        if !self.aberta {
            return;
        }
        let mut aberta = true;
        egui::Window::new("Atualizações")
            .open(&mut aberta)
            .show(ctx, |ui| {
                if let Some(e) = &self.erro {
                    ui.colored_label(egui::Color32::LIGHT_RED, e);
                }
                let (Some(c), Some(e)) = (&controle, &estado) else {
                    if self.carregando.is_some() {
                        ui.spinner();
                    } else {
                        ui.label("Atualizador indisponível.");
                        if ui.button("Tentar novamente").clicked() {
                            self.iniciar(ctx);
                        }
                    }
                    return;
                };
                ui.label(format!("Versão instalada: {}", e.versao_atual));
                let livre =
                    matches!(e.fase, Fase::Ocioso | Fase::Erro { .. }) && self.cancelando.is_none();
                self.canal(ui, c, e, livre);
                if let Some(data) = &e.ultima_verificacao {
                    ui.small(format!("Verificado em {data}"));
                }
                self.acoes(ui, c, e, livre, ocupado);
                if e.pendente.is_some()
                    && (livre || matches!(e.fase, Fase::AguardandoDaemonOcioso { .. }))
                    && self.cancelando.is_none()
                    && ui.button("Cancelar atualização agendada").clicked()
                {
                    self.cancelar(c, ctx);
                }
                mostrar_fase(ui, &e.fase);
                if matches!(e.fase, Fase::ProntaParaReiniciarUi { .. }) {
                    if rascunho {
                        ui.label("Guarde seus rascunhos antes de reiniciar.");
                    }
                    if ui
                        .add_enabled(
                            !ocupado && !rascunho,
                            egui::Button::new("Reiniciar AGI agora"),
                        )
                        .clicked()
                    {
                        self.reiniciar(c, ctx);
                    }
                }
            });
        self.aberta = aberta;
    }

    fn canal(
        &mut self,
        ui: &mut egui::Ui,
        c: &Controle,
        e: &agi_atualizacao::EstadoUiAtualizacao,
        livre: bool,
    ) {
        ui.add_enabled_ui(livre && e.pendente.is_none(), |ui| {
            ui.horizontal(|ui| {
                ui.label("Canal");
                for canal in [Canal::Estavel, Canal::Alfa] {
                    if ui
                        .selectable_label(e.canal == canal, canal.rotulo())
                        .clicked()
                        && canal != e.canal
                    {
                        self.erro = c.solicitar_troca_canal(canal).err().map(|e| e.to_string());
                    }
                }
                if ui.button("Verificar agora").clicked() {
                    self.erro = c.solicitar_verificacao().err().map(|e| e.to_string());
                }
            });
        });
    }

    fn acoes(
        &mut self,
        ui: &mut egui::Ui,
        c: &Controle,
        e: &agi_atualizacao::EstadoUiAtualizacao,
        livre: bool,
        ocupado: bool,
    ) {
        if matches!(e.fase, Fase::Ocioso) {
            match &e.situacao {
                Some(SituacaoAtualizacao::Disponivel { release, .. }) => {
                    ui.label(format!("Disponível: {}", release.tag));
                    ui.horizontal_wrapped(|ui| {
                        if ui
                            .add_enabled(
                                livre && !ocupado,
                                egui::Button::new("Atualizar e reiniciar"),
                            )
                            .clicked()
                        {
                            self.solicitar(c.solicitar_atualizar_e_reiniciar());
                        }
                        if ui
                            .add_enabled(livre, egui::Button::new("Atualizar quando terminar"))
                            .clicked()
                        {
                            self.solicitar(c.solicitar_atualizar_quando_terminar());
                        }
                    });
                }
                Some(SituacaoAtualizacao::Atualizada { .. }) => {
                    ui.label("Você está na versão mais recente.");
                }
                None => {
                    ui.label("Ainda não verificado.");
                }
            }
        }
    }
    fn solicitar(&mut self, resultado: Result<(), agi_atualizacao::ErroAtualizacao>) {
        self.reinicio_solicitado = resultado.is_ok();
        self.erro = resultado.err().map(|e| e.to_string());
    }

    fn cancelar(&mut self, c: &Arc<Controle>, ctx: &egui::Context) {
        let (tx, rx) = mpsc::channel();
        self.cancelando = Some(rx);
        let tela = ctx.clone();
        let c = c.clone();
        std::thread::spawn(move || {
            let _ = tx.send(c.cancelar_agendamento().map_err(|e| e.to_string()));
            tela.request_repaint();
        });
    }

    fn reiniciar(&mut self, c: &Controle, ctx: &egui::Context) {
        let args: Vec<_> = std::env::args_os().skip(1).collect();
        match c.iniciar_nova_ui(&args) {
            Ok(_) => {
                self.fechando = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            Err(e) => self.erro = Some(format!("Não foi possível iniciar a nova interface: {e}")),
        }
    }
}

fn receber<T>(rx: &mpsc::Receiver<Result<T, String>>) -> Option<Result<T, String>> {
    match rx.try_recv() {
        Ok(v) => Some(v),
        Err(mpsc::TryRecvError::Empty) => None,
        Err(mpsc::TryRecvError::Disconnected) => {
            Some(Err("O atualizador encerrou inesperadamente.".into()))
        }
    }
}

fn mostrar_fase(ui: &mut egui::Ui, fase: &Fase) {
    match fase {
        Fase::Ocioso => {}
        Fase::Verificando => {
            ui.spinner();
            ui.label("Consultando versões…");
        }
        Fase::Atualizando(etapa) => {
            ui.spinner();
            ui.label(match etapa {
                Etapa::ConsultandoReleases => "Consultando versões…",
                Etapa::BaixandoPacote { .. } => "Baixando pacote…",
                Etapa::VerificandoIntegridade { .. } => "Verificando integridade…",
                Etapa::VerificandoAtividadeDaemon => "Verificando atividade…",
                Etapa::AguardandoDaemonOcioso { .. } => "Aguardando o daemon…",
                Etapa::PreparandoBackup => "Copiando banco de dados…",
                Etapa::ParandoDaemon => "Parando daemon…",
                Etapa::SubstituindoArquivos => "Instalando arquivos…",
                Etapa::IniciandoDaemon => "Iniciando daemon…",
                Etapa::VerificandoComunicacao => "Verificando comunicação…",
                Etapa::ExecutandoRollback { .. } => "Restaurando versão anterior…",
                Etapa::Concluida => "Instalação concluída.",
            });
        }
        Fase::AguardandoDaemonOcioso { atividade, .. } => {
            ui.label(format!(
                "Aguardando conclusão. Turnos ativos: {}. Aprovações pendentes: {}.",
                atividade.turnos_em_andamento.len(),
                atividade.aprovacoes_pendentes.len()
            ));
        }
        Fase::ProntaParaReiniciarUi {
            versao_nova,
            backup_banco,
            ..
        } => {
            ui.label(format!("Versão {versao_nova} instalada e verificada."));
            if let Some(backup) = backup_banco {
                ui.small(format!("Backup do banco: {}", backup.display()));
            }
        }
        Fase::Erro {
            mensagem,
            rollback_executado,
        } => {
            ui.colored_label(egui::Color32::LIGHT_RED, mensagem);
            if let Some(ok) = rollback_executado {
                ui.label(if *ok {
                    "A versão anterior foi restaurada."
                } else {
                    "A restauração da versão anterior falhou."
                });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use agi_atualizacao::{
        Atualizador, CaminhosInstalacao, ControladorSemSystemd, FonteDiretorioLocal,
        SondaSocketUnix, ValidadorElfLinux,
    };
    use egui_kittest::{Harness, kittest::Queryable as _};

    #[test]
    fn painel_com_instalacao_isolada_exibe_canais_e_consulta() {
        let raiz = std::env::temp_dir().join(format!(
            "agi-painel-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .expect("relógio")
                .as_nanos()
        ));
        std::fs::create_dir(&raiz).expect("pasta de teste");
        let base = raiz.clone();
        let controle = Controle::new(move || {
            Ok(Atualizador::com_dependencias(
                CaminhosInstalacao::isolado(&base),
                Box::new(FonteDiretorioLocal::new(&base)),
                Box::new(ControladorSemSystemd),
                Box::new(SondaSocketUnix::new(None)),
                Box::new(ValidadorElfLinux),
            ))
        })
        .expect("controlador local");
        let painel = Painel {
            aberta: true,
            controle: Some(Arc::new(controle)),
            ..Painel::default()
        };
        let mut janela =
            Harness::builder().build_state(|ctx, p| p.desenhar(ctx, &EstadoApp::new()), painel);
        janela.run();
        for canal in [Canal::Estavel, Canal::Alfa] {
            assert!(janela.query_by_label(canal.rotulo()).is_some());
        }
        assert!(janela.query_by_label("Verificar agora").is_some());
        assert!(janela.query_by_label("Atualizar e reiniciar").is_none());
        std::fs::remove_dir_all(raiz).expect("limpeza");
    }
}
