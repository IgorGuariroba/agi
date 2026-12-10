# agi — instruções para agentes

- Vocabulário: siga `GLOSSARY.md`. Decisões: `docs/adr/`.
- Progresso: `ROADMAP.json` é a fonte do que foi feito, está em andamento e falta fazer. Ao começar um item, mude para `em_andamento`; ao mergear, `feito` com a ref do PR; atualize `atualizado_em`. Itens novos entram na fase certa com id sequencial.
- Valide com `python3 scripts/verificar_roadmap.py`.
- Nunca commite na `master`: branch → PR → acompanhar checks até o merge (ver `CONTRIBUTING.md`).
