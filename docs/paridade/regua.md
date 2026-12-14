# Régua de paridade

A tag é `v0.1.17-nightly.20261214.6235`. O código-fonte está no commit `71b792f1ae767ed5f8530877761c60fb8f9478f3` de `pingdotgg/t3code`. A [missão](missao.md) contém o roteiro do juiz e os limites de operação.

## Preparação em cada checkout

Execute na raiz da worktree do commit em avaliação. Use Bash. A régua é compartilhada apenas para leitura. Cada execução cria diretórios próprios dentro do checkout.

```bash
export AGI_REGUA=/home/igor/.t3/projects/agi/target/paridade/regua
export BANCADA="$(git rev-parse --show-toplevel)/target/paridade"
mkdir -p "$BANCADA"
uv venv --python /usr/bin/python3 --system-site-packages "$BANCADA/python"
uv pip install --python "$BANCADA/python/bin/python" -r scripts/requirements-paridade.txt
source "$BANCADA/python/bin/activate"
(
  cd "$AGI_REGUA" || exit 1
  sha256sum --check <<'SOMAS'
69185623b744a1fbaf2cf28f62b665a9127653932b257f64c047f724b5f57b75  T3-Code.AppImage
443a552fa213c6f0ed30f6fb2398ed21fe1e6d5b31f705c9a693c5c980d3ffcb  t3
SOMAS
  git -C fonte rev-parse HEAD
  git -C fonte status --short
)
python3 scripts/verificar_paridade.py
```

O AppImage e o wrapper têm modo 0555. O wrapper aponta para as cópias acima. Preserve esse diretório ao limpar artefatos de compilação. Para consultar o CLI, crie uma home nova, sem credenciais. Nos subcomandos do limite 2 da missão consulte apenas a ajuda e o código.

```bash
C=$(mktemp -d "$BANCADA/cli.XXXXXXXX")
env -i PATH=/usr/bin:/bin USER="$USER" HOME="$C" T3CODE_HOME="$C/home" "$AGI_REGUA/t3" --version
env -i PATH=/usr/bin:/bin USER="$USER" HOME="$C" T3CODE_HOME="$C/home" "$AGI_REGUA/t3" --help
```

## Régua web

Para o navegador do explorador, rode fora do sandbox. Guarde a URL de pareamento somente no diretório privado. Cada explorador usa uma aba nova, com `reuseExistingTab=false`, e só opera o seu próprio `tabId`. A URL contém um segredo local de uso único. Não a inclua nas evidências.

```bash
W=$(mktemp -d "$BANCADA/web.XXXXXXXX")
mkdir "$W/home" "$W/projeto"
PORTA=$(python3 -c 'import socket; s=socket.socket(); s.bind(("127.0.0.1",0)); print(s.getsockname()[1])')
(
  cd "$W/projeto" || exit 1
  exec env -i PATH=/usr/bin:/bin USER="$USER" HOME="$W" T3CODE_HOME="$W/home" \
    GIT_CEILING_DIRECTORIES="$W" T3CODE_TELEMETRY_ENABLED=false DO_NOT_TRACK=1 \
    "$AGI_REGUA/t3" serve --base-dir "$W/home" --host 127.0.0.1 --port "$PORTA" \
    --no-browser "$W/projeto"
) >"$W/servidor.log" 2>&1 &
SERVIDOR=$!
```

Abra no Preview a URL de `Pairing URL` do log, sempre em `127.0.0.1`. Use `preview_resize`, `preview_set_appearance`, `preview_snapshot` e `preview_evaluate` para conferir o estado, `devicePixelRatio`, `getBoundingClientRect()` e `getComputedStyle()`. Feche a aba, rode `kill -TERM "$SERVIDOR"` e depois `wait "$SERVIDOR"`. O wrapper pode devolver 130 ao receber o sinal.

O Preview estava desativado na sessão de instalação da bancada. O ensaio abaixo faz o pareamento automaticamente por CDP, com perfil novo do Chrome em `/home/igor/.t3/tools/chrome-headless-shell/linux64/158.0.8127.88/chrome-headless-shell`. O processo termina ao final da captura.

```bash
AGI_TESTAR_REGUA=1 python3 -m unittest scripts/test_paridade.py scripts/ui_wayland.py
python3 scripts/paridade.py ensaio
```

O ensaio compara a primeira tela com dados vazios, sem Agente configurado. Na implantação da bancada ele encontrou o botão “Start without an agent” apenas na régua e saiu com código 1.

## Régua desktop

Só use para comportamento do Electron. Crie a janela flutuante em um workspace especial, sem pedir foco. O PID vem do processo que executa o AppImage. Compare as janelas de antes e depois, inclusive o PID, a geometria e o foco da principal. Se a principal mudar ou a nova janela não tiver o PID esperado, encerre apenas o processo novo e use a régua web.

```bash
D=$(mktemp -d "$BANCADA/desktop.XXXXXXXX")
mkdir "$D/home" "$D/projeto"
omarchy computer windows --json | jq '.windows|map(select(.class=="com.t3tools.T3Code")|del(.title))' > "$D/antes"
cat > "$D/lancar" <<SCRIPT
#!/bin/sh
cd "$D/projeto" || exit 1
echo \$\$ > "$D/pid"
exec env -i PATH=/usr/bin:/bin HOME="$D" USER="$USER" WAYLAND_DISPLAY="$WAYLAND_DISPLAY" \
  XDG_RUNTIME_DIR="$XDG_RUNTIME_DIR" DBUS_SESSION_BUS_ADDRESS="$DBUS_SESSION_BUS_ADDRESS" \
  T3CODE_HOME="$D/home" T3CODE_DISABLE_AUTO_UPDATE=true T3CODE_TELEMETRY_ENABLED=false \
  GIT_CEILING_DIRECTORIES="$D" DO_NOT_TRACK=1 "$AGI_REGUA/T3-Code.AppImage" \
  --user-data-dir="$D/perfil" --force-renderer-accessibility --ozone-platform=wayland > "$D/log" 2>&1
SCRIPT
hyprctl dispatch "hl.dsp.exec_cmd('sh $D/lancar', { float = true, no_initial_focus = true, size = { 1440, 900 }, workspace = 'special:paridade silent' })"
```

Após o carregamento, confira a janela com os comandos abaixo. A coleta exige o PID, a pasta do Projeto e o perfil próprios. Use somente o endereço confirmado para as ações do `omarchy computer`.

```bash
cat "$D/antes" "$D/pid"
omarchy computer windows --json | jq '.windows|map(select(.class=="com.t3tools.T3Code")|del(.title))'
python3 scripts/paridade.py desktop "$(cat "$D/pid")"
```

Ao terminar, confirme de novo o PID e rode `kill -TERM "$(cat "$D/pid")"`. No primeiro ensaio, o isolamento funcionou. O AT-SPI da janela oculta publicou só o controle nativo de fechar. Use a árvore ARIA da régua web para o conteúdo.

## AGI

Para o teste de integração com o compositor, execute o par no mesmo checkout. Cada processo usa a mesma pasta descartável, o mesmo socket e o mesmo diário daquela execução. Ctrl+C encerra ambos. O [guia Wayland](../guias/validacao-visual-wayland.md) detalha o isolamento.

```bash
cargo build --locked -p agi-daemon -p agi-ui
python3 scripts/ui_wayland.py lancar-isolado --daemon "$PWD/target/debug/agi-daemon" --bin "$PWD/target/debug/agi-ui"
```

Em worktrees com caminho longo, passe `--base /home/igor/.t3/projects/agi/target/paridade` para caber no limite do socket Unix. Para a captura sem janela, o exemplo usa a UI com transporte em memória e nenhum Projeto ou Thread. A verificação de persistência e de efeitos exige o par real.

```bash
E=$(mktemp -d "$BANCADA/agi-captura.XXXXXXXX")
TMPDIR="$BANCADA" cargo run --locked -p agi-ui --example paridade -- "$E" 1440 900 escuro
cargo test --locked -p agi-ui --example paridade -- --include-ignored
```

## Inventário e comparação

**Somente pela interface** (decisão do usuário, 2026-12-14). Itens, roteiros, medidas, textos e vereditos vêm do que a régua mostra e faz na tela: régua web por CDP, régua desktop isolada e saída visível do CLI. Não use o código-fonte congelado como de-para nem como prova de cobertura. Isso substitui, na `missao.md`, o confronto com o código-fonte no Passo 1, a extração de valores do código no Passo 3 e o uso do código como fonte de comportamento. O que a régua só mostra com recurso ausente (conta, emulador, serviço externo) fica marcado em `somente_fonte` com o motivo e entra como bloqueio para decisão do usuário. As áreas e seus pontos de entrada estão em [areas.json](areas.json). Abra a régua em pt-BR, quando ela oferecer o idioma, para registrar os textos.


Cada arquivo de área contém uma lista conforme o [schema](inventario.schema.json). Use `medidas` vazias para itens sem interface visual e justifique em `somente_fonte` as condições que dependem de um recurso indisponível. Cada combinação de largura e tema aparece uma vez. Em `valores`, registre as medidas observadas e os elementos a que se referem.

Para automatizar um roteiro da primeira tela, preencha `roteiro.controles` com pares de nomes, como `{"regua":"Start","agi":"Iniciar","texto":["largura"]}`. A lista `texto` indica quais dimensões variam com o texto. Em `roteiro.cliques`, use pares de seletor CSS da régua e rótulo AccessKit do AGI em ordem. Em cada medida, `amostras` aceita coordenadas de cor como `[[10,10]]`. Use apenas ações locais na fixture vazia. Confira as outras dimensões manualmente e amplie os adaptadores ao incorporar novas fixtures.

Rode `python3 scripts/paridade.py comparar <id>`. Cada execução cria diretórios por condição em `target/paridade/evidencias/<id>/`. Eles contêm DOM, ARIA, AccessKit, capturas individuais, imagem lado a lado e divergências. A ferramenta compara presença, papel, geometria e amostras de cor. O código 0 indica que essas comparações passaram, 1 indica divergência e 2 indica erro ou roteiro manual. O tema claro ainda falta no AGI isolado. O juiz examina as evidências e testa o restante do roteiro antes de emitir qualquer veredito.

Registre os resultados sem edição em `vereditos.jsonl` e `auditorias.jsonl`. Use SHA completo, data ISO 8601 com fuso e `escopo` igual a `regua_inteira` para a auditoria geral. Antes da verificação final, atualize `origin/master` com `git fetch origin master` e rode `python3 scripts/verificar_paridade.py --final` em um clone com histórico completo. Confira separadamente o CI da master e o ROADMAP.

## Critérios de medição

Condições de medição:

- Mesmo tamanho interno de janela em px lógicos, com escala 1 (`devicePixelRatio` 1 na régua e `pixels_per_point` 1 no AGI).
- Mesma fixture, mesmo tema e os mesmos painéis abertos.
- No desktop real, use janela flutuante com tamanho fixado, porque o Hyprland organiza as janelas lado a lado.
- Larguras: 1920, 1440, 1280, 1024, 768 e 390 (altura 900; 844 na largura 390).
- Temas: claro, escuro e cada tema que a régua oferecer.

| Dimensão | Exigência |
| --- | --- |
| Presença e caminho | Mesmo ponto de entrada (cliques, atalho, menu, paleta) e mesma ordem de itens. |
| Comportamento | Mesmos estados (padrão, hover, foco, ativo, selecionado, desabilitado, carregando, vazio, erro, sucesso), transições, efeitos, sons, notificações, persistência após reinício, atalhos e navegação por teclado (ordem de Tab, Esc, Enter). |
| Geometria | Posição e tamanho de cada elemento: ±2 px nos de medida fixa (ícones, botões, paddings, raios, bordas, alturas de linha, larguras de painel) e ±5% nos que dependem do texto. Alinhamento e ordem idênticos. |
| Tipografia | Mesma família ou equivalente métrica; tamanho ±0,5 px; mesmo peso; altura de linha ±1 px; mesma regra de truncamento e quebra. |
| Cor | Cada token (fundo, texto, borda, acento, estados, sombras) com ΔE2000 ≤ 2 em cada tema. |
| Movimento | Animação onde a régua anima, com duração ±20% e curva equivalente; nenhuma animação onde ela não anima. |
| Microdetalhes | Cursor do mouse, barras de rolagem, seleção de texto, anel de foco, atraso de tooltip, posição de menus e popovers. |
| Texto | Mesmo conteúdo e função em pt-BR, com os termos do `GLOSSARY.md`: rótulos, tooltips, placeholders, toasts, estados vazios, erros, confirmações, formatos de data, contagens e tempo relativo. |
| Ícones | Mesmo símbolo, tamanho e cor. |
| Acessibilidade | Nomes e papéis equivalentes (ARIA ↔ AccessKit) e foco visível. |
| Desempenho | Nenhuma interação perceptivelmente mais lenta que na régua; o portão de desempenho do repositório continua verde. |

Diferenças no conteúdo gerado pelo Agente não contam como divergência.
