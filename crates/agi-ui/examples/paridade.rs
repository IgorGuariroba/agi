//! Adaptador de captura do AGI para a bancada de paridade (missão, Passo 0).
//!
//! Uso:
//!
//! ```text
//! cargo run --locked -p agi-ui --example paridade -- DIRETORIO LARGURA ALTURA claro|escuro [RÓTULO...]
//! ```
//!
//! Monta a UI real (`AppUi`) com a fixture vazia, escala 1 e o tamanho pedido em
//! px lógicos; clica, em ordem, no nó AccessKit de cada rótulo; e grava em
//! `DIRETORIO` (que já deve existir):
//!
//! - `agi.png`: o quadro final renderizado com wgpu;
//! - `agi.json`: os nós AccessKit visíveis, cada um como
//!   `{"nome", "papel", "x", "y", "largura", "altura"}` em px lógicos;
//! - `foco.json`: o nó com o foco do teclado, `{"nome", "papel", "anel"}` (`anel`: a UI pintou
//!   o anel de foco no último quadro, como `:focus-visible` na régua), ou `null` sem foco.
//!
//! O processo se reexecuta com `HOME`, `XDG_*` e `CODEX_HOME` numa pasta
//! temporária vazia, para não ler dados nem o tema do usuário.
//!
//! Os Agentes são executáveis falsos (`agentes_falsos`): a versão vem do executável real,
//! como na régua, mas nenhum login sai da máquina e nenhum navegador abre.
//!
//! `--registro=nova-stakpak`, antes dos rótulos, troca o Registro ACP pelo fixo com Nova e
//! Stakpak e instala com o instalador falso: o fluxo "Adicionar" chega ao passo 2 sem rede
//! (casca.50–51). Sem a opção, o Registro é o da rede e nada é instalado de verdade pelo AGI.
//!
//! Saída: 0 sucesso, 1 falha de execução, 2 uso inválido, 3 tema não suportado.
//! O AGI segue a paleta do Omarchy e, sem ela, desenha o tema escuro padrão;
//! ele não tem tema claro próprio, então `claro` sai com código 3.

use std::env;
use std::ffi::OsString;
use std::fmt;
use std::panic::{self, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

use agi_ui::atalhos::MapaAtalhos;
use agi_ui::tela::AppUi;
use agi_ui::transporte::TransporteMemoria;
use eframe::egui;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use egui_kittest::{Harness, HarnessBuilder};
use serde::Serialize;

/// Variável que marca o processo filho já isolado; o valor é a `HOME` isolada.
const MARCA_ISOLADO: &str = "AGI_PARIDADE_HOME_ISOLADA";
/// Passos máximos por rodada: o carregamento assíncrono de ícones pede alguns quadros.
const PASSOS_MAXIMOS: u64 = 8;
/// Esperas por um nó (100 ms cada): cobre a instalação falsa, que leva um instante.
const PASSOS_DE_ESPERA: u32 = 300;
const USO: &str = "uso: paridade DIRETORIO LARGURA ALTURA claro|escuro [RÓTULO...]";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tema {
    Claro,
    Escuro,
}

impl Tema {
    fn ler(texto: &str) -> Option<Self> {
        match texto {
            "claro" => Some(Self::Claro),
            "escuro" => Some(Self::Escuro),
            _ => None,
        }
    }

    const fn nome(self) -> &'static str {
        match self {
            Self::Claro => "claro",
            Self::Escuro => "escuro",
        }
    }

    /// Só o tema escuro existe no AGI sem paleta do Omarchy (`tela::visual`).
    const fn suportado(self) -> bool {
        matches!(self, Self::Escuro)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RegistroFixo {
    NovaStakpak,
}

#[derive(Debug, Clone, PartialEq)]
struct Pedido {
    diretorio: PathBuf,
    largura: f32,
    altura: f32,
    tema: Tema,
    registro: Option<RegistroFixo>,
    cliques: Vec<String>,
}

#[derive(Debug, PartialEq, Eq)]
enum Falha {
    Uso(String),
    TemaNaoSuportado(Tema),
    Execucao(String),
}

impl Falha {
    fn codigo(&self) -> u8 {
        match self {
            Self::Execucao(_) => 1,
            Self::Uso(_) => 2,
            Self::TemaNaoSuportado(_) => 3,
        }
    }
}

impl fmt::Display for Falha {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Uso(motivo) => write!(f, "{motivo}\n{USO}"),
            Self::TemaNaoSuportado(tema) => write!(
                f,
                "tema não suportado: {}; o AGI só desenha o tema escuro padrão quando não há paleta do Omarchy",
                tema.nome()
            ),
            Self::Execucao(motivo) => f.write_str(motivo),
        }
    }
}

/// Nó AccessKit em px lógicos, no formato que `scripts/paridade.py` lê.
#[derive(Debug, Clone, PartialEq, Serialize)]
struct No {
    nome: String,
    papel: String,
    x: f64,
    y: f64,
    largura: f64,
    altura: f64,
}

fn ler_dimensao(texto: &str, nome: &str) -> Result<f32, Falha> {
    match texto.parse::<u16>() {
        Ok(valor) if valor > 0 => Ok(f32::from(valor)),
        _ => Err(Falha::Uso(format!(
            "{nome} inválida: {texto:?} (inteiro de 1 a 65535)"
        ))),
    }
}

fn ler_pedido(argumentos: &[String]) -> Result<Pedido, Falha> {
    let [diretorio, largura, altura, tema, cliques @ ..] = argumentos else {
        return Err(Falha::Uso("faltam argumentos".into()));
    };
    let tema = Tema::ler(tema)
        .ok_or_else(|| Falha::Uso(format!("tema inválido: {tema:?} (claro ou escuro)")))?;
    // Opções vêm antes dos rótulos; nenhum rótulo começa com `--`.
    let mut registro = None;
    let mut restantes = cliques;
    while let Some((primeiro, depois)) = restantes.split_first() {
        let Some(valor) = primeiro.strip_prefix("--registro=") else {
            break;
        };
        registro = Some(match valor {
            "nova-stakpak" => RegistroFixo::NovaStakpak,
            _ => return Err(Falha::Uso(format!("registro fixo desconhecido: {valor:?}"))),
        });
        restantes = depois;
    }
    Ok(Pedido {
        diretorio: PathBuf::from(diretorio),
        largura: ler_dimensao(largura, "largura")?,
        altura: ler_dimensao(altura, "altura")?,
        tema,
        registro,
        cliques: restantes.to_vec(),
    })
}

/// Variáveis que apontam toda leitura de dados do usuário para `raiz`.
fn ambiente_isolado(raiz: &Path) -> Vec<(&'static str, PathBuf)> {
    let home = raiz.join("home");
    vec![
        ("HOME", home.clone()),
        ("XDG_CONFIG_HOME", home.join(".config")),
        ("XDG_STATE_HOME", home.join(".local/state")),
        ("XDG_DATA_HOME", home.join(".local/share")),
        ("XDG_CACHE_HOME", home.join(".cache")),
        ("XDG_RUNTIME_DIR", raiz.join("run")),
        ("CODEX_HOME", home.join(".codex")),
        (MARCA_ISOLADO, home),
    ]
}

/// Variável herdada que faria a UI abrir um Projeto real.
const REMOVIDA: &str = "AGI_PROJETO";

fn processo_isolado() -> bool {
    match (env::var_os(MARCA_ISOLADO), env::var_os("HOME")) {
        (Some(marca), Some(home)) => marca == home,
        _ => false,
    }
}

/// Executa `programa` com toda leitura de dados do usuário apontada para `raiz`.
fn executar_isolado(programa: &Path, argumentos: &[String], raiz: &Path) -> Result<u8, Falha> {
    let mut comando = Command::new(programa);
    comando.args(argumentos).env_remove(REMOVIDA);
    for (nome, caminho) in ambiente_isolado(raiz) {
        std::fs::create_dir_all(&caminho)
            .map_err(|e| Falha::Execucao(format!("{}: {e}", caminho.display())))?;
        comando.env(nome, caminho);
    }
    let estado = comando
        .status()
        .map_err(|e| Falha::Execucao(format!("falha ao reexecutar isolado: {e}")))?;
    Ok(estado
        .code()
        .and_then(|c| u8::try_from(c).ok())
        .unwrap_or(1))
}

/// Reexecuta este binário numa pasta temporária isolada e devolve o código do filho.
fn reexecutar_isolado(argumentos: &[String]) -> Result<u8, Falha> {
    let raiz = tempfile::Builder::new()
        .prefix("agi-paridade-")
        .tempdir()
        .map_err(|e| Falha::Execucao(format!("não foi possível criar a pasta isolada: {e}")))?;
    let programa = env::current_exe()
        .map_err(|e| Falha::Execucao(format!("executável atual desconhecido: {e}")))?;
    executar_isolado(&programa, argumentos, raiz.path())
}

struct Captura {
    app: AppUi<TransporteMemoria>,
    fontes: bool,
}

/// Registro fixo do `--registro=nova-stakpak`: só Nova (npx) e Stakpak (binary), sem rede.
const REGISTRO_NOVA_STAKPAK: &str = r#"{
  "version": "1.0.0",
  "agents": [
    {"id": "nova", "name": "Nova", "version": "1.1.71", "description": "Agente npx",
     "repository": "https://example.com/nova", "website": "https://nova.example.com",
     "distribution": {"npx": {"package": "@compass-ai/nova@1.1.71"}}},
    {"id": "stakpak", "name": "Stakpak", "version": "0.3.88", "description": "Agente binário",
     "repository": "https://example.com/stakpak", "website": "https://stakpak.example.com",
     "distribution": {"binary": {
        "linux-x86_64": {"archive": "https://example.invalid/stakpak.tar.gz", "cmd": "./stakpak"},
        "linux-aarch64": {"archive": "https://example.invalid/stakpak-arm.tar.gz", "cmd": "./stakpak"}}}}
  ]
}"#;

/// `PATH` em que a régua procura os Agentes reais (`scripts/paridade.py`).
const PATH_DA_REGUA: &str = "/usr/bin:/bin";

/// Grava em `pasta` os falsos `claude`, `codex`, `agy` e `xdg-open`.
///
/// `--version` repassa ao executável real, como a régua lê. Fora isso, nenhum Agente está
/// conectado; o login imprime um link de teste e espera, sem rede; o `xdg-open` falha, como o
/// `window.open` bloqueado da régua (`casca.17`).
fn agentes_falsos(pasta: &Path) -> Result<(), Falha> {
    let erro = |e: std::io::Error| Falha::Execucao(format!("{}: {e}", pasta.display()));
    std::fs::create_dir_all(pasta).map_err(erro)?;
    let links = [
        ("claude", "https://claude.ai/oauth/authorize?paridade"),
        ("codex", "https://auth.openai.com/oauth/authorize?paridade"),
        ("agy", "https://accounts.google.com/o/oauth2/auth?paridade"),
    ];
    for (nome, link) in links {
        let script = format!(
            "#!/bin/sh\n\
             [ \"$1\" = --version ] && PATH={PATH_DA_REGUA} exec {nome} --version\n\
             case \"$*\" in *status*) exit 1;; esac\n\
             echo '{link}'\nexec sleep 3600\n"
        );
        escrever_executavel(&pasta.join(nome), &script).map_err(erro)?;
    }
    escrever_executavel(&pasta.join("xdg-open"), "#!/bin/sh\nexit 1\n").map_err(erro)?;
    Ok(())
}

fn escrever_executavel(caminho: &Path, script: &str) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt as _;
    std::fs::write(caminho, script)?;
    std::fs::set_permissions(caminho, std::fs::Permissions::from_mode(0o755))
}

/// Pasta dos Agentes falsos, dentro da `HOME` isolada.
fn pasta_dos_agentes() -> Result<PathBuf, Falha> {
    let home = env::var_os("HOME").ok_or_else(|| Falha::Execucao("HOME ausente".into()))?;
    let pasta = PathBuf::from(home).join(".agentes-falsos");
    agentes_falsos(&pasta)?;
    Ok(pasta)
}

/// UI real com a fixture vazia: nenhum Projeto, nenhuma Thread, daemon conectado e os
/// Agentes falsos de `agentes`.
fn montar(
    largura: f32,
    altura: f32,
    agentes: PathBuf,
    registro: Option<RegistroFixo>,
    construtor: HarnessBuilder<Captura>,
) -> Harness<'static, Captura> {
    let app = AppUi::new(
        TransporteMemoria::new(true),
        MapaAtalhos::default(),
        agi_ui::caminhos::caminho_atalhos(env::var_os("XDG_CONFIG_HOME"), env::var_os("HOME")).ok(),
    )
    .com_executaveis_de_agentes(agentes);
    let app = match registro {
        Some(RegistroFixo::NovaStakpak) => app
            .com_registro_acp_fixo(REGISTRO_NOVA_STAKPAK)
            .com_instalador_falso(agi_ui::tela::InstaladorFalso::default()),
        None => app,
    };
    // Preferências na home isolada: sem arquivo, é o primeiro uso do app.
    let captura = Captura { app, fontes: false };
    construtor
        .with_size(egui::vec2(largura, altura))
        .with_pixels_per_point(1.0)
        .with_max_steps(PASSOS_MAXIMOS)
        .build_state(
            |ctx, c: &mut Captura| {
                if !c.fontes {
                    agi_ui::tela::visual::fonte(ctx);
                    c.fontes = true;
                }
                c.app.desenhar(ctx);
            },
            captura,
        )
}

/// Roda até assentar; animações contínuas (spinner) não impedem a captura.
fn assentar(harness: &mut Harness<'_, Captura>) {
    if harness.try_run().is_err() {
        eprintln!("aviso: a UI não assentou em {PASSOS_MAXIMOS} passos; capturando assim mesmo");
    }
}

/// Acha o nó com `rotulo` (o único do rótulo ou, com rótulos repetidos, o único botão) e
/// devolve o centro dele em px lógicos. Com `clique`, clica nele: o ponteiro fica no centro,
/// como o mouse real da régua.
fn centro_do_rotulo(
    harness: &mut Harness<'_, Captura>,
    rotulo: &str,
    clique: bool,
) -> Result<egui::Pos2, Falha> {
    let centro = {
        let todos: Vec<_> = harness.query_all_by_label(rotulo).collect();
        let botoes: Vec<usize> = todos
            .iter()
            .enumerate()
            .filter(|(_, n)| n.accesskit_node().role() == egui::accesskit::Role::Button)
            .map(|(i, _)| i)
            .collect();
        let posicao = match (todos.len(), botoes.as_slice()) {
            (0, _) => {
                return Err(Falha::Execucao(format!(
                    "nenhum nó com o rótulo {rotulo:?}"
                )));
            }
            (1, _) => 0,
            (_, [unico]) => *unico,
            (total, _) => {
                return Err(Falha::Execucao(format!(
                    "rótulo {rotulo:?} ambíguo: {total} nós, {} botões",
                    botoes.len()
                )));
            }
        };
        let alvo = &todos[posicao];
        let centro = alvo
            .accesskit_node()
            .bounding_box()
            .map(|r| {
                // Coordenadas de tela cabem folgadas em f32.
                #[allow(clippy::cast_possible_truncation)]
                egui::pos2(
                    f64::midpoint(r.x0, r.x1) as f32,
                    f64::midpoint(r.y0, r.y1) as f32,
                )
            })
            .ok_or_else(|| Falha::Execucao(format!("{rotulo:?} sem caixa")))?;
        if clique {
            alvo.click();
        }
        centro
    };
    assentar(harness);
    Ok(centro)
}

/// Clica no nó e devolve o centro dele.
fn clicar(harness: &mut Harness<'_, Captura>, rotulo: &str) -> Result<egui::Pos2, Falha> {
    centro_do_rotulo(harness, rotulo, true)
}

/// `passar=<rótulo>`: o ponteiro entra no controle e fica sobre ele (hover), sem clique.
fn passar(harness: &mut Harness<'_, Captura>, rotulo: &str) -> Result<egui::Pos2, Falha> {
    let centro = centro_do_rotulo(harness, rotulo, false)?;
    harness.event(egui::Event::PointerMoved(centro));
    assentar(harness);
    Ok(centro)
}

/// `tab=<n>` e `tecla=<Enter|Esc|Espaço>`: teclas para o widget com foco, como na régua.
fn tecla(harness: &mut Harness<'_, Captura>, nome: &str, vezes: usize) -> Result<(), Falha> {
    let tecla = match nome {
        "Tab" => egui::Key::Tab,
        "Enter" => egui::Key::Enter,
        "Esc" => egui::Key::Escape,
        "Espaço" => egui::Key::Space,
        _ => return Err(Falha::Execucao(format!("tecla desconhecida: {nome:?}"))),
    };
    for _ in 0..vezes {
        harness.key_press(tecla);
        assentar(harness);
    }
    Ok(())
}

/// Espera até um nó com `rotulo` aparecer (fluxo que instala em segundo plano), sem clicar.
fn esperar(harness: &mut Harness<'_, Captura>, rotulo: &str) -> Result<(), Falha> {
    for _ in 0..PASSOS_DE_ESPERA {
        if harness.query_all_by_label(rotulo).next().is_some() {
            assentar(harness);
            return Ok(());
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
        assentar(harness);
    }
    Err(Falha::Execucao(format!("o nó {rotulo:?} não apareceu")))
}

/// `digitar=<texto>`: substitui o conteúdo do widget focado (o clique anterior o focou), como
/// `Input.insertText` na régua: seleciona tudo e digita o texto.
fn digitar(harness: &mut Harness<'_, Captura>, texto: &str) {
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    assentar(harness);
    harness.event(egui::Event::Text(texto.to_owned()));
    assentar(harness);
}

fn executar_roteiro(harness: &mut Harness<'_, Captura>, cliques: &[String]) -> Result<(), Falha> {
    assentar(harness);
    let mut ponteiro = None;
    for passo in cliques {
        if let Some(nome) = passo.strip_prefix("espera=") {
            esperar(harness, nome)?;
        } else if let Some(texto) = passo.strip_prefix("digitar=") {
            digitar(harness, texto);
        } else if let Some(rotulo) = passo.strip_prefix("passar=") {
            ponteiro = Some(passar(harness, rotulo)?);
        } else if let Some(vezes) = passo.strip_prefix("tab=") {
            let vezes = vezes
                .parse()
                .map_err(|_| Falha::Execucao(format!("tab= inválido: {vezes:?}")))?;
            tecla(harness, "Tab", vezes)?;
        } else if let Some(nome) = passo.strip_prefix("tecla=") {
            tecla(harness, nome, 1)?;
        } else {
            ponteiro = Some(clicar(harness, passo)?);
        }
    }
    if !cliques.is_empty() {
        // Dá tempo às leituras em segundo plano disparadas pelos cliques (versão do Agente).
        for _ in 0..10 {
            std::thread::sleep(std::time::Duration::from_millis(100));
            assentar(harness);
        }
    }
    // Como na régua, o ponteiro fica sobre o último controle clicado (a barra de rolagem do
    // diálogo aparece com ele sobre a área); sem clique, fora da janela.
    match ponteiro {
        Some(pos) => harness.event(egui::Event::PointerMoved(pos)),
        None => harness.remove_cursor(),
    }
    assentar(harness);
    Ok(())
}

fn tema_desenhado(harness: &Harness<'_, Captura>) -> Tema {
    if harness.ctx.style().visuals.dark_mode {
        Tema::Escuro
    } else {
        Tema::Claro
    }
}

fn nos(harness: &Harness<'_, Captura>) -> Vec<No> {
    let raiz = harness.root();
    std::iter::once(raiz.accesskit_node())
        .chain(raiz.children_recursive().map(|n| n.accesskit_node()))
        .filter(|n| !n.is_hidden())
        .filter_map(|n| {
            let caixa = n.bounding_box()?;
            Some(No {
                // `Role::Label` guarda o texto em `value`, não em `label`.
                nome: n
                    .label()
                    .filter(|l| !l.is_empty())
                    .or_else(|| n.value())
                    .unwrap_or_default(),
                papel: format!("{:?}", n.role()),
                x: caixa.x0,
                y: caixa.y0,
                largura: caixa.width(),
                altura: caixa.height(),
            })
        })
        .collect()
}

/// Nó com o foco do teclado e se a UI pintou o anel dele, no formato de `foco.json`.
#[derive(Debug, Serialize)]
struct Foco {
    nome: String,
    papel: String,
    anel: bool,
}

/// Lê o foco após um quadro novo: o anel é o que `anel_de_foco` registrou nesse quadro.
#[expect(
    clippy::redundant_closure_for_method_calls,
    reason = "o tipo do nó vem de accesskit_consumer, que não é dependência direta"
)]
fn foco(harness: &mut Harness<'_, Captura>) -> Option<Foco> {
    let _ = agi_ui::tela::anel_de_foco(&harness.ctx);
    harness.step();
    let anel = agi_ui::tela::anel_de_foco(&harness.ctx).is_some();
    let raiz = harness.root();
    std::iter::once(raiz.accesskit_node())
        .chain(raiz.children_recursive().map(|n| n.accesskit_node()))
        .find(|n| n.is_focused())
        .map(|n| Foco {
            nome: n
                .label()
                .filter(|l| !l.is_empty())
                .or_else(|| n.value())
                .unwrap_or_default(),
            papel: format!("{:?}", n.role()),
            anel,
        })
}

fn gravar_json(diretorio: &Path, nos: &[No]) -> Result<(), Falha> {
    let texto = serde_json::to_string_pretty(nos)
        .map_err(|e| Falha::Execucao(format!("falha ao serializar os nós: {e}")))?;
    let caminho = diretorio.join("agi.json");
    std::fs::write(&caminho, texto + "\n")
        .map_err(|e| Falha::Execucao(format!("{}: {e}", caminho.display())))
}

fn construtor_wgpu() -> Result<HarnessBuilder<Captura>, Falha> {
    // O renderizador entra em pânico se não houver adaptador; vira erro legível.
    panic::catch_unwind(AssertUnwindSafe(|| Harness::builder().wgpu()))
        .map_err(|_| Falha::Execucao("nenhum adaptador wgpu disponível para renderizar".into()))
}

fn capturar(pedido: &Pedido) -> Result<(), Falha> {
    if !pedido.tema.suportado() {
        return Err(Falha::TemaNaoSuportado(pedido.tema));
    }
    if !pedido.diretorio.is_dir() {
        return Err(Falha::Uso(format!(
            "diretório inexistente: {}",
            pedido.diretorio.display()
        )));
    }
    // `reiniciar` fecha a UI e abre outra sobre a mesma pasta: o estado ativado persiste.
    let mut segmentos: Vec<&[String]> = pedido.cliques.split(|c| c == "reiniciar").collect();
    let ultimo = segmentos.pop().unwrap_or(&[]);
    for segmento in segmentos {
        let mut antiga = montar(
            pedido.largura,
            pedido.altura,
            pasta_dos_agentes()?,
            pedido.registro,
            construtor_wgpu()?,
        );
        executar_roteiro(&mut antiga, segmento)?;
    }
    let mut harness = montar(
        pedido.largura,
        pedido.altura,
        pasta_dos_agentes()?,
        pedido.registro,
        construtor_wgpu()?,
    );
    executar_roteiro(&mut harness, ultimo)?;
    let foco = foco(&mut harness);
    let desenhado = tema_desenhado(&harness);
    if desenhado != pedido.tema {
        return Err(Falha::Execucao(format!(
            "a UI desenhou o tema {}, não {}",
            desenhado.nome(),
            pedido.tema.nome()
        )));
    }
    let imagem = harness
        .render()
        .map_err(|e| Falha::Execucao(format!("falha ao renderizar com wgpu: {e}")))?;
    let caminho = pedido.diretorio.join("agi.png");
    imagem
        .save(&caminho)
        .map_err(|e| Falha::Execucao(format!("{}: {e}", caminho.display())))?;
    gravar_json(&pedido.diretorio, &nos(&harness))?;
    let texto = serde_json::to_string_pretty(&foco)
        .map_err(|e| Falha::Execucao(format!("falha ao serializar o foco: {e}")))?;
    let caminho = pedido.diretorio.join("foco.json");
    std::fs::write(&caminho, texto + "\n")
        .map_err(|e| Falha::Execucao(format!("{}: {e}", caminho.display())))
}

fn executar(argumentos: &[String]) -> Result<u8, Falha> {
    let pedido = ler_pedido(argumentos)?;
    if !pedido.tema.suportado() {
        return Err(Falha::TemaNaoSuportado(pedido.tema));
    }
    if processo_isolado() {
        capturar(&pedido).map(|()| 0)
    } else {
        reexecutar_isolado(argumentos)
    }
}

fn main() -> ExitCode {
    let argumentos: Result<Vec<String>, OsString> =
        env::args_os().skip(1).map(OsString::into_string).collect();
    let resultado = argumentos
        .map_err(|a| Falha::Uso(format!("argumento não UTF-8: {}", a.display())))
        .and_then(|a| executar(&a));
    match resultado {
        Ok(codigo) => ExitCode::from(codigo),
        Err(falha) => {
            eprintln!("paridade: {falha}");
            ExitCode::from(falha.codigo())
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    fn args(lista: &[&str]) -> Vec<String> {
        lista.iter().map(ToString::to_string).collect()
    }

    /// Garante que o teste rode com `HOME` isolada: fora dela, reexecuta só este
    /// teste no próprio binário isolado e devolve `false` para o chamador sair.
    fn isolado(teste: &str) -> bool {
        if processo_isolado() {
            return true;
        }
        let raiz = tempfile::tempdir().unwrap();
        let codigo = executar_isolado(
            &env::current_exe().unwrap(),
            &args(&[&format!("testes::{teste}"), "--exact", "--include-ignored"]),
            raiz.path(),
        )
        .unwrap();
        assert_eq!(codigo, 0, "o teste {teste} falhou no processo isolado");
        false
    }

    fn harness_sem_gpu(largura: f32, altura: f32) -> Harness<'static, Captura> {
        montar(
            largura,
            altura,
            pasta_dos_agentes().unwrap(),
            None,
            Harness::builder(),
        )
    }

    #[test]
    fn le_pedido_completo_com_cliques_em_ordem() {
        let pedido = ler_pedido(&args(&["/tmp/x", "1440", "900", "escuro", "A", "B c"])).unwrap();
        assert_eq!(
            pedido,
            Pedido {
                diretorio: PathBuf::from("/tmp/x"),
                largura: 1440.,
                altura: 900.,
                tema: Tema::Escuro,
                registro: None,
                cliques: args(&["A", "B c"]),
            }
        );
    }

    #[test]
    fn le_registro_fixo_antes_dos_cliques() {
        let pedido = ler_pedido(&args(&[
            "/tmp/x",
            "1440",
            "900",
            "escuro",
            "--registro=nova-stakpak",
            "A",
        ]))
        .unwrap();
        assert_eq!(pedido.registro, Some(RegistroFixo::NovaStakpak));
        assert_eq!(pedido.cliques, args(&["A"]));
    }

    #[test]
    fn rejeita_uso_invalido_com_codigo_2() {
        for entrada in [
            args(&["/tmp/x", "1440", "900"]),
            args(&["/tmp/x", "0", "900", "escuro"]),
            args(&["/tmp/x", "1440", "-1", "escuro"]),
            args(&["/tmp/x", "1440.5", "900", "escuro"]),
            args(&["/tmp/x", "1440", "900", "sepia"]),
        ] {
            let falha = ler_pedido(&entrada).unwrap_err();
            assert_eq!(falha.codigo(), 2, "{entrada:?}: {falha}");
        }
    }

    #[test]
    fn tema_claro_e_reportado_como_nao_suportado_antes_de_isolar() {
        let falha = executar(&args(&["/inexistente", "1024", "768", "claro"])).unwrap_err();
        assert_eq!(falha, Falha::TemaNaoSuportado(Tema::Claro));
        assert_eq!(falha.codigo(), 3);
        assert!(falha.to_string().contains("tema não suportado: claro"));
    }

    #[test]
    fn ambiente_isolado_aponta_tudo_para_a_raiz() {
        let raiz = Path::new("/r");
        let ambiente = ambiente_isolado(raiz);
        for (nome, caminho) in &ambiente {
            assert!(
                caminho.starts_with(raiz),
                "{nome} fora da raiz: {caminho:?}"
            );
        }
        let nomes: Vec<_> = ambiente.iter().map(|(n, _)| *n).collect();
        for exigida in [
            "HOME",
            "XDG_CONFIG_HOME",
            "XDG_STATE_HOME",
            "XDG_RUNTIME_DIR",
            "CODEX_HOME",
            MARCA_ISOLADO,
        ] {
            assert!(nomes.contains(&exigida), "falta {exigida}");
        }
        let home = &ambiente[0].1;
        assert_eq!(ambiente.last().map(|(_, c)| c), Some(home));
    }

    #[test]
    fn fixture_vazia_desenha_tema_escuro_e_nos_em_px_logicos() {
        if !isolado("fixture_vazia_desenha_tema_escuro_e_nos_em_px_logicos") {
            return;
        }
        let mut h = harness_sem_gpu(1280., 900.);
        executar_roteiro(&mut h, &[]).unwrap();
        assert_eq!(tema_desenhado(&h), Tema::Escuro);
        let nos = nos(&h);
        // Primeiro uso: a configuração inicial de Agentes na coluna de 720 px centrada.
        let direita = nos.iter().map(|n| n.x + n.largura).fold(0., f64::max);
        assert!((direita - 1000.).abs() < 0.5, "borda direita {direita}");
        let titulo = nos
            .iter()
            .find(|n| n.papel == "Heading")
            .expect("título presente");
        assert!((titulo.x - 280.).abs() < 0.5, "título em {}", titulo.x);
        assert!(
            nos.iter()
                .any(|n| n.nome == "Iniciar sem Agente" && n.papel == "Button")
        );
        for no in &nos {
            assert!(no.x >= 0. && no.y >= 0., "{no:?}");
            assert!(
                no.x + no.largura <= 1280.5 && no.y + no.altura <= 900.5,
                "{no:?}"
            );
        }
    }

    #[test]
    fn clique_por_rotulo_muda_a_ui_real() {
        if !isolado("clique_por_rotulo_muda_a_ui_real") {
            return;
        }
        let mut h = harness_sem_gpu(1440., 900.);
        assert!(h.query_by_label("Atualizador indisponível.").is_none());
        executar_roteiro(&mut h, &args(&["Iniciar sem Agente", "Atualizações"])).unwrap();
        assert!(h.query_by_label("Atualizador indisponível.").is_some());
        let texto = nos(&h)
            .into_iter()
            .find(|n| n.nome == "Atualizador indisponível.")
            .expect("texto do painel no JSON");
        assert_eq!(texto.papel, "Label");
    }

    #[test]
    fn rotulo_ausente_falha_sem_capturar() {
        if !isolado("rotulo_ausente_falha_sem_capturar") {
            return;
        }
        let mut h = harness_sem_gpu(1024., 768.);
        let falha = executar_roteiro(&mut h, &args(&["Rótulo que não existe"])).unwrap_err();
        assert_eq!(falha.codigo(), 1);
        assert!(falha.to_string().contains("nenhum nó"));
    }

    #[test]
    fn agentes_falsos_nao_conectam_nem_abrem_o_navegador() {
        let pasta = tempfile::tempdir().unwrap();
        agentes_falsos(pasta.path()).unwrap();
        let roda = |nome: &str, argumentos: &[&str]| {
            Command::new(pasta.path().join(nome))
                .args(argumentos)
                .status()
                .unwrap()
                .success()
        };
        assert!(!roda("claude", &["auth", "status"]));
        assert!(!roda("codex", &["login", "status"]));
        assert!(!roda("xdg-open", &["https://claude.ai"]));
    }

    #[test]
    fn json_tem_o_formato_combinado() {
        let pasta = tempfile::tempdir().unwrap();
        let no = No {
            nome: "Enviar".into(),
            papel: "Button".into(),
            x: 1.,
            y: 2.5,
            largura: 30.,
            altura: 24.,
        };
        gravar_json(pasta.path(), std::slice::from_ref(&no)).unwrap();
        let lido: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(pasta.path().join("agi.json")).unwrap())
                .unwrap();
        assert_eq!(
            lido,
            serde_json::json!([{
                "nome": "Enviar", "papel": "Button",
                "x": 1.0, "y": 2.5, "largura": 30.0, "altura": 24.0
            }])
        );
    }

    /// Exige um adaptador wgpu (ausente no CI); rode com `--ignored`.
    #[test]
    #[ignore = "exige adaptador wgpu; rode com --ignored"]
    fn captura_completa_grava_png_e_json_do_tamanho_pedido() {
        if !isolado("captura_completa_grava_png_e_json_do_tamanho_pedido") {
            return;
        }
        let pasta = tempfile::tempdir().unwrap();
        let pedido = ler_pedido(&args(&[
            pasta.path().to_str().unwrap(),
            "768",
            "900",
            "escuro",
        ]))
        .unwrap();
        capturar(&pedido).unwrap();
        let imagem = image::open(pasta.path().join("agi.png")).unwrap();
        assert_eq!((imagem.width(), imagem.height()), (768, 900));
        let nos: Vec<serde_json::Value> =
            serde_json::from_str(&std::fs::read_to_string(pasta.path().join("agi.json")).unwrap())
                .unwrap();
        assert!(nos.iter().any(|n| n["nome"] == "Pedido"));
    }
}
