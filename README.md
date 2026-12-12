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

## Instalar a beta 1 no Omarchy

Baixe o instalador e o checksum da [beta para Linux x86_64](https://github.com/IgorGuariroba/agi/releases/tag/v0.1.0-beta.1).
Na pasta dos arquivos, execute sem sudo.

```sh
sha256sum -c install.sh.sha256 &&
bash install.sh --channel alfa --version v0.1.0-beta.1
```

O canal `alfa` distribui todas as pré-versões, inclusive as betas. Aguarde o fim dos turnos e feche o AGI antes de atualizar. Depois, abra **AGI** no lançador.

## Projetos e Threads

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

## Ditado e anexos

Clique no microfone para gravar e no quadrado para transcrever. O botão ×
descarta a gravação em andamento. Após cinco minutos, o AGI encerra a gravação
e inicia a transcrição. Revise o texto no rascunho da conversa original antes
de enviar.

O ditado usa `pw-record` do PipeWire e a CLI `superwhisper`. A transcrição segue
o modo e as configurações de histórico do Superwhisper. Se quiser manter o áudio
no computador, verifique se o modo offline está ativo antes de gravar. O AGI
remove seu WAV temporário ao concluir ou descartar a gravação.

Clique no clipe para selecionar arquivos com o Zenity ou arraste até 16 arquivos
para a janela. Confira os nomes e remova itens com ×. Ao enviar ou enfileirar,
o AGI lê o conteúdo e o encaminha ao provedor selecionado. O arquivo original
pode ser movido após o envio. Use a interface e o daemon da mesma versão.

| Formato | Claude | Codex |
| --- | --- | --- |
| PNG, JPEG, WebP e GIF | Imagem | Imagem |
| Texto UTF-8, inclusive código | Bloco de texto | Bloco de texto |
| PDF | Documento | Incompatível |
| WAV e MP3 | Incompatível | Áudio |

O modelo e a versão do CLI precisam aceitar o formato. O limite do AGI é
4 MiB por arquivo, 256 KiB por arquivo de texto e 8 MiB no total por pedido.
O AGI guarda cópias dos anexos enquanto os pedidos estão na fila ou aguardam
confirmação. O arquivo local de fila tem permissões 0600 e não é criptografado.
O evento de início no histórico contém os nomes dos anexos. A resposta do
modelo pode reproduzir conteúdo e o provedor pode manter seu próprio histórico.
