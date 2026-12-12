//! Persistência local das filas de pedidos por Thread.

use std::collections::VecDeque;
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::PathBuf;

use agi_protocolo::ThreadId;
use serde::{Deserialize, Serialize};

use crate::estado::{EstadoApp, PedidoNaFila};

/// Guarda e restaura as filas locais de pedidos.
#[derive(Debug)]
pub struct ArquivoFilas {
    caminho: PathBuf,
    ultimo_estado: Option<Vec<FilaPersistida>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct FilaPersistida {
    thread: ThreadId,
    pedidos: Vec<PedidoNaFila>,
}

impl ArquivoFilas {
    /// Cria o gerenciador para o arquivo indicado.
    #[must_use]
    pub fn novo(caminho: PathBuf) -> Self {
        Self {
            caminho,
            ultimo_estado: None,
        }
    }

    /// Restaura as filas e deixa todas pausadas para ação explícita do usuário.
    pub fn restaurar(&mut self, estado: &mut EstadoApp) -> io::Result<()> {
        let bytes = match fs::read(&self.caminho) {
            Ok(bytes) => bytes,
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                self.ultimo_estado = Some(Vec::new());
                return Ok(());
            }
            Err(e) => return Err(e),
        };
        let filas: Vec<FilaPersistida> = serde_json::from_slice(&bytes)
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;

        self.ultimo_estado = Some(filas.clone());
        for fila in filas {
            if fila.pedidos.is_empty() {
                continue;
            }
            estado.garantir_thread(&fila.thread);
            if let Some(destino) = fila.pedidos.first().and_then(|p| p.destino.as_ref()) {
                if let Some(pasta) = &destino.pasta {
                    let projeto = estado.incluir_pasta(pasta.clone());
                    estado.associar_thread_projeto(&fila.thread, projeto);
                }
                if let Some(t) = estado.threads.get_mut(&fila.thread) {
                    t.agente = destino.agente;
                }
            }
            if let Some(thread) = estado.threads.get_mut(&fila.thread) {
                thread.fila = VecDeque::from(fila.pedidos);
                thread.fila_pausada = !thread.fila.is_empty();
            }
        }

        Ok(())
    }

    /// Salva somente quando o conteúdo das filas mudou. Após uma falha, só tenta
    /// de novo na próxima mudança, para não repetir o erro a cada quadro.
    pub fn salvar_se_mudou(&mut self, estado: &EstadoApp) -> io::Result<()> {
        let mut filas: Vec<FilaPersistida> = estado
            .threads
            .iter()
            .filter(|(_, thread)| !thread.fila.is_empty() || thread.envio.is_some())
            .map(|(id, thread)| FilaPersistida {
                thread: id.clone(),
                pedidos: thread
                    .envio
                    .iter()
                    .filter_map(PedidoNaFila::do_comando)
                    // O id efêmero criado ao reconstruir o envio não faz parte do arquivo.
                    .map(|mut pedido| {
                        pedido.id = 0;
                        pedido
                    })
                    .chain(thread.fila.iter().cloned())
                    .collect(),
            })
            .collect();
        filas.sort_by(|a, b| a.thread.0.cmp(&b.thread.0));
        if filas.is_empty() {
            if self.ultimo_estado.as_deref() == Some(&[][..]) {
                return Ok(());
            }
            self.ultimo_estado = Some(Vec::new());
            match fs::remove_file(&self.caminho) {
                Ok(()) => {}
                Err(e) if e.kind() == io::ErrorKind::NotFound => {}
                Err(e) => return Err(e),
            }
            return Ok(());
        }

        if self.ultimo_estado.as_ref() == Some(&filas) {
            return Ok(());
        }
        let bytes = serde_json::to_vec_pretty(&filas)
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
        self.ultimo_estado = Some(filas);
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
        // Sobra de uma queda anterior com o mesmo PID não pode travar a gravação.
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
    use agi_protocolo::Esforco;

    fn caminho_tmp(nome: &str) -> PathBuf {
        std::env::temp_dir().join(format!("agi-filas-{}-{nome}.json", std::process::id()))
    }

    #[test]
    fn salva_e_restaura_filas_pausadas_sem_reenviar() {
        let caminho = caminho_tmp("roundtrip");
        let _ = fs::remove_file(&caminho);
        let mut origem = EstadoApp::new();
        let id = origem.criar_thread_local(None);
        let thread = origem.threads.get_mut(&id).expect("operação de fila");
        thread.fila.push_back(PedidoNaFila::novo(
            "pedido".into(),
            Some("m".into()),
            Some(Esforco::High),
        ));
        thread.fila_pausada = false;
        let mut arquivo = ArquivoFilas::novo(caminho.clone());
        arquivo.salvar_se_mudou(&origem).expect("operação de fila");

        let mut restaurado = EstadoApp::new();
        let mut arquivo_leitura = ArquivoFilas::novo(caminho.clone());
        arquivo_leitura
            .restaurar(&mut restaurado)
            .expect("operação de fila");
        let thread = restaurado.threads.get(&id).expect("operação de fila");
        assert_eq!(thread.fila.len(), 1);
        assert!(thread.fila_pausada);
        assert_eq!(thread.fila[0].texto, "pedido");
        assert_eq!(thread.fila[0].modelo.as_deref(), Some("m"));
        assert_eq!(thread.fila[0].esforco, Some(Esforco::High));
        fs::remove_file(caminho).expect("operação de fila");
    }

    #[test]
    fn temporario_de_queda_anterior_nao_impede_a_gravacao() {
        let caminho = caminho_tmp("sobra");
        let nome = caminho.file_name().expect("nome").to_string_lossy();
        let sobra = caminho.with_file_name(format!(".{nome}.{}.tmp", std::process::id()));
        fs::write(&sobra, "incompleto").expect("sobra");
        let mut estado = EstadoApp::new();
        let id = estado.criar_thread_local(None);
        estado
            .threads
            .get_mut(&id)
            .expect("thread")
            .fila
            .push_back(PedidoNaFila::novo("x".into(), None, None));
        ArquivoFilas::novo(caminho.clone())
            .salvar_se_mudou(&estado)
            .expect("grava");
        assert!(!sobra.exists());
        fs::remove_file(caminho).expect("limpa");
    }

    #[test]
    fn arquivo_some_quando_nao_ha_filas() {
        let caminho = caminho_tmp("empty");
        let mut estado = EstadoApp::new();
        let id = estado.criar_thread_local(None);
        estado
            .threads
            .get_mut(&id)
            .expect("operação de fila")
            .fila
            .push_back(PedidoNaFila::novo("x".into(), None, None));
        let mut arquivo = ArquivoFilas::novo(caminho.clone());
        arquivo.salvar_se_mudou(&estado).expect("operação de fila");
        assert!(caminho.exists());
        estado
            .threads
            .get_mut(&id)
            .expect("operação de fila")
            .fila
            .clear();
        arquivo.salvar_se_mudou(&estado).expect("operação de fila");
        assert!(!caminho.exists());
    }
}
