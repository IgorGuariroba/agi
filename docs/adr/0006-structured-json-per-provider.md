# Provedores falam com os CLIs em modo estruturado JSON, não via PTY

Cada **Provedor** roda o CLI no modo de eventos (Claude `stream-json`, Codex `--json`/app-server, equivalente do Gemini) e traduz para eventos tipados: texto, ferramenta, aprovação, uso. Considerado: embutir a TUI do CLI num PTY, que serve para qualquer CLI mas não permite extrair **Diff**, aprovações nem uso de forma confiável. Custo aceito: um adaptador por CLI, que quebra quando o formato muda.
