//! Erros do subsistema de instalação, empacotamento e atualização segura.

use std::fmt;
use std::io;

use agi_protocolo::ErroProtocolo;

use crate::tipos::AtividadeDaemon;

/// Falha tipada em qualquer etapa de verificação, download, validação, troca
/// ou rollback de atualização.
#[derive(Debug)]
pub enum ErroAtualizacao {
    /// Erro de entrada e saída no sistema de arquivos ou socket.
    Io(io::Error),
    /// Erro de serialização ou leitura de JSON.
    Json(serde_json::Error),
    /// Erro de protocolo na conversa com o `agi-daemon`.
    Protocolo(ErroProtocolo),
    /// Erro de SQLite ao criar ou restaurar cópia de segurança do histórico.
    Sqlite(rusqlite::Error),
    /// Versão `SemVer` ou tag inválida.
    SemVer(String),
    /// URL malformada ou insegura.
    UrlInvalida(String),
    /// Host de release fora da lista confiável permitida pela política.
    HostNaoConfiavel(String),
    /// Download falhou ao consultar ou baixar artefato remoto.
    DownloadFalhou(String),
    /// Ferramenta externa obrigatória ausente (ex.: `curl`).
    FerramentaAusente(&'static str),
    /// Hash SHA-256 inválido, malformado ou divergente.
    ChecksumInvalido(String),
    /// Pacote `.tar.gz` ou binário inválido/inseguro.
    PacoteInvalido(String),
    /// Nenhuma release compatível foi encontrada no canal selecionado.
    ReleaseNaoEncontrado(String),
    /// O daemon tem Turno em andamento ou aprovação pendente e a política exigiu execução imediata.
    DaemonOcupado(AtividadeDaemon),
    /// Outra instância do atualizador já segura a trava de atualização.
    AtualizacaoEmAndamento,
    /// Falha ao criar cópia consistente do banco SQLite antes da troca.
    BackupBancoFalhou(String),
    /// Falha ao controlar a unidade `systemd --user` do daemon.
    ServicoFalhou(String),
    /// Falha na verificação de comunicação UI↔daemon após trocar versões.
    ComunicacaoFalhou(String),
    /// A troca falhou e o atualizador executou rollback automático.
    Revertida {
        /// Causa original que disparou o rollback.
        causa: Box<Self>,
        /// Indica se a restauração dos binários e do banco foi concluída e verificada.
        rollback_ok: bool,
        /// Detalhe adicional quando o próprio rollback encontra algum problema.
        detalhe_rollback: Option<String>,
    },
    /// Não existe atualização preparada/agendada para aplicar ou cancelar.
    NenhumaAtualizacaoPendente,
    /// Operação cancelada antes de ser aplicada.
    Cancelada,
    /// Argumento ou configuração inválida informada pelo chamador.
    ConfiguracaoInvalida(String),
}

impl fmt::Display for ErroAtualizacao {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(e) => write!(f, "E/S na atualização: {e}"),
            Self::Json(e) => write!(f, "JSON inválido na atualização: {e}"),
            Self::Protocolo(e) => write!(f, "protocolo daemon↔UI: {e}"),
            Self::Sqlite(e) => write!(f, "SQLite na atualização: {e}"),
            Self::SemVer(msg) => write!(f, "versão SemVer inválida: {msg}"),
            Self::UrlInvalida(msg) => write!(f, "URL inválida: {msg}"),
            Self::HostNaoConfiavel(host) => write!(f, "host de release não confiável: {host}"),
            Self::DownloadFalhou(msg) => write!(f, "download falhou: {msg}"),
            Self::FerramentaAusente(bin) => {
                write!(f, "ferramenta obrigatória ausente no sistema: {bin}")
            }
            Self::ChecksumInvalido(msg) => write!(f, "verificação SHA-256 falhou: {msg}"),
            Self::PacoteInvalido(msg) => write!(f, "pacote inválido ou inseguro: {msg}"),
            Self::ReleaseNaoEncontrado(msg) => write!(f, "release não encontrado: {msg}"),
            Self::DaemonOcupado(atividade) => write!(
                f,
                "daemon ocupado ({}); aguarde terminar ou use Atualizar quando terminar",
                atividade.resumo()
            ),
            Self::AtualizacaoEmAndamento => {
                write!(f, "outra operação de atualização já está em andamento")
            }
            Self::BackupBancoFalhou(msg) => write!(f, "cópia do banco SQLite falhou: {msg}"),
            Self::ServicoFalhou(msg) => write!(f, "controle do serviço do daemon falhou: {msg}"),
            Self::ComunicacaoFalhou(msg) => {
                write!(f, "verificação de comunicação UI↔daemon falhou: {msg}")
            }
            Self::Revertida {
                causa,
                rollback_ok,
                detalhe_rollback,
            } => {
                if *rollback_ok {
                    write!(
                        f,
                        "atualização falhou ({causa}) e foi revertida para a versão anterior"
                    )
                } else {
                    write!(
                        f,
                        "atualização falhou ({causa}) e o rollback encontrou erro: {}",
                        detalhe_rollback.as_deref().unwrap_or("erro desconhecido")
                    )
                }
            }
            Self::NenhumaAtualizacaoPendente => write!(f, "não há atualização pendente agendada"),
            Self::Cancelada => write!(f, "atualização cancelada pelo usuário"),
            Self::ConfiguracaoInvalida(msg) => write!(f, "configuração inválida: {msg}"),
        }
    }
}

impl std::error::Error for ErroAtualizacao {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(e) => Some(e),
            Self::Json(e) => Some(e),
            Self::Protocolo(e) => Some(e),
            Self::Sqlite(e) => Some(e),
            Self::Revertida { causa, .. } => Some(causa.as_ref()),
            _ => None,
        }
    }
}

impl From<io::Error> for ErroAtualizacao {
    fn from(e: io::Error) -> Self {
        Self::Io(e)
    }
}

impl From<serde_json::Error> for ErroAtualizacao {
    fn from(e: serde_json::Error) -> Self {
        Self::Json(e)
    }
}

impl From<ErroProtocolo> for ErroAtualizacao {
    fn from(e: ErroProtocolo) -> Self {
        Self::Protocolo(e)
    }
}

impl From<rusqlite::Error> for ErroAtualizacao {
    fn from(e: rusqlite::Error) -> Self {
        Self::Sqlite(e)
    }
}
