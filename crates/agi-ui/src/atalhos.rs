//! Atalhos de teclado configuráveis (estrutura M2.7).
//!
//! Armazena o mapa de [`AcaoAtalho`] para [`CombinacaoTeclas`], valida
//! conflitos antes de aplicar alterações e persiste em JSON legível.

use std::collections::{BTreeMap, HashMap};
use std::fmt;
use std::fs;
use std::io;
use std::path::Path;

use eframe::egui;
use serde::{Deserialize, Serialize};

/// Ação disparada por atalho de teclado na interface.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AcaoAtalho {
    Localizar,
    PesquisarProjeto,
    AtualizarPagina,
    Endereco,
    Aumentar,
    MaisZoom,
    Diminuir,
    ZoomPadrao,

    TerminalAnterior,
    TerminalSeguinte,
    Dividir,
    DividirVertical,
    NovoTerminal,
    FecharTerminal,

    EnviarPedido,
    InterromperTurno,
    AprovarPendente,
    RecusarPendente,
    NovaThread,
    FocarBusca,
    AlternarBarraLateral,
    Detalhes,
    Gaveta,
    Superficies,
    AbrirExternamente,
    ProximaThread,
    ThreadAnterior,
    VoltarThread,
    AvancarThread,
    AbrirAtalhos,
    Modelos,
    Modo,
    Esforco,
    Uso,
    Arquivos,
    Diff,
    Navegador,
    Ampliar,
    NovoPainel,
    FecharPainel,
    Reabrir,
    NovaLocal,
    NovaAlternativa,
    SemProjeto,
    Concluir,
    CopiarReferencia,
    Ir1,
    Ir2,
    Ir3,
    Ir4,
    Ir5,
    Ir6,
    Ir7,
    Ir8,
    Ir9,
}

impl AcaoAtalho {
    /// Todas as ações suportadas, em ordem fixa para exibição e edição.
    pub const TODAS: [Self; 55] = [
        Self::Localizar,
        Self::PesquisarProjeto,
        Self::AtualizarPagina,
        Self::Endereco,
        Self::Aumentar,
        Self::MaisZoom,
        Self::Diminuir,
        Self::ZoomPadrao,
        Self::TerminalAnterior,
        Self::TerminalSeguinte,
        Self::Dividir,
        Self::DividirVertical,
        Self::NovoTerminal,
        Self::FecharTerminal,
        Self::EnviarPedido,
        Self::InterromperTurno,
        Self::AprovarPendente,
        Self::RecusarPendente,
        Self::NovaThread,
        Self::FocarBusca,
        Self::AlternarBarraLateral,
        Self::Detalhes,
        Self::Gaveta,
        Self::Superficies,
        Self::AbrirExternamente,
        Self::ProximaThread,
        Self::ThreadAnterior,
        Self::VoltarThread,
        Self::AvancarThread,
        Self::AbrirAtalhos,
        Self::Modelos,
        Self::Modo,
        Self::Esforco,
        Self::Uso,
        Self::Arquivos,
        Self::Diff,
        Self::Navegador,
        Self::Ampliar,
        Self::NovoPainel,
        Self::FecharPainel,
        Self::Reabrir,
        Self::NovaLocal,
        Self::NovaAlternativa,
        Self::SemProjeto,
        Self::Concluir,
        Self::CopiarReferencia,
        Self::Ir1,
        Self::Ir2,
        Self::Ir3,
        Self::Ir4,
        Self::Ir5,
        Self::Ir6,
        Self::Ir7,
        Self::Ir8,
        Self::Ir9,
    ];

    pub(crate) const fn navegador(self) -> bool {
        matches!(
            self,
            Self::AtualizarPagina
                | Self::Endereco
                | Self::Aumentar
                | Self::MaisZoom
                | Self::Diminuir
                | Self::ZoomPadrao
        )
    }
    pub(crate) const fn terminal(self) -> bool {
        matches!(
            self,
            Self::TerminalAnterior
                | Self::TerminalSeguinte
                | Self::Dividir
                | Self::DividirVertical
                | Self::NovoTerminal
                | Self::FecharTerminal
        )
    }

    pub(crate) const fn aceita_foco(self, terminal: bool) -> bool {
        matches!(
            self,
            Self::Gaveta | Self::Superficies | Self::AlternarBarraLateral | Self::Ampliar
        ) || self.terminal() == terminal
    }

    /// Rótulo legível exibido na interface.
    #[must_use]
    pub const fn rotulo(self) -> &'static str {
        match self {
            Self::TerminalAnterior => "Terminal anterior",
            Self::TerminalSeguinte => "Próximo terminal",
            Self::Dividir => "Dividir terminal",
            Self::DividirVertical => "Dividir terminal verticalmente",
            Self::NovoTerminal => "Novo terminal",
            Self::FecharTerminal => "Fechar terminal",
            Self::Localizar => "Localizar na conversa ou na página",
            Self::PesquisarProjeto => "Pesquisar no projeto",
            Self::AtualizarPagina => "Atualizar página",
            Self::Endereco => "Focar endereço",
            Self::Aumentar => "Aumentar zoom",
            Self::MaisZoom => "Aumentar zoom com +",
            Self::Diminuir => "Diminuir zoom",
            Self::ZoomPadrao => "Restaurar zoom",
            Self::EnviarPedido => "Enviar pedido",
            Self::InterromperTurno => "Interromper Turno",
            Self::AprovarPendente => "Aprovar pendência ativa",
            Self::RecusarPendente => "Recusar pendência ativa",
            Self::NovaThread => "Nova Thread",
            Self::FocarBusca => "Paleta de comandos",
            Self::AlternarBarraLateral => "Mostrar ou ocultar barra lateral",
            Self::Detalhes => "Alternar detalhes da thread",
            Self::Gaveta => "Alternar gaveta do terminal",
            Self::Superficies => "Alternar painel direito",
            Self::AbrirExternamente => "Abrir projeto no aplicativo selecionado",
            Self::ProximaThread => "Próxima Thread",
            Self::ThreadAnterior => "Thread anterior",
            Self::VoltarThread => "Voltar no histórico",
            Self::AvancarThread => "Avançar no histórico",
            Self::AbrirAtalhos => "Abrir atalhos",
            Self::Modelos => "Selecionar modelo",
            Self::Modo => "Selecionar modo de acesso",
            Self::Esforco => "Selecionar esforço",
            Self::Uso => "Abrir uso",
            Self::Arquivos => "Abrir arquivos",
            Self::Diff => "Alternar diff",
            Self::Navegador => "Alternar navegador",
            Self::Ampliar => "Maximizar ou restaurar painel direito",
            Self::NovoPainel => "Nova aba do painel direito",
            Self::FecharPainel => "Fechar aba do painel direito",
            Self::Reabrir => "Reabrir última aba fechada",
            Self::NovaLocal => "Nova conversa local",
            Self::NovaAlternativa => "Nova conversa no projeto",
            Self::SemProjeto => "Nova conversa sem projeto",
            Self::Concluir => "Concluir thread",
            Self::CopiarReferencia => "Copiar referência da thread",
            Self::Ir1 => "Ir para a thread 1",
            Self::Ir2 => "Ir para a thread 2",
            Self::Ir3 => "Ir para a thread 3",
            Self::Ir4 => "Ir para a thread 4",
            Self::Ir5 => "Ir para a thread 5",
            Self::Ir6 => "Ir para a thread 6",
            Self::Ir7 => "Ir para a thread 7",
            Self::Ir8 => "Ir para a thread 8",
            Self::Ir9 => "Ir para a thread 9",
        }
    }

    /// Combinação padrão usada quando não há configuração personalizada.
    #[must_use]
    pub const fn padrao(self) -> CombinacaoTeclas {
        match self {
            Self::TerminalAnterior => CombinacaoTeclas {
                ctrl: true,
                alt: true,
                shift: false,
                tecla: TeclaAtalho::BracketLeft,
            },
            Self::TerminalSeguinte => CombinacaoTeclas {
                ctrl: true,
                alt: true,
                shift: false,
                tecla: TeclaAtalho::BracketRight,
            },
            Self::DividirVertical => CombinacaoTeclas::ctrl_shift(TeclaAtalho::D),
            Self::Localizar => CombinacaoTeclas::ctrl(TeclaAtalho::F),
            Self::PesquisarProjeto => CombinacaoTeclas::ctrl_shift(TeclaAtalho::F),
            Self::AtualizarPagina => CombinacaoTeclas::ctrl(TeclaAtalho::R),
            Self::Endereco => CombinacaoTeclas::ctrl(TeclaAtalho::L),
            Self::Aumentar => CombinacaoTeclas::ctrl(TeclaAtalho::Igual),
            Self::MaisZoom => CombinacaoTeclas::ctrl_shift(TeclaAtalho::Igual),
            Self::Diminuir => CombinacaoTeclas::ctrl(TeclaAtalho::Menos),
            Self::ZoomPadrao => CombinacaoTeclas::ctrl(TeclaAtalho::Num0),
            Self::EnviarPedido => CombinacaoTeclas::ctrl(TeclaAtalho::Enter),
            Self::InterromperTurno => CombinacaoTeclas::simples(TeclaAtalho::Escape),
            Self::AprovarPendente => CombinacaoTeclas::ctrl_shift(TeclaAtalho::Y),
            Self::RecusarPendente => CombinacaoTeclas::ctrl_shift(TeclaAtalho::R),
            Self::NovoTerminal | Self::NovaThread => CombinacaoTeclas::ctrl(TeclaAtalho::N),
            Self::FocarBusca => CombinacaoTeclas::ctrl(TeclaAtalho::K),
            Self::AlternarBarraLateral => CombinacaoTeclas::ctrl(TeclaAtalho::B),
            Self::Detalhes => CombinacaoTeclas::ctrl_shift(TeclaAtalho::B),
            Self::Gaveta => CombinacaoTeclas::ctrl(TeclaAtalho::J),
            Self::AbrirExternamente => CombinacaoTeclas::ctrl(TeclaAtalho::O),
            Self::Superficies => CombinacaoTeclas {
                alt: true,
                ..CombinacaoTeclas::ctrl(TeclaAtalho::B)
            },
            Self::ProximaThread => CombinacaoTeclas::ctrl_shift(TeclaAtalho::BracketRight),
            Self::ThreadAnterior => CombinacaoTeclas::ctrl_shift(TeclaAtalho::BracketLeft),
            Self::VoltarThread => CombinacaoTeclas::ctrl(TeclaAtalho::BracketLeft),
            Self::AvancarThread => CombinacaoTeclas::ctrl(TeclaAtalho::BracketRight),
            Self::Modelos => CombinacaoTeclas::ctrl_shift(TeclaAtalho::M),
            Self::Modo => CombinacaoTeclas::ctrl_shift(TeclaAtalho::A),
            Self::Esforco => CombinacaoTeclas::ctrl_shift(TeclaAtalho::E),
            Self::Uso => CombinacaoTeclas::ctrl(TeclaAtalho::U),
            Self::Arquivos => CombinacaoTeclas::ctrl(TeclaAtalho::P),
            Self::Dividir | Self::Diff => CombinacaoTeclas::ctrl(TeclaAtalho::D),
            Self::Navegador => CombinacaoTeclas::ctrl_shift(TeclaAtalho::J),
            Self::Ampliar => CombinacaoTeclas {
                alt: true,
                ..CombinacaoTeclas::ctrl(TeclaAtalho::E)
            },
            Self::NovoPainel => CombinacaoTeclas::ctrl(TeclaAtalho::T),
            Self::FecharTerminal | Self::FecharPainel => CombinacaoTeclas::ctrl(TeclaAtalho::W),
            Self::Reabrir => CombinacaoTeclas::ctrl_shift(TeclaAtalho::T),
            Self::NovaLocal => CombinacaoTeclas::ctrl_shift(TeclaAtalho::N),
            Self::NovaAlternativa => CombinacaoTeclas::ctrl_shift(TeclaAtalho::O),
            Self::SemProjeto => CombinacaoTeclas {
                alt: true,
                ..CombinacaoTeclas::ctrl(TeclaAtalho::N)
            },
            Self::Concluir => CombinacaoTeclas::ctrl_shift(TeclaAtalho::S),
            Self::CopiarReferencia => CombinacaoTeclas::ctrl_shift(TeclaAtalho::C),
            Self::Ir1 => CombinacaoTeclas::ctrl(TeclaAtalho::Num1),
            Self::Ir2 => CombinacaoTeclas::ctrl(TeclaAtalho::Num2),
            Self::Ir3 => CombinacaoTeclas::ctrl(TeclaAtalho::Num3),
            Self::Ir4 => CombinacaoTeclas::ctrl(TeclaAtalho::Num4),
            Self::Ir5 => CombinacaoTeclas::ctrl(TeclaAtalho::Num5),
            Self::Ir6 => CombinacaoTeclas::ctrl(TeclaAtalho::Num6),
            Self::Ir7 => CombinacaoTeclas::ctrl(TeclaAtalho::Num7),
            Self::Ir8 => CombinacaoTeclas::ctrl(TeclaAtalho::Num8),
            Self::Ir9 => CombinacaoTeclas::ctrl(TeclaAtalho::Num9),
            Self::AbrirAtalhos => CombinacaoTeclas::ctrl(TeclaAtalho::Comma),
        }
    }
}

/// Teclas principais aceitas na configuração de atalhos.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum TeclaAtalho {
    Enter,
    Escape,
    Tab,
    Space,
    A,
    B,
    C,
    D,
    E,
    F,
    G,
    H,
    I,
    J,
    K,
    L,
    M,
    N,
    O,
    P,
    Q,
    R,
    S,
    T,
    U,
    V,
    W,
    X,
    Y,
    Z,
    Num0,
    Num1,
    Num2,
    Num3,
    Num4,
    Num5,
    Num6,
    Num7,
    Num8,
    Num9,
    F1,
    F2,
    F3,
    F4,
    F5,
    F6,
    F7,
    F8,
    F9,
    F10,
    F11,
    F12,
    ArrowUp,
    ArrowDown,
    Comma,
    Period,
    Igual,
    Menos,
    Slash,
    BracketLeft,
    BracketRight,
}

impl TeclaAtalho {
    /// Converte para a tecla correspondente do `egui`.
    #[must_use]
    pub const fn para_egui(self) -> egui::Key {
        match self {
            Self::Enter => egui::Key::Enter,
            Self::Escape => egui::Key::Escape,
            Self::Tab => egui::Key::Tab,
            Self::Space => egui::Key::Space,
            Self::A => egui::Key::A,
            Self::B => egui::Key::B,
            Self::C => egui::Key::C,
            Self::D => egui::Key::D,
            Self::E => egui::Key::E,
            Self::F => egui::Key::F,
            Self::G => egui::Key::G,
            Self::H => egui::Key::H,
            Self::I => egui::Key::I,
            Self::J => egui::Key::J,
            Self::K => egui::Key::K,
            Self::L => egui::Key::L,
            Self::M => egui::Key::M,
            Self::N => egui::Key::N,
            Self::O => egui::Key::O,
            Self::P => egui::Key::P,
            Self::Q => egui::Key::Q,
            Self::R => egui::Key::R,
            Self::S => egui::Key::S,
            Self::T => egui::Key::T,
            Self::U => egui::Key::U,
            Self::V => egui::Key::V,
            Self::W => egui::Key::W,
            Self::X => egui::Key::X,
            Self::Y => egui::Key::Y,
            Self::Z => egui::Key::Z,
            Self::Num0 => egui::Key::Num0,
            Self::Num1 => egui::Key::Num1,
            Self::Num2 => egui::Key::Num2,
            Self::Num3 => egui::Key::Num3,
            Self::Num4 => egui::Key::Num4,
            Self::Num5 => egui::Key::Num5,
            Self::Num6 => egui::Key::Num6,
            Self::Num7 => egui::Key::Num7,
            Self::Num8 => egui::Key::Num8,
            Self::Num9 => egui::Key::Num9,
            Self::F1 => egui::Key::F1,
            Self::F2 => egui::Key::F2,
            Self::F3 => egui::Key::F3,
            Self::F4 => egui::Key::F4,
            Self::F5 => egui::Key::F5,
            Self::F6 => egui::Key::F6,
            Self::F7 => egui::Key::F7,
            Self::F8 => egui::Key::F8,
            Self::F9 => egui::Key::F9,
            Self::F10 => egui::Key::F10,
            Self::F11 => egui::Key::F11,
            Self::F12 => egui::Key::F12,
            Self::ArrowUp => egui::Key::ArrowUp,
            Self::ArrowDown => egui::Key::ArrowDown,
            Self::Comma => egui::Key::Comma,
            Self::Period => egui::Key::Period,
            Self::Igual => egui::Key::Equals,
            Self::Menos => egui::Key::Minus,
            Self::Slash => egui::Key::Slash,
            Self::BracketLeft => egui::Key::OpenBracket,
            Self::BracketRight => egui::Key::CloseBracket,
        }
    }

    /// Converte uma tecla do `egui` para [`TeclaAtalho`], se suportada.
    #[must_use]
    pub const fn de_egui(key: egui::Key) -> Option<Self> {
        Some(match key {
            egui::Key::Enter => Self::Enter,
            egui::Key::Escape => Self::Escape,
            egui::Key::Tab => Self::Tab,
            egui::Key::Space => Self::Space,
            egui::Key::A => Self::A,
            egui::Key::B => Self::B,
            egui::Key::C => Self::C,
            egui::Key::D => Self::D,
            egui::Key::E => Self::E,
            egui::Key::F => Self::F,
            egui::Key::G => Self::G,
            egui::Key::H => Self::H,
            egui::Key::I => Self::I,
            egui::Key::J => Self::J,
            egui::Key::K => Self::K,
            egui::Key::L => Self::L,
            egui::Key::M => Self::M,
            egui::Key::N => Self::N,
            egui::Key::O => Self::O,
            egui::Key::P => Self::P,
            egui::Key::Q => Self::Q,
            egui::Key::R => Self::R,
            egui::Key::S => Self::S,
            egui::Key::T => Self::T,
            egui::Key::U => Self::U,
            egui::Key::V => Self::V,
            egui::Key::W => Self::W,
            egui::Key::X => Self::X,
            egui::Key::Y => Self::Y,
            egui::Key::Z => Self::Z,
            egui::Key::Num0 => Self::Num0,
            egui::Key::Num1 => Self::Num1,
            egui::Key::Num2 => Self::Num2,
            egui::Key::Num3 => Self::Num3,
            egui::Key::Num4 => Self::Num4,
            egui::Key::Num5 => Self::Num5,
            egui::Key::Num6 => Self::Num6,
            egui::Key::Num7 => Self::Num7,
            egui::Key::Num8 => Self::Num8,
            egui::Key::Num9 => Self::Num9,
            egui::Key::F1 => Self::F1,
            egui::Key::F2 => Self::F2,
            egui::Key::F3 => Self::F3,
            egui::Key::F4 => Self::F4,
            egui::Key::F5 => Self::F5,
            egui::Key::F6 => Self::F6,
            egui::Key::F7 => Self::F7,
            egui::Key::F8 => Self::F8,
            egui::Key::F9 => Self::F9,
            egui::Key::F10 => Self::F10,
            egui::Key::F11 => Self::F11,
            egui::Key::F12 => Self::F12,
            egui::Key::ArrowUp => Self::ArrowUp,
            egui::Key::ArrowDown => Self::ArrowDown,
            egui::Key::Comma => Self::Comma,
            egui::Key::Period => Self::Period,
            egui::Key::Equals | egui::Key::Plus => Self::Igual,
            egui::Key::Minus => Self::Menos,
            egui::Key::Slash => Self::Slash,
            egui::Key::OpenBracket => Self::BracketLeft,
            egui::Key::CloseBracket => Self::BracketRight,
            _ => return None,
        })
    }

    /// Analisa o nome textual de uma tecla (insensível a maiúsculas).
    ///
    /// # Errors
    ///
    /// Falha se o texto não identificar uma tecla reconhecida.
    pub fn parse(texto: &str) -> Result<Self, ErroAtalho> {
        let limpa = texto.trim();
        let minuscula = limpa.to_ascii_lowercase();
        let tecla = match minuscula.as_str() {
            "enter" | "return" => Self::Enter,
            "esc" | "escape" => Self::Escape,
            "tab" => Self::Tab,
            "space" | "espaco" | "espaço" => Self::Space,
            "a" => Self::A,
            "b" => Self::B,
            "c" => Self::C,
            "d" => Self::D,
            "e" => Self::E,
            "f" => Self::F,
            "g" => Self::G,
            "h" => Self::H,
            "i" => Self::I,
            "j" => Self::J,
            "k" => Self::K,
            "l" => Self::L,
            "m" => Self::M,
            "n" => Self::N,
            "o" => Self::O,
            "p" => Self::P,
            "q" => Self::Q,
            "r" => Self::R,
            "s" => Self::S,
            "t" => Self::T,
            "u" => Self::U,
            "v" => Self::V,
            "w" => Self::W,
            "x" => Self::X,
            "y" => Self::Y,
            "z" => Self::Z,
            "0" | "num0" => Self::Num0,
            "1" | "num1" => Self::Num1,
            "2" | "num2" => Self::Num2,
            "3" | "num3" => Self::Num3,
            "4" | "num4" => Self::Num4,
            "5" | "num5" => Self::Num5,
            "6" | "num6" => Self::Num6,
            "7" | "num7" => Self::Num7,
            "8" | "num8" => Self::Num8,
            "9" | "num9" => Self::Num9,
            "f1" => Self::F1,
            "f2" => Self::F2,
            "f3" => Self::F3,
            "f4" => Self::F4,
            "f5" => Self::F5,
            "f6" => Self::F6,
            "f7" => Self::F7,
            "f8" => Self::F8,
            "f9" => Self::F9,
            "f10" => Self::F10,
            "f11" => Self::F11,
            "f12" => Self::F12,
            "up" | "arrowup" => Self::ArrowUp,
            "down" | "arrowdown" => Self::ArrowDown,
            "," | "comma" => Self::Comma,
            "." | "period" => Self::Period,
            "=" | "equal" => Self::Igual,
            "-" | "minus" => Self::Menos,
            "/" | "slash" => Self::Slash,
            "[" | "bracketleft" | "openbracket" => Self::BracketLeft,
            "]" | "bracketright" | "closebracket" => Self::BracketRight,
            _ => {
                return Err(ErroAtalho::SintaxeInvalida(format!(
                    "tecla desconhecida: {limpa:?}"
                )));
            }
        };
        Ok(tecla)
    }

    const fn nome_canonico(self) -> &'static str {
        match self {
            Self::Enter => "Enter",
            Self::Escape => "Esc",
            Self::Tab => "Tab",
            Self::Space => "Space",
            Self::A => "A",
            Self::B => "B",
            Self::C => "C",
            Self::D => "D",
            Self::E => "E",
            Self::F => "F",
            Self::G => "G",
            Self::H => "H",
            Self::I => "I",
            Self::J => "J",
            Self::K => "K",
            Self::L => "L",
            Self::M => "M",
            Self::N => "N",
            Self::O => "O",
            Self::P => "P",
            Self::Q => "Q",
            Self::R => "R",
            Self::S => "S",
            Self::T => "T",
            Self::U => "U",
            Self::V => "V",
            Self::W => "W",
            Self::X => "X",
            Self::Y => "Y",
            Self::Z => "Z",
            Self::Num0 => "0",
            Self::Num1 => "1",
            Self::Num2 => "2",
            Self::Num3 => "3",
            Self::Num4 => "4",
            Self::Num5 => "5",
            Self::Num6 => "6",
            Self::Num7 => "7",
            Self::Num8 => "8",
            Self::Num9 => "9",
            Self::F1 => "F1",
            Self::F2 => "F2",
            Self::F3 => "F3",
            Self::F4 => "F4",
            Self::F5 => "F5",
            Self::F6 => "F6",
            Self::F7 => "F7",
            Self::F8 => "F8",
            Self::F9 => "F9",
            Self::F10 => "F10",
            Self::F11 => "F11",
            Self::F12 => "F12",
            Self::ArrowUp => "Up",
            Self::ArrowDown => "Down",
            Self::Comma => ",",
            Self::Period => ".",
            Self::Igual => "=",
            Self::Menos => "-",
            Self::Slash => "/",
            Self::BracketLeft => "[",
            Self::BracketRight => "]",
        }
    }
}

impl fmt::Display for TeclaAtalho {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.nome_canonico())
    }
}

/// Combinação de modificadores + tecla principal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct CombinacaoTeclas {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub tecla: TeclaAtalho,
}

impl CombinacaoTeclas {
    /// Cria uma combinação simples sem modificadores.
    #[must_use]
    pub const fn simples(tecla: TeclaAtalho) -> Self {
        Self {
            ctrl: false,
            alt: false,
            shift: false,
            tecla,
        }
    }

    /// Cria `Ctrl+<tecla>`.
    #[must_use]
    pub const fn ctrl(tecla: TeclaAtalho) -> Self {
        Self {
            ctrl: true,
            alt: false,
            shift: false,
            tecla,
        }
    }

    /// Cria `Ctrl+Shift+<tecla>`.
    #[must_use]
    pub const fn ctrl_shift(tecla: TeclaAtalho) -> Self {
        Self {
            ctrl: true,
            alt: false,
            shift: true,
            tecla,
        }
    }

    /// Cria `Alt+<tecla>`.
    #[must_use]
    pub const fn alt(tecla: TeclaAtalho) -> Self {
        Self {
            ctrl: false,
            alt: true,
            shift: false,
            tecla,
        }
    }

    /// Analisa textos como `"Ctrl+Enter"`, `"Ctrl+Shift+A"`, `"Esc"` ou `"Alt+Down"`.
    ///
    /// # Errors
    ///
    /// Falha se a combinação estiver vazia ou contiver uma tecla ou sequência de modificadores
    /// inválida.
    pub fn parse(texto: &str) -> Result<Self, ErroAtalho> {
        let limpa = texto.trim();
        if limpa.is_empty() {
            return Err(ErroAtalho::SintaxeInvalida("atalho vazio".into()));
        }

        let mut ctrl = false;
        let mut alt = false;
        let mut shift = false;
        let mut tecla: Option<TeclaAtalho> = None;

        for parte in limpa.split('+') {
            let token = parte.trim();
            if token.is_empty() {
                return Err(ErroAtalho::SintaxeInvalida(format!(
                    "parte vazia em {limpa:?}"
                )));
            }
            match token.to_ascii_lowercase().as_str() {
                "ctrl" | "control" | "cmd" | "command" => ctrl = true,
                "alt" | "option" => alt = true,
                "shift" => shift = true,
                _ => {
                    if tecla.is_some() {
                        return Err(ErroAtalho::SintaxeInvalida(format!(
                            "mais de uma tecla principal em {limpa:?}"
                        )));
                    }
                    tecla = Some(TeclaAtalho::parse(token)?);
                }
            }
        }

        let Some(tecla) = tecla else {
            return Err(ErroAtalho::SintaxeInvalida(format!(
                "nenhuma tecla principal em {limpa:?}"
            )));
        };

        Ok(Self {
            ctrl,
            alt,
            shift,
            tecla,
        })
    }

    /// Evita capturar digitação comum quando um campo de texto está focado.
    #[must_use]
    pub const fn permite_em_campo_texto(self) -> bool {
        self.ctrl || self.alt || matches!(self.tecla, TeclaAtalho::Escape)
    }

    /// Confere se um evento de tecla do `egui` corresponde exatamente a esta combinação.
    #[must_use]
    pub fn corresponde_egui(self, modifiers: egui::Modifiers, key: egui::Key) -> bool {
        let ctrl_ativo = modifiers.ctrl || modifiers.command;
        ctrl_ativo == self.ctrl
            && modifiers.alt == self.alt
            && modifiers.shift == self.shift
            && TeclaAtalho::de_egui(key) == Some(self.tecla)
    }
}

impl fmt::Display for CombinacaoTeclas {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.ctrl {
            f.write_str("Ctrl+")?;
        }
        if self.alt {
            f.write_str("Alt+")?;
        }
        if self.shift {
            f.write_str("Shift+")?;
        }
        write!(f, "{}", self.tecla)
    }
}

/// Erro ao validar, carregar ou gravar o mapa de atalhos.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ErroAtalho {
    SintaxeInvalida(String),
    Conflito {
        existente: AcaoAtalho,
        combinacao: CombinacaoTeclas,
    },
    Io(String),
    Json(String),
}

impl fmt::Display for ErroAtalho {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::SintaxeInvalida(msg) => write!(f, "atalho inválido: {msg}"),
            Self::Conflito {
                existente,
                combinacao,
            } => write!(
                f,
                "conflito de atalho: {combinacao} já está atribuído a \"{}\"",
                existente.rotulo()
            ),
            Self::Io(msg) => write!(f, "arquivo de atalhos: {msg}"),
            Self::Json(msg) => write!(f, "JSON de atalhos inválido: {msg}"),
        }
    }
}

impl std::error::Error for ErroAtalho {}

/// Mapa completo de atalhos sem conflitos entre ações.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MapaAtalhos {
    mapa: BTreeMap<AcaoAtalho, CombinacaoTeclas>,
}

impl Default for MapaAtalhos {
    fn default() -> Self {
        let mapa = AcaoAtalho::TODAS
            .into_iter()
            .map(|acao| (acao, acao.padrao()))
            .collect();
        Self { mapa }
    }
}

impl MapaAtalhos {
    /// Combinação configurada para a ação informada.
    #[must_use]
    pub fn combinacao(&self, acao: AcaoAtalho) -> CombinacaoTeclas {
        self.mapa
            .get(&acao)
            .copied()
            .unwrap_or_else(|| acao.padrao())
    }

    /// Ação atribuída à combinação informada, se houver.
    #[must_use]
    pub fn acao_para(&self, combinacao: CombinacaoTeclas) -> Option<AcaoAtalho> {
        self.mapa
            .iter()
            .find_map(|(&acao, &comb)| (comb == combinacao && !acao.terminal()).then_some(acao))
    }

    /// Atualiza uma ação se não houver conflito com outra ação.
    ///
    /// # Errors
    ///
    /// Falha se outra ação usar a mesma combinação em um contexto de foco compartilhado.
    pub fn definir(
        &mut self,
        acao: AcaoAtalho,
        combinacao: CombinacaoTeclas,
    ) -> Result<(), ErroAtalho> {
        if let Some((&existente, _)) = self.mapa.iter().find(|&(&outra, &comb)| {
            outra != acao
                && comb == combinacao
                && [true, false]
                    .into_iter()
                    .any(|f| outra.aceita_foco(f) && acao.aceita_foco(f))
        }) {
            return Err(ErroAtalho::Conflito {
                existente,
                combinacao,
            });
        }
        self.mapa.insert(acao, combinacao);
        Ok(())
    }

    /// Valida e aplica um conjunto completo de atalhos de forma atômica.
    ///
    /// # Errors
    ///
    /// Falha se alguma combinação for inválida ou se o mapa resultante contiver conflitos.
    pub fn aplicar_lote(&mut self, entradas: &[(AcaoAtalho, String)]) -> Result<(), ErroAtalho> {
        let mut candidato = self.mapa.clone();
        for (acao, texto) in entradas {
            let comb = CombinacaoTeclas::parse(texto)?;
            candidato.insert(*acao, comb);
        }
        validar_sem_conflitos(&candidato)?;
        self.mapa = candidato;
        Ok(())
    }

    /// Restaura todas as ações aos atalhos padrão.
    pub fn restaurar_padroes(&mut self) {
        *self = Self::default();
    }

    /// Serializa os atalhos em JSON legível.
    ///
    /// # Errors
    ///
    /// Falha se o mapa de atalhos não puder ser serializado em JSON.
    pub fn serializar_json(&self) -> Result<String, ErroAtalho> {
        let legivel: BTreeMap<AcaoAtalho, String> = self
            .mapa
            .iter()
            .map(|(&acao, &comb)| (acao, comb.to_string()))
            .collect();
        serde_json::to_string_pretty(&legivel).map_err(|e| ErroAtalho::Json(e.to_string()))
    }

    /// Carrega atalhos de JSON fazendo merge sobre os padrões e validando conflitos.
    ///
    /// # Errors
    ///
    /// Falha se o JSON for inválido ou se os atalhos forem inválidos ou conflitantes.
    pub fn carregar_json(texto: &str) -> Result<Self, ErroAtalho> {
        let overrides: BTreeMap<AcaoAtalho, String> =
            serde_json::from_str(texto).map_err(|e| ErroAtalho::Json(e.to_string()))?;
        let mut candidato = Self::default().mapa;
        for (acao, valor) in overrides {
            let comb = CombinacaoTeclas::parse(&valor)?;
            candidato.insert(acao, comb);
        }
        validar_sem_conflitos(&candidato)?;
        Ok(Self { mapa: candidato })
    }

    /// Carrega atalhos de disco; se o arquivo ainda não existir, retorna os padrões.
    ///
    /// # Errors
    ///
    /// Falha se o arquivo não puder ser lido ou contiver uma configuração inválida. Um arquivo
    /// ausente resulta nos atalhos padrão.
    pub fn carregar_arquivo(caminho: &Path) -> Result<Self, ErroAtalho> {
        match fs::read_to_string(caminho) {
            Ok(texto) => Self::carregar_json(&texto),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(ErroAtalho::Io(e.to_string())),
        }
    }

    /// Grava os atalhos em disco criando os diretórios pais se necessário.
    ///
    /// # Errors
    ///
    /// Falha ao criar o diretório, serializar os atalhos ou gravar o arquivo.
    pub fn salvar_arquivo(&self, caminho: &Path) -> Result<(), ErroAtalho> {
        if let Some(dir) = caminho.parent() {
            fs::create_dir_all(dir).map_err(|e| ErroAtalho::Io(e.to_string()))?;
        }
        let json = self.serializar_json()?;
        fs::write(caminho, format!("{json}\n")).map_err(|e| ErroAtalho::Io(e.to_string()))
    }

    /// Consome do `egui` o primeiro evento de tecla que dispare uma ação válida
    /// no contexto atual, evitando que o widget focado receba a tecla (ex.: `\n`
    /// em `Ctrl+Enter`).
    pub fn consumir_acao(
        &self,
        ctx: &egui::Context,
        em_campo_texto: bool,
        pode_executar: impl Fn(AcaoAtalho) -> bool,
    ) -> Option<AcaoAtalho> {
        ctx.input_mut(|input| {
            let mut encontrado: Option<(usize, AcaoAtalho)> = None;
            for (indice, evento) in input.events.iter().enumerate() {
                if let egui::Event::Key {
                    key,
                    pressed: true,
                    repeat: false,
                    modifiers,
                    ..
                } = evento
                    && let Some(acao) = AcaoAtalho::TODAS.into_iter().find(|&acao| {
                        let comb = self.combinacao(acao);
                        (!em_campo_texto || comb.permite_em_campo_texto())
                            && comb.corresponde_egui(*modifiers, *key)
                            && pode_executar(acao)
                    })
                {
                    encontrado = Some((indice, acao));
                    break;
                }
            }
            if let Some((indice, acao)) = encontrado {
                input.events.remove(indice);
                Some(acao)
            } else {
                None
            }
        })
    }
}

fn validar_sem_conflitos(mapa: &BTreeMap<AcaoAtalho, CombinacaoTeclas>) -> Result<(), ErroAtalho> {
    for terminal in [true, false] {
        let mut vistos = HashMap::new();
        for (&acao, &comb) in mapa {
            if acao.aceita_foco(terminal)
                && let Some(existente) = vistos.insert(comb, acao)
            {
                return Err(ErroAtalho::Conflito {
                    existente,
                    combinacao: comb,
                });
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod testes {
    use std::sync::atomic::{AtomicU32, Ordering};
    use std::time::{SystemTime, UNIX_EPOCH};

    use super::*;

    fn dir_temp() -> std::path::PathBuf {
        static CONTADOR: AtomicU32 = AtomicU32::new(0);
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.subsec_nanos());
        let n = CONTADOR.fetch_add(1, Ordering::Relaxed);
        let dir =
            std::env::temp_dir().join(format!("agi-atalhos-{}-{n}-{nanos}", std::process::id()));
        fs::create_dir(&dir).expect("diretório temporário");
        dir
    }

    #[test]
    fn parse_e_display_canonico() {
        let comb = CombinacaoTeclas::parse("cmd + shift + a").expect("parse");
        assert_eq!(comb.to_string(), "Ctrl+Shift+A");

        let esc = CombinacaoTeclas::parse("Escape").expect("parse esc");
        assert_eq!(esc.to_string(), "Esc");

        let virgula = CombinacaoTeclas::parse("ctrl+comma").expect("parse comma");
        assert_eq!(virgula.to_string(), "Ctrl+,");

        let seta = CombinacaoTeclas::parse("alt+arrowdown").expect("parse down");
        assert_eq!(seta.to_string(), "Alt+Down");

        assert!(CombinacaoTeclas::parse("").is_err());
        assert!(CombinacaoTeclas::parse("Ctrl+").is_err());
        assert!(CombinacaoTeclas::parse("Ctrl+A+B").is_err());
        assert!(CombinacaoTeclas::parse("Ctrl+Desconhecida").is_err());
    }

    #[test]
    fn mapa_padrao_nao_tem_conflitos_e_recusa_duplicata() {
        let mut mapa = MapaAtalhos::default();
        let conflito = mapa
            .definir(AcaoAtalho::NovaThread, AcaoAtalho::FocarBusca.padrao())
            .expect_err("conflito deve falhar");
        assert!(matches!(
            conflito,
            ErroAtalho::Conflito {
                existente: AcaoAtalho::FocarBusca,
                ..
            }
        ));
    }

    #[test]
    fn aplicar_lote_permite_troca_e_rejeita_conflito_atomicamente() {
        let mut mapa = MapaAtalhos::default();
        let antes = mapa.clone();

        // Conflito parcial não altera nada no mapa.
        let err = mapa
            .aplicar_lote(&[
                (AcaoAtalho::NovaThread, "Ctrl+Shift+I".into()),
                (AcaoAtalho::FocarBusca, "Ctrl+Shift+I".into()),
            ])
            .expect_err("duplicata no lote deve falhar");
        assert!(matches!(err, ErroAtalho::Conflito { .. }));
        assert_eq!(mapa, antes);

        // Troca mútua entre duas ações funciona atomicamente.
        mapa.aplicar_lote(&[
            (AcaoAtalho::NovaThread, "Ctrl+K".into()),
            (AcaoAtalho::FocarBusca, "Ctrl+N".into()),
        ])
        .expect("troca atômica");
        assert_eq!(
            mapa.combinacao(AcaoAtalho::NovaThread),
            CombinacaoTeclas::ctrl(TeclaAtalho::K)
        );
        assert_eq!(
            mapa.combinacao(AcaoAtalho::FocarBusca),
            CombinacaoTeclas::ctrl(TeclaAtalho::N)
        );
    }

    #[test]
    fn json_faz_merge_sobre_padroes_e_persiste_em_disco() {
        let carregado = MapaAtalhos::carregar_json(r#"{"nova_thread":"Ctrl+Shift+I"}"#)
            .expect("carregar json parcial");
        assert_eq!(
            carregado.combinacao(AcaoAtalho::NovaThread).to_string(),
            "Ctrl+Shift+I"
        );
        assert_eq!(
            carregado.combinacao(AcaoAtalho::EnviarPedido).to_string(),
            "Ctrl+Enter"
        );

        let dir = dir_temp();
        let arquivo = dir.join("aninhado/atalhos.json");
        assert_eq!(
            MapaAtalhos::carregar_arquivo(&arquivo).expect("arquivo ausente usa padrões"),
            MapaAtalhos::default()
        );
        carregado.salvar_arquivo(&arquivo).expect("salvar");
        let lido = MapaAtalhos::carregar_arquivo(&arquivo).expect("recarregar");
        assert_eq!(lido, carregado);
        let _ = fs::remove_dir_all(dir);
    }

    /// Nome, `parse`, `para_egui` e `de_egui` são tabelas escritas à mão: se
    /// divergirem, o atalho salvo em disco não é o que o teclado dispara.
    #[test]
    fn toda_tecla_concorda_entre_nome_parse_e_egui() {
        let teclas = [
            "Enter", "Esc", "Tab", "Space", "A", "B", "C", "D", "E", "F", "G", "H", "I", "J", "K",
            "L", "M", "N", "O", "P", "Q", "R", "S", "T", "U", "V", "W", "X", "Y", "Z", "0", "1",
            "2", "3", "4", "5", "6", "7", "8", "9", "F1", "F2", "F3", "F4", "F5", "F6", "F7", "F8",
            "F9", "F10", "F11", "F12", "Up", "Down", ",", ".", "/", "[", "]",
        ];
        let mut vistas = std::collections::HashSet::new();
        for nome in teclas {
            let tecla = TeclaAtalho::parse(nome).expect(nome);
            assert_eq!(tecla.to_string(), nome);
            assert_eq!(
                TeclaAtalho::de_egui(tecla.para_egui()),
                Some(tecla),
                "{nome}"
            );
            assert!(vistas.insert(tecla), "{nome} repete outra tecla");

            let comb = CombinacaoTeclas::ctrl_shift(tecla);
            assert_eq!(CombinacaoTeclas::parse(&comb.to_string()), Ok(comb));
            let mods = egui::Modifiers::CTRL | egui::Modifiers::SHIFT;
            assert!(comb.corresponde_egui(mods, tecla.para_egui()), "{nome}");
            assert!(!comb.corresponde_egui(egui::Modifiers::CTRL, tecla.para_egui()));
        }
        assert_eq!(TeclaAtalho::de_egui(egui::Key::Home), None);
    }
}
