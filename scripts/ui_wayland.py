#!/usr/bin/env python3
"""Utilitário de inspeção e validação visual no Hyprland/Wayland (somente mouse).

Encapsula:
- descoberta de janelas via `hyprctl clients -j`
- captura de região ou janela com `grim` e grade opcional de coordenadas absolutas
- movimento, clique e rolagem somente via mouse com `ydotool` calibrado
- execução isolada do `agi-ui` com `XDG_STATE_HOME` e `XDG_CONFIG_HOME` temporários
- bancada da paridade: par `agi-daemon` + `agi-ui` com HOME, XDG, socket, diário e
  Projeto descartáveis em `target/paridade/`, preservando o compositor
"""

from __future__ import annotations

import argparse
import json
import os
import pathlib
import re
import shutil
import signal
import socket
import subprocess
import sys
import tempfile
import threading
import time
import unittest
from typing import Any

BOTOES_YDOTOOL: dict[str, list[str]] = {
    "esquerdo": ["0xC0"],
    "direito": ["0xC1"],
    "meio": ["0xC2"],
    "duplo": ["--repeat", "2", "0xC0"],
}


def socket_ydotool(uid: int | None = None) -> str:
    """Resolve o socket do serviço de usuário do `ydotool`."""
    if atual := os.environ.get("YDOTOOL_SOCKET"):
        return atual
    usuario = os.getuid() if uid is None else uid
    return f"/run/user/{usuario}/.ydotool_socket"


def coordenada_ydotool(screen_x: int, screen_y: int, fator: float = 2.0) -> tuple[int, int]:
    """Converte coordenadas absolutas da tela para o espaço de entrada do `ydotool`."""
    if fator <= 0:
        raise ValueError(f"Fator de calibração inválido: {fator}")
    return round(screen_x / fator), round(screen_y / fator)


def formatar_geometria(at: list[int], size: list[int]) -> str:
    """Formata geometria aceita pelo `grim -g` (`X,Y WxH`)."""
    return f"{at[0]},{at[1]} {size[0]}x{size[1]}"


def filtrar_janela(
    janelas: list[dict[str, Any]],
    app_class: str | None = None,
    titulo: str | None = None,
    workspace: int | None = None,
) -> dict[str, Any]:
    """Encontra a primeira janela que corresponde aos critérios informados."""
    re_class = re.compile(app_class, re.IGNORECASE) if app_class else None
    re_titulo = re.compile(titulo, re.IGNORECASE) if titulo else None
    for janela in janelas:
        ws = janela.get("workspace", {}).get("id")
        if workspace is not None and ws != workspace:
            continue
        if re_class and not re_class.search(str(janela.get("class", ""))):
            continue
        if re_titulo and not re_titulo.search(str(janela.get("title", ""))):
            continue
        return janela
    raise LookupError("Nenhuma janela corresponde aos filtros informados.")


def hyprctl_json(subcomando: str) -> Any:
    saida = subprocess.check_output(["hyprctl", subcomando, "-j"], text=True)
    return json.loads(saida)


def desenhar_grade(
    entrada: pathlib.Path,
    saida: pathlib.Path,
    offset_x: int,
    offset_y: int,
    passo: int = 20,
    recorte: tuple[int, int, int, int] | None = None,
) -> None:
    """Desenha grade de coordenadas absolutas de tela sobre a captura."""
    from PIL import Image, ImageDraw  # import tardio: opcional quando sem --grade

    im = Image.open(entrada).convert("RGBA")
    if recorte is not None:
        im = im.crop(recorte)
        offset_x += recorte[0]
        offset_y += recorte[1]

    desenho = ImageDraw.Draw(im)
    for x in range(0, im.width, passo):
        desenho.line([(x, 0), (x, im.height)], fill=(255, 80, 80, 90))
        if x % (passo * 2) == 0:
            desenho.text((x + 2, 2), str(offset_x + x), fill=(255, 220, 80, 255))
    for y in range(0, im.height, passo):
        desenho.line([(0, y), (im.width, y)], fill=(80, 255, 80, 90))
        if y % (passo * 2) == 0:
            desenho.text((2, y + 2), str(offset_y + y), fill=(120, 255, 180, 255))
    im.save(saida)


def env_isolado(
    raiz: pathlib.Path,
    env_base: dict[str, str] | None = None,
    sem_daemon: bool = False,
) -> dict[str, str]:
    """Monta variáveis XDG isoladas para não gravar estado descartável na sessão real."""
    env = dict(os.environ if env_base is None else env_base)
    estado = raiz / "state"
    config = raiz / "config"
    estado.mkdir(parents=True, exist_ok=True)
    config.mkdir(parents=True, exist_ok=True)
    env["XDG_STATE_HOME"] = str(estado)
    env["XDG_CONFIG_HOME"] = str(config)
    if sem_daemon:
        runtime = raiz / "runtime"
        runtime.mkdir(parents=True, exist_ok=True)
        env["XDG_RUNTIME_DIR"] = str(runtime)
    return env


def executar_ydotool(args: list[str]) -> None:
    env = dict(os.environ)
    env["YDOTOOL_SOCKET"] = socket_ydotool()
    subprocess.run(["ydotool", *args], env=env, check=True)


def cmd_janelas(args: argparse.Namespace) -> int:
    janelas = hyprctl_json("clients")
    ws_ativo = hyprctl_json("activeworkspace").get("id") if args.ativo else None
    for c in janelas:
        ws = c.get("workspace", {}).get("id")
        if ws_ativo is not None and ws != ws_ativo:
            continue
        print(
            f"ws={ws} class={c.get('class', '')!r} title={c.get('title', '')!r} "
            f"at={c.get('at')} size={c.get('size')}"
        )
    return 0


def cmd_capturar(args: argparse.Namespace) -> int:
    saida = pathlib.Path(args.saida)
    saida.parent.mkdir(parents=True, exist_ok=True)

    if args.geometria:
        geometria = args.geometria
        pos_str, _ = geometria.split(" ", 1)
        ox, oy = (int(v) for v in pos_str.split(",", 1))
    elif args.app_class or args.titulo:
        ws_ativo = hyprctl_json("activeworkspace").get("id") if args.ativo else None
        janela = filtrar_janela(
            hyprctl_json("clients"),
            app_class=args.app_class,
            titulo=args.titulo,
            workspace=ws_ativo,
        )
        at = janela["at"]
        size = janela["size"]
        ox, oy = int(at[0]), int(at[1])
        geometria = formatar_geometria(at, size)
    else:
        geometria = None
        ox, oy = 0, 0

    comando = ["grim"]
    if geometria:
        comando.extend(["-g", geometria])
    comando.append(str(saida))
    subprocess.run(comando, check=True)

    if args.grade:
        recorte = tuple(args.recorte) if args.recorte else None
        desenhar_grade(
            saida,
            pathlib.Path(args.grade),
            offset_x=ox,
            offset_y=oy,
            passo=args.passo,
            recorte=recorte,
        )
    print(f"Capturado: {saida} (offset={ox},{oy})")
    return 0


def cmd_mover(args: argparse.Namespace) -> int:
    yx, yy = coordenada_ydotool(args.x, args.y, args.fator)
    executar_ydotool(["mousemove", "--absolute", "-x", str(yx), "-y", str(yy)])
    if args.espera > 0:
        time.sleep(args.espera)
    if args.confirmar:
        pos = subprocess.check_output(["hyprctl", "cursorpos"], text=True).strip()
        print(f"Cursor em: {pos}")
    return 0


def cmd_clicar(args: argparse.Namespace) -> int:
    yx, yy = coordenada_ydotool(args.x, args.y, args.fator)
    executar_ydotool(["mousemove", "--absolute", "-x", str(yx), "-y", str(yy)])
    time.sleep(args.pausa_antes)
    executar_ydotool(["click", *BOTOES_YDOTOOL[args.botao]])
    if args.espera > 0:
        time.sleep(args.espera)
    return 0


def cmd_rolar(args: argparse.Namespace) -> int:
    executar_ydotool(["mousemove", "-w", "--", "0", str(args.delta)])
    if args.espera > 0:
        time.sleep(args.espera)
    return 0


RAIZ_REPO = pathlib.Path(__file__).resolve().parent.parent
BASE_PARIDADE = RAIZ_REPO / "target" / "paridade"
# `sun_path` do Linux tem 108 bytes, incluindo o NUL final.
LIMITE_SOCKET = 107
# Variáveis que apontariam o par isolado para dados da sessão real.
VAZAMENTOS = ("CODEX_HOME", "CLAUDE_CONFIG_DIR", "AGI_AMOSTRA_WAV")


class ErroBancada(RuntimeError):
    """Falha da bancada isolada, com mensagem pronta para o usuário."""


def wayland_absoluto(env: dict[str, str]) -> str:
    """Caminho absoluto do socket do compositor.

    O par isolado recebe outro `XDG_RUNTIME_DIR`; um `WAYLAND_DISPLAY` relativo
    passaria a apontar para lá e a janela não abriria.
    """
    nome = env.get("WAYLAND_DISPLAY")
    if not nome:
        raise ErroBancada("WAYLAND_DISPLAY ausente: rode dentro da sessão Wayland.")
    caminho = pathlib.Path(nome)
    if not caminho.is_absolute():
        runtime = env.get("XDG_RUNTIME_DIR")
        if not runtime or not pathlib.Path(runtime).is_absolute():
            raise ErroBancada("WAYLAND_DISPLAY relativo sem XDG_RUNTIME_DIR absoluto.")
        caminho = pathlib.Path(runtime) / nome
    if not caminho.exists():
        raise ErroBancada(f"Socket do compositor não existe: {caminho}")
    return str(caminho)


def validar_socket(caminho: pathlib.Path) -> None:
    """Recusa caminhos que o kernel não aceitaria em `bind` de socket Unix."""
    if len(os.fsencode(caminho)) > LIMITE_SOCKET:
        raise ErroBancada(
            f"Socket do daemon passa de 108 bytes ({caminho}); use --base mais curta."
        )


def env_bancada(raiz: pathlib.Path, env_base: dict[str, str]) -> dict[str, str]:
    """Ambiente do par daemon + UI: HOME, XDG, Projeto e socket sob `raiz`."""
    wayland = wayland_absoluto(env_base)
    env = {
        k: v
        for k, v in env_base.items()
        if k not in VAZAMENTOS and not k.startswith("GIT_")
    }
    for var, sub in [
        ("HOME", "home"),
        ("XDG_CONFIG_HOME", "config"),
        ("XDG_STATE_HOME", "state"),
        ("XDG_DATA_HOME", "data"),
        ("XDG_CACHE_HOME", "cache"),
        ("XDG_RUNTIME_DIR", "runtime"),
        ("AGI_PROJETO", "projeto"),
    ]:
        pasta = raiz / sub
        pasta.mkdir(parents=True, exist_ok=True)
        env[var] = str(pasta)
    (raiz / "runtime").chmod(0o700)
    env["WAYLAND_DISPLAY"] = wayland
    env["GIT_CEILING_DIRECTORIES"] = str(raiz)
    return env


def _repassar_saida(proc: subprocess.Popen[bytes], arquivo: pathlib.Path, log: Any) -> threading.Thread:
    """Copia a saída do daemon para `daemon.log` e para o terminal, com prefixo."""

    def copiar() -> None:
        assert proc.stdout is not None
        with arquivo.open("ab") as destino:
            for linha in proc.stdout:
                destino.write(linha)
                destino.flush()
                print(f"[daemon] {linha.decode(errors='replace').rstrip()}", file=log, flush=True)

    t = threading.Thread(target=copiar, daemon=True)
    t.start()
    return t


def _socket_pronto(caminho: pathlib.Path) -> bool:
    with socket.socket(socket.AF_UNIX, socket.SOCK_STREAM) as s:
        try:
            s.connect(str(caminho))
        except OSError:
            return False
    return True


def _encerrar(proc: subprocess.Popen[bytes] | None, nome: str, graca: float, log: Any) -> int | None:
    """SIGTERM no grupo do processo; SIGKILL se não sair dentro da graça."""
    if proc is None:
        return None
    if proc.poll() is not None:
        return proc.returncode
    try:
        os.killpg(proc.pid, signal.SIGTERM)
    except ProcessLookupError:
        pass
    try:
        return proc.wait(timeout=graca)
    except subprocess.TimeoutExpired:
        print(f"{nome} não saiu em {graca:g}s; enviando SIGKILL.", file=log, flush=True)
        try:
            os.killpg(proc.pid, signal.SIGKILL)
        except ProcessLookupError:
            pass
        return proc.wait()


class _Sinal(Exception):
    pass


def executar_bancada(
    ui: pathlib.Path,
    daemon: pathlib.Path,
    base: pathlib.Path = BASE_PARIDADE,
    env_base: dict[str, str] | None = None,
    espera_socket: float = 15.0,
    graca: float = 12.0,
    manter: bool = False,
    log: Any = sys.stderr,
) -> int:
    """Sobe daemon e UI isolados em `base/agi-*`, espera a UI e limpa tudo.

    Retorna o código da UI; 1 para erro da bancada ou queda do daemon.
    """
    for nome, binario in (("UI", ui), ("Daemon", daemon)):
        if not binario.is_file():
            print(f"{nome} não encontrado: {binario}", file=log, flush=True)
            return 1
    base.mkdir(parents=True, exist_ok=True)
    raiz = pathlib.Path(tempfile.mkdtemp(prefix="agi-", dir=base))
    proc_d: subprocess.Popen[bytes] | None = None
    proc_u: subprocess.Popen[bytes] | None = None
    copia: threading.Thread | None = None
    anteriores: dict[int, Any] = {}

    def interromper(signum: int, _frame: Any) -> None:
        raise _Sinal(signum)

    if threading.current_thread() is threading.main_thread():
        for s in (signal.SIGTERM, signal.SIGHUP):
            anteriores[s] = signal.signal(s, interromper)
    codigo = 1
    try:
        env = env_bancada(raiz, dict(os.environ if env_base is None else env_base))
        sock = pathlib.Path(env["XDG_RUNTIME_DIR"]) / "agi" / "daemon.sock"
        validar_socket(sock)
        cwd = env["AGI_PROJETO"]
        print(f"Bancada isolada em {raiz} (compositor {env['WAYLAND_DISPLAY']})", file=log, flush=True)

        # Grupo próprio: o encerramento alcança também os filhos (Agentes, terminais).
        proc_d = subprocess.Popen(
            [str(daemon.resolve())],
            env=env,
            cwd=cwd,
            stdin=subprocess.DEVNULL,
            stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT,
            start_new_session=True,
        )
        copia = _repassar_saida(proc_d, raiz / "daemon.log", log)
        limite = time.monotonic() + espera_socket
        while not _socket_pronto(sock):
            if proc_d.poll() is not None:
                copia.join(timeout=2)
                raise ErroBancada(f"Daemon saiu com código {proc_d.returncode} antes de abrir {sock}.")
            if time.monotonic() > limite:
                raise ErroBancada(f"Daemon não abriu {sock} em {espera_socket:g}s.")
            time.sleep(0.05)

        print(f"Daemon pronto (pid {proc_d.pid}); iniciando {ui}", file=log, flush=True)
        proc_u = subprocess.Popen([str(ui.resolve())], env=env, cwd=cwd, start_new_session=True)
        while proc_u.poll() is None:
            if proc_d.poll() is not None:
                raise ErroBancada(f"Daemon caiu com código {proc_d.returncode} com a UI aberta.")
            time.sleep(0.1)
        codigo = proc_u.returncode
    except ErroBancada as e:
        print(f"Erro da bancada: {str(e)[0].lower()}{str(e)[1:]}", file=log, flush=True)
        codigo = 1
    except OSError as e:
        print(f"Erro da bancada: {e}", file=log, flush=True)
        codigo = 1
    except KeyboardInterrupt:
        print("Interrompido; encerrando o par.", file=log, flush=True)
        codigo = 130
    except _Sinal as s:
        print(f"Sinal {s.args[0]} recebido; encerrando o par.", file=log, flush=True)
        codigo = 128 + int(s.args[0])
    finally:
        _encerrar(proc_u, "UI", graca, log)
        saida_d = _encerrar(proc_d, "Daemon", graca, log)
        if copia is not None:
            copia.join(timeout=2)
        if proc_d is not None and proc_d.stdout is not None:
            proc_d.stdout.close()
        if saida_d not in (None, 0, -signal.SIGTERM) and codigo == 0:
            print(f"Daemon terminou com código {saida_d}.", file=log, flush=True)
            codigo = 1
        for s, h in anteriores.items():
            signal.signal(s, h)
        if manter:
            print(f"Estado mantido em {raiz}", file=log, flush=True)
        else:
            shutil.rmtree(raiz, ignore_errors=True)
    return codigo


def cmd_lancar_isolado(args: argparse.Namespace) -> int:
    binario = pathlib.Path(args.bin)
    if args.daemon:
        return executar_bancada(
            ui=binario,
            daemon=pathlib.Path(args.daemon),
            base=pathlib.Path(args.base),
            manter=args.manter,
        )
    if not binario.exists():
        print(f"Binário não encontrado: {binario}", file=sys.stderr)
        return 1
    with tempfile.TemporaryDirectory(prefix="agi-ui-isolado-") as tmp:
        raiz = pathlib.Path(tmp)
        env = env_isolado(raiz, sem_daemon=args.sem_daemon)
        if args.sem_daemon:
            try:
                env["WAYLAND_DISPLAY"] = wayland_absoluto(dict(os.environ))
            except ErroBancada as e:
                print(f"Erro: {e}", file=sys.stderr)
                return 1
        print(f"Iniciando {binario} com estado isolado em {raiz}", flush=True)
        proc = subprocess.run([str(binario)], env=env, check=False)
        return proc.returncode


def construir_parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(
        description="Validação visual de GUI no Hyprland/Wayland (somente mouse)."
    )
    sub = parser.add_subparsers(dest="subcomando", required=True)

    p_jan = sub.add_parser("janelas", help="Lista janelas do Hyprland.")
    p_jan.add_argument("--ativo", action="store_true", help="Somente workspace ativo.")
    p_jan.set_defaults(func=cmd_janelas)

    p_cap = sub.add_parser("capturar", help="Captura janela ou região com grim.")
    p_cap.add_argument("--app-class", help="Regex para `class` da janela.")
    p_cap.add_argument("--titulo", help="Regex para `title` da janela.")
    p_cap.add_argument("--geometria", help="Geometria explícita `X,Y WxH`.")
    p_cap.add_argument("--ativo", action="store_true", help="Somente workspace ativo.")
    p_cap.add_argument("--saida", required=True, help="Arquivo PNG de saída.")
    p_cap.add_argument("--grade", help="Salva também versão com grade neste PNG.")
    p_cap.add_argument("--passo", type=int, default=20, help="Espaçamento da grade (px).")
    p_cap.add_argument(
        "--recorte",
        type=int,
        nargs=4,
        metavar=("X0", "Y0", "X1", "Y1"),
        help="Recorte relativo à imagem antes de desenhar a grade.",
    )
    p_cap.set_defaults(func=cmd_capturar)

    p_mov = sub.add_parser("mover", help="Move o ponteiro para (screen_x, screen_y).")
    p_mov.add_argument("x", type=int)
    p_mov.add_argument("y", type=int)
    p_mov.add_argument("--fator", type=float, default=2.0)
    p_mov.add_argument("--espera", type=float, default=0.5)
    p_mov.add_argument("--confirmar", action="store_true")
    p_mov.set_defaults(func=cmd_mover)

    p_cli = sub.add_parser("clicar", help="Move e clica somente com mouse em (screen_x, screen_y).")
    p_cli.add_argument("x", type=int)
    p_cli.add_argument("y", type=int)
    p_cli.add_argument("--botao", choices=sorted(BOTOES_YDOTOOL), default="esquerdo")
    p_cli.add_argument("--fator", type=float, default=2.0)
    p_cli.add_argument("--pausa-antes", type=float, default=0.2)
    p_cli.add_argument("--espera", type=float, default=0.5)
    p_cli.set_defaults(func=cmd_clicar)

    p_rol = sub.add_parser("rolar", help="Rola a roda do mouse verticalmente.")
    p_rol.add_argument("delta", type=int, help="Negativo desce, positivo sobe.")
    p_rol.add_argument("--espera", type=float, default=0.3)
    p_rol.set_defaults(func=cmd_rolar)

    p_lan = sub.add_parser(
        "lancar-isolado",
        help="Inicia o agi-ui com XDG_STATE_HOME e XDG_CONFIG_HOME temporários.",
    )
    p_lan.add_argument("--bin", default="target/debug/agi-ui")
    p_lan.add_argument(
        "--sem-daemon",
        action="store_true",
        help="Isola também XDG_RUNTIME_DIR para não conectar ao daemon da sessão.",
    )
    p_lan.add_argument(
        "--daemon",
        metavar="BINARIO",
        help="Sobe também este agi-daemon com HOME, XDG, socket, diário e Projeto "
        "descartáveis em target/paridade/; o par é encerrado quando a UI fecha.",
    )
    p_lan.add_argument(
        "--base",
        default=str(BASE_PARIDADE),
        help="Pasta onde criar o diretório temporário do par (com --daemon).",
    )
    p_lan.add_argument(
        "--manter",
        action="store_true",
        help="Com --daemon, preserva o diretório temporário (diário, daemon.log).",
    )
    p_lan.set_defaults(func=cmd_lancar_isolado)

    return parser


def main(argv: list[str] | None = None) -> int:
    parser = construir_parser()
    args = parser.parse_args(argv)
    return int(args.func(args))


class TestesUiWayland(unittest.TestCase):
    def test_coordenada_ydotool_aplica_fator(self) -> None:
        self.assertEqual(coordenada_ydotool(2560, 1080, 2.0), (1280, 540))
        self.assertEqual(coordenada_ydotool(100, 50, 1.0), (100, 50))
        with self.assertRaises(ValueError):
            coordenada_ydotool(10, 10, 0)

    def test_filtrar_janela_por_app_class_titulo_e_workspace(self) -> None:
        janelas = [
            {"class": "com.t3tools.T3Code", "title": "T3", "workspace": {"id": 1}, "at": [12, 38], "size": [1261, 1030]},
            {"class": "", "title": "agi", "workspace": {"id": 1}, "at": [1287, 38], "size": [1261, 1030]},
            {"class": "", "title": "agi", "workspace": {"id": 2}, "at": [0, 0], "size": [800, 600]},
        ]
        t3 = filtrar_janela(janelas, app_class="T3Code", workspace=1)
        self.assertEqual(formatar_geometria(t3["at"], t3["size"]), "12,38 1261x1030")
        agi = filtrar_janela(janelas, titulo="^agi$", workspace=1)
        self.assertEqual(agi["at"], [1287, 38])
        with self.assertRaises(LookupError):
            filtrar_janela(janelas, app_class="inexistente")

    def test_env_isolado_cria_pastas_e_preserva_ou_isola_runtime(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            raiz = pathlib.Path(tmp)
            env_com_daemon = env_isolado(raiz, env_base={"XDG_RUNTIME_DIR": "/run/user/1000"})
            self.assertEqual(env_com_daemon["XDG_STATE_HOME"], str(raiz / "state"))
            self.assertEqual(env_com_daemon["XDG_CONFIG_HOME"], str(raiz / "config"))
            self.assertEqual(env_com_daemon["XDG_RUNTIME_DIR"], "/run/user/1000")

            env_sem = env_isolado(raiz, env_base={"XDG_RUNTIME_DIR": "/run/user/1000"}, sem_daemon=True)
            self.assertEqual(env_sem["XDG_RUNTIME_DIR"], str(raiz / "runtime"))

    def test_socket_ydotool_padrao(self) -> None:
        anterior = os.environ.pop("YDOTOOL_SOCKET", None)
        try:
            self.assertEqual(socket_ydotool(uid=1000), "/run/user/1000/.ydotool_socket")
        finally:
            if anterior is not None:
                os.environ["YDOTOOL_SOCKET"] = anterior


FAKE_DAEMON = r'''
import json, os, pathlib, signal, socket, sys, time
modo = os.environ.get("FAKE_MODO", "ok")
if modo == "falha":
    print("boom: diário travado", file=sys.stderr, flush=True)
    raise SystemExit(7)
sock = pathlib.Path(os.environ["XDG_RUNTIME_DIR"]) / "agi" / "daemon.sock"
sock.parent.mkdir(parents=True, exist_ok=True)
srv = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
srv.bind(str(sock))
srv.listen(4)
pathlib.Path(os.environ["FAKE_SAIDA"], "daemon.json").write_text(json.dumps(
    {"env": dict(os.environ), "cwd": os.getcwd(), "pid": os.getpid()}))
def termino(*_):
    if modo == "teimoso":
        return
    sock.unlink(missing_ok=True)
    raise SystemExit(0)
signal.signal(signal.SIGTERM, termino)
print("fake daemon ouvindo", flush=True)
while True:
    srv.settimeout(0.2)
    try:
        c, _ = srv.accept()
        c.close()
    except (socket.timeout, OSError):
        pass
'''

FAKE_UI = r'''
import json, os, pathlib, socket
sock = pathlib.Path(os.environ["XDG_RUNTIME_DIR"]) / "agi" / "daemon.sock"
c = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
c.connect(str(sock))
c.close()
pathlib.Path(os.environ["FAKE_SAIDA"], "ui.json").write_text(json.dumps(
    {"env": dict(os.environ), "cwd": os.getcwd(), "pid": os.getpid()}))
raise SystemExit(int(os.environ.get("FAKE_UI_SAIDA", "3")))
'''


def _pid_vivo(pid: int) -> bool:
    try:
        os.kill(pid, 0)
    except ProcessLookupError:
        return False
    # Zumbi ainda responde a kill 0; confira o estado em /proc.
    try:
        estado = pathlib.Path(f"/proc/{pid}/stat").read_text().split(") ", 1)[1][0]
    except (OSError, IndexError):
        return False
    return estado != "Z"


class TestesBancadaDaemon(unittest.TestCase):
    def setUp(self) -> None:
        self._tmp = tempfile.TemporaryDirectory(prefix="bancada-")
        self.tmp = pathlib.Path(self._tmp.name)
        self.saida = self.tmp / "saida"
        self.saida.mkdir()
        self.base = self.tmp / "paridade"
        self.daemon = self._script("fake-daemon", FAKE_DAEMON)
        self.ui = self._script("fake-ui", FAKE_UI)
        self.runtime_real = self.tmp / "run-real"
        self.runtime_real.mkdir()
        (self.runtime_real / "wayland-1").touch()

    def tearDown(self) -> None:
        self._tmp.cleanup()

    def _script(self, nome: str, corpo: str) -> pathlib.Path:
        caminho = self.tmp / nome
        caminho.write_text(f"#!{sys.executable}\n{corpo}")
        caminho.chmod(0o755)
        return caminho

    def _env_base(self, **extra: str) -> dict[str, str]:
        env = {
            "PATH": os.environ.get("PATH", "/usr/bin"),
            "HOME": "/home/real",
            "XDG_RUNTIME_DIR": str(self.runtime_real),
            "WAYLAND_DISPLAY": "wayland-1",
            "XDG_CONFIG_HOME": "/home/real/.config",
            "CODEX_HOME": "/home/real/.codex",
            "CLAUDE_CONFIG_DIR": "/home/real/.claude",
            "GIT_DIR": "/home/real/repo/.git",
            "AGI_PROJETO": "/home/real/projeto",
            "FAKE_SAIDA": str(self.saida),
        }
        env.update(extra)
        return env

    def _rodar(self, env_base: dict[str, str], **kw: Any) -> tuple[int, str]:
        import io

        log = io.StringIO()
        codigo = executar_bancada(
            ui=self.ui,
            daemon=self.daemon,
            base=self.base,
            env_base=env_base,
            espera_socket=kw.pop("espera_socket", 5.0),
            graca=kw.pop("graca", 3.0),
            manter=kw.pop("manter", False),
            log=log,
        )
        return codigo, log.getvalue()

    def test_wayland_absoluto_resolve_nome_relativo_ao_runtime_real(self) -> None:
        env = {"XDG_RUNTIME_DIR": str(self.runtime_real), "WAYLAND_DISPLAY": "wayland-1"}
        self.assertEqual(wayland_absoluto(env), str(self.runtime_real / "wayland-1"))
        absoluto = str(self.runtime_real / "wayland-1")
        self.assertEqual(wayland_absoluto({"WAYLAND_DISPLAY": absoluto}), absoluto)

    def test_wayland_absoluto_falha_visivel_sem_compositor(self) -> None:
        with self.assertRaisesRegex(ErroBancada, "WAYLAND_DISPLAY"):
            wayland_absoluto({"XDG_RUNTIME_DIR": str(self.runtime_real)})
        with self.assertRaisesRegex(ErroBancada, "não existe"):
            wayland_absoluto(
                {"XDG_RUNTIME_DIR": str(self.runtime_real), "WAYLAND_DISPLAY": "wayland-9"}
            )

    def test_env_bancada_isola_tudo_e_remove_vazamentos(self) -> None:
        raiz = self.tmp / "raiz"
        env = env_bancada(raiz, self._env_base())
        for var, sub in [
            ("HOME", "home"),
            ("XDG_CONFIG_HOME", "config"),
            ("XDG_STATE_HOME", "state"),
            ("XDG_DATA_HOME", "data"),
            ("XDG_CACHE_HOME", "cache"),
            ("XDG_RUNTIME_DIR", "runtime"),
            ("AGI_PROJETO", "projeto"),
        ]:
            self.assertEqual(env[var], str(raiz / sub), var)
            self.assertTrue((raiz / sub).is_dir(), sub)
        self.assertEqual((raiz / "runtime").stat().st_mode & 0o777, 0o700)
        self.assertEqual(env["WAYLAND_DISPLAY"], str(self.runtime_real / "wayland-1"))
        self.assertEqual(env["GIT_CEILING_DIRECTORIES"], str(raiz))
        for vazamento in ("CODEX_HOME", "CLAUDE_CONFIG_DIR", "GIT_DIR"):
            self.assertNotIn(vazamento, env)

    def test_socket_longo_demais_vira_erro(self) -> None:
        with self.assertRaisesRegex(ErroBancada, "108"):
            validar_socket(pathlib.Path("/" + "x" * 120) / "daemon.sock")
        validar_socket(pathlib.Path("/curto/agi/daemon.sock"))

    def test_par_sobe_daemon_antes_da_ui_e_limpa_ao_sair(self) -> None:
        codigo, log = self._rodar(self._env_base())
        self.assertEqual(codigo, 3, log)
        d = json.loads((self.saida / "daemon.json").read_text())
        u = json.loads((self.saida / "ui.json").read_text())
        self.assertFalse(_pid_vivo(d["pid"]), "daemon sobreviveu")
        for var in ("HOME", "XDG_RUNTIME_DIR", "XDG_STATE_HOME", "XDG_CONFIG_HOME", "AGI_PROJETO"):
            self.assertEqual(d["env"][var], u["env"][var], var)
            self.assertTrue(d["env"][var].startswith(str(self.base)), var)
        self.assertEqual(d["cwd"], d["env"]["AGI_PROJETO"])
        self.assertEqual(u["cwd"], u["env"]["AGI_PROJETO"])
        self.assertEqual(u["env"]["WAYLAND_DISPLAY"], str(self.runtime_real / "wayland-1"))
        self.assertIn("fake daemon ouvindo", log)
        self.assertEqual(list(self.base.iterdir()), [], "diretório temporário ficou")

    def test_manter_preserva_raiz_com_log_do_daemon(self) -> None:
        codigo, _ = self._rodar(self._env_base(FAKE_UI_SAIDA="0"), manter=True)
        self.assertEqual(codigo, 0)
        (raiz,) = list(self.base.iterdir())
        self.assertIn("fake daemon ouvindo", (raiz / "daemon.log").read_text())

    def test_daemon_que_falha_ao_subir_mostra_erro_e_nao_abre_ui(self) -> None:
        codigo, log = self._rodar(self._env_base(FAKE_MODO="falha"))
        self.assertNotEqual(codigo, 0)
        self.assertIn("boom: diário travado", log)
        self.assertIn("saiu com código 7", log)
        self.assertFalse((self.saida / "ui.json").exists())

    def test_daemon_teimoso_recebe_sigkill(self) -> None:
        codigo, log = self._rodar(self._env_base(FAKE_MODO="teimoso"), graca=0.5)
        self.assertEqual(codigo, 3, log)
        d = json.loads((self.saida / "daemon.json").read_text())
        self.assertFalse(_pid_vivo(d["pid"]))
        self.assertIn("SIGKILL", log)

    def test_binario_ausente_e_erro_visivel(self) -> None:
        import io

        log = io.StringIO()
        codigo = executar_bancada(
            ui=self.ui,
            daemon=self.tmp / "nao-existe",
            base=self.base,
            env_base=self._env_base(),
            log=log,
        )
        self.assertEqual(codigo, 1)
        self.assertIn("não encontrado", log.getvalue())


if __name__ == "__main__":
    raise SystemExit(main())
