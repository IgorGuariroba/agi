# Validação visual no Hyprland / Wayland

Fluxo somente com mouse para inspecionar referências e validar o `agi-ui` compilado sem sujar o estado real da sessão do usuário.

## Pré-requisitos

`grim`, `hyprctl`, `ydotool` (serviço de usuário ativo em `/run/user/$UID/.ydotool_socket`) e Python 3 (Pillow opcional para `--grade`).

## Passos

1. **Inicie o binário compilado em modo daemon** (processos iniciados com `nohup ... &` são encerrados ao fim do comando de shell). Use `lancar-isolado` para gravar `barra_lateral.json`, `filas.json` e `atalhos.json` em pasta temporária:

   ```sh
   cargo build -p agi-ui
   python3 scripts/ui_wayland.py lancar-isolado --bin target/debug/agi-ui
   ```

   Passe `--sem-daemon` se quiser evitar conexão ao `agi-daemon` real da sessão. O `WAYLAND_DISPLAY` vira caminho absoluto para a janela continuar no compositor.

   **Par isolado daemon + UI** (bancada da paridade). Com `--daemon`, o script sobe um `agi-daemon` próprio e só abre a UI quando o socket dele aceita conexão:

   ```sh
   cargo build -p agi-daemon -p agi-ui
   python3 scripts/ui_wayland.py lancar-isolado \
     --bin target/debug/agi-ui --daemon target/debug/agi-daemon [--manter]
   ```

   - Cria `target/paridade/agi-XXXXXXXX/` com `home/` (`HOME`), `config/`, `state/` (diário), `data/`, `cache/`, `runtime/` (`XDG_RUNTIME_DIR`, modo 700, com `agi/daemon.sock`) e `projeto/`, que é o cwd e o `AGI_PROJETO` dos dois processos. `CODEX_HOME`, `CLAUDE_CONFIG_DIR` e as variáveis `GIT_*` herdadas são removidas; com o `HOME` isolado, o Agente aparece sem login.
   - O compositor é preservado via `WAYLAND_DISPLAY` absoluto (ex.: `/run/user/1000/wayland-1`). O D-Bus da sessão segue herdado, então notificações do daemon isolado aparecem no desktop real.
   - A saída do daemon aparece no terminal com prefixo `[daemon]` e vai para `daemon.log`. Binário ausente, compositor ausente, socket acima de 108 bytes (use `--base` mais curta), daemon que sai antes do socket ou cai com a UI aberta geram erro e código 1.
   - Ao fechar a UI, ou com Ctrl+C, SIGTERM ou SIGHUP no script, os dois grupos de processos recebem SIGTERM e, após 12 s, SIGKILL. O diretório é apagado, a menos que se passe `--manter`.
   - O sandbox do Claude Code bloqueia sockets Unix: rode o comando (e os testes do script) fora dele.

2. **Descubra as coordenadas reais das janelas**:

   ```sh
   python3 scripts/ui_wayland.py janelas --ativo
   ```

3. **Capture a janela e gere a grade de coordenadas** (evita chutar pixels):

   ```sh
   python3 scripts/ui_wayland.py capturar --titulo '^agi$' --ativo \
     --saida /tmp/agi.png --grade /tmp/agi_grade.png --recorte 0 0 280 200
   ```

4. **Interaja somente com o mouse** (nunca use teclado para evitar atalhos acidentais no compositor):

   ```sh
   python3 scripts/ui_wayland.py mover 1380 155 --confirmar
   python3 scripts/ui_wayland.py clicar 1518 102 --botao esquerdo
   python3 scripts/ui_wayland.py clicar 1380 155 --botao direito
   python3 scripts/ui_wayland.py rolar -3
   ```

   O padrão `--fator 2.0` compensa o fator `2×` do `ydotool mousemove --absolute` em monitores `2560×1080` (confirme com `--confirmar` / `hyprctl cursorpos` em outros monitores).

5. **Valide após cada ação** capturando novamente a região afetada e encerrando o processo daemon do `agi-ui` ao finalizar.
