#!/usr/bin/env python3
"""Utilitário de inspeção e validação visual no Hyprland/Wayland (somente mouse).

Encapsula:
- descoberta de janelas via `hyprctl clients -j`
- captura de região ou janela com `grim` e grade opcional de coordenadas absolutas
- movimento, clique e rolagem somente via mouse com `ydotool` calibrado
- execução isolada do `agi-ui` com `XDG_STATE_HOME` e `XDG_CONFIG_HOME` temporários
"""

from __future__ import annotations

import argparse
import json
import os
import pathlib
import re
import subprocess
import sys
import tempfile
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


def cmd_lancar_isolado(args: argparse.Namespace) -> int:
    binario = pathlib.Path(args.bin)
    if not binario.exists():
        print(f"Binário não encontrado: {binario}", file=sys.stderr)
        return 1
    with tempfile.TemporaryDirectory(prefix="agi-ui-isolado-") as tmp:
        raiz = pathlib.Path(tmp)
        env = env_isolado(raiz, sem_daemon=args.sem_daemon)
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


if __name__ == "__main__":
    raise SystemExit(main())
