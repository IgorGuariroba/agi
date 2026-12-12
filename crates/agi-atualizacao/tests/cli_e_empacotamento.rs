//! Testes isolados para `packaging/empacotar.sh`, `packaging/install.sh` e
//! o binário CLI `agi`, executados inteiramente em diretórios temporários sem
//! tocar na conta do usuário nem no systemd do host.
#![expect(
    clippy::expect_used,
    reason = "auxiliares de teste fora de #[test]; falhar com mensagem é o desejado"
)]

use std::fs::{self, File};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Shutdown, TcpListener};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixListener;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::thread;
use std::time::Duration;

use agi_atualizacao::{ReleaseBruto, StatusInstalacao, tipos::AtivoRelease};
use agi_protocolo::{Comando, CorpoEvento, Evento, Sequencia, ThreadId, codificar, decodificar};
use flate2::Compression;
use flate2::write::GzEncoder;

static PROXIMO_ID: AtomicU64 = AtomicU64::new(1);

struct TempDir(PathBuf);

impl TempDir {
    fn novo(nome: &str) -> Self {
        let id = PROXIMO_ID.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("agicli-{nome}-{}-{id}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("cria dir temp");
        Self(dir)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn raiz_repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("crates")
        .parent()
        .expect("repo")
        .to_path_buf()
}

fn criar_binarios_stub(dir: &Path) {
    fs::create_dir_all(dir).expect("bin dir");
    for nome in ["agi-daemon", "agi-ui", "agi"] {
        let caminho = dir.join(nome);
        let corpo = if nome == "agi" {
            "#!/bin/sh\nif [ \"${1:-}\" = \"versao\" ]; then echo 'agi 0.1.0'; fi\n"
        } else {
            "#!/bin/sh\nexit 0\n"
        };
        fs::write(&caminho, corpo).expect("grava stub");
        fs::set_permissions(&caminho, fs::Permissions::from_mode(0o755)).expect("chmod");
    }
}

fn rodar_empacotar(tag: &str, bin_dir: &Path, out_dir: &Path) {
    let script = raiz_repo().join("packaging/empacotar.sh");
    let out = Command::new("bash")
        .arg(&script)
        .args(["--tag", tag])
        .arg("--bin-dir")
        .arg(bin_dir)
        .arg("--out-dir")
        .arg(out_dir)
        .output()
        .expect("executa empacotar.sh");
    assert!(
        out.status.success(),
        "empacotar.sh falhou: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

fn cmd_isolado(programa: &Path, home: &Path, runtime: &Path) -> Command {
    let mut cmd = Command::new(programa);
    let config = home.join(".config");
    let data = home.join(".local").join("share");
    let state = home.join(".local").join("state");
    fs::create_dir_all(&config).expect("cfg");
    fs::create_dir_all(&data).expect("data");
    fs::create_dir_all(&state).expect("state");
    fs::create_dir_all(runtime).expect("runtime");

    cmd.env("HOME", home)
        .env("XDG_CONFIG_HOME", &config)
        .env("XDG_DATA_HOME", &data)
        .env("XDG_STATE_HOME", &state)
        .env("XDG_RUNTIME_DIR", runtime)
        .env_remove("AGI_BIN_DIR")
        .env_remove("AGI_SYSTEMD_USER_DIR")
        .env_remove("AGI_DESKTOP_DIR")
        .env_remove("AGI_ICON_DIR")
        .env_remove("AGI_RELEASES_DIR")
        .env_remove("AGI_RELEASES_URL")
        .env_remove("AGI_REPO");
    cmd
}

#[test]
fn empacotar_e_install_sh_instala_valida_desktop_systemd_e_desinstala_preservando_banco() {
    let temp = TempDir::novo("install");
    let bin_stub = temp.path().join("bins");
    let dist = temp.path().join("dist");
    let home = temp.path().join("home");
    let runtime = temp.path().join("runtime");

    criar_binarios_stub(&bin_stub);
    rodar_empacotar("v0.1.0", &bin_stub, &dist);

    let tgz = dist.join("agi-v0.1.0-linux-x86_64.tar.gz");
    let sha = dist.join("agi-v0.1.0-linux-x86_64.tar.gz.sha256");
    assert!(tgz.exists());
    assert!(sha.exists());
    assert!(dist.join("install.sh").exists());
    assert!(dist.join("install.sh.sha256").exists());

    // Prepara um systemctl falso no PATH temporário para testar habilitação sem tocar no host.
    let fake_tools = temp.path().join("fake-tools");
    let log_systemctl = temp.path().join("systemctl.log");
    fs::create_dir_all(&fake_tools).expect("fake tools");
    let fake_systemctl = fake_tools.join("systemctl");
    fs::write(
        &fake_systemctl,
        format!(
            "#!/bin/sh\necho \"$*\" >> '{}'\ncase \"$*\" in\n  *is-active*) exit 3 ;;\n  *) exit 0 ;;\nesac\n",
            log_systemctl.display()
        ),
    )
    .expect("grava systemctl stub");
    fs::set_permissions(&fake_systemctl, fs::Permissions::from_mode(0o755)).expect("chmod");

    let path_com_stub = format!(
        "{}:{}",
        fake_tools.display(),
        std::env::var("PATH").unwrap_or_default()
    );

    let mut inst = cmd_isolado(&dist.join("install.sh"), &home, &runtime);
    inst.env("PATH", &path_com_stub)
        .arg("--archive")
        .arg(&tgz)
        .arg("--checksum")
        .arg(&sha);
    let out = inst.output().expect("roda install.sh");
    assert!(
        out.status.success(),
        "install.sh falhou: stdout={}, stderr={}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );

    let bin_dir = home.join(".local/bin");
    for bin in ["agi-daemon", "agi-ui", "agi"] {
        let p = bin_dir.join(bin);
        assert!(p.exists(), "ausente: {}", p.display());
        let modo = fs::metadata(&p).expect("meta").permissions().mode() & 0o777;
        assert_eq!(modo, 0o755);
    }

    let unit_path = home.join(".config/systemd/user/agi-daemon.service");
    let desktop_path = home.join(".local/share/applications/AGI.desktop");
    let icon_path = home.join(".local/share/icons/hicolor/scalable/apps/agi.svg");
    assert!(unit_path.exists());
    assert!(desktop_path.exists());
    assert!(icon_path.exists());

    // Valida o AGI.desktop instalado com desktop-file-validate.
    let val_desk = Command::new("desktop-file-validate")
        .arg(&desktop_path)
        .output()
        .expect("desktop-file-validate");
    assert!(
        val_desk.status.success(),
        "AGI.desktop inválido: {}",
        String::from_utf8_lossy(&val_desk.stdout)
    );

    // Valida a unidade instalada (`%h` expandido para o HOME isolado do teste).
    let unit_texto = fs::read_to_string(&unit_path).expect("lê unidade");
    assert!(unit_texto.contains("ExecStart=%h/.local/bin/agi-daemon"));
    let unit_verif = temp.path().join("agi-daemon.service");
    fs::write(
        &unit_verif,
        unit_texto.replace("%h", &home.display().to_string()),
    )
    .expect("grava cópia de verificação");
    let val_unit = Command::new("systemd-analyze")
        .args(["verify", "--recursive-errors=no"])
        .arg(&unit_verif)
        .output()
        .expect("systemd-analyze");
    assert!(
        val_unit.status.success(),
        "agi-daemon.service inválido: {}",
        String::from_utf8_lossy(&val_unit.stderr)
    );

    let calls = fs::read_to_string(&log_systemctl).expect("lê log systemctl");
    assert!(calls.contains("--user daemon-reload"));
    assert!(calls.contains("--user enable --now agi-daemon.service"));

    // Simula banco SQLite do usuário e verifica que --uninstall o preserva.
    let db = home.join(".local/state/agi/diario.sqlite3");
    fs::write(&db, b"sqlite-ficticio").expect("grava db");

    let mut uninst = cmd_isolado(&dist.join("install.sh"), &home, &runtime);
    uninst.arg("--uninstall").arg("--skip-systemd");
    let out_un = uninst.output().expect("uninstall");
    assert!(out_un.status.success());
    assert!(!bin_dir.join("agi-daemon").exists());
    assert!(!unit_path.exists());
    assert!(!desktop_path.exists());
    assert!(db.exists(), "diario.sqlite3 deve ser preservado");
}

#[test]
fn install_sh_com_agi_bin_dir_customizado_passa_diretamente_no_systemd_analyze() {
    let temp = TempDir::novo("custom");
    let bin_stub = temp.path().join("bins");
    let dist = temp.path().join("dist");
    let home = temp.path().join("home");
    let runtime = temp.path().join("runtime");
    let custom_bin = temp.path().join("custom-bin");

    criar_binarios_stub(&bin_stub);
    rodar_empacotar("v0.1.0", &bin_stub, &dist);

    let mut inst = cmd_isolado(&dist.join("install.sh"), &home, &runtime);
    inst.env("AGI_BIN_DIR", &custom_bin)
        .arg("--archive")
        .arg(dist.join("agi-v0.1.0-linux-x86_64.tar.gz"))
        .arg("--checksum")
        .arg(dist.join("agi-v0.1.0-linux-x86_64.tar.gz.sha256"))
        .arg("--skip-systemd");
    assert!(inst.output().expect("install custom").status.success());

    let unit_path = home.join(".config/systemd/user/agi-daemon.service");
    let val_custom = Command::new("systemd-analyze")
        .args(["verify", "--recursive-errors=no"])
        .arg(&unit_path)
        .output()
        .expect("systemd-analyze custom");
    assert!(
        val_custom.status.success(),
        "agi-daemon.service customizado inválido: {}",
        String::from_utf8_lossy(&val_custom.stderr)
    );
}

struct ServidorDistHttp {
    porta: u16,
    parar: Arc<AtomicBool>,
    handle: Option<thread::JoinHandle<()>>,
}

impl Drop for ServidorDistHttp {
    fn drop(&mut self) {
        self.parar.store(true, Ordering::Relaxed);
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

fn subir_servidor_http_dist(releases: Vec<u8>, tgz: Vec<u8>, sha: Vec<u8>) -> ServidorDistHttp {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let porta = listener.local_addr().expect("addr").port();
    let parar = Arc::new(AtomicBool::new(false));
    let parar_srv = Arc::clone(&parar);
    listener.set_nonblocking(true).expect("nb");
    let handle = thread::spawn(move || {
        while !parar_srv.load(Ordering::Relaxed) {
            match listener.accept() {
                Ok((mut conn, _)) => {
                    let mut buf = [0u8; 2048];
                    let n = conn.read(&mut buf).unwrap_or(0);
                    let req = String::from_utf8_lossy(&buf[..n]);
                    let path = req
                        .lines()
                        .next()
                        .and_then(|l| l.split_whitespace().nth(1))
                        .unwrap_or("/");
                    let (st, body): (&str, &[u8]) = if path == "/releases.json" {
                        ("200 OK", &releases)
                    } else if path.ends_with(".sha256") {
                        ("200 OK", &sha)
                    } else if path.ends_with(".tar.gz") {
                        ("200 OK", &tgz)
                    } else {
                        ("404 Not Found", b"nope")
                    };
                    let head = format!(
                        "HTTP/1.1 {st}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        body.len()
                    );
                    let _ = conn.write_all(head.as_bytes());
                    let _ = conn.write_all(body);
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    thread::sleep(Duration::from_millis(10));
                }
                Err(_) => break,
            }
        }
    });
    ServidorDistHttp {
        porta,
        parar,
        handle: Some(handle),
    }
}

#[test]
fn install_sh_baixa_via_http_local_no_canal_alfa_e_rejeita_pacote_adulterado() {
    let temp = TempDir::novo("http");
    let bin_stub = temp.path().join("bins");
    let dist = temp.path().join("dist");
    let home = temp.path().join("home");
    let runtime = temp.path().join("runtime");

    criar_binarios_stub(&bin_stub);
    rodar_empacotar("v0.2.0-alfa.1", &bin_stub, &dist);

    let tgz_nome = "agi-v0.2.0-alfa.1-linux-x86_64.tar.gz";
    let sha_nome = "agi-v0.2.0-alfa.1-linux-x86_64.tar.gz.sha256";
    let releases = serde_json::to_vec(&vec![ReleaseBruto {
        tag_name: "v0.2.0-alfa.1".to_owned(),
        name: Some("v0.2.0-alfa.1".to_owned()),
        draft: false,
        prerelease: true,
        body: None,
        published_at: None,
        assets: Vec::<AtivoRelease>::new(),
    }])
    .expect("json");
    let tgz_bytes = fs::read(dist.join(tgz_nome)).expect("tgz");
    let sha_bytes = fs::read(dist.join(sha_nome)).expect("sha");

    let srv = subir_servidor_http_dist(releases, tgz_bytes, sha_bytes);

    let mut inst = cmd_isolado(&dist.join("install.sh"), &home, &runtime);
    inst.args([
        "--base-url",
        &format!("http://127.0.0.1:{}", srv.porta),
        "--channel",
        "alfa",
        "--skip-systemd",
    ]);
    let out = inst.output().expect("install http");
    drop(srv);
    assert!(
        out.status.success(),
        "install.sh http falhou: {}",
        String::from_utf8_lossy(&out.stderr)
    );

    let ver_json: serde_json::Value = serde_json::from_slice(
        &fs::read(home.join(".local/state/agi/versao-instalada.json")).expect("versao"),
    )
    .expect("json");
    assert_eq!(ver_json["tag"], "v0.2.0-alfa.1");
    assert_eq!(ver_json["canal"], "alfa");

    // Testa rejeição de pacote com path traversal (../) mesmo com SHA válido.
    let mal_dir = temp.path().join("mal");
    fs::create_dir_all(&mal_dir).expect("mal dir");
    let mal_tar = construir_tar_simples("../evil", b"oops");
    let mal_tgz = mal_dir.join("agi-v0.9.9-linux-x86_64.tar.gz");
    let f = File::create(&mal_tgz).expect("cria mal");
    let mut gz = GzEncoder::new(f, Compression::default());
    gz.write_all(&mal_tar).expect("escreve mal");
    gz.finish().expect("fin");
    let hash_mal = agi_atualizacao::sha256::sha256_arquivo(&mal_tgz).expect("hash mal");
    let mal_sha = mal_dir.join("agi-v0.9.9-linux-x86_64.tar.gz.sha256");
    fs::write(
        &mal_sha,
        format!("{hash_mal}  agi-v0.9.9-linux-x86_64.tar.gz\n"),
    )
    .expect("sha");

    let mut inst_mal = cmd_isolado(&dist.join("install.sh"), &home, &runtime);
    inst_mal
        .arg("--archive")
        .arg(&mal_tgz)
        .arg("--checksum")
        .arg(&mal_sha)
        .arg("--skip-systemd");
    let out_mal = inst_mal.output().expect("roda mal");
    assert!(!out_mal.status.success(), "deveria rejeitar path traversal");
}

#[test]
fn binario_cli_agi_executa_versao_canal_status_e_pacote_local_em_ambiente_isolado() {
    let temp = TempDir::novo("cli-bin");
    let home = temp.path().join("home");
    let runtime = temp.path().join("runtime");
    let releases_dir = temp.path().join("releases");
    let agi_bin = Path::new(env!("CARGO_BIN_EXE_agi"));

    // Sobe um socket Unix mínimo falando agi-protocolo v1 no runtime isolado.
    let sock = runtime.join("agi/daemon.sock");
    fs::create_dir_all(sock.parent().expect("pai")).expect("cria runtime/agi");
    let listener = UnixListener::bind(&sock).expect("bind socket");
    listener.set_nonblocking(true).expect("nb");
    let parar = Arc::new(AtomicBool::new(false));
    let parar_srv = Arc::clone(&parar);
    let srv = thread::spawn(move || {
        while !parar_srv.load(Ordering::Relaxed) {
            match listener.accept() {
                Ok((stream, _)) => {
                    let _ = stream.set_nonblocking(false);
                    let Ok(mut wr) = stream.try_clone() else {
                        continue;
                    };
                    let mut rd = BufReader::new(stream);
                    let mut linha = String::new();
                    if rd.read_line(&mut linha).unwrap_or(0) > 0
                        && matches!(decodificar::<Comando>(&linha), Ok(Comando::Assinar { .. }))
                    {
                        let ev = Evento {
                            seq: Sequencia(1),
                            thread: ThreadId("t-cli".to_owned()),
                            corpo: CorpoEvento::TurnoConcluido,
                        };
                        let cod = codificar(&ev).expect("cod");
                        let _ = wr.write_all(cod.as_bytes());
                        let _ = wr.flush();
                    }
                    let _ = wr.shutdown(Shutdown::Both);
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    thread::sleep(Duration::from_millis(10));
                }
                Err(_) => break,
            }
        }
    });

    // Empacota usando o próprio binário ELF real `agi` para passar no ValidadorElfLinux!
    let real_bins = temp.path().join("real-bins");
    fs::create_dir_all(&real_bins).expect("real bins");
    for nome in ["agi-daemon", "agi-ui", "agi"] {
        fs::copy(agi_bin, real_bins.join(nome)).expect("copia elf");
        fs::set_permissions(real_bins.join(nome), fs::Permissions::from_mode(0o755))
            .expect("chmod");
    }
    rodar_empacotar("v0.2.0", &real_bins, &releases_dir);

    // 1. `agi versao --json`
    let out_ver = cmd_isolado(agi_bin, &home, &runtime)
        .args(["versao", "--json"])
        .output()
        .expect("agi versao");
    assert!(out_ver.status.success());
    let status: StatusInstalacao = serde_json::from_slice(&out_ver.stdout).expect("status json");
    assert_eq!(status.versao_atual, env!("CARGO_PKG_VERSION"));
    assert_eq!(
        status
            .atividade_daemon
            .expect("daemon ativo")
            .ultima_sequencia,
        1
    );

    // 2. `agi atualizar canal alfa --json`
    let out_canal = cmd_isolado(agi_bin, &home, &runtime)
        .args(["atualizar", "canal", "alfa", "--json"])
        .output()
        .expect("agi canal");
    assert!(out_canal.status.success());

    // 3. `agi atualizar --pacote ... --sem-systemd --json`
    let pacote = releases_dir.join("agi-v0.2.0-linux-x86_64.tar.gz");
    let out_at = cmd_isolado(agi_bin, &home, &runtime)
        .arg("atualizar")
        .arg("--pacote")
        .arg(&pacote)
        .arg("--sem-systemd")
        .arg("--json")
        .output()
        .expect("agi atualizar pacote");
    assert!(
        out_at.status.success(),
        "stderr={}",
        String::from_utf8_lossy(&out_at.stderr)
    );
    let saida: serde_json::Value = serde_json::from_slice(&out_at.stdout).expect("resultado json");
    assert_eq!(saida["resultado"], "aplicada");
    assert_eq!(saida["versao_nova"], "0.2.0");
    assert!(home.join(".local/bin/agi-daemon").exists());
    assert!(home.join(".local/bin/agi-ui").exists());
    assert!(home.join(".local/bin/agi").exists());

    parar.store(true, Ordering::Relaxed);
    let _ = srv.join();
}

fn construir_tar_simples(nome: &str, dados: &[u8]) -> Vec<u8> {
    let mut buf = Vec::new();
    let mut cab = [0u8; 512];
    cab[..nome.len()].copy_from_slice(nome.as_bytes());
    cab[100..108].copy_from_slice(b"0000644\0");
    cab[108..116].copy_from_slice(b"0000000\0");
    cab[116..124].copy_from_slice(b"0000000\0");
    let tam = format!("{:011o}\0", dados.len());
    cab[124..136].copy_from_slice(tam.as_bytes());
    cab[136..148].copy_from_slice(b"00000000000\0");
    cab[148..156].fill(b' ');
    cab[156] = b'0';
    cab[257..263].copy_from_slice(b"ustar\0");
    cab[263..265].copy_from_slice(b"00");
    let soma: u32 = cab.iter().map(|&b| u32::from(b)).sum();
    let cks = format!("{soma:06o}\0 ");
    cab[148..156].copy_from_slice(cks.as_bytes());
    buf.extend_from_slice(&cab);
    buf.extend_from_slice(dados);
    let pad = (512 - (dados.len() % 512)) % 512;
    buf.extend(std::iter::repeat_n(0u8, pad));
    buf.extend(std::iter::repeat_n(0u8, 1024));
    buf
}
