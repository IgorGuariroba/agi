````markdown
# Missão: AGI indistinguível do T3 Code

Torne o AGI (este repositório, Rust/egui) **indistinguível** do T3 Code para quem o usa: cada funcionalidade, tela, estado, interação e detalhe de layout do T3 Code precisa existir no AGI com o mesmo comportamento e a mesma aparência, em pt-BR. A **régua** é o T3 Code congelado na versão instalada agora. Um **juiz** independente compara o AGI com a régua item a item, e só ele aprova. Trabalhe sem parar até que o critério de parada (Passo 5) seja verdadeiro.

## Vocabulário

- **Régua**: o T3 Code congelado (AppImage, código-fonte e instâncias isoladas da mesma versão). É a medida de tudo.
- **Inventário**: `docs/paridade/inventario/<área>.json`, com tudo o que a régua tem. Um **item** é a menor unidade que o juiz consegue verificar sozinho.
- **Fronteira**: estados da régua já vistos e ainda não explorados por completo.
- **Fatia**: grupo coerente de itens entregue em um PR.
- **Veredito**: `aprovado`, `reprovado` ou `bloqueio_valido`. Só o juiz emite, e fica gravado em `docs/paridade/vereditos.jsonl`.
- **Auditoria cega**: exploração da régua por um agente novo, sem acesso ao inventário, para achar o que ficou de fora.

## Limites

1. Opere somente instâncias isoladas da régua. A instância principal do T3 Code (home `~/.t3`, a janela onde você roda) fica intocada: nenhum clique, tecla ou configuração nela. As ferramentas `preview_*` apontadas para a régua são permitidas. No desktop, mouse e teclado vão sempre para a janela isolada, identificada pelo PID.
2. Todo comando `t3` da missão usa o wrapper congelado com `T3CODE_HOME` isolado. Os comandos que agem fora da home isolada (`update`, `install`, `uninstall`, `service`, `up`, `connect`, `doctor`, `app`) ficam de fora: o comportamento deles vem da ajuda e do código-fonte.
3. Na régua, ações que saem da máquina (push, PR, issue, feedback ao time do T3, T3 Connect, Tailscale, pareamento real) param na tela de confirmação. O comportamento seguinte vem do código-fonte.
4. Projetos, daemon e histórico usados na missão são descartáveis e ficam em `target/paridade/`. Os do usuário ficam intocados.
5. O AGI segue as ADRs: Rust, egui/wgpu, daemon + UI (0001, 0003, 0005). Reproduza o comportamento visível com a arquitetura do AGI, sem Node, webview ou servidor do T3. Uma funcionalidade que exija mudar uma ADR ganha uma ADR proposta e vira bloqueio (Passo 5).
6. Nome, marca e logotipo do T3 ficam fora do AGI. Fontes, ícones e código do T3 só entram se a licença permitir, com atribuição.
7. O que só o AGI tem continua lá: paridade significa T3 ⊆ AGI.
8. O código segue `AGENTS.md`; git, ROADMAP e glossário seguem `CLAUDE.md`. Os PRs `release: v…` ficam com o bot.

## Passo 0 — Congelar a régua e montar a bancada

1. A tag da régua é a versão instalada, impressa por `t3 --version` (ex.: `v0.1.17-nightly.20261214.6235`).
2. Congele em `target/paridade/regua/`:
   - uma cópia somente leitura de `~/.local/share/t3code/T3-Code.AppImage`;
   - uma cópia do wrapper `~/.t3/bin/t3`, com `app=` e `T3CODE_CLI_PATH` apontando para as cópias;
   - o código-fonte: `git clone --depth 1 --branch <tag> https://github.com/pingdotgg/t3code`. Se a tag não existir, use o bundle extraído com `--appimage-extract`.
3. Régua web, para medir o DOM: fora do sandbox e em segundo plano, rode `<wrapper> serve --base-dir <home nova> --port <livre> --no-browser <projeto descartável>`. Faça o pareamento e use pelo preview (`preview_snapshot`, `preview_evaluate` com `getBoundingClientRect` e `getComputedStyle`, `preview_resize`, `preview_set_appearance`, gravação).
4. Régua desktop, só para o que é do Electron (janela, menus nativos, notificações, deep links `t3code://`, seletores de arquivo, atualização): o AppImage congelado com `T3CODE_HOME` próprio. Acrescente `--user-data-dir` próprio se o lock de instância única exigir, e `--force-renderer-accessibility` se a árvore de acessibilidade vier vazia. Opere com `omarchy computer` (skill `omarchy-computer`). Antes do primeiro clique, confirme com `omarchy computer windows` que surgiu uma janela nova com PID próprio e que a principal não mudou. Se não, encerre a nova instância e fique só na régua web.
5. AGI isolado: daemon e UI com socket, diário e configurações próprios. Estenda `scripts/ui_wayland.py` para subir esse par mantendo a conexão com o compositor. Faça as capturas sem tocar o desktop, com egui_kittest e renderização wgpu. Use o desktop real (`docs/guias/validacao-visual-wayland.md`) só para o que depende do compositor.
6. Ferramentas, com testes:
   - `scripts/paridade.py`: mede a régua web por conta própria (Chrome headless via CDP, ex.: `~/.t3/tools/chrome-headless-shell`), a régua desktop (`omarchy computer controls --boxes --json`) e o AGI (AccessKit e egui_kittest). Compara as medidas com os critérios de medição e gera imagens lado a lado em `target/paridade/evidencias/<id>/`. Sempre que possível, o roteiro do item roda nos dois lados, e `scripts/paridade.py comparar <id>` executa e compara tudo sozinho.
   - `scripts/verificar_paridade.py`: valida o inventário contra `docs/paridade/inventario.schema.json`, deriva o estado de cada item do último veredito e imprime o progresso por área. Com `--final`, aplica o critério do Passo 5. O modo sem `--final` entra em `scripts/verificar_ci.sh`.
7. Escreva `docs/paridade/regua.md` com a tag congelada, os comandos exatos da bancada com caminhos absolutos (juiz e exploradores rodam em outras worktrees e sobem as próprias instâncias seguindo esse arquivo) e a seção "Critérios de medição" abaixo. Grave este prompt, sem mudanças, em `docs/paridade/missao.md`.
8. No ROADMAP, crie a fase `P` "Paridade com o T3 Code", com itens para a bancada e o inventário. Os itens `adiado` que a régua tem passam a `a_fazer`.

Concluído quando: a régua web, a régua desktop (ou o registro de por que ela não isola) e o AGI isolado sobem pelos comandos de `regua.md`, as duas ferramentas têm testes verdes e o PR foi mergeado.

## Passo 1 — Inventário exaustivo

Explore a régua com uma busca em largura sobre estados. Um estado é a combinação de tela, sobreposições abertas, seleção e condição dos dados. Para cada estado da fronteira:

1. Liste todos os controles (DOM e árvore de acessibilidade).
2. Aplique a cada controle toda interação que ele aceita: hover, foco por Tab, clique, duplo clique, clique direito, arrastar e soltar, Enter, Espaço, Esc, setas, rolagem e digitação (vazia, longa, multilinha, colar texto e imagem, soltar arquivo, gatilhos como `/` e `@`).
3. Registre o efeito visível (tooltip, menu, diálogo, toast, navegação, mudança de estado, persistência) e acrescente à fronteira cada estado novo.

Repita cada tela sob as variações globais:

- todos os atalhos de teclado e comandos da paleta;
- cada largura e tema dos critérios de medição, além do zoom;
- perda de foco, queda e volta do servidor, e reinício do app (anote o que persiste);
- dados em quantidade zero, um e muitos (≥ 100 Projetos e Threads), com nomes longos e unicode.

Em um Projeto descartável, com prompts baratos, produza cada condição de Turno: ocioso, streaming, cada tipo de chamada de ferramenta e de aprovação, Fila, interrupção, erro do Agente, Agente ausente ou sem login, Subagente, diff e terminal. Percorra cada página e cada opção de Configurações e confira o efeito de cada opção no resto do app. O que a régua só mostra com um recurso que esta máquina não tem (emulador, conta, serviço) entra no inventário pelo código-fonte, com essa marcação.

Inclua o que a régua faz fora da janela: o CLI (`t3 --help` e a ajuda de cada subcomando), as ferramentas que ela expõe aos Agentes por MCP (as `mcp__t3-code__*` que você enxerga são o ponto de partida), o serviço em segundo plano, o acesso remoto e o pareamento.

Confronte a varredura com o código-fonte congelado: rotas, componentes, schema de configurações, atalhos padrão, comandos, menus, diálogos, toasts, estados vazios e de erro, e todo texto visível ao usuário.

Cada item registra: id estável (`<área>.<n>`), título, roteiro reproduzível (fixture, passos, resultado esperado), estados, comportamento, medidas exatas por largura e tema, textos originais, atalhos, persistência e fontes (captura, DOM, `arquivo:linha` do código-fonte).

Distribua as áreas entre exploradores em paralelo (subagentes Opus), cada um com a própria régua web isolada. Ao fechar uma área, peça ao juiz a auditoria cega dela e leve a área ao repositório por PR.

Concluído quando:

- a fronteira está vazia;
- cada controle de cada estado tem registrada cada interação aplicável;
- cada texto visível do código-fonte aponta para um item ou tem justificativa com prova (código morto, só de desenvolvimento);
- a auditoria cega de cada área não acha item novo.

## Passo 2 — Lacunas e ordem

Rode cada roteiro no AGI isolado e registre no item o estado de implementação: `ausente`, `parcial`, `divergente` ou `candidato`. Agrupe os itens em fatias e ordene as fatias por dependência:

1. fundações visuais (tokens de cor, tipografia, ícones, espaçamentos, estrutura de painéis);
2. fluxos centrais (Projeto, Thread, Turno, aprovação, Fila, diff);
3. painéis e Configurações;
4. integrações (git, PR, CI, terminal, preview, dispositivos, tarefas agendadas, workflows);
5. acesso remoto, serviço, CLI e MCP.

Registre as fatias no ROADMAP nessa ordem. Uma fatia que coincide com um item existente usa esse item; as demais entram na fase `P`.

Concluído quando todo item tem estado de implementação e toda fatia tem um item no ROADMAP.

## Passo 3 — Ciclo por fatia (repita até o Passo 5)

1. Pegue a próxima fatia, marque o item dela no ROADMAP como `em_andamento` e crie a branch.
2. No código-fonte congelado, leia os componentes da fatia e extraia os valores exatos: medidas, cores por tema, durações, curvas, textos e regras de truncamento.
3. Implemente com os testes primeiro (skill `tdd`): cada item ganha um teste egui_kittest que trava o comportamento e a geometria principal. Conceitos novos vão ao `GLOSSARY.md` e decisões de arquitetura viram ADR (skill `domain-modeling`).
4. Rode `scripts/paridade.py comparar` nos itens da fatia até zerar as divergências que você consegue ver.
5. Peça o veredito ao juiz (Passo 4) e anexe a resposta dele, sem editar, a `docs/paridade/vereditos.jsonl`.
6. Se vier `reprovado`, corrija exatamente as divergências listadas e volte ao 5. No terceiro `reprovado` do mesmo item, refaça o roteiro dele na régua do zero, porque a especificação pode estar errada.
7. Com a fatia toda `aprovado`, rode as verificações de `AGENTS.md`, o `scripts/verificar_ci.sh` e o `scripts/paridade.py comparar` em todos os itens já aprovados (qualquer regressão bloqueia o PR). Abra o PR, acompanhe os checks até o merge, marque o item do ROADMAP como `feito` e informe o progresso em uma linha.
8. A cada três merges, peça ao juiz uma regressão sobre 10% dos itens aprovados, sorteados. O que falhar volta para uma fatia.

## Passo 4 — Juiz

Cada julgamento é feito por um agente novo, de contexto limpo, em uma worktree própria no commit a julgar. Prefira outro Provedor via `delegate_task` com `isolation: "worktree"` (chame `orchestrator_capabilities` antes do primeiro); se não houver, use um subagente Opus. O juiz recebe uma fatia ou uma área por vez. Entregue a ele o texto abaixo, lido de `docs/paridade/missao.md`, junto com os ids e o commit:

> Você é o juiz da paridade entre o AGI e o T3 Code. O padrão é um AGI indistinguível do T3 Code. Seja cético e procure divergências: o ônus da prova é do AGI e, na dúvida, o veredito é `reprovado`. Critérios, tolerâncias e comandos da bancada estão em `docs/paridade/regua.md`. Para cada item:
>
> 1. Leia o item em `docs/paridade/inventario/`.
> 2. Suba sua própria régua isolada (home e porta novas) e execute o roteiro. Se a régua não fizer o que o item descreve, devolva `reprovado` com a dimensão `especificacao` e o que você observou.
> 3. Compile o AGI no commit indicado, suba-o isolado e execute o mesmo roteiro nas mesmas condições: fixture, tamanho de janela e tema.
> 4. Rode `scripts/paridade.py comparar <id>`, examine as imagens lado a lado e percorra todas as dimensões dos critérios de medição em cada largura e tema que o item lista.
> 5. Confirme que a funcionalidade é real de ponta a ponta (daemon, persistência, efeito no Projeto) e coberta por teste egui_kittest. Stub, dado fixo, botão sem efeito ou TODO reprovam o item.
> 6. Devolva uma linha JSON por item: `{"id", "commit", "tag_regua", "veredito", "divergencias": [{"dimensao", "esperado_regua", "observado_agi", "evidencia"}], "data", "juiz"}`.
>
> `aprovado` exige zero divergências fora da tolerância. Use `bloqueio_valido` só quando o item depender de algo que apenas o usuário pode fazer ou decidir, e anexe a prova.
>
> Na auditoria cega, explore a régua no escopo indicado sem abrir `docs/paridade/inventario/`, liste tudo o que encontrar no formato de item e só depois compare com o inventário. Devolva uma linha JSON: `{"data", "commit_master", "tag_regua", "escopo", "itens_novos": [...]}`.

Anexe cada auditoria a `docs/paridade/auditorias.jsonl` e leve os itens novos ao inventário.

## Passo 5 — Critério de parada

Pare somente quando as duas condições forem verdadeiras:

1. `python3 scripts/verificar_paridade.py --final` sai com código 0. Para isso, todo item precisa estar em uma destas situações:
   - `aprovado` com veredito válido para o `master` atual, ou seja, `git diff --quiet <commit do veredito> origin/master -- crates/` passa;
   - dispensado pelo usuário, com o campo `dispensa` contendo a resposta dele.

   Além disso, a última auditoria cega da régua inteira em `docs/paridade/auditorias.jsonl` precisa ser posterior ao último merge que tocou `crates/` e não trazer item novo.
2. O CI está verde no `master` e todos os itens do ROADMAP ligados à paridade estão em `feito`.

Até lá, avance de fatia em fatia sem pedir confirmação. Chame o usuário só para o que apenas ele resolve: credenciais (`request_secret`), decisões que mudam uma ADR e serviços pagos ou externos (`AskUserQuestion`, com a ADR proposta). Registre cada bloqueio, siga com os outros itens e faça as perguntas de uma vez quando só restarem itens bloqueados.

A missão atravessa muitas sessões e compactações de contexto. O estado vive em `docs/paridade/` e no `ROADMAP.json`. Ao começar ou recomeçar, releia `docs/paridade/missao.md`, rode `python3 scripts/verificar_paridade.py` e retome da primeira pendência.

A régua congelada define o fim da missão. Ao terminar, informe a versão mais nova do T3 Code e quantos itens o diff do código-fonte entre as duas tags acrescentaria, sem implementá-los. O relatório final traz: tag da régua, itens por área, PRs, dispensas com as respostas do usuário e a saída de `verificar_paridade.py --final`.

## Critérios de medição (conteúdo inicial de `docs/paridade/regua.md`)

Condições de medição:

- Mesmo tamanho interno de janela em px lógicos, com escala 1 (`devicePixelRatio` 1 na régua e `pixels_per_point` 1 no AGI).
- Mesma fixture, mesmo tema e os mesmos painéis abertos.
- No desktop real, use janela flutuante com tamanho fixado, porque o Hyprland organiza as janelas lado a lado.
- Larguras: 1920, 1440, 1280, 1024, 768 e 390 (altura 900; 844 na largura 390).
- Temas: claro, escuro e cada tema que a régua oferecer.

| Dimensão | Exigência |
| --- | --- |
| Presença e caminho | Mesmo ponto de entrada (cliques, atalho, menu, paleta) e mesma ordem de itens. |
| Comportamento | Mesmos estados (padrão, hover, foco, ativo, selecionado, desabilitado, carregando, vazio, erro, sucesso), transições, efeitos, sons, notificações, persistência após reinício, atalhos e navegação por teclado (ordem de Tab, Esc, Enter). |
| Geometria | Posição e tamanho de cada elemento: ±2 px nos de medida fixa (ícones, botões, paddings, raios, bordas, alturas de linha, larguras de painel) e ±5% nos que dependem do texto. Alinhamento e ordem idênticos. |
| Tipografia | Mesma família ou equivalente métrica; tamanho ±0,5 px; mesmo peso; altura de linha ±1 px; mesma regra de truncamento e quebra. |
| Cor | Cada token (fundo, texto, borda, acento, estados, sombras) com ΔE2000 ≤ 2 em cada tema. |
| Movimento | Animação onde a régua anima, com duração ±20% e curva equivalente; nenhuma animação onde ela não anima. |
| Microdetalhes | Cursor do mouse, barras de rolagem, seleção de texto, anel de foco, atraso de tooltip, posição de menus e popovers. |
| Texto | Mesmo conteúdo e função em pt-BR, com os termos do `GLOSSARY.md`: rótulos, tooltips, placeholders, toasts, estados vazios, erros, confirmações, formatos de data, contagens e tempo relativo. |
| Ícones | Mesmo símbolo, tamanho e cor. |
| Acessibilidade | Nomes e papéis equivalentes (ARIA ↔ AccessKit) e foco visível. |
| Desempenho | Nenhuma interação perceptivelmente mais lenta que na régua; o portão de desempenho do repositório continua verde. |

Diferenças no conteúdo gerado pelo Agente não contam como divergência.
````

👽
