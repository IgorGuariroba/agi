//! Diário de eventos do daemon (ADR 0010): cada evento recebe a próxima
//! [`Sequencia`], e a UI reassina a partir da última que aplicou.
//!
//! Persistência (ADR 0008): o SQLite do daemon é a fonte da verdade do
//! histórico. Cada evento de **Turno** é gravado numa linha da tabela
//! `eventos` (envelope do protocolo) antes de existir para quem assina; o
//! replay ([`Diario::desde`]) lê do banco. O id de sessão de cada CLI fica na
//! tabela `sessoes_cli`, um por Thread e **Provedor**, fora dos eventos, só
//! para o `--resume` continuar a conversa nele.
//! Com [`Diario::abrir`], o banco usa WAL com `synchronous=FULL` e lock
//! exclusivo: duas instâncias do daemon nunca escrevem no mesmo histórico.
//! Criação e abertura passam em série por um flock em `<banco>.abertura`.
//! A ordem completa das travas está no ADR 0008 ("Ordem de travas").
//! `FULL` faz `fsync` do WAL a cada commit, para o evento confirmado
//! sobreviver também a queda de energia; com `NORMAL`, o último commit pode
//! se perder nesse caso. Os testes só cobrem a queda do processo (SIGKILL),
//! que `NORMAL` também sobrevive, porque o dado já está no cache de páginas
//! do kernel: a escolha de `FULL` não é verificada por teste.
//!
//! Instalações anteriores gravavam o diário em JSON Lines (`diario.jsonl`):
//! [`Diario::abrir_importando`] o copia para o banco, com as mesmas
//! sequências, uma vez, na primeira abertura (banco sem eventos), sob a
//! guarda de instância que as duas versões tomam (ver `inicio::iniciar`).
//! Essa guarda só vale para o mesmo socket; por isso o diário também segura
//! um flock exclusivo no próprio `diario.jsonl` (criado se faltar) enquanto
//! viver. O daemon antigo toma esse mesmo flock, sem esperar, antes de ler
//! ou gravar o arquivo, e encerra com erro se não consegue: com outro
//! `XDG_RUNTIME_DIR` e o mesmo `XDG_STATE_HOME`, ele não grava nada depois
//! da importação. Limite: a garantia depende desse flock do daemon antigo
//! (presente na master desde 0f35a28); um processo que grave no arquivo sem
//! tomá-lo, ou um sistema de arquivos sem flock, fica fora dela.
//!
//! Gravação com resultado indeterminado: se o SQLite devolve erro ao gravar
//! um evento (ex.: `fsync` do WAL falhou depois de os quadros irem para o
//! disco), o evento pode reaparecer após uma queda. O diário então não o
//! aplica nem publica, e recusa toda gravação (eventos e sessões do CLI) com
//! [`ErroDiario::Indeterminado`] até ser reaberto; ao reabrir, o estado vem
//! só do banco. Até lá, o replay ([`Diario::desde`], inclusive o que repõe um
//! assinante lento) só entrega até a última sequência confirmada em memória,
//! mesmo que a linha esteja no banco. Como nada foi aceito depois, o produtor
//! identifica a repetição pela sequência: só reenvia depois de reabrir e
//! consultar [`Diario::ultima`]; se `ultima() >= seq`, o evento entrou e não
//! deve ser reenviado. Um reenvio feito sem essa consulta (ex.: depois de uma
//! queda) pode duplicar o evento com outra sequência: fica fora da garantia.
//!
//! Também guarda o estado de cada **Aprovação pendente**. Regras:
//! - só a primeira decisão vira evento, e só por [`Diario::decidir`]; anexar
//!   `AprovacaoDecidida` direto é recusado, para a regra não ser contornada;
//! - aprovação cancelada não aceita decisão; cancelar só vale para aprovação
//!   pendente e na Thread dela;
//! - reanunciar um id de aprovação já visto é recusado: não reabre nem
//!   republica a pendência (uma chamada recriada no `--resume` tem id novo).

use std::collections::HashMap;
use std::fmt;
use std::fs::{File, OpenOptions, TryLockError};
use std::io::{self, Read};
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;

use agi_protocolo::{
    AprovacaoId, ComandoId, CorpoEvento, Decisao, ErroProtocolo, Esforco, Evento, Sequencia,
    ThreadId, codificar, decodificar,
};
use rusqlite::types::ValueRef;
use rusqlite::{Connection, ErrorCode, OptionalExtension, params};

use crate::ouvinte::GuardaInstancia;

/// Versão do esquema do banco (`PRAGMA user_version`).
///
/// Fora da garantia de compatibilidade: bancos criados antes de 264e681
/// (ex.: pelo DDL de 955597b, sem a tabela `importacoes`) também dizem
/// esquema 1. São produtos do desenvolvimento do M1.2 e devem ser recriados;
/// o daemon encerra com `no such table: importacoes` e não os migra.
const ESQUEMA: i64 = 1;

const CRIAR_ESQUEMA: &str = "
    CREATE TABLE eventos (
        seq INTEGER PRIMARY KEY,
        thread TEXT NOT NULL,
        -- Envelope JSON do protocolo (`codificar`), sem a quebra de linha.
        evento TEXT NOT NULL
    ) STRICT;
    -- Um id por Provedor: a Thread que troca de Agente mantém o do anterior.
    CREATE TABLE sessoes_cli (
        thread TEXT NOT NULL,
        provedor TEXT NOT NULL,
        sessao TEXT NOT NULL,
        PRIMARY KEY (thread, provedor)
    ) STRICT;
    -- Importações concluídas (ex.: o diário JSON Lines antigo): cada uma roda
    -- uma vez, mesmo que não traga nenhuma linha.
    CREATE TABLE importacoes (
        origem TEXT PRIMARY KEY
    ) STRICT;
";

/// Tabela acrescentada sem mudar a versão do esquema: criada também em bancos
/// anteriores e ignorada por versões que não a conhecem.
const CRIAR_OPCOES_TURNO: &str = "
    -- Modelo e Esforço do último Turno da Thread, para a retomada (ADR 0009).
    CREATE TABLE IF NOT EXISTS opcoes_turno (
        thread TEXT PRIMARY KEY,
        modelo TEXT,
        esforco TEXT
    ) STRICT;
";

/// Origem, em `importacoes`, do diário JSON Lines das versões anteriores.
const ORIGEM_LEGADO: &str = "diario.jsonl";
const CRIAR_EDICOES_HARNESS: &str = "
    CREATE TABLE IF NOT EXISTS edicoes_harness (
        seq INTEGER PRIMARY KEY,
        problema_id TEXT NOT NULL,
        split TEXT NOT NULL,
        registro TEXT NOT NULL
    ) STRICT;
    CREATE INDEX IF NOT EXISTS edicoes_harness_problema
        ON edicoes_harness (problema_id, split, seq);
    CREATE INDEX IF NOT EXISTS edicoes_harness_split
        ON edicoes_harness (split, seq);
";

/// **Modelo** e **Esforço** escolhidos para um **Turno**; `None` usa o padrão
/// do **Agente**.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OpcoesTurno {
    pub modelo: Option<String>,
    pub esforco: Option<Esforco>,
}

/// Id da sessão que o CLI do **Agente** devolve, usado só no `--resume`.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct SessaoCliId(pub String);

/// **Provedor** cujo CLI devolveu o id de sessão (ex.: `"claude"`, `"codex"`).
/// Uma Thread que troca de **Agente** guarda um id por Provedor.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ProvedorId(pub String);

#[derive(Debug)]
pub struct Diario {
    banco: Connection,
    ultima: u64,
    aprovacoes: HashMap<AprovacaoId, Aprovacao>,
    /// Sequência cuja gravação teve resultado indeterminado: nada mais é
    /// gravado até reabrir.
    indeterminado: Option<Sequencia>,
    /// `diario.jsonl` antigo com flock exclusivo, mantido enquanto o diário
    /// viver (só em [`Diario::abrir_importando`]).
    _legado: Option<crate::Trava>,
    /// Costura de teste: a próxima gravação persiste e mesmo assim devolve
    /// erro, como um `fsync` que falha depois de os quadros irem para o WAL.
    #[cfg(test)]
    pub(crate) falhar_apos_gravar: bool,
    /// Costura de teste: toda leitura de eventos do banco falha.
    #[cfg(test)]
    pub(crate) falhar_leitura: bool,
    #[cfg(test)]
    pub(crate) ultima_leitura: std::cell::Cell<Option<std::thread::ThreadId>>,
}

pub use agi_protocolo::{EdicaoHarness, ErroValidacaoHarness, RegistroEdicaoHarness};

/// Limites de uma página da listagem: a resposta é uma linha só e, enquanto é
/// escrita, a conexão não lê outros comandos.
const MAX_PAGINA_HARNESS: usize = 50;
const MAX_BYTES_PAGINA_HARNESS: usize = 64 * 1024;

/// Erro de validação ou persistência de tentativa de harness.
#[derive(Debug)]
pub enum ErroEdicaoHarness {
    Validacao(String),
    /// O diário não aceita gravações (ver [`ErroDiario::Indeterminado`]).
    Diario(ErroDiario),
    Sqlite(rusqlite::Error),
    Json(serde_json::Error),
}

impl fmt::Display for ErroEdicaoHarness {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Validacao(motivo) => write!(f, "registro de harness inválido: {motivo}"),
            Self::Diario(erro) => write!(f, "{erro}"),
            Self::Sqlite(erro) => write!(f, "SQLite do registro de harness: {erro}"),
            Self::Json(erro) => write!(f, "JSON do registro de harness: {erro}"),
        }
    }
}

impl std::error::Error for ErroEdicaoHarness {}

impl From<ErroDiario> for ErroEdicaoHarness {
    fn from(erro: ErroDiario) -> Self {
        Self::Diario(erro)
    }
}

impl From<ErroValidacaoHarness> for ErroEdicaoHarness {
    fn from(erro: ErroValidacaoHarness) -> Self {
        Self::Validacao(erro.0)
    }
}

impl From<rusqlite::Error> for ErroEdicaoHarness {
    fn from(erro: rusqlite::Error) -> Self {
        Self::Sqlite(erro)
    }
}

impl From<serde_json::Error> for ErroEdicaoHarness {
    fn from(erro: serde_json::Error) -> Self {
        Self::Json(erro)
    }
}

#[derive(Debug)]
struct Aprovacao {
    thread: ThreadId,
    estado: EstadoAprovacao,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum EstadoAprovacao {
    Pendente,
    Decidida,
    Cancelada,
}

/// Efeito de uma decisão aceita.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Resultado {
    /// Primeira decisão: virou evento `AprovacaoDecidida` com esta sequência.
    Registrada(Sequencia),
    /// A aprovação já tinha sido decidida; nada foi registrado.
    Repetida,
}

/// Decisão que não pode ser aplicada.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErroDecisao {
    /// Nenhum `AprovacaoPendente` com esse id passou pelo diário.
    AprovacaoDesconhecida,
    /// A aprovação foi cancelada (ex.: Turno interrompido) antes de ser decidida.
    AprovacaoCancelada,
}

/// Cancelamento que não pode ser aplicado (nada é gravado nem publicado).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErroCancelamento {
    AprovacaoDesconhecida,
    /// Decidida é final: cancelar depois não muda nada.
    JaDecidida,
    JaCancelada,
    /// O cancelamento veio de outra Thread que não a da aprovação.
    ThreadErrada,
}

#[derive(Debug)]
pub enum ErroDiario {
    Io(io::Error),
    Sqlite(rusqlite::Error),
    Protocolo(ErroProtocolo),
    /// Linha da tabela `eventos` que não é um evento válido na sequência.
    Corrompido {
        /// `seq` da linha no banco.
        linha: u64,
        motivo: String,
    },
    /// Banco criado por uma versão do daemon com esquema que esta não conhece.
    EsquemaDesconhecido {
        versao: i64,
    },
    Decisao(ErroDecisao),
    Cancelamento(ErroCancelamento),
    /// `AprovacaoDecidida` só entra pelo [`Diario::decidir`].
    DecisaoSoPorDecidir,
    /// `AprovacaoPendente` com um id que o diário já conhece.
    PendenciaRepetida,
    /// Outro processo (outra instância do daemon) já tem o diário aberto.
    EmUso,
    /// Linha completa do diário JSON Lines antigo que não é um evento válido
    /// na sequência; nada foi importado.
    LegadoCorrompido {
        /// Número da linha no arquivo, a partir de 1.
        linha: usize,
        motivo: String,
    },
    /// A gravação do evento `seq` falhou depois de começar (ex.: `fsync` do
    /// WAL): ele pode ou não estar no disco. O diário recusa novas gravações
    /// com este mesmo erro (sem `causa`) até ser reaberto; a reabertura
    /// reconcilia pelo banco, e `ultima() >= seq` diz que o evento entrou.
    Indeterminado {
        seq: Sequencia,
        causa: Option<rusqlite::Error>,
    },
}

impl fmt::Display for ErroDiario {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(e) => write!(f, "E/S do diário: {e}"),
            Self::Sqlite(e) => write!(f, "SQLite do diário: {e}"),
            Self::Protocolo(e) => write!(f, "{e}"),
            Self::Corrompido { linha, motivo } => {
                write!(f, "diário corrompido no evento {linha}: {motivo}")
            }
            Self::EsquemaDesconhecido { versao } => write!(
                f,
                "esquema {versao} do diário é desconhecido (esperado {ESQUEMA}): \
                 o banco veio de outra versão do agi-daemon"
            ),
            Self::Decisao(ErroDecisao::AprovacaoDesconhecida) => {
                write!(f, "aprovação desconhecida")
            }
            Self::Decisao(ErroDecisao::AprovacaoCancelada) => write!(f, "aprovação cancelada"),
            Self::Cancelamento(e) => write!(f, "cancelamento recusado: {e:?}"),
            Self::DecisaoSoPorDecidir => {
                write!(f, "decisão de aprovação só pode ser registrada por decidir")
            }
            Self::PendenciaRepetida => write!(f, "aprovação pendente já anunciada"),
            Self::EmUso => write!(
                f,
                "o diário já está aberto por outra instância do agi-daemon"
            ),
            Self::LegadoCorrompido { linha, motivo } => write!(
                f,
                "diário JSON Lines antigo corrompido na linha {linha}: {motivo}; \
                 nada foi importado"
            ),
            Self::Indeterminado { seq, causa } => {
                write!(f, "não se sabe se o evento {} foi gravado", seq.0)?;
                if let Some(c) = causa {
                    write!(f, " ({c})")?;
                }
                write!(f, "; o diário não aceita gravações até ser reaberto")
            }
        }
    }
}

impl std::error::Error for ErroDiario {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(e) => Some(e),
            Self::Sqlite(e) => Some(e),
            Self::Protocolo(e) => Some(e),
            Self::Indeterminado { causa: Some(c), .. } => Some(c),
            _ => None,
        }
    }
}

impl From<io::Error> for ErroDiario {
    fn from(e: io::Error) -> Self {
        Self::Io(e)
    }
}

impl From<rusqlite::Error> for ErroDiario {
    fn from(e: rusqlite::Error) -> Self {
        // Lock exclusivo de outra conexão: outra instância do daemon.
        match e.sqlite_error_code() {
            Some(ErrorCode::DatabaseBusy | ErrorCode::DatabaseLocked) => Self::EmUso,
            _ => Self::Sqlite(e),
        }
    }
}

impl From<ErroProtocolo> for ErroDiario {
    fn from(e: ErroProtocolo) -> Self {
        Self::Protocolo(e)
    }
}

impl From<ErroCancelamento> for ErroDiario {
    fn from(e: ErroCancelamento) -> Self {
        Self::Cancelamento(e)
    }
}

impl From<ErroDecisao> for ErroDiario {
    fn from(e: ErroDecisao) -> Self {
        Self::Decisao(e)
    }
}

impl Diario {
    /// Acrescenta uma tentativa validada e devolve sua ordem persistida.
    ///
    /// # Errors
    ///
    /// Falha se a edição for inválida ou não puder ser gravada no banco.
    pub fn registrar_edicao_harness(
        &mut self,
        registro: &EdicaoHarness,
    ) -> Result<u64, ErroEdicaoHarness> {
        registro.validar()?;
        self.recusar_se_indeterminado()?;
        let json = serde_json::to_string(registro)?;
        self.banco.execute(
            "INSERT INTO edicoes_harness (problema_id, split, registro) VALUES (?1, ?2, ?3)",
            params![registro.problema_id, registro.split, json],
        )?;
        u64::try_from(self.banco.last_insert_rowid())
            .map_err(|_| ErroEdicaoHarness::Validacao("sequência SQLite inválida".into()))
    }

    /// Lê uma página do histórico em ordem persistida, depois da sequência
    /// `depois_de`. O `bool` diz se há mais. Sem `split`, só `evolve`: as
    /// observações `held-out` não podem orientar edições (ADR 0011).
    ///
    /// # Errors
    ///
    /// Falha se os filtros forem inválidos ou se a consulta ao banco falhar.
    pub fn edicoes_harness(
        &self,
        problema_id: Option<&str>,
        split: Option<&str>,
        depois_de: u64,
    ) -> Result<(Vec<RegistroEdicaoHarness>, bool), ErroEdicaoHarness> {
        agi_protocolo::validar_filtro_harness(problema_id, split)?;
        let split = split.unwrap_or("evolve");
        let depois_de = i64::try_from(depois_de).unwrap_or(i64::MAX);
        // Consultas separadas para cada uma usar seu índice.
        let filtro = if problema_id.is_some() {
            "problema_id = ?3 AND"
        } else {
            "?3 IS NULL AND"
        };
        let mut stmt = self.banco.prepare(&format!(
            "SELECT seq, registro FROM edicoes_harness
             WHERE {filtro} split = ?1 AND seq > ?2 ORDER BY seq"
        ))?;
        let mut linhas = stmt.query(params![split, depois_de, problema_id])?;
        let mut pagina = Vec::new();
        let mut bytes = 0;
        while let Some(linha) = linhas.next()? {
            let seq = u64::try_from(linha.get::<_, i64>(0)?)
                .map_err(|_| ErroEdicaoHarness::Validacao("sequência SQLite inválida".into()))?;
            let json: String = linha.get(1)?;
            bytes += json.len();
            // Um registro maior que o limite vai sozinho, para a leitura avançar.
            if !pagina.is_empty()
                && (pagina.len() == MAX_PAGINA_HARNESS || bytes > MAX_BYTES_PAGINA_HARNESS)
            {
                return Ok((pagina, true));
            }
            pagina.push(RegistroEdicaoHarness {
                seq,
                registro: serde_json::from_str(&json)?,
            });
        }
        Ok((pagina, false))
    }

    /// Diário num SQLite só em memória (testes; nada sobrevive ao processo).
    ///
    /// # Errors
    ///
    /// Falha se o SQLite não conseguir criar ou inicializar o banco em memória.
    pub fn em_memoria() -> Result<Self, ErroDiario> {
        let banco = Connection::open_in_memory()?;
        Self::carregar(banco, None)
    }

    /// Abre (ou cria, com permissão 0600) o banco do diário e reconstrói
    /// sequência e estado das aprovações. Falha com [`ErroDiario::EmUso`] se
    /// outra instância já o tem aberto, e com [`ErroDiario::Corrompido`] se
    /// um evento gravado for ilegível ou estiver fora de sequência.
    ///
    /// # Errors
    ///
    /// Falha ao abrir ou migrar o banco ou ao reconstruir o estado a partir dos eventos.
    pub fn abrir(caminho: &Path) -> Result<Self, ErroDiario> {
        Self::abrir_com(caminho, None)
    }

    /// Como [`Diario::abrir`], importando antes o diário JSON Lines das
    /// versões anteriores (`legado`), se ele existir e o banco ainda não
    /// tiver eventos. A importação preserva as sequências e roda na mesma
    /// transação exclusiva da carga: ou entra inteira, ou nada entra. Sua
    /// conclusão fica registrada nessa transação, mesmo sem linhas
    /// importadas (arquivo ausente, vazio ou só com cauda incompleta): depois
    /// dela, o arquivo antigo não é lido de novo (nem apagado).
    /// Falha com [`ErroDiario::LegadoCorrompido`] se uma linha completa for
    /// inválida, e com [`ErroDiario::EmUso`] se outro processo (um daemon
    /// antigo) segura o arquivo, mesmo com a importação já concluída.
    ///
    /// O arquivo (criado com 0600 se faltar) fica com flock exclusivo até o
    /// diário cair, antes da importação e do registro da conclusão: o daemon
    /// antigo toma esse flock antes de gravar e, sem ele, encerra sem gravar.
    /// Exige também a guarda de instância, que quem chama mantém até
    /// encerrar.
    ///
    /// # Errors
    ///
    /// Falha ao abrir o banco, importar o diário legado ou reconstruir o estado dos eventos.
    pub fn abrir_importando(
        caminho: &Path,
        legado: &Path,
        _instancia: &GuardaInstancia,
    ) -> Result<Self, ErroDiario> {
        Self::abrir_com(caminho, Some(legado))
    }

    fn abrir_com(caminho: &Path, legado: Option<&Path>) -> Result<Self, ErroDiario> {
        // Criação e abertura em série, entre threads e processos, até o lock
        // exclusivo do SQLite ser tomado em `carregar`: sem isso, outra
        // abertura no mesmo processo poderia tomar o lock enquanto o
        // descritor da criação abaixo ainda existe, e fechá-lo soltaria os
        // locks POSIX do processo no arquivo.
        let _abertura = travar_abertura(caminho)?;
        // Antes do banco: nada é importado nem marcado sem o arquivo travado.
        let legado = legado.map(travar_legado).transpose()?;
        // Cria o arquivo vazio com 0600 antes do SQLite, que usaria 0644; o
        // SQLite copia essa permissão para o `-wal`. Só cria: um arquivo que
        // já existe é aberto apenas pelo SQLite. Fechar um descritor próprio
        // dele soltaria os locks POSIX que este processo tem no arquivo (por
        // exemplo, de um diário já aberto aqui) e deixaria outra instância
        // abrir o mesmo histórico.
        match OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(caminho)
        {
            Ok(criado) => {
                #[cfg(test)]
                APOS_CRIAR.take().into_iter().for_each(|f| f());
                drop(criado);
            }
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e.into()),
        }
        let banco = Connection::open(caminho)?;
        // Sem espera: banco ocupado é outra instância, não contenção passageira.
        banco.busy_timeout(std::time::Duration::ZERO)?;
        // Lock exclusivo mantido até fechar a conexão, tomado no primeiro
        // acesso de escrita (o `BEGIN EXCLUSIVE` em `carregar`).
        banco.pragma_update(None, "locking_mode", "EXCLUSIVE")?;
        // Esquema conferido antes de qualquer mudança no arquivo: um banco de
        // outra versão é recusado sem virar WAL. Reconferido sob o lock
        // exclusivo em `carregar`.
        conferir_esquema(banco.pragma_query_value(None, "user_version", |r| r.get(0))?)?;
        banco.pragma_update(None, "journal_mode", "WAL")?;
        // Não verificado por teste: ver o comentário do módulo.
        banco.pragma_update(None, "synchronous", "FULL")?;
        Self::carregar(banco, legado)
    }

    /// Cria o esquema se o banco for novo, importa o diário antigo se o banco
    /// estiver vazio e reaplica os eventos gravados.
    fn carregar(
        mut banco: Connection,
        mut legado: Option<crate::Trava>,
    ) -> Result<Self, ErroDiario> {
        let tx = banco.transaction_with_behavior(rusqlite::TransactionBehavior::Exclusive)?;
        if conferir_esquema(tx.pragma_query_value(None, "user_version", |r| r.get(0))?)? {
            tx.execute_batch(CRIAR_ESQUEMA)?;
            tx.pragma_update(None, "user_version", ESQUEMA)?;
        }
        tx.execute_batch(CRIAR_OPCOES_TURNO)?;
        tx.execute_batch(CRIAR_EDICOES_HARNESS)?;
        if let Some(legado) = legado.as_mut() {
            let (feita, vazio): (bool, bool) = tx.query_row(
                "SELECT EXISTS (SELECT 1 FROM importacoes WHERE origem = ?1),
                        NOT EXISTS (SELECT 1 FROM eventos)",
                [ORIGEM_LEGADO],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )?;
            if !feita {
                if vazio {
                    importar_legado(&tx, &mut legado.0)?;
                }
                // Na mesma transação: a conclusão vale mesmo sem linhas
                // importadas (arquivo ausente, vazio ou só com cauda
                // incompleta), e o arquivo não é relido no próximo início.
                tx.execute(
                    "INSERT INTO importacoes (origem) VALUES (?1)",
                    [ORIGEM_LEGADO],
                )?;
            }
        }
        tx.commit()?;

        let mut diario = Self {
            banco,
            ultima: 0,
            aprovacoes: HashMap::new(),
            indeterminado: None,
            _legado: legado,
            #[cfg(test)]
            falhar_apos_gravar: false,
            #[cfg(test)]
            falhar_leitura: false,
            #[cfg(test)]
            ultima_leitura: std::cell::Cell::new(None),
        };
        // Todas as linhas, inclusive `seq <= 0`, que o replay nunca lê.
        for evento in ler_todos(&diario.banco)? {
            if evento.seq.0 != diario.ultima + 1 {
                return Err(ErroDiario::Corrompido {
                    linha: evento.seq.0,
                    motivo: format!("sequência {} depois de {}", evento.seq.0, diario.ultima),
                });
            }
            diario.aplicar(&evento);
        }
        Ok(diario)
    }

    /// Anexa um evento com a próxima sequência (a primeira é 1).
    ///
    /// # Errors
    ///
    /// Falha se o evento violar as regras de aprovação ou não puder ser gravado no diário.
    pub fn anexar(
        &mut self,
        thread: ThreadId,
        corpo: CorpoEvento,
    ) -> Result<Sequencia, ErroDiario> {
        self.anexar_confirmado(thread, corpo).map(|e| e.seq)
    }

    /// Como [`Diario::anexar`], devolvendo o evento como foi gravado, para
    /// publicar sem ler o banco de novo.
    pub(crate) fn anexar_confirmado(
        &mut self,
        thread: ThreadId,
        corpo: CorpoEvento,
    ) -> Result<Evento, ErroDiario> {
        match &corpo {
            CorpoEvento::AprovacaoDecidida { .. } => return Err(ErroDiario::DecisaoSoPorDecidir),
            CorpoEvento::AprovacaoPendente { aprovacao, .. }
                if self.aprovacoes.contains_key(aprovacao) =>
            {
                return Err(ErroDiario::PendenciaRepetida);
            }
            CorpoEvento::AprovacaoCancelada { aprovacao } => {
                self.validar_cancelamento(&thread, aprovacao)?;
            }
            _ => {}
        }
        self.registrar(thread, corpo)
    }

    /// Sequência do último evento anexado (`Sequencia(0)` se vazio).
    #[must_use]
    pub fn ultima(&self) -> Sequencia {
        Sequencia(self.ultima)
    }

    /// Último destino e trecho recente da própria Thread, somente na troca.
    pub(crate) fn contexto_troca(
        &self,
        thread: &ThreadId,
        atual: &agi_protocolo::Destino,
    ) -> Result<Option<(agi_protocolo::Destino, String)>, ErroDiario> {
        use agi_protocolo::Destino;
        let ate = i64::try_from(self.ultima).map_err(io::Error::other)?;
        let mut consulta = self.banco.prepare_cached(
            "SELECT seq, evento FROM eventos WHERE thread=?1 AND seq<=?2
             AND json_extract(evento,'$.dados.tipo') IN ('turno_iniciado','turno_no_projeto')
             ORDER BY seq DESC LIMIT 1",
        )?;
        let mut eventos = ler_consulta(consulta.query(params![thread.0, ate])?)?;
        let Some(evento) = eventos.pop() else {
            return Ok(None);
        };
        let anterior = match evento.corpo {
            CorpoEvento::TurnoNoProjeto { destino, .. } => destino,
            _ => Destino::default(),
        };
        if anterior.pasta.is_some() && anterior.pasta != atual.pasta {
            return Err(io::Error::other("A pasta de uma Thread existente não pode mudar").into());
        }
        if anterior.agente == atual.agente {
            return Ok(None);
        }
        let mut consulta = self.banco.prepare_cached(
            "SELECT seq, evento FROM eventos WHERE thread=?1 AND seq<=?2
             AND json_extract(evento,'$.dados.tipo') IN ('texto_parcial','turno_no_projeto')
             ORDER BY seq DESC LIMIT 6000",
        )?;
        let mut linhas = consulta.query(params![thread.0, ate])?;
        let mut partes = Vec::new();
        let mut limite = 6000;
        while let Some(linha) = linhas.next()? {
            let evento = ler_linha(linha.get(0)?, linha.get_ref(1)?)?;
            let trecho = match evento.corpo {
                CorpoEvento::TurnoNoProjeto { pedido, .. } => {
                    format!("\nUsuário: {pedido}\nAgente: ")
                }
                CorpoEvento::TextoParcial { texto } => texto,
                _ => continue,
            };
            let fim = trecho.chars().rev().take(limite).collect::<String>();
            limite -= fim.chars().count();
            partes.push(fim.chars().rev().collect::<String>());
            if limite == 0 {
                break;
            }
        }
        partes.reverse();
        Ok(Some((anterior, partes.concat())))
    }

    /// Replay de `Assinar { desde }`: eventos com sequência maior que `seq`,
    /// em ordem, lidos do SQLite, até a última sequência confirmada em
    /// memória ([`Diario::ultima`]). Uma linha que o `INSERT` persistiu mas
    /// que a gravação devolveu como [`ErroDiario::Indeterminado`] fica de fora
    /// até a reabertura reconciliar pelo banco.
    ///
    /// # Errors
    ///
    /// Falha se não for possível ler ou decodificar os eventos após a sequência indicada.
    pub fn desde(&self, seq: Sequencia) -> Result<Vec<Evento>, ErroDiario> {
        #[cfg(test)]
        self.ultima_leitura.set(Some(std::thread::current().id()));
        #[cfg(test)]
        if self.falhar_leitura {
            return Err(io::Error::other("leitura simulada falhou").into());
        }
        let ate = i64::try_from(self.ultima).map_err(io::Error::other)?;
        ler_eventos(&self.banco, i64::try_from(seq.0).unwrap_or(i64::MAX), ate)
    }

    /// Registra a decisão de uma aprovação. Só a primeira vale (ADR 0010):
    /// as seguintes, com qualquer comando ou decisão, são [`Resultado::Repetida`].
    ///
    /// # Errors
    ///
    /// Falha se a aprovação for desconhecida ou estiver cancelada ou se a gravação da decisão
    /// falhar.
    pub fn decidir(
        &mut self,
        comando: ComandoId,
        aprovacao: &AprovacaoId,
        decisao: Decisao,
    ) -> Result<Resultado, ErroDiario> {
        Ok(
            match self.decidir_confirmado(comando, aprovacao, decisao)? {
                Some(evento) => Resultado::Registrada(evento.seq),
                None => Resultado::Repetida,
            },
        )
    }

    pub(crate) fn ja_decidida(&self, id: &AprovacaoId) -> bool {
        self.aprovacoes
            .get(id)
            .is_some_and(|a| matches!(a.estado, EstadoAprovacao::Decidida))
    }

    /// Como [`Diario::decidir`], devolvendo o evento gravado (`None` se a
    /// decisão é repetida), para publicar sem ler o banco de novo.
    pub(crate) fn decidir_confirmado(
        &mut self,
        comando: ComandoId,
        aprovacao: &AprovacaoId,
        decisao: Decisao,
    ) -> Result<Option<Evento>, ErroDiario> {
        let estado = self
            .aprovacoes
            .get(aprovacao)
            .ok_or(ErroDecisao::AprovacaoDesconhecida)?;
        match estado.estado {
            EstadoAprovacao::Decidida => Ok(None),
            EstadoAprovacao::Cancelada => Err(ErroDecisao::AprovacaoCancelada.into()),
            EstadoAprovacao::Pendente => {
                let thread = estado.thread.clone();
                let evento = self.registrar(
                    thread,
                    CorpoEvento::AprovacaoDecidida {
                        aprovacao: aprovacao.clone(),
                        comando,
                        decisao,
                    },
                )?;
                Ok(Some(evento))
            }
        }
    }

    /// Guarda o id de sessão do CLI do Provedor na Thread, trocando o
    /// anterior desse mesmo Provedor. Serve só para o `--resume`; o histórico
    /// continua nos eventos. Recusado com [`ErroDiario::Indeterminado`]
    /// enquanto o diário estiver travado por uma gravação indeterminada.
    ///
    /// # Errors
    ///
    /// Falha se o banco não puder salvar a sessão do provedor para a thread.
    pub fn guardar_sessao_cli(
        &mut self,
        thread: &ThreadId,
        provedor: &ProvedorId,
        sessao: &SessaoCliId,
    ) -> Result<(), ErroDiario> {
        self.recusar_se_indeterminado()?;
        self.banco.execute(
            "INSERT INTO sessoes_cli (thread, provedor, sessao) VALUES (?1, ?2, ?3)
             ON CONFLICT (thread, provedor) DO UPDATE SET sessao = excluded.sessao",
            params![thread.0, provedor.0, sessao.0],
        )?;
        Ok(())
    }

    /// Importa uma **Thread** feita fora do AGI: guarda a sessão do CLI e anexa os eventos
    /// numa transação só, para uma queda não deixar um **Turno** pela metade (que a retomada
    /// da ADR 0009 continuaria). Recusa uma Thread que já tenha eventos.
    ///
    /// # Errors
    ///
    /// Falha se a Thread já existir, se o diário estiver travado por uma gravação
    /// indeterminada ou se o banco não gravar; uma falha no `COMMIT` trava o diário.
    pub(crate) fn importar_thread(
        &mut self,
        thread: &ThreadId,
        provedor: &ProvedorId,
        sessao: &SessaoCliId,
        corpos: Vec<CorpoEvento>,
    ) -> Result<Vec<Evento>, ErroDiario> {
        self.recusar_se_indeterminado()?;
        let existe: bool = self.banco.query_row(
            "SELECT EXISTS (SELECT 1 FROM eventos WHERE thread = ?1)",
            params![thread.0],
            |r| r.get(0),
        )?;
        if existe {
            return Err(io::Error::other("A Thread já existe").into());
        }
        let mut eventos = Vec::with_capacity(corpos.len());
        let mut linhas = Vec::with_capacity(corpos.len());
        for (i, corpo) in (1..).zip(corpos) {
            let linha = codificar(&Evento {
                seq: Sequencia(self.ultima + i),
                thread: thread.clone(),
                corpo,
            })?;
            let evento: Evento = decodificar(&linha)?;
            linhas.push(linha);
            eventos.push(evento);
        }
        let Some(ultimo) = eventos.last().map(|e| e.seq) else {
            return Ok(eventos);
        };
        let tx = self.banco.transaction()?;
        tx.execute(
            "INSERT INTO sessoes_cli (thread, provedor, sessao) VALUES (?1, ?2, ?3)
             ON CONFLICT (thread, provedor) DO UPDATE SET sessao = excluded.sessao",
            params![thread.0, provedor.0, sessao.0],
        )?;
        for (evento, linha) in eventos.iter().zip(&linhas) {
            let seq = i64::try_from(evento.seq.0).map_err(io::Error::other)?;
            tx.execute(
                "INSERT INTO eventos (seq, thread, evento) VALUES (?1, ?2, ?3)",
                params![seq, evento.thread.0, linha.trim_end_matches('\n')],
            )?;
        }
        if let Err(causa) = tx.commit() {
            self.indeterminado = Some(ultimo);
            return Err(ErroDiario::Indeterminado {
                seq: ultimo,
                causa: Some(causa),
            });
        }
        for evento in &eventos {
            self.aplicar(evento);
        }
        Ok(eventos)
    }

    /// Guarda **Modelo** e **Esforço** do **Turno** que vai começar na Thread,
    /// substituindo os do anterior. Só a retomada os lê.
    ///
    /// # Errors
    ///
    /// Falha se o banco não puder gravar as opções do turno.
    pub fn guardar_opcoes_turno(
        &mut self,
        thread: &ThreadId,
        opcoes: &OpcoesTurno,
    ) -> Result<(), ErroDiario> {
        self.recusar_se_indeterminado()?;
        self.banco.execute(
            "INSERT INTO opcoes_turno (thread, modelo, esforco) VALUES (?1, ?2, ?3)
             ON CONFLICT (thread) DO UPDATE
             SET modelo = excluded.modelo, esforco = excluded.esforco",
            params![thread.0, opcoes.modelo, opcoes.esforco.map(Esforco::nome)],
        )?;
        Ok(())
    }

    /// Opções do último Turno da Thread; padrão se nenhuma foi guardada.
    ///
    /// # Errors
    ///
    /// Falha ao consultar as opções no banco. Uma thread sem opções usa os valores padrão.
    pub fn opcoes_turno(&self, thread: &ThreadId) -> Result<OpcoesTurno, ErroDiario> {
        let linha: Option<(Option<String>, Option<String>)> = self
            .banco
            .query_row(
                "SELECT modelo, esforco FROM opcoes_turno WHERE thread = ?1",
                params![thread.0],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        let (modelo, esforco) = linha.unwrap_or_default();
        // Nível desconhecido (banco de versão mais nova) vira o padrão do Agente.
        let esforco = Esforco::TODOS
            .into_iter()
            .find(|e| Some(e.nome()) == esforco.as_deref());
        Ok(OpcoesTurno { modelo, esforco })
    }

    /// Id de sessão do CLI do Provedor guardado para a Thread, se houver.
    ///
    /// # Errors
    ///
    /// Falha ao consultar a sessão no banco. A ausência de sessão produz `Ok(None)`.
    pub fn sessao_cli(
        &self,
        thread: &ThreadId,
        provedor: &ProvedorId,
    ) -> Result<Option<SessaoCliId>, ErroDiario> {
        let sessao = self
            .banco
            .query_row(
                "SELECT sessao FROM sessoes_cli WHERE thread = ?1 AND provedor = ?2",
                params![thread.0, provedor.0],
                |r| r.get(0),
            )
            .optional()?;
        Ok(sessao.map(SessaoCliId))
    }

    fn validar_cancelamento(
        &self,
        thread: &ThreadId,
        aprovacao: &AprovacaoId,
    ) -> Result<(), ErroCancelamento> {
        let a = self
            .aprovacoes
            .get(aprovacao)
            .ok_or(ErroCancelamento::AprovacaoDesconhecida)?;
        if &a.thread != thread {
            return Err(ErroCancelamento::ThreadErrada);
        }
        match a.estado {
            EstadoAprovacao::Pendente => Ok(()),
            EstadoAprovacao::Decidida => Err(ErroCancelamento::JaDecidida),
            EstadoAprovacao::Cancelada => Err(ErroCancelamento::JaCancelada),
        }
    }

    /// Grava no SQLite e só então aplica: persistido antes de publicado.
    ///
    /// Qualquer falha do SQLite ao gravar é tratada como resultado
    /// indeterminado: o `INSERT` em autocommit inclui o commit e o `fsync`, e
    /// o SQLite pode ter posto o evento no WAL antes de o `fsync` falhar (ele
    /// reaparece depois de uma queda). Separar as falhas seguras (ex.: tabela
    /// ausente) pelo código de erro seria frágil. O evento não é aplicado em
    /// memória nem publicado, e o diário fica travado em
    /// [`ErroDiario::Indeterminado`] até ser reaberto, para não reaproveitar a
    /// sequência de um evento que pode existir.
    fn registrar(&mut self, thread: ThreadId, corpo: CorpoEvento) -> Result<Evento, ErroDiario> {
        self.recusar_se_indeterminado()?;
        let linha = codificar(&Evento {
            seq: Sequencia(self.ultima + 1),
            thread,
            corpo,
        })?;
        // O que entra no banco tem que sair pelo mesmo decodificador: o
        // `serde_json` grava aninhamento sem limite mas lê com limite de
        // recursão, e um evento ilegível impediria todas as aberturas.
        // Publica-se o evento como o replay o lê, não o original: a leitura
        // de números não é exata (`51.248178375505404` volta como
        // `51.24817837550541`), e ao vivo e replay têm que entregar o mesmo.
        let evento: Evento = decodificar(&linha)?;
        let seq = i64::try_from(evento.seq.0).map_err(io::Error::other)?;
        let gravacao = self
            .banco
            .prepare_cached("INSERT INTO eventos (seq, thread, evento) VALUES (?1, ?2, ?3)")
            .and_then(|mut insert| {
                insert.execute(params![seq, evento.thread.0, linha.trim_end_matches('\n')])
            });
        #[cfg(test)]
        let gravacao = gravacao.and_then(|n| {
            if std::mem::take(&mut self.falhar_apos_gravar) {
                Err(fsync_falhou())
            } else {
                Ok(n)
            }
        });
        if let Err(causa) = gravacao {
            self.indeterminado = Some(evento.seq);
            return Err(ErroDiario::Indeterminado {
                seq: evento.seq,
                causa: Some(causa),
            });
        }
        self.aplicar(&evento);
        Ok(evento)
    }

    /// Nenhuma gravação (evento ou sessão do CLI) depois de uma
    /// indeterminada, até reabrir.
    fn recusar_se_indeterminado(&self) -> Result<(), ErroDiario> {
        match self.indeterminado {
            Some(seq) => Err(ErroDiario::Indeterminado { seq, causa: None }),
            None => Ok(()),
        }
    }

    /// Aplica um evento já gravado ao estado em memória.
    fn aplicar(&mut self, evento: &Evento) {
        match &evento.corpo {
            CorpoEvento::AprovacaoPendente { aprovacao, .. } => {
                self.aprovacoes.insert(
                    aprovacao.clone(),
                    Aprovacao {
                        thread: evento.thread.clone(),
                        estado: EstadoAprovacao::Pendente,
                    },
                );
            }
            CorpoEvento::AprovacaoDecidida { aprovacao, .. } => {
                self.mudar_estado(aprovacao, EstadoAprovacao::Decidida);
            }
            CorpoEvento::AprovacaoCancelada { aprovacao } => {
                self.mudar_estado(aprovacao, EstadoAprovacao::Cancelada);
            }
            _ => {}
        }
        self.ultima = evento.seq.0;
    }

    /// Só uma aprovação pendente muda de estado: decidida ou cancelada é final.
    fn mudar_estado(&mut self, aprovacao: &AprovacaoId, novo: EstadoAprovacao) {
        if let Some(a) = self.aprovacoes.get_mut(aprovacao)
            && a.estado == EstadoAprovacao::Pendente
        {
            a.estado = novo;
        }
    }
}

/// flock exclusivo em `<banco>.abertura`, esperando quem estiver abrindo o
/// mesmo banco. O flock vale por descrição de arquivo aberto, então também
/// serializa threads do mesmo processo; fechar este descritor não afeta os
/// locks POSIX do banco, que é outro inode. O arquivo não é removido
/// (apagá-lo reabriria a corrida).
fn travar_abertura(caminho: &Path) -> io::Result<crate::Trava> {
    let mut nome = caminho.as_os_str().to_owned();
    nome.push(".abertura");
    let arquivo = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .open(Path::new(&nome))?;
    arquivo.lock()?;
    Ok(crate::Trava(arquivo))
}

/// Abre o `diario.jsonl` antigo (criando-o vazio, com 0600, se faltar) e
/// toma o flock exclusivo sem esperar, que o daemon antigo também toma antes
/// de ler ou gravar: preso por outro processo é [`ErroDiario::EmUso`]. O
/// arquivo precisa existir para o lock valer contra um daemon antigo que o
/// criaria. Nunca é gravado nem truncado aqui.
fn travar_legado(caminho: &Path) -> Result<crate::Trava, ErroDiario> {
    // Abre só para leitura quando o arquivo existe: um legado 0400 precisa
    // travar mesmo assim. A criação com escrita vale só para o arquivo ausente
    // (que o `.abertura` serializa).
    let arquivo = match OpenOptions::new().read(true).open(caminho) {
        Ok(arquivo) => arquivo,
        // Não siga um link quebrado nem abra para escrita um arquivo que
        // apareceu depois da primeira tentativa de leitura.
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => OpenOptions::new()
            .read(true)
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(caminho)?,
        Err(e) => return Err(e.into()),
    };
    arquivo.try_lock().map_err(|e| match e {
        TryLockError::WouldBlock => ErroDiario::EmUso,
        TryLockError::Error(e) => ErroDiario::Io(e),
    })?;
    Ok(crate::Trava(arquivo))
}

/// `true` se o banco é novo (`user_version` 0) e precisa do esquema;
/// [`ErroDiario::EsquemaDesconhecido`] se veio de outra versão.
fn conferir_esquema(versao: i64) -> Result<bool, ErroDiario> {
    match versao {
        0 => Ok(true),
        ESQUEMA => Ok(false),
        outra => Err(ErroDiario::EsquemaDesconhecido { versao: outra }),
    }
}

/// Eventos com `depois < seq <= ate` (replay), em ordem de sequência.
fn ler_eventos(banco: &Connection, depois: i64, ate: i64) -> Result<Vec<Evento>, ErroDiario> {
    let mut consulta = banco.prepare_cached(
        "SELECT seq, evento FROM eventos WHERE seq > ?1 AND seq <= ?2 ORDER BY seq",
    )?;
    ler_consulta(consulta.query([depois, ate])?)
}

/// Todas as linhas, em ordem de sequência (carga). Sem limite inferior: um
/// predicado como `seq > i64::MIN` deixaria uma linha de fora sem falhar.
fn ler_todos(banco: &Connection) -> Result<Vec<Evento>, ErroDiario> {
    let mut consulta = banco.prepare_cached("SELECT seq, evento FROM eventos ORDER BY seq")?;
    ler_consulta(consulta.query([])?)
}

/// Conteúdo inválido de uma linha (sequência fora do intervalo, UTF-8, JSON,
/// envelope, sequência do evento diferente da linha) é
/// [`ErroDiario::Corrompido`] com a `seq` da linha (0 se não couber).
fn ler_consulta(mut linhas: rusqlite::Rows<'_>) -> Result<Vec<Evento>, ErroDiario> {
    let mut eventos = Vec::new();
    while let Some(linha) = linhas.next()? {
        eventos.push(ler_linha(linha.get(0)?, linha.get_ref(1)?)?);
    }
    Ok(eventos)
}

fn ler_linha(seq: i64, valor: ValueRef<'_>) -> Result<Evento, ErroDiario> {
    let linha = u64::try_from(seq).unwrap_or(0);
    let corrompido = |motivo: String| ErroDiario::Corrompido { linha, motivo };
    if seq < 1 {
        return Err(corrompido(format!("sequência {seq} fora do intervalo")));
    }
    let ValueRef::Text(bytes) = valor else {
        return Err(corrompido(format!(
            "evento gravado como {}",
            valor.data_type()
        )));
    };
    let texto = std::str::from_utf8(bytes).map_err(|e| corrompido(e.to_string()))?;
    let evento: Evento = decodificar(texto).map_err(|e| corrompido(e.to_string()))?;
    if evento.seq.0 != linha {
        return Err(corrompido(format!("evento diz sequência {}", evento.seq.0)));
    }
    Ok(evento)
}

/// Copia os eventos do diário JSON Lines antigo para `eventos`, na
/// transação de quem chama. Uma última linha sem `\n` (queda no meio da
/// escrita, nunca confirmada) é ignorada; uma linha completa vazia, inválida
/// ou fora de sequência é [`ErroDiario::LegadoCorrompido`]. `arquivo` vem
/// de [`travar_legado`], recém-aberto e travado.
fn importar_legado(tx: &rusqlite::Transaction<'_>, arquivo: &mut File) -> Result<(), ErroDiario> {
    let mut bytes = Vec::new();
    arquivo.read_to_end(&mut bytes)?;
    let completas = bytes.iter().rposition(|&b| b == b'\n').map_or(0, |i| i + 1);
    let mut insert = tx.prepare("INSERT INTO eventos (seq, thread, evento) VALUES (?1, ?2, ?3)")?;
    let mut ultima = 0;
    for (i, trecho) in bytes[..completas]
        .split_inclusive(|&b| b == b'\n')
        .enumerate()
    {
        let corrompido = |motivo: String| ErroDiario::LegadoCorrompido {
            linha: i + 1,
            motivo,
        };
        let linha = trecho.strip_suffix(b"\n").unwrap_or(trecho);
        if linha.is_empty() {
            return Err(corrompido("linha vazia".into()));
        }
        let texto = std::str::from_utf8(linha).map_err(|e| corrompido(e.to_string()))?;
        let evento: Evento = decodificar(texto).map_err(|e| corrompido(e.to_string()))?;
        if evento.seq.0 != ultima + 1 {
            return Err(corrompido(format!(
                "sequência {} depois de {ultima}",
                evento.seq.0
            )));
        }
        ultima = evento.seq.0;
        let seq = i64::try_from(evento.seq.0).map_err(|e| corrompido(e.to_string()))?;
        // Regravado na forma canônica, que o decodificador já leu de volta.
        let envelope = codificar(&evento)?;
        insert.execute(params![
            seq,
            evento.thread.0,
            envelope.trim_end_matches('\n')
        ])?;
    }
    Ok(())
}

#[cfg(test)]
thread_local! {
    /// Costura de teste: roda em [`Diario::abrir`] logo depois de criar o
    /// arquivo, com o descritor da criação ainda aberto.
    static APOS_CRIAR: std::cell::Cell<Option<Box<dyn FnOnce()>>> =
        const { std::cell::Cell::new(None) };
}

/// Erro que o SQLite devolve quando o `fsync` do WAL falha.
#[cfg(test)]
fn fsync_falhou() -> rusqlite::Error {
    rusqlite::Error::SqliteFailure(
        rusqlite::ffi::Error::new(rusqlite::ffi::SQLITE_IOERR_FSYNC),
        Some("fsync simulado".into()),
    )
}

#[cfg(test)]
mod testes {
    use super::*;

    /// Diretório temporário do teste, apagado ao sair.
    struct DirTemp(std::path::PathBuf);

    impl DirTemp {
        fn novo(nome: &str) -> Self {
            let nanos = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.subsec_nanos());
            let dir = std::env::temp_dir()
                .join(format!("agi-unid-{nome}-{}-{nanos}", std::process::id()));
            std::fs::create_dir(&dir).expect("diretório temporário novo");
            Self(dir)
        }

        fn arquivo(&self) -> std::path::PathBuf {
            self.0.join("diario.sqlite3")
        }
    }

    impl Drop for DirTemp {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn legado_libera_trava_mesmo_com_descritor_herdado() -> Result<(), ErroDiario> {
        let dir = DirTemp::novo("herdado");
        let caminho = dir.0.join("diario.jsonl");
        let guarda = travar_legado(&caminho)?;
        // try_clone compartilha a descrição de arquivo como um fork antes do exec.
        let _herdado = guarda.0.try_clone()?;
        assert!(matches!(travar_legado(&caminho), Err(ErroDiario::EmUso)));
        drop(guarda);
        let _reaberto = travar_legado(&caminho)?;
        Ok(())
    }

    /// Falha de sincronização depois de o evento ir para o disco: o
    /// resultado é indeterminado. O diário não aceita mais gravações (nem
    /// reaproveita a sequência) até ser reaberto, e a reabertura reconcilia
    /// pelo que o banco tem.
    #[test]
    fn gravacao_indeterminada_trava_o_diario_ate_reabrir() -> Result<(), ErroDiario> {
        let dir = DirTemp::novo("indeterminada");
        {
            let mut d = Diario::abrir(&dir.arquivo())?;
            d.anexar(t1(), CorpoEvento::TurnoIniciado)?;
            d.falhar_apos_gravar = true;

            let r = d.anexar(
                t1(),
                CorpoEvento::TextoParcial {
                    texto: "talvez".into(),
                },
            );

            assert!(
                matches!(
                    r,
                    Err(ErroDiario::Indeterminado {
                        seq: Sequencia(2),
                        ..
                    })
                ),
                "{r:?}"
            );
            let depois = d.anexar(t1(), CorpoEvento::TurnoConcluido);
            assert!(
                matches!(
                    depois,
                    Err(ErroDiario::Indeterminado {
                        seq: Sequencia(2),
                        ..
                    })
                ),
                "{depois:?}"
            );
        }

        let mut d = Diario::abrir(&dir.arquivo())?;

        // A repetição é identificável pela sequência: nada foi aceito depois
        // da gravação indeterminada, então a seq 2, se existe, é ela.
        assert_eq!(d.ultima(), Sequencia(2));
        assert_eq!(
            d.desde(Sequencia(1))?
                .into_iter()
                .map(|e| e.corpo)
                .collect::<Vec<_>>(),
            vec![CorpoEvento::TextoParcial {
                texto: "talvez".into()
            }]
        );
        assert_eq!(d.anexar(t1(), CorpoEvento::TurnoConcluido)?, Sequencia(3));
        Ok(())
    }

    fn t1() -> ThreadId {
        ThreadId("t1".into())
    }

    /// Com o diário travado por uma gravação indeterminada, nada mais é
    /// gravado até reabrir, nem o id de sessão do CLI.
    #[test]
    fn diario_indeterminado_nao_guarda_sessao_cli() -> Result<(), ErroDiario> {
        let dir = DirTemp::novo("sessao");
        let claude = ProvedorId("claude".into());
        {
            let mut d = Diario::abrir(&dir.arquivo())?;
            d.falhar_apos_gravar = true;
            assert!(d.anexar(t1(), CorpoEvento::TurnoIniciado).is_err());

            let r = d.guardar_sessao_cli(&t1(), &claude, &SessaoCliId("s1".into()));

            assert!(
                matches!(
                    r,
                    Err(ErroDiario::Indeterminado {
                        seq: Sequencia(1),
                        causa: None
                    })
                ),
                "{r:?}"
            );
        }
        assert_eq!(
            Diario::abrir(&dir.arquivo())?.sessao_cli(&t1(), &claude)?,
            None
        );
        Ok(())
    }

    /// A Thread importada sobrevive à reabertura com a sessão do CLI e os eventos; uma
    /// segunda importação na mesma Thread é recusada sem gravar nada.
    #[test]
    fn importar_thread_grava_sessao_e_eventos_e_recusa_repetida() -> Result<(), ErroDiario> {
        let dir = DirTemp::novo("importar");
        let claude = ProvedorId("claude".into());
        let corpos = || {
            vec![
                CorpoEvento::TurnoNoProjeto {
                    esforco: None,
                    inicio_unix_s: Some(7),
                    modelo: None,
                    destino: agi_protocolo::Destino::default(),
                    pedido: "olá".into(),
                },
                CorpoEvento::TurnoConcluido,
            ]
        };
        {
            let mut d = Diario::abrir(&dir.arquivo())?;
            let eventos = d.importar_thread(&t1(), &claude, &SessaoCliId("s1".into()), corpos())?;
            assert_eq!(
                eventos.iter().map(|e| e.seq).collect::<Vec<_>>(),
                [Sequencia(1), Sequencia(2)]
            );
            let r = d.importar_thread(&t1(), &claude, &SessaoCliId("s2".into()), corpos());
            assert!(r.is_err(), "{r:?}");
            assert_eq!(d.ultima(), Sequencia(2));
        }
        let d = Diario::abrir(&dir.arquivo())?;
        assert_eq!(d.ultima(), Sequencia(2));
        assert_eq!(
            d.sessao_cli(&t1(), &claude)?,
            Some(SessaoCliId("s1".into()))
        );
        Ok(())
    }

    const VAR_FILHO_TENTA: &str = "AGI_TESTE_UNID_FILHO_TENTA";

    /// Processo filho: só tenta abrir o diário e diz se conseguiu.
    #[test]
    #[ignore = "processo filho do teste de criação concorrente"]
    fn filho_tenta_abrir_o_diario() -> Result<(), ErroDiario> {
        use std::io::Write;

        let Some(caminho) = std::env::var_os(VAR_FILHO_TENTA) else {
            return Ok(());
        };
        let resposta = match Diario::abrir(Path::new(&caminho)) {
            Ok(_) => "AGI_FILHO_ABRIU".to_owned(),
            Err(ErroDiario::EmUso) => "AGI_FILHO_EM_USO".to_owned(),
            Err(e) => format!("AGI_FILHO_ERRO {e}"),
        };
        writeln!(std::io::stdout(), "{resposta}")?;
        Ok(())
    }

    /// Resultado de outro processo tentar abrir o diário em `arquivo`.
    fn outro_processo_tenta_abrir(arquivo: &Path) -> io::Result<String> {
        let saida = std::process::Command::new(std::env::current_exe()?)
            .args([
                "--ignored",
                "--exact",
                "diario::testes::filho_tenta_abrir_o_diario",
                "--nocapture",
                "--quiet",
            ])
            .env(VAR_FILHO_TENTA, arquivo)
            .stderr(std::process::Stdio::null())
            .output()?;
        Ok(String::from_utf8_lossy(&saida.stdout)
            .lines()
            .find(|l| l.starts_with("AGI_FILHO_"))
            .unwrap_or("sem resposta do filho")
            .to_owned())
    }

    /// Criação concorrente no mesmo processo: A cria o arquivo e é suspensa
    /// com o descritor da criação aberto; B abre e toma o lock do SQLite.
    /// Fechar o descritor de A solta os locks POSIX do processo no inode, e
    /// outra instância abriria o mesmo histórico. B tem que esperar A.
    #[test]
    fn criacao_concorrente_no_mesmo_processo_nao_solta_o_lock() -> Result<(), ErroDiario> {
        let dir = DirTemp::novo("criacao");
        let arquivo = dir.arquivo();
        let segunda = std::sync::Arc::new(std::sync::Mutex::new(None));
        let (abriu, aberta) = std::sync::mpsc::channel();
        let (caminho, guardar) = (arquivo.clone(), std::sync::Arc::clone(&segunda));
        APOS_CRIAR.set(Some(Box::new(move || {
            let b = std::thread::spawn(move || {
                let r = Diario::abrir(&caminho);
                let _ = abriu.send(());
                r
            });
            // Sem a serialização, B termina aqui dentro; com ela, B espera A.
            let _ = aberta.recv_timeout(std::time::Duration::from_millis(500));
            *guardar.lock().expect("mutex") = Some(b);
        })));

        let primeira = Diario::abrir(&arquivo);

        let fora = outro_processo_tenta_abrir(&arquivo)?;
        let b = segunda.lock().expect("mutex").take().expect("B rodou");
        let segunda = b.join().expect("thread B");
        assert_eq!(
            fora, "AGI_FILHO_EM_USO",
            "outra instância abriu o histórico"
        );
        assert!(
            primeira.is_ok() != segunda.is_ok(),
            "só uma abertura vale: {primeira:?} {segunda:?}"
        );
        Ok(())
    }

    /// Um `INSERT` que falha (aqui, tabela removida por fora) não pode
    /// avançar a sequência nem registrar a aprovação em memória, e trava o
    /// diário: mesmo com a tabela de volta, nada é gravado até reabrir.
    #[test]
    fn gravacao_que_falha_nao_muda_o_estado_em_memoria() -> Result<(), ErroDiario> {
        let mut d = Diario::em_memoria()?;
        d.anexar(t1(), CorpoEvento::TurnoIniciado)?;
        d.banco
            .execute_batch("ALTER TABLE eventos RENAME TO fora")?;

        let r = d.anexar(
            t1(),
            CorpoEvento::AprovacaoPendente {
                aprovacao: AprovacaoId("a1".into()),
                ferramenta: "Write".into(),
                entrada: serde_json::Value::Null,
            },
        );

        assert!(
            matches!(
                r,
                Err(ErroDiario::Indeterminado {
                    seq: Sequencia(2),
                    ..
                })
            ),
            "{r:?}"
        );
        assert_eq!(d.ultima(), Sequencia(1));
        assert!(matches!(
            d.decidir(
                ComandoId("c1".into()),
                &AprovacaoId("a1".into()),
                Decisao::Aprovar
            ),
            Err(ErroDiario::Decisao(ErroDecisao::AprovacaoDesconhecida))
        ));
        d.banco
            .execute_batch("ALTER TABLE fora RENAME TO eventos")?;
        assert!(matches!(
            d.anexar(t1(), CorpoEvento::TurnoConcluido),
            Err(ErroDiario::Indeterminado {
                seq: Sequencia(2),
                ..
            })
        ));
        assert_eq!(d.desde(Sequencia(0))?.len(), 1);
        Ok(())
    }

    #[test]
    fn banco_anterior_sem_opcoes_de_turno_ganha_a_tabela_ao_abrir() -> Result<(), ErroDiario> {
        let dir = DirTemp::novo("opcoes");
        {
            let mut d = Diario::abrir(&dir.arquivo())?;
            d.anexar(t1(), CorpoEvento::TurnoIniciado)?;
            d.banco.execute_batch("DROP TABLE opcoes_turno")?;
        }
        let opcoes = OpcoesTurno {
            modelo: Some("opus".into()),
            esforco: Some(Esforco::Low),
        };
        {
            let mut d = Diario::abrir(&dir.arquivo())?;
            assert_eq!(d.desde(Sequencia(0))?.len(), 1);
            assert_eq!(d.opcoes_turno(&t1())?, OpcoesTurno::default());
            d.guardar_opcoes_turno(&t1(), &opcoes)?;
        }
        assert_eq!(Diario::abrir(&dir.arquivo())?.opcoes_turno(&t1())?, opcoes);
        Ok(())
    }

    #[test]
    fn exemplos_de_registro_harness_validam_conforme_schema()
    -> Result<(), Box<dyn std::error::Error>> {
        let valido: EdicaoHarness = serde_json::from_str(include_str!(
            "../../../docs/exemplos/registro-harness-valido.json"
        ))?;
        valido.validar()?;
        let invalido: EdicaoHarness = serde_json::from_str(include_str!(
            "../../../docs/exemplos/registro-harness-invalido.json"
        ))?;
        assert!(invalido.validar().is_err());
        Ok(())
    }

    #[test]
    fn registro_harness_e_append_only_e_sobrevive_a_reabertura()
    -> Result<(), Box<dyn std::error::Error>> {
        let dir = DirTemp::novo("harness");
        let caminho = dir.arquivo();
        let registro: EdicaoHarness = serde_json::from_str(include_str!(
            "../../../docs/exemplos/registro-harness-valido.json"
        ))?;
        {
            let mut diario = Diario::abrir(&caminho)?;
            assert_eq!(diario.registrar_edicao_harness(&registro)?, 1);
            assert_eq!(diario.registrar_edicao_harness(&registro)?, 2);
        }
        let diario = Diario::abrir(&caminho)?;
        let (historico, mais) = diario.edicoes_harness(Some("contexto-sem-criterios"), None, 0)?;
        assert_eq!(seqs(&historico), [1, 2]);
        assert!(historico.iter().all(|r| r.registro == registro));
        assert!(!mais);
        Ok(())
    }

    #[test]
    fn registro_harness_filtra_por_split_e_recusa_filtro_invalido()
    -> Result<(), Box<dyn std::error::Error>> {
        let mut diario = Diario::em_memoria()?;
        let evolve: EdicaoHarness = serde_json::from_str(include_str!(
            "../../../docs/exemplos/registro-harness-valido.json"
        ))?;
        let mut held_out = evolve.clone();
        held_out.split = "held-out".into();

        assert_eq!(diario.registrar_edicao_harness(&evolve)?, 1);
        assert_eq!(diario.registrar_edicao_harness(&held_out)?, 2);
        assert_eq!(
            seqs(&diario.edicoes_harness(None, Some("evolve"), 0)?.0),
            [1]
        );
        assert_eq!(
            seqs(&diario.edicoes_harness(None, Some("held-out"), 0)?.0),
            [2]
        );
        assert_eq!(
            seqs(&diario.edicoes_harness(None, None, 0)?.0),
            [1],
            "held-out só com pedido explícito"
        );
        assert!(diario.edicoes_harness(None, Some("ambos"), 0).is_err());
        assert!(diario.edicoes_harness(Some("   "), None, 0).is_err());
        Ok(())
    }

    fn seqs(registros: &[RegistroEdicaoHarness]) -> Vec<u64> {
        registros.iter().map(|r| r.seq).collect()
    }

    #[test]
    fn listagem_de_harness_e_paginada_por_quantidade_e_tamanho()
    -> Result<(), Box<dyn std::error::Error>> {
        let mut registro: EdicaoHarness = serde_json::from_str(include_str!(
            "../../../docs/exemplos/registro-harness-valido.json"
        ))?;
        let mut diario = Diario::em_memoria()?;
        for _ in 0..MAX_PAGINA_HARNESS {
            diario.registrar_edicao_harness(&registro)?;
        }
        let (pagina, mais) = diario.edicoes_harness(None, None, 0)?;
        assert_eq!(pagina.len(), MAX_PAGINA_HARNESS);
        assert!(!mais, "página cheia sem próximo registro");

        diario.registrar_edicao_harness(&registro)?;
        let (pagina, mais) = diario.edicoes_harness(None, None, 0)?;
        assert_eq!(seqs(&pagina), (1..=50).collect::<Vec<_>>());
        assert!(mais);
        let (resto, mais) = diario.edicoes_harness(None, None, 50)?;
        assert_eq!(seqs(&resto), [51]);
        assert!(!mais);

        // Três de ~40% do limite: cabem dois; o terceiro estouraria.
        registro.problema_id = "medio".into();
        registro.descricao = "x".repeat(MAX_BYTES_PAGINA_HARNESS * 2 / 5);
        for _ in 0..3 {
            diario.registrar_edicao_harness(&registro)?;
        }
        let (pagina, mais) = diario.edicoes_harness(Some("medio"), None, 0)?;
        assert_eq!(seqs(&pagina), [52, 53]);
        assert!(mais);
        let (pagina, mais) = diario.edicoes_harness(Some("medio"), None, 53)?;
        assert_eq!(seqs(&pagina), [54]);
        assert!(!mais);

        // Maior que o limite: um por página, sem travar a leitura.
        registro.problema_id = "grande".into();
        registro.descricao = "x".repeat(MAX_BYTES_PAGINA_HARNESS);
        diario.registrar_edicao_harness(&registro)?;
        diario.registrar_edicao_harness(&registro)?;
        let (pagina, mais) = diario.edicoes_harness(Some("grande"), None, 0)?;
        assert_eq!(seqs(&pagina), [55]);
        assert!(mais);
        let (pagina, mais) = diario.edicoes_harness(Some("grande"), None, 55)?;
        assert_eq!(seqs(&pagina), [56]);
        assert!(!mais);
        assert_eq!(
            diario.edicoes_harness(None, None, u64::MAX)?,
            (vec![], false)
        );
        Ok(())
    }

    #[test]
    fn diario_indeterminado_nao_registra_edicao_de_harness()
    -> Result<(), Box<dyn std::error::Error>> {
        let registro: EdicaoHarness = serde_json::from_str(include_str!(
            "../../../docs/exemplos/registro-harness-valido.json"
        ))?;
        let mut d = Diario::em_memoria()?;
        d.falhar_apos_gravar = true;
        assert!(d.anexar(t1(), CorpoEvento::TurnoIniciado).is_err());
        let r = d.registrar_edicao_harness(&registro);
        assert!(
            matches!(
                r,
                Err(ErroEdicaoHarness::Diario(ErroDiario::Indeterminado { .. }))
            ),
            "{r:?}"
        );
        assert_eq!(d.edicoes_harness(None, None, 0)?, (vec![], false));
        Ok(())
    }
}
