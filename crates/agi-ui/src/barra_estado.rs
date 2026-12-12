//! Persistência local do estado da barra lateral (concluídas, adiadas,
//! títulos renomeados, arquivadas e projetos abertos).

use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::PathBuf;

use agi_protocolo::ThreadId;
use serde::{Deserialize, Serialize};

use crate::estado::{EstadoApp, MetadadosBarraThread, agora_unix_s};

/// Guarda e restaura metadados locais da barra lateral.
#[derive(Debug)]
pub struct ArquivoBarra {
    caminho: PathBuf,
    ultimo_estado: Option<EstadoBarraPersistido>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
struct EstadoBarraPersistido {
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    concluidas: BTreeSet<String>,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    arquivadas: BTreeSet<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    titulos: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    adiadas: BTreeMap<String, u64>,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    projetos: BTreeSet<PathBuf>,
}

impl EstadoBarraPersistido {
    fn vazio(&self) -> bool {
        self.concluidas.is_empty()
            && self.arquivadas.is_empty()
            && self.titulos.is_empty()
            && self.adiadas.is_empty()
            && self.projetos.is_empty()
    }

    fn de_app(estado: &EstadoApp, agora_s: u64) -> Self {
        let mut out = Self {
            projetos: estado.caminhos_projetos(),
            ..Self::default()
        };
        for (id, meta) in &estado.metadados_pendentes {
            if meta.concluida {
                out.concluidas.insert(id.clone());
            }
            if meta.arquivada {
                out.arquivadas.insert(id.clone());
            }
            if let Some(titulo) = &meta.titulo {
                out.titulos.insert(id.clone(), titulo.clone());
            }
            if let Some(ate) = meta.adiada_ate_unix_s
                && ate > agora_s
            {
                out.adiadas.insert(id.clone(), ate);
            }
        }
        for (id, thread) in &estado.threads {
            if thread.concluida_na_barra {
                out.concluidas.insert(id.0.clone());
            }
            if thread.arquivada {
                out.arquivadas.insert(id.0.clone());
            }
            if let Some(titulo) = thread.titulo.as_deref().map(str::trim)
                && !titulo.is_empty()
            {
                out.titulos.insert(id.0.clone(), titulo.to_owned());
            }
            if let Some(ate) = thread.adiada_ate_unix_s
                && ate > agora_s
            {
                out.adiadas.insert(id.0.clone(), ate);
            }
        }
        out
    }
}

impl ArquivoBarra {
    /// Cria o gerenciador para o arquivo indicado.
    #[must_use]
    pub const fn novo(caminho: PathBuf) -> Self {
        Self {
            caminho,
            ultimo_estado: None,
        }
    }

    /// Restaura metadados persistidos e registra os projetos conhecidos.
    pub fn restaurar(&mut self, estado: &mut EstadoApp) -> io::Result<()> {
        let bytes = match fs::read(&self.caminho) {
            Ok(bytes) => bytes,
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                self.ultimo_estado = Some(EstadoBarraPersistido::default());
                return Ok(());
            }
            Err(e) => return Err(e),
        };
        let dados: EstadoBarraPersistido = serde_json::from_slice(&bytes)
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;

        let agora = agora_unix_s();
        for pasta in &dados.projetos {
            if pasta.is_dir() {
                estado.incluir_pasta(pasta.clone());
            }
        }
        let mut ids: BTreeSet<String> = BTreeSet::new();
        ids.extend(dados.concluidas.iter().cloned());
        ids.extend(dados.arquivadas.iter().cloned());
        ids.extend(dados.titulos.keys().cloned());
        ids.extend(dados.adiadas.keys().cloned());
        for id in ids {
            let meta = MetadadosBarraThread {
                concluida: dados.concluidas.contains(&id),
                arquivada: dados.arquivadas.contains(&id),
                titulo: dados.titulos.get(&id).cloned(),
                adiada_ate_unix_s: dados.adiadas.get(&id).copied().filter(|&ate| ate > agora),
            };
            estado.aplicar_metadados_barra(ThreadId(id), meta);
        }
        self.ultimo_estado = Some(dados);
        Ok(())
    }

    /// Salva somente quando houve mudança no estado persistido.
    pub fn salvar_se_mudou(&mut self, estado: &EstadoApp) -> io::Result<()> {
        let atual = EstadoBarraPersistido::de_app(estado, agora_unix_s());
        if self.ultimo_estado.as_ref() == Some(&atual) {
            return Ok(());
        }
        if atual.vazio() {
            self.ultimo_estado = Some(atual);
            match fs::remove_file(&self.caminho) {
                Ok(()) => {}
                Err(e) if e.kind() == io::ErrorKind::NotFound => {}
                Err(e) => return Err(e),
            }
            return Ok(());
        }
        let bytes = serde_json::to_vec_pretty(&atual)
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
        self.ultimo_estado = Some(atual);
        let parent = self
            .caminho
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or_else(|| std::path::Path::new("."));
        fs::create_dir_all(parent)?;
        let nome = self
            .caminho
            .file_name()
            .unwrap_or_default()
            .to_string_lossy();
        let temporario = parent.join(format!(".{nome}.{}.tmp", std::process::id()));
        match fs::remove_file(&temporario) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
            _ => {}
        }
        let mut opcoes = OpenOptions::new();
        opcoes.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opcoes.mode(0o600);
        }
        let mut arquivo = opcoes.open(&temporario)?;
        let resultado: io::Result<()> = (|| {
            arquivo.write_all(&bytes)?;
            arquivo.sync_all()?;
            fs::rename(&temporario, &self.caminho)?;
            Ok(())
        })();
        if resultado.is_err() {
            let _ = fs::remove_file(&temporario);
        }
        resultado
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    use agi_protocolo::{CorpoEvento, Evento, Sequencia};

    fn caminho_tmp(nome: &str) -> PathBuf {
        std::env::temp_dir().join(format!("agi-barra-{}-{nome}.json", std::process::id()))
    }

    #[test]
    fn salva_e_restaura_concluidas_titulos_adiadas_e_projetos() {
        let caminho = caminho_tmp("roundtrip");
        let _ = fs::remove_file(&caminho);
        let pasta_proj = tempfile::tempdir().expect("pasta");
        let mut origem = EstadoApp::new();
        let t1 = origem.abrir_projeto(pasta_proj.path().to_path_buf());
        origem.renomear_thread(&t1, "Sidebar V2");
        origem.concluir_thread(&t1);
        let t2 = origem.criar_thread_local(None);
        origem.adiar_thread(&t2, 3600);
        let t3 = origem.criar_thread_local(None);
        origem.arquivar_thread(&t3);

        let mut arq = ArquivoBarra::novo(caminho.clone());
        arq.salvar_se_mudou(&origem).expect("salva");
        assert!(caminho.exists());

        let mut destino = EstadoApp::new();
        let mut leitura = ArquivoBarra::novo(caminho.clone());
        leitura.restaurar(&mut destino).expect("restaura");

        // Projeto salvo já aparece na lista de projetos.
        assert!(
            destino
                .projetos
                .iter()
                .any(|p| p.caminho.as_deref() == Some(pasta_proj.path()))
        );

        // Quando o daemon reenvia os eventos das threads, os metadados locais são aplicados.
        destino.aplicar_evento(Evento {
            seq: Sequencia(1),
            thread: t1.clone(),
            corpo: CorpoEvento::TurnoConcluido,
        });
        destino.aplicar_evento(Evento {
            seq: Sequencia(2),
            thread: t2.clone(),
            corpo: CorpoEvento::TurnoConcluido,
        });
        destino.aplicar_evento(Evento {
            seq: Sequencia(3),
            thread: t3.clone(),
            corpo: CorpoEvento::TurnoConcluido,
        });

        let th1 = destino.threads.get(&t1).expect("t1");
        assert!(th1.concluida_na_barra);
        assert_eq!(th1.titulo.as_deref(), Some("Sidebar V2"));
        let th2 = destino.threads.get(&t2).expect("t2");
        assert!(th2.esta_adiada(agora_unix_s()));
        let th3 = destino.threads.get(&t3).expect("t3");
        assert!(th3.arquivada);

        fs::remove_file(caminho).expect("limpa");
    }

    #[test]
    fn remove_arquivo_quando_nao_ha_metadados() {
        let caminho = caminho_tmp("vazio");
        let _ = fs::remove_file(&caminho);
        let mut app = EstadoApp::new();
        let t1 = app.criar_thread_local(None);
        app.concluir_thread(&t1);
        let mut arq = ArquivoBarra::novo(caminho.clone());
        arq.salvar_se_mudou(&app).expect("salva");
        assert!(caminho.exists());

        app.reabrir_thread(&t1);
        arq.salvar_se_mudou(&app).expect("remove");
        assert!(!caminho.exists());
    }
}
