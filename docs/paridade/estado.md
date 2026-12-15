# Estado da missão de paridade

Fonte única do "onde estamos". Atualize ao concluir cada passo de uma etapa e antes de encerrar a sessão. A missão original está em [missao.md](missao.md); as decisões abaixo prevalecem sobre ela.

## Agora

- **Etapa 1 concluída** (PR #49): primeira tela no tema escuro, `casca.1–12`, ROADMAP `P.3`. O juiz da Etapa 1 roda junto com o da Etapa 2.
- **Etapa 2 em andamento** (ROADMAP `P.4`, branch `feat/paridade-configurar`, empilhada sobre o PR #50): inventário do fluxo "Configurar" commitado, `casca.13–24`. Login real, instalação e rede ficaram `somente_fonte` (`casca.24` lista o que não foi visto).
- **Login real do Claude feito com o usuário** (2026-12-14), em raiz isolada já apagada. As evidências estão em `target/paridade/explorar/casca/evidencias/login-tentativa1`, `login-tentativa2` e `login-0*`. "Agente pronto" observado: título "You're set. 1 agent ready.", "Ready · Claude Pro Subscription", faixa Projetos com "Bring in your projects", "Find my projects", caixa marcada de estatísticas de uso e "Start". Também apareceram "Sign-in expired. Start again." e "Claude Code could not finish sign-in." Falta passar esses estados para itens novos do inventário (`casca.25+`) e atualizar `casca.24`.
- **Próximo passo:** implementação (passo 2 do ciclo), começando por `casca.13` (entrada do fluxo, cartão em "Step 2 of 2") com teste egui_kittest primeiro. Antes de comparar `casca.14`, `casca.19` e `casca.21` com cliques, aumente a espera de encerramento de `processo()` em `scripts/paridade.py` (hoje 10 s; o servidor demora mais com um fluxo de configuração ativo).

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

## Armadilhas da bancada

- O wrapper `t3` e o Chrome headless rodam fora do sandbox (`/tmp` e FUSE). Servidor e navegador vão no mesmo comando.
- `git push`, `gh` e os testes com socket Unix (`socket_real`) também rodam fora do sandbox.
- Recrie a raiz da régua a cada execução; o `DevToolsActivePort` velho derruba o CDP.
- A régua mostra a interface em inglês. Os nomes pt-BR seguem o `GLOSSARY.md`, e o texto precisa caber no mesmo espaço do original (ex.: título da primeira tela encurtado).
- A primeira tela aparece quando não existe `dispositivo.json`. Testes antigos que passam uma pasta de preferências chamam `ja_usou_o_app`.
- No inventário, os controles alinhados à direita levam `"ancora": "direita"`; rótulos repetidos no DOM levam `"indice"`. Quando o texto foi traduzido, os eixos listados em `texto` ficam para o juiz.
- No Chrome headless, faça stub de `window.open` antes de clicar em "Sign in": sem ele, abre-se uma aba rumo ao provedor de login.
- O login do terminal embutido (`claude auth login`) imprime um link curto (`claude.ai/oauth/authorize?z-…`) e pede o código ("Paste code here if prompted"). O retorno por `localhost` falhou quando o navegador do usuário não alcançou a porta; o caminho do código funcionou. A régua só mostra "Ready" depois de "Cancel" no cartão.
- `verificar_paridade.py` confere as medidas do inventário contra o `dom.json` das fontes (±1 px e `nome`). Regere as medidas a partir do DOM, sem copiá-las à mão.
