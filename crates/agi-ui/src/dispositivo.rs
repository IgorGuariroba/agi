//! Preferências locais da interface, independentes do projeto.
use serde::{Deserialize, Serialize};
use std::{io, path::Path};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum Notificacao {
    Desativada,
    Visual,
    Som,
    #[default]
    Ambas,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum Ordem {
    #[default]
    Recente,
    Criacao,
    Manual,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum ProvedorVoz {
    #[default]
    Desativado,
    Piper,
    OpenRouter,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct LeituraVoz {
    pub provedor: ProvedorVoz,
    pub modelo: usize,
    pub voz: String,
    pub velocidade: u16,
    pub pular_codigo: bool,
    pub sincronizar: bool,
}

impl Default for LeituraVoz {
    fn default() -> Self {
        Self {
            provedor: ProvedorVoz::default(),
            modelo: 0,
            voz: String::new(),
            velocidade: 100,
            pular_codigo: true,
            sincronizar: false,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "Cada chave representa uma preferência independente do dispositivo."
)]
pub(crate) struct Dispositivo {
    pub voz: LeituraVoz,
    pub notificacao: Notificacao,
    pub no_app: bool,
    pub navegacao: [bool; 3],
    pub ordem: Ordem,
    pub trabalhando: bool,
    pub confirmar_arquivo: bool,
    pub previa: bool,
    pub escala: u16,
    pub manual: Vec<String>,
    /// Falso só no primeiro uso, até sair da configuração inicial de Agentes.
    pub inicio_concluido: bool,
}
impl Default for Dispositivo {
    fn default() -> Self {
        Self {
            voz: LeituraVoz::default(),
            notificacao: Notificacao::Ambas,
            no_app: true,
            navegacao: [true; 3],
            ordem: Ordem::Recente,
            trabalhando: true,
            confirmar_arquivo: false,
            previa: true,
            escala: 100,
            manual: Vec::new(),
            inicio_concluido: true,
        }
    }
}
impl Dispositivo {
    pub fn carregar(arquivo: &Path) -> io::Result<Self> {
        match std::fs::read(arquivo) {
            Ok(dados) => serde_json::from_slice(&dados).map_err(io::Error::other),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(e),
        }
    }
    pub fn salvar(&self, arquivo: &Path) -> io::Result<()> {
        let dir = arquivo
            .parent()
            .ok_or_else(|| io::Error::other("Pasta inválida"))?;
        std::fs::create_dir_all(dir)?;
        let tmp = tempfile::NamedTempFile::new_in(dir)?;
        serde_json::to_writer_pretty(tmp.as_file(), self)?;
        tmp.persist(arquivo)?;
        Ok(())
    }
    pub fn notificar(&self, mensagem: &'static str) {
        use std::process::Command;
        let modo = self.notificacao;
        if modo == Notificacao::Desativada {
            return;
        }
        std::thread::spawn(move || {
            if matches!(modo, Notificacao::Visual | Notificacao::Ambas) {
                let _ = Command::new("notify-send")
                    .args(["-a", "AGI", "AGI", mensagem])
                    .status();
            }
            if matches!(modo, Notificacao::Som | Notificacao::Ambas) {
                let _ = Command::new("pw-play")
                    .arg("/usr/share/sounds/freedesktop/stereo/message.oga")
                    .status();
            }
        });
    }
}
