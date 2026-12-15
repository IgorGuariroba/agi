//! Contrato entre `agi-daemon` e `agi-ui` (ADR 0010): JSON Lines sobre socket Unix.
//!
//! Cada linha é um envelope versionado `{"v":1,"dados":{...}}` terminado em `\n`.

use std::fmt;
pub mod anexo;
pub use anexo::Anexo;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

pub const VERSAO: u32 = 1;

/// Tipo que trafega no socket: [`Comando`] (UI → daemon) ou [`Evento`] (daemon → UI).
/// Selado: só os tipos do protocolo podem ser codificados.
pub trait Mensagem: Serialize + DeserializeOwned + selado::Selado {}

impl Mensagem for Comando {}
impl Mensagem for Evento {}
impl Mensagem for PedidoRecusado {}
impl Mensagem for RespostaHarness {}

/// Resposta privada ao remetente, sem alterar o histórico da Thread ativa.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PedidoRecusado {
    pub recusado: ComandoId,
    pub thread: ThreadId,
    pub motivo: String,
}

/// Tentativa de edição de harness, conforme o esquema da ADR 0011.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EdicaoHarness {
    pub problema_id: String,
    pub descricao: String,
    pub edicao_proposta: String,
    pub justificativa: String,
    pub resultado_previsto: String,
    pub resultado_observado: String,
    pub decisao: String,
    pub conjunto: String,
    pub split: String,
    pub modelo: String,
    pub timestamp: String,
}

/// Erro de validação de [`EdicaoHarness`] ou de filtros de consulta da ADR 0011.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ErroValidacaoHarness(pub String);

impl fmt::Display for ErroValidacaoHarness {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "registro de harness inválido: {}", self.0)
    }
}

impl std::error::Error for ErroValidacaoHarness {}

/// Espaço como no `\s` do schema (ECMA-262), que inclui o BOM e,
/// ao contrário do Unicode `White_Space`, exclui o NEL.
fn sem_conteudo(valor: &str) -> bool {
    valor
        .chars()
        .all(|c| (c.is_whitespace() && c != '\u{85}') || c == '\u{FEFF}')
}

fn split_harness_valido(split: &str) -> bool {
    matches!(split, "evolve" | "held-out")
}

/// Valida os filtros opcionais de consulta do histórico de edições de harness.
///
/// # Errors
///
/// Falha se `problema_id` estiver presente e vazio ou se `split` for inválido.
pub fn validar_filtro_harness(
    problema_id: Option<&str>,
    split: Option<&str>,
) -> Result<(), ErroValidacaoHarness> {
    if let Some(id) = problema_id
        && sem_conteudo(id)
    {
        return Err(ErroValidacaoHarness(
            "problema_id não pode ser vazio".into(),
        ));
    }
    if let Some(s) = split
        && !split_harness_valido(s)
    {
        return Err(ErroValidacaoHarness("split inválido".into()));
    }
    Ok(())
}

impl EdicaoHarness {
    /// Valida os limites do schema JSON e a data civil em UTC.
    ///
    /// # Errors
    ///
    /// Falha se um campo obrigatório estiver vazio ou se a decisão, o `split` ou a data UTC
    /// forem inválidos.
    pub fn validar(&self) -> Result<(), ErroValidacaoHarness> {
        for (nome, valor) in [
            ("problema_id", &self.problema_id),
            ("descricao", &self.descricao),
            ("edicao_proposta", &self.edicao_proposta),
            ("justificativa", &self.justificativa),
            ("resultado_previsto", &self.resultado_previsto),
            ("resultado_observado", &self.resultado_observado),
            ("conjunto", &self.conjunto),
            ("modelo", &self.modelo),
        ] {
            if sem_conteudo(valor) {
                return Err(ErroValidacaoHarness(format!("{nome} não pode ser vazio")));
            }
        }
        if !matches!(self.decisao.as_str(), "aceita" | "rejeitada") {
            return Err(ErroValidacaoHarness("decisao inválida".into()));
        }
        if !split_harness_valido(&self.split) {
            return Err(ErroValidacaoHarness("split inválido".into()));
        }
        if !timestamp_utc_valido(&self.timestamp) {
            return Err(ErroValidacaoHarness("timestamp UTC inválido".into()));
        }
        Ok(())
    }
}

fn timestamp_utc_valido(valor: &str) -> bool {
    let bytes = valor.as_bytes();
    if bytes.len() != 20
        || bytes[4] != b'-'
        || bytes[7] != b'-'
        || bytes[10] != b'T'
        || bytes[13] != b':'
        || bytes[16] != b':'
        || bytes[19] != b'Z'
    {
        return false;
    }
    // Trabalhar direto sobre fatias de bytes ASCII evita aceitar '+'/'-' do `parse` e
    // elimina qualquer fatiamento de `str` fora de fronteiras UTF-8.
    let numero = |inicio: usize, fim: usize| -> Option<u32> {
        let fatia = bytes.get(inicio..fim)?;
        let mut acumulado = 0u32;
        for &b in fatia {
            if !b.is_ascii_digit() {
                return None;
            }
            acumulado = acumulado * 10 + u32::from(b - b'0');
        }
        Some(acumulado)
    };
    let (Some(ano), Some(mes), Some(dia), Some(hora), Some(minuto), Some(segundo)) = (
        numero(0, 4),
        numero(5, 7),
        numero(8, 10),
        numero(11, 13),
        numero(14, 16),
        numero(17, 19),
    ) else {
        return false;
    };
    let bissexto = ano % 4 == 0 && (ano % 100 != 0 || ano % 400 == 0);
    let dias = match mes {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if bissexto => 29,
        2 => 28,
        _ => return false,
    };
    (1..=dias).contains(&dia) && hora <= 23 && minuto <= 59 && segundo <= 59
}

/// Item persistido do histórico de edições de harness, em ordem de sequência.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RegistroEdicaoHarness {
    pub seq: u64,
    pub registro: EdicaoHarness,
}

/// Resposta privada ao remetente de um comando do registro de edições de harness,
/// fora do diário de [`Evento`]s.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RespostaHarness {
    pub comando: ComandoId,
    #[serde(flatten)]
    pub resultado: ResultadoHarness,
}

/// Corpo da resposta privada de comandos do registro de edições de harness.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "tipo", rename_all = "snake_case")]
pub enum ResultadoHarness {
    EdicaoRegistrada {
        seq: u64,
    },
    EdicoesListadas {
        registros: Vec<RegistroEdicaoHarness>,
        /// Há mais registros: pedir de novo com `depois_de` igual à última `seq`.
        mais: bool,
    },
    Recusado {
        motivo: String,
    },
}

mod selado {
    pub trait Selado {}
    impl Selado for super::Comando {}
    impl Selado for super::Evento {}
    impl Selado for super::PedidoRecusado {}
    impl Selado for super::RespostaHarness {}
}

#[derive(Serialize)]
struct EnvelopeSaida<'a, T> {
    v: u32,
    dados: &'a T,
}

#[derive(Deserialize)]
struct Cabecalho {
    v: u32,
}

#[derive(Deserialize)]
struct EnvelopeEntrada<T> {
    dados: T,
}

/// Codifica uma mensagem como uma linha JSON Lines, terminada em `\n`.
///
/// Devolve `Result` porque o serde não prova em tipo que a serialização é
/// infalível; quem chama decide o que fazer em vez de o protocolo entrar em pânico.
///
/// # Errors
///
/// Falha se a mensagem não puder ser serializada em JSON.
pub fn codificar<T: Mensagem>(mensagem: &T) -> Result<String, ErroProtocolo> {
    let envelope = EnvelopeSaida {
        v: VERSAO,
        dados: mensagem,
    };
    let mut linha = serde_json::to_string(&envelope)?;
    linha.push('\n');
    Ok(linha)
}

/// Decodifica uma linha. A versão é conferida antes do conteúdo, então uma
/// linha de outra versão é recusada mesmo que `dados` tenha outro formato.
///
/// # Errors
///
/// Falha se a versão for incompatível ou se o JSON não representar a mensagem esperada.
pub fn decodificar<T: Mensagem>(linha: &str) -> Result<T, ErroProtocolo> {
    let Cabecalho { v } = serde_json::from_str(linha)?;
    if v != VERSAO {
        return Err(ErroProtocolo::VersaoIncompativel { recebida: v });
    }
    let EnvelopeEntrada { dados } = serde_json::from_str(linha)?;
    Ok(dados)
}

#[derive(Debug)]
pub enum ErroProtocolo {
    /// Linha que não é JSON, não tem o formato esperado ou não pôde ser serializada.
    Json(serde_json::Error),
    /// Envelope com versão diferente de [`VERSAO`].
    VersaoIncompativel { recebida: u32 },
}

impl fmt::Display for ErroProtocolo {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Json(e) => write!(f, "JSON do protocolo: {e}"),
            Self::VersaoIncompativel { recebida } => write!(
                f,
                "versão do protocolo incompatível: recebida {recebida}, esperada {VERSAO}"
            ),
        }
    }
}

impl std::error::Error for ErroProtocolo {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Json(e) => Some(e),
            Self::VersaoIncompativel { .. } => None,
        }
    }
}

impl From<serde_json::Error> for ErroProtocolo {
    fn from(e: serde_json::Error) -> Self {
        Self::Json(e)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Sequencia(pub u64);

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ThreadId(pub String);

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct AprovacaoId(pub String);

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ComandoId(pub String);

/// Níveis de esforço anunciados pelos provedores.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Esforco {
    Low,
    Medium,
    High,
    XHigh,
    Max,
    Ultra,
    Persistent,
}
impl Esforco {
    pub const TODOS: [Self; 7] = [
        Self::Low,
        Self::Medium,
        Self::High,
        Self::XHigh,
        Self::Max,
        Self::Ultra,
        Self::Persistent,
    ];
    #[must_use]
    pub const fn nome(self) -> &'static str {
        match self {
            Self::Low => "low",
            Self::Medium => "medium",
            Self::High => "high",
            Self::XHigh => "xhigh",
            Self::Max => "max",
            Self::Ultra => "ultra",
            Self::Persistent => "persistent",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Agente {
    Claude,
    Codex,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Permissao {
    Leitura,
    Edicao,
    #[default]
    Padrao,
    Auto,
    Total,
}
impl Permissao {
    #[must_use]
    pub fn padrao(&self) -> bool {
        *self == Self::Padrao
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Destino {
    #[serde(default, skip_serializing_if = "Permissao::padrao")]
    pub permissao: Permissao,
    pub pasta: Option<std::path::PathBuf>,
    pub agente: Option<Agente>,
}

/// UI → daemon.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "tipo", rename_all = "snake_case")]
pub enum Comando {
    /// Recebe histórico e eventos a partir da sequência informada.
    Assinar { desde: Sequencia },
    EnviarMultimodal {
        comando: ComandoId,
        thread: ThreadId,
        texto: String,
        modelo: Option<String>,
        esforco: Option<Esforco>,
        destino: Option<Destino>,
        anexos: Vec<Anexo>,
    },
    EnviarPedido {
        comando: ComandoId,
        thread: ThreadId,
        texto: String,
    },
    /// Envio configurável (M2.3). O comando legado permanece para versões anteriores da UI.
    EnviarPedidoConfigurado {
        comando: ComandoId,
        thread: ThreadId,
        texto: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        modelo: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        esforco: Option<Esforco>,
    },
    /// Um daemon antigo deve recusar em vez de executar na pasta padrão.
    EnviarNoProjeto {
        comando: ComandoId,
        thread: ThreadId,
        texto: String,
        modelo: Option<String>,
        esforco: Option<Esforco>,
        destino: Destino,
    },
    Decidir {
        comando: ComandoId,
        aprovacao: AprovacaoId,
        decisao: Decisao,
    },
    Interromper {
        comando: ComandoId,
        thread: ThreadId,
    },
    /// Acrescenta uma tentativa de edição de harness ao histórico (ADR 0011).
    RegistrarEdicaoHarness {
        comando: ComandoId,
        registro: Box<EdicaoHarness>,
    },
    /// Consulta uma página do histórico de edições de harness em ordem
    /// persistida (ADR 0011). Sem `split`, só `evolve`: observações `held-out`
    /// não podem orientar edições e exigem pedido explícito.
    ListarEdicoesHarness {
        comando: ComandoId,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        problema_id: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        split: Option<String>,
        /// Só registros com sequência maior que esta; `0` começa do início.
        #[serde(default)]
        depois_de: u64,
    },
    /// Traz para o AGI uma sessão de um **Agente** feita fora dele (histórico do Claude
    /// Code ou do Codex). Vira uma **Thread** nova e concluída na pasta do `destino`; o
    /// próximo pedido nela retoma a mesma sessão do CLI. Recusado se a Thread já existir.
    ImportarThread {
        comando: ComandoId,
        thread: ThreadId,
        /// Pasta e **Agente** da sessão; os dois são obrigatórios.
        destino: Destino,
        /// Id da sessão no CLI (`--resume` do Claude, `thread/resume` do Codex).
        sessao: String,
        /// Primeira mensagem do usuário na sessão.
        pedido: String,
        /// Última resposta do Agente, se houver.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        resposta: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        inicio_unix_s: Option<u64>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Decisao {
    Aprovar,
    Recusar,
    Responder(std::collections::BTreeMap<String, String>),
}

/// daemon → UI. Sempre persistido antes de publicado.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Evento {
    pub seq: Sequencia,
    pub thread: ThreadId,
    #[serde(flatten)]
    pub corpo: CorpoEvento,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "tipo", rename_all = "snake_case")]
pub enum CorpoEvento {
    TurnoIniciado,
    TurnoNoProjeto {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        esforco: Option<Esforco>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        inicio_unix_s: Option<u64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        modelo: Option<String>,
        destino: Destino,
        pedido: String,
    },
    Uso {
        entrada: u64,
        saida: u64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        janela: Option<u64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        cache: Option<u64>,
    },
    Diff {
        texto: String,
    },
    TextoParcial {
        texto: String,
    },
    AprovacaoPendente {
        aprovacao: AprovacaoId,
        ferramenta: String,
        entrada: serde_json::Value,
    },
    /// Só a primeira decisão de cada aprovação vira evento (ADR 0010).
    AprovacaoDecidida {
        aprovacao: AprovacaoId,
        /// Comando que tomou a decisão, para rastrear quem decidiu.
        comando: ComandoId,
        decisao: Decisao,
    },
    AprovacaoCancelada {
        aprovacao: AprovacaoId,
    },
    TurnoConcluido,
    TurnoInterrompido,
    TurnoFalhou {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        limite_ate: Option<u64>,
        motivo: String,
    },
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn evento_roundtrip_json_lines() {
        let ev = Evento {
            seq: Sequencia(7),
            thread: ThreadId("t1".into()),
            corpo: CorpoEvento::AprovacaoPendente {
                aprovacao: AprovacaoId("a1".into()),
                ferramenta: "Write".into(),
                entrada: serde_json::json!({"file_path": "x"}),
            },
        };
        let linha = serde_json::to_string(&ev).unwrap();
        assert!(!linha.contains('\n'));
        let volta: Evento = serde_json::from_str(&linha).unwrap();
        assert_eq!(volta.seq, Sequencia(7));
    }

    #[test]
    fn timestamp_utc_valido_casos_tabela() {
        let casos = [
            ("2026-12-10T12:30:00Z", true, "data e hora válidas"),
            ("2024-02-29T00:00:00Z", true, "29/02 em ano bissexto"),
            (
                "2000-02-29T23:59:59Z",
                true,
                "29/02 em século divisível por 400",
            ),
            ("2026-+1-10T12:30:00Z", false, "sinal + no mês"),
            ("+026-12-10T12:30:00Z", false, "sinal + no ano"),
            ("-026-12-10T12:30:00Z", false, "sinal - no ano"),
            ("2026-12-10T+2:30:00Z", false, "sinal + na hora"),
            ("2026-12-10T12:-0:00Z", false, "sinal - no minuto"),
            ("2026-13-10T12:30:00Z", false, "mês 13"),
            ("2026-00-10T12:30:00Z", false, "mês 0"),
            ("2026-02-29T12:30:00Z", false, "29/02 em ano não bissexto"),
            (
                "1900-02-29T12:30:00Z",
                false,
                "29/02 em século não bissexto",
            ),
            ("2026-04-31T12:30:00Z", false, "31 de abril"),
            ("2026-01-00T12:30:00Z", false, "dia 0"),
            ("2026-12-10T24:00:00Z", false, "hora 24"),
            ("2026-12-10T12:60:00Z", false, "minuto 60"),
            ("2026-12-10T12:30:60Z", false, "segundo 60"),
            ("2026-12-10T12:30:00", false, "sem Z"),
            ("2026-12-10T12:30:00z", false, "z minúsculo"),
            (
                "2026-12-10T12:30:00+00:00",
                false,
                "offset numérico em vez de Z",
            ),
            ("2026-12-10 12:30:00Z", false, "espaço em vez de T"),
            ("2026-12-10T12:30:áZ", false, "multibyte com 20 bytes"),
            ("2026-á-10T12:30:00Z", false, "multibyte no separador"),
            ("2026-12-10T12:30:🚀Z", false, "emoji multibyte"),
            ("áéíóúáéíóú", false, "só multibyte com 20 bytes"),
        ];
        for (entrada, esperado, descricao) in casos {
            assert_eq!(
                timestamp_utc_valido(entrada),
                esperado,
                "caso '{descricao}' ({entrada:?})"
            );
        }
    }

    fn edicao_valida() -> serde_json::Value {
        serde_json::from_str(include_str!(
            "../../../docs/exemplos/registro-harness-valido.json"
        ))
        .unwrap()
    }

    #[test]
    fn cada_campo_da_edicao_de_harness_e_validado() {
        let validar = |campo: &str, valor: &str| {
            let mut json = edicao_valida();
            json[campo] = valor.into();
            serde_json::from_value::<EdicaoHarness>(json)
                .unwrap()
                .validar()
        };
        for campo in [
            "problema_id",
            "descricao",
            "edicao_proposta",
            "justificativa",
            "resultado_previsto",
            "resultado_observado",
            "conjunto",
            "modelo",
        ] {
            for vazio in ["", " \t\n", "\u{FEFF}"] {
                let erro = validar(campo, vazio).expect_err(campo);
                assert!(erro.0.contains(campo), "{erro}");
            }
            assert_eq!(validar(campo, "texto"), Ok(()));
            assert_eq!(validar(campo, "\u{85}"), Ok(()), "NEL não é \\s no schema");
        }
        assert!(validar("decisao", "talvez").is_err());
        assert!(validar("split", "ambos").is_err());
        assert_eq!(validar("decisao", "aceita"), Ok(()));
        assert_eq!(validar("split", "held-out"), Ok(()));
    }

    #[test]
    fn listagem_de_harness_sem_filtros_comeca_do_inicio() {
        let linha = r#"{"v":1,"dados":{"tipo":"listar_edicoes_harness","comando":"c1"}}"#;
        assert_eq!(
            decodificar::<Comando>(linha).unwrap(),
            Comando::ListarEdicoesHarness {
                comando: ComandoId("c1".into()),
                problema_id: None,
                split: None,
                depois_de: 0,
            }
        );
    }

    #[test]
    fn edicao_de_harness_recusa_campo_desconhecido_ou_ausente() {
        let mut extra = edicao_valida();
        extra["extra"] = 1.into();
        assert!(serde_json::from_value::<EdicaoHarness>(extra).is_err());
        let mut ausente = edicao_valida();
        ausente.as_object_mut().unwrap().remove("modelo");
        assert!(serde_json::from_value::<EdicaoHarness>(ausente).is_err());
    }

    #[test]
    fn resposta_harness_roundtrip_e_nao_conflita_com_evento_ou_recusa() {
        let registro = serde_json::from_value(edicao_valida()).unwrap();
        for resultado in [
            ResultadoHarness::EdicaoRegistrada { seq: 3 },
            ResultadoHarness::EdicoesListadas {
                registros: vec![RegistroEdicaoHarness { seq: 3, registro }],
                mais: true,
            },
            ResultadoHarness::Recusado {
                motivo: "split inválido".into(),
            },
        ] {
            let resposta = RespostaHarness {
                comando: ComandoId("cmd-1".into()),
                resultado,
            };
            let linha = codificar(&resposta).unwrap();
            assert!(decodificar::<Evento>(&linha).is_err());
            assert!(decodificar::<PedidoRecusado>(&linha).is_err());
            assert_eq!(decodificar::<RespostaHarness>(&linha).unwrap(), resposta);
        }
    }
}
