//! Núcleo transacional de atualização segura (M2.11 e ADR 0013):
//! verificação por canal, staging, espera por daemon ocioso, backup do SQLite,
//! substituição conjunta de UI + daemon + CLI, checagem de comunicação e rollback.

use std::collections::BTreeMap;
use std::env;
use std::fs::{self, File, OpenOptions, TryLockError};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::banco::{fazer_backup_antes_migracao, limpar_backups_antigos, restaurar_backup_banco};
use crate::caminhos::{
    CaminhosInstalacao, agora_utc_iso, copiar_arquivo_atomico, garantir_diretorio,
    gravar_arquivo_atomico,
};
use crate::erro::ErroAtualizacao;
use crate::fonte::{FonteDiretorioLocal, FonteGitHubCurl, FonteReleases, selecionar_release};
use crate::pacote::{
    LIMITE_PACOTE_DESCOMPRIMIDO_BYTES, ValidadorBinario, ValidadorElfLinux, extrair_pacote_seguro,
};
use crate::servico::{
    ControladorSemSystemd, ControladorServico, ControladorSystemdUsuario,
    renderizar_atalho_desktop, renderizar_unidade_systemd,
};
use crate::sha256::{sha256_arquivo, sha256_bytes, verificar_arquivo_sha256};
use crate::sonda::{SondaDaemon, SondaSocketUnix};
use crate::tipos::{
    AtualizacaoPendente, Canal, ConfiguracaoAtualizacao, EstadoTransacao, EtapaAtualizacao,
    PoliticaExecucao, ResultadoAtualizacao, ResultadoVerificacao, SituacaoAtualizacao,
    StatusInstalacao, TransacaoAtualizacao, VersaoInstalada,
};

const TIMEOUT_COMUNICACAO_PADRAO: Duration = Duration::from_secs(15);
const TIMEOUT_SONDA_CURTA: Duration = Duration::from_secs(3);
const MAX_BACKUPS_BANCO: usize = 5;

/// Motor transacional de atualização e consulta do estado instalado.
#[derive(Debug)]
pub struct Atualizador {
    caminhos: CaminhosInstalacao,
    fonte: Box<dyn FonteReleases>,
    servico: Box<dyn ControladorServico>,
    sonda: Box<dyn SondaDaemon>,
    validador: Box<dyn ValidadorBinario>,
    versao_embutida: String,
    timeout_comunicacao: Duration,
}

impl Atualizador {
    /// Constrói o atualizador com dependências reais do ambiente XDG e systemd.
    ///
    /// # Errors
    ///
    /// Falha se os caminhos, a configuração ou a fonte de atualizações forem inválidos.
    pub fn padrao() -> Result<Self, ErroAtualizacao> {
        Self::com_sem_systemd(false)
    }

    /// Constrói o atualizador permitindo desativar chamadas ao `systemctl --user`.
    ///
    /// # Errors
    ///
    /// Falha se os caminhos, a configuração ou a fonte de atualizações forem inválidos.
    pub fn com_sem_systemd(sem_systemd: bool) -> Result<Self, ErroAtualizacao> {
        let caminhos = CaminhosInstalacao::do_ambiente()?;
        let cfg = carregar_configuracao_em(&caminhos)?;
        let fonte = construir_fonte_do_ambiente(&cfg)?;
        let servico: Box<dyn ControladorServico> = if sem_systemd {
            Box::new(ControladorSemSystemd)
        } else {
            Box::new(ControladorSystemdUsuario::new())
        };
        let sonda = Box::new(SondaSocketUnix::new(caminhos.socket_daemon()));
        Ok(Self {
            caminhos,
            fonte,
            servico,
            sonda,
            validador: Box::new(ValidadorElfLinux),
            versao_embutida: env!("CARGO_PKG_VERSION").to_owned(),
            timeout_comunicacao: TIMEOUT_COMUNICACAO_PADRAO,
        })
    }

    /// Constrói o atualizador com todas as dependências injetadas (testes e integrações customizadas).
    #[must_use]
    pub fn com_dependencias(
        caminhos: CaminhosInstalacao,
        fonte: Box<dyn FonteReleases>,
        servico: Box<dyn ControladorServico>,
        sonda: Box<dyn SondaDaemon>,
        validador: Box<dyn ValidadorBinario>,
    ) -> Self {
        Self {
            caminhos,
            fonte,
            servico,
            sonda,
            validador,
            versao_embutida: env!("CARGO_PKG_VERSION").to_owned(),
            timeout_comunicacao: TIMEOUT_COMUNICACAO_PADRAO,
        }
    }

    /// Define uma versão base de fallback quando `versao-instalada.json` não existe.
    #[must_use]
    pub fn com_versao_embutida(mut self, versao: impl Into<String>) -> Self {
        self.versao_embutida = versao.into();
        self
    }

    /// Define o timeout usado ao verificar a comunicação UI↔daemon após a troca.
    #[must_use]
    pub const fn com_timeout_comunicacao(mut self, timeout: Duration) -> Self {
        self.timeout_comunicacao = timeout;
        self
    }

    /// Acesso aos caminhos XDG gerenciados por esta instância.
    #[must_use]
    pub const fn caminhos(&self) -> &CaminhosInstalacao {
        &self.caminhos
    }

    /// Lê a configuração persistida em `atualizacao.json` (ou o padrão se ausente).
    ///
    /// # Errors
    ///
    /// Falha se não for possível ler ou validar a configuração de atualização.
    pub fn carregar_configuracao(&self) -> Result<ConfiguracaoAtualizacao, ErroAtualizacao> {
        carregar_configuracao_em(&self.caminhos)
    }

    /// Atualiza e persiste o canal selecionado (`estavel` ou `alfa`).
    ///
    /// # Errors
    ///
    /// Falha se não for possível ler a configuração atual ou gravar o novo canal.
    pub fn definir_canal(&self, canal: Canal) -> Result<ConfiguracaoAtualizacao, ErroAtualizacao> {
        let mut cfg = ler_config_arquivo(&self.caminhos)?;
        cfg.canal = canal;
        let json = serde_json::to_vec_pretty(&cfg)?;
        gravar_arquivo_atomico(&self.caminhos.arquivo_configuracao(), &json, 0o600, 0o700)?;
        Ok(cfg)
    }

    /// Lê o registro da versão instalada, se já existir no estado do usuário.
    ///
    /// # Errors
    ///
    /// Falha se o registro existir, mas não puder ser lido ou decodificado.
    pub fn registro_instalado(&self) -> Result<Option<VersaoInstalada>, ErroAtualizacao> {
        let path = self.caminhos.arquivo_versao_instalada();
        if !path.exists() {
            return Ok(None);
        }
        let bytes = fs::read(path)?;
        let reg: VersaoInstalada = serde_json::from_slice(&bytes)?;
        Ok(Some(reg))
    }

    /// Versão instalada efetiva (registro persistido ou versão embutida no binário).
    ///
    /// # Errors
    ///
    /// Propaga erros de leitura do registro instalado. Na ausência dele, usa a versão embutida.
    pub fn versao_atual(&self) -> Result<String, ErroAtualizacao> {
        if let Some(reg) = self.registro_instalado()? {
            return Ok(reg.versao);
        }
        Ok(self.versao_embutida.clone())
    }

    /// Carrega a atualização agendada aguardando conclusão de Turno, se houver.
    ///
    /// # Errors
    ///
    /// Falha se o arquivo de atualização pendente existir, mas não puder ser lido ou
    /// decodificado.
    pub fn carregar_pendente(&self) -> Result<Option<AtualizacaoPendente>, ErroAtualizacao> {
        let path = self.caminhos.arquivo_pendente();
        if !path.exists() {
            return Ok(None);
        }
        let bytes = fs::read(path)?;
        let pend: AtualizacaoPendente = serde_json::from_slice(&bytes)?;
        Ok(Some(pend))
    }

    /// Retorna o panorama local completo (versão, canal, pendente e atividade do daemon).
    ///
    /// # Errors
    ///
    /// Falha ao ler os registros locais, carregar a configuração ou consultar a atividade do
    /// daemon.
    pub fn status(&self) -> Result<StatusInstalacao, ErroAtualizacao> {
        let registro = self.registro_instalado()?;
        let versao_atual = registro
            .as_ref()
            .map_or_else(|| self.versao_embutida.clone(), |r| r.versao.clone());
        let configuracao = self.carregar_configuracao()?;
        let pendente = self.carregar_pendente()?;
        let atividade_daemon = self.sonda.atividade_atual(TIMEOUT_SONDA_CURTA)?;
        Ok(StatusInstalacao {
            versao_atual,
            registro,
            configuracao,
            pendente,
            atividade_daemon,
            caminho_banco: self.caminhos.banco_diario(),
            caminho_socket: self.caminhos.socket_daemon(),
        })
    }

    /// Consulta os releases do canal configurado e informa se há atualização disponível.
    ///
    /// # Errors
    ///
    /// Falha ao consultar o estado local, listar ou selecionar versões ou sondar o daemon.
    pub fn verificar(&self) -> Result<ResultadoVerificacao, ErroAtualizacao> {
        let cfg = self.carregar_configuracao()?;
        let versao_atual = self.versao_atual()?;
        let releases = self.fonte.listar_releases()?;
        let situacao = selecionar_release(
            &versao_atual,
            cfg.canal,
            &releases,
            self.fonte.politica_url(),
        )?;
        let atividade_daemon = self.sonda.atividade_atual(TIMEOUT_SONDA_CURTA)?;
        let pendente = self.carregar_pendente()?;
        Ok(ResultadoVerificacao {
            situacao,
            atividade_daemon,
            pendente,
        })
    }

    /// Consulta a versão mais recente do canal, valida o pacote e aplica ou agenda conforme `politica`.
    ///
    /// # Errors
    ///
    /// Falha se não conseguir obter a trava, verificar, baixar, validar, agendar ou instalar a
    /// atualização.
    pub fn atualizar(
        &self,
        politica: PoliticaExecucao,
        progresso: &mut dyn FnMut(EtapaAtualizacao),
    ) -> Result<ResultadoAtualizacao, ErroAtualizacao> {
        let _trava = self.adquirir_trava()?;
        progresso(EtapaAtualizacao::ConsultandoReleases);
        let cfg = self.carregar_configuracao()?;
        let versao_atual = self.versao_atual()?;
        let releases = self.fonte.listar_releases()?;
        let situacao = selecionar_release(
            &versao_atual,
            cfg.canal,
            &releases,
            self.fonte.politica_url(),
        )?;

        let release = match situacao {
            SituacaoAtualizacao::Atualizada { .. } => {
                progresso(EtapaAtualizacao::Concluida);
                return Ok(ResultadoAtualizacao::JaAtualizada {
                    versao: versao_atual,
                    canal: cfg.canal,
                });
            }
            SituacaoAtualizacao::Disponivel { release, .. } => release,
        };

        progresso(EtapaAtualizacao::BaixandoPacote {
            tag: release.tag.clone(),
        });
        let temp_dl = self
            .caminhos
            .dir_atualizacao()
            .join(format!("download-{}", std::process::id()));
        if temp_dl.exists() {
            let _ = fs::remove_dir_all(&temp_dl);
        }
        garantir_diretorio(&temp_dl, 0o700)?;
        let _limpeza_dl = LimpezaDir(temp_dl.clone());

        let arquivo_tar = temp_dl.join(&release.nome_pacote);
        let arquivo_sha = temp_dl.join(format!("{}.sha256", release.nome_pacote));
        self.fonte
            .baixar_arquivo(&release.url_checksum, &arquivo_sha, 4096)?;
        self.fonte.baixar_com_progresso(
            &release.url_pacote,
            &arquivo_tar,
            LIMITE_PACOTE_DESCOMPRIMIDO_BYTES,
            &mut |percentual| progresso(EtapaAtualizacao::ProgressoDownload { percentual }),
        )?;

        progresso(EtapaAtualizacao::VerificandoIntegridade {
            tag: release.tag.clone(),
        });
        let sha_pacote = verificar_arquivo_sha256(&arquivo_tar, &arquivo_sha)?;

        let preparado = self.preparar_staging(
            &arquivo_tar,
            &release.versao,
            &release.tag,
            cfg.canal,
            sha_pacote,
        )?;

        self.decidir_ou_aplicar(politica, preparado, progresso)
    }

    /// Valida um pacote `.tar.gz` local (com `.sha256` obrigatório) e aplica ou agenda conforme `politica`.
    ///
    /// # Errors
    ///
    /// Falha se não conseguir obter a trava, ler ou validar o pacote local, agendar ou concluir
    /// a instalação.
    pub fn atualizar_de_pacote_local(
        &self,
        arquivo_pacote: &Path,
        arquivo_checksum: Option<&Path>,
        canal: Canal,
        tag_informada: Option<&str>,
        politica: PoliticaExecucao,
        progresso: &mut dyn FnMut(EtapaAtualizacao),
    ) -> Result<ResultadoAtualizacao, ErroAtualizacao> {
        let _trava = self.adquirir_trava()?;
        if !arquivo_pacote.is_file() {
            return Err(ErroAtualizacao::PacoteInvalido(format!(
                "pacote não encontrado: {}",
                arquivo_pacote.display()
            )));
        }
        let caminho_sha = if let Some(p) = arquivo_checksum {
            p.to_path_buf()
        } else {
            let mut os = arquivo_pacote.as_os_str().to_owned();
            os.push(".sha256");
            let candidato = PathBuf::from(os);
            if !candidato.is_file() {
                return Err(ErroAtualizacao::ChecksumInvalido(format!(
                    "arquivo .sha256 não encontrado ao lado de {} (informe --checksum)",
                    arquivo_pacote.display()
                )));
            }
            candidato
        };

        let tag = resolver_tag_local(arquivo_pacote, tag_informada, &self.versao_atual()?)?;
        let versao = tag.trim_start_matches('v').to_owned();

        progresso(EtapaAtualizacao::VerificandoIntegridade { tag: tag.clone() });
        let sha_pacote = verificar_arquivo_sha256(arquivo_pacote, &caminho_sha)?;
        let preparado = self.preparar_staging(arquivo_pacote, &versao, &tag, canal, sha_pacote)?;

        self.decidir_ou_aplicar(politica, preparado, progresso)
    }

    /// Aplica imediatamente (ou conforme `politica`) a atualização preparada em `pendente.json`.
    ///
    /// # Errors
    ///
    /// Falha se não houver atualização pendente ou se a trava, a validação ou a aplicação
    /// falhar.
    pub fn aplicar_pendente(
        &self,
        politica: PoliticaExecucao,
        progresso: &mut dyn FnMut(EtapaAtualizacao),
    ) -> Result<ResultadoAtualizacao, ErroAtualizacao> {
        let _trava = self.adquirir_trava()?;
        let pendente = self
            .carregar_pendente()?
            .ok_or(ErroAtualizacao::NenhumaAtualizacaoPendente)?;
        progresso(EtapaAtualizacao::VerificandoIntegridade {
            tag: pendente.tag.clone(),
        });
        let preparado = self.validar_pendente_existente(&pendente)?;
        self.decidir_ou_aplicar(politica, preparado, progresso)
    }

    /// Aguarda o **Turno** ou **Aprovação pendente** em andamento terminar no socket
    /// do daemon e aplica a atualização preparada automaticamente assim que ficar ocioso.
    ///
    /// # Errors
    ///
    /// Falha se a espera for cancelada ou expirar, se a pendência desaparecer ou se houver erro
    /// na consulta ao daemon, na trava, na validação ou na instalação.
    pub fn aguardar_e_aplicar_pendente(
        &self,
        cancelar: &AtomicBool,
        timeout: Option<Duration>,
        progresso: &mut dyn FnMut(EtapaAtualizacao),
    ) -> Result<ResultadoAtualizacao, ErroAtualizacao> {
        if self.carregar_pendente()?.is_none() {
            return Err(ErroAtualizacao::NenhumaAtualizacaoPendente);
        }

        loop {
            if cancelar.load(Ordering::Relaxed) {
                return Err(ErroAtualizacao::Cancelada);
            }
            self.sonda
                .aguardar_ocioso(cancelar, timeout, &mut |atividade| {
                    progresso(EtapaAtualizacao::AguardandoDaemonOcioso { atividade });
                })?;

            let trava = self.adquirir_trava()?;
            if cancelar.load(Ordering::Acquire) {
                return Err(ErroAtualizacao::Cancelada);
            }
            let pendente = self
                .carregar_pendente()?
                .ok_or(ErroAtualizacao::NenhumaAtualizacaoPendente)?;

            if let Some(ativ) = self.sonda.atividade_atual(TIMEOUT_SONDA_CURTA)?
                && ativ.ocupado()
            {
                // Outro Turno começou na janela antes de travar: solta a trava e volta a esperar.
                drop(trava);
                progresso(EtapaAtualizacao::AguardandoDaemonOcioso { atividade: ativ });
                continue;
            }

            progresso(EtapaAtualizacao::VerificandoIntegridade {
                tag: pendente.tag.clone(),
            });
            let preparado = self.validar_pendente_existente(&pendente)?;
            if cancelar.load(Ordering::Acquire) {
                return Err(ErroAtualizacao::Cancelada);
            }
            return self.aplicar_transacao(&preparado, progresso);
        }
    }

    /// Cancela e limpa a atualização agendada em `pendente.json`, se existir.
    ///
    /// # Errors
    ///
    /// Falha se não conseguir obter a trava ou remover o registro da atualização pendente.
    pub fn cancelar_pendente(&self) -> Result<bool, ErroAtualizacao> {
        let _trava = self.adquirir_trava()?;
        let path = self.caminhos.arquivo_pendente();
        if !path.exists() {
            return Ok(false);
        }
        let pend = self.carregar_pendente()?;
        remover_se_existir(&path)?;
        if let Some(p) = pend
            && p.dir_preparado.starts_with(self.caminhos.dir_preparada())
            && p.dir_preparado.exists()
        {
            let _ = fs::remove_dir_all(&p.dir_preparado);
        }
        Ok(true)
    }

    fn adquirir_trava(&self) -> Result<File, ErroAtualizacao> {
        garantir_diretorio(&self.caminhos.dir_atualizacao(), 0o700)?;
        let lock_path = self.caminhos.lock_atualizacao();
        let arquivo = OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(false)
            .mode(0o600)
            .open(lock_path)?;
        match arquivo.try_lock() {
            Ok(()) => Ok(arquivo),
            Err(TryLockError::WouldBlock) => Err(ErroAtualizacao::AtualizacaoEmAndamento),
            Err(TryLockError::Error(e)) => Err(ErroAtualizacao::Io(e)),
        }
    }

    fn preparar_staging(
        &self,
        arquivo_tar: &Path,
        versao: &str,
        tag: &str,
        canal: Canal,
        sha256_pacote: String,
    ) -> Result<PreparadoStaging, ErroAtualizacao> {
        let dir_preparada = self.caminhos.dir_preparada();
        garantir_diretorio(&dir_preparada, 0o700)?;
        let destino = dir_preparada.join(tag);

        let extraido =
            extrair_pacote_seguro(arquivo_tar, &destino, LIMITE_PACOTE_DESCOMPRIMIDO_BYTES)?;
        for bin in ["agi-daemon", "agi-ui", "agi"] {
            if let Err(e) = self.validador.validar(&destino.join(bin)) {
                let _ = fs::remove_dir_all(&destino);
                return Err(e);
            }
        }

        let manifesto = ManifestoPreparado {
            hashes: extraido.hashes.clone(),
        };
        let bytes_manif = serde_json::to_vec_pretty(&manifesto)?;
        gravar_arquivo_atomico(
            &destino.join("manifesto-preparado.json"),
            &bytes_manif,
            0o600,
            0o700,
        )?;

        Ok(PreparadoStaging {
            pendente: AtualizacaoPendente {
                versao: versao.to_owned(),
                tag: tag.to_owned(),
                canal,
                sha256_pacote,
                dir_preparado: destino,
                agendada_em: agora_utc_iso(),
            },
            hashes: extraido.hashes,
        })
    }

    fn validar_pendente_existente(
        &self,
        pendente: &AtualizacaoPendente,
    ) -> Result<PreparadoStaging, ErroAtualizacao> {
        let dir = &pendente.dir_preparado;
        if !dir.is_dir() {
            return Err(ErroAtualizacao::PacoteInvalido(format!(
                "diretório preparado ausente: {}",
                dir.display()
            )));
        }
        let manifesto_path = dir.join("manifesto-preparado.json");
        let manifesto_bytes = fs::read(&manifesto_path).map_err(|_| {
            ErroAtualizacao::PacoteInvalido("manifesto do staging preparado ausente".to_owned())
        })?;
        let manifesto: ManifestoPreparado = serde_json::from_slice(&manifesto_bytes)?;

        for arq in [
            "agi-daemon",
            "agi-ui",
            "agi",
            "agi-daemon.service",
            "AGI.desktop",
            "agi.svg",
        ] {
            let esperado = manifesto.hashes.get(arq).ok_or_else(|| {
                ErroAtualizacao::PacoteInvalido(format!(
                    "hash ausente no staging preparado para {arq}"
                ))
            })?;
            let atual = sha256_arquivo(&dir.join(arq))?;
            if &atual != esperado {
                return Err(ErroAtualizacao::ChecksumInvalido(format!(
                    "arquivo preparado {arq} foi modificado após extração"
                )));
            }
        }

        for bin in ["agi-daemon", "agi-ui", "agi"] {
            self.validador.validar(&dir.join(bin))?;
        }

        Ok(PreparadoStaging {
            pendente: pendente.clone(),
            hashes: manifesto.hashes,
        })
    }

    fn decidir_ou_aplicar(
        &self,
        politica: PoliticaExecucao,
        preparado: PreparadoStaging,
        progresso: &mut dyn FnMut(EtapaAtualizacao),
    ) -> Result<ResultadoAtualizacao, ErroAtualizacao> {
        if politica != PoliticaExecucao::ForcarAgora {
            progresso(EtapaAtualizacao::VerificandoAtividadeDaemon);
            if let Some(atividade) = self.sonda.atividade_atual(TIMEOUT_SONDA_CURTA)?
                && atividade.ocupado()
            {
                return match politica {
                    PoliticaExecucao::Agora => {
                        let _ = fs::remove_dir_all(&preparado.pendente.dir_preparado);
                        Err(ErroAtualizacao::DaemonOcupado(atividade))
                    }
                    PoliticaExecucao::QuandoTerminar => {
                        let json = serde_json::to_vec_pretty(&preparado.pendente)?;
                        gravar_arquivo_atomico(
                            &self.caminhos.arquivo_pendente(),
                            &json,
                            0o600,
                            0o700,
                        )?;
                        progresso(EtapaAtualizacao::Concluida);
                        Ok(ResultadoAtualizacao::Agendada {
                            pendente: preparado.pendente,
                            atividade,
                        })
                    }
                    PoliticaExecucao::ForcarAgora => unreachable!(),
                };
            }
        }

        self.aplicar_transacao(&preparado, progresso)
    }

    fn aplicar_transacao(
        &self,
        preparado: &PreparadoStaging,
        progresso: &mut dyn FnMut(EtapaAtualizacao),
    ) -> Result<ResultadoAtualizacao, ErroAtualizacao> {
        let versao_anterior = self.registro_instalado()?.map(|r| r.versao);
        let servico_estava_ativo = self.servico.esta_ativo().unwrap_or(false);
        let sequencia_antes = self
            .sonda
            .atividade_atual(TIMEOUT_SONDA_CURTA)
            .ok()
            .flatten()
            .map(|a| a.ultima_sequencia);

        progresso(EtapaAtualizacao::PreparandoBackup);
        let backup_arquivos = BackupArquivos::criar(&self.caminhos, versao_anterior.as_deref())?;

        let mut transacao = TransacaoAtualizacao {
            versao_anterior: versao_anterior.clone(),
            versao_nova: preparado.pendente.versao.clone(),
            dir_backup_arquivos: backup_arquivos.dir.clone(),
            backup_banco: None,
            estado: EstadoTransacao::EmAndamento,
            iniciada_em: agora_utc_iso(),
        };
        gravar_transacao(&self.caminhos, &transacao)?;

        progresso(EtapaAtualizacao::ParandoDaemon);
        if let Err(e) = self.servico.parar() {
            let _ = remover_se_existir(&self.caminhos.arquivo_transacao());
            let _ = fs::remove_dir_all(&backup_arquivos.dir);
            return Err(e);
        }

        let backup_banco = match fazer_backup_antes_migracao(
            &self.caminhos.banco_diario(),
            &self.caminhos.dir_backups_banco(),
            &preparado.pendente.versao,
        ) {
            Ok(b) => b,
            Err(e) => {
                if servico_estava_ativo {
                    let _ = self.servico.recarregar_e_iniciar();
                }
                let _ = remover_se_existir(&self.caminhos.arquivo_transacao());
                let _ = fs::remove_dir_all(&backup_arquivos.dir);
                return Err(e);
            }
        };

        transacao.backup_banco.clone_from(&backup_banco);
        let _ = gravar_transacao(&self.caminhos, &transacao);

        match self.executar_troca_e_verificar(preparado, sequencia_antes, &mut transacao, progresso)
        {
            Ok(()) => {
                let novo_registro = VersaoInstalada {
                    versao: preparado.pendente.versao.clone(),
                    tag: preparado.pendente.tag.clone(),
                    canal: preparado.pendente.canal,
                    sha256: preparado.pendente.sha256_pacote.clone(),
                    instalado_em: agora_utc_iso(),
                };
                let reg_json = serde_json::to_vec_pretty(&novo_registro)?;
                gravar_arquivo_atomico(
                    &self.caminhos.arquivo_versao_instalada(),
                    &reg_json,
                    0o600,
                    0o700,
                )?;

                let _ = remover_se_existir(&self.caminhos.arquivo_pendente());
                let _ = remover_se_existir(&self.caminhos.arquivo_transacao());
                if preparado.pendente.dir_preparado.exists() {
                    let _ = fs::remove_dir_all(&preparado.pendente.dir_preparado);
                }
                let _ = fs::remove_dir_all(&backup_arquivos.dir);
                let _ =
                    limpar_backups_antigos(&self.caminhos.dir_backups_banco(), MAX_BACKUPS_BANCO);

                progresso(EtapaAtualizacao::Concluida);
                Ok(ResultadoAtualizacao::Aplicada {
                    versao_anterior,
                    versao_nova: preparado.pendente.versao.clone(),
                    canal: preparado.pendente.canal,
                    backup_banco,
                    reiniciar_ui: true,
                })
            }
            Err(causa) => {
                progresso(EtapaAtualizacao::ExecutandoRollback {
                    motivo: causa.to_string(),
                });
                transacao.estado = EstadoTransacao::EmRollback;
                let _ = gravar_transacao(&self.caminhos, &transacao);

                let (rollback_ok, detalhe_rollback) = self.executar_rollback(
                    &backup_arquivos,
                    backup_banco.as_deref(),
                    servico_estava_ativo,
                );
                if rollback_ok {
                    let _ = remover_se_existir(&self.caminhos.arquivo_transacao());
                }

                Err(ErroAtualizacao::Revertida {
                    causa: Box::new(causa),
                    rollback_ok,
                    detalhe_rollback,
                })
            }
        }
    }

    fn executar_troca_e_verificar(
        &self,
        preparado: &PreparadoStaging,
        sequencia_antes: Option<u64>,
        transacao: &mut TransacaoAtualizacao,
        progresso: &mut dyn FnMut(EtapaAtualizacao),
    ) -> Result<(), ErroAtualizacao> {
        progresso(EtapaAtualizacao::SubstituindoArquivos);
        let dir = &preparado.pendente.dir_preparado;

        let servico_tpl = fs::read_to_string(dir.join("agi-daemon.service"))?;
        let servico_renderizado = renderizar_unidade_systemd(&servico_tpl, &self.caminhos);

        let desktop_tpl = fs::read_to_string(dir.join("AGI.desktop"))?;
        let desktop_renderizado = renderizar_atalho_desktop(&desktop_tpl, &self.caminhos);

        copiar_arquivo_atomico(
            &dir.join("agi-daemon"),
            &self.caminhos.bin_daemon(),
            0o755,
            0o755,
        )?;
        copiar_arquivo_atomico(&dir.join("agi-ui"), &self.caminhos.bin_ui(), 0o755, 0o755)?;
        copiar_arquivo_atomico(&dir.join("agi"), &self.caminhos.bin_cli(), 0o755, 0o755)?;
        gravar_arquivo_atomico(
            &self.caminhos.unidade_systemd(),
            servico_renderizado.as_bytes(),
            0o644,
            0o755,
        )?;
        gravar_arquivo_atomico(
            &self.caminhos.atalho_desktop(),
            desktop_renderizado.as_bytes(),
            0o644,
            0o755,
        )?;
        copiar_arquivo_atomico(
            &dir.join("agi.svg"),
            &self.caminhos.icone_svg(),
            0o644,
            0o755,
        )?;

        self.conferir_arquivos_instalados(
            preparado,
            servico_renderizado.as_bytes(),
            desktop_renderizado.as_bytes(),
        )?;

        transacao.estado = EstadoTransacao::ArquivosTrocados;
        let _ = gravar_transacao(&self.caminhos, transacao);

        progresso(EtapaAtualizacao::IniciandoDaemon);
        self.servico.recarregar_e_iniciar()?;

        progresso(EtapaAtualizacao::VerificandoComunicacao);
        if self.servico.gerenciado() && !self.servico.esta_ativo()? {
            return Err(ErroAtualizacao::ComunicacaoFalhou(
                "agi-daemon não permaneceu ativo após reiniciar".to_owned(),
            ));
        }

        let resumo = self.sonda.verificar_comunicacao(self.timeout_comunicacao)?;
        if resumo.versao_protocolo != agi_protocolo::VERSAO {
            return Err(ErroAtualizacao::ComunicacaoFalhou(format!(
                "versão de protocolo incompatível: {}, esperada {}",
                resumo.versao_protocolo,
                agi_protocolo::VERSAO
            )));
        }
        if let Some(seq_antes) = sequencia_antes
            && resumo.ultima_sequencia < seq_antes
        {
            return Err(ErroAtualizacao::ComunicacaoFalhou(format!(
                "sequência do histórico regrediu de {seq_antes} para {}",
                resumo.ultima_sequencia
            )));
        }
        Ok(())
    }

    fn conferir_arquivos_instalados(
        &self,
        preparado: &PreparadoStaging,
        servico_esperado: &[u8],
        desktop_esperado: &[u8],
    ) -> Result<(), ErroAtualizacao> {
        let pares_hash = [
            ("agi-daemon", self.caminhos.bin_daemon()),
            ("agi-ui", self.caminhos.bin_ui()),
            ("agi", self.caminhos.bin_cli()),
            ("agi.svg", self.caminhos.icone_svg()),
        ];
        for (nome, destino) in pares_hash {
            let esperado = preparado.hashes.get(nome).ok_or_else(|| {
                ErroAtualizacao::PacoteInvalido(format!("hash ausente para {nome}"))
            })?;
            let real = sha256_arquivo(&destino)?;
            if &real != esperado {
                return Err(ErroAtualizacao::ChecksumInvalido(format!(
                    "arquivo instalado {} divergiu após substituição",
                    destino.display()
                )));
            }
        }
        if sha256_arquivo(&self.caminhos.unidade_systemd())? != sha256_bytes(servico_esperado) {
            return Err(ErroAtualizacao::ChecksumInvalido(
                "unidade systemd instalada divergiu após substituição".to_owned(),
            ));
        }
        if sha256_arquivo(&self.caminhos.atalho_desktop())? != sha256_bytes(desktop_esperado) {
            return Err(ErroAtualizacao::ChecksumInvalido(
                "AGI.desktop instalado divergiu após substituição".to_owned(),
            ));
        }
        self.validador.validar(&self.caminhos.bin_daemon())?;
        self.validador.validar(&self.caminhos.bin_ui())?;
        self.validador.validar(&self.caminhos.bin_cli())?;
        Ok(())
    }

    fn executar_rollback(
        &self,
        backup_arquivos: &BackupArquivos,
        backup_banco: Option<&Path>,
        servico_estava_ativo: bool,
    ) -> (bool, Option<String>) {
        let mut problemas = Vec::new();
        let _ = self.servico.parar();

        if let Err(e) = backup_arquivos.restaurar() {
            problemas.push(format!("restaurar arquivos: {e}"));
        }
        if let Some(bk_db) = backup_banco
            && let Err(e) = restaurar_backup_banco(bk_db, &self.caminhos.banco_diario())
        {
            problemas.push(format!("restaurar banco SQLite: {e}"));
        }

        if servico_estava_ativo && backup_arquivos.tinha_daemon() {
            if let Err(e) = self.servico.recarregar_e_iniciar() {
                problemas.push(format!("reiniciar daemon anterior: {e}"));
            } else if let Err(e) = self.sonda.verificar_comunicacao(self.timeout_comunicacao) {
                problemas.push(format!("confirmar comunicação restaurada: {e}"));
            }
        }

        if problemas.is_empty() {
            (true, None)
        } else {
            (false, Some(problemas.join("; ")))
        }
    }
}

#[derive(Debug, Clone)]
struct PreparadoStaging {
    pendente: AtualizacaoPendente,
    hashes: BTreeMap<String, String>,
}

#[derive(Debug, Serialize, Deserialize)]
struct ManifestoPreparado {
    hashes: BTreeMap<String, String>,
}

struct LimpezaDir(PathBuf);

impl Drop for LimpezaDir {
    fn drop(&mut self) {
        if self.0.exists() {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
}

struct ItemBackup {
    chave: &'static str,
    destino: PathBuf,
    modo_arquivo: u32,
    modo_dir: u32,
    existia: bool,
}

struct BackupArquivos {
    dir: PathBuf,
    itens: Vec<ItemBackup>,
}

impl BackupArquivos {
    fn criar(
        caminhos: &CaminhosInstalacao,
        versao_anterior: Option<&str>,
    ) -> Result<Self, ErroAtualizacao> {
        let base = caminhos.dir_backups_arquivos();
        garantir_diretorio(&base, 0o700)?;
        let rotulo = versao_anterior.unwrap_or("sem-versao");
        let dir = base.join(format!("bk-{rotulo}-{}", std::process::id()));
        if dir.exists() {
            fs::remove_dir_all(&dir)?;
        }
        garantir_diretorio(&dir, 0o700)?;

        let alvos = [
            ("agi-daemon", caminhos.bin_daemon(), 0o755, 0o755),
            ("agi-ui", caminhos.bin_ui(), 0o755, 0o755),
            ("agi", caminhos.bin_cli(), 0o755, 0o755),
            (
                "agi-daemon.service",
                caminhos.unidade_systemd(),
                0o644,
                0o755,
            ),
            ("AGI.desktop", caminhos.atalho_desktop(), 0o644, 0o755),
            ("agi.svg", caminhos.icone_svg(), 0o644, 0o755),
            (
                "versao-instalada.json",
                caminhos.arquivo_versao_instalada(),
                0o600,
                0o700,
            ),
        ];

        let mut itens = Vec::with_capacity(alvos.len());
        for (chave, destino, modo_arquivo, modo_dir) in alvos {
            let existia = destino.exists();
            if existia {
                copiar_arquivo_atomico(&destino, &dir.join(chave), 0o600, 0o700)?;
            }
            itens.push(ItemBackup {
                chave,
                destino,
                modo_arquivo,
                modo_dir,
                existia,
            });
        }

        Ok(Self { dir, itens })
    }

    fn tinha_daemon(&self) -> bool {
        self.itens
            .iter()
            .any(|i| i.chave == "agi-daemon" && i.existia)
    }

    fn restaurar(&self) -> Result<(), ErroAtualizacao> {
        for item in &self.itens {
            if item.existia {
                copiar_arquivo_atomico(
                    &self.dir.join(item.chave),
                    &item.destino,
                    item.modo_arquivo,
                    item.modo_dir,
                )?;
            } else {
                remover_se_existir(&item.destino)?;
            }
        }
        Ok(())
    }
}

fn carregar_configuracao_em(
    caminhos: &CaminhosInstalacao,
) -> Result<ConfiguracaoAtualizacao, ErroAtualizacao> {
    let mut cfg = ler_config_arquivo(caminhos)?;
    if let Some(repo) = env::var_os("AGI_REPO") {
        let s = repo.to_string_lossy().trim().to_owned();
        if !s.is_empty() {
            cfg.repositorio = s;
        }
    }
    if let Some(url_base) = env::var_os("AGI_RELEASES_URL") {
        let s = url_base.to_string_lossy().trim().to_owned();
        if !s.is_empty() {
            cfg.url_base = Some(s);
        }
    }
    Ok(cfg)
}

fn ler_config_arquivo(
    caminhos: &CaminhosInstalacao,
) -> Result<ConfiguracaoAtualizacao, ErroAtualizacao> {
    let path = caminhos.arquivo_configuracao();
    if !path.exists() {
        return Ok(ConfiguracaoAtualizacao::default());
    }
    let bytes = fs::read(path)?;
    Ok(serde_json::from_slice(&bytes)?)
}

fn construir_fonte_do_ambiente(
    cfg: &ConfiguracaoAtualizacao,
) -> Result<Box<dyn FonteReleases>, ErroAtualizacao> {
    if let Some(dir) = env::var_os("AGI_RELEASES_DIR") {
        let p = PathBuf::from(dir);
        if !p.as_os_str().is_empty() {
            return Ok(Box::new(FonteDiretorioLocal::new(p)));
        }
    }
    Ok(Box::new(FonteGitHubCurl::new(
        cfg.repositorio.clone(),
        cfg.url_base.clone(),
    )?))
}

fn gravar_transacao(
    caminhos: &CaminhosInstalacao,
    transacao: &TransacaoAtualizacao,
) -> Result<(), ErroAtualizacao> {
    let json = serde_json::to_vec_pretty(transacao)?;
    gravar_arquivo_atomico(&caminhos.arquivo_transacao(), &json, 0o600, 0o700)
}

fn resolver_tag_local(
    arquivo_pacote: &Path,
    tag_informada: Option<&str>,
    versao_fallback: &str,
) -> Result<String, ErroAtualizacao> {
    if let Some(tag) = tag_informada {
        let limpa = tag.trim();
        let norm = if limpa.starts_with('v') {
            limpa.to_owned()
        } else {
            format!("v{limpa}")
        };
        semver::Version::parse(&norm[1..])
            .map_err(|e| ErroAtualizacao::SemVer(format!("{tag}: {e}")))?;
        return Ok(norm);
    }

    if let Some(nome) = arquivo_pacote.file_name().and_then(|n| n.to_str())
        && let Some(meio) = nome
            .strip_prefix("agi-")
            .and_then(|s| s.strip_suffix("-linux-x86_64.tar.gz"))
        && let Some(sem_v) = meio.strip_prefix('v')
        && semver::Version::parse(sem_v).is_ok()
    {
        return Ok(meio.to_owned());
    }

    Ok(format!("v{}", versao_fallback.trim_start_matches('v')))
}

fn remover_se_existir(caminho: &Path) -> Result<(), ErroAtualizacao> {
    match fs::remove_file(caminho) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(ErroAtualizacao::Io(e)),
    }
}
