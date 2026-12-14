//! API assíncrona pronta para integração com a tela `Configurações → Atualizações`
//! no `agi-ui` (egui), sem bloquear a renderização em modo imediato.

use std::ffi::OsString;
use std::fmt;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use crate::atualizador::Atualizador;
use crate::caminhos::agora_utc_iso;
use crate::erro::ErroAtualizacao;
use crate::tipos::{
    AtividadeDaemon, AtualizacaoPendente, Canal, EtapaAtualizacao, InfoRelease, PoliticaExecucao,
    ResultadoAtualizacao, SituacaoAtualizacao,
};

type FabricaAtualizador = Arc<dyn Fn() -> Result<Atualizador, ErroAtualizacao> + Send + Sync>;
type CallbackMudanca = Arc<dyn Fn() + Send + Sync>;
type SlotCallback = Arc<Mutex<Option<CallbackMudanca>>>;

/// Fase de interface exibida pela tela `Configurações → Atualizações`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FaseUiAtualizacao {
    /// Nenhuma tarefa em segundo plano em execução.
    Ocioso,
    /// Consultando metadados de releases do canal selecionado.
    Verificando,
    /// Executando preparação, backup, troca ou verificação pós-troca.
    Atualizando(EtapaAtualizacao),
    /// Atualização validada e preparada esperando o término de **Turno** ou aprovação.
    AguardandoDaemonOcioso {
        /// Release alvo preparado (quando conhecido).
        alvo: Option<InfoRelease>,
        /// Atividade que está mantendo o daemon ocupado.
        atividade: AtividadeDaemon,
    },
    /// Troca validada e daemon ativo: a GUI pode executar [`ControladorAtualizacaoUi::executar_reinicio_ui`].
    ProntaParaReiniciarUi {
        /// Versão anterior, se registrada.
        versao_anterior: Option<String>,
        /// Nova versão instalada e verificada.
        versao_nova: String,
        /// Caminho do backup consistente do SQLite gerado antes da migração.
        backup_banco: Option<PathBuf>,
    },
    /// Última operação falhou (com indicação se houve rollback automático).
    Erro {
        /// Mensagem pronta para exibição ao usuário.
        mensagem: String,
        /// `Some(true)` se o rollback concluiu; `Some(false)` se o rollback teve erro; `None` se não chegou a trocar arquivos.
        rollback_executado: Option<bool>,
    },
}

/// Retrato não bloqueante consumido a cada quadro de `egui::App::update`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EstadoUiAtualizacao {
    /// Canal atualmente configurado (`Estavel` ou `Alfa`).
    pub canal: Canal,
    /// Versão instalada reportada localmente.
    pub versao_atual: String,
    /// Fase atual da operação de atualização.
    pub fase: FaseUiAtualizacao,
    /// Resultado da última comparação com o canal remoto.
    pub situacao: Option<SituacaoAtualizacao>,
    /// Atualização agendada em staging, se existir.
    pub pendente: Option<AtualizacaoPendente>,
    /// Atividade observada no daemon durante a última consulta.
    pub atividade_daemon: Option<AtividadeDaemon>,
    /// Timestamp UTC ISO-8601 da última verificação concluída.
    pub ultima_verificacao: Option<String>,
    /// Verdadeiro após uma atualização bem-sucedida que substituiu `agi-ui` no disco.
    pub reiniciar_ui_pendente: bool,
}

/// Controlador thread-safe para a tela `Configurações → Atualizações` da GUI.
///
/// Cada solicitação roda em uma thread dedicada e notifica a UI via `ao_mudar`
/// (por exemplo, `ctx.request_repaint()`), mantendo `estado()` imediato.
pub struct ControladorAtualizacaoUi {
    fabrica: FabricaAtualizador,
    estado: Arc<Mutex<EstadoUiAtualizacao>>,
    trabalho_ativo: Arc<Mutex<bool>>,
    cancelar_espera: Arc<Mutex<Option<Arc<AtomicBool>>>>,
    ao_mudar: SlotCallback,
    timeout_espera: Option<Duration>,
}

impl fmt::Debug for ControladorAtualizacaoUi {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ControladorAtualizacaoUi")
            .field("estado", &self.estado)
            .field("trabalho_ativo", &self.trabalho_ativo)
            .field("timeout_espera", &self.timeout_espera)
            .finish_non_exhaustive()
    }
}

impl Drop for ControladorAtualizacaoUi {
    fn drop(&mut self) {
        if let Ok(guard) = self.cancelar_espera.lock()
            && let Some(flag) = guard.as_ref()
        {
            flag.store(true, Ordering::Release);
        }
    }
}

impl ControladorAtualizacaoUi {
    /// Cria o controlador usando o ambiente padrão (`Atualizador::padrao`).
    ///
    /// # Errors
    ///
    /// Falha ao criar o atualizador padrão ou consultar o estado inicial da instalação.
    pub fn padrao() -> Result<Self, ErroAtualizacao> {
        Self::new(Atualizador::padrao)
    }

    /// Cria o controlador com uma fábrica customizada de [`Atualizador`] (ideal para testes).
    ///
    /// # Errors
    ///
    /// Propaga os erros da fábrica e da consulta inicial ao estado da instalação.
    pub fn new(
        fabrica: impl Fn() -> Result<Atualizador, ErroAtualizacao> + Send + Sync + 'static,
    ) -> Result<Self, ErroAtualizacao> {
        let fabrica: FabricaAtualizador = Arc::new(fabrica);
        let inicial = {
            let at = fabrica()?;
            let status = at.status()?;
            EstadoUiAtualizacao {
                canal: status.configuracao.canal,
                versao_atual: status.versao_atual,
                fase: FaseUiAtualizacao::Ocioso,
                situacao: None,
                pendente: status.pendente,
                atividade_daemon: status.atividade_daemon,
                ultima_verificacao: None,
                reiniciar_ui_pendente: false,
            }
        };
        Ok(Self {
            fabrica,
            estado: Arc::new(Mutex::new(inicial)),
            trabalho_ativo: Arc::new(Mutex::new(false)),
            cancelar_espera: Arc::new(Mutex::new(None)),
            ao_mudar: Arc::new(Mutex::new(None)),
            timeout_espera: None,
        })
    }

    /// Registra callback acionado sempre que o estado muda (ex.: `ctx.request_repaint()`).
    #[must_use]
    pub fn com_callback_mudanca(self, callback: Arc<dyn Fn() + Send + Sync>) -> Self {
        if let Ok(mut guard) = self.ao_mudar.lock() {
            *guard = Some(callback);
        }
        self
    }

    /// Define um limite máximo opcional ao aguardar o daemon ficar ocioso.
    #[must_use]
    pub const fn com_timeout_espera(mut self, timeout: Duration) -> Self {
        self.timeout_espera = Some(timeout);
        self
    }

    /// Devolve uma cópia instantânea do estado atual sem bloquear em E/S.
    #[must_use]
    pub fn estado(&self) -> EstadoUiAtualizacao {
        match self.estado.lock() {
            Ok(g) => g.clone(),
            Err(poisoned) => poisoned.into_inner().clone(),
        }
    }

    /// Dispara consulta de releases em segundo plano no canal selecionado.
    ///
    /// # Errors
    ///
    /// Retorna `AtualizacaoEmAndamento` se outra tarefa estiver ativa.
    pub fn solicitar_verificacao(&self) -> Result<(), ErroAtualizacao> {
        self.iniciar_tarefa(|ctx| {
            ctx.atualizar_estado(|e| e.fase = FaseUiAtualizacao::Verificando);
            let at = (ctx.fabrica)()?;
            let res = at.verificar()?;
            let canal = at.carregar_configuracao()?.canal;
            let versao_atual = at.versao_atual()?;
            ctx.atualizar_estado(|e| {
                e.canal = canal;
                e.versao_atual = versao_atual;
                e.situacao = Some(res.situacao);
                e.atividade_daemon = res.atividade_daemon;
                e.pendente = res.pendente;
                e.ultima_verificacao = Some(agora_utc_iso());
                e.fase = FaseUiAtualizacao::Ocioso;
            });
            Ok(())
        })
    }

    /// Altera o canal (`estavel` ou `alfa`) e imediatamente verifica atualizações nele.
    ///
    /// # Errors
    ///
    /// Retorna `AtualizacaoEmAndamento` se outra tarefa estiver ativa.
    pub fn solicitar_troca_canal(&self, canal: Canal) -> Result<(), ErroAtualizacao> {
        self.iniciar_tarefa(move |ctx| {
            ctx.atualizar_estado(|e| {
                e.canal = canal;
                e.fase = FaseUiAtualizacao::Verificando;
            });
            let at = (ctx.fabrica)()?;
            at.definir_canal(canal)?;
            let res = at.verificar()?;
            let versao_atual = at.versao_atual()?;
            ctx.atualizar_estado(|e| {
                e.canal = canal;
                e.versao_atual = versao_atual;
                e.situacao = Some(res.situacao);
                e.atividade_daemon = res.atividade_daemon;
                e.pendente = res.pendente;
                e.ultima_verificacao = Some(agora_utc_iso());
                e.fase = FaseUiAtualizacao::Ocioso;
            });
            Ok(())
        })
    }

    /// Inicia "Atualizar e reiniciar": falha com erro se houver Turno ou aprovação pendente.
    ///
    /// # Errors
    ///
    /// Retorna `AtualizacaoEmAndamento` se outra tarefa estiver ativa.
    pub fn solicitar_atualizar_e_reiniciar(&self) -> Result<(), ErroAtualizacao> {
        self.iniciar_tarefa(|ctx| {
            let at = (ctx.fabrica)()?;
            let mut progresso = |etapa: EtapaAtualizacao| {
                ctx.atualizar_estado(|e| {
                    e.fase = FaseUiAtualizacao::Atualizando(etapa.clone());
                });
            };
            let desfecho = at.atualizar(PoliticaExecucao::Agora, &mut progresso)?;
            aplicar_desfecho_no_estado(&ctx, &at, desfecho)
        })
    }

    /// Inicia "Atualizar quando terminar": prepara em staging, aguarda Turnos/aprovações
    /// encerrarem no socket do daemon e aplica automaticamente UI + daemon.
    ///
    /// # Errors
    ///
    /// Retorna `AtualizacaoEmAndamento` se outra tarefa estiver ativa.
    pub fn solicitar_atualizar_quando_terminar(&self) -> Result<(), ErroAtualizacao> {
        let cancel_flag = Arc::new(AtomicBool::new(false));
        {
            let mut g = match self.cancelar_espera.lock() {
                Ok(g) => g,
                Err(p) => p.into_inner(),
            };
            *g = Some(Arc::clone(&cancel_flag));
        }

        let res = self.iniciar_tarefa(move |ctx| {
            let at = (ctx.fabrica)()?;
            let mut progresso = |etapa: EtapaAtualizacao| {
                ctx.atualizar_estado(|e| {
                    e.fase = match &etapa {
                        EtapaAtualizacao::AguardandoDaemonOcioso { atividade } => {
                            e.atividade_daemon = Some(atividade.clone());
                            let alvo = match &e.situacao {
                                Some(SituacaoAtualizacao::Disponivel { release, .. }) => {
                                    Some(release.clone())
                                }
                                _ => None,
                            };
                            FaseUiAtualizacao::AguardandoDaemonOcioso {
                                alvo,
                                atividade: atividade.clone(),
                            }
                        }
                        _ => FaseUiAtualizacao::Atualizando(etapa.clone()),
                    };
                });
            };

            let desfecho = match at.atualizar(PoliticaExecucao::QuandoTerminar, &mut progresso)? {
                ResultadoAtualizacao::Agendada {
                    pendente,
                    atividade,
                } => {
                    ctx.atualizar_estado(|e| {
                        let alvo = match &e.situacao {
                            Some(SituacaoAtualizacao::Disponivel { release, .. }) => {
                                Some(release.clone())
                            }
                            _ => None,
                        };
                        e.pendente = Some(pendente);
                        e.atividade_daemon = Some(atividade.clone());
                        e.fase = FaseUiAtualizacao::AguardandoDaemonOcioso { alvo, atividade };
                    });
                    at.aguardar_e_aplicar_pendente(
                        &cancel_flag,
                        ctx.timeout_espera,
                        &mut progresso,
                    )?
                }
                outro => outro,
            };

            aplicar_desfecho_no_estado(&ctx, &at, desfecho)
        });

        if res.is_err()
            && let Ok(mut g) = self.cancelar_espera.lock()
        {
            *g = None;
        }
        res
    }

    /// Cancela eventual espera em "Atualizar quando terminar" e remove o staging pendente.
    ///
    /// # Errors
    ///
    /// Falha ao criar o atualizador, cancelar a pendência ou consultar o estado após o
    /// cancelamento.
    pub fn cancelar_agendamento(&self) -> Result<bool, ErroAtualizacao> {
        if let Ok(g) = self.cancelar_espera.lock()
            && let Some(flag) = g.as_ref()
        {
            flag.store(true, Ordering::Release);
        }
        let at = (self.fabrica)()?;
        let cancelou = at.cancelar_pendente()?;
        let status = at.status()?;
        self.atualizar_estado_direto(|e| {
            e.pendente = status.pendente;
            e.atividade_daemon = status.atividade_daemon;
            if matches!(e.fase, FaseUiAtualizacao::AguardandoDaemonOcioso { .. }) {
                e.fase = FaseUiAtualizacao::Ocioso;
            }
        });
        Ok(cancelou)
    }

    /// Inicia uma nova instância do `agi-ui` recém-instalado e devolve seu PID,
    /// permitindo que o `eframe`/`egui` feche sua janela Wayland/`wgpu`
    /// limpamente (ex.: `ViewportCommand::Close`) em seguida.
    ///
    /// # Errors
    ///
    /// Falha se não for possível criar o atualizador ou iniciar o novo processo da interface.
    pub fn iniciar_nova_ui(&self, args: &[OsString]) -> Result<u32, ErroAtualizacao> {
        let at = (self.fabrica)()?;
        iniciar_binario_desacoplado(&at.caminhos().bin_ui(), args)
    }

    /// Substitui o processo atual da GUI pelo novo `agi-ui` recém-instalado.
    ///
    /// Só retorna em caso de erro (em sucesso, o processo é substituído via `exec`).
    /// Em janelas Wayland/`wgpu`, prefira [`ControladorAtualizacaoUi::iniciar_nova_ui`]
    /// seguido do fechamento limpo da janela atual.
    #[must_use]
    pub fn executar_reinicio_ui(&self, args: &[OsString]) -> ErroAtualizacao {
        match (self.fabrica)() {
            Ok(at) => reexecutar_binario(&at.caminhos().bin_ui(), args),
            Err(e) => e,
        }
    }

    fn iniciar_tarefa(
        &self,
        f: impl FnOnce(ContextoTarefa) -> Result<(), ErroAtualizacao> + Send + 'static,
    ) -> Result<(), ErroAtualizacao> {
        {
            let mut ativo = match self.trabalho_ativo.lock() {
                Ok(g) => g,
                Err(p) => p.into_inner(),
            };
            if *ativo {
                return Err(ErroAtualizacao::AtualizacaoEmAndamento);
            }
            *ativo = true;
        }

        let ctx = ContextoTarefa {
            fabrica: Arc::clone(&self.fabrica),
            estado: Arc::clone(&self.estado),
            ao_mudar: Arc::clone(&self.ao_mudar),
            timeout_espera: self.timeout_espera,
        };
        let trabalho_ativo = Arc::clone(&self.trabalho_ativo);
        let cancelar_espera = Arc::clone(&self.cancelar_espera);

        thread::spawn(move || {
            let resultado = f(ctx.clone());
            if let Err(erro) = resultado
                && !matches!(erro, ErroAtualizacao::Cancelada)
            {
                let rollback_executado = match &erro {
                    ErroAtualizacao::Revertida { rollback_ok, .. } => Some(*rollback_ok),
                    _ => None,
                };
                ctx.atualizar_estado(|e| {
                    e.fase = FaseUiAtualizacao::Erro {
                        mensagem: erro.to_string(),
                        rollback_executado,
                    };
                });
            }
            if let Ok(mut g) = cancelar_espera.lock() {
                *g = None;
            }
            if let Ok(mut ativo) = trabalho_ativo.lock() {
                *ativo = false;
            }
        });

        Ok(())
    }

    fn atualizar_estado_direto(&self, f: impl FnOnce(&mut EstadoUiAtualizacao)) {
        atualizar_e_notificar(&self.estado, &self.ao_mudar, f);
    }
}

#[derive(Clone)]
struct ContextoTarefa {
    fabrica: FabricaAtualizador,
    estado: Arc<Mutex<EstadoUiAtualizacao>>,
    ao_mudar: SlotCallback,
    timeout_espera: Option<Duration>,
}

impl ContextoTarefa {
    fn atualizar_estado(&self, f: impl FnOnce(&mut EstadoUiAtualizacao)) {
        atualizar_e_notificar(&self.estado, &self.ao_mudar, f);
    }
}

fn atualizar_e_notificar(
    estado: &Arc<Mutex<EstadoUiAtualizacao>>,
    ao_mudar: &SlotCallback,
    f: impl FnOnce(&mut EstadoUiAtualizacao),
) {
    {
        let mut guard = match estado.lock() {
            Ok(g) => g,
            Err(p) => p.into_inner(),
        };
        f(&mut guard);
    }
    let cb = match ao_mudar.lock() {
        Ok(g) => g.clone(),
        Err(p) => p.into_inner().clone(),
    };
    if let Some(notificar) = cb {
        notificar();
    }
}

fn aplicar_desfecho_no_estado(
    ctx: &ContextoTarefa,
    at: &Atualizador,
    desfecho: ResultadoAtualizacao,
) -> Result<(), ErroAtualizacao> {
    let status = at.status()?;
    ctx.atualizar_estado(|e| {
        e.canal = status.configuracao.canal;
        e.versao_atual = status.versao_atual;
        e.pendente = status.pendente;
        e.atividade_daemon = status.atividade_daemon;
        match desfecho {
            ResultadoAtualizacao::JaAtualizada { versao, canal } => {
                e.situacao = Some(SituacaoAtualizacao::Atualizada {
                    versao_atual: versao.clone(),
                    canal,
                    ultimo_release: None,
                });
                e.versao_atual = versao;
                e.canal = canal;
                e.fase = FaseUiAtualizacao::Ocioso;
            }
            ResultadoAtualizacao::Agendada {
                pendente,
                atividade,
            } => {
                let alvo = match &e.situacao {
                    Some(SituacaoAtualizacao::Disponivel { release, .. }) => Some(release.clone()),
                    _ => None,
                };
                e.pendente = Some(pendente);
                e.atividade_daemon = Some(atividade.clone());
                e.fase = FaseUiAtualizacao::AguardandoDaemonOcioso { alvo, atividade };
            }
            ResultadoAtualizacao::Aplicada {
                versao_anterior,
                versao_nova,
                canal,
                backup_banco,
                reiniciar_ui,
            } => {
                e.versao_atual.clone_from(&versao_nova);
                e.canal = canal;
                e.situacao = None;
                e.reiniciar_ui_pendente = reiniciar_ui;
                e.fase = FaseUiAtualizacao::ProntaParaReiniciarUi {
                    versao_anterior,
                    versao_nova,
                    backup_banco,
                };
            }
        }
    });
    Ok(())
}

/// Inicia `binario` em um processo independente e devolve seu PID.
///
/// # Errors
///
/// Falha se o sistema não conseguir iniciar o executável solicitado.
pub fn iniciar_binario_desacoplado(
    binario: &Path,
    args: &[OsString],
) -> Result<u32, ErroAtualizacao> {
    let filho = Command::new(binario).args(args).spawn()?;
    Ok(filho.id())
}

/// Substitui o processo atual por `binario` usando `exec` seguro da stdlib Unix.
#[must_use]
pub fn reexecutar_binario(binario: &Path, args: &[OsString]) -> ErroAtualizacao {
    let err = Command::new(binario).args(args).exec();
    ErroAtualizacao::Io(err)
}
