//! Seam: onde o daemon põe o socket e como o abre e fecha (ADR 0010, ADR 0005).

mod comum;

use std::ffi::OsString;
use std::io::ErrorKind;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;

use agi_daemon::caminhos::{caminho_diario, caminho_socket};
use agi_daemon::ouvinte;
use comum::DirTemp;

#[test]
fn socket_fica_em_agi_dentro_do_xdg_runtime_dir() {
    let caminho = caminho_socket(Some(OsString::from("/run/user/1000")));

    assert_eq!(
        caminho.expect("caminho"),
        PathBuf::from("/run/user/1000/agi/daemon.sock")
    );
}

#[test]
fn sem_xdg_runtime_dir_ou_relativo_falha_em_vez_de_usar_o_tmp_compartilhado() {
    for valor in [
        None,
        Some(OsString::new()),
        Some(OsString::from("run/user")),
    ] {
        let r = caminho_socket(valor.clone());

        assert!(
            matches!(&r, Err(e) if e.kind() == ErrorKind::NotFound),
            "{valor:?} → {r:?}"
        );
    }
}

#[test]
fn diario_fica_no_xdg_state_home_ou_em_local_state() {
    assert_eq!(
        caminho_diario(
            Some(OsString::from("/x/state")),
            Some(OsString::from("/home/u"))
        )
        .expect("caminho"),
        PathBuf::from("/x/state/agi/diario.jsonl")
    );
    assert_eq!(
        caminho_diario(None, Some(OsString::from("/home/u"))).expect("caminho"),
        PathBuf::from("/home/u/.local/state/agi/diario.jsonl")
    );
    assert!(caminho_diario(None, None).is_err());
}

#[tokio::test]
async fn abrir_cria_o_diretorio_com_0700() {
    let dir = DirTemp::novo();
    let caminho = dir.caminho("agi/d.sock");

    let (_ouvinte, _guarda) = ouvinte::abrir(&caminho).await.expect("abre");

    let modo = std::fs::metadata(dir.caminho("agi"))
        .expect("diretório")
        .permissions()
        .mode();
    assert_eq!(modo & 0o777, 0o700);
}

#[tokio::test]
async fn outra_instancia_viva_nao_tem_o_socket_removido() {
    let dir = DirTemp::novo();
    let caminho = dir.caminho("d.sock");
    let (viva, _guarda) = ouvinte::abrir(&caminho).await.expect("primeira");

    let r = ouvinte::abrir(&caminho).await;

    assert!(
        matches!(&r, Err(e) if e.kind() == ErrorKind::AddrInUse),
        "{r:?}"
    );
    tokio::net::UnixStream::connect(&caminho)
        .await
        .expect("a instância viva continua acessível");
    drop(viva);
}

#[tokio::test]
async fn socket_orfao_de_instancia_morta_e_substituido() {
    let dir = DirTemp::novo();
    let caminho = dir.caminho("d.sock");
    drop(std::os::unix::net::UnixListener::bind(&caminho).expect("socket órfão"));
    assert!(caminho.exists());

    let r = ouvinte::abrir(&caminho).await;

    assert!(r.is_ok(), "{r:?}");
}

#[tokio::test]
async fn arquivo_que_nao_e_socket_nao_e_apagado() {
    let dir = DirTemp::novo();
    let caminho = dir.caminho("d.sock");
    std::fs::write(&caminho, "dados").expect("arquivo comum");

    let r = ouvinte::abrir(&caminho).await;

    assert!(
        matches!(&r, Err(e) if e.kind() == ErrorKind::AlreadyExists),
        "{r:?}"
    );
    assert_eq!(std::fs::read_to_string(&caminho).expect("intacto"), "dados");
}

#[tokio::test]
async fn ao_encerrar_a_entrada_do_socket_e_removida() {
    let dir = DirTemp::novo();
    let caminho = dir.caminho("d.sock");
    let (ouvinte, guarda) = ouvinte::abrir(&caminho).await.expect("abre");

    drop(ouvinte);
    drop(guarda);

    assert!(!caminho.exists());
}
