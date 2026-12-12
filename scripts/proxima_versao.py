#!/usr/bin/env python3
"""Calcula e aplica a próxima versão do workspace no Cargo.toml.

Regras:
- Pré-release com sufixo numérico (ex.: 0.1.0-beta.1, 0.1.0-alfa.2): incrementa o sufixo.
- Pré-release sem sufixo numérico (ex.: 0.1.0-beta): adiciona .1.
- Versão estável X.Y.Z: usa Conventional Commits desde a última tag
  (breaking -> major se X >= 1 senão minor; feat -> minor; demais -> patch).
"""

from __future__ import annotations

import argparse
import pathlib
import re
import sys
import unittest

RE_VERSAO = re.compile(
    r"^(?P<major>0|[1-9]\d*)\.(?P<minor>0|[1-9]\d*)\.(?P<patch>0|[1-9]\d*)"
    r"(?:-(?P<pre>[0-9A-Za-z.-]+))?$"
)
RE_PRE_NUM = re.compile(r"^(?P<prefixo>.+\.)(?P<num>0|[1-9]\d*)$")
RE_BREAKING = re.compile(r"^[a-z]+(?:\([^)]+\))?!:|BREAKING CHANGE:", re.MULTILINE)
RE_FEAT = re.compile(r"^feat(?:\([^)]+\))?:", re.MULTILINE)
RE_SECAO = re.compile(r"^\[(?P<nome>[^\]]+)\]\s*$")
RE_LINHA_VERSAO = re.compile(r'^(\s*version\s*=\s*")([^"]+)("\s*)$')


def ler_versao_cargo(conteudo: str) -> str:
    """Extrai o valor de `version` dentro de `[workspace.package]`."""
    em_workspace_package = False
    for linha in conteudo.splitlines():
        if m_sec := RE_SECAO.match(linha.strip()):
            em_workspace_package = m_sec.group("nome").strip() == "workspace.package"
            continue
        if em_workspace_package and (m_ver := RE_LINHA_VERSAO.match(linha)):
            versao = m_ver.group(2)
            if not RE_VERSAO.match(versao):
                raise ValueError(f"Versão inválida no Cargo.toml: {versao!r}")
            return versao
    raise ValueError("Campo `version` não encontrado em [workspace.package].")


def proxima_versao(versao_atual: str, mensagens_commits: str = "") -> str:
    """Calcula a próxima versão SemVer conforme o canal atual e os commits."""
    m = RE_VERSAO.match(versao_atual)
    if not m:
        raise ValueError(f"Versão inválida: {versao_atual!r}")

    major = int(m.group("major"))
    minor = int(m.group("minor"))
    patch = int(m.group("patch"))
    pre = m.group("pre")

    if pre is not None:
        if m_num := RE_PRE_NUM.match(pre):
            proximo = int(m_num.group("num")) + 1
            return f"{major}.{minor}.{patch}-{m_num.group('prefixo')}{proximo}"
        return f"{major}.{minor}.{patch}-{pre}.1"

    if RE_BREAKING.search(mensagens_commits):
        if major >= 1:
            return f"{major + 1}.0.0"
        return f"0.{minor + 1}.0"
    if RE_FEAT.search(mensagens_commits):
        return f"{major}.{minor + 1}.0"
    return f"{major}.{minor}.{patch + 1}"


def substituir_versao_cargo(conteudo: str, nova_versao: str) -> str:
    """Atualiza apenas o campo `version` dentro de `[workspace.package]`."""
    if not RE_VERSAO.match(nova_versao):
        raise ValueError(f"Nova versão inválida: {nova_versao!r}")

    linhas = conteudo.splitlines(keepends=True)
    em_workspace_package = False
    alterado = False
    saida: list[str] = []

    for linha in linhas:
        sem_quebra = linha.rstrip("\r\n")
        quebra = linha[len(sem_quebra) :]
        if m_sec := RE_SECAO.match(sem_quebra.strip()):
            em_workspace_package = m_sec.group("nome").strip() == "workspace.package"
            saida.append(linha)
            continue
        if em_workspace_package and not alterado and (m_ver := RE_LINHA_VERSAO.match(sem_quebra)):
            saida.append(f"{m_ver.group(1)}{nova_versao}{m_ver.group(3)}{quebra}")
            alterado = True
        else:
            saida.append(linha)

    if not alterado:
        raise ValueError("Campo `version` não encontrado em [workspace.package].")
    return "".join(saida)


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(
        description="Calcula e opcionalmente aplica a próxima versão em Cargo.toml."
    )
    parser.add_argument(
        "--cargo-toml",
        type=pathlib.Path,
        default=pathlib.Path("Cargo.toml"),
        help="Caminho do Cargo.toml raiz (padrão: Cargo.toml).",
    )
    parser.add_argument(
        "--commits-stdin",
        action="store_true",
        help="Lê as mensagens de commit da entrada padrão.",
    )
    parser.add_argument(
        "--aplicar",
        action="store_true",
        help="Grava a nova versão diretamente no Cargo.toml.",
    )
    args = parser.parse_args(argv)

    conteudo = args.cargo_toml.read_text(encoding="utf-8")
    atual = ler_versao_cargo(conteudo)
    mensagens = sys.stdin.read() if args.commits_stdin else ""
    proxima = proxima_versao(atual, mensagens)

    if args.aplicar:
        atualizado = substituir_versao_cargo(conteudo, proxima)
        args.cargo_toml.write_text(atualizado, encoding="utf-8")

    print(proxima)
    return 0


class TestesProximaVersao(unittest.TestCase):
    def test_prerelease_incrementa_sufixo(self) -> None:
        self.assertEqual(proxima_versao("0.1.0-beta.1"), "0.1.0-beta.2")
        self.assertEqual(proxima_versao("0.1.0-alfa.9"), "0.1.0-alfa.10")
        self.assertEqual(proxima_versao("1.0.0-rc.2"), "1.0.0-rc.3")
        self.assertEqual(proxima_versao("0.1.0-beta"), "0.1.0-beta.1")

    def test_estavel_usa_conventional_commits(self) -> None:
        self.assertEqual(proxima_versao("0.1.0", "fix(ui): ajuste"), "0.1.1")
        self.assertEqual(proxima_versao("0.1.0", "feat(ui): barra"), "0.2.0")
        self.assertEqual(proxima_versao("0.1.0", "feat!: quebra"), "0.2.0")
        self.assertEqual(proxima_versao("1.2.3", "feat!: quebra"), "2.0.0")
        self.assertEqual(
            proxima_versao("1.2.3", "refactor: interno\n\nBREAKING CHANGE: api"),
            "2.0.0",
        )

    def test_ler_e_substituir_apenas_workspace_package(self) -> None:
        toml = (
            "[workspace]\n"
            'members = ["crates/agi-ui"]\n\n'
            "[workspace.package]\n"
            'edition = "2024"\n'
            'version = "0.1.0-beta.1"\n\n'
            "[workspace.dependencies]\n"
            'serde = { version = "1" }\n'
        )
        self.assertEqual(ler_versao_cargo(toml), "0.1.0-beta.1")
        novo = substituir_versao_cargo(toml, "0.1.0-beta.2")
        self.assertEqual(ler_versao_cargo(novo), "0.1.0-beta.2")
        self.assertIn('serde = { version = "1" }', novo)


if __name__ == "__main__":
    raise SystemExit(main())
