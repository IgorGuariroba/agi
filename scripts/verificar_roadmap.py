#!/usr/bin/env python3
"""Valida ROADMAP.json: ids únicos e depende_de apontando para ids existentes.
O formato é validado pelo schema em docs/roadmap.schema.json (check-jsonschema no CI)."""
import json, sys
from collections import Counter

dados = json.load(open(sys.argv[1] if len(sys.argv) > 1 else "ROADMAP.json"))
itens = [i for f in dados["fases"] for i in f["itens"]]
ids = Counter(i["id"] for i in itens)
erros = [f"id duplicado: {k}" for k, n in ids.items() if n > 1]
erros += [f"{i['id']} depende de id inexistente: {d}" for i in itens for d in i.get("depende_de", []) if d not in ids]
for e in erros:
    print(e, file=sys.stderr)
contagem = Counter(i["status"] for i in itens)
print(" · ".join(f"{s}: {n}" for s, n in sorted(contagem.items())))
sys.exit(1 if erros else 0)
