# Marco 1: um Turno completo no Claude Code

## Ordem

1. Spike: com a versão fixada do Claude Code, provocar uma **Aprovação pendente** e respondê-la pelo `stream-json` bidirecional, antes de qualquer tela.
2. Workspace com três crates: `agi-protocolo` (comandos, eventos, ids tipados), `agi-daemon` (SQLite, ciclo de **Turnos**, notificações, `provedor::claude`), `agi-ui` (egui/wgpu, reconexão).
3. Um **Turno** ativo por **Thread**. Edição da **Fila** fica para o Marco 2.

## Critérios de aceite

- A UI mostra texto parcial antes do fim do Turno. Fechar e reabrir no meio do streaming reconstrói o texto sem perda nem duplicata.
- Com a UI fechada, um pedido de ferramenta gera notificação desktop. Ao reabrir, aparece uma única **Aprovação pendente**, sem prazo.
- Em testes separados: aprovar cria um arquivo de teste; recusar o mantém ausente. Reenviar a decisão gera um único registro e um único envio ao CLI.
- Interromper encerra o Turno, persiste o estado e libera a Thread.
- Queda do daemon durante uma Aprovação pendente: ela continua pendente; uma chamada recriada pelo `--resume` exige nova decisão.

## Fora da garantia

Execução única de efeitos externos após queda do daemon (ADR 0009).

## Resultado do spike (2026-12-10, Claude Code 2.1.341)

Script: `spikes/claude_approval.py`. Flags necessárias:
`claude -p --input-format stream-json --output-format stream-json --verbose --include-partial-messages --permission-mode manual --permission-prompt-tool stdio`.
Sem `--permission-prompt-tool stdio`, o CLI nega sozinho (`system/permission_denied`) e nunca pergunta.

- Handshake: enviar `control_request {subtype: initialize}` antes da primeira mensagem.
- Pedido: CLI emite `control_request {subtype: can_use_tool, tool_name, input, tool_use_id}` com `request_id`.
- Aprovar: `control_response {subtype: success, request_id, response: {behavior: allow, updatedInput}}` → arquivo criado. ✅
- Recusar: `response: {behavior: deny, message}` → arquivo ausente; o agente encerra o Turno sem tentar outro caminho. ✅
- Interromper: `control_request {subtype: interrupt}` → CLI emite `control_cancel_request` para a aprovação pendente e termina com `result/error_during_execution`. ✅
- Espera: aprovação segurada 90 s, CLI esperou e seguiu ao aprovar. ✅ (sem prazo observado)
- Streaming parcial chega como `stream_event`.

Pendente: queda do daemon com aprovação pendente + `--resume` (critério 5).

## Resultado do spike Codex (2026-12-10, codex-cli 0.175.0)

Script: `spikes/codex_approval.py`. Protocolo: `codex app-server` (JSON-RPC 2.0 em stdio).
Sequência: `initialize` → notificação `initialized` → `thread/start {cwd, approvalPolicy: "untrusted", sandbox: "read-only"}` → `turn/start {threadId, input:[{type:text}]}`.

- Pedido: o servidor envia uma *request* `item/commandExecution/requestApproval` (ou `item/fileChange/requestApproval`) com `threadId`, `turnId`, `itemId`.
- Aprovar: responder `{decision: "accept"}` → arquivo criado. ✅
- Recusar: `{decision: "decline"}` → arquivo ausente; o agente segue o Turno e explica. ✅ (`cancel` recusa e interrompe.)
- Interromper: `turn/interrupt {threadId, turnId}` → aprovação recusada automaticamente, `turn/completed` com status `interrupted`. ✅
- Espera: aprovação segurada 90 s; o Codex esperou e seguiu ao aprovar. ✅
- Streaming: notificações `*delta*`; itens fechados por `item/completed`.

Diferença relevante para o **Provedor**: o Codex já tem Thread, Turno e item com ids próprios e `thread/resume`; o Claude só tem `session_id` e `--resume`. Recusa no Claude encerrou o Turno; no Codex o Turno continuou.
