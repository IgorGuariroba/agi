//! Auxiliares compartilhados pelos testes de integração do daemon.
#![expect(
    clippy::expect_used,
    reason = "auxiliar de teste fora de #[test]; falhar com mensagem é o desejado"
)]

use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

static CONTADOR: AtomicU32 = AtomicU32::new(0);

/// Diretório temporário exclusivo do teste. O nome junta pid, contador e
/// nanossegundos; `create_dir` falha se já existir, então nada preexistente é
/// reaproveitado nem apagado. Nome curto para o caminho do socket caber no
/// limite de `sun_path` (~108 bytes).
#[derive(Debug)]
pub struct DirTemp(PathBuf);

impl DirTemp {
    pub fn novo() -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.subsec_nanos());
        let n = CONTADOR.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("agi{}-{n}-{nanos}", std::process::id()));
        std::fs::create_dir(&dir).expect("diretório temporário novo");
        Self(dir)
    }

    pub fn caminho(&self, nome: &str) -> PathBuf {
        self.0.join(nome)
    }
}

impl Drop for DirTemp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
