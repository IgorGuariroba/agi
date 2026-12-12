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
`systemctl --user restart agi-daemon.service`. A variável define o Agente padrão.
Cada Provedor mantém sua própria sessão por Thread.

## Instalar a primeira alfa

Baixe o instalador e o checksum da [alfa para Linux x86_64](https://github.com/IgorGuariroba/agi/releases/tag/v0.1.0-alfa.1).
Na pasta dos arquivos, execute sem sudo.

```sh
sha256sum -c install.sh.sha256
bash install.sh --channel alfa --version v0.1.0-alfa.1
```

## Projetos e Threads na versão em desenvolvimento

Estas funções chegaram depois da primeira alfa. Use a UI e o daemon da
mesma revisão. Antes de testar, preserve uma cópia do banco com o daemon
parado. A primeira alfa não reconhece os novos eventos do histórico.

1. Na barra esquerda, abra **Abrir projeto**, informe a pasta e escolha
   **Abrir em nova Thread**. A busca e os filtros atuam sobre as Threads.
2. Use **+ Nova thread** para outra conversa na mesma pasta. Para trabalhar
   em uma cópia, escolha **Ambiente → Thread isolada** e indique uma pasta
   nova com caminho absoluto. A worktree começa no commit atual, em HEAD
   destacado. Alterações sem commit ficam na origem. A cópia permanece em
   disco até que você a remova pelo Git.
3. Em **Ambiente**, confira a branch, os arquivos, as mudanças no índice
   e na pasta. Use **Atualizar Git** após edições externas. O **Diff do Turno**
   mostra apenas o que o Agente reportou. O uso de tokens depende do Provedor.
4. Com a Fila vazia e o Turno encerrado, troque o **Agente** no compositor.
   O pedido seguinte solicita um resumo ao Agente anterior. Se ele não
   responder em 15 segundos, o novo recebe até 6.000 caracteres recentes
   da mesma Thread. Essa troca pode consumir a cota dos dois Provedores.

A pasta, o pedido e os diffs reportados dos Turnos em Projetos ficam no
histórico SQLite local. Ao trocar de Agente, o contexto é compartilhado
com o Provedor escolhido.
