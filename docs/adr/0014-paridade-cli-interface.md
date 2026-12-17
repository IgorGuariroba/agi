# 0014 — Tudo o que a interface faz, a CLI `agi` também faz

**Status**: Aceita.

## Contexto

O app precisa poder ser usado sem a interface gráfica, por scripts e pelos próprios **Agentes**. Se a CLI reimplementasse a lógica, lendo o SQLite e controlando os processos por conta própria, a lógica ficaria duplicada e isso contrariaria a [ADR 0005](0005-daemon-plus-ui-client.md).

## Decisão

O binário `agi` é um segundo cliente do daemon e usa o mesmo protocolo da UI ([ADR 0010](0010-daemon-ui-protocol.md)). Toda ação de domínio que a interface consegue executar tem um comando equivalente na CLI. Isso inclui **Projeto**, **Thread**, **Turno**, **Aprovação pendente**, **Modelo**, **Esforço** e configurações persistidas. Estado visual efêmero da UI fica fora da regra: painel aberto, foco, rolagem, animação.

Uma ação nova na interface só fica pronta quando o comando correspondente na CLI também existe.

## Falhas e garantias

As da ADR 0010, sem mudança: a CLI se inscreve por sequência e envia id de comando. Uma decisão de aprovação repetida pela CLI e pela UI vale uma só vez, a primeira.

## Consequências

- Toda mensagem de comando do protocolo precisa de um comando na CLI. O CI deve reprovar quando existir uma mensagem sem comando.
- Fica mais fácil automatizar o app e testá-lo sem tela.
- A CLI precisa de saída legível para humanos e também de saída JSON para scripts.
