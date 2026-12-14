//! Cópia consistente (`VACUUM INTO`) e restauração atômica do banco SQLite
//! do daemon antes e durante atualizações (ADR 0008 + ADR 0013).

use std::fs::{self, File, OpenOptions};
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use rusqlite::{Connection, OpenFlags};

use crate::caminhos::{garantir_diretorio, sincronizar_diretorio};
use crate::erro::ErroAtualizacao;

static CONTADOR_BACKUP: AtomicU64 = AtomicU64::new(1);

/// Cria uma cópia autônoma e verificada (`VACUUM INTO` + `PRAGMA integrity_check`)
/// de `caminho_banco` em `dir_backups`, respeitando a trava `<banco>.abertura`
/// do ADR 0008.
///
/// Deve ser chamada com o `agi-daemon` parado antes de iniciar uma versão nova
/// que possa migrar o esquema SQLite. Devolve `Ok(None)` se o banco ainda não
/// existir.
///
/// # Errors
///
/// Falha se não for possível criar o diretório, copiar o banco ou verificar a integridade
/// da cópia.
pub fn fazer_backup_antes_migracao(
    caminho_banco: &Path,
    dir_backups: &Path,
    rotulo: &str,
) -> Result<Option<PathBuf>, ErroAtualizacao> {
    if !caminho_banco.exists() {
        return Ok(None);
    }
    garantir_diretorio(dir_backups, 0o700)?;
    let _trava = travar_abertura(caminho_banco)?;

    let rotulo_seguro: String = rotulo
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '.' || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let seq = CONTADOR_BACKUP.fetch_add(1, Ordering::Relaxed);
    let nome = format!(
        "diario-pre-{rotulo_seguro}-{}-{seq}.sqlite3",
        std::process::id()
    );
    let destino = dir_backups.join(nome);
    if destino.exists() {
        let _ = fs::remove_file(&destino);
    }

    let conexao = Connection::open(caminho_banco)?;
    conexao.busy_timeout(Duration::from_secs(5))?;
    let destino_str = destino.to_str().ok_or_else(|| {
        ErroAtualizacao::BackupBancoFalhou("caminho do backup não é UTF-8 válido".to_owned())
    })?;
    conexao
        .execute("VACUUM INTO ?1", [destino_str])
        .map_err(|e| ErroAtualizacao::BackupBancoFalhou(e.to_string()))?;
    drop(conexao);

    fs::set_permissions(&destino, fs::Permissions::from_mode(0o600))?;
    File::open(&destino)?.sync_all()?;
    verificar_integridade_sqlite(&destino)?;
    sincronizar_diretorio(dir_backups)?;

    Ok(Some(destino))
}

/// Restaura `backup` sobre `caminho_banco` de forma atômica, removendo arquivos
/// `-wal` e `-shm` pós-migração para impedir replay incompatível.
///
/// # Errors
///
/// Falha se a cópia estiver ausente ou inválida ou se não for possível substituir o banco.
pub fn restaurar_backup_banco(backup: &Path, caminho_banco: &Path) -> Result<(), ErroAtualizacao> {
    if !backup.exists() {
        return Err(ErroAtualizacao::BackupBancoFalhou(format!(
            "backup ausente para restauração: {}",
            backup.display()
        )));
    }
    verificar_integridade_sqlite(backup)?;
    let _trava = travar_abertura(caminho_banco)?;

    let dir = caminho_banco.parent().ok_or_else(|| {
        ErroAtualizacao::BackupBancoFalhou("caminho do banco sem diretório pai".to_owned())
    })?;
    garantir_diretorio(dir, 0o700)?;

    let seq = CONTADOR_BACKUP.fetch_add(1, Ordering::Relaxed);
    let temp = dir.join(format!(".diario.restauracao.{}.{seq}", std::process::id()));
    let conteudo = fs::read(backup)?;
    let mut out = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&temp)?;
    let res = (|| -> Result<(), ErroAtualizacao> {
        use std::io::Write;
        out.write_all(&conteudo)?;
        out.sync_all()?;
        Ok(())
    })();
    drop(out);
    if let Err(e) = res {
        let _ = fs::remove_file(&temp);
        return Err(e);
    }

    remover_se_existir(&sufixo_banco(caminho_banco, "-wal"))?;
    remover_se_existir(&sufixo_banco(caminho_banco, "-shm"))?;

    if let Err(e) = fs::rename(&temp, caminho_banco) {
        let _ = fs::remove_file(&temp);
        return Err(e.into());
    }
    sincronizar_diretorio(dir)?;
    verificar_integridade_sqlite(caminho_banco)?;
    Ok(())
}

/// Remove backups antigos em `dir_backups`, mantendo apenas os `manter` mais recentes.
///
/// # Errors
///
/// Falha ao listar o diretório ou consultar os metadados. Erros de remoção são ignorados.
pub fn limpar_backups_antigos(dir_backups: &Path, manter: usize) -> Result<(), ErroAtualizacao> {
    if !dir_backups.exists() {
        return Ok(());
    }
    let mut arquivos = Vec::new();
    for entry in fs::read_dir(dir_backups)? {
        let entry = entry?;
        let meta = entry.metadata()?;
        if meta.is_file() {
            let mod_time = meta.modified().unwrap_or(std::time::UNIX_EPOCH);
            arquivos.push((mod_time, entry.path()));
        }
    }
    if arquivos.len() <= manter {
        return Ok(());
    }
    arquivos.sort_by_key(|a| std::cmp::Reverse(a.0));
    for (_, caminho) in arquivos.into_iter().skip(manter) {
        let _ = fs::remove_file(caminho);
    }
    Ok(())
}

fn verificar_integridade_sqlite(caminho: &Path) -> Result<(), ErroAtualizacao> {
    let conn = Connection::open_with_flags(caminho, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let status: String = conn.pragma_query_value(None, "integrity_check", |r| r.get(0))?;
    if status != "ok" {
        return Err(ErroAtualizacao::BackupBancoFalhou(format!(
            "PRAGMA integrity_check falhou em {}: {status}",
            caminho.display()
        )));
    }
    Ok(())
}

fn travar_abertura(caminho_banco: &Path) -> Result<File, ErroAtualizacao> {
    if let Some(dir) = caminho_banco.parent() {
        garantir_diretorio(dir, 0o700)?;
    }
    let lock_path = sufixo_banco(caminho_banco, ".abertura");
    let arquivo = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .open(lock_path)?;
    arquivo.lock()?;
    Ok(arquivo)
}

fn sufixo_banco(caminho: &Path, sufixo: &str) -> PathBuf {
    let mut os = caminho.as_os_str().to_owned();
    os.push(sufixo);
    PathBuf::from(os)
}

fn remover_se_existir(caminho: &Path) -> Result<(), ErroAtualizacao> {
    match fs::remove_file(caminho) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e.into()),
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn vacuum_into_preserva_wal_e_user_version_e_restauracao_reverte_migracao() {
        let base = std::env::temp_dir().join(format!("agi-banco-teste-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(&base).expect("cria base");
        let db = base.join("diario.sqlite3");
        let backups = base.join("backups");

        // Banco WAL v1 com dados ainda no WAL.
        let conn = Connection::open(&db).expect("abre banco");
        conn.pragma_update(None, "journal_mode", "WAL")
            .expect("wal");
        conn.pragma_update(None, "user_version", 1).expect("v1");
        conn.execute_batch(
            "CREATE TABLE eventos (seq INTEGER PRIMARY KEY, texto TEXT NOT NULL);
             INSERT INTO eventos (seq, texto) VALUES (1, 'antes');",
        )
        .expect("insere");
        drop(conn);

        let backup = fazer_backup_antes_migracao(&db, &backups, "0.2.0")
            .expect("backup")
            .expect("caminho");
        assert!(backup.exists());

        // Simula migração da versão nova para esquema 2.
        let mig = Connection::open(&db).expect("abre mig");
        mig.pragma_update(None, "user_version", 2).expect("v2");
        mig.execute("INSERT INTO eventos (seq, texto) VALUES (2, 'migrado')", [])
            .expect("insere v2");
        drop(mig);

        restaurar_backup_banco(&backup, &db).expect("restaura");

        let restaurado = Connection::open(&db).expect("abre restaurado");
        let uv: i64 = restaurado
            .pragma_query_value(None, "user_version", |r| r.get(0))
            .expect("uv");
        let qtd: i64 = restaurado
            .query_row("SELECT COUNT(*) FROM eventos", [], |r| r.get(0))
            .expect("qtd");
        assert_eq!(uv, 1);
        assert_eq!(qtd, 1);

        let _ = fs::remove_dir_all(&base);
    }
}
