# Estado da missão de paridade

Fonte única do "onde estamos". Atualize ao concluir cada passo de uma etapa e antes de encerrar a sessão. A missão original está em [missao.md](missao.md); as decisões abaixo prevalecem sobre ela.

## Agora

- **Etapa 1 concluída** (PR #49): primeira tela no tema escuro, `casca.1–12`, ROADMAP `P.3`. O juiz da Etapa 1 roda junto com o da Etapa 2.
- **Etapa 2 em andamento** (ROADMAP `P.4`, branch `feat/paridade-configurar`, empilhada sobre o PR #50): inventário do fluxo "Configurar" commitado, `casca.13–24`. Login real, instalação e rede ficaram `somente_fonte` (`casca.24` lista o que não foi visto).
- **Login real do Claude feito com o usuário** (2026-12-14), em raiz isolada já apagada. Os estados viraram `casca.25–29` (link vencido, falha no retorno, código pelo terminal, Agente pronto, faixa Projetos com Agente pronto), todos `somente_fonte`; o gerador é `target/paridade/explorar/casca/build3.py`.
- **`casca.13` implementado** em `crates/agi-ui/src/tela/primeira.rs`: "Configurar Claude" abre o cartão em "Passo 2 de 2" (barra de progresso, "Instalado · versão", "Entrar em claude.com", "Abrir claude.com", "Outras formas de entrar") e "Cancelar" volta. `comparar casca.13` sem divergências. Os botões do passo 2 ainda não agem (casca.14–17).
- **Juiz de `casca.1–13` (2026-12-14): 12 reprovados** (`vereditos.jsonl`). Divergências recorrentes: botões sem hover (o `fill` do egui anula o hover), sem cursor pointer, anel de foco em primária a 50% em vez de 2 px sólido, bordas #1c1c1c em vez de #313131/#242424, sem sombra no primário, textos com caixa de 16 px em vez de 20 px, título sem tracking, "Agentes" sem papel de heading, sem região "Welcome". Funcionais: "Configurar todos", "Ativar", "Explorar" e os botões do passo 2 sem efeito. O juiz também cobrou o tema claro, que o usuário adiou para a Etapa 3.
- **Correções do juiz aplicadas** (visual comum, "Configurar todos" em fila, tema claro fora das medidas): `comparar` de `casca.1–10` e `casca.13` sem divergências, exceto a amostra de `casca.9`, que cai sobre glifos do texto traduzido (o juiz já aceitou).
- **Login real ligado** (`tela/login_agente.rs`): "Abrir claude.com" roda `claude auth login` (Codex: `codex login`) em segundo plano, abre o link com `xdg-open` e mostra "Termine de entrar…", "Abrir de novo" e "Copiar link"; se o navegador não abre, mostra o erro de `casca.17`; quando o processo termina bem, o Agente fica "Pronto". "Recomeçar" e o estado de falha seguem `casca.26`. Cancelar com "Configurar todos" passa ao próximo da fila (`casca.18`). Testes com executáveis falsos em `tests/primeira_login.rs`.
- **Outras formas de entrar e terminal ligados** (`casca.15`, `casca.16`): o link abre "Anthropic Console" (`--console`, domínio platform.claude.com), "Login único" (`--sso`, roda na hora) e "Usar um terminal" (Codex: só o terminal; Antigravity: sem link). O terminal é um shell real em pty abaixo da lista com o comando já digitado; só roda com Enter; o passo mostra "Login interrompido.". Ao "Fechar" e ao "Cancelar", a tela pergunta ao Agente (`claude auth status`, `codex login status`) e marca "Pronto" se a conta estiver conectada; no início, também. `comparar` casca.4 e casca.13 sem divergências.
- **Comparação do login com Agentes falsos**: o exemplo `paridade` usa `claude`, `codex`, `agy` e `xdg-open` falsos na `HOME` isolada (versão repassada ao executável real em `/usr/bin`, nenhum Agente conectado, login sem rede, navegador que não abre). A bancada troca `window.open` por `() => null` na régua, aquieta a página depois de cada clique e aceita `texto=<rótulo>` como seletor de botão. `casca.13–17` ganharam roteiros e passam sem divergências. Em pt-BR, o parágrafo do passo cabe numa linha e as ações sobem 20 px, como a régua faria com o mesmo texto: os controles abaixo marcam `reflui` e as amostras de cor ficam presas ao controle (`{"regua","agi","dx","dy"}`). Correções que a comparação revelou: ações 8 px abaixo do parágrafo, erro com papel `alert`, "Fechar" fantasma, comando digitado só depois do prompt e cursor de bloco no terminal.
- **Antigravity ligado** (`casca.21`): "Passo 2 de 3" com barra de 3 segmentos, "Abrir accounts.google.com" roda `agy login --no-browser` (o link vem na saída e o processo espera o código no stdin), status por `agy login --status`, sem "Outras formas de entrar" e com o passo 3 "Colar o código" apagado (45% de opacidade na régua). `comparar casca.21` sem divergências. O campo do código continua pendente: a régua só o ativa depois do login no Google (`casca.24`, decisão do usuário).
- **Login real do Antigravity feito com o usuário** (2026-12-14), em raiz isolada já apagada (`target/paridade/explorar/casca/login_agy.py`, gerador `build4.py`). Viraram `casca.30` (depois de "Open", o cartão passa a "Step 3 of 3": passo 2 concluído e o passo 3 acende com o campo "Code from accounts.google.com" e "Finish") e `casca.31` ("Ready · Google account", sozinho ao fim do login), ambos `somente_fonte`. O passo 3 ativa quando `window.open` devolve uma janela; com pop-up bloqueado continua apagado (`casca.21`).
- **`casca.30–31` implementados**: com a página do Google aberta, o cartão do Antigravity passa a "Passo 3 de 3", o passo 2 ganha o check e o passo 3 acende com o campo "Código de accounts.google.com" e "Concluir" (esmaecido com o campo vazio). Enter ou "Concluir" envia o código ao stdin do `agy login --no-browser`; quando ele termina bem, o cartão vira "Pronto · Conta Google". Teste com `agy` falso em `tests/primeira_login.rs`. Conferido à mão contra `login-agy-04` (o estado exige login real); a conferência achou e corrigiu parágrafos de duas linhas centralizados. `comparar` casca.13, 17 e 21 sem divergências.
- **Ícone de "Copiar link"** (`casca.17`): `copy` do Lucide, 14 px cinza, a 6 px da borda e 4 px do texto; `comparar casca.17` sem divergências.
- **Juiz de `casca.1–17`, 21 e 30–31 (2026-12-15, Opus; o Codex estourou o limite):** 11 aprovados, `casca.11` `bloqueio_valido` e 8 reprovados (`vereditos.jsonl`). `casca.7` já foi corrigido: ícones recolhidos a 0,60, picos iguais aos da régua no `comparar casca.1`. O verificador aceita `bloqueio_valido` com `prova`. Branch `feat/paridade-juiz-2`.
- **`casca.16–17` corrigidos**: Esc fica no terminal (vai ao shell), "Fechar" devolve o foco a "Iniciar sem Agente" (id fixo, que sobrevive ao terminal sumir), o clique dá foco aos botões sem anel (como `:focus-visible`), cursor #b4cbff e teste de "Copiar link" conferindo o `CopyText`. `comparar` casca.1, 16 e 17 sem divergências.
- **Foco de `casca.12` corrigido**: Esc devolve o foco ao último controle (o egui o solta) e, depois de "Iniciar sem Agente", o Tab vai a um alvo invisível que devolve o foco (corpo da página); o Tab seguinte recomeça em "Configurar todos". Testes em `tests/primeira_tela.rs`.
- **`casca.21` e `casca.28–31` corrigidos**: o Antigravity tem o passo 1 real (lê a versão; sem executável, roda `curl -fsSL https://antigravity.google/cli/install.sh | bash`, com "Mostrar comando"), depois "Preparando a página de login…" até o `agy login --no-browser` imprimir o link; "Abrir" só abre o link pronto. Com a página aberta, o passo 2 mostra a falha cinza e só "Copiar link" com check. Com um Agente pronto: título "Tudo pronto. 1 Agente pronto.", linha pronta 3,5 px mais alta, "Configurar" primário no próximo Agente e a faixa Projetos de `casca.29` (pasta com lupa, "Encontrar meus projetos", caixa das estatísticas marcada, só "Iniciar", habilitado). Conferido contra `login-05` com teste de captura descartável.
- **Inventário de "Ativar"/"Explorar"** (`casca.32–39`, subagente Sonnet): "Ativar" vira cartão ("Não autenticado" + "Entrar") quando o executável existe, senão link "Configurar" para Configurações > Provedores; persiste. "Explorar" abre o diálogo "Add provider" com o Registro ACP (rede: `casca.39` `somente_fonte`).
- **Pendências conhecidas**: "Encontrar meus projetos" sem efeito (o resultado exige Agente com login real; falta inventário), plano da conta ("· Claude Pro Subscription") ausente, Claude/Codex sem passo de instalação.
- **Próximo passo:** PR deste lote (branch `feat/paridade-juiz-2`); depois implementar `casca.32–36` ("Ativar") e `casca.37–39` ("Explorar"), e chamar o juiz de novo para `casca.7`, 10, 12, 16, 17, 21, 30 e 31.

## Fila de etapas

1. **Etapa 2** (próxima): fluxo de "Configurar" (instalar, entrar, colar código) para Claude, Codex e Antigravity, depois "Ativar" e "Explorar" da lista expandida. Começa pelo inventário dessa tela.
2. Etapa 3: tema claro do app inteiro, incluindo a primeira tela.
3. Depois: as próximas telas da `casca` (barra lateral, paleta, atalhos), uma por etapa.

## Decisões do usuário

| Data | Decisão |
| --- | --- |
| 2026-12-14 | Validação **só pela interface**. O código-fonte do T3 Code fica fora como de-para e como prova de cobertura. |
| 2026-12-14 | **Uma etapa pequena por vez**, com no máximo um subagente ativo. O ciclo completo (inventário → implementação → comparação → juiz → PR) fecha uma tela antes da próxima. |
| 2026-12-14 | Primeira tela: só tema escuro agora; o tema claro vira etapa própria. |
| 2026-12-14 | Aviso de telemetria (`casca.11`) omitido e dispensado: o AGI não coleta telemetria. |
| 2026-12-14 | A primeira tela mostra os mesmos Agentes do T3 Code (Claude, Codex, Antigravity e a lista expandida). |
| 2026-12-14 | "Configurar" faz o mesmo que no T3 Code: abre o fluxo de configuração do Agente (Etapa 2). |
| 2026-12-14 | O usuário revisa antes do merge: abra o PR e espere o "pode mesclar". |
| 2026-12-14 | Medidas do tema claro saem de `casca.1–11` até a Etapa 3, para o juiz não cobrá-las agora. Recupere-as de `14628ec:docs/paridade/inventario/casca.json`. |

## Armadilhas da bancada

- O wrapper `t3` e o Chrome headless rodam fora do sandbox (`/tmp` e FUSE). Servidor e navegador vão no mesmo comando.
- `git push`, `gh` e os testes com socket Unix (`socket_real`) também rodam fora do sandbox.
- Recrie a raiz da régua a cada execução; o `DevToolsActivePort` velho derruba o CDP.
- A régua mostra a interface em inglês. Os nomes pt-BR seguem o `GLOSSARY.md`, e o texto precisa caber no mesmo espaço do original (ex.: título da primeira tela encurtado).
- A primeira tela aparece quando não existe `dispositivo.json`. Testes antigos que passam uma pasta de preferências chamam `ja_usou_o_app`.
- No inventário, os controles alinhados à direita levam `"ancora": "direita"`; rótulos repetidos no DOM levam `"indice"`. Quando o texto foi traduzido, os eixos listados em `texto` ficam para o juiz.
- No Chrome headless, faça stub de `window.open` antes de clicar em "Sign in": sem ele, abre-se uma aba rumo ao provedor de login.
- O login do terminal embutido (`claude auth login`) imprime um link curto (`claude.ai/oauth/authorize?z-…`) e pede o código ("Paste code here if prompted"). O retorno por `localhost` falhou quando o navegador do usuário não alcançou a porta; o caminho do código funcionou. A régua só mostra "Ready" depois de "Cancel" no cartão.
- `paridade.py` espera o texto da régua parar de mudar depois dos cliques (`aquietar`): o passo de login carrega em etapas. O servidor roda em grupo de processos próprio e cai com `killpg`, porque o login do Agente deixa filhos. Os contêineres de texto `span` e `p` do DOM equivalem a Label no AccessKit.
- O exemplo `paridade` espera ~1 s depois dos cliques para as leituras em segundo plano (versão do Agente) chegarem.
- O exemplo `paridade` já usa Agentes falsos; a régua, não: um clique que inicia login na régua roda o `claude auth login` real na raiz isolada (sem navegador, pelo stub de `window.open`). Não clique em Enter no terminal nem em "Finish" da régua.
- Amostras de cor em texto traduzido caem em glifos diferentes: prenda a amostra a um controle e aponte para o fundo ou a borda (`dx` pequeno).
- `verificar_paridade.py` confere as medidas do inventário contra o `dom.json` das fontes (±1 px e `nome`). Regere as medidas a partir do DOM, sem copiá-las à mão.
