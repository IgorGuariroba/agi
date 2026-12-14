# agi — instruções para agentes

- Vocabulário: siga `GLOSSARY.md`. Decisões: `docs/adr/`.
- UI (`crates/agi-ui/`): leia `docs/guias/egui-armadilhas.md` antes de alterar painéis, interações sobrepostas ou animações.
- Validação visual no Hyprland/Wayland: siga `docs/guias/validacao-visual-wayland.md` e use `scripts/ui_wayland.py`.
- Progresso: `ROADMAP.json` é a fonte do que foi feito, está em andamento e falta fazer. Ao começar um item, mude para `em_andamento`; ao mergear, `feito` com a ref do PR; atualize `atualizado_em`. Itens novos entram na fase certa com id sequencial.
- Valide com `python3 scripts/verificar_roadmap.py` e, antes de abrir PR, `scripts/verificar_ci.sh`.
- Nunca commite na `master`: branch → PR → acompanhar checks até o merge (ver `CONTRIBUTING.md`).
- Paridade com o T3 Code: para continuar, siga `docs/paridade/retomar.md` (atalho: skill `/paridade`).
