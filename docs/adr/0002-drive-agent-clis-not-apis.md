# Dirigir os CLIs dos agentes em vez de chamar suas APIs

Cada **Provedor** lança o CLI instalado do **Agente** (Claude Code, Codex, Gemini CLI) e troca mensagens com ele. O app não reimplementa o loop do agente, suas ferramentas nem a leitura de arquivos, e usa o login que o usuário já tem. Considerado e descartado: chamar as APIs diretamente, o que daria mais controle mas transformaria o app num agente próprio.

Exceção para texto auxiliar, sem ferramentas nem **Turno**: ver [ADR 0012](0012-api-para-geracao-de-texto.md).
