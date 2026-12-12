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

   Passe `--sem-daemon` se quiser evitar conexão ao `agi-daemon` real da sessão.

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
