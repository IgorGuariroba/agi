//! Diálogo "Adicionar Provedor" (casca.37–53), aberto por "Explorar" na primeira tela.
//!
//! Passo 1 ("Provedor"): Provedores nativos em grade, "Mais Provedores", o Registro ACP
//! (baixado em segundo plano) e "Comando ACP local". Passo 2 ("Identidade") e passo 3
//! ("Configuração"/"Sign in") gravam a instância em `agentes.json` ao concluir.

mod instalacao;
pub use instalacao::InstaladorFalso;
mod desfoque;
mod instancia;

use std::collections::BTreeMap;
use std::collections::HashMap;
use std::fmt::Debug;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use eframe::egui;
use egui::{Color32, CornerRadius, Pos2, Rect, Sense, Stroke, StrokeKind, UiBuilder, vec2};
use serde::Deserialize;

use super::super::agentes::{self, Instancia};
use super::super::lucide::Icone;
use super::{
    BORDA, BOTAO, BOTAO_HOVER, FRACO, PRIMARIA, TEXTO, botao, botao_de_largura, fonte,
    icone_do_agente, imagem, medir,
};
use instalacao::{Binario, Distribuicao, Instalador, Sistema};
use instancia::{ACP, CODEX, Driver};

/// Vermelho da régua para erros do diálogo (validação e instalação).
const ERRO: Color32 = Color32::from_rgb(0xfb, 0x41, 0x4a);

/// Endereço do Registro ACP (catálogo de Agentes).
/// Respiro no topo de cada linha do Registro; a área da lista sobe o mesmo tanto (régua).
const RESPIRO_REGISTRO: f32 = 3.5;
const URL_REGISTRO: &str = "https://cdn.agentclientprotocol.com/registry/v1/latest/registry.json";
/// Ids do Registro que já são Provedores nativos: não entram na lista.
const NATIVOS_NO_REGISTRO: [&str; 8] = [
    "antigravity-acp",
    "claude-acp",
    "codex-acp",
    "cursor",
    "grok-build",
    "opencode",
    "opencode-v2",
    "pi-acp",
];
/// Provedores nativos na grade (a ordem da régua) e os de "Mais Provedores".
const PRINCIPAIS: [&str; 7] = [
    "Codex",
    "Claude",
    "Grok Build",
    "OpenCode",
    "Antigravity",
    "Muse Code",
    "Pi",
];
const EXTRAS: [(&str, Option<&str>); 2] = [("fx", None), ("Kiro", Some("Acesso antecipado"))];

const LARGURA: f32 = 768.;
const ALTURA: f32 = 868.;
/// Passo 1 com a grade recolhida ("Mostrar mais"): a régua encolhe o diálogo e o centraliza.
const ALTURA_RECOLHIDA: f32 = 517.5;
/// Padding horizontal do diálogo (24 px) mais a borda (1 px).
const MARGEM: f32 = 25.;
const CARTAO_LARGURA: f32 = 353.;
const CARTAO_ALTURA: f32 = 44.;
const PASSO_ALTURA: f32 = 36.;
const RODAPE_ALTURA: f32 = 28.;
const RODAPE_BASE: f32 = 17.;
const CARTAO_GAP: f32 = 12.;
/// A régua rola 53 px ao abrir "Inserir manualmente" ou "Comando ACP local" (casca.52/53).
const ROLAGEM_DO_FORMULARIO: f32 = 53.;
/// Polegar da barra de rolagem do diálogo (cinza escuro, como na régua).
const POLEGAO: Color32 = Color32::from_gray(96);

/// Fonte do Registro ACP: a rede em produção, JSON fixo nos testes.
pub(super) trait FonteRegistro: Send + Sync + Debug {
    fn json(&self) -> Result<String, String>;
    /// Bytes do SVG do logo (`icon` do Registro).
    fn icone(&self, url: &str) -> Result<Vec<u8>, String>;
}

/// Baixa `url` pela rede (catálogo e logos).
fn baixar(url: &str) -> Result<Vec<u8>, String> {
    let agente = ureq::Agent::new_with_config(
        ureq::config::Config::builder()
            .timeout_global(Some(Duration::from_secs(20)))
            .build(),
    );
    let mut resposta = agente.get(url).call().map_err(|e| e.to_string())?;
    resposta.body_mut().read_to_vec().map_err(|e| e.to_string())
}

/// Lê o catálogo de `URL_REGISTRO` pela rede.
#[derive(Debug)]
pub(super) struct Cdn;

impl FonteRegistro for Cdn {
    fn json(&self) -> Result<String, String> {
        String::from_utf8(baixar(URL_REGISTRO)?).map_err(|e| e.to_string())
    }

    fn icone(&self, url: &str) -> Result<Vec<u8>, String> {
        baixar(url)
    }
}

/// JSON e, opcionalmente, um SVG para todo logo: para os testes.
#[derive(Debug)]
pub(super) struct Fixo(pub(super) String, pub(super) Option<Vec<u8>>);

impl FonteRegistro for Fixo {
    fn json(&self) -> Result<String, String> {
        Ok(self.0.clone())
    }

    fn icone(&self, _url: &str) -> Result<Vec<u8>, String> {
        self.1.clone().ok_or_else(|| "sem logo fixo".to_owned())
    }
}

#[derive(Deserialize)]
struct Catalogo {
    agents: Vec<Registrado>,
}

#[derive(Deserialize)]
struct Registrado {
    id: String,
    name: String,
    #[serde(default)]
    version: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    distribution: Option<Distribuicao>,
    #[serde(default)]
    website: Option<String>,
    #[serde(default)]
    repository: Option<String>,
    #[serde(default)]
    icon: Option<String>,
}

/// Agente do Registro ACP que ainda não é Provedor nativo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Entrada {
    id: String,
    nome: String,
    versao: String,
    descricao: String,
    /// Site ("Sobre"); o repositório se não houver site.
    link: Option<String>,
    /// Como instalar (npx, uvx ou binary); `None` se o Registro não diz.
    distribuicao: Option<Distribuicao>,
    /// Site do Agente ("Docs") e repositório ("Source"), como o Registro traz.
    docs: Option<String>,
    codigo: Option<String>,
    /// URL do SVG do logo, se o Registro trouxer.
    icone: Option<String>,
}

/// Lista os compatíveis do catálogo JSON, na ordem do Registro.
fn compativeis(json: &str) -> Result<Vec<Entrada>, String> {
    let catalogo: Catalogo = serde_json::from_str(json).map_err(|e| e.to_string())?;
    Ok(catalogo
        .agents
        .into_iter()
        .filter(|a| !NATIVOS_NO_REGISTRO.contains(&a.id.as_str()))
        .map(|a| {
            let docs = a.website.clone().filter(|s| !s.is_empty());
            let codigo = a.repository.clone().filter(|s| !s.is_empty());
            let link = a
                .website
                .filter(|s| !s.is_empty())
                .or(a.repository)
                .filter(|s| !s.is_empty());
            Entrada {
                id: a.id,
                nome: a.name,
                versao: a.version,
                descricao: a.description,
                link,
                distribuicao: a.distribution,
                docs,
                codigo,
                icone: a.icon.filter(|s| !s.is_empty()),
            }
        })
        .collect())
}

/// Busca sem diferenciar maiúsculas em nome e descrição.
fn filtrar<'a>(lista: &'a [Entrada], busca: &str) -> Vec<&'a Entrada> {
    let busca = busca.trim().to_lowercase();
    lista
        .iter()
        .filter(|e| {
            busca.is_empty()
                || e.nome.to_lowercase().contains(&busca)
                || e.descricao.to_lowercase().contains(&busca)
        })
        .collect()
}

#[derive(Debug, Default)]
enum Registro {
    #[default]
    Nao,
    Carregando,
    Pronto(Vec<Entrada>),
    Falhou,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Etapa {
    Provedor,
    Identidade,
    Configuracao,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Selecao {
    Provedor(&'static str),
    Registro(String),
    /// Lista do Registro sem agente marcado ("Search registry" volta sem seleção, casca.53).
    Nenhuma,
}

/// Campo de texto do passo 3: `chave` vai para `config`; `rotulo`, `ajuda` e `dica` são a régua.
#[derive(Debug, Clone)]
struct Campo {
    chave: &'static str,
    rotulo: &'static str,
    ajuda: &'static str,
    dica: &'static str,
    valor: String,
}

/// Campos de configuração de cada driver (casca.48 e casca.49).
fn campos_do(driver: Driver) -> Vec<Campo> {
    let campo = |chave, rotulo, ajuda, dica| Campo {
        chave,
        rotulo,
        ajuda,
        dica,
        valor: String::new(),
    };
    match driver.id {
        "pi" => vec![
            campo(
                "binaryPath",
                "Caminho do binário",
                "Caminho do binário do agente Pi.",
                "pi",
            ),
            campo(
                "launchArgs",
                "Argumentos de inicialização",
                "Argumentos extras da CLI passados a pi --mode rpc ao iniciar a sessão.",
                "",
            ),
        ],
        "codex" => vec![
            campo(
                "binaryPath",
                "Caminho do binário",
                "Caminho do binário do Codex usado por esta instância.",
                "codex",
            ),
            campo(
                "codexHome",
                "Caminho do CODEX_HOME",
                "Pasta de configuração do Codex personalizada.",
                "~/.codex",
            ),
            campo(
                "shadowHome",
                "Caminho do home de sombra",
                "Home do Codex de uma conta específica. Mantém o auth.json separado e compartilha o estado do CODEX_HOME.",
                "~/.codex-t3/personal",
            ),
            campo(
                "launchArgs",
                "Argumentos de inicialização",
                "Argumentos extras da CLI passados a codex app-server ao iniciar a sessão.",
                "",
            ),
        ],
        _ => Vec::new(),
    }
}

/// Instalação de um Agente do Registro em segundo plano.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Agente {
    id: String,
    nome: String,
    versao: String,
    /// `npx`, `binary` ou `uvx`.
    distribuicao: &'static str,
    /// Executável que a instância usa (o instalado, ou o substituto informado).
    executavel: String,
    argumentos: Vec<String>,
    autenticacao: Option<String>,
    docs: Option<String>,
    codigo: Option<String>,
}

/// Estado da instalação: o quadro lê; a thread escreve.
#[derive(Debug, Default)]
enum Operacao {
    #[default]
    Nenhuma,
    /// Nome do Agente e se é download de binário ("Baixando") ou npm ("Preparando").
    Instalando(String, bool),
    Pronta(Agente, AposInstalacao),
    Falhou(String),
}

/// O destino é decidido antes de iniciar a tarefa, mesmo se ela terminar imediatamente.
#[derive(Debug, Clone, Copy)]
enum AposInstalacao {
    Identidade,
    Gravar,
}

/// Como instalar um Agente: `npx` (npm), `binary` (download) ou `uvx` (sem instalar).
enum Plano {
    Npx(String),
    Binario(Binario),
    Uvx(String),
}

/// Substitutos informados em "Inserir manualmente".
#[derive(Debug, Default, Clone)]
struct Sobrescritas {
    executavel: Option<String>,
    autenticacao: Option<String>,
}

/// Instância em criação: do passo 1 ao 3.
#[derive(Debug, Default)]
struct Novo {
    driver: Option<Driver>,
    /// Codex "Configurar manual" grava `setupMode: existing`.
    configurar_manual: bool,
    campos: Vec<Campo>,
    /// Agente do Registro (passos 2 e 3 do fluxo "Adicionar" do Registro).
    agente: Option<Agente>,
    /// "Inserir manualmente" (casca.53): agente encontrado pelo ID, ainda não instalado. A
    /// instalação só começa ao concluir o assistente.
    pendente: Option<Entrada>,
    sobrescritas: Sobrescritas,
    /// "Comando ACP local".
    comando_local: bool,
    executavel: String,
    argumentos: Vec<String>,
    variaveis: Vec<[String; 2]>,
    /// Já gravada em `agentes.json` (passo 2 do Registro): não conta como ID repetido.
    gravada: bool,
}

/// Cores de destaque oferecidas no passo 2 (seletor).
const CORES: [(&str, Color32); 6] = [
    ("#346bf1", Color32::from_rgb(0x34, 0x6b, 0xf1)),
    ("#00d492", Color32::from_rgb(0x00, 0xd4, 0x92)),
    ("#fb414a", Color32::from_rgb(0xfb, 0x41, 0x4a)),
    ("#f5a524", Color32::from_rgb(0xf5, 0xa5, 0x24)),
    ("#a855f7", Color32::from_rgb(0xa8, 0x55, 0xf7)),
    ("#22d3ee", Color32::from_rgb(0x22, 0xd3, 0xee)),
];

/// O que o diálogo pediu à primeira tela.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Pedido {
    /// "Entrar no Codex": mesmo efeito do "Configurar" do Codex na primeira tela.
    EntrarCodex,
    /// Instância gravada: toast com `titulo` e `texto`.
    Adicionada { titulo: String, texto: String },
    /// "Sign in" de uma instância do Registro: Configurações > Provedores com ela selecionada.
    Entrar(String),
}

/// Ação de um botão do rodapé.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Acao {
    Cancelar,
    Manual,
    Entrar,
    Proximo,
    Voltar,
    Adicionar,
    Pular,
}

#[derive(Debug)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "Cada bool é um modo independente do diálogo (grade, manual, local, aberto)."
)]
pub(super) struct Explorar {
    aberto: bool,
    etapa: Etapa,
    selecao: Selecao,
    /// Grade de Provedores e "Mais Provedores" visíveis ("Mostrar menos" recolhe).
    expandido: bool,
    /// Formulário "Inserir manualmente" no lugar da lista do Registro.
    manual: bool,
    /// Formulário "Comando ACP local" no lugar da lista do Registro.
    local: bool,
    busca: String,
    /// "Inserir manualmente": [fonte (fixa), ID do Registro, executável substituto, autenticação].
    manual_campos: [String; 4],
    rotulo: String,
    instancia: String,
    cor: String,
    maquina: String,
    novo: Novo,
    /// Erro do rodapé: validação ou instalação.
    erro: Option<String>,
    operacao: Arc<Mutex<Operacao>>,
    /// `agentes.json`: onde as instâncias são gravadas. A pasta dele guarda os Agentes instalados.
    arquivo: Option<PathBuf>,
    instalador: Arc<dyn Instalador>,
    /// Botão "Explorar", para devolver o foco ao fechar.
    retorno: Option<egui::Id>,
    fonte: Arc<dyn FonteRegistro>,
    registro: Arc<Mutex<Registro>>,
    /// Logos já baixados (SVG com `currentColor` pintado), por URL; preenchido em segundo plano.
    icones: Arc<Mutex<HashMap<String, Arc<[u8]>>>>,
    /// Rolagem a aplicar no próximo quadro ("Buscar no Registro" mantém a do formulário).
    rolar_para: Option<f32>,
    /// Altura do corpo entre os divisores do diálogo, medida a cada quadro (casca.46).
    altura_corpo: f32,
    /// Toast de "Adicionar instância" feito fora do quadro (instalação em segundo plano).
    concluido: Option<Pedido>,
}

impl Default for Explorar {
    fn default() -> Self {
        Self {
            aberto: false,
            etapa: Etapa::Provedor,
            selecao: Selecao::Provedor("Codex"),
            expandido: true,
            manual: false,
            local: false,
            busca: String::new(),
            manual_campos: Default::default(),
            rotulo: String::new(),
            instancia: String::new(),
            cor: String::new(),
            maquina: String::new(),
            novo: Novo::default(),
            erro: None,
            operacao: Arc::new(Mutex::new(Operacao::Nenhuma)),
            arquivo: None,
            instalador: Arc::new(Sistema),
            retorno: None,
            fonte: Arc::new(Cdn),
            registro: Arc::new(Mutex::new(Registro::Nao)),
            icones: Arc::new(Mutex::new(HashMap::new())),
            rolar_para: None,
            altura_corpo: 0.,
            concluido: None,
        }
    }
}

impl Explorar {
    /// Troca a fonte do Registro (testes); vale para a próxima abertura.
    pub(super) fn usar_fonte(&mut self, fonte: Arc<dyn FonteRegistro>) {
        self.fonte = fonte;
    }

    /// Abre sempre no passo 1 com Codex marcado; o Registro só é baixado uma vez.
    pub(super) fn abrir(&mut self, ctx: &egui::Context, retorno: egui::Id) {
        self.aberto = true;
        self.retorno = Some(retorno);
        self.etapa = Etapa::Provedor;
        self.selecao = Selecao::Provedor("Codex");
        self.expandido = true;
        self.manual = false;
        self.local = false;
        self.busca.clear();
        self.erro = None;
        self.novo = Novo::default();
        self.maquina = super::super::barra_lateral::detectar_nome_ambiente();
        self.iniciar_registro(ctx);
    }

    /// Grava as instâncias em `arquivo` (`agentes.json`); a pasta dele guarda os Agentes instalados.
    pub(super) fn usar_arquivo(&mut self, arquivo: PathBuf) {
        self.arquivo = Some(arquivo);
    }

    /// Instala com `instalador` em vez do npm e da rede (testes).
    pub(super) fn usar_instalador(&mut self, instalador: Arc<dyn Instalador>) {
        self.instalador = instalador;
    }

    /// Instâncias já gravadas em `agentes.json`.
    fn instancias(&self) -> BTreeMap<String, Instancia> {
        self.arquivo
            .as_deref()
            .map_or_default(agentes::ler)
            .instancias
    }

    /// Id em uso: uma instância gravada ou o "codex" do Provedor nativo.
    fn ocupado(&self, id: &str) -> bool {
        id == "codex" || self.instancias().contains_key(id)
    }

    fn ocupando(&self) -> bool {
        matches!(
            *self.operacao.lock().unwrap_or_else(PoisonError::into_inner),
            Operacao::Instalando(..)
        )
    }

    fn definir(&self, estado: Operacao) {
        *self.operacao.lock().unwrap_or_else(PoisonError::into_inner) = estado;
    }

    /// Leva o resultado da instalação ao passo 2 ou ao erro do rodapé.
    fn sincronizar(&mut self) {
        let estado = {
            let mut op = self.operacao.lock().unwrap_or_else(PoisonError::into_inner);
            if matches!(*op, Operacao::Instalando(..)) {
                return;
            }
            std::mem::take(&mut *op)
        };
        match estado {
            Operacao::Pronta(agente, AposInstalacao::Gravar) => {
                self.novo.pendente = None;
                self.novo.agente = Some(agente);
                match self.gravar() {
                    Ok(id) => {
                        self.concluido = Some(Pedido::Adicionada {
                            titulo: "Instância de Provedor adicionada".to_owned(),
                            texto: format!("Instância ACP Registry '{id}' foi adicionada."),
                        });
                    }
                    Err(erro) => self.erro = Some(erro),
                }
            }
            Operacao::Pronta(agente, AposInstalacao::Identidade) => self.receber(agente),
            Operacao::Falhou(erro) => {
                self.erro = Some(erro);
            }
            Operacao::Nenhuma | Operacao::Instalando(..) => {}
        }
    }

    /// O Agente do Registro está instalado: passo 2 com o nome e o ID `acpRegistry_<id>`.
    fn receber(&mut self, agente: Agente) {
        self.erro = None;
        self.manual = false;
        self.local = false;
        self.rotulo.clone_from(&agente.nome);
        let base = format!("acpRegistry_{}", agente.id);
        self.instancia = instancia::livre(&base, |c| self.ocupado(c));
        self.cor.clear();
        self.novo = Novo {
            driver: Some(ACP),
            agente: Some(agente),
            ..Novo::default()
        };
        self.etapa = Etapa::Identidade;
    }

    /// Instala `entrada` em segundo plano: npx (npm), binary (download) ou uvx (sem instalar).
    fn instalar(
        &mut self,
        ctx: &egui::Context,
        entrada: &Entrada,
        sobrescritas: Sobrescritas,
        apos: AposInstalacao,
    ) {
        if self.ocupando() {
            return;
        }
        self.erro = None;
        let Some(dados) = self
            .arquivo
            .as_deref()
            .and_then(Path::parent)
            .map(Path::to_path_buf)
        else {
            self.erro = Some("Não há pasta de dados para instalar o Agente.".to_owned());
            return;
        };
        let pasta = dados.join("acp").join(&entrada.id);
        let distribuicao = entrada.distribuicao.clone().unwrap_or_default();
        let plataforma = instalacao::plataforma();
        let (plano, rotulo) = if let Some(npx) = distribuicao.npx {
            let pacote = pacote_com_versao(&npx.package, &entrada.versao);
            (Plano::Npx(pacote), "npx")
        } else if let Some(binario) = distribuicao
            .binary
            .as_ref()
            .and_then(|mapa| mapa.get(&plataforma))
        {
            (Plano::Binario(binario.clone()), "binary")
        } else if let Some(uvx) = distribuicao.uvx {
            (Plano::Uvx(uvx.package), "uvx")
        } else {
            self.erro = Some(format!("Este Agente não tem instalação para {plataforma}."));
            return;
        };
        self.definir(Operacao::Instalando(
            entrada.nome.clone(),
            matches!(plano, Plano::Binario(_)),
        ));
        let instalador = Arc::clone(&self.instalador);
        let operacao = Arc::clone(&self.operacao);
        let ctx = ctx.clone();
        let base = Agente {
            id: entrada.id.clone(),
            nome: entrada.nome.clone(),
            versao: entrada.versao.clone(),
            distribuicao: rotulo,
            executavel: String::new(),
            argumentos: Vec::new(),
            autenticacao: sobrescritas.autenticacao,
            docs: entrada.docs.clone(),
            codigo: entrada.codigo.clone(),
        };
        // uvx só prepara a linha de comando, sem download nem acesso ao disco.
        let imediato = matches!(plano, Plano::Uvx(_));
        let executar = move || {
            let resultado = match &plano {
                Plano::Npx(pacote) => instalador.npm(&pasta, pacote),
                Plano::Binario(b) => {
                    instalador.binario(&b.archive, b.sha256.as_deref(), &pasta, &b.cmd)
                }
                Plano::Uvx(_) => Ok(PathBuf::from("uvx")),
            };
            let estado = match resultado {
                Ok(caminho) => {
                    let argumentos = match plano {
                        Plano::Uvx(pacote) => vec![pacote],
                        _ => Vec::new(),
                    };
                    Operacao::Pronta(
                        Agente {
                            executavel: sobrescritas
                                .executavel
                                .unwrap_or_else(|| caminho.to_string_lossy().into_owned()),
                            argumentos,
                            ..base
                        },
                        apos,
                    )
                }
                Err(erro) => Operacao::Falhou(erro),
            };
            *operacao.lock().unwrap_or_else(PoisonError::into_inner) = estado;
            ctx.request_repaint();
        };
        if imediato {
            executar();
        } else {
            std::thread::spawn(executar);
        }
    }

    /// "Próximo" do passo atual.
    fn proximo(&mut self, ctx: &egui::Context) {
        self.erro = None;
        match self.etapa {
            Etapa::Provedor => self.proximo_provedor(ctx),
            Etapa::Identidade if self.novo.pendente.is_some() => match self.validar() {
                Ok(()) => self.etapa = Etapa::Configuracao,
                Err(erro) => self.erro = Some(erro),
            },
            Etapa::Identidade if self.novo.agente.is_some() => match self.gravar() {
                Ok(_) => self.etapa = Etapa::Configuracao,
                Err(erro) => self.erro = Some(erro),
            },
            Etapa::Identidade => match self.validar() {
                Ok(()) => self.etapa = Etapa::Configuracao,
                Err(erro) => self.erro = Some(erro),
            },
            Etapa::Configuracao => {}
        }
    }

    fn proximo_provedor(&mut self, ctx: &egui::Context) {
        if self.local {
            if self.novo.executavel.trim().is_empty() {
                self.erro = Some("O executável é obrigatório.".to_owned());
                return;
            }
            self.novo.driver = Some(ACP);
            self.novo.comando_local = true;
            self.novo.agente = None;
            "Local ACP".clone_into(&mut self.rotulo);
            self.instancia = instancia::livre("acpRegistry_local_acp", |c| self.ocupado(c));
            self.etapa = Etapa::Identidade;
            return;
        }
        if self.manual {
            self.buscar_manual();
            return;
        }
        match self.selecao.clone() {
            Selecao::Provedor(nome) => match instancia::do_nome(nome) {
                Some(driver) => self.abrir_identidade(driver, false),
                None => self.erro = Some(format!("{nome} não tem driver.")),
            },
            Selecao::Registro(id) => match self.entrada(&id) {
                Some(entrada) => self.instalar(
                    ctx,
                    &entrada,
                    Sobrescritas::default(),
                    AposInstalacao::Identidade,
                ),
                None => self.erro = Some("Este agente não está mais no Registro.".to_owned()),
            },
            Selecao::Nenhuma => {
                self.erro = Some("Selecione um ACP ou configure um manualmente.".to_owned());
            }
        }
    }

    /// "Inserir manualmente" + "Próximo": procura o ID no Registro carregado e instala como "Adicionar".
    fn buscar_manual(&mut self) {
        let id = self.manual_campos[1].trim().to_owned();
        if id.is_empty() {
            self.erro = Some("Informe o ID do agente no Registro.".to_owned());
            return;
        }
        let achado = match &*self.registro.lock().unwrap_or_else(PoisonError::into_inner) {
            Registro::Pronto(todos) => Ok(todos.iter().find(|e| e.id == id).cloned()),
            Registro::Falhou => Err("Não foi possível consultar o Registro ACP.".to_owned()),
            Registro::Nao | Registro::Carregando => {
                Err("O Registro ACP ainda está carregando.".to_owned())
            }
        };
        match achado {
            Ok(Some(entrada)) => {
                let sobrescritas = Sobrescritas {
                    executavel: opcional(&self.manual_campos[2]),
                    autenticacao: opcional(&self.manual_campos[3]),
                };
                self.pendente(entrada, sobrescritas);
            }
            Ok(None) => self.erro = Some(format!("Nenhum agente com o ID '{id}' no Registro.")),
            Err(erro) => self.erro = Some(erro),
        }
    }

    /// Passo 2 de um agente achado pelo ID no Registro: sem baixar nada, ID `acpRegistry_custom`.
    fn pendente(&mut self, entrada: Entrada, sobrescritas: Sobrescritas) {
        self.erro = None;
        self.manual = false;
        self.local = false;
        self.rotulo.clear();
        self.novo = Novo {
            driver: Some(ACP),
            pendente: Some(entrada),
            sobrescritas,
            ..Novo::default()
        };
        self.instancia = instancia::livre("acpRegistry_custom", |c| self.ocupado(c));
        self.cor.clear();
        self.etapa = Etapa::Identidade;
    }

    fn entrada(&self, id: &str) -> Option<Entrada> {
        match &*self.registro.lock().unwrap_or_else(PoisonError::into_inner) {
            Registro::Pronto(todos) => todos.iter().find(|e| e.id == id).cloned(),
            _ => None,
        }
    }

    /// Passo 2 de um driver nativo: rótulo e ID sugeridos (Codex manual: o primeiro livre).
    fn abrir_identidade(&mut self, driver: Driver, manual: bool) {
        self.erro = None;
        self.manual = false;
        self.local = false;
        self.novo = Novo {
            driver: Some(driver),
            configurar_manual: manual,
            campos: campos_do(driver),
            ..Novo::default()
        };
        driver.nome.clone_into(&mut self.rotulo);
        let base = if driver == CODEX { "codex" } else { driver.id };
        self.instancia = instancia::livre(base, |c| self.ocupado(c));
        self.cor.clear();
        self.etapa = Etapa::Identidade;
    }

    /// ID válido e livre. Depois de gravada, a própria instância não conta como repetida.
    fn validar(&self) -> Result<(), String> {
        if !instancia::id_valido(&self.instancia) {
            return Err("Use letras, dígitos, '-' ou '_' no ID.".to_owned());
        }
        if !self.novo.gravada && self.ocupado(&self.instancia) {
            return Err("Já existe uma instância com este ID.".to_owned());
        }
        Ok(())
    }

    /// Grava a instância em `agentes.json`; devolve o ID.
    fn gravar(&mut self) -> Result<String, String> {
        self.validar()?;
        let driver = self.novo.driver.ok_or("Escolha um Provedor.")?;
        let arquivo = self
            .arquivo
            .clone()
            .ok_or("Não há onde gravar as instâncias.")?;
        let nome = match self.rotulo.trim() {
            "" => driver.nome,
            rotulo => rotulo,
        };
        let pares: Vec<(&str, &str)> = self
            .novo
            .campos
            .iter()
            .map(|c| (c.chave, c.valor.as_str()))
            .collect();
        let mut nova = instancia::montar(driver, nome, &self.cor, &pares);
        self.preencher_config(&mut nova, driver);
        instancia::gravar(&arquivo, &self.instancia, nova)
            .map_err(|e| format!("Não foi possível gravar a instância: {e}"))?;
        self.novo.gravada = true;
        Ok(self.instancia.clone())
    }

    /// Campos que não vêm de texto: modo do Codex, Agente do Registro e comando local.
    fn preencher_config(&self, nova: &mut Instancia, driver: Driver) {
        let config = &mut nova.config;
        if self.novo.configurar_manual && driver == CODEX {
            config.insert("setupMode".into(), "existing".into());
        }
        if let Some(agente) = &self.novo.agente {
            config.insert("agentId".into(), agente.id.clone().into());
            config.insert("distribution".into(), agente.distribuicao.into());
            config.insert("executablePath".into(), agente.executavel.clone().into());
            config.insert("version".into(), agente.versao.clone().into());
            if !agente.argumentos.is_empty() {
                config.insert("arguments".into(), agente.argumentos.clone().into());
            }
            if let Some(metodo) = &agente.autenticacao {
                config.insert("authMethod".into(), metodo.clone().into());
            }
        }
        if self.novo.comando_local {
            config.insert("source".into(), "local".into());
            config.insert("commandPath".into(), self.novo.executavel.trim().into());
            config.insert("commandArgs".into(), self.novo.argumentos.clone().into());
            let env: serde_json::Map<String, serde_json::Value> = self
                .novo
                .variaveis
                .iter()
                .filter(|par| !par[0].trim().is_empty())
                .map(|par| (par[0].trim().to_owned(), par[1].trim().into()))
                .collect();
            if !env.is_empty() {
                config.insert("env".into(), serde_json::Value::Object(env));
            }
        }
    }

    /// "Adicionar instância": grava e pede o toast e o fechamento do diálogo.
    fn adicionar(&mut self, ctx: &egui::Context) -> Option<Pedido> {
        if let Some(entrada) = self.novo.pendente.clone() {
            if let Err(erro) = self.validar() {
                self.erro = Some(erro);
                return None;
            }
            if self.ocupando() {
                return None;
            }
            let sobrescritas = self.novo.sobrescritas.clone();
            self.instalar(ctx, &entrada, sobrescritas, AposInstalacao::Gravar);
            return None;
        }
        match self.gravar() {
            Ok(id) => {
                let nome = self.novo.driver.map_or("", |d| d.nome);
                Some(Pedido::Adicionada {
                    titulo: "Instância de Provedor adicionada".to_owned(),
                    texto: format!("Instância {nome} '{id}' foi adicionada."),
                })
            }
            Err(erro) => {
                self.erro = Some(erro);
                None
            }
        }
    }

    fn voltar(&mut self) {
        self.erro = None;
        self.etapa = match self.etapa {
            Etapa::Configuracao => Etapa::Identidade,
            _ => Etapa::Provedor,
        };
    }

    fn processar(
        &mut self,
        acao: Acao,
        ctx: &egui::Context,
        fechar: &mut bool,
        pedido: &mut Option<Pedido>,
    ) {
        match acao {
            Acao::Cancelar | Acao::Pular => *fechar = true,
            Acao::Manual => self.abrir_identidade(CODEX, true),
            Acao::Entrar => *pedido = Some(Pedido::EntrarCodex),
            Acao::Proximo => self.proximo(ctx),
            Acao::Voltar => self.voltar(),
            Acao::Adicionar => *pedido = self.adicionar(ctx),
        }
    }

    fn iniciar_registro(&mut self, ctx: &egui::Context) {
        {
            let mut estado = self.registro.lock().unwrap_or_else(PoisonError::into_inner);
            if !matches!(*estado, Registro::Nao) {
                return;
            }
            *estado = Registro::Carregando;
        }
        let (fonte, registro, icones, ctx) = (
            Arc::clone(&self.fonte),
            Arc::clone(&self.registro),
            Arc::clone(&self.icones),
            ctx.clone(),
        );
        std::thread::spawn(move || {
            let lista = fonte.json().and_then(|json| compativeis(&json));
            // Os logos vêm depois da lista: ela aparece sem esperar pelas imagens.
            let urls: Vec<String> = match &lista {
                Ok(l) => l.iter().filter_map(|e| e.icone.clone()).collect(),
                Err(_) => Vec::new(),
            };
            let estado = match lista {
                Ok(lista) => Registro::Pronto(lista),
                Err(_) => Registro::Falhou,
            };
            *registro.lock().unwrap_or_else(PoisonError::into_inner) = estado;
            ctx.request_repaint();
            for url in urls {
                if let Ok(svg) = fonte.icone(&url) {
                    let svg: Arc<[u8]> = pintar_currentcolor(&svg).into();
                    icones
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .insert(url, svg);
                    ctx.request_repaint();
                }
            }
        });
    }

    fn fechar(&mut self, ctx: &egui::Context) {
        self.aberto = false;
        if let Some(id) = self.retorno.take() {
            ctx.memory_mut(|m| m.request_focus(id));
            // O diálogo foi usado com o ponteiro: o foco devolvido não mostra anel.
            if !ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
                super::foco_sem_anel(ctx, id);
            }
        }
    }

    /// Altura do diálogo no passo atual, como a régua: o passo 1 usa a altura cheia e os
    /// passos 2 e 3 encolhem conforme o conteúdo (campos do driver ou cartão do Registro).
    fn altura_do_passo(&self) -> f32 {
        let do_registro = self.novo.agente.is_some();
        match self.etapa {
            Etapa::Provedor if self.expandido => ALTURA,
            Etapa::Provedor => ALTURA_RECOLHIDA,
            Etapa::Identidade if do_registro => 518.5,
            Etapa::Identidade => 451.5,
            Etapa::Configuracao if do_registro => 493.5,
            Etapa::Configuracao => match self.novo.campos.len() {
                0 => 265.5,
                // Dois campos: 381,5; cada campo a mais acrescenta 79 px.
                n => 381.5 + 79. * (f32::from(u8::try_from(n).unwrap_or(u8::MAX)) - 2.),
            },
        }
    }

    /// Desenha o diálogo sobre a primeira tela. `None` quando fechado ou sem pedido.
    pub(super) fn desenhar(&mut self, ctx: &egui::Context) -> Option<Pedido> {
        if !self.aberto {
            return None;
        }
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.fechar(ctx);
            return None;
        }
        self.sincronizar();
        let tela = ctx.content_rect();
        let tamanho = vec2(
            LARGURA.min(tela.width() - 32.),
            self.altura_do_passo().min(tela.height() - 32.),
        );
        let dialogo = Rect::from_center_size(tela.center(), tamanho);
        let mut fechar = false;

        // Fundo: inerte para a tela de trás e fecha ao clicar; o diálogo, por cima, absorve os cliques.
        egui::Area::new(egui::Id::new("explorar_fundo"))
            .order(egui::Order::Foreground)
            .fixed_pos(tela.min)
            .show(ctx, |ui| {
                let resposta = ui.interact(tela, ui.id().with("fundo"), Sense::click());
                desfoque::desfocar_fundo(ui.ctx());
                if resposta.clicked() {
                    fechar = true;
                }
            });

        let mut pedido = self.concluido.take();
        egui::Area::new(egui::Id::new("explorar_dialogo"))
            .order(egui::Order::Foreground)
            .fixed_pos(dialogo.min)
            .show(ctx, |ui| {
                ui.ctx().accesskit_node_builder(ui.id(), |n| {
                    n.set_role(egui::accesskit::Role::Dialog);
                    n.set_label("Adicionar Provedor");
                });
                // Registrado antes dos filhos: o fundo do diálogo fica por baixo dos botões.
                ui.interact(dialogo, ui.id().with("corpo"), Sense::click());
                let p = ui.painter();
                p.rect_filled(dialogo, CornerRadius::same(16), Color32::BLACK);
                p.rect_stroke(
                    dialogo,
                    CornerRadius::same(16),
                    Stroke::new(1_f32, Color32::from_white_alpha(20)),
                    StrokeKind::Inside,
                );
                self.cabecalho(ui, dialogo, &mut fechar);
                self.passos(ui, dialogo);
                // Separadores: abaixo da faixa de passos e acima do rodapé (60 px).
                let entre = Rect::from_min_max(
                    Pos2::new(dialogo.left() + 1., dialogo.top() + 144.),
                    Pos2::new(dialogo.right() - 1., dialogo.bottom() - 60.),
                );
                let p = ui.painter();
                p.rect_filled(entre, CornerRadius::ZERO, Color32::from_white_alpha(5));
                let linha = Stroke::new(1_f32, Color32::from_white_alpha(12));
                p.hline(entre.x_range(), entre.top(), linha);
                p.hline(entre.x_range(), entre.bottom(), linha);
                let corpo = Rect::from_min_max(
                    Pos2::new(dialogo.left() + MARGEM, dialogo.top() + 145.),
                    Pos2::new(dialogo.right(), dialogo.bottom() - 61.),
                );
                ui.scope_builder(UiBuilder::new().max_rect(corpo), |ui| {
                    self.corpo(ui, &mut pedido);
                });
                self.rodape(ui, dialogo, &mut fechar, &mut pedido);
            });

        if fechar || pedido.is_some() {
            self.fechar(ctx);
        }
        pedido
    }

    fn cabecalho(&mut self, ui: &mut egui::Ui, d: Rect, fechar: &mut bool) {
        let esq = d.left() + MARGEM;
        let titulo = Rect::from_min_size(Pos2::new(esq, d.top() + 25.), vec2(600., 28.));
        let resposta_titulo = ui.interact(titulo, ui.id().with("titulo"), Sense::hover());
        resposta_titulo.widget_info(|| {
            egui::WidgetInfo::labeled(egui::WidgetType::Label, true, "Adicionar Provedor")
        });
        ui.ctx().accesskit_node_builder(resposta_titulo.id, |n| {
            n.set_role(egui::accesskit::Role::Heading);
            n.set_level(1);
            n.set_label("Adicionar Provedor");
        });
        let pintor = ui.painter();
        pintor.text(
            Pos2::new(esq, d.top() + 25.),
            egui::Align2::LEFT_TOP,
            "Adicionar Provedor",
            fonte(20., true),
            TEXTO,
        );
        pintor.text(
            Pos2::new(esq, d.top() + 60.5),
            egui::Align2::LEFT_TOP,
            format!(
                "Adicione uma conta ou configure um provedor em {}.",
                self.maquina
            ),
            fonte(14., false),
            FRACO,
        );
        // "Fechar": 32x32, canto superior direito.
        let x_rect = Rect::from_min_size(
            Pos2::new(d.right() - 9. - 32., d.top() + 9.),
            vec2(32., 32.),
        );
        let resposta = ui.interact(x_rect, ui.id().with("fechar"), Sense::click());
        resposta
            .widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, "Fechar"));
        let pintor = ui.painter();
        if resposta.hovered() {
            pintor.rect_filled(x_rect, CornerRadius::same(8), BOTAO_HOVER);
        }
        let centro = x_rect.center();
        let cor = if resposta.hovered() { TEXTO } else { FRACO };
        imagem(
            ui,
            Icone::Limpar.fonte_publica(),
            Rect::from_center_size(centro, vec2(16., 16.)),
            cor,
        );
        if resposta.clicked() {
            *fechar = true;
        }
    }

    /// Faixa "1 Provedor · 2 Identidade · 3 Configuração" com círculos numerados; o atual em destaque.
    /// Cada passo é um botão: clicar num passo anterior volta a ele (como na régua).
    #[expect(
        clippy::too_many_lines,
        reason = "Stepper e rótulos da régua num só lugar."
    )]
    fn passos(&mut self, ui: &mut egui::Ui, d: Rect) {
        let faixa =
            Rect::from_min_size(Pos2::new(d.left() + MARGEM, d.top() + 88.), vec2(718., 44.));
        ui.painter().rect(
            faixa,
            CornerRadius::same(12),
            Color32::from_white_alpha(10),
            Stroke::new(1_f32, Color32::from_white_alpha(13)),
            StrokeKind::Outside,
        );
        // Com "Comando ACP local" o stepper tem dois passos; com "Inserir manualmente" o
        // terceiro se chama "Entrar" (régua).
        let nomes: Vec<&str> = if self.local {
            vec!["Provedor", "Identidade"]
        } else {
            vec![
                "Provedor",
                "Identidade",
                if self.novo.agente.is_some()
                    || self.novo.pendente.is_some()
                    || self.manual
                    || (self.etapa == Etapa::Provedor
                        && !matches!(self.selecao, Selecao::Provedor(_)))
                {
                    "Entrar"
                } else {
                    "Configuração"
                },
            ]
        };
        let atual = match self.etapa {
            Etapa::Provedor => 0,
            Etapa::Identidade => 1,
            Etapa::Configuracao => 2,
        };
        // Régua: três passos de 234 px a cada 238 px; dois passos, de 355 px a cada 359 px.
        let (passo, largura) = if nomes.len() == 3 {
            (238., 234.)
        } else {
            (359., 355.)
        };
        let mut voltar_a = None;
        for (i, nome) in nomes.iter().enumerate() {
            let r = Rect::from_min_size(
                Pos2::new(
                    faixa.left() + 4. + f32::from(u8::try_from(i).unwrap_or(0)) * passo,
                    faixa.top() + 4.,
                ),
                vec2(largura, PASSO_ALTURA),
            );
            let resposta = ui.interact(r, ui.id().with(("passo", i)), Sense::click());
            let acessivel = self.nome_acessivel_do_passo(i, nome, i < atual);
            resposta.widget_info(|| {
                egui::WidgetInfo::labeled(egui::WidgetType::Button, true, &acessivel)
            });
            if resposta.clicked() && i < atual {
                voltar_a = Some(i);
            }
            let ativo = i == atual;
            let concluido = i < atual;
            let p = ui.painter();
            if ativo {
                p.rect(
                    r,
                    CornerRadius::same(8),
                    Color32::from_gray(17),
                    Stroke::new(1_f32, BORDA),
                    StrokeKind::Inside,
                );
            }
            let centro = Pos2::new(r.left() + 20., r.center().y);
            // Concluído: círculo azul com check; ativo: círculo escuro com número azul;
            // pendente: círculo escuro com número cinza.
            let primaria = |alfa| {
                Color32::from_rgba_unmultiplied(PRIMARIA.r(), PRIMARIA.g(), PRIMARIA.b(), alfa)
            };
            let (fundo, anel) = if concluido {
                (PRIMARIA, PRIMARIA)
            } else if ativo {
                (primaria(26), primaria(77))
            } else {
                (Color32::from_white_alpha(13), Color32::from_white_alpha(26))
            };
            p.circle_filled(centro, 10., fundo);
            if !concluido {
                p.circle_stroke(centro, 10.5, Stroke::new(1_f32, anel));
            }
            if concluido {
                let traco = Stroke::new(1.5_f32, Color32::WHITE);
                p.line_segment([centro + vec2(-4., 0.), centro + vec2(-1., 3.)], traco);
                p.line_segment([centro + vec2(-1., 3.), centro + vec2(4., -3.)], traco);
            } else {
                p.text(
                    centro,
                    egui::Align2::CENTER_CENTER,
                    (i + 1).to_string(),
                    fonte(12., false),
                    if ativo { PRIMARIA } else { FRACO },
                );
            }
            p.text(
                Pos2::new(r.left() + 38., r.center().y),
                egui::Align2::LEFT_CENTER,
                *nome,
                fonte(14., false),
                if ativo { TEXTO } else { FRACO },
            );
        }
        if let Some(i) = voltar_a {
            self.etapa = match i {
                0 => Etapa::Provedor,
                1 => Etapa::Identidade,
                _ => Etapa::Configuracao,
            };
        }
    }

    /// Nome acessível do passo `i`: concluído, leva a escolha feita nele (casca.46–53).
    fn nome_acessivel_do_passo(&self, i: usize, nome: &str, concluido: bool) -> String {
        let escolha = match i {
            0 if self.local => "Comando ACP local".to_owned(),
            0 if self.manual || self.novo.pendente.is_some() => {
                self.manual_campos[1].trim().to_owned()
            }
            0 => match (&self.novo.agente, self.novo.driver, &self.selecao) {
                (Some(agente), _, _) => agente.nome.clone(),
                (None, _, Selecao::Provedor(provedor)) => (*provedor).to_owned(),
                (None, Some(driver), _) => driver.nome.to_owned(),
                _ => String::new(),
            },
            1 => self.rotulo.trim().to_owned(),
            _ => String::new(),
        };
        if concluido && !escolha.is_empty() {
            format!("{nome}, passo {}, {escolha}", i + 1)
        } else {
            format!("{nome}, passo {}", i + 1)
        }
    }

    fn corpo(&mut self, ui: &mut egui::Ui, pedido: &mut Option<Pedido>) {
        ui.spacing_mut().item_spacing = vec2(CARTAO_GAP, 8.);
        // Barra fina (6 px) encostada à borda, com polegar cinza; oculta em repouso e visível só
        // com o ponteiro sobre a área ou rolando (régua: opacity-0 fora de hover, scroll-area.tsx:109).
        ui.spacing_mut().scroll = egui::style::ScrollStyle {
            bar_width: 6.,
            floating_width: 6.,
            floating_allocated_width: 0.,
            bar_inner_margin: 6.,
            // Flutuante, a barra encosta na borda: 2 px de folga a põem em x=1096 (régua).
            bar_outer_margin: 2.,
            foreground_color: false,
            dormant_background_opacity: 0.,
            active_background_opacity: 0.,
            interact_background_opacity: 0.,
            dormant_handle_opacity: 0.,
            active_handle_opacity: 1.,
            interact_handle_opacity: 1.,
            ..egui::style::ScrollStyle::floating()
        };
        let visuais = ui.visuals_mut();
        // Sem trilho, como na régua.
        visuais.extreme_bg_color = Color32::TRANSPARENT;
        for w in [
            &mut visuais.widgets.inactive,
            &mut visuais.widgets.hovered,
            &mut visuais.widgets.active,
        ] {
            w.bg_fill = POLEGAO;
            w.weak_bg_fill = POLEGAO;
            w.corner_radius = CornerRadius::same(3);
        }
        self.altura_corpo = ui.available_height();
        let mut area = egui::ScrollArea::vertical();
        // Com o Registro ainda chegando o corpo é curto e o egui cortaria a rolagem: espera a lista.
        let chegando = matches!(
            *self.registro.lock().unwrap_or_else(PoisonError::into_inner),
            Registro::Nao | Registro::Carregando
        );
        if !chegando && let Some(y) = self.rolar_para.take() {
            area = area.vertical_scroll_offset(y);
        }
        // Trilho com 3,5 px de recuo em cima e embaixo, como na régua (655,5 px em 662,5).
        let trilho = ui.available_rect_before_wrap().shrink2(vec2(0., 3.5));
        area.id_salt("explorar_corpo")
            .scroll_bar_rect(trilho)
            .auto_shrink([false, false])
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::VisibleWhenNeeded)
            .show(ui, |ui| {
                // O conteúdo mantém a margem direita de 24 px; a barra fica fora dele.
                ui.set_max_width(718.);
                match self.etapa {
                    Etapa::Provedor => self.passo_provedor(ui),
                    Etapa::Identidade => self.passo_identidade(ui),
                    Etapa::Configuracao => self.passo_configuracao(ui, pedido),
                }
            });
    }

    fn passo_provedor(&mut self, ui: &mut egui::Ui) {
        ui.add_space(19.);
        rotulo_secao(ui, "Provedor");
        ui.add_space(4.);
        for (i, par) in PRINCIPAIS.chunks(2).enumerate() {
            if i > 0 {
                ui.add_space(4.);
            }
            let r = linha(ui, CARTAO_ALTURA);
            for (col, nome) in par.iter().enumerate() {
                let rect = Rect::from_min_size(
                    Pos2::new(r.left() + coluna(col), r.top()),
                    vec2(CARTAO_LARGURA, CARTAO_ALTURA),
                );
                self.cartao(ui, rect, nome, None);
            }
        }
        let (rotulo, subindo) = if self.expandido {
            ("Mostrar menos", true)
        } else {
            ("Mostrar mais", false)
        };
        if enlace(ui, rotulo, subindo).clicked() {
            self.expandido = !self.expandido;
        }
        if !self.expandido {
            return;
        }
        // O bloco de "Mostrar menos" já ocupa 32 px com o espaço entre blocos (régua).

        let r = linha(ui, CARTAO_ALTURA);
        for (col, (nome, badge)) in EXTRAS.iter().enumerate() {
            let rect = Rect::from_min_size(
                Pos2::new(r.left() + coluna(col), r.top()),
                vec2(CARTAO_LARGURA, CARTAO_ALTURA),
            );
            self.cartao(ui, rect, nome, *badge);
        }
        ui.add_space(4.);
        divisor(ui, "Ou escolha no Registro ACP");
        // Os formulários (casca.52 e 53) trocam a barra e a lista do Registro pelo seu cabeçalho.
        if self.local {
            ui.add_space(6.5);
            self.formulario_local(ui);
            return;
        }
        if self.manual {
            ui.add_space(6.5);
            self.formulario_manual(ui);
            // Padding inferior de 20 px da régua; o espaçamento entre itens (8 px) e os ~2 px a mais
            // do topo já entram no conteúdo do egui.
            ui.add_space(10.);
            return;
        }
        ui.add_space(7.5);
        self.barra_registro(ui);
        self.lista_registro(ui);
    }

    /// Cartão de um Provedor nativo: ícone, nome, selo azul quando marcado.
    fn cartao(&mut self, ui: &mut egui::Ui, rect: Rect, nome: &'static str, badge: Option<&str>) {
        let resposta = ui
            .interact(rect, ui.id().with(("cartao", nome)), Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        let ativo = self.selecao == Selecao::Provedor(nome);
        resposta.widget_info(|| {
            egui::WidgetInfo::selected(egui::WidgetType::Button, true, ativo, nome)
        });
        let cor_borda = if ativo {
            PRIMARIA
        } else {
            Color32::from_white_alpha(13)
        };
        // Selecionado: azul primário a ~12% de opacidade (casca.37).
        let fundo = if ativo {
            Color32::from_rgba_unmultiplied(PRIMARIA.r(), PRIMARIA.g(), PRIMARIA.b(), 31)
        } else if resposta.hovered() {
            BOTAO_HOVER
        } else {
            Color32::from_white_alpha(8)
        };
        let p = ui.painter();
        p.rect(
            rect,
            CornerRadius::same(8),
            fundo,
            Stroke::new(if ativo { 2_f32 } else { 1. }, cor_borda),
            StrokeKind::Inside,
        );
        let icone = Rect::from_min_size(
            Pos2::new(rect.left() + 12., rect.center().y - 8.),
            vec2(16., 16.),
        );
        // Selecionado, o Codex fica claro como o texto (régua: currentColor).
        let claro = (ativo && nome == "Codex").then_some(egui::include_image!(
            "../../../assets/agentes/claro/codex.svg"
        ));
        match claro.or_else(|| icone_do_agente(nome)) {
            Some(fonte_icone) => imagem(ui, fonte_icone, icone, Color32::WHITE),
            None => inicial(ui, icone, nome),
        }
        let p = ui.painter();
        p.text(
            Pos2::new(rect.left() + 40., rect.center().y),
            egui::Align2::LEFT_CENTER,
            nome,
            fonte(14., false),
            TEXTO,
        );
        if let Some(texto) = badge {
            // Selo âmbar à direita do cartão, com fundo translúcido da mesma cor (como na régua).
            let largura = medir(ui, texto, fonte(10., false)).x + 8.;
            let caixa_badge = Rect::from_min_size(
                Pos2::new(rect.right() - 12. - largura, rect.center().y - 8.),
                vec2(largura, 16.),
            );
            let p = ui.painter();
            p.rect_filled(
                caixa_badge,
                CornerRadius::same(4),
                Color32::from_rgba_unmultiplied(255, 185, 0, 41),
            );
            p.text(
                caixa_badge.center(),
                egui::Align2::CENTER_CENTER,
                texto,
                fonte(10., false),
                Color32::from_rgb(255, 185, 0),
            );
            ui.interact(caixa_badge, ui.id().with(("selo", nome)), Sense::hover())
                .widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Label, true, texto));
        }
        if ativo {
            let c = Pos2::new(rect.right() - 22., rect.center().y);
            let p = ui.painter();
            p.circle_filled(c, 10., PRIMARIA);
            let branco = Stroke::new(1.5_f32, Color32::WHITE);
            p.line_segment([c + vec2(-3.5, 0.), c + vec2(-1., 2.8)], branco);
            p.line_segment([c + vec2(-1., 2.8), c + vec2(3.5, -2.8)], branco);
        }
        if resposta.clicked() {
            self.selecao = Selecao::Provedor(nome);
        }
    }

    /// Busca com lupa, "Inserir manualmente" (fantasma) e "Comando ACP local" (com borda). Com a
    /// instalação em andamento, tudo isso fica desabilitado.
    fn barra_registro(&mut self, ui: &mut egui::Ui) {
        let ocupando = self.ocupando();
        let r = linha(ui, 26.);
        let direita = r.right();
        let comando = "Comando ACP local";
        let largura_comando = medir(ui, comando, fonte(14., false)).x + 2. * 9. + 2.;
        ui.add_enabled_ui(!ocupando, |ui| {
            // Botões de 28 px, centralizados na barra de 26 px (régua: y=560,5).
            let resposta = botao(
                ui,
                direita,
                r.top() - 1.,
                28.,
                9.,
                comando,
                comando,
                14.,
                false,
            );
            if resposta.clicked() {
                self.entrar_formulario(false);
                ui.scroll_with_delta(vec2(0., -ROLAGEM_DO_FORMULARIO));
            }
            let resposta = fantasma(
                ui,
                direita - largura_comando - 8.,
                r.top() - 1.,
                28.,
                "Inserir manualmente",
                14.,
            );
            if resposta.clicked() {
                self.entrar_formulario(true);
                ui.scroll_with_delta(vec2(0., -ROLAGEM_DO_FORMULARIO));
            }
            // A caixa começa no x dos cartões e termina 8 px antes de "Inserir manualmente"
            // (casca.37): sem sobreposição.
            let inserir_esq = direita
                - largura_comando
                - 8.
                - (medir(ui, "Inserir manualmente", fonte(14., false)).x + 2. * 9.);
            let busca = Rect::from_min_size(
                r.left_top(),
                vec2((inserir_esq - 8. - r.left()).max(120.), 26.),
            );
            moldura(ui.painter(), busca.expand(1.));
            imagem(
                ui,
                Icone::Busca.fonte_publica(),
                Rect::from_center_size(
                    Pos2::new(busca.left() + 20., busca.center().y),
                    vec2(16., 16.),
                ),
                FRACO,
            );
            // A caixa inteira é o campo (régua: searchbox de 413 px); o texto começa após a lupa.
            let resposta = ui.put(
                busca,
                egui::TextEdit::singleline(&mut self.busca)
                    .frame(false)
                    .margin(egui::Margin {
                        left: 36,
                        right: 8,
                        top: 0,
                        bottom: 0,
                    })
                    .vertical_align(egui::Align::Center)
                    .text_color(TEXTO)
                    .hint_text(egui::RichText::new("Buscar agentes…").color(FRACO))
                    .font(fonte(14., false))
                    .desired_width(busca.width()),
            );
            resposta.widget_info(|| {
                egui::WidgetInfo::labeled(egui::WidgetType::TextEdit, true, "Buscar agentes…")
            });
        });
    }

    fn lista_registro(&mut self, ui: &mut egui::Ui) {
        // Cópia da lista: o Registro pode ser trocado pela thread enquanto o quadro é desenhado.
        let (lista, contagem, vazio) = {
            let estado = self.registro.lock().unwrap_or_else(PoisonError::into_inner);
            match &*estado {
                Registro::Nao | Registro::Carregando => (
                    Vec::new(),
                    Some("Buscando no Registro ACP.".to_owned()),
                    false,
                ),
                Registro::Falhou => (
                    Vec::new(),
                    Some("Não foi possível consultar o Registro ACP.".to_owned()),
                    false,
                ),
                Registro::Pronto(todos) => {
                    let achados = filtrar(todos, &self.busca);
                    // A contagem só aparece quando há busca digitada.
                    let contagem = (!self.busca.trim().is_empty()).then(|| match achados.len() {
                        1 => "1 agente compatível encontrado.".to_owned(),
                        n => format!("{n} agentes compatíveis encontrados."),
                    });
                    let vazio = achados.is_empty();
                    (achados.into_iter().cloned().collect(), contagem, vazio)
                }
            }
        };
        // Régua: a primeira linha do Registro vem 32 px abaixo da barra (a contagem não ocupa espaço).
        ui.add_space(0.5);
        let ctx = ui.ctx().clone();
        ui.scope(|ui| {
            // Linhas do Registro encostadas: cada uma tem 55 px com o próprio separador.
            ui.spacing_mut().item_spacing.y = 0.;
            if let Some(contagem) = &contagem {
                texto_linha(ui, contagem);
            }
            if vazio {
                ui.label(
                    egui::RichText::new("Nenhum agente compatível encontrado")
                        .font(fonte(14., true))
                        .color(TEXTO),
                );
                texto_linha(ui, "Tente uma busca mais ampla.");
            }
            if !lista.is_empty() {
                self.linhas_do_registro(ui, &ctx, &lista);
            }
        });
        // casca.53: o erro da etapa é um parágrafo do corpo, 8 px abaixo da lista, e rola com ele
        // (sem rolagem automática: no quadro da régua fica abaixo da dobra).
        if let Some(erro) = self.erro.clone() {
            ui.add_space(8.);
            let r = linha(ui, 16.);
            // Recorte exato da área rolável: o egui o alarga 3 px sobre a borda do rodapé.
            ui.scope(|ui| {
                ui.set_clip_rect(ui.clip_rect().shrink2(vec2(0., 3.)));
                texto_no(ui, r, &erro, fonte(11., false), ERRO);
            });
        }
        // Padding inferior do corpo da régua: o diálogo rola só ~53 px.
        ui.add_space(20.);
    }

    /// Lista virtualizada em área própria de 256 px, com a barra de 6 px por dentro (régua).
    fn linhas_do_registro(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, lista: &[Entrada]) {
        ui.scope(|ui| {
            ui.spacing_mut().scroll = egui::style::ScrollStyle {
                bar_width: 6.,
                floating_width: 6.,
                floating_allocated_width: 0.,
                bar_outer_margin: 1.,
                dormant_background_opacity: 0.,
                active_background_opacity: 0.,
                interact_background_opacity: 0.,
                // Em repouso o polegar fica oculto, como na régua.
                foreground_color: false,
                dormant_handle_opacity: 0.,
                active_handle_opacity: 0.,
                interact_handle_opacity: 1.,
                ..egui::style::ScrollStyle::floating()
            };
            // Régua: a área da lista começa 3,5 px acima e as linhas têm 3,5 px de respiro no topo,
            // então o recorte de baixo termina antes do logo da linha seguinte.
            ui.add_space(-RESPIRO_REGISTRO);
            // Recorte exato na borda da área (o egui o alarga 3 px por padrão).
            ui.visuals_mut().clip_rect_margin = 0.;
            egui::ScrollArea::vertical()
                .id_salt("explorar_registro")
                .max_height(256.)
                .min_scrolled_height(256.)
                .auto_shrink([false, true])
                .show_rows(ui, 62., lista.len(), |ui, linhas| {
                    for entrada in &lista[linhas] {
                        self.linha_agente(ui, ctx, entrada);
                    }
                });
        });
    }

    fn linha_agente(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, entrada: &Entrada) {
        let r = linha(ui, 62.).translate(vec2(0., RESPIRO_REGISTRO));
        let selecionado = self.selecao == Selecao::Registro(entrada.id.clone());
        if selecionado {
            ui.painter().rect_filled(r, CornerRadius::same(8), BOTAO);
        }
        let logo = entrada.icone.as_ref().and_then(|url| {
            let icones = self.icones.lock().unwrap_or_else(PoisonError::into_inner);
            icones.get(url).map(|svg| (url.clone(), Arc::clone(svg)))
        });
        if let Some((url, svg)) = logo {
            // Logo de 24x24, à esquerda do nome, centrado na linha do nome (régua).
            let logo_rect = Rect::from_min_size(Pos2::new(r.left(), r.top() + 6.5), vec2(24., 24.));
            egui::Image::from_bytes(format!("bytes://registro-acp/{url}"), svg)
                .fit_to_exact_size(logo_rect.size())
                .paint_at(ui, logo_rect);
            ui.interact(
                logo_rect,
                ui.id().with(("logo", &entrada.id)),
                Sense::hover(),
            )
            .widget_info(|| {
                egui::WidgetInfo::labeled(
                    egui::WidgetType::Image,
                    true,
                    format!("Logo de {}", entrada.nome),
                )
            });
        } else {
            let inicial_rect =
                Rect::from_min_size(Pos2::new(r.left(), r.top() + 6.5), vec2(24., 24.));
            inicial(ui, inicial_rect, &entrada.nome);
        }

        let ocupando = self.ocupando();
        let estado = match &*self.operacao.lock().unwrap_or_else(PoisonError::into_inner) {
            Operacao::Instalando(nome, binario) if *nome == entrada.nome => Some(*binario),
            _ => None,
        };
        let (adicionar, rotulo_nome) = match estado {
            Some(true) => ("Baixando", format!("Baixando {}", entrada.nome)),
            Some(false) => ("Preparando", format!("Preparando {}", entrada.nome)),
            None => ("Adicionar", format!("Adicionar {}", entrada.nome)),
        };
        let largura_adicionar = medir(ui, adicionar, fonte(12., false)).x + 2. * 7. + 2.;
        let esquerda_adicionar = r.right() - 8. - largura_adicionar;
        let clicou = ui
            .add_enabled_ui(!ocupando, |ui| {
                botao(
                    ui,
                    r.right() - 8.,
                    r.top() + 15.5,
                    24.,
                    7.,
                    adicionar,
                    &rotulo_nome,
                    12.,
                    false,
                )
                .clicked()
            })
            .inner;
        if clicou && !ocupando {
            self.selecao = Selecao::Registro(entrada.id.clone());
            self.instalar(
                ctx,
                entrada,
                Sobrescritas::default(),
                AposInstalacao::Identidade,
            );
        }
        // "Sobre": só o ícone; abre o site (ou o repositório) no navegador.
        let centro_sobre = Pos2::new(esquerda_adicionar - 8. - 12., r.top() + 27.5);
        if sobre(ui, centro_sobre, &entrada.nome).clicked()
            && let Some(url) = &entrada.link
        {
            ctx.open_url(egui::OpenUrl::new_tab(url));
        }

        // Descrição numa linha só, com reticências.
        let x = r.left() + 36.;
        let largura_descricao = (centro_sobre.x - 8. - x).max(10.);
        let mut job = egui::text::LayoutJob::simple(
            entrada.descricao.clone(),
            fonte(12., false),
            FRACO,
            largura_descricao,
        );
        job.wrap.max_rows = 1;
        job.wrap.overflow_character = Some('…');
        let galley = ui.painter().layout_job(job);
        let p = ui.painter();
        p.text(
            Pos2::new(x, r.top() + 19.5),
            egui::Align2::LEFT_CENTER,
            &entrada.nome,
            fonte(14., false),
            TEXTO,
        );
        p.galley(Pos2::new(x, r.top() + 31.5), galley, FRACO);
    }

    /// "Inserir manualmente" (casca.53): ID do Registro, executável e autenticação substitutos.
    /// Mesmo cabeçalho e mesma origem do "Comando ACP local" (régua), com os três campos nas
    /// posições da régua: ID (rótulo a 124 px do topo), substituto (194) e autenticação (282).
    /// Abre "Comando ACP local" (`manual` falso) ou "Inserir manualmente": nenhum Provedor fica
    /// marcado enquanto o formulário está aberto (casca.39).
    fn entrar_formulario(&mut self, manual: bool) {
        self.selecao = Selecao::Nenhuma;
        self.manual = manual;
        self.local = !manual;
        self.erro = None;
        self.rolar_para = Some(ROLAGEM_DO_FORMULARIO);
    }

    /// "Buscar no Registro": volta à lista sem nenhum cartão marcado (casca.53).
    fn voltar_ao_registro(&mut self) {
        self.manual = false;
        self.local = false;
        self.erro = None;
        self.selecao = Selecao::Nenhuma;
        self.rolar_para = Some(ROLAGEM_DO_FORMULARIO);
    }

    /// Seletor "Origem do ACP" (casca.52/53): menu com "Registro ACP" e "Comando local".
    fn seletor_origem(&mut self, ui: &mut egui::Ui, rect: Rect) {
        let atual = if self.local {
            "Comando local"
        } else {
            "Registro ACP"
        };
        let mut escolha = atual;
        let resposta = ui
            .interact(rect, ui.id().with("origem_acp"), Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        resposta.widget_info(|| {
            egui::WidgetInfo::labeled(egui::WidgetType::ComboBox, true, "Origem do ACP")
        });
        moldura(ui.painter(), rect);
        ui.painter().text(
            Pos2::new(rect.left() + 10., rect.center().y),
            egui::Align2::LEFT_CENTER,
            atual,
            fonte(14., false),
            TEXTO,
        );
        imagem(
            ui,
            Icone::SetaBaixo.fonte_publica(),
            Rect::from_center_size(
                Pos2::new(rect.right() - 17., rect.center().y),
                vec2(14., 14.),
            ),
            FRACO,
        );
        egui::Popup::menu(&resposta).width(rect.width()).show(|ui| {
            for opcao in ["Registro ACP", "Comando local"] {
                ui.selectable_value(&mut escolha, opcao, opcao);
            }
        });
        if escolha == atual {
            return;
        }
        if escolha == "Comando local" {
            self.manual = false;
            self.local = true;
            self.erro = None;
        } else {
            self.voltar_ao_registro();
        }
    }

    fn formulario_manual(&mut self, ui: &mut egui::Ui) {
        let (r, _) = ui.allocate_exact_size(vec2(718., 352.), Sense::hover());
        let em = |dx: f32, dy: f32| Pos2::new(r.left() + dx, r.top() + dy);
        titulo_no(
            ui,
            Rect::from_min_size(em(0., 0.), vec2(267., 20.)),
            "Inserir manualmente",
            3,
            fonte(14., false),
            TEXTO,
        );
        texto_no(
            ui,
            Rect::from_min_size(em(0., 22.), vec2(430., 16.)),
            "Informe um ID oficial do Registro e, se quiser, um executável ou autenticação substitutos.",
            fonte(12., false),
            FRACO,
        );
        if buscar_no_registro(ui, r).clicked() {
            self.voltar_ao_registro();
        }
        titulo_no(
            ui,
            Rect::from_min_size(em(16., 70.), vec2(74., 20.)),
            "Origem do ACP",
            3,
            fonte(14., false),
            TEXTO,
        );
        self.seletor_origem(ui, Rect::from_min_size(em(478., 66.), vec2(224., 28.)));
        campo_em(
            ui,
            em(0., 124.),
            "ID do agente no Registro",
            "Identificador oficial do agente, como 'devin'.",
            "devin",
            &mut self.manual_campos[1],
        );
        campo_em(
            ui,
            em(0., 194.),
            "Substituir executável",
            "Executável neste ambiente; mantém os argumentos e o ambiente do Registro.",
            "Padrão do Registro",
            &mut self.manual_campos[2],
        );
        campo_em(
            ui,
            em(0., 282.),
            "Método de autenticação",
            "Opcional: ID do método de autenticação do ACP. Por padrão, o primeiro gerenciado pelo agente.",
            "auto",
            &mut self.manual_campos[3],
        );
    }

    /// "Comando ACP local" (casca.52): executável, argumentos e variáveis no lugar da lista.
    /// Os blocos ficam nas posições da régua, a partir do topo do formulário (`r`); cada linha de
    /// argumento ou de variável empurra o bloco seguinte 32 px.
    fn formulario_local(&mut self, ui: &mut egui::Ui) {
        let argumentos = self.novo.argumentos.len();
        let variaveis = self.novo.variaveis.len();
        let altura =
            342. + 32. * f32::from(u16::try_from(argumentos + variaveis).unwrap_or(u16::MAX));
        let (r, _) = ui.allocate_exact_size(vec2(718., altura), Sense::hover());
        let em = |dx: f32, dy: f32| Pos2::new(r.left() + dx, r.top() + dy);
        // Cabeçalho: título, subtítulo e "Buscar no Registro" à direita, no topo.
        titulo_no(
            ui,
            Rect::from_min_size(em(0., 0.), vec2(273., 20.)),
            "Comando ACP local",
            3,
            fonte(14., false),
            TEXTO,
        );
        texto_no(
            ui,
            Rect::from_min_size(em(0., 22.), vec2(430., 16.)),
            "Execute um executável ACP instalado nesta máquina.",
            fonte(12., false),
            FRACO,
        );
        if buscar_no_registro(ui, r).clicked() {
            self.voltar_ao_registro();
        }
        // Origem do ACP: rótulo à esquerda e seletor fixo à direita.
        titulo_no(
            ui,
            Rect::from_min_size(em(16., 70.), vec2(74., 20.)),
            "Origem do ACP",
            3,
            fonte(14., false),
            TEXTO,
        );
        self.seletor_origem(ui, Rect::from_min_size(em(478., 66.), vec2(224., 28.)));
        campo_em(
            ui,
            em(0., 124.),
            "Executável",
            "Nome do executável ou caminho nesta máquina.",
            "ex.: dsh",
            &mut self.novo.executavel,
        );
        self.argumentos_local(ui, r, em);
        self.variaveis_local(ui, r, em, linha_de(argumentos));
    }

    /// Argumentos do "Comando ACP local": rótulo, ajuda e botão na linha, e uma caixa por argumento.
    fn argumentos_local(&mut self, ui: &mut egui::Ui, r: Rect, em: impl Fn(f32, f32) -> Pos2) {
        texto_no(
            ui,
            Rect::from_min_size(em(16., 192.), vec2(120., 16.)),
            "Argumentos",
            fonte(14., false),
            TEXTO,
        );
        texto_no(
            ui,
            Rect::from_min_size(em(16., 216.), vec2(430., 18.)),
            "Um argumento literal por linha, na ordem de execução.",
            fonte(12., false),
            FRACO,
        );
        if botao_com_mais(ui, r.right() - 16., r.top() + 199., "Adicionar argumento").clicked() {
            self.novo.argumentos.push(String::new());
        }
        for (i, argumento) in self.novo.argumentos.iter_mut().enumerate() {
            let rect = Rect::from_min_size(em(16., 240. + linha_de(i)), vec2(686., RODAPE_ALTURA));
            let resposta = caixa_de_texto(ui, rect, argumento, "");
            resposta.widget_info(|| {
                egui::WidgetInfo::labeled(
                    egui::WidgetType::TextEdit,
                    true,
                    format!("Argumento {}", i + 1),
                )
            });
        }
    }

    /// Variáveis do "Comando ACP local", depois dos argumentos (`deslocamento`): rótulo, ajuda, botão e pares.
    fn variaveis_local(
        &mut self,
        ui: &mut egui::Ui,
        r: Rect,
        em: impl Fn(f32, f32) -> Pos2,
        deslocamento: f32,
    ) {
        texto_no(
            ui,
            Rect::from_min_size(em(16., 262. + deslocamento), vec2(120., 16.)),
            "Variáveis",
            fonte(14., false),
            TEXTO,
        );
        texto_no(
            ui,
            Rect::from_min_size(em(16., 286. + deslocamento), vec2(430., 18.)),
            "Chaves de API, URLs base e outras configurações da instância.",
            fonte(12., false),
            FRACO,
        );
        if botao_com_mais(
            ui,
            r.right() - 16.,
            r.top() + 269. + deslocamento,
            "Adicionar variável",
        )
        .clicked()
        {
            self.novo.variaveis.push([String::new(), String::new()]);
        }
        for (i, par) in self.novo.variaveis.iter_mut().enumerate() {
            let y = 306. + deslocamento + linha_de(i);
            let nome = caixa_de_texto(
                ui,
                Rect::from_min_size(em(16., y), vec2(220., RODAPE_ALTURA)),
                &mut par[0],
                "NOME",
            );
            nome.widget_info(|| {
                egui::WidgetInfo::labeled(
                    egui::WidgetType::TextEdit,
                    true,
                    format!("Nome da variável {}", i + 1),
                )
            });
            let valor = caixa_de_texto(
                ui,
                Rect::from_min_size(em(244., y), vec2(458., RODAPE_ALTURA)),
                &mut par[1],
                "valor",
            );
            valor.widget_info(|| {
                egui::WidgetInfo::labeled(
                    egui::WidgetType::TextEdit,
                    true,
                    format!("Valor da variável {}", i + 1),
                )
            });
        }
    }

    /// Cartão do Agente do Registro no passo 2: ícone, nome, "v<versão> · <distribuição>" e os links.
    fn cartao_agente(ui: &mut egui::Ui, agente: &Agente) {
        // Cartão de 51 px: nome e versão à esquerda, links à direita, separador embaixo (régua).
        let r = linha(ui, 51.);
        let versao = if agente.versao.is_empty() {
            agente.distribuicao.to_owned()
        } else {
            format!("v{} · {}", agente.versao, agente.distribuicao)
        };
        // As duas linhas dividem a largura da mais longa (bloco de texto, como na régua).
        let largura_bloco = medir(ui, &versao, fonte(12., false))
            .x
            .max(medir(ui, &agente.nome, fonte(14., false)).x);
        texto_no(
            ui,
            Rect::from_min_size(r.min, vec2(largura_bloco, 20.)),
            &agente.nome,
            fonte(14., false),
            TEXTO,
        );
        texto_no(
            ui,
            Rect::from_min_size(r.min + vec2(0., 22.), vec2(largura_bloco, 16.)),
            &versao,
            fonte(12., false),
            FRACO,
        );
        let mut x = r.right();
        for (rotulo, url) in [("Source", &agente.codigo), ("Docs", &agente.docs)] {
            let Some(url) = url else { continue };
            let largura = medir(ui, rotulo, fonte(12., false)).x;
            let rect = Rect::from_min_size(Pos2::new(x - largura, r.top()), vec2(largura, 16.));
            let resposta = ui
                .interact(rect, ui.id().with(("link", rotulo)), Sense::click())
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            // Link, como o `a` da régua.
            resposta
                .widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Link, true, rotulo));
            ui.painter().text(
                rect.left_top(),
                egui::Align2::LEFT_TOP,
                rotulo,
                fonte(12., false),
                if resposta.hovered() { TEXTO } else { FRACO },
            );
            if resposta.clicked() {
                ui.ctx().open_url(egui::OpenUrl::new_tab(url));
            }
            x = rect.left() - 8.;
        }
        ui.painter()
            .hline(r.left()..=r.right(), r.bottom(), Stroke::new(1_f32, BORDA));
    }

    /// Passo 2 "Identidade": cartão do Agente do Registro, rótulo, ID e cor de destaque.
    fn passo_identidade(&mut self, ui: &mut egui::Ui) {
        if let Some(agente) = self.novo.agente.clone() {
            // Cartão a 19,5 px do topo do corpo; o primeiro campo, 28 px abaixo dele.
            ui.add_space(19.5);
            Self::cartao_agente(ui, &agente);
            ui.add_space(20.);
        } else {
            // Primeiro campo a 34 px do topo do corpo, como na régua.
            ui.add_space(34.);
        }
        campo(
            ui,
            "Rótulo",
            "Mostrado na lista de Provedores.",
            "ex.: Trabalho",
            &mut self.rotulo,
        );
        campo(
            ui,
            "ID da instância",
            "Letras, dígitos, '-' ou '_'.",
            "ex.: id_trabalho",
            &mut self.instancia,
        );
        seletor_cor(ui, &mut self.cor);
    }

    /// Passo 3: campos do driver, ou "Entrar" de um Agente do Registro (casca.50).
    fn passo_configuracao(&mut self, ui: &mut egui::Ui, pedido: &mut Option<Pedido>) {
        if self.novo.pendente.is_some() {
            // Ainda não instalado: o passo 3 só mostra o botão de concluir.
            return;
        }
        if let Some(agente) = self.novo.agente.clone() {
            // Cartão "Conta" de 66 px, 19,5 px abaixo do topo do corpo (régua): título de nível 3,
            // texto e o "Entrar" alinhado à direita, centralizado na vertical.
            ui.add_space(19.5);
            let r = linha(ui, 66.);
            let titulo = Rect::from_min_size(r.min + vec2(16., 12.), vec2(430., 20.));
            let resposta = ui.interact(titulo, ui.id().with("conta"), Sense::hover());
            resposta
                .widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Label, true, "Conta"));
            ui.ctx().accesskit_node_builder(resposta.id, |n| {
                n.set_role(egui::accesskit::Role::Heading);
                n.set_level(3);
            });
            ui.painter().text(
                titulo.left_center(),
                egui::Align2::LEFT_CENTER,
                "Conta",
                fonte(14., false),
                TEXTO,
            );
            texto_no(
                ui,
                Rect::from_min_size(r.min + vec2(16., 36.), vec2(591., 18.)),
                "Entre em omarchy-desk.",
                fonte(12., false),
                FRACO,
            );
            if botao(
                ui,
                r.right() - 16.,
                r.top() + 19.,
                28.,
                9.,
                "Entrar",
                &format!("Entrar em {}", agente.nome),
                14.,
                false,
            )
            .clicked()
            {
                *pedido = Some(Pedido::Entrar(self.instancia.clone()));
            }
            return;
        }
        if self.novo.campos.is_empty() {
            // Sem campos, a mensagem fica centralizada entre os divisores do corpo (casca.46).
            let texto = "Este driver não tem configuração obrigatória. Você pode adicionar a instância agora.";
            let altura = medir(ui, texto, fonte(14., false)).y;
            ui.add_space(((self.altura_corpo - altura) / 2.).max(0.));
            ui.label(
                egui::RichText::new(texto)
                    .font(fonte(14., false))
                    .color(FRACO),
            );
            return;
        }
        // Primeiro campo a 34 px do topo do corpo, como na régua.
        ui.add_space(34.);
        for c in &mut self.novo.campos {
            campo(ui, c.rotulo, c.ajuda, c.dica, &mut c.valor);
        }
    }

    /// Rodapé: as ações da etapa. Com a instalação em andamento, "Cancelar" e "Próximo" ficam
    /// desabilitados.
    fn rodape(
        &mut self,
        ui: &mut egui::Ui,
        d: Rect,
        fechar: &mut bool,
        pedido: &mut Option<Pedido>,
    ) {
        let ctx = ui.ctx().clone();
        let topo = d.bottom() - RODAPE_BASE - RODAPE_ALTURA;
        let ocupado = self.ocupando();
        let botoes: Vec<(&str, bool, Acao)> = match (self.etapa, &self.selecao) {
            // Durante a instalação, o rodapé é o do Codex: "Configurar manual" e
            // "Entrar no Codex" seguem ativos (casca.50); "Cancelar" fica desabilitado.
            (Etapa::Provedor, _) if ocupado => vec![
                ("Cancelar", false, Acao::Cancelar),
                ("Configurar manual", false, Acao::Manual),
                ("Entrar no Codex", true, Acao::Entrar),
            ],
            (Etapa::Provedor, _) if self.local || self.manual => vec![
                ("Cancelar", false, Acao::Cancelar),
                ("Próximo", true, Acao::Proximo),
            ],
            (Etapa::Provedor, Selecao::Provedor("Codex")) => vec![
                ("Cancelar", false, Acao::Cancelar),
                ("Configurar manual", false, Acao::Manual),
                ("Entrar no Codex", true, Acao::Entrar),
            ],
            (Etapa::Provedor, _) => vec![
                ("Cancelar", false, Acao::Cancelar),
                ("Próximo", true, Acao::Proximo),
            ],
            (Etapa::Identidade, _) if self.novo.pendente.is_some() => vec![
                ("Voltar", false, Acao::Voltar),
                ("Continuar para entrar", true, Acao::Proximo),
            ],
            (Etapa::Configuracao, _) if self.novo.pendente.is_some() => vec![
                ("Voltar", false, Acao::Voltar),
                ("Adicionar instância", true, Acao::Adicionar),
            ],
            (Etapa::Identidade, _) if self.novo.comando_local => vec![
                ("Voltar", false, Acao::Voltar),
                ("Adicionar instância", true, Acao::Adicionar),
            ],
            (Etapa::Identidade, _) if self.novo.agente.is_some() => vec![
                ("Voltar", false, Acao::Voltar),
                ("Continuar para entrar", true, Acao::Proximo),
            ],
            (Etapa::Identidade, _) => vec![
                ("Voltar", false, Acao::Voltar),
                ("Próximo", true, Acao::Proximo),
            ],
            (Etapa::Configuracao, _) if self.novo.agente.is_some() => {
                vec![("Pular por agora", false, Acao::Pular)]
            }
            (Etapa::Configuracao, _) => vec![
                ("Voltar", false, Acao::Voltar),
                ("Adicionar instância", true, Acao::Adicionar),
            ],
        };
        // Na lista do Registro o erro vai no corpo rolável (lista_registro).
        let no_corpo = self.etapa == Etapa::Provedor && !self.local && !self.manual;
        if let Some(erro) = self.erro.clone().filter(|_| !no_corpo) {
            let rect = Rect::from_min_size(
                Pos2::new(d.left() + MARGEM, d.bottom() - 60.),
                vec2(d.width() - 2. * MARGEM, 16.),
            );
            texto_no(ui, rect, &erro, fonte(12., false), ERRO);
        }
        // Os botões são alinhados à direita, do último para o primeiro.
        let mut cursor = d.right() - MARGEM;
        let mut clicados = Vec::new();
        for (rotulo, primario, acao) in botoes.into_iter().rev() {
            let sem_borda = acao == Acao::Cancelar;
            let largura =
                (medir(ui, rotulo, fonte(14., false)).x + 2. * 9. + 2.).max(largura_minima(rotulo));
            let habil = !(ocupado && matches!(acao, Acao::Cancelar | Acao::Proximo));
            let resposta = ui
                .add_enabled_ui(habil, |ui| {
                    if sem_borda {
                        fantasma(ui, cursor, topo, RODAPE_ALTURA, rotulo, 14.)
                    } else {
                        botao_de_largura(
                            ui,
                            cursor,
                            topo,
                            largura,
                            RODAPE_ALTURA,
                            rotulo,
                            rotulo,
                            14.,
                            primario,
                        )
                    }
                })
                .inner;
            cursor -= largura + 8.;
            if habil && resposta.clicked() {
                clicados.push(acao);
            }
        }
        for acao in clicados {
            self.processar(acao, &ctx, fechar, pedido);
        }
    }
}

/// Pacote npm com versão: o do Registro já traz `@versão`; senão, acrescenta a versão.
/// Largura mínima de um botão do rodapé. "Configurar manual" tem 5,5 px a menos que o "Configure
/// manually" da régua (140,6 px): sem o mínimo, "Cancelar" ficaria 6 px à direita (casca.37).
fn largura_minima(rotulo: &str) -> f32 {
    if rotulo == "Configurar manual" {
        140.6
    } else {
        0.
    }
}

fn pacote_com_versao(pacote: &str, versao: &str) -> String {
    let tem_versao = pacote.get(1..).is_some_and(|resto| resto.contains('@'));
    if tem_versao || versao.is_empty() {
        pacote.to_owned()
    } else {
        format!("{pacote}@{versao}")
    }
}

/// Texto do campo, ou `None` se vazio.
fn opcional(texto: &str) -> Option<String> {
    let texto = texto.trim();
    (!texto.is_empty()).then(|| texto.to_owned())
}

/// Seletor de cor de destaque: bolinhas da régua; a escolhida tem anel, e clicar de novo desmarca.
fn seletor_cor(ui: &mut egui::Ui, cor: &mut String) {
    // Rótulo e ajuda à esquerda; "+" de 28x28 à direita. As cores abrem num popup (casca.51).
    let botao = ui
        .horizontal(|ui| {
            ui.add_space(16.);
            ui.vertical(|ui| {
                ui.label(
                    egui::RichText::new("Cor de destaque")
                        .font(fonte(14., false))
                        .color(TEXTO),
                );
                texto_linha(ui, "Marcador opcional mostrado no seletor.");
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add_space(16.);
                botao_cor(ui, cor)
            })
            .inner
        })
        .inner;
    egui::Popup::menu(&botao)
        .align(egui::RectAlign::BOTTOM_END)
        .show(|ui| {
            ui.horizontal(|ui| {
                for (hex, valor) in CORES {
                    let (rect, resposta) = ui.allocate_exact_size(vec2(28., 28.), Sense::click());
                    let resposta = resposta.on_hover_cursor(egui::CursorIcon::PointingHand);
                    resposta.widget_info(|| {
                        egui::WidgetInfo::labeled(
                            egui::WidgetType::Button,
                            true,
                            format!("Cor {hex}"),
                        )
                    });
                    let p = ui.painter();
                    p.circle_filled(rect.center(), 9., valor);
                    if *cor == hex {
                        p.circle_stroke(rect.center(), 12., Stroke::new(1.5_f32, TEXTO));
                    }
                    if resposta.clicked() {
                        hex.clone_into(cor);
                        ui.close();
                    }
                }
            });
        });
}

/// Botão "+" de 28x28; com cor escolhida, mostra a bolinha dessa cor no lugar do "+".
fn botao_cor(ui: &mut egui::Ui, cor: &str) -> egui::Response {
    let (rect, resposta) = ui.allocate_exact_size(vec2(28., 28.), Sense::click());
    let resposta = resposta.on_hover_cursor(egui::CursorIcon::PointingHand);
    resposta.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::Button, true, "Escolher cor de destaque")
    });
    let p = ui.painter();
    if resposta.hovered() {
        p.rect_filled(rect, CornerRadius::same(8), BOTAO_HOVER);
    }
    if let Some((_, valor)) = CORES.iter().find(|(hex, _)| *hex == cor) {
        p.circle_filled(rect.center(), 7., *valor);
    } else {
        imagem(
            ui,
            Icone::Mais.fonte_publica(),
            Rect::from_center_size(rect.center(), vec2(16., 16.)),
            if resposta.hovered() { TEXTO } else { FRACO },
        );
    }
    resposta
}

/// Deslocamento horizontal da coluna `col` (0 ou 1) na grade de cartões.
fn coluna(col: usize) -> f32 {
    f32::from(u8::try_from(col).unwrap_or(0)) * (CARTAO_LARGURA + CARTAO_GAP)
}

/// Linha de largura total do corpo, com `altura` fixa.
fn linha(ui: &mut egui::Ui, altura: f32) -> Rect {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), altura), Sense::hover());
    r
}

fn texto_linha(ui: &mut egui::Ui, texto: &str) {
    ui.label(
        egui::RichText::new(texto)
            .font(fonte(12., false))
            .color(FRACO),
    );
}

/// Divisor centralizado: texto de 12 px cinza entre duas linhas.
fn divisor(ui: &mut egui::Ui, texto: &str) {
    let largura = medir(ui, texto, fonte(12., false)).x;
    let r = linha(ui, 20.);
    let meio = r.center().x;
    let y = r.center().y;
    let metade = largura / 2. + 12.;
    let p = ui.painter();
    p.text(
        Pos2::new(meio, y),
        egui::Align2::CENTER_CENTER,
        texto,
        fonte(12., false),
        FRACO,
    );
    p.hline(r.left()..=(meio - metade), y, Stroke::new(1_f32, BORDA));
    p.hline((meio + metade)..=r.right(), y, Stroke::new(1_f32, BORDA));
}

/// Troca `currentColor` pela cor do texto (o logo some se ficar com a cor padrão do SVG).
fn pintar_currentcolor(svg: &[u8]) -> Vec<u8> {
    let cor = format!("#{:02x}{:02x}{:02x}", FRACO.r(), FRACO.g(), FRACO.b());
    String::from_utf8_lossy(svg)
        .replace("currentColor", &cor)
        .into_bytes()
}

/// Inicial do nome, num círculo: ícone de Agentes sem arte própria.
fn inicial(ui: &egui::Ui, rect: Rect, nome: &str) {
    let p = ui.painter();
    p.circle_filled(rect.center(), rect.width() / 2., BORDA);
    p.text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        nome.chars()
            .next()
            .unwrap_or('?')
            .to_uppercase()
            .to_string(),
        fonte(12., true),
        TEXTO,
    );
}

/// Título de seção (14 px) sobre um grupo de controles.
/// Título de nível `nivel` (heading do AccessKit) desenhado com o texto `texto`.
fn titulo_no(
    ui: &mut egui::Ui,
    rect: Rect,
    texto: &str,
    nivel: u8,
    fonte: egui::FontId,
    cor: Color32,
) {
    let resposta = ui.interact(rect, ui.id().with(("titulo", texto)), Sense::hover());
    resposta.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Label, true, texto));
    ui.ctx().accesskit_node_builder(resposta.id, |n| {
        n.set_role(egui::accesskit::Role::Heading);
        n.set_level(usize::from(nivel));
    });
    ui.painter().text(
        rect.left_center(),
        egui::Align2::LEFT_CENTER,
        texto,
        fonte,
        cor,
    );
}

/// Seletor de uma opção só (a "Origem do ACP"): caixa com borda e o valor à esquerda.
fn rotulo_secao(ui: &mut egui::Ui, texto: &str) {
    let r = linha(ui, 18.);
    let resposta = ui.interact(r, ui.id().with(("secao", texto)), Sense::hover());
    resposta.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Label, true, texto));
    ui.painter().text(
        r.left_center(),
        egui::Align2::LEFT_CENTER,
        texto,
        fonte(14., false),
        TEXTO,
    );
}

/// Link de 12 px com chevron, alinhado à esquerda ("Mostrar menos" / "Mostrar mais").
fn enlace(ui: &mut egui::Ui, rotulo: &str, subindo: bool) -> egui::Response {
    let largura = medir(ui, rotulo, fonte(12., false)).x;
    // Linha de 32 px com o botão de 24 px no topo, como a régua (o conteúdo seguinte vem 16 px depois).
    let r = linha(ui, 32.);
    let rect = Rect::from_min_size(r.left_top(), vec2(largura + 4. + 12., 24.));
    let resposta = ui
        .interact(rect, ui.id().with(("enlace", rotulo)), Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    resposta.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, rotulo));
    let cor = if resposta.hovered() { TEXTO } else { FRACO };
    let p = ui.painter();
    p.text(
        Pos2::new(rect.left(), rect.center().y),
        egui::Align2::LEFT_CENTER,
        rotulo,
        fonte(12., false),
        cor,
    );
    let c = Pos2::new(rect.left() + largura + 4. + 6., rect.center().y);
    let (ponta, base) = if subindo { (-2., 2.) } else { (2., -2.) };
    let traco = Stroke::new(1.25_f32, cor);
    p.line_segment([c + vec2(-4., base), c + vec2(0., ponta)], traco);
    p.line_segment([c + vec2(0., ponta), c + vec2(4., base)], traco);
    resposta
}

/// Botão secundário com "+" à esquerda do rótulo (casca.52: "Adicionar argumento/variável").
fn botao_com_mais(ui: &mut egui::Ui, direita: f32, topo: f32, rotulo: &str) -> egui::Response {
    let tamanho = 14.;
    let texto = medir(ui, rotulo, fonte(tamanho, false)).x;
    let largura = texto + 2. * 9. + 2. + 20.;
    let resposta = botao_de_largura(
        ui,
        direita,
        topo,
        largura,
        RODAPE_ALTURA,
        "",
        rotulo,
        tamanho,
        false,
    );
    let centro = resposta.rect.center();
    ui.painter().text(
        centro + vec2(10., 0.),
        egui::Align2::CENTER_CENTER,
        rotulo,
        fonte(tamanho, false),
        TEXTO,
    );
    imagem(
        ui,
        Icone::Mais.fonte_publica(),
        Rect::from_center_size(Pos2::new(centro.x - texto / 2., centro.y), vec2(14., 14.)),
        FRACO,
    );
    resposta
}

/// Botão fantasma: só texto, com fundo no hover e sem borda.
fn fantasma(
    ui: &mut egui::Ui,
    direita: f32,
    topo: f32,
    altura: f32,
    rotulo: &str,
    tamanho: f32,
) -> egui::Response {
    let largura = medir(ui, rotulo, fonte(tamanho, false)).x + 2. * 9.;
    let rect = Rect::from_min_size(Pos2::new(direita - largura, topo), vec2(largura, altura));
    let resposta = ui
        .interact(rect, ui.id().with(("fantasma", rotulo)), Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    resposta.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, rotulo));
    let p = ui.painter();
    if resposta.hovered() {
        p.rect_filled(rect, CornerRadius::same(8), BOTAO_HOVER);
    }
    let cor = if resposta.hovered() { TEXTO } else { FRACO };
    p.text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        rotulo,
        fonte(tamanho, false),
        cor,
    );
    resposta
}

/// "Buscar no Registro": fantasma de 24 px, 12 px e texto claro (régua).
fn buscar_no_registro(ui: &mut egui::Ui, r: Rect) -> egui::Response {
    let rotulo = "Buscar no Registro";
    let largura = medir(ui, rotulo, fonte(12., false)).x + 16.;
    let rect = Rect::from_min_size(Pos2::new(r.right() - largura, r.top()), vec2(largura, 24.));
    let resposta = ui
        .interact(rect, ui.id().with(("fantasma", rotulo)), Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    resposta.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, rotulo));
    let p = ui.painter();
    if resposta.hovered() {
        p.rect_filled(rect, CornerRadius::same(8), BOTAO_HOVER);
    }
    p.text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        rotulo,
        fonte(12., false),
        TEXTO,
    );
    resposta
}

/// "Sobre <nome>": link de 24x24 com o ícone external-link do Lucide.
fn sobre(ui: &mut egui::Ui, centro: Pos2, nome: &str) -> egui::Response {
    let rect = Rect::from_center_size(centro, vec2(24., 24.));
    let rotulo = format!("Sobre {nome}");
    let resposta = ui
        .interact(rect, ui.id().with(("sobre", nome)), Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(&rotulo);
    resposta.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Link, true, &rotulo));
    let cor = if resposta.hovered() { TEXTO } else { FRACO };
    imagem(
        ui,
        Icone::Externo.fonte_publica(),
        Rect::from_center_size(centro, vec2(16., 16.)),
        cor,
    );
    resposta
}

/// Campo da identidade: rótulo, caixa de texto e a dica abaixo.
/// Texto à esquerda de `rect` com nó de acessibilidade, como `texto_caixa` da primeira tela.
fn texto_no(ui: &mut egui::Ui, rect: Rect, texto: &str, fonte: egui::FontId, cor: Color32) {
    let resposta = ui.interact(rect, ui.id().with(("texto", texto)), Sense::hover());
    resposta.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Label, true, texto));
    ui.painter().text(
        rect.left_center(),
        egui::Align2::LEFT_CENTER,
        texto,
        fonte,
        cor,
    );
}

/// Deslocamento vertical da linha `i` (32 px: campo de 28 e 4 de espaço).
fn linha_de(i: usize) -> f32 {
    32. * f32::from(u16::try_from(i).unwrap_or(u16::MAX))
}

/// Moldura dos campos e do seletor da régua: branco 3,5%, borda branca 11%, raio 8.
fn moldura(pintor: &egui::Painter, rect: Rect) {
    pintor.rect(
        rect,
        CornerRadius::same(8),
        Color32::from_white_alpha(9),
        Stroke::new(1_f32, Color32::from_white_alpha(28)),
        StrokeKind::Inside,
    );
}

/// Campo de texto da régua: moldura em `rect` e o texto a 9 px da borda interna.
fn caixa_de_texto(ui: &mut egui::Ui, rect: Rect, valor: &mut String, dica: &str) -> egui::Response {
    moldura(ui.painter(), rect);
    let dentro = rect.shrink(1.);
    // Filho com o retângulo da caixa: `ui.put` mexe no cursor e empurra os campos seguintes.
    let mut caixa = ui.new_child(
        UiBuilder::new()
            .id_salt(("caixa_de_texto", dentro.min.x.to_bits(), dica))
            .max_rect(dentro),
    );
    caixa.add_sized(
        dentro.size(),
        egui::TextEdit::singleline(valor)
            .frame(false)
            .margin(egui::Margin::symmetric(9, 0))
            .vertical_align(egui::Align::Center)
            .text_color(TEXTO)
            .hint_text(egui::RichText::new(dica).color(FRACO))
            .font(fonte(14., false)),
    )
}

/// Campo do passo de configuração: rótulo e ajuda à esquerda (x=377), caixa de 222 px à direita
/// (x=840). A ajuda quebra em 430 px; cada linha a mais acrescenta 18 px ao bloco, como na régua.
/// Um bloco de uma linha ocupa 70 px de passo (a caixa fica 6 px abaixo do rótulo).
fn campo(ui: &mut egui::Ui, rotulo: &str, ajuda: &str, dica: &str, valor: &mut String) {
    let galeria = ui
        .painter()
        .layout(ajuda.to_owned(), fonte(12., false), FRACO, 430.);
    let linhas = u16::try_from(galeria.rows.len().max(1)).unwrap_or(u16::MAX);
    let altura = 62. + 18. * f32::from(linhas - 1);
    let (linha, _) = ui.allocate_exact_size(vec2(718., altura), Sense::hover());
    campo_em(ui, linha.min, rotulo, ajuda, dica, valor);
}

/// Campo com o rótulo em `origem` (x=361 do conteúdo, topo do rótulo): o mesmo desenho de `campo`,
/// sem ocupar o cursor, para os formulários posicionados pela régua.
fn campo_em(
    ui: &mut egui::Ui,
    origem: Pos2,
    rotulo: &str,
    ajuda: &str,
    dica: &str,
    valor: &mut String,
) {
    let galeria = ui
        .painter()
        .layout(ajuda.to_owned(), fonte(12., false), FRACO, 430.);
    let linhas = u16::try_from(galeria.rows.len().max(1)).unwrap_or(u16::MAX);
    // `texto_no`: o rótulo sai com um só nó de acessibilidade (sem TextRun).
    texto_no(
        ui,
        Rect::from_min_size(origem + vec2(16., 0.), vec2(430., 16.)),
        rotulo,
        fonte(14., false),
        TEXTO,
    );
    let ajuda_rect =
        Rect::from_min_size(origem + vec2(16., 22.), vec2(430., 18. * f32::from(linhas)));
    let resposta_ajuda = ui.interact(ajuda_rect, ui.id().with(("ajuda", rotulo)), Sense::hover());
    resposta_ajuda.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Label, true, ajuda));
    ui.painter().galley(ajuda_rect.min, galeria, FRACO);
    let resposta = caixa_de_texto(
        ui,
        Rect::from_min_size(origem + vec2(478., 5.), vec2(224., 28.)),
        valor,
        dica,
    );
    resposta.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::TextEdit, true, format!("Campo: {rotulo}"))
    });
}

#[test]
fn instalacao_manual_terminada_antes_do_retorno_grava_instancia() {
    let pasta = tempfile::tempdir().unwrap();
    let arquivo = pasta.path().join("agentes.json");
    let mut dialogo = Explorar {
        arquivo: Some(arquivo.clone()),
        ..Explorar::default()
    };
    let registro = r#"{
        "version": "1.0.0",
        "agents": [{
            "id": "nova", "name": "Nova", "version": "1.0.0", "description": "Nova",
            "distribution": {"uvx": {"package": "nova"}}
        }]
    }"#;
    let entrada = compativeis(registro).unwrap().pop().unwrap();
    dialogo.pendente(entrada, Sobrescritas::default());
    assert!(dialogo.adicionar(&egui::Context::default()).is_none());
    assert!(!dialogo.ocupando(), "uvx já terminou ao retornar");
    dialogo.sincronizar();
    assert!(matches!(dialogo.concluido, Some(Pedido::Adicionada { .. })));
    assert!(
        agentes::ler(&arquivo)
            .instancias
            .contains_key("acpRegistry_custom")
    );
}
