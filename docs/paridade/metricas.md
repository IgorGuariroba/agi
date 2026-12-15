# Métricas da paridade

Tempo por rodada, para medir se os portões de `retomar.md` aceleram o ciclo. Horários em BRT, de commits e vereditos.

| Data | Rodada | Ids | Início | Fim | Min | Resultado |
| --- | --- | --- | --- | --- | --- | --- |
| 2026-12-15 | Haiku: diálogo e passo 1 | casca.37–39 | 13:55 | 14:07 | ~12 | entregue |
| 2026-12-15 | Haiku: visual | casca.37–39 | 14:08 | 14:13 | ~5 | entregue |
| 2026-12-15 | Juiz Sonnet | casca.37–39 | 14:14 | 14:16 | ~2 | 3 reprovados |
| 2026-12-15 | Sonnet: inventário | casca.46–53 | 14:17 | 14:34 | ~17 | 8 itens |
| 2026-12-15 | Haiku: passos 2–3 | casca.46–53 | 14:35 | 14:54 | ~19 | entregue |
| 2026-12-15 | Haiku: lacunas | casca.46–53 | 14:55 | 15:01 | ~6 | entregue |
| 2026-12-15 | Juiz Sonnet | casca.37–53 | 15:01 | 15:18 | ~17 | 11 reprovados (8 por roteiro não executável) |
| 2026-12-15 | Haiku: roteiros e visual (com portões) | casca.37–53 | 15:19 | 16:20 | ~61 | 7 de 11 com `comparar` zerado; 38, 39, 52, 53 abertos |
| 2026-12-15 | `comparar` em lote (-j 6) | casca.46–51 | — | — | ~2,5 | 5 ok de primeira, 1 falha transitória; antes ~2–3 min por item em série |
| 2026-12-15 | Haiku: portão de 38, 39, 52, 53 | casca.37–53 | 16:21 | 17:20 | ~59 | 11 com `comparar` zerado |
| 2026-12-15 | `comparar` em lote (-j 4) | casca.37–53 | 17:22 | 17:25 | ~3 | 10 ok; casca.37 ok sozinho (Registro lento sob carga) |
| 2026-12-15 | Juiz Sonnet (portão verde) | casca.37–53 | 17:25 | 17:30 | ~5 | 11 reprovados: cor, ícones e comportamento que o `comparar` não mede |
| 2026-12-15 | Haiku: vereditos (10 pontos) | casca.37–53 | 17:31 | 17:46 | ~15 | parcial: 4 de 10 pontos; lote ok |
| 2026-12-15 | Haiku: 6 pontos restantes | casca.37–53 | 17:47 | 18:00 | ~13 | 6 pontos feitos; 37 (régua lenta), 47 (rótulo) e 53 (conflito meu) abertos |
| 2026-12-15 | Haiku: casca.37, 47, 53 | casca.37–53 | 18:00 | 18:10 | ~10 | 3 abertos fechados; lote não refeito |
| 2026-12-15 | Sonnet (escada, tentativa 1) | casca.37–53 | 18:10 | 18:33 | ~23 | 11/11 ok no lote, lado a lado só tradução |
| 2026-12-15 | Juiz Sonnet (rodada 3) | casca.37–53 + 44 | 18:33 | 18:40 | ~7 | 1 aprovado; 11 reprovados por nome acessível do stepper, X do toast e lista sem rolagem própria |
| 2026-12-15 | Sonnet (escada, tentativa 2) | casca.37–53 | 18:40 | 18:52 | ~12 | 11/11 ok no lote |
| 2026-12-15 | Juiz Sonnet (rodada 4) | casca.37–53 + 44 | 18:52 | 18:58 | ~6 | 38 aprovado; resto: logo 24 px, borda do toast, desfoque do fundo, polegar 22 px |
| 2026-12-15 | Sonnet (escada, tentativa 3) | casca.37–53 | 18:59 | 19:25 | ~26 | 11/11 ok; desfoque real |
| 2026-12-15 | Juiz Sonnet (rodada 5) | casca.37–53 + 44 | 19:25 | 19:30 | ~5 | 11 aprovados; casca.53 reprovado (barra em repouso, logo cortado) |
| 2026-12-15 | Opus (escada, tentativa 1) | casca.53 | 19:31 | 19:48 | ~17 | barra e recorte corrigidos |
| 2026-12-15 | Juiz Sonnet (rodada 6) | casca.37–53 + 44 | 19:48 | 19:53 | ~5 | 11 aprovados (regressão ok); casca.53 reprovado (posição da mensagem de erro) |
| 2026-12-15 | Opus (escada, tentativa 2) | casca.53 | 19:53 | 20:02 | ~9 | mensagem como parágrafo no corpo rolável |
| 2026-12-15 | Juiz Sonnet (rodadas 7–11) | casca.39, 53 + regressão | 20:02 | 20:30 | ~28 | 5 rodadas de ~4–6 min; achados pequenos (altura do formulário, recuo do trilho, cor do Codex) corrigidos pelo orquestrador em ~2 min cada; tudo aprovado |

Antes dos portões: 2 rodadas de juiz e 0 itens aprovados em ~1h20 de fatia.

Lição de 17:30: o juiz caiu de ~17 para ~5 min, mas o `comparar` só mede posição e tamanho dos controles. Cor, ícones, estado selecionado, barra de rolagem e passos do stepper passam por ele e só o juiz vê. Portão novo: o implementador abre cada `lado-a-lado.png` da fatia e lista as diferenças visuais antes de entregar.

## Escada de modelos

| Itens | Haiku | Sonnet | Opus | Situação |
| --- | --- | --- | --- | --- |
| casca.37–39 | 3+ (esgotado) | 3 | — | aprovados em 2455309 |
| casca.46–53 | 3 (esgotado) | 3 (esgotado em casca.53) | 2 | todos aprovados em 7e48c8c |

Lição de 20:30: a diferença de pixels pegou o polegar da barra e o ícone, mas o resumo ainda dizia 'ok' com região em pixels.json. Achado de juiz que é uma constante vale correção direta do orquestrador (≈2 min) em vez de nova volta na escada.
