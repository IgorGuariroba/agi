# NNNN — Título curto da decisão

## Contexto

O problema e as restrições que levaram à decisão.

## Decisão

O que foi decidido, em uma ou duas frases.

## Falhas e garantias

Obrigatório para armazenamento, protocolo e concorrência. Responda:

- O que acontece quando a operação falha no meio (resultado indeterminado, parcial, perdido)?
- Qual garantia vale depois de uma queda do processo e depois de uma queda de energia?
- Qual é a ordem de locks ou recursos, se houver mais de um?
- Quem reenvia depois de uma falha e como reconhece o que já entrou?

Se o ADR não responder a uma dessas perguntas, o implementador deve parar e perguntar ao dono antes de escrever o caminho de falha.

## Consequências

O que fica mais fácil, o que fica mais difícil e o que fica fora da garantia.
