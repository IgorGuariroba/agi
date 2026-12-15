//! `agentes.json`: os Agentes ativados na primeira tela e as personalizações dos Provedores
//! (nome de exibição e caminho do executável), e o status local de um Agente.
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use eframe::egui;

/// Conteúdo de `agentes.json`. Campos novos têm padrão, para arquivos antigos continuarem válidos.
#[derive(serde::Serialize, serde::Deserialize, Default, Clone, Debug)]
pub(super) struct ArquivoAgentes {
    #[serde(default)]
    pub ativados: Vec<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub provedores: BTreeMap<String, Personalizacao>,
    /// Instâncias de Provedor criadas em "Adicionar Provedor", pelo id (espelha `providerInstances`).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub instancias: BTreeMap<String, Instancia>,
}

/// Uma instância de Provedor: `driver` é o id interno (`cursor` para o Grok Build, `pi`,
/// `codex`, `acpRegistry`) e `config` guarda só os campos preenchidos.
#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, PartialEq, Eq)]
pub(super) struct Instancia {
    pub driver: String,
    pub nome_exibicao: String,
    #[serde(default = "verdadeiro")]
    pub ativo: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cor: Option<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub config: BTreeMap<String, serde_json::Value>,
}

fn verdadeiro() -> bool {
    true
}

/// O que o usuário mudou num Provedor. `None` é o padrão (nome do Agente, nome do executável).
#[derive(serde::Serialize, serde::Deserialize, Default, Clone, Debug, PartialEq, Eq)]
pub(super) struct Personalizacao {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub nome: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub caminho: Option<String>,
}

/// Lê `agentes.json`; ausente ou inválido vira o padrão.
pub(super) fn ler(arquivo: &Path) -> ArquivoAgentes {
    std::fs::read(arquivo)
        .ok()
        .and_then(|dados| serde_json::from_slice(&dados).ok())
        .unwrap_or_default()
}

pub(super) fn gravar(arquivo: &Path, dados: &ArquivoAgentes) -> std::io::Result<()> {
    if let Some(dir) = arquivo.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let json = serde_json::to_vec_pretty(dados).map_err(std::io::Error::other)?;
    std::fs::write(arquivo, json)
}

/// Executável `caminho` (um nome buscado na pasta de testes e no `PATH`, ou um caminho com `/`).
pub(super) fn achar(pasta: Option<&Path>, caminho: &str) -> Option<PathBuf> {
    if caminho.contains('/') {
        let p = PathBuf::from(caminho);
        return p.is_file().then_some(p);
    }
    if let Some(p) = pasta.map(|d| d.join(caminho)).filter(|p| p.is_file()) {
        return Some(p);
    }
    std::env::var_os("PATH").and_then(|path| {
        std::env::split_paths(&path)
            .map(|d| d.join(caminho))
            .find(|p| p.is_file())
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Nivel {
    Verificando,
    Pronto,
    /// Vermelho: não encontrado ou não autenticado.
    Erro,
}

/// Status de um Provedor: `texto` começa pelo estado curto ("Pronto", "Não encontrado").
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Situacao {
    pub nivel: Nivel,
    pub texto: String,
}

impl Situacao {
    pub(super) fn cor(&self) -> egui::Color32 {
        match self.nivel {
            Nivel::Verificando => egui::Color32::from_gray(111),
            Nivel::Pronto => egui::Color32::from_rgb(0x00, 0xd4, 0x92),
            Nivel::Erro => egui::Color32::from_rgb(0xfb, 0x41, 0x4a),
        }
    }

    /// Estado curto: o texto antes do " · ".
    pub(super) fn curto(&self) -> &str {
        self.texto.split(" · ").next().unwrap_or(&self.texto)
    }
}

/// Status de um Agente sem comando de conta (sem `status`): sem comando para ler o login,
/// então sem login até haver um. `bin` `None` é um Agente que entra pela conta, sem programa
/// local (Grok Build): "Não autenticado". Com executável, "Não autenticado · <bin>" (casca.34).
pub(super) fn situacao_outro(
    pasta: Option<&Path>,
    produto: &str,
    bin: Option<&str>,
    caminho: Option<&str>,
) -> Situacao {
    let Some(bin) = bin else {
        return Situacao {
            nivel: Nivel::Erro,
            texto: "Não autenticado".to_owned(),
        };
    };
    let alvo = caminho.unwrap_or(bin);
    if achar(pasta, alvo).is_none() {
        return Situacao {
            nivel: Nivel::Erro,
            texto: format!(
                "Não encontrado · {produto} CLI (`{alvo}`) não está instalado ou não está no PATH."
            ),
        };
    }
    Situacao {
        nivel: Nivel::Erro,
        texto: format!("Não autenticado · {bin}"),
    }
}
