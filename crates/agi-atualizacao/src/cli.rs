//! Interface de linha de comando (`agi`) para verificação, troca de canal,
//! atualização segura e diagnóstico.

use std::io::Write;
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::atomic::AtomicBool;

use crate::atualizador::Atualizador;
use crate::erro::ErroAtualizacao;
use crate::tipos::{
    Canal, EtapaAtualizacao, PoliticaExecucao, ResultadoAtualizacao, SituacaoAtualizacao,
};

const TEXTO_AJUDA: &str = "\
Uso: agi <comando> [opções]

Comandos:
  atualizar [subcomando]   Verifica e aplica atualizações de UI, daemon e CLI
  versao                   Mostra a versão instalada
  ajuda                    Mostra esta ajuda

Subcomandos de 'atualizar':
  (padrão)                 Verifica e aplica a atualização mais recente do canal
  verificar                Apenas verifica se há atualização disponível
  status                   Mostra versão, canal, daemon e pendências
  canal [estavel|alfa]     Mostra ou altera o canal de atualização
  cancelar                 Cancela atualização preparada aguardando Turno

Opções de 'atualizar':
  --canal <estavel|alfa>   Canal usado na operação (ou --channel)
  --verificar              Equivalente a 'agi atualizar verificar'
  --quando-terminar        Prepara e aguarda Turnos/aprovações terminarem
  --agendar                Prepara quando ocupado e sai sem esperar (pendente)
  --forcar                 Ignora Turno ou aprovação ativa ao aplicar
  --pacote <arquivo>       Aplica um pacote .tar.gz local verificado por SHA-256
  --checksum <arquivo>     Arquivo .sha256 do --pacote local
  --sem-systemd            Não chama systemctl --user (para ambientes isolados)
  --json                   Imprime a resposta em JSON
  -h, --ajuda              Mostra esta ajuda";

/// Executa a CLI `agi` com argumentos explícitos e escritores injetáveis.
pub fn executar_cli(args: &[String], stdout: &mut dyn Write, stderr: &mut dyn Write) -> ExitCode {
    match executar_interno(args, stdout, stderr) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            let _ = writeln!(stderr, "agi: {e}");
            ExitCode::FAILURE
        }
    }
}

fn executar_interno(
    args: &[String],
    stdout: &mut dyn Write,
    stderr: &mut dyn Write,
) -> Result<(), ErroAtualizacao> {
    let resto = args.get(1..).unwrap_or(&[]);
    let Some(primeiro) = resto.first() else {
        writeln!(stdout, "{TEXTO_AJUDA}")?;
        return Ok(());
    };

    match primeiro.as_str() {
        "ajuda" | "-h" | "--help" | "--ajuda" => {
            writeln!(stdout, "{TEXTO_AJUDA}")?;
            Ok(())
        }
        "versao" | "versão" | "-V" | "--version" => {
            let json = resto.iter().any(|a| a == "--json");
            let at = Atualizador::com_sem_systemd(true)?;
            let status = at.status()?;
            if json {
                writeln!(stdout, "{}", serde_json::to_string_pretty(&status)?)?;
            } else {
                writeln!(
                    stdout,
                    "agi {} (canal: {})",
                    status.versao_atual, status.configuracao.canal
                )?;
            }
            Ok(())
        }
        "atualizar" => executar_atualizar(&resto[1..], stdout, stderr),
        outro => Err(ErroAtualizacao::ConfiguracaoInvalida(format!(
            "comando desconhecido '{outro}'. Use 'agi ajuda'."
        ))),
    }
}

#[derive(Default, Clone, Copy, PartialEq, Eq)]
enum ModoExecucaoCli {
    #[default]
    Padrao,
    Ajuda,
    Verificar,
}

#[derive(Default, Clone, Copy, PartialEq, Eq)]
enum ModoEsperaCli {
    #[default]
    Agora,
    QuandoTerminar,
    AgendarSemEsperar,
    Forcar,
}

#[derive(Default)]
struct OpcoesAtualizar {
    subcomando: Option<String>,
    canal_posicional: Option<String>,
    canal_flag: Option<Canal>,
    modo: ModoExecucaoCli,
    espera: ModoEsperaCli,
    pacote: Option<PathBuf>,
    checksum: Option<PathBuf>,
    sem_systemd: bool,
    json: bool,
}

fn analisar_opcoes_atualizar(args: &[String]) -> Result<OpcoesAtualizar, ErroAtualizacao> {
    let mut op = OpcoesAtualizar::default();
    let mut i = 0;
    while i < args.len() {
        let arg = &args[i];
        match arg.as_str() {
            "-h" | "--help" | "--ajuda" => {
                op.modo = ModoExecucaoCli::Ajuda;
                i += 1;
            }
            "--verificar" => {
                op.modo = ModoExecucaoCli::Verificar;
                i += 1;
            }
            "--quando-terminar" => {
                op.espera = ModoEsperaCli::QuandoTerminar;
                i += 1;
            }
            "--agendar" => {
                op.espera = ModoEsperaCli::AgendarSemEsperar;
                i += 1;
            }
            "--forcar" => {
                op.espera = ModoEsperaCli::Forcar;
                i += 1;
            }
            "--sem-systemd" => {
                op.sem_systemd = true;
                i += 1;
            }
            "--json" => {
                op.json = true;
                i += 1;
            }
            "--canal" | "--channel" => {
                let valor = args.get(i + 1).ok_or_else(|| {
                    ErroAtualizacao::ConfiguracaoInvalida(format!("falta valor para {arg}"))
                })?;
                op.canal_flag = Some(Canal::analisar(valor).ok_or_else(|| {
                    ErroAtualizacao::ConfiguracaoInvalida(format!(
                        "canal inválido '{valor}' (use estavel ou alfa)"
                    ))
                })?);
                i += 2;
            }
            "--pacote" => {
                let valor = args.get(i + 1).ok_or_else(|| {
                    ErroAtualizacao::ConfiguracaoInvalida("falta caminho para --pacote".to_owned())
                })?;
                op.pacote = Some(PathBuf::from(valor));
                i += 2;
            }
            "--checksum" => {
                let valor = args.get(i + 1).ok_or_else(|| {
                    ErroAtualizacao::ConfiguracaoInvalida(
                        "falta caminho para --checksum".to_owned(),
                    )
                })?;
                op.checksum = Some(PathBuf::from(valor));
                i += 2;
            }
            valor if valor.starts_with('-') => {
                return Err(ErroAtualizacao::ConfiguracaoInvalida(format!(
                    "opção desconhecida: {valor}"
                )));
            }
            posicional => {
                if op.subcomando.is_none() {
                    op.subcomando = Some(posicional.to_owned());
                } else if op.canal_posicional.is_none() {
                    op.canal_posicional = Some(posicional.to_owned());
                } else {
                    return Err(ErroAtualizacao::ConfiguracaoInvalida(format!(
                        "argumento extra inesperado: {posicional}"
                    )));
                }
                i += 1;
            }
        }
    }
    Ok(op)
}

fn executar_atualizar(
    args: &[String],
    stdout: &mut dyn Write,
    stderr: &mut dyn Write,
) -> Result<(), ErroAtualizacao> {
    let op = analisar_opcoes_atualizar(args)?;
    if op.modo == ModoExecucaoCli::Ajuda {
        writeln!(stdout, "{TEXTO_AJUDA}")?;
        return Ok(());
    }

    let at = Atualizador::com_sem_systemd(op.sem_systemd)?;
    if let Some(canal) = op.canal_flag {
        at.definir_canal(canal)?;
    }

    let sub = op.subcomando.as_deref();
    if op.modo == ModoExecucaoCli::Verificar || sub == Some("verificar") {
        let res = at.verificar()?;
        if op.json {
            writeln!(stdout, "{}", serde_json::to_string_pretty(&res)?)?;
        } else {
            imprimir_verificacao_humana(&res, stdout)?;
        }
        return Ok(());
    }

    match sub {
        Some("status") => {
            let status = at.status()?;
            if op.json {
                writeln!(stdout, "{}", serde_json::to_string_pretty(&status)?)?;
            } else {
                writeln!(stdout, "Versão atual: {}", status.versao_atual)?;
                writeln!(stdout, "Canal: {}", status.configuracao.canal)?;
                writeln!(stdout, "Banco SQLite: {}", status.caminho_banco.display())?;
                if let Some(ativ) = &status.atividade_daemon {
                    writeln!(
                        stdout,
                        "Daemon: ativo ({}; sequência {})",
                        ativ.resumo(),
                        ativ.ultima_sequencia
                    )?;
                } else {
                    writeln!(stdout, "Daemon: inativo")?;
                }
                if let Some(pend) = &status.pendente {
                    writeln!(
                        stdout,
                        "Atualização pendente: {} (canal {})",
                        pend.tag, pend.canal
                    )?;
                }
            }
            Ok(())
        }
        Some("canal") => {
            if let Some(novo) = &op.canal_posicional {
                let canal = Canal::analisar(novo).ok_or_else(|| {
                    ErroAtualizacao::ConfiguracaoInvalida(format!(
                        "canal inválido '{novo}' (use estavel ou alfa)"
                    ))
                })?;
                let cfg = at.definir_canal(canal)?;
                if op.json {
                    writeln!(stdout, "{}", serde_json::to_string_pretty(&cfg)?)?;
                } else {
                    writeln!(stdout, "Canal configurado para: {}", cfg.canal)?;
                }
            } else {
                let cfg = at.carregar_configuracao()?;
                if op.json {
                    writeln!(stdout, "{}", serde_json::to_string_pretty(&cfg)?)?;
                } else {
                    writeln!(stdout, "Canal atual: {}", cfg.canal)?;
                }
            }
            Ok(())
        }
        Some("cancelar") => {
            let cancelou = at.cancelar_pendente()?;
            if op.json {
                writeln!(stdout, "{{\"cancelada\":{cancelou}}}")?;
            } else if cancelou {
                writeln!(stdout, "Atualização pendente cancelada.")?;
            } else {
                writeln!(stdout, "Nenhuma atualização pendente.")?;
            }
            Ok(())
        }
        None | Some("aplicar") => aplicar_via_cli(&at, &op, stdout, stderr),
        Some(desconhecido) => Err(ErroAtualizacao::ConfiguracaoInvalida(format!(
            "subcomando desconhecido '{desconhecido}' em 'agi atualizar'"
        ))),
    }
}

fn aplicar_via_cli(
    at: &Atualizador,
    op: &OpcoesAtualizar,
    stdout: &mut dyn Write,
    stderr: &mut dyn Write,
) -> Result<(), ErroAtualizacao> {
    let politica = match op.espera {
        ModoEsperaCli::Agora => PoliticaExecucao::Agora,
        ModoEsperaCli::QuandoTerminar | ModoEsperaCli::AgendarSemEsperar => {
            PoliticaExecucao::QuandoTerminar
        }
        ModoEsperaCli::Forcar => PoliticaExecucao::ForcarAgora,
    };

    let json = op.json;
    let mut progresso = |etapa: EtapaAtualizacao| {
        if !json {
            let _ = imprimir_etapa(&etapa, stderr);
        }
    };

    let desfecho = if let Some(pacote) = &op.pacote {
        let canal = at.carregar_configuracao()?.canal;
        at.atualizar_de_pacote_local(
            pacote,
            op.checksum.as_deref(),
            canal,
            None,
            politica,
            &mut progresso,
        )?
    } else {
        at.atualizar(politica, &mut progresso)?
    };

    let resultado_final = match desfecho {
        ResultadoAtualizacao::Agendada { .. } if op.espera == ModoEsperaCli::QuandoTerminar => {
            let cancelar = AtomicBool::new(false);
            at.aguardar_e_aplicar_pendente(&cancelar, None, &mut progresso)?
        }
        outro => outro,
    };

    if op.json {
        writeln!(
            stdout,
            "{}",
            serde_json::to_string_pretty(&resultado_final)?
        )?;
    } else {
        imprimir_desfecho_humano(&resultado_final, stdout)?;
    }
    Ok(())
}

fn imprimir_verificacao_humana(
    res: &crate::tipos::ResultadoVerificacao,
    stdout: &mut dyn Write,
) -> Result<(), ErroAtualizacao> {
    match &res.situacao {
        SituacaoAtualizacao::Atualizada {
            versao_atual,
            canal,
            ..
        } => {
            writeln!(
                stdout,
                "AGI {versao_atual} já está atualizado no canal {canal}."
            )?;
        }
        SituacaoAtualizacao::Disponivel {
            versao_atual,
            canal,
            release,
        } => {
            writeln!(
                stdout,
                "Nova versão disponível no canal {canal}: {} (instalada: {versao_atual}).",
                release.tag
            )?;
        }
    }
    if let Some(ativ) = &res.atividade_daemon
        && ativ.ocupado()
    {
        writeln!(stdout, "Daemon ocupado agora: {}.", ativ.resumo())?;
    }
    Ok(())
}

fn imprimir_etapa(etapa: &EtapaAtualizacao, out: &mut dyn Write) -> std::io::Result<()> {
    match etapa {
        EtapaAtualizacao::ConsultandoReleases => writeln!(out, "• Consultando releases...")?,
        EtapaAtualizacao::BaixandoPacote { tag } => writeln!(out, "• Baixando {tag}...")?,
        EtapaAtualizacao::VerificandoIntegridade { tag } => {
            writeln!(out, "• Verificando SHA-256 e integridade de {tag}...")?;
        }
        EtapaAtualizacao::VerificandoAtividadeDaemon => {
            writeln!(out, "• Conferindo Turnos e aprovações no daemon...")?;
        }
        EtapaAtualizacao::AguardandoDaemonOcioso { atividade } => {
            writeln!(
                out,
                "• Aguardando daemon ficar ocioso ({})...",
                atividade.resumo()
            )?;
        }
        EtapaAtualizacao::PreparandoBackup => {
            writeln!(
                out,
                "• Criando cópia de segurança do banco e dos binários..."
            )?;
        }
        EtapaAtualizacao::ParandoDaemon => writeln!(out, "• Parando agi-daemon...")?,
        EtapaAtualizacao::SubstituindoArquivos => {
            writeln!(out, "• Substituindo UI, daemon e CLI juntos...")?;
        }
        EtapaAtualizacao::IniciandoDaemon => writeln!(out, "• Iniciando agi-daemon...")?,
        EtapaAtualizacao::VerificandoComunicacao => {
            writeln!(out, "• Verificando comunicação UI↔daemon...")?;
        }
        EtapaAtualizacao::ExecutandoRollback { motivo } => {
            writeln!(out, "• Falha detectada ({motivo}); revertendo...")?;
        }
        EtapaAtualizacao::ProgressoDownload { .. } | EtapaAtualizacao::Concluida => {}
    }
    Ok(())
}

fn imprimir_desfecho_humano(
    desfecho: &ResultadoAtualizacao,
    stdout: &mut dyn Write,
) -> Result<(), ErroAtualizacao> {
    match desfecho {
        ResultadoAtualizacao::JaAtualizada { versao, canal } => {
            writeln!(stdout, "AGI {versao} já está atualizado no canal {canal}.")?;
        }
        ResultadoAtualizacao::Agendada {
            pendente,
            atividade,
        } => {
            writeln!(
                stdout,
                "Atualização {} preparada e agendada (daemon ocupado: {}).",
                pendente.tag,
                atividade.resumo()
            )?;
        }
        ResultadoAtualizacao::Aplicada {
            versao_anterior,
            versao_nova,
            canal,
            backup_banco,
            ..
        } => {
            let anterior = versao_anterior.as_deref().unwrap_or("não registrada");
            writeln!(
                stdout,
                "Atualizado para AGI {versao_nova} (anterior: {anterior}, canal: {canal})."
            )?;
            if let Some(bk) = backup_banco {
                writeln!(stdout, "Cópia do banco SQLite salva em: {}", bk.display())?;
            }
            writeln!(
                stdout,
                "Comunicação UI↔daemon verificada. Reinicie a janela da UI se estiver aberta."
            )?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod testes {
    use super::*;

    fn rodar(args: &[&str]) -> (ExitCode, String, String) {
        let args: Vec<String> = std::iter::once("agi")
            .chain(args.iter().copied())
            .map(str::to_owned)
            .collect();
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let codigo = executar_cli(&args, &mut out, &mut err);
        let texto = |b: Vec<u8>| String::from_utf8(b).expect("saída UTF-8");
        (codigo, texto(out), texto(err))
    }

    #[test]
    fn ajuda_sai_no_stdout_com_sucesso() {
        for args in [&[][..], &["ajuda"], &["--help"], &["atualizar", "--ajuda"]] {
            let (codigo, out, err) = rodar(args);
            assert_eq!(codigo, ExitCode::SUCCESS, "{args:?}");
            assert!(out.starts_with("Uso: agi <comando>"), "{args:?}: {out}");
            assert_eq!(err, "", "{args:?}");
        }
    }

    /// Todos falham na análise dos argumentos, antes de tocar na instalação.
    #[test]
    fn argumentos_invalidos_falham_com_motivo_no_stderr() {
        let casos: [(&[&str], &str); 8] = [
            (&["instalar"], "comando desconhecido 'instalar'"),
            (&["atualizar", "--canal"], "falta valor para --canal"),
            (&["atualizar", "--canal", "beta"], "canal inválido 'beta'"),
            (&["atualizar", "--pacote"], "falta caminho para --pacote"),
            (
                &["atualizar", "--checksum"],
                "falta caminho para --checksum",
            ),
            (&["atualizar", "--forca"], "opção desconhecida: --forca"),
            (
                &["atualizar", "canal", "alfa", "x"],
                "argumento extra inesperado: x",
            ),
            (&["atualizar", "--json", "--canal", ""], "canal inválido ''"),
        ];
        for (args, motivo) in casos {
            let (codigo, out, err) = rodar(args);
            assert_eq!(codigo, ExitCode::FAILURE, "{args:?}");
            assert_eq!(out, "", "{args:?}");
            assert!(err.contains(motivo), "{args:?}: {err}");
        }
    }

    #[test]
    fn opcoes_validas_sao_todas_reconhecidas() {
        let args = [
            "aplicar",
            "--canal",
            "alfa",
            "--agendar",
            "--pacote",
            "a.tar.gz",
            "--checksum",
            "a.sha256",
            "--sem-systemd",
            "--json",
        ]
        .map(str::to_owned);
        let op = analisar_opcoes_atualizar(&args).expect("opções válidas");
        assert_eq!(op.subcomando.as_deref(), Some("aplicar"));
        assert_eq!(op.canal_flag, Some(Canal::Alfa));
        assert!(op.espera == ModoEsperaCli::AgendarSemEsperar);
        assert_eq!(op.pacote, Some(PathBuf::from("a.tar.gz")));
        assert_eq!(op.checksum, Some(PathBuf::from("a.sha256")));
        assert!(op.sem_systemd && op.json);
    }
}
