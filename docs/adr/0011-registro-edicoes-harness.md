# Registro de edições de harness por problema recorrente

**Status** — Rascunho para depois do MVP.

O harness reúne os prompts, as ferramentas disponíveis e as regras que selecionam o contexto de um **Agente**. A versão atual mostra quais regras estão em vigor, mas pode perder o motivo de uma edição e a evidência de que ela ajudou ou piorou o resultado. A proposta adapta a memória de tentativas por problema descrita em [Self-Improvement Memory, seção 3](https://arxiv.org/html/2611.18856v2).

## Unidade de registro

Cada registro documenta uma tentativa de resolver um problema em um contexto de avaliação. O [esquema JSON](../registro-edicoes-harness.schema.json) define os campos obrigatórios.

| Campo | O que registrar |
| --- | --- |
| `problema_id` | Identificador estável, reutilizado quando o problema reaparece. |
| `descricao` | Sintoma recorrente que motivou a tentativa. |
| `edicao_proposta` | Mudança concreta no harness. |
| `justificativa` | Hipótese que liga a mudança ao sintoma. |
| `resultado_previsto` | Efeito esperado antes da avaliação. |
| `resultado_observado` | O que ocorreu, com a medida obtida quando disponível. Em caso de rejeição antes da execução, registrar esse fato sem atribuir pontuação. |
| `decisao` | Destino da edição proposta, `aceita` ou `rejeitada`. |
| `conjunto` | Nome e versão do conjunto de tarefas usado para avaliar a hipótese. |
| `split` | `evolve` para orientar edições ou `held-out` para a avaliação independente. |
| `modelo` | Identificador do **Modelo** do **Agente** avaliado. |
| `timestamp` | Instante de registro em UTC, no formato `AAAA-MM-DDThh:mm:ssZ`. |

As partições de tarefas são disjuntas. Só as observações de `evolve` podem orientar a proposta ou a seleção da próxima edição. As observações de `held-out` ficam reservadas ao relatório de avaliação após a seleção.

Por isso, a consulta ao daemon sem `split` devolve só `evolve`; ler `held-out` exige pedi-lo pelo nome. A resposta vem em páginas: `mais` indica que há registros seguintes, pedidos com `depois_de` igual à última `seq` recebida.

## Escrita e histórico

O daemon acrescenta cada tentativa ao histórico no seu SQLite. O `problema_id` agrupa vários registros. Uma hipótese revisada, uma nova medição ou uma correção acrescenta um registro com o mesmo identificador e preserva os anteriores. Tentativas rejeitadas permanecem consultáveis com a justificativa, a previsão e o desfecho originais.

A escrita pertence ao daemon e segue a ordem persistida do histórico. A UI pode reconstruir essa ordem na reconexão. O registro documenta a edição de um harness dirigido pelo **Provedor**. O CLI continua responsável por executar o **Agente**. Ver [ADR 0002](0002-drive-agent-clis-not-apis.md), [ADR 0008](0008-sqlite-is-history-source.md) e [ADR 0010](0010-daemon-ui-protocol.md).
