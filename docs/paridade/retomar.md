# Retomar a missão de paridade

Procedimento para qualquer agente, em qualquer sessão nova e com contexto limpo, continuar de onde a missão parou. O usuário não precisa explicar nada: o estado vive em [estado.md](estado.md).

## Passos

1. **Orientar.** Leia `docs/paridade/estado.md` (o "onde estamos", com as decisões do usuário) e rode `python3 scripts/verificar_paridade.py`, `git status -sb` e a lista de PRs abertos da branch. Pronto quando você souber a etapa atual e o próximo passo.
2. **Relatar.** Em até 5 linhas: etapa atual, o que já está feito e o próximo passo.
3. **Avançar** no próximo passo, seguindo o ciclo abaixo. Junte as decisões que só o usuário pode tomar numa única pergunta, com a opção recomendada primeiro.
4. **Registrar.** Ao concluir cada passo, atualize `docs/paridade/estado.md` (seção "Agora", fila, decisões novas, armadilhas novas) e o `ROADMAP.json`. Pronto quando uma sessão nova, lendo só esse arquivo, saberia continuar.

## Ciclo de uma etapa

Cada etapa é uma tela ou um fluxo pequeno. Feche o ciclo antes de abrir a próxima etapa.

1. **Inventário:** um único subagente (no Claude, `sonnet`) com `docs/paridade/explorador.md`, a área, o escopo e o primeiro id livre. Revise o resultado e commite.
2. **Implementação:** teste egui_kittest primeiro (no Claude, skill `tdd`), depois o código em `crates/agi-ui/`, seguindo `docs/guias/egui-armadilhas.md`. Os valores vêm das medidas e capturas do inventário. Para achar o módulo, `scripts/mapa_ui.sh`. A cada ciclo de edição, `scripts/verificar_rapido.sh` (fmt, clippy dos crates alterados, markdownlint e inventário).
3. **Comparação:** `python3 scripts/paridade.py comparar <id>` fora do sandbox. Abra o `lado-a-lado.png` e zere as divergências que não forem de tradução.
4. **Juiz:** um subagente novo com o texto do juiz em `docs/paridade/missao.md` (Passo 4), os ids e o commit. A resposta vai sem edição para `docs/paridade/vereditos.jsonl`.
5. **PR:** `scripts/verificar_ci.sh` verde, PR aberto e acompanhado. O merge espera o "pode mesclar" do usuário. Depois, item do ROADMAP em `feito`.

## Regras

- Tudo pela interface da régua; o código-fonte congelado do T3 Code fica fechado.
- No máximo um subagente ativo por vez.
- A régua roda isolada; a instância do T3 Code do usuário fica intocada.
