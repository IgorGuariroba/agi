# Após queda do daemon, o Turno é retomado automaticamente

Quando o daemon volta, cada **Turno** que estava em andamento é retomado com `--resume` do CLI e o **Agente** é instruído a verificar o estado do **Projeto** antes de continuar. Considerado: marcar como interrompido e esperar você decidir, que evita duplicar comandos já executados. Escolhido retomar pela autonomia; risco aceito: ações não idempotentes podem rodar duas vezes. **Aprovações pendentes** nunca são decididas na retomada: continuam esperando.
