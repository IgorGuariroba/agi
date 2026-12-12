<img src="assets/icon.svg" width="64" height="64" alt="">

# agi

Created in [T3 Code](https://t3.codes).

## Provedor do daemon

O daemon usa Claude Code por padrão. Para usar o Codex, instale e autentique
o CLI `codex`, confira se ele está no `PATH` do daemon e inicie o processo com
`AGI_PROVEDOR=codex agi-daemon`. Para um serviço systemd de usuário, use
`systemctl --user edit agi-daemon.service` e adicione o trecho abaixo.

```ini
[Service]
Environment=AGI_PROVEDOR=codex
```

Aguarde o término dos Turnos antes de reiniciar o serviço com
`systemctl --user restart agi-daemon.service`. A escolha vale para todo o daemon.
Cada Provedor mantém sua própria sessão por Thread.
