# Estado da missão de paridade

Fonte única do "onde estamos". Atualize ao concluir cada passo de uma etapa e antes de encerrar a sessão. A missão original está em [missao.md](missao.md); as decisões abaixo prevalecem sobre ela.

## Agora

- **Etapa 1: primeira tela** (configuração inicial de Agentes, tema escuro). ROADMAP `P.3`. Inventário `casca.1–12`.
- Feito: inventário, implementação (`crates/agi-ui/src/tela/primeira.rs`), testes (`crates/agi-ui/tests/primeira_tela.rs`), `comparar casca.1` e CI local verde. Branch `feat/inventario-paridade`.
- **Próximo passo:** PR #49 aberto; acompanhar os checks e mesclar quando o usuário disser "pode mesclar". Depois, marcar `P.3` como `feito` e começar a Etapa 2. O juiz da Etapa 1 roda junto com o da Etapa 2, quando os botões "Configurar", "Ativar" e "Explorar" tiverem efeito.

## Fila de etapas

1. Etapa 2: fluxo de "Configurar" (instalar, entrar, colar código) para Claude, Codex e Antigravity, depois "Ativar" e "Explorar" da lista expandida. Começa pelo inventário dessa tela.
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
