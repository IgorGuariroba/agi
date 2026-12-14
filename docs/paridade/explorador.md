# Brief do explorador

Entregue este arquivo a UM subagente por etapa, com a área, o escopo da etapa e o primeiro id livre. O explorador inventaria só esse escopo, pela interface do T3 Code congelado (a régua). Trabalhe em pt-BR.

## Leia antes

- [regua.md](regua.md): seções "Régua web", "Inventário e comparação" e "Critérios de medição".
- [areas.json](areas.json), [inventario.schema.json](inventario.schema.json) e `GLOSSARY.md`.

## Regras

1. **Só pela interface.** Tudo vem do que a régua mostra e faz: DOM, árvore de acessibilidade, estilos computados, capturas e saída do CLI. O código-fonte congelado em `target/paridade/regua/fonte/` fica fechado.
2. Use apenas instâncias isoladas: o wrapper congelado `target/paridade/regua/t3`, com `T3CODE_HOME` novo. A home `~/.t3` e a janela do T3 Code em uso pertencem ao usuário.
3. Ações que saem da máquina (push, PR, login, pareamento remoto) param na tela de confirmação.
4. Escreva só em `docs/paridade/inventario/<área>.json` e em `target/paridade/explorar/<área>/`. Commits, branches e outros arquivos ficam com quem delegou.
5. Opere por Chrome headless via CDP. O desktop (mouse e teclado) é do usuário; só a área `desktop` usa a régua desktop isolada (seção "Régua desktop").
6. Os comandos que sobem o wrapper `t3` ou o Chrome rodam com `dangerouslyDisableSandbox: true`, porque o wrapper usa `/tmp` e FUSE. Servidor e Chrome rodam no mesmo comando Bash.
7. Encerre todo processo que subir.

## Bancada

- Ambiente: `source target/paridade/python/bin/activate`, com cwd na raiz do repositório.
- `scripts/paridade.py` oferece `servidor(raiz)` (sobe `t3 serve` isolado e devolve a URL de pareamento), `navegador(raiz)` (devolve uma `Pagina` com `cdp()`, `avaliar()`, `clicar()` e `estabilizar()`) e a constante `DOM`. A `raiz` precisa de `home/` e `projeto/`. Recrie a raiz a cada execução (`shutil.rmtree`): um perfil do Chrome reaproveitado deixa um `DevToolsActivePort` velho.
- Cada passo é um script Python que sobe servidor e navegador, age e grava DOM, ARIA e PNG em `target/paridade/explorar/<área>/evidencias/<estado>/`.
- Teclado e mouse: `Input.dispatchKeyEvent`, `Input.dispatchMouseEvent` (`mouseMoved` para hover) e `Input.insertText`. Tamanho: `Emulation.setDeviceMetricsOverride` com `deviceScaleFactor` 1. Tema: `Emulation.setEmulatedMedia` (`prefers-color-scheme`).
- Para cores de SVG, embuta os estilos computados (`getComputedStyle`) e converta `oklab`/`oklch` para hex com `coloraide`.
- Para dados, crie Projetos git descartáveis em `target/paridade/explorar/<área>/`.
- O que exigir Agente com login, conta ou serviço externo: registre até onde a tela vai e marque `somente_fonte` com o motivo. Credenciais do usuário ficam de fora.

## O que fazer

Busca em largura sobre os estados do escopo. Um estado é tela + sobreposições abertas + seleção + dados. Em cada estado:

1. Liste todos os controles (DOM e árvore de acessibilidade).
2. Aplique a cada controle cada interação que ele aceita: hover, foco por Tab, clique, duplo clique, clique direito, Enter, Espaço, Esc, setas, rolagem e digitação.
3. Registre o efeito visível e ponha cada estado novo do escopo na fronteira.

## Formato

Lista válida pelo schema, com ids `<área>.<n>` sequenciais a partir do primeiro id livre. Cada item é a menor unidade que um juiz verifica sozinho. Preencha `roteiro` (`fixture`, `passos`, `esperado`; `controles` com pares `{"regua", "agi"}` e o nome pt-BR do glossário; `cliques` com seletores CSS da régua), `estados`, `comportamento`, `textos` exatos, `medidas` por largura e tema (x, y, largura, altura, fonte, tamanho, peso, altura de linha, cores em hex, raio, padding, bordas, sombras; `amostras` de cor), `atalhos`, `persistencia` e `fontes` (caminhos das evidências). O campo `implementacao` fica para quem implementa.

Pronto quando: `python3 scripts/verificar_paridade.py` passa, a fronteira do escopo está vazia e `python3 scripts/paridade.py comparar <primeiro id>` roda nos dois lados.

## Resposta

Até 12 linhas: número de itens, ids com título curto, resultado do `comparar` e cada bloqueio (`somente_fonte`) com o motivo.
