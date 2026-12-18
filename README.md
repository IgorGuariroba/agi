<img src="assets/icon.svg" width="64" height="64" alt="">

# agi

O AGI é um aplicativo desktop para trabalhar com Claude Code e Codex em
projetos locais. Organize conversas por projeto, revise os pedidos de
aprovação e confira as alterações no código sem sair da conversa.

## Demonstração

Uma reunião termina às 11h. Outra pode começar às 11h? Neste exemplo, o
Agente identifica por que a agenda bloqueia esse horário, pede autorização
para editar o arquivo e mostra a correção.

![Conversa no AGI desde o pedido de correção até a revisão do código alterado](assets/readme/demonstracao.gif)

A demonstração usa a interface real do AGI com uma conversa e resultados de testes simulados.

| Aprovação da edição | Revisão do código |
| --- | --- |
| [![Pedido de edição de src/agenda.rs com as opções Aprovar e Recusar](assets/readme/aprovacao.png)](assets/readme/aprovacao.png) | [![Diff do Turno com a condição de conflito antes e depois da correção](assets/readme/diff.png)](assets/readme/diff.png) |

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

## Instalar agi-bin no Arch Linux ou Omarchy (x86_64)

Se usava o instalador por usuário, antes de instalar o pacote aguarde o fim
dos Turnos e das Aprovações pendentes, feche a UI e execute
`bash packaging/install.sh --uninstall` com as mesmas variáveis de instalação.
Isso preserva o histórico e evita que a unidade local mascare a do pacote.

Nas [releases do GitHub](https://github.com/IgorGuariroba/agi/releases) que
incluem o pacote Arch, baixe o arquivo `agi-bin-*.pkg.tar.zst` e o respectivo
`.sha256` em um diretório vazio. Nesse diretório, execute os comandos abaixo.

```bash
sha256sum -c agi-bin-*.pkg.tar.zst.sha256 &&
    sudo pacman -U ./agi-bin-*.pkg.tar.zst
systemctl --user daemon-reload
systemctl --user enable --now agi-daemon.service
agi versao
```

Para atualizar, repita a verificação e o `pacman -U` com o pacote novo.
Depois de concluir os Turnos e resolver as Aprovações, feche a UI, execute
`systemctl --user restart agi-daemon.service` e reabra o AGI. O pacote bloqueia
`agi atualizar` e a UI consulta uma lista vazia de releases. O pacman não faz
o backup nem o rollback do diário descritos na [ADR 0013](docs/adr/0013-instalacao-e-atualizacao-segura.md).

O GitHub Actions usa o tarball da própria tag e inclui o pacote no atestado
de origem. A [receita para o AUR](packaging/aur/agi-bin/PKGBUILD) também
permite instalar a beta 4 com `(cd packaging/aur/agi-bin && makepkg -si)`
após instalar o grupo `base-devel`.

Para manter a receita, atualize `pkgver` e `sha256sums`, redefina `pkgrel=1`
a cada nova versão e gere `.SRCINFO` com `makepkg --printsrcinfo > .SRCINFO`.
Valide com `bash scripts/testar_aur.sh` na raiz do repositório.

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

## Controles da conversa

Os três ícones no canto superior direito abrem os detalhes da Thread
(`Ctrl+Shift+B`), a gaveta do terminal (`Ctrl+J`) e o painel direito
(`Ctrl+Alt+B`). A gaveta pode ficar aberta junto com os detalhes.

Na seta ao lado de **Abrir no Zed**, escolha **Zed** ou **Arquivos**.
O botão principal e `Ctrl+O` abrem a pasta do projeto no aplicativo escolhido
durante a sessão.

Nos detalhes, clique na branch para pesquisar referências locais e remotas.
A seleção de outra referência, os scripts da sessão e o menu **Commit e push**
preparam comandos na gaveta. Revise o comando, complete a mensagem de commit
quando necessário e clique em **Executar**. Passe o mouse sobre as alterações
para consultar a contagem dos arquivos rastreados em relação a `HEAD`.
O indicador de contexto usa os dados de janela e cache enviados pelo daemon
quando o Provedor os informa.

### Ações da resposta

Em cada resposta concluída, use os ícones para copiar, criar um fork, citar
ou ouvir. O fork abre uma Thread no mesmo projeto com o histórico textual
até a resposta escolhida em um rascunho editável. Anexos e sessões do
provedor ficam na origem. A citação preserva o rascunho atual.

A leitura requer Python 3 e mpv. Com `OPENROUTER_API_KEY` no ambiente da
interface, clicar em **Ouvir resposta** envia o texto dessa resposta ao
OpenRouter. O AGI consulta o catálogo Speech e tenta S3 Pro, HeyGen Voice
Turbo e S2.1 Pro Free, nessa ordem, apenas nas variantes `:free` com
entrada e saída a preço zero. Use o quadrado para interromper.

Sem chave ou se as rotas gratuitas falharem, o AGI usa o Piper local.
Para instalar a voz brasileira com uv, execute em um terminal

```sh
mkdir -p ~/.local/share/agi/voz
cd ~/.local/share/agi/voz
uv venv --python 3.12 venv
uv pip install --python venv/bin/python piper-tts==1.9.1
venv/bin/python -m piper.download_voices pt_BR-faber-medium
```

## Superfícies

Clique em **Superfícies** no canto superior direito. Use **+** para abrir
outra ferramenta e arraste a divisória para ajustar a largura. Ocultar o
painel mantém as abas durante a sessão. O **×** fecha a aba ativa.

- **Arquivos** (`F`) filtra a pasta atual e mostra uma prévia de texto.
- **Diff** (`D`) lista alterações sem commit. Clique em um arquivo para
  conferir as diferenças e use o botão de atualização após edições externas.
- **Terminal** (`T`) inicia o shell na pasta do projeto. Envie comandos
  por linha. O campo exibe o texto digitado, inclusive senhas. Evite inserir
  segredos. Fechar a aba encerra a sessão do shell.
- **Chat paralelo** (`S`) cria uma Thread independente no mesmo projeto.
  **Adicionar ao chat** copia a última resposta para o rascunho principal.
- **Navegador** (`B`) usa Node.js com o módulo `playwright` acessível
  pelo `NODE_PATH` ou pela instalação global do Playwright CLI no Omarchy.
  Requer Chromium do Playwright ou Google Chrome. A página é capturada
  após cada ação. Clique em **Capturar página** para ver mudanças posteriores.

As letras funcionam enquanto o seletor está aberto e nenhum campo está
recebendo texto. As integrações indisponíveis aparecem em cinza.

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

## Licença

O AGI é distribuído sob a [licença MIT](LICENSE). Os componentes de terceiros
mantêm suas respectivas licenças.

---

Created in [T3 Code](https://t3.codes).
