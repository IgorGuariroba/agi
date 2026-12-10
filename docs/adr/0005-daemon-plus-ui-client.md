# Daemon de usuário com UI cliente, não processo único

O backend roda como serviço de usuário do systemd e guarda **Sessões**, **Caixa de entrada** e agendador; a UI egui só se conecta a ele. Assim fechar a janela não mata **Agentes**, e **Tarefas agendadas**, **Canais** e acesso remoto funcionam sem UI. Considerado: binário único, mais simples no MVP, mas migrar depois custaria caro.
