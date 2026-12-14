//! Caminhos locais usados pela interface: socket do daemon e configuração
//! de atalhos. Funções puras para facilitar testes determinísticos.

use std::ffi::OsString;
use std::io;
use std::path::PathBuf;

/// `$XDG_RUNTIME_DIR/agi/daemon.sock`.
///
/// Sem `XDG_RUNTIME_DIR` absoluto, retorna erro em vez de recorrer a um
/// diretório compartilhado como `/tmp`.
///
/// # Errors
///
/// Falha se `XDG_RUNTIME_DIR` estiver ausente ou for relativo.
pub fn caminho_socket(xdg_runtime_dir: Option<OsString>) -> io::Result<PathBuf> {
    let base = absoluto(xdg_runtime_dir).ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::NotFound,
            "XDG_RUNTIME_DIR ausente ou relativo: não foi possível localizar o socket do agi-daemon",
        )
    })?;
    Ok(base.join("agi").join("daemon.sock"))
}

/// `$XDG_CONFIG_HOME/agi/atalhos.json`, ou `$HOME/.config/agi/atalhos.json`.
///
/// # Errors
///
/// Falha se nem `XDG_CONFIG_HOME` nem `HOME` indicar um caminho absoluto.
pub fn caminho_atalhos(
    xdg_config_home: Option<OsString>,
    home: Option<OsString>,
) -> io::Result<PathBuf> {
    let base = absoluto(xdg_config_home)
        .or_else(|| absoluto(home).map(|h| h.join(".config")))
        .ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::NotFound,
                "nem XDG_CONFIG_HOME nem HOME absolutos definidos: sem caminho para atalhos",
            )
        })?;
    Ok(base.join("agi").join("atalhos.json"))
}

fn absoluto(valor: Option<OsString>) -> Option<PathBuf> {
    valor.map(PathBuf::from).filter(|p| p.is_absolute())
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn socket_exige_xdg_runtime_dir_absoluto() {
        let ok = caminho_socket(Some(OsString::from("/run/user/1000"))).expect("caminho válido");
        assert_eq!(ok, PathBuf::from("/run/user/1000/agi/daemon.sock"));

        let ausente = caminho_socket(None).expect_err("sem variável deve falhar");
        assert_eq!(ausente.kind(), io::ErrorKind::NotFound);

        let relativo =
            caminho_socket(Some(OsString::from("relativo/run"))).expect_err("relativo deve falhar");
        assert_eq!(relativo.kind(), io::ErrorKind::NotFound);
    }

    #[test]
    fn atalhos_prefere_xdg_config_home_e_cai_para_home() {
        let via_xdg = caminho_atalhos(
            Some(OsString::from("/xdg/cfg")),
            Some(OsString::from("/home/u")),
        )
        .expect("via XDG");
        assert_eq!(via_xdg, PathBuf::from("/xdg/cfg/agi/atalhos.json"));

        let via_home = caminho_atalhos(None, Some(OsString::from("/home/u"))).expect("via HOME");
        assert_eq!(via_home, PathBuf::from("/home/u/.config/agi/atalhos.json"));

        let relativo_cai = caminho_atalhos(
            Some(OsString::from("cfg-relativo")),
            Some(OsString::from("/home/u")),
        )
        .expect("ignora relativo e usa HOME");
        assert_eq!(
            relativo_cai,
            PathBuf::from("/home/u/.config/agi/atalhos.json")
        );

        let sem_nada = caminho_atalhos(None, None).expect_err("sem base deve falhar");
        assert_eq!(sem_nada.kind(), io::ErrorKind::NotFound);
    }
}
