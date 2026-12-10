# API de modelo só para geração de texto auxiliar

**Status** — Aceita. Altera parcialmente a [ADR 0002](0002-drive-agent-clis-not-apis.md).

A ADR 0002 proíbe chamar as APIs dos **Agentes** porque isso transformaria o app num agente próprio. Mesmo assim, o app precisa de texto curto que não é trabalho do **Agente**: título de **Thread**, instruções extras para esse título e sugestão do próximo prompt, que o usuário lê e decide enviar. Um **Modelo** para esses textos pode vir de um **Agente** ou de um gateway de modelos como o OpenRouter, com chave de API do usuário.

## Decisão

Chamadas diretas a APIs de modelo são permitidas somente para **geração de texto auxiliar**, com estas regras:

- O **Turno** do **Agente** continua sendo executado pelo CLI, sem mudança na ADR 0002.
- A geração de texto não usa ferramentas, não lê nem escreve arquivos do **Projeto** e não cria **Turno**, **Sessão** nem **Thread**.
- A saída é texto para exibição. Nada é enviado ao **Agente** sem ação do usuário.
- Há **Modelo padrão** e **Modelo alternativo**. O alternativo entra quando o provedor do padrão atinge o limite de uso.
- A chave de API fica no daemon, nunca na UI, e não é gravada no histórico SQLite nem em logs.
- O daemon faz a chamada, conforme a ADR 0005. A UI só recebe o texto pelo protocolo da ADR 0010.

## Considerado e descartado

- **Chamar APIs para o trabalho do Agente**: continua proibido pela ADR 0002.
- **Usar só modelos dos CLIs para texto auxiliar**: não cobre o caso de querer um modelo barato ou de outro **Fabricante** via OpenRouter, e cada CLI tem custo e limite próprios.
- **Gerar texto na UI, sem passar pelo daemon**: espalha chaves e chamadas de rede pela UI e contraria a ADR 0005.

## Consequências

O daemon ganha um segundo tipo de chamada externa, de texto, sem ferramentas. Isso exige teste de que a chave não aparece em eventos, histórico ou logs. A ADR 0002 passa a valer para o trabalho do **Agente**; esta ADR cobre só o texto auxiliar. Ver [ADR 0005](0005-daemon-plus-ui-client.md) e [ADR 0010](0010-daemon-ui-protocol.md).
