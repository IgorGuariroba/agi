//! Estado puro da interface (M1.5, M1.6 e estrutura M2.1).
//!
//! Mantém o modelo de **Projetos**, **Threads**, **Turnos**, **Aprovações
//! pendentes** e deduplicação por [`Sequencia`] sem depender do `egui`, o que
//! facilita testes determinísticos de estado e reconexão.

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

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
    pub uso: Option<(u64, u64)>,
    pub diff: String,
    pub agente: Option<agi_protocolo::Agente>,
    pub numero: u64,
    pub pedido: Option<String>,
    pub resposta: String,
    pub aprovacoes: Vec<AprovacaoUi>,
    pub estado: EstadoTurno,
}

/// Pedido local ainda editável, com as opções escolhidas no envio.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct PedidoNaFila {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub imagens: Vec<agi_protocolo::Imagem>,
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
            imagens: Vec::new(),
            destino: None,
            texto,
            modelo,
            esforco,
        }
    }

    /// Conteúdo de um comando de envio; `None` para os demais comandos.
    pub(crate) fn do_comando(comando: &Comando) -> Option<Self> {
        match comando {
            Comando::EnviarPedido { texto, .. } => Some(Self::novo(texto.clone(), None, None)),
            Comando::EnviarComImagens {
                texto,
                imagens,
                modelo,
                esforco,
                destino,
                ..
            } => Some(Self {
                imagens: imagens.clone(),
                destino: destino.clone(),
                ..Self::novo(texto.clone(), modelo.clone(), *esforco)
            }),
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
        | Comando::EnviarComImagens {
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
    pub modelo: String,
    pub esforco: Option<agi_protocolo::Esforco>,
    pub perfil: agi_protocolo::PerfilPermissao,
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
    pub imagens: Vec<agi_protocolo::Imagem>,
    pub ultima_atividade_seq: Sequencia,
}

impl EstadoThread {
    /// Associa o envio em voo ao **Turno** que será criado em seguida.
    fn atribuir_envio(&mut self) {
        const RECENTES: usize = 16;
        if let Some(comando) = self.envio.take() {
            self.envios_atribuidos
                .push_back((comando, self.turnos.len()));
            if self.envios_atribuidos.len() > RECENTES {
                self.envios_atribuidos.pop_front();
            }
        }
    }

    fn nova(id: ThreadId, projeto: ProjetoId) -> Self {
        Self {
            id,
            projeto,
            titulo: None,
            modelo: String::new(),
            esforco: None,
            perfil: agi_protocolo::PerfilPermissao::default(),
            agente: None,
            turnos: Vec::new(),
            fila: VecDeque::new(),
            fila_pausada: false,
            envio: None,
            envios_atribuidos: VecDeque::new(),
            pedidos_aguardando_inicio: VecDeque::new(),
            rascunho: String::new(),
            imagens: Vec::new(),
            ultima_atividade_seq: Sequencia(0),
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

/// Estado agregado da aplicação na UI.
#[derive(Debug)]
pub struct EstadoApp {
    pub ultima_seq: Sequencia,
    pub conexao: EstadoConexao,
    pub avisos: VecDeque<String>,
    pub projetos: Vec<ProjetoResumo>,
    pub ordem_threads: Vec<ThreadId>,
    pub threads: HashMap<ThreadId, EstadoThread>,
    pub thread_ativa: Option<ThreadId>,
    pub busca: String,
    pub filtro_estado: FiltroEstado,
    pub rascunho_inicial: String,
    pub imagens_iniciais: Vec<agi_protocolo::Imagem>,
    pub favoritos: Vec<(Option<agi_protocolo::Agente>, String)>,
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
            ultima_seq: Sequencia(0),
            conexao: EstadoConexao::Conectando,
            avisos: VecDeque::new(),
            projetos: vec![projeto_padrao],
            ordem_threads: Vec::new(),
            threads: HashMap::new(),
            thread_ativa: None,
            busca: String::new(),
            filtro_estado: FiltroEstado::Todas,
            rascunho_inicial: String::new(),
            imagens_iniciais: Vec::new(),
            favoritos: Vec::new(),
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

    /// Cria uma **Thread** local na barra lateral e a seleciona imediatamente.
    pub fn criar_thread_local(&mut self, projeto: Option<ProjetoId>) -> ThreadId {
        let projeto_id = projeto.unwrap_or_else(ProjetoId::padrao);
        if !self.projetos.iter().any(|p| p.id == projeto_id) {
            let nome = projeto_id.0.clone();
            self.projetos.push(ProjetoResumo {
                id: projeto_id.clone(),
                nome,
                caminho: None,
            });
        }
        let id = loop {
            self.contador_thread_local += 1;
            let candidato = ThreadId(format!(
                "{}-{}",
                self.prefixo_thread, self.contador_thread_local
            ));
            if !self.threads.contains_key(&candidato) {
                break candidato;
            }
        };
        let mut nova = EstadoThread::nova(id.clone(), projeto_id);
        if self.thread_ativa.is_none() {
            nova.imagens = std::mem::take(&mut self.imagens_iniciais);
            nova.modelo = std::mem::take(&mut self.modelo);
            nova.esforco = self.esforco.take();
            nova.rascunho = std::mem::take(&mut self.rascunho_inicial);
        }
        self.ordem_threads.push(id.clone());
        self.threads.insert(id.clone(), nova);
        self.thread_ativa = Some(id.clone());
        id
    }

    /// Seleciona uma **Thread** existente como ativa.
    pub fn selecionar_thread(&mut self, thread: &ThreadId) -> bool {
        if self.threads.contains_key(thread) {
            self.thread_ativa = Some(thread.clone());
            true
        } else {
            false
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
        self.thread_ativa = Some(escolhido.clone());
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

    /// Ids das **Threads** visíveis considerando busca textual e filtro de estado.
    #[must_use]
    pub fn threads_filtradas(&self) -> Vec<ThreadId> {
        let consulta = self.busca.trim().to_lowercase();
        self.ordem_threads
            .iter()
            .filter(|id| {
                self.threads.get(*id).is_some_and(|t| {
                    let nome_projeto = self.nome_projeto(&t.projeto);
                    self.filtro_estado.aceita(t.situacao())
                        && t.corresponde_busca(&consulta, nome_projeto)
                })
            })
            .cloned()
            .collect()
    }

    /// Agrupa as **Threads** visíveis por **Projeto**, mantendo a ordem cadastrada.
    #[must_use]
    pub fn threads_por_projeto(&self) -> Vec<(&ProjetoResumo, Vec<&EstadoThread>)> {
        let consulta = self.busca.trim().to_lowercase();
        self.projetos
            .iter()
            .filter_map(|projeto| {
                let lista: Vec<&EstadoThread> = self
                    .ordem_threads
                    .iter()
                    .filter_map(|id| self.threads.get(id))
                    .filter(|t| {
                        t.projeto == projeto.id
                            && self.filtro_estado.aceita(t.situacao())
                            && t.corresponde_busca(&consulta, &projeto.nome)
                    })
                    .collect();
                if lista.is_empty() && !consulta.is_empty() {
                    None
                } else {
                    Some((projeto, lista))
                }
            })
            .collect()
    }

    /// Conta quantas **Threads** (sem filtro de estado) caem em cada filtro.
    #[must_use]
    pub fn contar_por_filtro(&self, filtro: FiltroEstado) -> usize {
        self.ordem_threads
            .iter()
            .filter_map(|id| self.threads.get(id))
            .filter(|t| filtro.aceita(t.situacao()))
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
        if let Some(t) = self.threads.get_mut(&thread_id) {
            t.ultima_atividade_seq = evento.seq;
        }
        self.aplicar_corpo_evento(thread_id, evento.corpo);
        ResultadoAplicacao::Aplicado
    }

    pub fn abrir_projeto(&mut self, pasta: PathBuf) -> ThreadId {
        let projeto = self.incluir_pasta(pasta);
        self.busca.clear();
        self.filtro_estado = FiltroEstado::Todas;
        self.criar_thread_local(Some(projeto))
    }

    pub(crate) fn incluir_pasta(&mut self, pasta: PathBuf) -> ProjetoId {
        let nome = pasta.display().to_string();
        let id = ProjetoId(nome.clone());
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
    fn iniciar_turno(&mut self, id: &ThreadId, dados: Option<(agi_protocolo::Destino, String)>) {
        if let Some(pasta) = dados.as_ref().and_then(|(d, _)| d.pasta.clone()) {
            let projeto = self.incluir_pasta(pasta);
            self.associar_thread_projeto(id, projeto);
        }
        if let Some(t) = self.threads.get_mut(id) {
            t.atribuir_envio();
            let local = t.pedidos_aguardando_inicio.pop_front();
            let agente = dados.as_ref().and_then(|(d, _)| d.agente);
            if dados.is_some() {
                t.agente = agente;
            }
            t.turnos.push(TurnoUi {
                uso: None,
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
    fn aplicar_corpo_evento(&mut self, thread_id: ThreadId, corpo: CorpoEvento) {
        match corpo {
            CorpoEvento::TurnoNoProjeto { destino, pedido } => {
                self.iniciar_turno(&thread_id, Some((destino, pedido)));
            }
            CorpoEvento::TurnoIniciado => self.iniciar_turno(&thread_id, None),
            CorpoEvento::Uso { entrada, saida } => {
                if let Some(turno) = self.ultimo_turno(&thread_id) {
                    turno.uso = Some((entrada, saida));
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
                if self.aprovacoes_conhecidas.contains_key(&aprovacao) {
                    return;
                }
                self.aprovacoes_conhecidas
                    .insert(aprovacao.clone(), thread_id.clone());
                let decisao_enviada = self
                    .decisoes_em_voo
                    .get(&aprovacao.0)
                    .map(|(_, cmd, dec)| (cmd.clone(), *dec));
                if let Some(t) = self.threads.get_mut(&thread_id) {
                    let turno = turno_ativo_ou_novo(t);
                    turno.aprovacoes.push(AprovacaoUi {
                        id: aprovacao,
                        ferramenta,
                        entrada,
                        estado: EstadoAprovacao::Pendente { decisao_enviada },
                    });
                }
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
                    let turno = turno_ativo_ou_novo(t);
                    turno.estado = EstadoTurno::Concluido;
                }
            }
            CorpoEvento::TurnoInterrompido => {
                if let Some(t) = self.threads.get_mut(&thread_id) {
                    let turno = turno_ativo_ou_novo(t);
                    turno.estado = EstadoTurno::Interrompido;
                    t.fila_pausada = !t.fila.is_empty();
                }
            }
            CorpoEvento::TurnoFalhou { motivo } => {
                if let Some(t) = self.threads.get_mut(&thread_id) {
                    let turno = turno_ativo_ou_novo(t);
                    turno.estado = EstadoTurno::Falhou { motivo };
                    t.fila_pausada = !t.fila.is_empty();
                }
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
        let texto_limpo = texto.trim();
        if texto_limpo.is_empty()
            && thread.as_ref().or(self.thread_ativa.as_ref()).map_or_else(
                || self.imagens_iniciais.is_empty(),
                |id| self.threads.get(id).is_none_or(|t| t.imagens.is_empty()),
            )
        {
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
        let pasta = self
            .projetos
            .iter()
            .find(|p| p.id == t.projeto)
            .and_then(|p| p.caminho.clone());
        let mut pedido = PedidoNaFila::novo(texto_limpo.to_owned(), modelo, esforco);
        if pasta.is_some()
            || t.agente.is_some()
            || t.perfil != agi_protocolo::PerfilPermissao::default()
        {
            pedido.destino = Some(agi_protocolo::Destino {
                pasta,
                perfil: t.perfil,
                agente: t.agente,
            });
        }
        pedido.imagens = std::mem::take(&mut t.imagens);
        t.fila.push_back(pedido);
        t.rascunho.clear();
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
        let t = self.threads.get_mut(id)?;
        if t.turno_em_andamento() || t.fila_pausada || !t.pedidos_aguardando_inicio.is_empty() {
            return None;
        }
        if t.fila.front()?.texto.trim().is_empty() && t.fila.front()?.imagens.is_empty() {
            // Pausa à vista do usuário, em vez de travar os pedidos de trás.
            t.fila_pausada = true;
            return None;
        }
        let PedidoNaFila {
            imagens,
            destino,
            texto,
            modelo,
            esforco,
            ..
        } = t.fila.pop_front()?;
        let texto_limpo = texto.trim();
        t.pedidos_aguardando_inicio
            .push_back(texto_limpo.to_owned());
        let thread_id = id.clone();
        let comando = self.proximo_comando_id();
        if !imagens.is_empty() {
            Some(Comando::EnviarComImagens {
                comando,
                thread: thread_id,
                texto: texto_limpo.to_owned(),
                imagens,
                modelo,
                esforco,
                destino,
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
                decisao_enviada: Some((comando.clone(), decisao)),
            };
        }
        self.decisoes_em_voo.insert(
            aprovacao.0.clone(),
            (aprovacao.clone(), comando.clone(), decisao),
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
                decisao: *decisao,
            })
            .collect()
    }

    pub(crate) fn garantir_thread(&mut self, thread: &ThreadId) {
        if !self.threads.contains_key(thread) {
            self.ordem_threads.push(thread.clone());
            self.threads.insert(
                thread.clone(),
                EstadoThread::nova(thread.clone(), ProjetoId::padrao()),
            );
        }
        if self.thread_ativa.is_none() {
            self.thread_ativa = Some(thread.clone());
        }
    }

    fn proximo_comando_id(&mut self) -> ComandoId {
        self.contador_comando += 1;
        ComandoId(format!(
            "{}-{}",
            self.prefixo_comando, self.contador_comando
        ))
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
        thread.atribuir_envio();
        let pedido = thread.pedidos_aguardando_inicio.pop_front();
        let numero = thread.turnos.len() as u64 + 1;
        thread.turnos.push(TurnoUi {
            uso: None,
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
