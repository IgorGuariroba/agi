//! Subsistema de empacotamento, instalação sem sudo e atualização segura do
//! `agi` (M1.9, M1.10, M2.11, Q.6 e ADR 0013).
//!
//! Fornece o backend transacional [`Atualizador`], a CLI `agi atualizar` e o
//! controlador não bloqueante [`ControladorAtualizacaoUi`] para integração com a
//! tela `Configurações → Atualizações` da GUI `agi-ui`.
//!
//! ## Exemplo de integração na GUI (`agi-ui`)
//!
//! ```no_run
//! use std::sync::Arc;
//! use agi_atualizacao::{Canal, ControladorAtualizacaoUi, FaseUiAtualizacao};
//!
//! let controlador = ControladorAtualizacaoUi::padrao()?
//!     .com_callback_mudanca(Arc::new(|| {
//!         // Em eframe/egui, chamar `ctx.request_repaint()`.
//!     }));
//!
//! let estado = controlador.estado();
//! match estado.fase {
//!     FaseUiAtualizacao::ProntaParaReiniciarUi { .. } => {
//!         let args: Vec<std::ffi::OsString> = std::env::args_os().skip(1).collect();
//!         controlador.iniciar_nova_ui(&args)?;
//!         // Em eframe/egui, enviar `ctx.send_viewport_cmd(ViewportCommand::Close)`.
//!     }
//!     _ => {
//!         let _ = controlador.solicitar_troca_canal(Canal::Estavel);
//!         let _ = controlador.solicitar_atualizar_quando_terminar();
//!     }
//! }
//! # Ok::<(), agi_atualizacao::ErroAtualizacao>(())
//! ```

pub mod atualizador;
pub mod banco;
pub mod caminhos;
pub mod cli;
pub mod erro;
pub mod fonte;
pub mod gui;
pub mod pacote;
pub mod servico;
pub mod sha256;
pub mod sonda;
pub mod tipos;

pub use atualizador::Atualizador;
pub use caminhos::CaminhosInstalacao;
pub use erro::ErroAtualizacao;
pub use fonte::{FonteDiretorioLocal, FonteGitHubCurl, FonteReleases, PoliticaUrl};
pub use gui::{ControladorAtualizacaoUi, EstadoUiAtualizacao, FaseUiAtualizacao};
pub use pacote::{ValidadorBinario, ValidadorElfLinux, ValidadorExecutavel};
pub use servico::{ControladorSemSystemd, ControladorServico, ControladorSystemdUsuario};
pub use sonda::{SondaDaemon, SondaSocketUnix};
pub use tipos::{
    AtividadeDaemon, AtualizacaoPendente, Canal, ConfiguracaoAtualizacao, EstadoTransacao,
    EtapaAtualizacao, InfoRelease, PoliticaExecucao, ReleaseBruto, ResultadoAtualizacao,
    ResultadoVerificacao, ResumoComunicacao, SituacaoAtualizacao, StatusInstalacao,
    TransacaoAtualizacao, VersaoInstalada,
};
