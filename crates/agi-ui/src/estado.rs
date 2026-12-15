//! Estado puro da interface (M1.5, M1.6 e estrutura M2.1).
//!
//! Mantém o modelo de **Projetos**, **Threads**, **Turnos**, **Aprovações
//! pendentes** e deduplicação por [`Sequencia`] sem depender do `egui`, o que
//! facilita testes determinísticos de estado e reconexão.

use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::preferencias::{Escolha, Escopo, Padroes, Preferencias};
use agi_protocolo::{
    AprovacaoId, Comando, ComandoId, CorpoEvento, Decisao, Evento, Sequencia, ThreadId,
};

const LIMITE_AVISOS: usize = 20;

/// Identificador de um **Projeto** na barra lateral (M2.1).
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ProjetoId(pub String);

impl ProjetoId {
    /// Identificador padrão usado enquanto o protocolo ainda não anuncia projetos.
    #[must_use]
    pub fn padrao() -> Self {
        Self("local".into())
    }
}

/// Resumo de um **Projeto** exibido para agrupar **Threads** na barra lateral.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjetoResumo {
    pub id: ProjetoId,
    pub nome: String,
    pub caminho: Option<PathBuf>,
}

/// Situação consolidada de uma **Thread** para exibição e filtro.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SituacaoThread {
    AguardandoAprovacao,
    EmAndamento,
    Falhou,
    Interrompida,
    Concluida,
    Ociosa,
}

impl SituacaoThread {
    /// Rótulo curto exibido nos cartões da barra lateral e cabeçalho.
    #[must_use]
    pub const fn rotulo(self) -> &'static str {
        match self {
            Self::AguardandoAprovacao => "Aprovação pendente",
            Self::EmAndamento => "Em andamento",
            Self::Falhou => "Falhou",
            Self::Interrompida => "Interrompida",
            Self::Concluida => "Concluída",
            Self::Ociosa => "Ociosa",
        }
    }
}

/// Filtro de estado na barra lateral esquerda (M2.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FiltroEstado {
    #[default]
    Todas,
    AguardandoAprovacao,
    EmAndamento,
    Falhou,
}

impl FiltroEstado {
    /// Lista ordenada de filtros exibidos na barra lateral.
    pub const TODAS: [Self; 4] = [
        Self::Todas,
        Self::AguardandoAprovacao,
        Self::EmAndamento,
        Self::Falhou,
    ];

    /// Rótulo exibido no botão de filtro.
    #[must_use]
    pub const fn rotulo(self) -> &'static str {
        match self {
            Self::Todas => "Todas",
            Self::AguardandoAprovacao => "Aprovação",
            Self::EmAndamento => "Ativas",
            Self::Falhou => "Falhas",
        }
    }

    /// Indica se uma Thread com determinada situação passa por este filtro.
    #[must_use]
    pub const fn aceita(self, situacao: SituacaoThread) -> bool {
        match self {
            Self::Todas => true,
            Self::AguardandoAprovacao => matches!(situacao, SituacaoThread::AguardandoAprovacao),
            Self::EmAndamento => matches!(situacao, SituacaoThread::EmAndamento),
            Self::Falhou => matches!(situacao, SituacaoThread::Falhou),
        }
    }
}

/// Estado local de uma **Aprovação pendente**.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EstadoAprovacao {
    Pendente {
        decisao_enviada: Option<(ComandoId, Decisao)>,
    },
    Decidida {
        comando: ComandoId,
        decisao: Decisao,
    },
    Cancelada,
}

/// Pedido de aprovação exibido dentro de um **Turno**.
#[derive(Debug, Clone, PartialEq)]
pub struct AprovacaoUi {
    pub id: AprovacaoId,
    pub ferramenta: String,
    pub entrada: serde_json::Value,
    pub estado: EstadoAprovacao,
}

impl AprovacaoUi {
    /// Formata os parâmetros da ferramenta para leitura humana no cartão.
    #[must_use]
    pub fn entrada_formatada(&self) -> String {
        serde_json::to_string_pretty(&self.entrada).unwrap_or_else(|_| self.entrada.to_string())
    }

    /// Indica se a aprovação ainda aguarda decisão do usuário.
    #[must_use]
    pub const fn esta_pendente(&self) -> bool {
        matches!(self.estado, EstadoAprovacao::Pendente { .. })
    }
}

/// Estado do ciclo de vida de um **Turno**.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EstadoTurno {
    EmAndamento { interrupcao_solicitada: bool },
    Concluido,
    Interrompido,
    Falhou { motivo: String },
}

/// Um **Turno** visível na linha do tempo da **Thread**.
#[derive(Debug, Clone, PartialEq)]
pub struct TurnoUi {
    destino: Option<agi_protocolo::Destino>,
    esforco: Option<agi_protocolo::Esforco>,
    pub(crate) inicio_unix_s: Option<u64>,
    pub(crate) duracao_s: Option<u64>,
    pub(crate) renovacao: Option<(u64, String)>,
    pub modelo: Option<String>,
    pub uso: Option<(u64, u64)>,
    pub janela: Option<u64>,
    pub cache: Option<u64>,
    pub diff: String,
    pub agente: Option<agi_protocolo::Agente>,
    pub numero: u64,
    pub pedido: Option<String>,
    pub(crate) anexos: Vec<agi_protocolo::Anexo>,
    pub resposta: String,
    pub aprovacoes: Vec<AprovacaoUi>,
    pub estado: EstadoTurno,
}

// O CLI omite a data quando a renovação é hoje ou amanhã.
// O relógio do início do turno evita deslocar o prazo no replay.
fn renovacao(motivo: &str, inicio: u64) -> Option<(u64, String)> {
    let (_, detalhe) = motivo.split_once("resets ")?;
    let (horario, zona) = detalhe.trim().strip_suffix(')')?.split_once(" (")?;
    let (hora, ajuste) = horario
        .strip_suffix("am")
        .map(|h| (h, 0))
        .or_else(|| horario.strip_suffix("pm").map(|h| (h, 12)))?;
    let (h, m) = hora.split_once(':').unwrap_or((hora, "0"));
    let h = h.parse::<i8>().ok()?;
    let m = m.parse::<i8>().ok()?;
    if !(1..=12).contains(&h) || !(0..60).contains(&m) {
        return None;
    }
    let h = h % 12 + ajuste;
    let agora = jiff::Timestamp::from_second(inicio.try_into().ok()?)
        .ok()?
        .in_tz(zona)
        .ok()?;
    let amanha = (h, m) <= (agora.hour(), agora.minute());
    let data = if amanha {
        agora.date().tomorrow().ok()?
    } else {
        agora.date()
    };
    let instante = data
        .at(h, m, 0, 0)
        .in_tz(zona)
        .ok()?
        .timestamp()
        .as_second();
    let dia = if amanha { " amanhã" } else { "" };
    Some((
        instante.try_into().ok()?,
        format!("Renova{dia} às {h}:{m:02}"),
    ))
}

impl TurnoUi {
    pub(crate) fn limite(&self) -> Option<&str> {
        let EstadoTurno::Falhou { motivo } = &self.estado else {
            return None;
        };
        if self.renovacao.is_some() {
            return Some(motivo);
        }
        (self.agente == Some(agi_protocolo::Agente::Claude)
            && [
                "You've hit your weekly limit",
                "You've hit your session limit",
                "You've hit your limit",
                "Claude AI usage limit reached",
            ]
            .iter()
            .any(|prefixo| motivo.starts_with(prefixo)))
        .then_some(motivo)
    }
}

/// Pedido local ainda editável, com as opções escolhidas no envio.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct PedidoNaFila {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub anexos: Vec<agi_protocolo::Anexo>,
    #[serde(default)]
    pub destino: Option<agi_protocolo::Destino>,
    /// Identidade na tela: a posição muda quando a Fila anda, o id não.
    #[serde(skip, default = "proximo_id_de_fila")]
    pub(crate) id: u64,
    pub texto: String,
    pub modelo: Option<String>,
    pub esforco: Option<agi_protocolo::Esforco>,
}

fn proximo_id_de_fila() -> u64 {
    static PROXIMO: AtomicU64 = AtomicU64::new(0);
    PROXIMO.fetch_add(1, Ordering::Relaxed)
}

impl PedidoNaFila {
    pub(crate) fn novo(
        texto: String,
        modelo: Option<String>,
        esforco: Option<agi_protocolo::Esforco>,
    ) -> Self {
        Self {
            id: proximo_id_de_fila(),
            anexos: vec![],
            destino: None,
            texto,
            modelo,
            esforco,
        }
    }

    /// Conteúdo de um comando de envio; `None` para os demais comandos.
    pub(crate) fn do_comando(comando: &Comando) -> Option<Self> {
        match comando {
            Comando::EnviarMultimodal {
                texto,
                modelo,
                esforco,
                destino,
                anexos,
                ..
            } => Some(Self {
                destino: destino.clone(),
                anexos: anexos.clone(),
                ..Self::novo(texto.clone(), modelo.clone(), *esforco)
            }),
            Comando::EnviarPedido { texto, .. } => Some(Self::novo(texto.clone(), None, None)),
            Comando::EnviarNoProjeto {
                texto,
                modelo,
                esforco,
                destino,
                ..
            } => Some(Self {
                destino: Some(destino.clone()),
                ..Self::novo(texto.clone(), modelo.clone(), *esforco)
            }),
            Comando::EnviarPedidoConfigurado {
                texto,
                modelo,
                esforco,
                ..
            } => Some(Self::novo(texto.clone(), modelo.clone(), *esforco)),
            _ => None,
        }
    }
}

/// Identificação de um comando de envio; `None` para os demais comandos.
pub(crate) const fn id_do_pedido(comando: &Comando) -> Option<(&ComandoId, &ThreadId)> {
    match comando {
        Comando::EnviarPedido {
            comando, thread, ..
        }
        | Comando::EnviarMultimodal {
            comando, thread, ..
        }
        | Comando::EnviarNoProjeto {
            comando, thread, ..
        }
        | Comando::EnviarPedidoConfigurado {
            comando, thread, ..
        } => Some((comando, thread)),
        _ => None,
    }
}

/// Estado completo de uma **Thread** aberta ou observada pelo daemon.
#[derive(Debug, Clone, PartialEq)]
pub struct EstadoThread {
    pub(crate) retomar_em: Option<u64>,
    pub permissao: agi_protocolo::Permissao,
    pub agente: Option<agi_protocolo::Agente>,
    pub id: ThreadId,
    pub projeto: ProjetoId,
    pub titulo: Option<String>,
    pub turnos: Vec<TurnoUi>,
    pub fila: VecDeque<PedidoNaFila>,
    pub fila_pausada: bool,
    pub(crate) envio: Option<Comando>,
    /// Envios recentes já atribuídos a um **Turno** (índice em `turnos`).
    /// `TurnoIniciado` não diz de qual pedido veio: uma recusa posterior
    /// revela que o Turno era de outro.
    envios_atribuidos: VecDeque<(Comando, usize)>,
    pub pedidos_aguardando_inicio: VecDeque<String>,
    pub rascunho: String,
    pub anexos: Vec<std::path::PathBuf>,
    pub ultima_atividade_seq: Sequencia,
    pub ultima_atividade_unix_s: u64,
    pub turno_iniciado_unix_s: Option<u64>,
    pub concluida_na_barra: bool,
    pub adiada_ate_unix_s: Option<u64>,
    pub arquivada: bool,
}

impl EstadoThread {
    /// Associa o envio em voo ao **Turno** que será criado em seguida.
    fn atribuir_envio(&mut self) -> Vec<agi_protocolo::Anexo> {
        const RECENTES: usize = 16;
        let mut enviados = Vec::new();
        self.retomar_em = None;
        if let Some(comando) = self.envio.take() {
            if let Comando::EnviarMultimodal { anexos, .. } = &comando {
                enviados.clone_from(anexos);
            }
            self.envios_atribuidos
                .push_back((comando, self.turnos.len()));
            if self.envios_atribuidos.len() > RECENTES {
                self.envios_atribuidos.pop_front();
            }
        }
        enviados
    }

    fn duracao_local(&self) -> Option<u64> {
        let inicio = self.turno_iniciado_unix_s?;
        self.turno_local()
            .then(|| agora_unix_s().saturating_sub(inicio))
    }

    pub(crate) fn turno_local(&self) -> bool {
        self.envios_atribuidos
            .back()
            .is_some_and(|(_, i)| i + 1 == self.turnos.len())
    }

    pub(crate) fn pode_retomar(&self) -> bool {
        self.turnos.last().is_some_and(|turno| {
            turno.limite().is_some()
                && self.agente == turno.agente
                && self.fila.is_empty()
                && self.envio.is_none()
                && turno.destino.is_some()
                && turno
                    .pedido
                    .as_deref()
                    .is_some_and(|texto| !texto.contains("[Anexo: "))
        })
    }

    fn pedido_limitado(&self) -> Option<PedidoNaFila> {
        if !self.pode_retomar() {
            return None;
        }
        let turno = self.turnos.last()?;
        let mut pedido =
            PedidoNaFila::novo(turno.pedido.clone()?, turno.modelo.clone(), turno.esforco);
        let mut destino = turno.destino.clone()?;
        destino.permissao = self.permissao;
        pedido.destino = Some(destino);
        Some(pedido)
    }

    fn nova(id: ThreadId, projeto: ProjetoId) -> Self {
        Self {
            id,
            projeto,
            titulo: None,
            permissao: agi_protocolo::Permissao::Padrao,
            agente: None,
            turnos: Vec::new(),
            fila: VecDeque::new(),
            fila_pausada: false,
            envio: None,
            retomar_em: None,
            envios_atribuidos: VecDeque::new(),
            pedidos_aguardando_inicio: VecDeque::new(),
            rascunho: String::new(),
            anexos: Vec::new(),
            ultima_atividade_seq: Sequencia(0),
            ultima_atividade_unix_s: agora_unix_s(),
            turno_iniciado_unix_s: None,
            concluida_na_barra: false,
            adiada_ate_unix_s: None,
            arquivada: false,
        }
    }

    /// Indica se a **Thread** está adiada no instante informado.
    #[must_use]
    pub const fn esta_adiada(&self, agora_s: u64) -> bool {
        match self.adiada_ate_unix_s {
            Some(ate) => ate > agora_s,
            None => false,
        }
    }

    /// Título exibido na barra lateral e no cabeçalho da **Thread**.
    #[must_use]
    pub fn titulo_exibido(&self) -> String {
        if let Some(titulo) = self.titulo.as_deref().map(str::trim)
            && !titulo.is_empty()
        {
            return titulo.to_owned();
        }
        let primeiro_texto = self
            .turnos
            .iter()
            .find_map(|t| t.pedido.as_deref())
            .or_else(|| self.pedidos_aguardando_inicio.front().map(String::as_str))
            .map(str::trim)
            .filter(|s| !s.is_empty());

        if let Some(texto) = primeiro_texto {
            return resumir_linha(texto, 44);
        }
        format!("Thread {}", self.id.0)
    }

    /// Todas as aprovações ainda pendentes nesta **Thread**, em ordem de chegada.
    #[must_use]
    pub fn aprovacoes_pendentes(&self) -> Vec<&AprovacaoUi> {
        self.turnos
            .iter()
            .flat_map(|t| t.aprovacoes.iter())
            .filter(|a| a.esta_pendente())
            .collect()
    }

    /// Primeira aprovação pendente que aguarda decisão imediata (atalhos M2.7).
    #[must_use]
    pub fn aprovacao_pendente_ativa(&self) -> Option<&AprovacaoUi> {
        self.turnos
            .iter()
            .flat_map(|t| t.aprovacoes.iter())
            .find(|a| a.esta_pendente())
    }

    /// Quantidade de aprovações pendentes nesta **Thread**.
    #[must_use]
    pub fn total_aprovacoes_pendentes(&self) -> usize {
        self.turnos
            .iter()
            .flat_map(|t| t.aprovacoes.iter())
            .filter(|a| a.esta_pendente())
            .count()
    }

    /// Indica se existe um **Turno** ativo no momento.
    #[must_use]
    pub fn turno_em_andamento(&self) -> bool {
        self.turnos
            .last()
            .is_some_and(|t| matches!(t.estado, EstadoTurno::EmAndamento { .. }))
    }

    /// Indica se o usuário já solicitou interrupção para o **Turno** ativo.
    #[must_use]
    pub fn interrupcao_solicitada(&self) -> bool {
        matches!(
            self.turnos.last().map(|t| &t.estado),
            Some(EstadoTurno::EmAndamento {
                interrupcao_solicitada: true
            })
        )
    }

    /// Situação consolidada da **Thread** para badges e filtros.
    #[must_use]
    pub fn situacao(&self) -> SituacaoThread {
        if self.total_aprovacoes_pendentes() > 0 {
            return SituacaoThread::AguardandoAprovacao;
        }
        match self.turnos.last().map(|t| &t.estado) {
            Some(EstadoTurno::EmAndamento { .. }) => SituacaoThread::EmAndamento,
            Some(EstadoTurno::Falhou { .. }) => SituacaoThread::Falhou,
            Some(EstadoTurno::Interrompido) => SituacaoThread::Interrompida,
            Some(EstadoTurno::Concluido) => SituacaoThread::Concluida,
            None => SituacaoThread::Ociosa,
        }
    }

    /// Confere se a **Thread** corresponde à consulta (já em minúsculas).
    #[must_use]
    pub fn corresponde_busca(&self, consulta_minuscula: &str, nome_projeto: &str) -> bool {
        if consulta_minuscula.is_empty() {
            return true;
        }
        if self.id.0.to_lowercase().contains(consulta_minuscula)
            || self
                .titulo_exibido()
                .to_lowercase()
                .contains(consulta_minuscula)
            || nome_projeto.to_lowercase().contains(consulta_minuscula)
        {
            return true;
        }
        if self
            .pedidos_aguardando_inicio
            .iter()
            .any(|p| p.to_lowercase().contains(consulta_minuscula))
        {
            return true;
        }
        self.turnos.iter().any(|t| {
            t.pedido
                .as_deref()
                .is_some_and(|p| p.to_lowercase().contains(consulta_minuscula))
                || t.resposta.to_lowercase().contains(consulta_minuscula)
                || t.aprovacoes
                    .iter()
                    .any(|a| a.ferramenta.to_lowercase().contains(consulta_minuscula))
        })
    }
}

/// Estado da ligação da UI com o `agi-daemon`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EstadoConexao {
    Conectando,
    Conectado,
    Reconectando { tentativa: u32, motivo: String },
    ErroConfiguracao(String),
}

/// Resultado da tentativa de aplicar um [`Evento`] do protocolo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResultadoAplicacao {
    Aplicado,
    Duplicado,
    Lacuna {
        esperada: Sequencia,
        recebida: Sequencia,
    },
}

/// Metadados locais de uma **Thread** restaurados da persistência da barra lateral.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MetadadosBarraThread {
    pub concluida: bool,
    pub arquivada: bool,
    pub titulo: Option<String>,
    pub adiada_ate_unix_s: Option<u64>,
}

/// Resumo agregado de tokens consumidos nas **Threads** conhecidas.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ResumoUso {
    pub entrada_total: u64,
    pub saida_total: u64,
    pub turnos_com_uso: usize,
    pub por_thread: Vec<(ThreadId, String, u64, u64)>,
}

/// Estado agregado da aplicação na UI.
#[derive(Debug)]
pub struct EstadoApp {
    pub(crate) dispositivo: crate::dispositivo::Dispositivo,
    pub(crate) preferencias: Preferencias,
    pub(crate) alternativa_ativa: Option<(Escolha, u64, String)>,
    pub ultima_seq: Sequencia,
    pub conexao: EstadoConexao,
    pub avisos: VecDeque<String>,
    pub projetos: Vec<ProjetoResumo>,
    /// **Threads** importadas do histórico (seção `Importadas`), na ordem de importação.
    pub(crate) importadas: Vec<ThreadId>,
    pub ordem_threads: Vec<ThreadId>,
    pub threads: HashMap<ThreadId, EstadoThread>,
    pub thread_ativa: Option<ThreadId>,
    pub busca: String,
    pub filtro_estado: FiltroEstado,
    pub filtro_projeto: Option<ProjetoId>,
    pub historico_navegacao: Vec<ThreadId>,
    pub indice_historico: Option<usize>,
    pub(crate) metadados_pendentes: BTreeMap<String, MetadadosBarraThread>,
    pub(crate) permissao_inicial: agi_protocolo::Permissao,
    pub(crate) agente_inicial: Option<agi_protocolo::Agente>,
    pub rascunho_inicial: String,
    pub modelo: String,
    pub esforco: Option<agi_protocolo::Esforco>,
    decisoes_em_voo: BTreeMap<String, (AprovacaoId, ComandoId, Decisao)>,
    aprovacoes_conhecidas: HashMap<AprovacaoId, ThreadId>,
    prefixo_comando: String,
    contador_comando: u64,
    prefixo_thread: String,
    contador_thread_local: u64,
}

impl Default for EstadoApp {
    fn default() -> Self {
        Self::new()
    }
}

impl EstadoApp {
    /// Cria um estado inicial vazio com o projeto local padrão.
    #[must_use]
    pub fn new() -> Self {
        let projeto_padrao = ProjetoResumo {
            id: ProjetoId::padrao(),
            nome: "Projeto local".into(),
            caminho: None,
        };
        Self {
            dispositivo: crate::dispositivo::Dispositivo::default(),
            preferencias: Preferencias::default(),
            alternativa_ativa: None,
            ultima_seq: Sequencia(0),
            conexao: EstadoConexao::Conectando,
            avisos: VecDeque::new(),
            projetos: vec![projeto_padrao],
            importadas: Vec::new(),
            ordem_threads: Vec::new(),
            threads: HashMap::new(),
            thread_ativa: None,
            busca: String::new(),
            filtro_estado: FiltroEstado::Todas,
            filtro_projeto: None,
            historico_navegacao: Vec::new(),
            indice_historico: None,
            metadados_pendentes: BTreeMap::new(),
            permissao_inicial: agi_protocolo::Permissao::Padrao,
            agente_inicial: None,
            rascunho_inicial: String::new(),
            modelo: String::new(),
            esforco: None,
            decisoes_em_voo: BTreeMap::new(),
            aprovacoes_conhecidas: HashMap::new(),
            prefixo_comando: format!("ui-{}", sessao_unica()),
            contador_comando: 0,
            prefixo_thread: format!("local-{}", sessao_unica()),
            contador_thread_local: 0,
        }
    }

    /// Registra uma mensagem de aviso visível para diagnóstico na UI.
    pub fn registrar_aviso(&mut self, aviso: impl Into<String>) {
        if self.avisos.len() >= LIMITE_AVISOS {
            self.avisos.pop_front();
        }
        self.avisos.push_back(aviso.into());
    }

    /// Limpa todos os avisos exibidos.
    pub fn limpar_avisos(&mut self) {
        self.avisos.clear();
    }

    /// Indica se a conexão atual está pronta para enviar comandos.
    #[must_use]
    pub const fn conectado(&self) -> bool {
        matches!(self.conexao, EstadoConexao::Conectado)
    }

    /// Thread atualmente selecionada, se houver.
    #[must_use]
    pub fn thread_ativa(&self) -> Option<&EstadoThread> {
        self.thread_ativa
            .as_ref()
            .and_then(|id| self.threads.get(id))
    }

    /// Registra ou atualiza um **Projeto** na lista da barra lateral.
    pub fn registrar_projeto(&mut self, projeto: ProjetoResumo) {
        if let Some(existente) = self.projetos.iter_mut().find(|p| p.id == projeto.id) {
            *existente = projeto;
        } else {
            self.projetos.push(projeto);
        }
    }

    /// Associa uma **Thread** existente a um **Projeto** conhecido.
    pub fn associar_thread_projeto(&mut self, thread: &ThreadId, projeto: ProjetoId) {
        if !self.projetos.iter().any(|p| p.id == projeto) {
            let nome = projeto.0.clone();
            self.projetos.push(ProjetoResumo {
                id: projeto.clone(),
                nome,
                caminho: None,
            });
        }
        if let Some(t) = self.threads.get_mut(thread) {
            t.projeto = projeto;
        }
    }

    pub(crate) fn padroes(&self, projeto: Option<&ProjetoId>) -> Padroes {
        self.preferencias.resolver(&self.escopo(projeto))
    }

    pub(crate) fn escopo(&self, projeto: Option<&ProjetoId>) -> Escopo {
        Escopo {
            projeto: Some(projeto.cloned().unwrap_or_else(ProjetoId::padrao).0),
            ambiente: Some(self.preferencias.ambiente.clone()),
        }
    }

    fn limite_ativo(&self, agente: agi_protocolo::Agente) -> Option<(u64, String)> {
        self.threads
            .values()
            .flat_map(|t| &t.turnos)
            .filter(|t| t.agente == Some(agente))
            .filter_map(|t| t.renovacao.as_ref())
            .filter(|(fim, _)| *fim > agora_unix_s())
            .max_by_key(|(fim, _)| *fim)
            .cloned()
    }

    pub(crate) fn aplicar_padroes(&mut self, projeto: Option<&ProjetoId>) {
        let p = self.padroes(projeto);
        self.alternativa_ativa = None;
        let modelo = if p.principal.agente != p.alternativo.agente
            && let Some((fim, legenda)) = self.limite_ativo(p.principal.agente)
            && self.limite_ativo(p.alternativo.agente).is_none()
        {
            self.alternativa_ativa = Some((p.principal, fim, legenda));
            p.alternativo
        } else {
            p.principal
        };
        self.modelo = modelo.modelo;
        self.esforco = Some(modelo.esforco);
        if let Some(t) = self
            .thread_ativa
            .as_ref()
            .and_then(|id| self.threads.get_mut(id))
        {
            t.agente = Some(modelo.agente);
            t.permissao = p.permissao;
        } else {
            self.agente_inicial = Some(modelo.agente);
            self.permissao_inicial = p.permissao;
        }
    }

    pub(crate) fn atualizar_nova_thread(&mut self) {
        if self
            .thread_ativa()
            .is_some_and(|t| !t.turnos.is_empty() || !t.fila.is_empty() || t.envio.is_some())
        {
            return;
        }
        let projeto = self.thread_ativa().map(|t| t.projeto.clone());
        self.aplicar_padroes(projeto.as_ref());
    }

    /// Cria uma **Thread** local na barra lateral e a seleciona imediatamente.
    pub fn criar_thread_local(&mut self, projeto: Option<ProjetoId>) -> ThreadId {
        let redefinir = !self.preferencias.ambiente.is_empty()
            && (self.thread_ativa.is_some() || projeto.is_some());
        let id = self.criar_thread_em_segundo_plano(projeto);
        if self.thread_ativa.is_none()
            && let Some(nova) = self.threads.get_mut(&id)
        {
            nova.permissao = std::mem::take(&mut self.permissao_inicial);
            nova.agente = self.agente_inicial.take();
            nova.rascunho = std::mem::take(&mut self.rascunho_inicial);
        }
        self.registrar_selecao_historico(&id);
        self.thread_ativa = Some(id.clone());
        if redefinir {
            self.atualizar_nova_thread();
        }
        id
    }
    pub(crate) fn criar_thread_em_segundo_plano(&mut self, projeto: Option<ProjetoId>) -> ThreadId {
        let projeto_id = projeto.unwrap_or_else(ProjetoId::padrao);
        if !self.projetos.iter().any(|p| p.id == projeto_id) {
            let nome = projeto_id.0.clone();
            self.projetos.push(ProjetoResumo {
                id: projeto_id.clone(),
                nome,
                caminho: None,
            });
        }
        let id = self.novo_id_thread();
        self.ordem_threads.push(id.clone());
        let mut nova = EstadoThread::nova(id.clone(), projeto_id);
        if !self.preferencias.ambiente.is_empty() {
            nova.permissao = self.padroes(Some(&nova.projeto)).permissao;
        }
        self.threads.insert(id.clone(), nova);
        id
    }

    fn ativar_existente(&mut self, id: &ThreadId) {
        if self.thread_ativa.as_ref() == Some(id) {
            return;
        }
        self.thread_ativa = Some(id.clone());
        self.alternativa_ativa = None;
        if !self.preferencias.ambiente.is_empty()
            && self.threads.get(id).is_some_and(|t| t.turnos.is_empty())
        {
            self.atualizar_nova_thread();
            return;
        }
        let ultimo = self.threads.get(id).and_then(|t| t.turnos.last());
        self.modelo = ultimo.and_then(|t| t.modelo.clone()).unwrap_or_default();
        self.esforco = ultimo.and_then(|t| t.esforco);
        if let Some(t) = self.threads.get_mut(id)
            && let Some(turno) = t.turnos.last()
        {
            t.agente = turno.agente;
        }
    }

    /// Seleciona uma **Thread** existente como ativa.
    pub fn selecionar_thread(&mut self, thread: &ThreadId) -> bool {
        if self.threads.contains_key(thread) {
            self.registrar_selecao_historico(thread);
            self.ativar_existente(thread);
            true
        } else {
            false
        }
    }

    fn registrar_selecao_historico(&mut self, thread: &ThreadId) {
        if let Some(atual) = self.indice_historico
            && self.historico_navegacao.get(atual) == Some(thread)
        {
            return;
        }
        if let Some(atual) = self.indice_historico {
            self.historico_navegacao.truncate(atual + 1);
        }
        self.historico_navegacao.push(thread.clone());
        if self.historico_navegacao.len() > 64 {
            let excesso = self.historico_navegacao.len() - 64;
            self.historico_navegacao.drain(0..excesso);
        }
        self.indice_historico = Some(self.historico_navegacao.len() - 1);
    }

    /// Indica se existe uma **Thread** anterior no histórico de navegação.
    #[must_use]
    pub fn pode_voltar(&self) -> bool {
        self.indice_historico.is_some_and(|idx| {
            self.historico_navegacao[..idx]
                .iter()
                .rev()
                .any(|id| self.thread_navegavel(id))
        })
    }

    /// Indica se existe uma **Thread** posterior no histórico de navegação.
    #[must_use]
    pub fn pode_avancar(&self) -> bool {
        self.indice_historico.is_some_and(|idx| {
            self.historico_navegacao
                .get(idx + 1..)
                .is_some_and(|fatia| fatia.iter().any(|id| self.thread_navegavel(id)))
        })
    }

    /// Volta para a **Thread** anterior no histórico de navegação.
    pub fn voltar_thread(&mut self) -> Option<ThreadId> {
        let atual = self.indice_historico?;
        let destino = (0..atual)
            .rev()
            .find(|&i| self.thread_navegavel(&self.historico_navegacao[i]))?;
        self.indice_historico = Some(destino);
        let id = self.historico_navegacao[destino].clone();
        self.ativar_existente(&id);
        Some(id)
    }

    /// Avança para a **Thread** seguinte no histórico de navegação.
    pub fn avancar_thread(&mut self) -> Option<ThreadId> {
        let atual = self.indice_historico?;
        let destino = ((atual + 1)..self.historico_navegacao.len())
            .find(|&i| self.thread_navegavel(&self.historico_navegacao[i]))?;
        self.indice_historico = Some(destino);
        let id = self.historico_navegacao[destino].clone();
        self.ativar_existente(&id);
        Some(id)
    }

    fn thread_navegavel(&self, id: &ThreadId) -> bool {
        self.threads.get(id).is_some_and(|t| !t.arquivada)
    }

    /// Marca uma **Thread** como concluída na barra lateral (move para `Concluídas`).
    pub fn concluir_thread(&mut self, thread: &ThreadId) {
        if let Some(t) = self.threads.get_mut(thread) {
            t.concluida_na_barra = true;
            t.adiada_ate_unix_s = None;
        }
    }

    /// Move uma **Thread** de volta para a entrada da barra lateral.
    pub fn reabrir_thread(&mut self, thread: &ThreadId) {
        if let Some(t) = self.threads.get_mut(thread) {
            t.concluida_na_barra = false;
            t.adiada_ate_unix_s = None;
            t.arquivada = false;
        }
    }

    /// Adia uma **Thread** da entrada pelo intervalo informado em segundos.
    pub fn adiar_thread(&mut self, thread: &ThreadId, segundos: u64) {
        if let Some(t) = self.threads.get_mut(thread) {
            t.adiada_ate_unix_s = Some(agora_unix_s().saturating_add(segundos));
            t.concluida_na_barra = false;
        }
    }

    /// Renomeia uma **Thread** localmente (texto vazio limpa o título manual).
    pub fn renomear_thread(&mut self, thread: &ThreadId, novo_titulo: &str) {
        if let Some(t) = self.threads.get_mut(thread) {
            let limpo = novo_titulo.trim();
            t.titulo = (!limpo.is_empty()).then(|| limpo.to_owned());
        }
    }

    /// Oculta uma **Thread** da barra lateral e troca a seleção se necessário.
    pub fn arquivar_thread(&mut self, thread: &ThreadId) {
        if let Some(t) = self.threads.get_mut(thread) {
            t.arquivada = true;
            t.adiada_ate_unix_s = None;
        }
        if self.thread_ativa.as_ref() == Some(thread) {
            self.thread_ativa = self.threads_filtradas().into_iter().next();
        }
    }

    /// Aplica metadados restaurados da persistência local da barra lateral.
    pub(crate) fn aplicar_metadados_barra(&mut self, thread: ThreadId, meta: MetadadosBarraThread) {
        if let Some(t) = self.threads.get_mut(&thread) {
            aplicar_meta_em_thread(t, &meta);
        } else {
            self.metadados_pendentes.insert(thread.0, meta);
        }
    }

    /// Move a seleção entre as **Threads** visíveis após busca e filtro.
    pub fn navegar_thread(&mut self, delta: isize) -> Option<ThreadId> {
        let visiveis = self.threads_filtradas();
        if visiveis.is_empty() {
            return None;
        }
        let atual_pos = self
            .thread_ativa
            .as_ref()
            .and_then(|ativa| visiveis.iter().position(|id| id == ativa));

        let proximo_idx = match atual_pos {
            Some(pos) => {
                let len = visiveis.len().cast_signed();
                (pos.cast_signed() + delta).rem_euclid(len).cast_unsigned()
            }
            None => 0,
        };
        let escolhido = visiveis[proximo_idx].clone();
        self.registrar_selecao_historico(&escolhido);
        self.ativar_existente(&escolhido);
        Some(escolhido)
    }

    /// Nome amigável do **Projeto**, usado na barra lateral e na busca.
    #[must_use]
    pub fn nome_projeto<'a>(&'a self, projeto: &'a ProjetoId) -> &'a str {
        self.projetos
            .iter()
            .find(|p| &p.id == projeto)
            .map_or(projeto.0.as_str(), |p| p.nome.as_str())
    }

    /// Nome curto do **Projeto** para exibição nos cartões e cabeçalho.
    #[must_use]
    pub fn nome_curto_projeto<'a>(&'a self, projeto: &'a ProjetoId) -> &'a str {
        let nome = self.nome_projeto(projeto);
        if nome == "Projeto local" {
            return "local";
        }
        std::path::Path::new(nome)
            .file_name()
            .and_then(std::ffi::OsStr::to_str)
            .filter(|s| !s.is_empty())
            .unwrap_or(nome)
    }

    fn thread_passa_filtros(&self, t: &EstadoThread, consulta_minuscula: &str) -> bool {
        if t.arquivada {
            return false;
        }
        if let Some(proj) = &self.filtro_projeto
            && &t.projeto != proj
        {
            return false;
        }
        let nome_projeto = self.nome_projeto(&t.projeto);
        self.filtro_estado.aceita(t.situacao())
            && t.corresponde_busca(consulta_minuscula, nome_projeto)
    }

    /// Ids das **Threads** visíveis considerando busca textual, projeto e filtro de estado.
    #[must_use]
    pub fn threads_filtradas(&self) -> Vec<ThreadId> {
        let consulta = self.busca.trim().to_lowercase();
        self.ordem_threads
            .iter()
            .filter(|id| {
                self.threads
                    .get(*id)
                    .is_some_and(|t| self.thread_passa_filtros(t, &consulta))
            })
            .cloned()
            .collect()
    }

    /// **Threads** na caixa de entrada principal (não em andamento, não concluídas, não adiadas).
    #[must_use]
    pub fn threads_entrada(&self, agora_s: u64) -> Vec<&EstadoThread> {
        let consulta = self.busca.trim().to_lowercase();
        let mut lista: Vec<&EstadoThread> = self
            .ordem_threads
            .iter()
            .rev()
            .filter_map(|id| self.threads.get(id))
            .filter(|t| {
                (!t.concluida_na_barra || t.total_aprovacoes_pendentes() > 0)
                    && !t.esta_adiada(agora_s)
                    && (!self.dispositivo.trabalhando
                        || t.situacao() != SituacaoThread::EmAndamento)
                    && self.thread_passa_filtros(t, &consulta)
            })
            .collect();
        lista.sort_by(|a, b| {
            b.ultima_atividade_unix_s
                .cmp(&a.ultima_atividade_unix_s)
                .then_with(|| b.ultima_atividade_seq.0.cmp(&a.ultima_atividade_seq.0))
        });
        lista
    }

    /// **Threads** atualmente em execução (seção `Trabalhando`).
    #[must_use]
    pub fn threads_trabalhando(&self) -> Vec<&EstadoThread> {
        if !self.dispositivo.trabalhando {
            return Vec::new();
        }
        let consulta = self.busca.trim().to_lowercase();
        let mut lista: Vec<&EstadoThread> = self
            .ordem_threads
            .iter()
            .rev()
            .filter_map(|id| self.threads.get(id))
            .filter(|t| {
                !t.concluida_na_barra
                    && t.situacao() == SituacaoThread::EmAndamento
                    && self.thread_passa_filtros(t, &consulta)
            })
            .collect();
        lista.sort_by(|a, b| {
            b.ultima_atividade_unix_s
                .cmp(&a.ultima_atividade_unix_s)
                .then_with(|| b.ultima_atividade_seq.0.cmp(&a.ultima_atividade_seq.0))
        });
        lista
    }

    /// **Threads** temporariamente adiadas pelo usuário.
    #[must_use]
    pub fn threads_adiadas(&self, agora_s: u64) -> Vec<&EstadoThread> {
        let consulta = self.busca.trim().to_lowercase();
        let mut lista: Vec<&EstadoThread> = self
            .ordem_threads
            .iter()
            .rev()
            .filter_map(|id| self.threads.get(id))
            .filter(|t| {
                !t.concluida_na_barra
                    && t.esta_adiada(agora_s)
                    && t.situacao() != SituacaoThread::EmAndamento
                    && self.thread_passa_filtros(t, &consulta)
            })
            .collect();
        lista.sort_by_key(|a| a.adiada_ate_unix_s);
        lista
    }

    /// Registra localmente uma **Thread** importada no seu **Projeto** (casca.44), antes de o
    /// daemon anunciar seus eventos.
    pub(crate) fn registrar_importada(&mut self, thread: ThreadId, pasta: PathBuf) {
        let projeto = self.incluir_pasta(pasta);
        self.garantir_thread(&thread);
        self.associar_thread_projeto(&thread, projeto);
        if !self.importadas.contains(&thread) {
            self.importadas.push(thread);
        }
    }

    /// **Threads** importadas do histórico (seção `Importadas`, casca.44).
    #[must_use]
    pub fn threads_importadas(&self) -> Vec<&EstadoThread> {
        self.importadas
            .iter()
            .filter_map(|id| self.threads.get(id))
            .collect()
    }

    /// **Threads** marcadas como concluídas na barra lateral (seção `Concluídas`).
    #[must_use]
    pub fn threads_concluidas(&self) -> Vec<&EstadoThread> {
        let consulta = self.busca.trim().to_lowercase();
        let mut lista: Vec<&EstadoThread> = self
            .ordem_threads
            .iter()
            .rev()
            .filter(|id| !self.importadas.contains(id))
            .filter_map(|id| self.threads.get(id))
            .filter(|t| {
                t.concluida_na_barra
                    && t.total_aprovacoes_pendentes() == 0
                    && self.thread_passa_filtros(t, &consulta)
            })
            .collect();
        lista.sort_by(|a, b| {
            b.ultima_atividade_unix_s
                .cmp(&a.ultima_atividade_unix_s)
                .then_with(|| b.ultima_atividade_seq.0.cmp(&a.ultima_atividade_seq.0))
        });
        lista
    }

    /// Agrega tokens consumidos em todas as **Threads** conhecidas.
    #[must_use]
    pub fn resumo_uso(&self) -> ResumoUso {
        let mut resumo = ResumoUso::default();
        for id in &self.ordem_threads {
            let Some(t) = self.threads.get(id) else {
                continue;
            };
            let mut entrada_t = 0_u64;
            let mut saida_t = 0_u64;
            for turno in &t.turnos {
                if let Some((e, s)) = turno.uso {
                    entrada_t = entrada_t.saturating_add(e);
                    saida_t = saida_t.saturating_add(s);
                    resumo.turnos_com_uso += 1;
                }
            }
            if entrada_t > 0 || saida_t > 0 {
                resumo.entrada_total = resumo.entrada_total.saturating_add(entrada_t);
                resumo.saida_total = resumo.saida_total.saturating_add(saida_t);
                resumo
                    .por_thread
                    .push((t.id.clone(), t.titulo_exibido(), entrada_t, saida_t));
            }
        }
        resumo
            .por_thread
            .sort_by_key(|a| std::cmp::Reverse(a.2 + a.3));
        resumo
    }

    /// Agrupa as **Threads** visíveis por **Projeto**, mantendo a ordem cadastrada.
    #[must_use]
    pub fn threads_por_projeto(&self) -> Vec<(&ProjetoResumo, Vec<&EstadoThread>)> {
        let consulta = self.busca.trim().to_lowercase();
        self.projetos
            .iter()
            .filter(|p| self.filtro_projeto.as_ref().is_none_or(|f| f == &p.id))
            .filter_map(|projeto| {
                let lista: Vec<&EstadoThread> = self
                    .ordem_threads
                    .iter()
                    .filter_map(|id| self.threads.get(id))
                    .filter(|t| t.projeto == projeto.id && self.thread_passa_filtros(t, &consulta))
                    .collect();
                if lista.is_empty() && !consulta.is_empty() {
                    None
                } else {
                    Some((projeto, lista))
                }
            })
            .collect()
    }

    /// Conta quantas **Threads** (não arquivadas, respeitando filtro de projeto) caem em cada filtro.
    #[must_use]
    pub fn contar_por_filtro(&self, filtro: FiltroEstado) -> usize {
        self.ordem_threads
            .iter()
            .filter_map(|id| self.threads.get(id))
            .filter(|t| {
                !t.arquivada
                    && self.filtro_projeto.as_ref().is_none_or(|f| f == &t.projeto)
                    && filtro.aceita(t.situacao())
            })
            .count()
    }

    /// Aplica um [`Evento`] vindo do daemon, garantindo ordem, deduplicação e
    /// unicidade de cada **Aprovação pendente**.
    pub fn aplicar_evento(&mut self, evento: Evento) -> ResultadoAplicacao {
        if evento.seq.0 <= self.ultima_seq.0 {
            return ResultadoAplicacao::Duplicado;
        }
        let esperada = Sequencia(self.ultima_seq.0 + 1);
        if evento.seq.0 > esperada.0 {
            self.registrar_aviso(format!(
                "Lacuna de eventos: esperada seq {}, recebida seq {}",
                esperada.0, evento.seq.0
            ));
            return ResultadoAplicacao::Lacuna {
                esperada,
                recebida: evento.seq,
            };
        }

        self.ultima_seq = evento.seq;
        let thread_id = evento.thread;
        self.garantir_thread(&thread_id);
        let agora = agora_unix_s();
        if let Some(t) = self.threads.get_mut(&thread_id) {
            t.ultima_atividade_seq = evento.seq;
            t.ultima_atividade_unix_s = agora;
        }
        self.aplicar_corpo_evento(thread_id, evento.corpo);
        ResultadoAplicacao::Aplicado
    }

    pub fn abrir_projeto(&mut self, pasta: PathBuf) -> ThreadId {
        let projeto = self.incluir_pasta(pasta);
        self.busca.clear();
        self.filtro_estado = FiltroEstado::Todas;
        self.filtro_projeto = Some(projeto.clone());
        self.criar_thread_local(Some(projeto))
    }

    pub(crate) fn incluir_pasta(&mut self, pasta: PathBuf) -> ProjetoId {
        let id_str = pasta.display().to_string();
        let nome = pasta
            .file_name()
            .and_then(std::ffi::OsStr::to_str)
            .filter(|s| !s.is_empty())
            .map_or_else(|| id_str.clone(), str::to_owned);
        let id = ProjetoId(id_str);
        self.registrar_projeto(ProjetoResumo {
            id: id.clone(),
            nome,
            caminho: Some(pasta),
        });
        id
    }

    fn ultimo_turno(&mut self, id: &ThreadId) -> Option<&mut TurnoUi> {
        self.threads.get_mut(id)?.turnos.last_mut()
    }
    fn iniciar_turno(
        &mut self,
        id: &ThreadId,
        dados: Option<(agi_protocolo::Destino, String)>,
        modelo: Option<String>,
        inicio_unix_s: Option<u64>,
        esforco: Option<agi_protocolo::Esforco>,
    ) {
        if let Some(pasta) = dados.as_ref().and_then(|(d, _)| d.pasta.clone()) {
            let projeto = self.incluir_pasta(pasta);
            self.associar_thread_projeto(id, projeto);
        }
        if let Some(t) = self.threads.get_mut(id) {
            let anexos = t.atribuir_envio();
            let local = t.pedidos_aguardando_inicio.pop_front();
            let agente = dados.as_ref().and_then(|(d, _)| d.agente);
            if dados.is_some() {
                t.agente = agente;
                if self.thread_ativa.as_ref() == Some(id) {
                    self.alternativa_ativa = None;
                    self.modelo = modelo.clone().unwrap_or_default();
                    self.esforco = esforco;
                }
            }
            t.turno_iniciado_unix_s = Some(agora_unix_s());
            t.turnos.push(TurnoUi {
                anexos,
                esforco,
                destino: dados.as_ref().map(|(d, _)| d.clone()),
                inicio_unix_s,
                duracao_s: None,
                renovacao: None,
                modelo,
                uso: None,
                janela: None,
                cache: None,
                diff: String::new(),
                agente,
                numero: t.turnos.len() as u64 + 1,
                pedido: dados.map(|(_, p)| p).or(local),
                resposta: String::new(),
                aprovacoes: Vec::new(),
                estado: EstadoTurno::EmAndamento {
                    interrupcao_solicitada: false,
                },
            });
        }
    }
    fn registrar_aprovacao(
        &mut self,
        thread_id: &ThreadId,
        aprovacao: AprovacaoId,
        ferramenta: String,
        entrada: serde_json::Value,
    ) {
        if self.aprovacoes_conhecidas.contains_key(&aprovacao) {
            return;
        }
        self.aprovacoes_conhecidas
            .insert(aprovacao.clone(), thread_id.clone());
        let decisao_enviada = self
            .decisoes_em_voo
            .get(&aprovacao.0)
            .map(|(_, cmd, dec)| (cmd.clone(), dec.clone()));
        if let Some(t) = self.threads.get_mut(thread_id) {
            let turno = turno_ativo_ou_novo(t);
            turno.aprovacoes.push(AprovacaoUi {
                id: aprovacao,
                ferramenta,
                entrada,
                estado: EstadoAprovacao::Pendente { decisao_enviada },
            });
        }
    }
    fn registrar_falha(&mut self, id: &ThreadId, motivo: String, limite_ate: Option<u64>) {
        if let Some(t) = self.threads.get_mut(id) {
            let turno = turno_ativo_ou_novo(t);
            turno.estado = EstadoTurno::Falhou { motivo };
            turno.renovacao = limite_ate
                .and_then(|ate| {
                    let hora = jiff::Timestamp::from_second(ate.try_into().ok()?)
                        .ok()?
                        .to_zoned_datetime(jiff::tz::TimeZone::system());
                    Some((
                        ate,
                        format!("Renova em {}", hora.strftime("%d/%m às %H:%M")),
                    ))
                })
                .or_else(|| {
                    turno
                        .limite()
                        .and_then(|m| renovacao(m, turno.inicio_unix_s?))
                });
            t.turno_iniciado_unix_s = None;
            t.fila_pausada = !t.fila.is_empty();
        }
    }

    fn aplicar_corpo_evento(&mut self, thread_id: ThreadId, corpo: CorpoEvento) {
        match corpo {
            CorpoEvento::TurnoNoProjeto {
                esforco,
                inicio_unix_s,
                destino,
                pedido,
                modelo,
            } => {
                self.iniciar_turno(
                    &thread_id,
                    Some((destino, pedido)),
                    modelo,
                    inicio_unix_s,
                    esforco,
                );
            }
            CorpoEvento::TurnoIniciado => self.iniciar_turno(&thread_id, None, None, None, None),
            CorpoEvento::Uso {
                entrada,
                saida,
                janela,
                cache,
            } => {
                if let Some(turno) = self.ultimo_turno(&thread_id) {
                    turno.uso = Some((entrada, saida));
                    turno.janela = janela;
                    turno.cache = cache;
                }
            }
            CorpoEvento::Diff { texto } => {
                if let Some(turno) = self.ultimo_turno(&thread_id) {
                    turno.diff = texto;
                }
            }
            CorpoEvento::TextoParcial { texto } => {
                if let Some(t) = self.threads.get_mut(&thread_id) {
                    let turno = turno_ativo_ou_novo(t);
                    turno.resposta.push_str(&texto);
                }
            }
            CorpoEvento::AprovacaoPendente {
                aprovacao,
                ferramenta,
                entrada,
            } => {
                self.registrar_aprovacao(&thread_id, aprovacao, ferramenta, entrada);
            }
            CorpoEvento::AprovacaoDecidida {
                aprovacao,
                comando,
                decisao,
            } => {
                self.decisoes_em_voo.remove(&aprovacao.0);
                let dono = self
                    .aprovacoes_conhecidas
                    .get(&aprovacao)
                    .cloned()
                    .unwrap_or(thread_id);
                if let Some(t) = self.threads.get_mut(&dono)
                    && let Some(aprov) = buscar_aprovacao_mut(t, &aprovacao)
                {
                    aprov.estado = EstadoAprovacao::Decidida { comando, decisao };
                }
            }
            CorpoEvento::AprovacaoCancelada { aprovacao } => {
                self.decisoes_em_voo.remove(&aprovacao.0);
                let dono = self
                    .aprovacoes_conhecidas
                    .get(&aprovacao)
                    .cloned()
                    .unwrap_or(thread_id);
                if let Some(t) = self.threads.get_mut(&dono)
                    && let Some(aprov) = buscar_aprovacao_mut(t, &aprovacao)
                {
                    aprov.estado = EstadoAprovacao::Cancelada;
                }
            }
            CorpoEvento::TurnoConcluido => {
                if let Some(t) = self.threads.get_mut(&thread_id) {
                    let duracao = t.duracao_local();
                    let turno = turno_ativo_ou_novo(t);
                    turno.duracao_s = duracao;
                    turno.estado = EstadoTurno::Concluido;
                    t.turno_iniciado_unix_s = None;
                }
            }
            CorpoEvento::TurnoInterrompido => {
                if let Some(t) = self.threads.get_mut(&thread_id) {
                    let turno = turno_ativo_ou_novo(t);
                    turno.estado = EstadoTurno::Interrompido;
                    t.turno_iniciado_unix_s = None;
                    t.fila_pausada = !t.fila.is_empty();
                }
            }
            CorpoEvento::TurnoFalhou { motivo, limite_ate } => {
                self.registrar_falha(&thread_id, motivo, limite_ate);
            }
        }
    }

    /// Prepara o envio de um pedido para a **Thread** escolhida (ou ativa).
    pub fn preparar_envio_pedido(
        &mut self,
        thread: Option<ThreadId>,
        texto: &str,
    ) -> Option<Comando> {
        self.preparar_envio_configurado(thread, texto, None, None)
    }

    pub fn preparar_envio_configurado(
        &mut self,
        thread: Option<ThreadId>,
        texto: &str,
        modelo: Option<String>,
        esforco: Option<agi_protocolo::Esforco>,
    ) -> Option<Comando> {
        self.preparar_envio_com_anexos(thread, texto, modelo, esforco, vec![])
    }
    pub(crate) fn preparar_envio_com_anexos(
        &mut self,
        thread: Option<ThreadId>,
        texto: &str,
        modelo: Option<String>,
        esforco: Option<agi_protocolo::Esforco>,
        anexos: Vec<agi_protocolo::Anexo>,
    ) -> Option<Comando> {
        let texto_limpo = texto.trim();
        if texto_limpo.is_empty() && anexos.is_empty() {
            return None;
        }
        let thread_id = match thread.or_else(|| self.thread_ativa.clone()) {
            Some(id) => {
                self.garantir_thread(&id);
                id
            }
            None => self.criar_thread_local(None),
        };
        let t = self.threads.get_mut(&thread_id)?;
        t.concluida_na_barra = false;
        t.adiada_ate_unix_s = None;
        t.arquivada = false;
        t.ultima_atividade_unix_s = agora_unix_s();
        let pasta = self
            .projetos
            .iter()
            .find(|p| p.id == t.projeto)
            .and_then(|p| p.caminho.clone());
        let mut pedido = PedidoNaFila::novo(texto_limpo.to_owned(), modelo, esforco);
        pedido.anexos = anexos;
        if pasta.is_some() || t.agente.is_some() || !t.permissao.padrao() {
            pedido.destino = Some(agi_protocolo::Destino {
                permissao: t.permissao,
                pasta,
                agente: t.agente,
            });
        }
        t.retomar_em = None;
        t.fila.push_back(pedido);
        t.rascunho.clear();
        t.anexos.clear();
        if self.thread_ativa.as_ref() == Some(&thread_id) {
            self.rascunho_inicial.clear();
        }
        self.proximo_da_fila(&thread_id)
    }

    /// Devolve à **Fila**, pausada, o pedido deste comando que o daemon não
    /// aceitou. `false` se ele não está mais em voo (ex.: já recuperado).
    pub(crate) fn devolver_pedido(&mut self, thread: &ThreadId, id: &ComandoId) -> bool {
        let Some(t) = self.threads.get_mut(thread) else {
            return false;
        };
        let eh_este = |c: &Comando| id_do_pedido(c).is_some_and(|(outro, _)| outro == id);
        let comando = if let Some(c) = t.envio.take_if(|c| eh_este(c)) {
            t.pedidos_aguardando_inicio.pop_back();
            c
        } else if let Some((c, turno)) = t
            .envios_atribuidos
            .iter()
            .position(|(c, _)| eh_este(c))
            .and_then(|i| t.envios_atribuidos.remove(i))
        {
            // O Turno que começou era de outro cliente ou de uma retomada.
            if let Some(turno) = t.turnos.get_mut(turno) {
                turno.pedido = None;
                turno.anexos.clear();
            }
            c
        } else {
            return false;
        };
        let Some(pedido) = PedidoNaFila::do_comando(&comando) else {
            return false;
        };
        t.fila.push_front(pedido);
        t.fila_pausada = true;
        true
    }

    pub(crate) fn proximo_da_fila(&mut self, id: &ThreadId) -> Option<Comando> {
        self.proximo_em(id, agora_unix_s())
    }
    fn proximo_em(&mut self, id: &ThreadId, agora: u64) -> Option<Comando> {
        let t = self.threads.get_mut(id)?;
        if t.retomar_em.is_some_and(|quando| quando <= agora) {
            t.retomar_em = None;
            if let Some(pedido) = t.pedido_limitado() {
                t.fila.push_back(pedido);
            }
        }
        if t.turno_em_andamento() || t.fila_pausada || !t.pedidos_aguardando_inicio.is_empty() {
            return None;
        }
        if t.fila.front()?.texto.trim().is_empty() && t.fila.front()?.anexos.is_empty() {
            // Pausa à vista do usuário, em vez de travar os pedidos de trás.
            t.fila_pausada = true;
            return None;
        }
        let PedidoNaFila {
            anexos,
            destino,
            texto,
            modelo,
            esforco,
            ..
        } = t.fila.pop_front()?;
        let texto_limpo = texto.trim();
        let resumo = agi_protocolo::anexo::resumo(texto_limpo, &anexos);
        t.pedidos_aguardando_inicio.push_back(resumo);
        let thread_id = id.clone();
        let comando = self.proximo_comando_id();
        if !anexos.is_empty() {
            Some(Comando::EnviarMultimodal {
                comando,
                thread: thread_id,
                texto: texto_limpo.to_owned(),
                modelo,
                esforco,
                destino,
                anexos,
            })
        } else if let Some(destino) = destino {
            Some(Comando::EnviarNoProjeto {
                comando,
                thread: thread_id,
                texto: texto_limpo.to_owned(),
                modelo,
                esforco,
                destino,
            })
        } else if modelo.is_none() && esforco.is_none() {
            Some(Comando::EnviarPedido {
                comando,
                thread: thread_id,
                texto: texto_limpo.to_owned(),
            })
        } else {
            Some(Comando::EnviarPedidoConfigurado {
                comando,
                thread: thread_id,
                texto: texto_limpo.to_owned(),
                modelo,
                esforco,
            })
        }
    }

    /// Prepara o comando de interrupção se o **Turno** ativo ainda não foi interrompido.
    pub fn preparar_interrupcao(&mut self, thread: &ThreadId) -> Option<Comando> {
        let pode = self
            .threads
            .get(thread)
            .is_some_and(|t| t.turno_em_andamento() && !t.interrupcao_solicitada());
        if !pode {
            return None;
        }
        let comando = self.proximo_comando_id();
        if let Some(t) = self.threads.get_mut(thread)
            && let Some(turno) = t.turnos.last_mut()
            && let EstadoTurno::EmAndamento {
                interrupcao_solicitada,
            } = &mut turno.estado
        {
            *interrupcao_solicitada = true;
        }
        Some(Comando::Interromper {
            comando,
            thread: thread.clone(),
        })
    }

    /// Prepara uma única decisão por **Aprovação pendente**, evitando cliques duplicados.
    pub fn preparar_decisao(
        &mut self,
        aprovacao: &AprovacaoId,
        decisao: Decisao,
    ) -> Option<Comando> {
        let dono = self
            .aprovacoes_conhecidas
            .get(aprovacao)
            .cloned()
            .or_else(|| {
                self.threads.iter().find_map(|(tid, t)| {
                    t.turnos
                        .iter()
                        .flat_map(|turno| turno.aprovacoes.iter())
                        .any(|a| &a.id == aprovacao)
                        .then(|| tid.clone())
                })
            })?;
        let ja_decidida = {
            let t = self.threads.get(&dono)?;
            let aprov = t
                .turnos
                .iter()
                .flat_map(|turno| turno.aprovacoes.iter())
                .find(|a| &a.id == aprovacao)?;
            !matches!(
                aprov.estado,
                EstadoAprovacao::Pendente {
                    decisao_enviada: None
                }
            )
        };
        if ja_decidida {
            return None;
        }

        let comando = self.proximo_comando_id();
        if let Some(t) = self.threads.get_mut(&dono)
            && let Some(aprov) = buscar_aprovacao_mut(t, aprovacao)
        {
            aprov.estado = EstadoAprovacao::Pendente {
                decisao_enviada: Some((comando.clone(), decisao.clone())),
            };
        }
        self.decisoes_em_voo.insert(
            aprovacao.0.clone(),
            (aprovacao.clone(), comando.clone(), decisao.clone()),
        );
        Some(Comando::Decidir {
            comando,
            aprovacao: aprovacao.clone(),
            decisao,
        })
    }

    /// Comandos de decisão ainda sem confirmação do daemon, para reenvio
    /// idempotente após reconexão.
    #[must_use]
    pub fn comandos_decisao_pendentes(&self) -> Vec<Comando> {
        self.decisoes_em_voo
            .values()
            .map(|(aprovacao, comando, decisao)| Comando::Decidir {
                comando: comando.clone(),
                aprovacao: aprovacao.clone(),
                decisao: decisao.clone(),
            })
            .collect()
    }

    pub(crate) fn garantir_thread(&mut self, thread: &ThreadId) {
        if !self.threads.contains_key(thread) {
            let mut nova = EstadoThread::nova(thread.clone(), ProjetoId::padrao());
            if let Some(meta) = self.metadados_pendentes.remove(&thread.0) {
                aplicar_meta_em_thread(&mut nova, &meta);
            }
            self.ordem_threads.push(thread.clone());
            self.threads.insert(thread.clone(), nova);
        }
        if self.thread_ativa.is_none() && self.threads.get(thread).is_some_and(|t| !t.arquivada) {
            self.registrar_selecao_historico(thread);
            self.thread_ativa = Some(thread.clone());
        }
    }

    /// Remove projetos vazios duplicados e devolve todos os caminhos de projetos abertos.
    #[must_use]
    pub fn caminhos_projetos(&self) -> BTreeSet<PathBuf> {
        self.projetos
            .iter()
            .filter_map(|p| p.caminho.clone())
            .collect()
    }

    /// Id livre para uma **Thread** nova desta UI.
    fn novo_id_thread(&mut self) -> ThreadId {
        loop {
            self.contador_thread_local += 1;
            let candidato = ThreadId(format!(
                "{}-{}",
                self.prefixo_thread, self.contador_thread_local
            ));
            if !self.threads.contains_key(&candidato) {
                return candidato;
            }
        }
    }

    /// Comando que traz uma sessão feita fora do AGI como **Thread** nova na `pasta`; a
    /// Thread aparece quando o daemon publicar os eventos dela (casca.44).
    pub(crate) fn comando_importar(
        &mut self,
        pasta: PathBuf,
        agente: agi_protocolo::Agente,
        sessao: String,
        pedido: String,
        resposta: Option<String>,
        inicio_unix_s: Option<u64>,
    ) -> (ThreadId, Comando) {
        let thread = self.novo_id_thread();
        let comando = Comando::ImportarThread {
            comando: self.proximo_comando_id(),
            thread: thread.clone(),
            destino: agi_protocolo::Destino {
                pasta: Some(pasta),
                agente: Some(agente),
                ..agi_protocolo::Destino::default()
            },
            sessao,
            pedido,
            resposta,
            inicio_unix_s,
        };
        (thread, comando)
    }

    fn proximo_comando_id(&mut self) -> ComandoId {
        self.contador_comando += 1;
        ComandoId(format!(
            "{}-{}",
            self.prefixo_comando, self.contador_comando
        ))
    }
}

fn aplicar_meta_em_thread(t: &mut EstadoThread, meta: &MetadadosBarraThread) {
    t.concluida_na_barra = meta.concluida;
    t.arquivada = meta.arquivada;
    if let Some(titulo) = &meta.titulo {
        t.titulo = Some(titulo.clone());
    }
    t.adiada_ate_unix_s = meta.adiada_ate_unix_s;
}

/// Instante atual em segundos desde o epoch Unix.
#[must_use]
pub fn agora_unix_s() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// Formata tempo relativo compacto no estilo da barra lateral (`agora`, `4min`, `1h`, `2d`).
#[must_use]
pub fn formatar_tempo_relativo(timestamp_s: u64, agora_s: u64) -> String {
    let delta = agora_s.saturating_sub(timestamp_s);
    if delta < 60 {
        "agora".into()
    } else if delta < 3_600 {
        format!("{}min", delta / 60)
    } else if delta < 86_400 {
        format!("{}h", delta / 3_600)
    } else {
        format!("{}d", delta / 86_400)
    }
}

/// Formata duração decorrida para a seção `Trabalhando` (`12s`, `2min`, `1h`).
#[must_use]
pub fn formatar_duracao(inicio_s: u64, agora_s: u64) -> String {
    let delta = agora_s.saturating_sub(inicio_s);
    if delta < 60 {
        format!("{delta}s")
    } else if delta < 3_600 {
        format!("{}min", delta / 60)
    } else {
        format!("{}h", delta / 3_600)
    }
}

/// Distingue execuções da UI: Threads e comandos ficam no histórico do daemon,
/// e só o PID se repete entre execuções.
fn sessao_unica() -> String {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    format!("{nanos:x}-{:x}", std::process::id())
}

fn turno_ativo_ou_novo(thread: &mut EstadoThread) -> &mut TurnoUi {
    let precisa_novo = !thread
        .turnos
        .last()
        .is_some_and(|t| matches!(t.estado, EstadoTurno::EmAndamento { .. }));
    if precisa_novo {
        let anexos = thread.atribuir_envio();
        let pedido = thread.pedidos_aguardando_inicio.pop_front();
        let numero = thread.turnos.len() as u64 + 1;
        thread.turnos.push(TurnoUi {
            anexos,
            destino: None,
            esforco: None,
            inicio_unix_s: None,
            duracao_s: None,
            renovacao: None,
            modelo: None,
            uso: None,
            janela: None,
            cache: None,
            diff: String::new(),
            agente: None,
            numero,
            pedido,
            resposta: String::new(),
            aprovacoes: Vec::new(),
            estado: EstadoTurno::EmAndamento {
                interrupcao_solicitada: false,
            },
        });
    }
    // Acabamos de garantir que `thread.turnos` não está vazio.
    let ultimo = thread.turnos.len().saturating_sub(1);
    &mut thread.turnos[ultimo]
}

fn buscar_aprovacao_mut<'a>(
    thread: &'a mut EstadoThread,
    aprovacao: &AprovacaoId,
) -> Option<&'a mut AprovacaoUi> {
    thread
        .turnos
        .iter_mut()
        .flat_map(|t| t.aprovacoes.iter_mut())
        .find(|a| &a.id == aprovacao)
}

fn resumir_linha(texto: &str, limite: usize) -> String {
    let primeira = texto
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .unwrap_or(texto);
    let mut saida = String::new();
    for (idx, ch) in primeira.chars().enumerate() {
        if idx >= limite {
            saida.push('…');
            break;
        }
        saida.push(ch);
    }
    saida
}

#[cfg(test)]
mod testes {
    use super::*;

    fn ev(seq: u64, thread: &str, corpo: CorpoEvento) -> Evento {
        Evento {
            seq: Sequencia(seq),
            thread: ThreadId(thread.into()),
            corpo,
        }
    }

    #[test]
    fn retomada_do_haiku_respeita_fuso_e_reenvia_uma_vez() {
        let mut app = EstadoApp::new();
        let id = app.criar_thread_local(None);
        let destino = agi_protocolo::Destino {
            agente: Some(agi_protocolo::Agente::Claude),
            ..Default::default()
        };
        let modelo = Some("haiku".to_string());
        app.threads.get_mut(&id).unwrap().envio = Some(Comando::EnviarNoProjeto {
            comando: ComandoId("pedido".into()),
            thread: id.clone(),
            destino: destino.clone(),
            texto: "lembrar".into(),
            modelo: modelo.clone(),
            esforco: Some(agi_protocolo::Esforco::Low),
        });
        app.aplicar_evento(ev(
            1,
            &id.0,
            CorpoEvento::TurnoNoProjeto {
                esforco: Some(agi_protocolo::Esforco::Low),
                inicio_unix_s: Some(1_797_184_800),
                destino,
                modelo,
                pedido: "lembrar".into(),
            },
        ));
        app.aplicar_evento(ev(
            2,
            &id.0,
            CorpoEvento::TurnoFalhou {
                limite_ate: None,
                motivo: "You've hit your weekly limit · resets 9am (America/Sao_Paulo)".into(),
            },
        ));
        let ate = 1_797_249_600;
        assert_eq!(
            app.threads[&id].turnos[0].renovacao,
            Some((ate, "Renova amanhã às 9:00".into()))
        );
        assert!(app.proximo_em(&id, ate).is_none());
        app.threads.get_mut(&id).unwrap().retomar_em = Some(ate);
        assert!(app.proximo_em(&id, ate - 1).is_none());
        assert!(
            matches!(app.proximo_em(&id,ate),Some(Comando::EnviarNoProjeto{modelo:Some(m),texto,esforco:Some(agi_protocolo::Esforco::Low),..}) if m=="haiku" && texto=="lembrar")
        );
        assert!(app.proximo_em(&id, ate + 1).is_none());
    }

    fn pend(id: &str, ferramenta: &str) -> CorpoEvento {
        CorpoEvento::AprovacaoPendente {
            aprovacao: AprovacaoId(id.into()),
            ferramenta: ferramenta.into(),
            entrada: serde_json::json!({"file_path": "src/main.rs"}),
        }
    }

    #[test]
    fn streaming_e_conclusao_atualizam_turno_sem_duplicata() {
        let mut estado = EstadoApp::new();
        assert_eq!(
            estado.aplicar_evento(ev(1, "t1", CorpoEvento::TurnoIniciado)),
            ResultadoAplicacao::Aplicado
        );
        assert_eq!(
            estado.aplicar_evento(ev(
                2,
                "t1",
                CorpoEvento::TextoParcial {
                    texto: "Olá, ".into()
                }
            )),
            ResultadoAplicacao::Aplicado
        );
        // Evento repetido na reconexão deve ser ignorado.
        assert_eq!(
            estado.aplicar_evento(ev(
                2,
                "t1",
                CorpoEvento::TextoParcial {
                    texto: "Olá, ".into()
                }
            )),
            ResultadoAplicacao::Duplicado
        );
        assert_eq!(
            estado.aplicar_evento(ev(
                3,
                "t1",
                CorpoEvento::TextoParcial {
                    texto: "mundo!".into()
                }
            )),
            ResultadoAplicacao::Aplicado
        );

        let thread = estado.threads.get(&ThreadId("t1".into())).expect("thread");
        assert!(thread.turno_em_andamento());
        assert_eq!(thread.turnos[0].resposta, "Olá, mundo!");

        // Lacuna detectada quando seq pula 4 -> 5.
        assert_eq!(
            estado.aplicar_evento(ev(5, "t1", CorpoEvento::TurnoConcluido)),
            ResultadoAplicacao::Lacuna {
                esperada: Sequencia(4),
                recebida: Sequencia(5),
            }
        );
        assert_eq!(estado.ultima_seq, Sequencia(3));

        assert_eq!(
            estado.aplicar_evento(ev(4, "t1", CorpoEvento::TurnoConcluido)),
            ResultadoAplicacao::Aplicado
        );
        let thread = estado.threads.get(&ThreadId("t1".into())).expect("thread");
        assert!(!thread.turno_em_andamento());
        assert_eq!(thread.situacao(), SituacaoThread::Concluida);
    }

    #[test]
    fn aprovacao_unica_bloqueia_clique_duplo_e_reenvia_em_voo_na_reconexao() {
        let mut estado = EstadoApp::new();
        estado.aplicar_evento(ev(1, "t1", CorpoEvento::TurnoIniciado));
        estado.aplicar_evento(ev(2, "t1", pend("a1", "Write")));
        // Mesmo que o protocolo entregue outro seq com mesmo AprovacaoId, UI mantém única.
        estado.aplicar_evento(ev(3, "t1", pend("a1", "Write")));

        let t1 = estado.threads.get(&ThreadId("t1".into())).expect("t1");
        assert_eq!(t1.total_aprovacoes_pendentes(), 1);
        assert_eq!(t1.situacao(), SituacaoThread::AguardandoAprovacao);

        let cmd = estado
            .preparar_decisao(&AprovacaoId("a1".into()), Decisao::Aprovar)
            .expect("primeira decisão");
        // Segundo clique na mesma aprovação é bloqueado.
        assert!(
            estado
                .preparar_decisao(&AprovacaoId("a1".into()), Decisao::Recusar)
                .is_none()
        );
        // Enquanto o daemon não confirmar, fica na fila de reenvio idempotente.
        let pendentes = estado.comandos_decisao_pendentes();
        assert_eq!(pendentes.len(), 1);
        assert!(matches!(
            (&cmd, &pendentes[0]),
            (
                Comando::Decidir { comando: c1, .. },
                Comando::Decidir { comando: c2, .. }
            ) if c1 == c2
        ));

        let Comando::Decidir {
            comando: cmd_id, ..
        } = cmd
        else {
            panic!("esperado Decidir");
        };
        estado.aplicar_evento(ev(
            4,
            "t1",
            CorpoEvento::AprovacaoDecidida {
                aprovacao: AprovacaoId("a1".into()),
                comando: cmd_id,
                decisao: Decisao::Aprovar,
            },
        ));
        assert_eq!(estado.comandos_decisao_pendentes(), vec![]);
        let t1 = estado.threads.get(&ThreadId("t1".into())).expect("t1");
        assert_eq!(t1.total_aprovacoes_pendentes(), 0);
    }

    #[test]
    fn envio_pedido_e_interrupcao_respeitam_estado_do_turno() {
        let mut estado = EstadoApp::new();
        assert!(estado.preparar_envio_pedido(None, "   \n  ").is_none());

        let cmd = estado
            .preparar_envio_pedido(None, "Explique o módulo")
            .expect("envia pedido");
        let tid = match &cmd {
            Comando::EnviarPedido { thread, texto, .. } => {
                assert_eq!(texto, "Explique o módulo");
                thread.clone()
            }
            _ => panic!("esperado EnviarPedido"),
        };

        estado.aplicar_evento(ev(1, &tid.0, CorpoEvento::TurnoIniciado));
        // Com Turno ativo, o novo pedido espera na fila.
        assert!(
            estado
                .preparar_envio_pedido(Some(tid.clone()), "Outro")
                .is_none()
        );
        assert!(estado.preparar_interrupcao(&tid).is_some());
        assert!(estado.preparar_interrupcao(&tid).is_none());

        estado.aplicar_evento(ev(2, &tid.0, CorpoEvento::TurnoInterrompido));
        let t = estado.threads.get(&tid).expect("thread");
        assert_eq!(t.turnos[0].pedido.as_deref(), Some("Explique o módulo"));
        assert_eq!(t.situacao(), SituacaoThread::Interrompida);
        assert!(t.fila_pausada);
        assert_eq!(t.fila[0].texto, "Outro");
        let t = estado.threads.get_mut(&tid).expect("thread");
        t.fila.clear();
        t.fila_pausada = false;
        assert!(
            estado
                .preparar_envio_pedido(Some(tid), "Agora vai")
                .is_some()
        );
    }

    #[test]
    fn multiplas_threads_projetos_busca_e_filtros() {
        let mut estado = EstadoApp::new();
        estado.registrar_projeto(ProjetoResumo {
            id: ProjetoId("backend".into()),
            nome: "Backend".into(),
            caminho: None,
        });
        estado.aplicar_evento(ev(1, "t1", CorpoEvento::TurnoIniciado));
        estado.aplicar_evento(ev(2, "t1", pend("a1", "Bash")));
        estado.aplicar_evento(ev(
            3,
            "t2",
            CorpoEvento::TurnoFalhou {
                limite_ate: None,
                motivo: "erro no compilador".into(),
            },
        ));
        estado.associar_thread_projeto(&ThreadId("t2".into()), ProjetoId("backend".into()));

        assert_eq!(estado.contar_por_filtro(FiltroEstado::Todas), 2);
        assert_eq!(
            estado.contar_por_filtro(FiltroEstado::AguardandoAprovacao),
            1
        );
        assert_eq!(estado.contar_por_filtro(FiltroEstado::Falhou), 1);

        estado.filtro_estado = FiltroEstado::AguardandoAprovacao;
        assert_eq!(estado.threads_filtradas(), vec![ThreadId("t1".into())]);

        estado.filtro_estado = FiltroEstado::Todas;
        estado.busca = "Backend".into();
        assert_eq!(estado.threads_filtradas(), vec![ThreadId("t2".into())]);

        estado.busca.clear();
        assert_eq!(estado.thread_ativa, Some(ThreadId("t1".into())));
        assert_eq!(estado.navegar_thread(1), Some(ThreadId("t2".into())));
        assert_eq!(estado.navegar_thread(1), Some(ThreadId("t1".into())));
    }

    #[test]
    fn historico_voltar_avancar_prateleiras_e_uso_da_barra_lateral() {
        let mut estado = EstadoApp::new();
        let proj = estado.incluir_pasta(PathBuf::from("/tmp/meu-app"));
        assert_eq!(estado.nome_curto_projeto(&proj), "meu-app");
        assert_eq!(estado.nome_curto_projeto(&ProjetoId::padrao()), "local");

        estado.aplicar_evento(ev(1, "t1", CorpoEvento::TurnoIniciado));
        estado.aplicar_evento(ev(2, "t1", CorpoEvento::TurnoConcluido));
        estado.aplicar_evento(ev(
            3,
            "t1",
            CorpoEvento::Uso {
                entrada: 120,
                saida: 45,
                janela: None,
                cache: None,
            },
        ));
        estado.aplicar_evento(ev(4, "t2", CorpoEvento::TurnoIniciado));
        estado.aplicar_evento(ev(5, "t3", CorpoEvento::TurnoConcluido));
        estado.associar_thread_projeto(&ThreadId("t3".into()), proj.clone());

        assert!(estado.selecionar_thread(&ThreadId("t2".into())));
        assert!(estado.selecionar_thread(&ThreadId("t3".into())));
        assert!(estado.pode_voltar());
        assert!(!estado.pode_avancar());
        assert_eq!(estado.voltar_thread(), Some(ThreadId("t2".into())));
        assert!(estado.pode_avancar());
        assert_eq!(estado.avancar_thread(), Some(ThreadId("t3".into())));

        // t2 está trabalhando, t1 e t3 na entrada.
        let agora = agora_unix_s();
        assert_eq!(estado.threads_trabalhando().len(), 1);
        assert_eq!(estado.threads_trabalhando()[0].id, ThreadId("t2".into()));
        assert_eq!(estado.threads_entrada(agora).len(), 2);

        // Concluir t1 move para Concluídas; renomear atualiza título.
        estado.renomear_thread(&ThreadId("t1".into()), "  Revisar PR  ");
        assert_eq!(
            estado
                .threads
                .get(&ThreadId("t1".into()))
                .expect("t1")
                .titulo_exibido(),
            "Revisar PR"
        );
        estado.concluir_thread(&ThreadId("t1".into()));
        assert_eq!(estado.threads_concluidas().len(), 1);
        assert_eq!(estado.threads_entrada(agora).len(), 1);

        // Adiar t3 move para Adiadas até expirar; reabrir devolve à entrada.
        estado.adiar_thread(&ThreadId("t3".into()), 3600);
        assert_eq!(estado.threads_adiadas(agora).len(), 1);
        assert_eq!(estado.threads_entrada(agora).len(), 0);
        estado.reabrir_thread(&ThreadId("t3".into()));
        assert_eq!(estado.threads_entrada(agora).len(), 1);

        // Filtro por projeto isola t3.
        estado.filtro_projeto = Some(proj);
        assert_eq!(estado.threads_filtradas(), vec![ThreadId("t3".into())]);
        estado.filtro_projeto = None;

        // Arquivar t3 oculta e troca seleção.
        estado.arquivar_thread(&ThreadId("t3".into()));
        assert_eq!(estado.threads_entrada(agora).len(), 0);

        // Resumo de uso agrega tokens.
        let uso = estado.resumo_uso();
        assert_eq!(uso.entrada_total, 120);
        assert_eq!(uso.saida_total, 45);
        assert_eq!(uso.turnos_com_uso, 1);

        // Formatação de tempo relativo e duração.
        assert_eq!(formatar_tempo_relativo(100, 120), "agora");
        assert_eq!(formatar_tempo_relativo(100, 400), "5min");
        assert_eq!(formatar_tempo_relativo(100, 7300), "2h");
        assert_eq!(formatar_tempo_relativo(100, 200_000), "2d");
        assert_eq!(formatar_duracao(100, 148), "48s");
        assert_eq!(formatar_duracao(100, 280), "3min");
        assert_eq!(formatar_duracao(100, 7300), "2h");
    }
}

#[test]
fn projeto_e_agente_acompanham_o_pedido() {
    let mut app = EstadoApp::new();
    let id = app.abrir_projeto("/tmp".into());
    app.threads
        .get_mut(&id)
        .unwrap_or_else(|| unreachable!())
        .agente = Some(agi_protocolo::Agente::Codex);
    let cmd = app.preparar_envio_pedido(Some(id), "teste");
    assert!(
        matches!(cmd, Some(Comando::EnviarNoProjeto { destino: d, .. }) if d.pasta == Some("/tmp".into()) && d.agente == Some(agi_protocolo::Agente::Codex))
    );
}
