#!/usr/bin/env python3
"""Valida ROADMAP.json: ids únicos e depende_de apontando para ids existentes.
Se a variável PR_NUMBER estiver definida (CI em pull_request), itens ligados a esse PR
não podem estar em_andamento: o item vira feito dentro do próprio PR.
O formato é validado pelo schema em docs/roadmap.schema.json (check-jsonschema no CI)."""
import json, os, sys
from collections import Counter

dados = json.load(open(sys.argv[1] if len(sys.argv) > 1 else "ROADMAP.json"))
itens = [i for f in dados["fases"] for i in f["itens"]]
ids = Counter(i["id"] for i in itens)
erros = [f"id duplicado: {k}" for k, n in ids.items() if n > 1]
erros += [f"{i['id']} depende de id inexistente: {d}" for i in itens for d in i.get("depende_de", []) if d not in ids]
if pr := os.environ.get("PR_NUMBER"):
    erros += [f"{i['id']} ainda em_andamento, mas ligado ao PR #{pr}: marque feito antes do merge"
              for i in itens if i["status"] == "em_andamento" and f"PR #{pr}" in i.get("refs", [])]
for e in erros:
    print(e, file=sys.stderr)
contagem = Counter(i["status"] for i in itens)
print(" · ".join(f"{s}: {n}" for s, n in sorted(contagem.items())))
sys.exit(1 if erros else 0)
