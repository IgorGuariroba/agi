#![no_main]

use agi_protocolo::{
    AprovacaoId, Comando, ComandoId, CorpoEvento, Decisao, EdicaoHarness, Evento,
    RegistroEdicaoHarness, RespostaHarness, ResultadoHarness, Sequencia, ThreadId, codificar,
    decodificar,
};
use arbitrary::{Arbitrary, Result as ArbResult, Unstructured};
use libfuzzer_sys::fuzz_target;
use serde_json::{Map, Number, Value};

const MAX_PROFUNDIDADE: usize = 6;
const MAX_ITENS: usize = 8;

#[derive(Debug, Arbitrary)]
enum DecisaoFuzz {
    Aprovar,
    Recusar,
}

impl From<DecisaoFuzz> for Decisao {
    fn from(valor: DecisaoFuzz) -> Self {
        match valor {
            DecisaoFuzz::Aprovar => Self::Aprovar,
            DecisaoFuzz::Recusar => Self::Recusar,
        }
    }
}

#[derive(Debug, Arbitrary)]
struct EdicaoHarnessFuzz {
    problema_id: String,
    descricao: String,
    edicao_proposta: String,
    justificativa: String,
    resultado_previsto: String,
    resultado_observado: String,
    decisao: String,
    conjunto: String,
    split: String,
    modelo: String,
    timestamp: String,
}

impl From<EdicaoHarnessFuzz> for EdicaoHarness {
    fn from(valor: EdicaoHarnessFuzz) -> Self {
        Self {
            problema_id: valor.problema_id,
            descricao: valor.descricao,
            edicao_proposta: valor.edicao_proposta,
            justificativa: valor.justificativa,
            resultado_previsto: valor.resultado_previsto,
            resultado_observado: valor.resultado_observado,
            decisao: valor.decisao,
            conjunto: valor.conjunto,
            split: valor.split,
            modelo: valor.modelo,
            timestamp: valor.timestamp,
        }
    }
}

#[derive(Debug, Arbitrary)]
enum ComandoFuzz {
    Assinar {
        desde: u64,
    },
    EnviarPedidoConfigurado {
        comando: String,
        thread: String,
        texto: String,
        modelo: Option<String>,
        esforco: Option<u8>,
    },
    EnviarPedido {
        comando: String,
        thread: String,
        texto: String,
    },
    Decidir {
        comando: String,
        aprovacao: String,
        decisao: DecisaoFuzz,
    },
    Interromper {
        comando: String,
        thread: String,
    },
    RegistrarEdicaoHarness {
        comando: String,
        registro: EdicaoHarnessFuzz,
    },
    ListarEdicoesHarness {
        comando: String,
        problema_id: Option<String>,
        split: Option<String>,
        depois_de: u64,
    },
}

impl From<ComandoFuzz> for Comando {
    fn from(valor: ComandoFuzz) -> Self {
        match valor {
            ComandoFuzz::Assinar { desde } => Self::Assinar {
                desde: Sequencia(desde),
            },
            ComandoFuzz::EnviarPedidoConfigurado {
                comando,
                thread,
                texto,
                modelo,
                esforco,
            } => Self::EnviarPedidoConfigurado {
                comando: ComandoId(comando),
                thread: ThreadId(thread),
                texto,
                modelo,
                esforco: esforco.map(|nivel| match nivel % 3 {
                    0 => agi_protocolo::Esforco::Low,
                    1 => agi_protocolo::Esforco::Medium,
                    _ => agi_protocolo::Esforco::High,
                }),
            },
            ComandoFuzz::EnviarPedido {
                comando,
                thread,
                texto,
            } => Self::EnviarPedido {
                comando: ComandoId(comando),
                thread: ThreadId(thread),
                texto,
            },
            ComandoFuzz::Decidir {
                comando,
                aprovacao,
                decisao,
            } => Self::Decidir {
                comando: ComandoId(comando),
                aprovacao: AprovacaoId(aprovacao),
                decisao: decisao.into(),
            },
            ComandoFuzz::Interromper { comando, thread } => Self::Interromper {
                comando: ComandoId(comando),
                thread: ThreadId(thread),
            },
            ComandoFuzz::RegistrarEdicaoHarness { comando, registro } => {
                Self::RegistrarEdicaoHarness {
                    comando: ComandoId(comando),
                    registro: Box::new(registro.into()),
                }
            }
            ComandoFuzz::ListarEdicoesHarness {
                comando,
                problema_id,
                split,
                depois_de,
            } => Self::ListarEdicoesHarness {
                comando: ComandoId(comando),
                problema_id,
                split,
                depois_de,
            },
        }
    }
}

#[derive(Debug, Arbitrary)]
enum CorpoEventoFuzz {
    TurnoIniciado,
    TextoParcial {
        texto: String,
    },
    AprovacaoPendente {
        aprovacao: String,
        ferramenta: String,
        entrada: ValorExato,
    },
    AprovacaoDecidida {
        aprovacao: String,
        comando: String,
        decisao: DecisaoFuzz,
    },
    AprovacaoCancelada {
        aprovacao: String,
    },
    TurnoConcluido,
    TurnoInterrompido,
    TurnoFalhou {
        motivo: String,
        limite_ate: Option<u64>,
    },
}

#[derive(Debug)]
struct ValorExato(Value);

#[derive(Debug)]
struct ValorComFloat(Value);

fn gerar_valor(
    u: &mut Unstructured<'_>,
    profundidade: usize,
    permitir_float: bool,
) -> ArbResult<Value> {
    // Na profundidade máxima só escalares: 0..=4, mais o float (5). Containers
    // aqui deixavam o aninhamento ilimitado e estouravam o limite de recursão
    // do serde_json (128) na decodificação.
    let limite_tipo = if profundidade >= MAX_PROFUNDIDADE {
        if permitir_float { 5 } else { 4 }
    } else if permitir_float {
        8
    } else {
        7
    };
    let escolha = u.int_in_range(0..=limite_tipo)?;
    match escolha {
        0 => Ok(Value::Null),
        1 => Ok(Value::Bool(bool::arbitrary(u)?)),
        2 => Ok(Value::Number(Number::from(i64::arbitrary(u)?))),
        3 => Ok(Value::Number(Number::from(u64::arbitrary(u)?))),
        4 => Ok(Value::String(String::arbitrary(u)?)),
        5 if permitir_float => {
            let numero = f64::arbitrary(u)?;
            Ok(Number::from_f64(numero).map_or(Value::Null, Value::Number))
        }
        x if (x == 5 && !permitir_float) || (x == 6 && permitir_float) => {
            let qtd = u.int_in_range(0..=MAX_ITENS)?;
            let mut lista = Vec::with_capacity(qtd);
            for _ in 0..qtd {
                lista.push(gerar_valor(u, profundidade + 1, permitir_float)?);
            }
            Ok(Value::Array(lista))
        }
        _ => {
            let qtd = u.int_in_range(0..=MAX_ITENS)?;
            let mut mapa = Map::with_capacity(qtd);
            for _ in 0..qtd {
                let chave = String::arbitrary(u)?;
                let item = gerar_valor(u, profundidade + 1, permitir_float)?;
                mapa.insert(chave, item);
            }
            Ok(Value::Object(mapa))
        }
    }
}

impl<'a> Arbitrary<'a> for ValorExato {
    fn arbitrary(u: &mut Unstructured<'a>) -> ArbResult<Self> {
        Ok(Self(gerar_valor(u, 0, false)?))
    }
}

impl<'a> Arbitrary<'a> for ValorComFloat {
    fn arbitrary(u: &mut Unstructured<'a>) -> ArbResult<Self> {
        Ok(Self(gerar_valor(u, 0, true)?))
    }
}

#[derive(Debug, Arbitrary)]
struct EventoFuzz {
    seq: u64,
    thread: String,
    corpo: CorpoEventoFuzz,
}

impl From<EventoFuzz> for Evento {
    fn from(valor: EventoFuzz) -> Self {
        let corpo = match valor.corpo {
            CorpoEventoFuzz::TurnoIniciado => CorpoEvento::TurnoIniciado,
            CorpoEventoFuzz::TextoParcial { texto } => CorpoEvento::TextoParcial { texto },
            CorpoEventoFuzz::AprovacaoPendente {
                aprovacao,
                ferramenta,
                entrada,
            } => CorpoEvento::AprovacaoPendente {
                aprovacao: AprovacaoId(aprovacao),
                ferramenta,
                entrada: entrada.0,
            },
            CorpoEventoFuzz::AprovacaoDecidida {
                aprovacao,
                comando,
                decisao,
            } => CorpoEvento::AprovacaoDecidida {
                aprovacao: AprovacaoId(aprovacao),
                comando: ComandoId(comando),
                decisao: decisao.into(),
            },
            CorpoEventoFuzz::AprovacaoCancelada { aprovacao } => CorpoEvento::AprovacaoCancelada {
                aprovacao: AprovacaoId(aprovacao),
            },
            CorpoEventoFuzz::TurnoConcluido => CorpoEvento::TurnoConcluido,
            CorpoEventoFuzz::TurnoInterrompido => CorpoEvento::TurnoInterrompido,
            CorpoEventoFuzz::TurnoFalhou { motivo, limite_ate } => {
                CorpoEvento::TurnoFalhou { motivo, limite_ate }
            }
        };
        Self {
            seq: Sequencia(valor.seq),
            thread: ThreadId(valor.thread),
            corpo,
        }
    }
}

#[derive(Debug, Arbitrary)]
enum ResultadoHarnessFuzz {
    EdicaoRegistrada {
        seq: u64,
    },
    EdicoesListadas {
        registros: Vec<(u64, EdicaoHarnessFuzz)>,
        mais: bool,
    },
    Recusado {
        motivo: String,
    },
}

#[derive(Debug, Arbitrary)]
struct RespostaHarnessFuzz {
    comando: String,
    resultado: ResultadoHarnessFuzz,
}

impl From<RespostaHarnessFuzz> for RespostaHarness {
    fn from(valor: RespostaHarnessFuzz) -> Self {
        let resultado = match valor.resultado {
            ResultadoHarnessFuzz::EdicaoRegistrada { seq } => {
                ResultadoHarness::EdicaoRegistrada { seq }
            }
            ResultadoHarnessFuzz::EdicoesListadas { registros, mais } => {
                ResultadoHarness::EdicoesListadas {
                    registros: registros
                        .into_iter()
                        .map(|(seq, registro)| RegistroEdicaoHarness {
                            seq,
                            registro: registro.into(),
                        })
                        .collect(),
                    mais,
                }
            }
            ResultadoHarnessFuzz::Recusado { motivo } => ResultadoHarness::Recusado { motivo },
        };
        Self {
            comando: ComandoId(valor.comando),
            resultado,
        }
    }
}

#[derive(Debug, Arbitrary)]
struct EntradaFuzz {
    comando: ComandoFuzz,
    evento: EventoFuzz,
    resposta_harness: RespostaHarnessFuzz,
    entrada_com_float: Option<(u64, String, String, String, ValorComFloat)>,
}

fuzz_target!(|entrada: EntradaFuzz| {
    let cmd: Comando = entrada.comando.into();
    let linha_cmd = codificar(&cmd).expect("comando precisa codificar");
    assert!(linha_cmd.ends_with('\n'));
    assert_eq!(linha_cmd.matches('\n').count(), 1);
    let cmd_volta: Comando = decodificar(&linha_cmd).expect("comando precisa decodificar");
    assert_eq!(cmd, cmd_volta);

    let ev: Evento = entrada.evento.into();
    let linha_ev = codificar(&ev).expect("evento precisa codificar");
    assert!(linha_ev.ends_with('\n'));
    assert_eq!(linha_ev.matches('\n').count(), 1);
    let ev_volta: Evento = decodificar(&linha_ev).expect("evento precisa decodificar");
    assert_eq!(ev_volta, ev);

    let resp: RespostaHarness = entrada.resposta_harness.into();
    let linha_resp = codificar(&resp).expect("resposta harness precisa codificar");
    assert!(linha_resp.ends_with('\n'));
    assert_eq!(linha_resp.matches('\n').count(), 1);
    let resp_volta: RespostaHarness =
        decodificar(&linha_resp).expect("resposta harness precisa decodificar");
    assert_eq!(resp_volta, resp);

    if let Some((seq, thread, aprovacao, ferramenta, valor)) = entrada.entrada_com_float {
        let ev_float = Evento {
            seq: Sequencia(seq),
            thread: ThreadId(thread),
            corpo: CorpoEvento::AprovacaoPendente {
                aprovacao: AprovacaoId(aprovacao),
                ferramenta,
                entrada: valor.0,
            },
        };
        let linha = codificar(&ev_float).expect("evento com float precisa codificar");
        assert!(linha.ends_with('\n'));
        assert_eq!(linha.matches('\n').count(), 1);
        let volta: Evento = decodificar(&linha).expect("evento com float precisa decodificar");
        assert_eq!(volta.seq, ev_float.seq);
        assert_eq!(volta.thread, ev_float.thread);
        assert!(matches!(
            (&ev_float.corpo, &volta.corpo),
            (
                CorpoEvento::AprovacaoPendente {
                    aprovacao: a_id,
                    ferramenta: a_ferr,
                    ..
                },
                CorpoEvento::AprovacaoPendente {
                    aprovacao: b_id,
                    ferramenta: b_ferr,
                    ..
                }
            ) if a_id == b_id && a_ferr == b_ferr
        ));
    }
});
