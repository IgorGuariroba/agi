//! Tipos de domínio compartilhados entre backend, CLI e integração na GUI.

use std::fmt;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

/// Canal de distribuição de releases selecionado pelo usuário.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Canal {
    /// Apenas releases finais sem identificador de pré-release.
    #[default]
    Estavel,
    /// Inclui pré-releases (`alfa`, `beta`, `rc`) além das versões estáveis.
    Alfa,
}

impl Canal {
    /// Nome canônico usado em configuração, CLI e exibição.
    #[must_use]
    pub const fn como_str(self) -> &'static str {
        match self {
            Self::Estavel => "estavel",
            Self::Alfa => "alfa",
        }
    }

    /// Rótulo amigável em português para exibição na interface.
    #[must_use]
    pub const fn rotulo(self) -> &'static str {
        match self {
            Self::Estavel => "Estável",
            Self::Alfa => "Alfa",
        }
    }

    /// Interpreta texto de entrada aceitando formas em português ou inglês.
    #[must_use]
    pub fn analisar(texto: &str) -> Option<Self> {
        match texto.trim().to_ascii_lowercase().as_str() {
            "estavel" | "estável" | "stable" => Some(Self::Estavel),
            "alfa" | "alpha" => Some(Self::Alfa),
            _ => None,
        }
    }
}

impl fmt::Display for Canal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.como_str())
    }
}

/// Preferências persistidas em `$XDG_CONFIG_HOME/agi/atualizacao.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConfiguracaoAtualizacao {
    /// Canal ativo para verificação e aplicação de atualizações.
    #[serde(default)]
    pub canal: Canal,
    /// Repositório `dono/nome` consultado quando não há espelho local.
    #[serde(default = "repositorio_padrao")]
    pub repositorio: String,
    /// URL base alternativa (por exemplo, servidor local de testes).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url_base: Option<String>,
}

impl Default for ConfiguracaoAtualizacao {
    fn default() -> Self {
        Self {
            canal: Canal::Estavel,
            repositorio: repositorio_padrao(),
            url_base: None,
        }
    }
}

fn repositorio_padrao() -> String {
    "IgorGuariroba/agi".to_owned()
}

/// Registro persistido da instalação validada em `$XDG_STATE_HOME/agi/versao-instalada.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VersaoInstalada {
    /// Versão `SemVer` sem o prefixo `v`.
    pub versao: String,
    /// Tag correspondente (por exemplo, `v0.2.0`).
    pub tag: String,
    /// Canal usado na instalação.
    pub canal: Canal,
    /// Resumo SHA-256 em hexadecimal do pacote instalado.
    pub sha256: String,
    /// Instante ISO-8601 UTC da instalação ou última atualização.
    pub instalado_em: String,
}

/// Asset publicado em um release do GitHub ou espelho.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AtivoRelease {
    /// Nome do arquivo publicado (por exemplo, `agi-v0.2.0-linux-x86_64.tar.gz`).
    pub name: String,
    /// URL direta para download do arquivo.
    pub browser_download_url: String,
}

/// Metadados brutos de release compatíveis com a API de Releases do GitHub.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReleaseBruto {
    /// Tag git do release (deve começar com `v`).
    pub tag_name: String,
    /// Nome legível opcional do release.
    #[serde(default)]
    pub name: Option<String>,
    /// Rascunho ainda não publicado (sempre ignorado).
    #[serde(default)]
    pub draft: bool,
    /// Marcação de pré-release no GitHub.
    #[serde(default)]
    pub prerelease: bool,
    /// Notas do release em Markdown.
    #[serde(default)]
    pub body: Option<String>,
    /// Data de publicação em ISO-8601.
    #[serde(default)]
    pub published_at: Option<String>,
    /// Arquivos anexados ao release.
    #[serde(default)]
    pub assets: Vec<AtivoRelease>,
}

/// Release selecionado e validado pronto para download e verificação.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InfoRelease {
    /// Versão `SemVer` sem prefixo `v`.
    pub versao: String,
    /// Tag completa do release (ex.: `v0.2.0`).
    pub tag: String,
    /// Canal correspondente (`Alfa` quando é pré-release, `Estavel` caso contrário).
    pub canal: Canal,
    /// Indica se trata de pré-release.
    pub pre_release: bool,
    /// Notas resumidas do release.
    pub notas: Option<String>,
    /// Data de publicação, quando informada.
    pub publicado_em: Option<String>,
    /// URL validada do arquivo `.tar.gz`.
    pub url_pacote: String,
    /// URL validada do arquivo `.tar.gz.sha256`.
    pub url_checksum: String,
    /// Nome esperado do pacote `.tar.gz`.
    pub nome_pacote: String,
}

/// Comparação entre a versão instalada e o release mais recente do canal.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "situacao", rename_all = "snake_case")]
pub enum SituacaoAtualizacao {
    /// Já está na versão mais recente (ou mais nova) do canal.
    Atualizada {
        /// Versão instalada atualmente.
        versao_atual: String,
        /// Canal consultado.
        canal: Canal,
        /// Último release conhecido no canal, se existir.
        ultimo_release: Option<InfoRelease>,
    },
    /// Existe uma versão mais nova disponível no canal escolhido.
    Disponivel {
        /// Versão instalada atualmente.
        versao_atual: String,
        /// Canal consultado.
        canal: Canal,
        /// Release selecionado para atualização.
        release: InfoRelease,
    },
}

/// Estado operacional do daemon observado no socket Unix pelo protocolo v1.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AtividadeDaemon {
    /// Threads que possuem um **Turno** iniciado e ainda não finalizado.
    pub turnos_em_andamento: Vec<String>,
    /// Identificadores das **Aprovações pendentes** aguardando decisão.
    pub aprovacoes_pendentes: Vec<String>,
    /// Última sequência confirmada no diário do daemon.
    pub ultima_sequencia: u64,
}

impl AtividadeDaemon {
    /// Verdadeiro se houver ao menos um **Turno** ativo ou **Aprovação pendente**.
    #[must_use]
    pub fn ocupado(&self) -> bool {
        !self.turnos_em_andamento.is_empty() || !self.aprovacoes_pendentes.is_empty()
    }

    /// Descrição curta em português da atividade atual do daemon.
    #[must_use]
    pub fn resumo(&self) -> String {
        match (
            self.turnos_em_andamento.len(),
            self.aprovacoes_pendentes.len(),
        ) {
            (0, 0) => "ocioso".to_owned(),
            (t, 0) => format!("{t} Turno(s) em andamento"),
            (0, a) => format!("{a} aprovação(ões) pendente(s)"),
            (t, a) => format!("{t} Turno(s) em andamento e {a} aprovação(ões) pendente(s)"),
        }
    }
}

/// Resultado da verificação direta de comunicação UI↔daemon pelo socket Unix.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResumoComunicacao {
    /// Versão de protocolo confirmada pelo socket.
    pub versao_protocolo: u32,
    /// Última sequência entregue no replay até o fechamento limpo.
    pub ultima_sequencia: u64,
    /// Atividade reconstruída pelo replay.
    pub atividade: AtividadeDaemon,
}

/// Resultado completo da ação de verificar atualizações.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResultadoVerificacao {
    /// Comparação entre instalada e remoto no canal atual.
    pub situacao: SituacaoAtualizacao,
    /// Estado atual do daemon, se ele estiver acessível no socket.
    pub atividade_daemon: Option<AtividadeDaemon>,
    /// Atualização já preparada/agendada esperando término de **Turno**, se houver.
    pub pendente: Option<AtualizacaoPendente>,
}

/// Política para lidar com **Turno** ativo ou **Aprovação pendente**.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PoliticaExecucao {
    /// Recusa imediatamente se houver **Turno** ou **Aprovação pendente**.
    #[default]
    Agora,
    /// Prepara e valida o pacote em staging e agenda para aplicar assim que o daemon ficar ocioso.
    QuandoTerminar,
    /// Ignora a verificação de atividade ativa (uso avançado/emergência).
    ForcarAgora,
}

/// Metadados da atualização já baixada, validada e aguardando término de **Turno** ou aprovação.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AtualizacaoPendente {
    /// Versão `SemVer` preparada para aplicar.
    pub versao: String,
    /// Tag correspondente.
    pub tag: String,
    /// Canal da atualização preparada.
    pub canal: Canal,
    /// SHA-256 esperado do pacote original.
    pub sha256_pacote: String,
    /// Diretório de staging com os arquivos já extraídos e validados.
    pub dir_preparado: PathBuf,
    /// Instante ISO-8601 UTC em que o agendamento foi gravado.
    pub agendada_em: String,
}

/// Etapas de progresso emitidas durante verificação ou atualização (útil para UI e logs).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "etapa", rename_all = "snake_case")]
pub enum EtapaAtualizacao {
    /// Consultando metadados de releases do canal selecionado.
    ConsultandoReleases,
    /// Baixando arquivo `.tar.gz` e `.sha256`.
    BaixandoPacote {
        /// Tag sendo baixada.
        tag: String,
    },
    /// Parcela do pacote recebida quando o servidor informa o tamanho.
    ProgressoDownload {
        /// Percentual inteiro entre zero e cem.
        percentual: u8,
    },
    /// Verificando SHA-256, entradas do tar e formato dos binários.
    VerificandoIntegridade {
        /// Tag sendo validada.
        tag: String,
    },
    /// Consultando o daemon no socket para saber se há **Turno** ou aprovação pendente.
    VerificandoAtividadeDaemon,
    /// Aguardando encerramento de **Turno** ou **Aprovação pendente**.
    AguardandoDaemonOcioso {
        /// Resumo atual do que ainda está em execução.
        atividade: AtividadeDaemon,
    },
    /// Fazendo cópia de segurança do SQLite e dos arquivos atuais antes da troca.
    PreparandoBackup,
    /// Parando `agi-daemon` antes de trocar os arquivos.
    ParandoDaemon,
    /// Substituindo UI, daemon, CLI e arquivos de integração juntos.
    SubstituindoArquivos,
    /// Reiniciando `agi-daemon` com a versão nova.
    IniciandoDaemon,
    /// Verificando comunicação UI↔daemon via socket Unix.
    VerificandoComunicacao,
    /// Executando rollback automático porque uma etapa após a parada falhou.
    ExecutandoRollback {
        /// Motivo resumido da falha.
        motivo: String,
    },
    /// Operação concluída.
    Concluida,
}

/// Desfecho bem-sucedido de uma operação de atualização.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "resultado", rename_all = "snake_case")]
pub enum ResultadoAtualizacao {
    /// Nenhuma versão mais nova disponível no canal.
    JaAtualizada {
        /// Versão já instalada.
        versao: String,
        /// Canal consultado.
        canal: Canal,
    },
    /// Pacote validado e preparado para aplicar assim que o daemon ficar ocioso.
    Agendada {
        /// Dados do staging preparado.
        pendente: AtualizacaoPendente,
        /// Atividade que motivou o agendamento.
        atividade: AtividadeDaemon,
    },
    /// UI, daemon, CLI e empacotamento atualizados juntos e validados.
    Aplicada {
        /// Versão anteriormente instalada, se registrada.
        versao_anterior: Option<String>,
        /// Nova versão instalada e verificada.
        versao_nova: String,
        /// Canal usado.
        canal: Canal,
        /// Caminho da cópia de segurança do SQLite criada antes da troca, se existia banco.
        backup_banco: Option<PathBuf>,
        /// Indica à GUI que ela deve reiniciar seu processo para carregar o novo `agi-ui`.
        reiniciar_ui: bool,
    },
}

/// Estado resumido da instalação atual e de eventual agendamento.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StatusInstalacao {
    /// Versão instalada reportada por metadados ou pelo próprio binário.
    pub versao_atual: String,
    /// Registro detalhado em disco, se presente.
    pub registro: Option<VersaoInstalada>,
    /// Configuração de atualização vigente.
    pub configuracao: ConfiguracaoAtualizacao,
    /// Atualização agendada aguardando conclusão de Turno, se houver.
    pub pendente: Option<AtualizacaoPendente>,
    /// Estado atual do daemon no socket, se estiver ativo e respondendo.
    pub atividade_daemon: Option<AtividadeDaemon>,
    /// Caminho do banco SQLite principal.
    pub caminho_banco: PathBuf,
    /// Caminho do socket Unix do daemon.
    pub caminho_socket: Option<PathBuf>,
}

/// Estado persistido de uma transação de troca em curso (para diagnóstico pós-queda).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EstadoTransacao {
    /// Transação iniciada; backups locais criados.
    EmAndamento,
    /// Arquivos substituídos; aguardando verificação final do daemon.
    ArquivosTrocados,
    /// Rollback disparado após falha pós-parada.
    EmRollback,
}

/// Registro em disco de uma transação ativa em `$XDG_STATE_HOME/agi/atualizacao/transacao.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TransacaoAtualizacao {
    /// Versão antes da troca, quando conhecida.
    pub versao_anterior: Option<String>,
    /// Versão alvo da troca.
    pub versao_nova: String,
    /// Diretório com cópia dos binários e arquivos de empacotamento anteriores.
    pub dir_backup_arquivos: PathBuf,
    /// Caminho da cópia consistente do SQLite criada antes da troca, se existia banco.
    pub backup_banco: Option<PathBuf>,
    /// Estado atual da transação.
    pub estado: EstadoTransacao,
    /// Instante ISO-8601 UTC de abertura da transação.
    pub iniciada_em: String,
}
