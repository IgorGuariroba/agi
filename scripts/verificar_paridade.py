#!/usr/bin/env python3
"""Verifica o inventário e os registros do juiz a partir da raiz do checkout."""
import argparse
from collections import Counter, defaultdict
from datetime import datetime, timezone
import json
import os
import re
import subprocess
from pathlib import Path
import sys

# Permite retomar a missão em um shell novo após preparar a bancada.
python_local = Path(__file__).resolve().parents[1] / "target/paridade/python/bin/python3"
if __name__ == "__main__" and sys.prefix == sys.base_prefix and python_local.is_file():
    os.execv(python_local, [str(python_local), *sys.argv])

from jsonschema import Draft202012Validator, ValidationError

DOCS = Path("docs/paridade")
TAG = "v0.1.17-nightly.20261214.6235"


def inventario():
    schema = json.loads((DOCS / "inventario.schema.json").read_text())
    Draft202012Validator.check_schema(schema)
    validador = Draft202012Validator(schema)
    itens = {}
    for arquivo in sorted((DOCS / "inventario").glob("*.json")):
        area = json.loads(arquivo.read_text())
        validador.validate(area)
        for item in area:
            chave = item["id"]
            if chave.split(".")[0] != arquivo.stem or chave in itens:
                raise ValueError(f"{arquivo}: área incorreta ou id duplicado {chave}")
            itens[chave] = item
    return itens


def doms(item):
    """DOMs capturados citados nas fontes; evidências ausentes (outro checkout, CI) ficam de fora."""
    for fonte in item["fontes"]:
        caminho = Path(fonte)
        if caminho.is_dir():
            caminho = caminho / "dom.json"
        if caminho.name == "dom.json" and caminho.is_file():
            yield json.loads(caminho.read_text())


def conferir_medidas(itens):
    """Cada medida com posição precisa existir num elemento do DOM citado (±1 px)."""
    eixos = ("x", "y", "largura", "altura")
    for chave, item in itens.items():
        elementos = [e for dom in doms(item) for e in dom]
        if not elementos:
            continue
        for medida in item["medidas"]:
            for nome, valor in medida["valores"].items():
                if not isinstance(valor, dict) or not all(
                        isinstance(valor.get(e), (int, float)) for e in ("x", "y")):
                    continue
                if not any(all(abs(e[k] - valor[k]) <= 1 for k in eixos if k in valor)
                           and valor.get("nome") in (None, (e.get("nome") or "").strip())
                           for e in elementos):
                    raise ValueError(
                        f"{chave}: medida {nome!r} ({medida['largura']} {medida['tema']}) "
                        "não corresponde a nenhum elemento do DOM nas fontes")


def data(registro):
    momento = datetime.fromisoformat(registro["data"])
    if momento.tzinfo is None or momento > datetime.now(timezone.utc):
        raise ValueError("data futura ou sem fuso horário")
    return momento


def exigir_textos(objeto, campos):
    for campo in campos:
        if not isinstance(objeto.get(campo), str) or not objeto[campo].strip():
            raise ValueError(f"campo obrigatório ausente ou vazio: {campo}")


def registros(arquivo, campo_commit):
    for numero, linha in enumerate((DOCS / arquivo).read_text().splitlines(), 1):
        try:
            registro = json.loads(linha)
            if not isinstance(registro, dict) or registro.get("tag_regua") != TAG:
                raise ValueError("tag da régua inválida")
            exigir_textos(registro, [campo_commit, "data"])
            data(registro)
            if not re.fullmatch("[0-9a-f]{40}", registro[campo_commit]):
                raise ValueError("commit inválido")
        except ValueError as erro:
            raise ValueError(f"{arquivo}:{numero}: {erro}") from erro
        yield registro


def vereditos(itens):
    ultimos = {}
    for registro in registros("vereditos.jsonl", "commit"):
        exigir_textos(registro, ["id", "veredito", "juiz"])
        chave, estado = registro["id"], registro["veredito"]
        if chave not in itens or estado not in ("aprovado", "reprovado", "bloqueio_valido"):
            raise ValueError(f"item ou veredito desconhecido: {chave} {estado}")
        problemas = registro.get("divergencias")
        exige = estado == "reprovado" or (estado == "bloqueio_valido" and not registro.get("prova"))
        if not isinstance(problemas, list) or (estado == "aprovado" and problemas) or (exige and not problemas):
            raise ValueError(f"{chave}: divergências incompatíveis com o veredito")
        for problema in problemas:
            if not isinstance(problema, dict):
                raise ValueError(f"{chave}: divergência inválida")
            exigir_textos(problema, ["dimensao", "esperado_regua", "observado_agi", "evidencia"])
        ultimos[chave] = registro
    return ultimos


def auditoria_geral():
    ultima = None
    for registro in registros("auditorias.jsonl", "commit_master"):
        exigir_textos(registro, ["escopo"])
        novos = registro.get("itens_novos")
        if not isinstance(novos, list) or not all(isinstance(i, dict) for i in novos):
            raise ValueError("lista de itens novos inválida")
        if registro["escopo"] == "regua_inteira":
            ultima = registro
    return ultima


def git(*args):
    return subprocess.check_output(["git", *args], text=True).strip()


def validar_final(itens, ultimos, auditoria):
    if not itens:
        raise ValueError("inventário vazio")
    if not auditoria or auditoria["itens_novos"]:
        raise ValueError("falta auditoria da régua inteira sem itens novos")
    master = git("rev-parse", "--verify", "origin/master^{commit}")
    if git("rev-parse", "--is-shallow-repository") == "true":
        raise ValueError("o histórico completo da master é necessário")
    mudanca = git("log", "-1", "--first-parent", "--format=%H %ct", master, "--", "crates/")
    if not mudanca:
        raise ValueError("sem histórico de crates/ na master")
    commit, instante = mudanca.split()
    auditado = auditoria["commit_master"]
    for antes, depois in [(commit, auditado), (auditado, master)]:
        if subprocess.run(["git", "merge-base", "--is-ancestor", antes, depois]).returncode:
            raise ValueError("auditoria não cobre a última mudança em crates/ na master")
    if data(auditoria).timestamp() <= int(instante):
        raise ValueError("auditoria anterior à última mudança em crates/")
    pendencias = []
    por_commit = {}
    for chave, item in itens.items():
        if "dispensa" in item:
            continue
        parecer = ultimos.get(chave)
        if not parecer or parecer["veredito"] != "aprovado":
            pendencias.append(chave)
            continue
        sha = parecer["commit"]
        if sha not in por_commit:
            por_commit[sha] = subprocess.run(
                ["git", "diff", "--quiet", sha, master, "--", "crates/"]
            ).returncode
        if por_commit[sha]:
            pendencias.append(chave)
    if pendencias:
        raise ValueError("sem aprovação válida: " + ", ".join(pendencias))


def verificar(final):
    itens = inventario()
    conferir_medidas(itens)
    ultimos = vereditos(itens)
    auditoria = auditoria_geral()
    areas = defaultdict(Counter)
    for chave, item in itens.items():
        estado = ultimos.get(chave, {}).get("veredito", "pendente")
        areas[chave.split(".")[0]]["dispensado" if "dispensa" in item else estado] += 1
    for area, totais in areas.items():
        print(area + ": " + ", ".join(f"{k}={v}" for k, v in sorted(totais.items())))
    print(f"{len(itens)} itens")
    if final:
        validar_final(itens, ultimos, auditoria)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--final", action="store_true")
    try:
        verificar(parser.parse_args().final)
    except (ValueError, OSError, subprocess.CalledProcessError, ValidationError) as erro:
        sys.exit(f"Paridade: {erro}")
