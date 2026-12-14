//! Seam: onde o daemon põe o socket e como o abre e fecha (ADR 0010, ADR 0005).

mod comum;

use std::ffi::OsString;
use std::io::ErrorKind;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;

use agi_daemon::caminhos::{caminho_diario, caminho_diario_legado, caminho_socket};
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
        PathBuf::from("/x/state/agi/diario.sqlite3")
    );
    assert_eq!(
        caminho_diario(None, Some(OsString::from("/home/u"))).expect("caminho"),
        PathBuf::from("/home/u/.local/state/agi/diario.sqlite3")
    );
    assert!(caminho_diario(None, None).is_err());
}

#[test]
fn diario_jsonl_das_versoes_anteriores_fica_ao_lado_do_banco() {
    assert_eq!(
        caminho_diario_legado(Some(OsString::from("/x/state")), None).expect("caminho"),
        PathBuf::from("/x/state/agi/diario.jsonl")
    );
    assert_eq!(
        caminho_diario_legado(None, Some(OsString::from("/home/u"))).expect("caminho"),
        PathBuf::from("/home/u/.local/state/agi/diario.jsonl")
    );
    assert!(caminho_diario_legado(None, None).is_err());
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

#[tokio::test]
async fn guarda_nao_apaga_socket_que_nao_e_o_dela() {
    let dir = DirTemp::novo();
    let caminho = dir.caminho("d.sock");
    let (ouvinte, guarda) = ouvinte::abrir(&caminho).await.expect("abre");
    drop(ouvinte);
    // Outra instância tomou o caminho depois (ex.: alguém apagou o nosso).
    std::fs::remove_file(&caminho).expect("remove");
    let outra = std::os::unix::net::UnixListener::bind(&caminho).expect("outra");

    drop(guarda);

    assert!(caminho.exists(), "o socket da outra instância continua");
    std::os::unix::net::UnixStream::connect(&caminho).expect("outra acessível");
    drop(outra);
}

#[tokio::test]
async fn guarda_nao_apaga_socket_proprio_enquanto_listener_esta_vivo() {
    let dir = DirTemp::novo();
    let caminho = dir.caminho("d.sock");
    let (ouvinte, guarda) = ouvinte::abrir(&caminho).await.expect("abre");

    drop(guarda);

    assert!(caminho.exists(), "o listener ainda usa o socket");
    tokio::net::UnixStream::connect(&caminho)
        .await
        .expect("socket do listener continua acessível");
    drop(ouvinte);
}

#[tokio::test]
async fn erro_de_metadados_que_nao_e_not_found_e_propagado() {
    let dir = DirTemp::novo();
    let raiz = dir.caminho("raiz");
    std::fs::create_dir(&raiz).expect("diretório");
    // Um bind indevido falharia pelo tamanho de sun_path antes de consultar a raiz.
    let caminho = raiz.join("x".repeat(120));
    let instancia = ouvinte::travar(&caminho).expect("trava");
    std::fs::remove_file(caminho.with_file_name(format!("{}.lock", "x".repeat(120))))
        .expect("remove lock");
    std::fs::remove_dir(&raiz).expect("remove diretório");
    std::fs::write(&raiz, "intacto").expect("substitui diretório por arquivo");

    let r = ouvinte::abrir_com(instancia).await;

    assert!(
        matches!(&r, Err(e) if e.kind() == ErrorKind::NotADirectory),
        "{r:?}"
    );
    assert_eq!(std::fs::read_to_string(raiz).expect("intacto"), "intacto");
}

#[tokio::test]
async fn erro_de_conexao_que_nao_e_recusa_nao_remove_o_socket() {
    let dir = DirTemp::novo();
    let caminho = dir.caminho("d.sock");
    drop(std::os::unix::net::UnixListener::bind(&caminho).expect("socket"));
    // Sem permissão de escrita no socket, connect falha com EACCES, não ECONNREFUSED.
    std::fs::set_permissions(&caminho, std::fs::Permissions::from_mode(0o000)).expect("chmod");

    let r = ouvinte::abrir(&caminho).await;

    assert!(
        matches!(&r, Err(e) if e.kind() == ErrorKind::PermissionDenied),
        "{r:?}"
    );
    assert!(caminho.exists());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn duas_aberturas_simultaneas_sobre_orfao_so_uma_vence() {
    for _ in 0..50 {
        let dir = DirTemp::novo();
        let caminho = dir.caminho("d.sock");
        drop(std::os::unix::net::UnixListener::bind(&caminho).expect("órfão"));
        let barreira = std::sync::Arc::new(tokio::sync::Barrier::new(2));
        let tarefas: Vec<_> = (0..2)
            .map(|_| {
                let caminho = caminho.clone();
                let barreira = std::sync::Arc::clone(&barreira);
                tokio::spawn(async move {
                    barreira.wait().await;
                    ouvinte::abrir(&caminho).await
                })
            })
            .collect();
        let mut vencedoras = Vec::new();
        let mut perdedoras = 0;
        for t in tarefas {
            match t.await.expect("tarefa") {
                Ok(v) => vencedoras.push(v),
                Err(e) => {
                    assert_eq!(e.kind(), ErrorKind::AddrInUse, "{e}");
                    perdedoras += 1;
                }
            }
        }

        assert_eq!((vencedoras.len(), perdedoras), (1, 1));
        tokio::net::UnixStream::connect(&caminho)
            .await
            .expect("a vencedora continua acessível");
    }
}

#[tokio::test]
async fn guarda_preserva_outro_socket_orfao_no_mesmo_dispositivo() {
    let dir = DirTemp::novo();
    let caminho = dir.caminho("d.sock");
    let (ouvinte, guarda) = ouvinte::abrir(&caminho).await.expect("abre");
    std::fs::rename(&caminho, dir.caminho("anterior.sock")).expect("mantém inode original");
    drop(ouvinte);
    drop(std::os::unix::net::UnixListener::bind(&caminho).expect("novo socket"));
    drop(guarda);
    assert!(caminho.exists());
}

#[tokio::test]
async fn fila_cheia_nao_trava_a_guarda_nem_remove_socket_vivo() {
    let dir = DirTemp::novo();
    let caminho = dir.caminho("d.sock");
    let (ouvinte, guarda) = ouvinte::abrir(&caminho).await.expect("abre");
    // No Linux o backlog zero permite uma conexão pendente.
    rustix::net::listen(&ouvinte, 0).expect("reduz fila");
    let _cliente = tokio::net::UnixStream::connect(&caminho)
        .await
        .expect("ocupa fila");
    let tarefa = tokio::task::spawn_blocking(move || drop(guarda));
    let resultado = tokio::time::timeout(std::time::Duration::from_secs(2), tarefa).await;
    drop(ouvinte);
    resultado
        .expect("guarda não espera accept")
        .expect("libera guarda");
    assert!(caminho.exists());
}
