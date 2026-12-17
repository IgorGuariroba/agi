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

## Portões de eficiência (decisão do usuário, 2026-12-15)

Cada rodada de juiz ou de subagente custa caro. Nenhuma etapa passa adiante sem o portão dela:

1. **Inventário executável.** O explorador só entrega um item se `scripts/paridade.py comparar <id>` percorre o roteiro inteiro dos dois lados (cliques com par `regua`/`agi`, `indice` em rótulos repetidos). Item que depende de rede ou instalação real ganha fixture falsa no exemplo `paridade` ou `somente_fonte`.
2. **Implementação fecha no `comparar`.** O implementador itera sozinho até o `comparar` de todos os ids da fatia sair sem divergências fora de tradução; a resposta traz a saída final por id. O orquestrador não abre imagens: lê só essa saída. Desde 2026-12-15 o `comparar` também reprova: **vão** entre controles medidos vizinhos e entre botões vizinhos da mesma fileira, medidos ou não (±2 px; vizinho é até 24 px na régua; `reflui` em y e altura de texto traduzido liberam o vão vertical); **foco** — o elemento focado (pelo mapa régua→AGI de controles e cliques de todo o inventário, ou pares extras em `foco` da medida) e o **anel** (`:focus-visible` pintado na régua; no AGI, o anel registrado por `primeira::anel_de_foco`, gravado em `foco.json` pelo exemplo `paridade`); sem anel em nenhum lado, foco diferente é só aviso; **texto em inglês** — texto do AGI idêntico a um da régua com palavra fora da seção "Termos mantidos em inglês" do `GLOSSARY.md` e de `manter_ingles` da medida; **texto desenhado** — em rótulos e títulos medidos, a tinta começa na mesma margem superior e do lado da âncora da caixa (±3 px), o que pega rótulo centralizado em cima de outro controle. **Todo botão que grava ou executa algo tem teste que o aperta** e confere o efeito (arquivo gravado, comando enviado); o `comparar` só vê a tela.
3. **Tradução resolvida na origem.** Texto pt-BR que não cabe no espaço do original é encurtado na hora (e registrado no `GLOSSARY.md`), nunca levado ao juiz.
4. **Juiz só com portão verde.** O juiz recebe a fatia apenas com os portões 1–2 verdes, os caminhos das evidências do `comparar` e os testes por id; ele confere, não refaz a bancada do zero.
5. **Fatias inteiras.** Inventário de um fluxo cobre até o último passo (incluindo o que grava) antes de implementar, para não reabrir a mesma tela.
6. **Compilação compartilhada.** Juiz e subagentes em worktree usam `CARGO_TARGET_DIR=/home/igor/.t3/projects/agi/target` (build incremental, sem compilar do zero). Como o cargo trava o diretório, juiz e implementador não rodam ao mesmo tempo.
7. **Comparar em lote.** `scripts/paridade.py comparar casca.37-39 casca.46-53 -j 4` compila o exemplo uma vez, mede os itens em paralelo e imprime um resumo por item (ok, divergências, falha, segundos). O orquestrador lê só o resumo.
8. **Testes focados.** O implementador itera com `cargo test -p agi-ui --test <arquivo da fatia>`; a suíte inteira e o `verificar_rapido.sh` só no fim.
9. **Temporários em disco.** `verificar_rapido.sh` e `verificar_ci.sh` usam `TMPDIR=~/.cache/agi-testes` (ou `AGI_TMPDIR`); subagentes, fora do sandbox, rodam `cargo test` com o mesmo `TMPDIR` (dentro do sandbox essa pasta é somente leitura: lá use o `TMPDIR` padrão). O `/tmp` é tmpfs com cota e travou a sessão em 2026-12-15.
10. **Olho no lado a lado.** O `comparar` mede posição e tamanho dos controles, vãos entre vizinhos, foco e anel, textos em inglês e a margem do texto desenhado (portão 2) e, desde 2026-12-15, a diferença de pixels fora dos textos (tolerância de 2 px e de cor): cada medição grava `pixels.json` e `pixels.png` (regiões marcadas; vermelho a partir de 150 px) e o resumo do lote avisa quantas regiões relevantes há. Toda região vermelha precisa ser corrigida ou justificada na entrega; recortes que o usuário dispensou entram em `ignorar_pixels` da medida. Antes de entregar, o implementador abre cada `lado-a-lado.png` da fatia e corrige cor, ícones, estados selecionados, barras de rolagem e textos; a entrega lista o que ficou diferente e por quê. O juiz recebe as decisões do usuário que dispensam divergências (ex.: aviso de telemetria omitido, `casca.11`).
11. **Escada de modelos (decisão do usuário, 2026-12-15).** Uma tentativa é uma rodada de implementação de um item que termina sem passar no portão ou no juiz. O item tem 2 tentativas no modelo pequeno (Haiku); depois, 2 no médio (Sonnet); depois, 2 no grande (Opus) (o usuário reduziu de 3 para 2 em 2026-12-15). Se as 6 falharem, o orquestrador para e escala ao usuário com o item, as divergências que restam e o que já foi tentado. O contador de cada item fica em `metricas.md`.
12. **Tempo medido.** Cada rodada (implementação, juiz) entra em `docs/paridade/metricas.md` com início, fim, ids e resultado. Meta: juiz uma vez por item, rodada de juiz abaixo de 10 min.

## Regras

- Tudo pela interface da régua; o código-fonte congelado do T3 Code fica fechado.
- No máximo um subagente ativo por vez.
- A régua roda isolada; a instância do T3 Code do usuário fica intocada.
