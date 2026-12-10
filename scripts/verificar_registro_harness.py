#!/usr/bin/env python3
"""Valida os exemplos do ADR 0011 ou um registro JSON indicado na linha de comando."""

import argparse
import json
import re
from datetime import datetime
from pathlib import Path

DOCS = Path(__file__).resolve().parents[1] / "docs"


def ler_json(caminho):
    return json.loads(caminho.read_text(encoding="utf-8"))


def verificar(registro, esquema):
    """Aplica o subconjunto usado pelo esquema: objeto plano com campos de texto."""
    if not isinstance(registro, dict):
        return ["esperado objeto JSON"]

    propriedades = esquema["properties"]
    erros = [f"campo ausente: {campo}" for campo in esquema["required"] if campo not in registro]
    if not esquema["additionalProperties"]:
        erros.extend(f"campo desconhecido: {campo}" for campo in registro.keys() - propriedades)

    for campo, regra in propriedades.items():
        if campo not in registro:
            continue
        valor = registro[campo]
        if not isinstance(valor, str):
            erros.append(f"{campo}: esperado texto")
        elif "enum" in regra and valor not in regra["enum"]:
            erros.append(f"{campo}: valor fora das opções {regra['enum']}")
        elif "pattern" in regra and not re.search(regra["pattern"], valor):
            erros.append(f"{campo}: texto fora do padrão")
        elif regra.get("format") == "date-time":
            try:
                datetime.strptime(valor, "%Y-%m-%dT%H:%M:%SZ")
            except ValueError:
                erros.append(f"{campo}: data ou horário inexistente")
    return erros


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("registro", nargs="?", type=Path)
    args = parser.parse_args()
    esquema = ler_json(DOCS / "registro-edicoes-harness.schema.json")
    if args.registro:
        erros = verificar(ler_json(args.registro), esquema)
        print("\n".join(erros) if erros else "Registro válido.")
        return int(bool(erros))

    exemplos = DOCS / "exemplos"
    for nome, espera_erros in [("valido", False), ("invalido", True)]:
        caminho = exemplos / f"registro-harness-{nome}.json"
        erros = verificar(ler_json(caminho), esquema)
        print(f"{caminho.name}: {', '.join(erros) if erros else 'válido'}")
        if bool(erros) != espera_erros:
            return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
