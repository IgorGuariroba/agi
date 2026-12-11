#!/usr/bin/env bash
set -euo pipefail

REPO_PADRAO="${AGI_REPO:-IgorGuariroba/agi}"
CANAL="estavel"
VERSAO_SOLICITADA=""
BASE_URL=""
ARCHIVE_LOCAL=""
CHECKSUM_LOCAL=""
SKIP_SYSTEMD=0
UNINSTALL=0

uso() {
    cat <<'EOF'
Uso: install.sh [opções]

Instala agi-daemon, agi-ui e agi para o usuário atual, sem sudo,
habilita a unidade systemd de usuário e registra o AGI no lançador.

Opções:
  --version <vX.Y.Z>     Instala uma tag específica
  --channel <canal>      Canal de release: estavel (padrão) ou alfa
  --repo <owner/repo>    Repositório GitHub (padrão: IgorGuariroba/agi)
  --base-url <url>       URL base alternativa para baixar release e checksum
  --archive <arquivo>    Instala a partir de um .tar.gz local
  --checksum <arquivo>   Arquivo .sha256 correspondente ao --archive
  --skip-systemd         Instala os arquivos sem chamar systemctl --user
  --uninstall            Remove binários, unidade systemd e atalho do lançador
  -h, --help             Mostra esta ajuda
EOF
}

erro() {
    printf 'install.sh: %s\n' "$1" >&2
    exit 1
}

aviso() {
    printf 'install.sh: aviso: %s\n' "$1" >&2
}

normalizar_canal() {
    case "$1" in
        estavel|stable) printf 'estavel' ;;
        alfa|alpha) printf 'alfa' ;;
        *) erro "canal inválido: $1 (use estavel ou alfa)" ;;
    esac
}

validar_tag() {
    if [[ ! "$1" =~ ^v[0-9]+\.[0-9]+\.[0-9]+(-[0-9A-Za-z.-]+)?$ ]]; then
        erro "tag de versão inválida: $1"
    fi
}

while (($# > 0)); do
    case "$1" in
        --version)
            VERSAO_SOLICITADA="${2:-}"
            shift 2
            ;;
        --channel)
            CANAL=$(normalizar_canal "${2:-}")
            shift 2
            ;;
        --repo)
            REPO_PADRAO="${2:-}"
            shift 2
            ;;
        --base-url)
            BASE_URL="${2:-}"
            shift 2
            ;;
        --archive)
            ARCHIVE_LOCAL="${2:-}"
            shift 2
            ;;
        --checksum)
            CHECKSUM_LOCAL="${2:-}"
            shift 2
            ;;
        --skip-systemd)
            SKIP_SYSTEMD=1
            shift
            ;;
        --uninstall)
            UNINSTALL=1
            shift
            ;;
        -h|--help)
            uso
            exit 0
            ;;
        *)
            erro "opção desconhecida: $1"
            ;;
    esac
done

HOME_DIR="${HOME:-}"
if [[ -z "$HOME_DIR" || "${HOME_DIR:0:1}" != "/" ]]; then
    erro "HOME ausente ou não absoluto"
fi

CONFIG_HOME="${XDG_CONFIG_HOME:-$HOME_DIR/.config}"
DATA_HOME="${XDG_DATA_HOME:-$HOME_DIR/.local/share}"
STATE_HOME="${XDG_STATE_HOME:-$HOME_DIR/.local/state}"

BIN_DIR="${AGI_BIN_DIR:-$HOME_DIR/.local/bin}"
SYSTEMD_USER_DIR="${AGI_SYSTEMD_USER_DIR:-$CONFIG_HOME/systemd/user}"
DESKTOP_DIR="$DATA_HOME/applications"
ICON_DIR="$DATA_HOME/icons/hicolor/scalable/apps"
AGI_CONFIG_DIR="$CONFIG_HOME/agi"
AGI_STATE_DIR="$STATE_HOME/agi"

systemd_disponivel() {
    command -v systemctl >/dev/null 2>&1 && systemctl --user show-environment >/dev/null 2>&1
}

if ((UNINSTALL)); then
    if ((!SKIP_SYSTEMD)) && systemd_disponivel; then
        systemctl --user disable --now agi-daemon.service >/dev/null 2>&1 || true
        systemctl --user daemon-reload >/dev/null 2>&1 || true
    fi
    rm -f \
        "$BIN_DIR/agi-daemon" \
        "$BIN_DIR/agi-ui" \
        "$BIN_DIR/agi" \
        "$SYSTEMD_USER_DIR/agi-daemon.service" \
        "$DESKTOP_DIR/AGI.desktop" \
        "$ICON_DIR/agi.svg" \
        "$AGI_STATE_DIR/versao-instalada.json"
    if command -v update-desktop-database >/dev/null 2>&1; then
        update-desktop-database "$DESKTOP_DIR" >/dev/null 2>&1 || true
    fi
    printf 'AGI desinstalado. O histórico em %s/diario.sqlite3 foi preservado.\n' "$AGI_STATE_DIR"
    exit 0
fi

OS=$(uname -s)
ARCH=$(uname -m)
if [[ "$OS" != "Linux" || "$ARCH" != "x86_64" ]]; then
    erro "sistema não suportado: $OS/$ARCH (requer Linux x86_64)"
fi

for cmd in tar sha256sum install mktemp mv awk sed; do
    command -v "$cmd" >/dev/null 2>&1 || erro "ferramenta obrigatória ausente: $cmd"
done

if [[ ! "$REPO_PADRAO" =~ ^[A-Za-z0-9._-]+/[A-Za-z0-9._-]+$ ]]; then
    erro "repositório inválido: $REPO_PADRAO"
fi

if [[ -n "$BASE_URL" ]]; then
    BASE_URL="${BASE_URL%/}"
    if [[ ! "$BASE_URL" =~ ^https:// && ! "$BASE_URL" =~ ^http://(127\.0\.0\.1|localhost)(:[0-9]+)?(/.*)?$ ]]; then
        erro "URL base não segura recusada (somente HTTPS ou loopback HTTP local): $BASE_URL"
    fi
fi

baixar() {
    local url="$1"
    local destino="$2"
    command -v curl >/dev/null 2>&1 || erro "curl é necessário para baixar releases"
    if [[ "$url" =~ ^http://(127\.0\.0\.1|localhost)(:[0-9]+)?/ ]]; then
        curl -fsSL --max-redirs 5 --connect-timeout 15 --max-time 180 -o "$destino" "$url"
    elif [[ "$url" =~ ^https:// ]]; then
        curl --proto '=https' --tlsv1.2 -fsSL --max-redirs 5 --connect-timeout 15 --max-time 180 -o "$destino" "$url"
    else
        erro "protocolo de URL recusado: $url"
    fi
}

resolver_url_efetiva() {
    local url="$1"
    command -v curl >/dev/null 2>&1 || erro "curl é necessário para resolver a versão"
    curl --proto '=https' --tlsv1.2 -fsSL -o /dev/null -w '%{url_effective}' "$url"
}

selecionar_tag_de_json() {
    local arquivo_json="$1"
    local canal="$2"
    if command -v python3 >/dev/null 2>&1; then
        python3 - "$arquivo_json" "$canal" <<'PY'
import json, re, sys

dados = json.load(open(sys.argv[1], encoding="utf-8"))
canal = sys.argv[2]
if isinstance(dados, dict):
    dados = [dados]

def chave_semver(tag):
    m = re.match(r"^v(\d+)\.(\d+)\.(\d+)(?:-([0-9A-Za-z.-]+))?$", tag)
    if not m:
        return None
    base = (int(m.group(1)), int(m.group(2)), int(m.group(3)))
    pre = m.group(4)
    if pre is None:
        return (base, 1, ())
    partes = []
    for p in pre.split("."):
        partes.append((0, int(p), "") if p.isdigit() else (1, 0, p))
    return (base, 0, tuple(partes))

candidatos = []
for rel in dados:
    if rel.get("draft"):
        continue
    tag = rel.get("tag_name") or ""
    sem = chave_semver(tag)
    if sem is None:
        continue
    e_pre = bool(rel.get("prerelease")) or ("-" in tag)
    if canal == "estavel" and e_pre:
        continue
    candidatos.append((sem, tag))

if not candidatos:
    sys.exit(1)

candidatos.sort(key=lambda item: item[0], reverse=True)
print(candidatos[0][1])
PY
        return $?
    fi

    if command -v jq >/dev/null 2>&1; then
        if [[ "$canal" == "estavel" ]]; then
            jq -r '
              (if type == "object" then [.] else . end)
              | map(select((.draft | not) and (.prerelease | not) and (.tag_name | test("^v[0-9]+\\.[0-9]+\\.[0-9]+$"))))
              | .[0].tag_name // empty
            ' "$arquivo_json"
        else
            jq -r '
              (if type == "object" then [.] else . end)
              | map(select((.draft | not) and (.tag_name | test("^v[0-9]+\\.[0-9]+\\.[0-9]+(-[0-9A-Za-z.-]+)?$"))))
              | .[0].tag_name // empty
            ' "$arquivo_json"
        fi
        return $?
    fi

    erro "python3 ou jq é necessário para analisar releases do canal $canal"
}

TMP_DIR=$(mktemp -d)
cleanup() {
    rm -rf "$TMP_DIR"
}
trap cleanup EXIT

TAG=""
ARCHIVE_PATH=""
CHECKSUM_PATH=""
ARCHIVE_ESPERADO=""

if [[ -n "$ARCHIVE_LOCAL" ]]; then
    [[ -f "$ARCHIVE_LOCAL" ]] || erro "pacote não encontrado: $ARCHIVE_LOCAL"
    ARCHIVE_PATH="$ARCHIVE_LOCAL"
    ARCHIVE_ESPERADO=$(basename -- "$ARCHIVE_PATH")
    if [[ -n "$CHECKSUM_LOCAL" ]]; then
        CHECKSUM_PATH="$CHECKSUM_LOCAL"
    elif [[ -f "${ARCHIVE_LOCAL}.sha256" ]]; then
        CHECKSUM_PATH="${ARCHIVE_LOCAL}.sha256"
    else
        erro "arquivo .sha256 obrigatório não encontrado (informe com --checksum)"
    fi
    [[ -f "$CHECKSUM_PATH" ]] || erro "checksum não encontrado: $CHECKSUM_PATH"

    if [[ -n "$VERSAO_SOLICITADA" ]]; then
        validar_tag "$VERSAO_SOLICITADA"
        TAG="$VERSAO_SOLICITADA"
    elif [[ "$ARCHIVE_ESPERADO" =~ ^agi-(v[0-9]+\.[0-9]+\.[0-9]+(-[0-9A-Za-z.-]+)?)-linux-x86_64\.tar\.gz$ ]]; then
        TAG="${BASH_REMATCH[1]}"
    fi
else
    if [[ -n "$VERSAO_SOLICITADA" ]]; then
        validar_tag "$VERSAO_SOLICITADA"
        TAG="$VERSAO_SOLICITADA"
    elif [[ -n "$BASE_URL" ]]; then
        RELEASES_JSON="$TMP_DIR/releases.json"
        baixar "$BASE_URL/releases.json" "$RELEASES_JSON"
        TAG=$(selecionar_tag_de_json "$RELEASES_JSON" "$CANAL") || erro "nenhum release válido encontrado no canal $CANAL"
    elif [[ "$CANAL" == "estavel" ]]; then
        DESTINO=$(resolver_url_efetiva "https://github.com/$REPO_PADRAO/releases/latest")
        TAG="${DESTINO##*/}"
    else
        RELEASES_JSON="$TMP_DIR/releases.json"
        baixar "https://api.github.com/repos/$REPO_PADRAO/releases?per_page=30" "$RELEASES_JSON"
        TAG=$(selecionar_tag_de_json "$RELEASES_JSON" "$CANAL") || erro "nenhum release válido encontrado no canal $CANAL"
    fi

    validar_tag "$TAG"
    ARCHIVE_ESPERADO="agi-${TAG}-linux-x86_64.tar.gz"
    ARCHIVE_PATH="$TMP_DIR/$ARCHIVE_ESPERADO"
    CHECKSUM_PATH="$TMP_DIR/${ARCHIVE_ESPERADO}.sha256"

    if [[ -n "$BASE_URL" ]]; then
        URL_ARCHIVE="$BASE_URL/$ARCHIVE_ESPERADO"
        URL_CHECKSUM="$BASE_URL/${ARCHIVE_ESPERADO}.sha256"
    else
        URL_ARCHIVE="https://github.com/$REPO_PADRAO/releases/download/$TAG/$ARCHIVE_ESPERADO"
        URL_CHECKSUM="https://github.com/$REPO_PADRAO/releases/download/$TAG/${ARCHIVE_ESPERADO}.sha256"
    fi

    baixar "$URL_CHECKSUM" "$CHECKSUM_PATH"
    baixar "$URL_ARCHIVE" "$ARCHIVE_PATH"
fi

PRIMEIRA_LINHA=$(head -n 1 "$CHECKSUM_PATH" | tr -d '\r')
if [[ ! "$PRIMEIRA_LINHA" =~ ^([0-9a-fA-F]{64})[[:space:]]+\*?(.+)$ ]]; then
    erro "formato de arquivo .sha256 inválido em $CHECKSUM_PATH"
fi
HASH_ESPERADO=$(printf '%s' "${BASH_REMATCH[1]}" | tr '[:upper:]' '[:lower:]')
ARQUIVO_NO_SHA="${BASH_REMATCH[2]}"
ARQUIVO_NO_SHA="${ARQUIVO_NO_SHA#./}"
if [[ "$(basename -- "$ARQUIVO_NO_SHA")" != "$ARCHIVE_ESPERADO" ]]; then
    erro "nome no .sha256 ($ARQUIVO_NO_SHA) diverge do pacote esperado ($ARCHIVE_ESPERADO)"
fi

HASH_REAL=$(sha256sum "$ARCHIVE_PATH" | awk '{print tolower($1)}')
if [[ "$HASH_REAL" != "$HASH_ESPERADO" ]]; then
    erro "falha na verificação SHA-256: esperado $HASH_ESPERADO, obtido $HASH_REAL"
fi

# Inspeciona todas as entradas antes de extrair (bloqueia symlinks, paths absolutos, .. e extras).
while IFS= read -r linha_tar; do
    tipo="${linha_tar:0:1}"
    if [[ "$tipo" != "-" && "$tipo" != "d" ]]; then
        erro "entrada não permitida no pacote tar (tipo '$tipo'): $linha_tar"
    fi
done < <(tar -tvzf "$ARCHIVE_PATH")

ENCONTRADOS=()
while IFS= read -r entrada; do
    norm="${entrada#./}"
    norm="${norm%/}"
    if [[ -z "$norm" || "$norm" == "." ]]; then
        continue
    fi
    if [[ "${entrada:0:1}" == "/" || "$norm" == *".."* || "$norm" == *"/"* ]]; then
        erro "caminho não permitido no pacote: $entrada"
    fi
    case "$norm" in
        agi-daemon|agi-ui|agi|agi-daemon.service|AGI.desktop|agi.svg|manifest.json)
            ENCONTRADOS+=("$norm")
            ;;
        *)
            erro "arquivo inesperado no pacote: $norm"
            ;;
    esac
done < <(tar -tzf "$ARCHIVE_PATH")

for obrigatorio in agi-daemon agi-ui agi agi-daemon.service AGI.desktop agi.svg; do
    achou=0
    for item in "${ENCONTRADOS[@]}"; do
        if [[ "$item" == "$obrigatorio" ]]; then
            achou=1
            break
        fi
    done
    ((achou)) || erro "arquivo obrigatório ausente no pacote: $obrigatorio"
done

EXTRACT_DIR="$TMP_DIR/extraido"
mkdir -p "$EXTRACT_DIR"
tar --no-same-owner --no-same-permissions -xzf "$ARCHIVE_PATH" -C "$EXTRACT_DIR"

if [[ -z "$TAG" ]]; then
    if VER_SAIDA=$("$EXTRACT_DIR/agi" versao 2>/dev/null || true); then
        if [[ "$VER_SAIDA" =~ ([0-9]+\.[0-9]+\.[0-9]+(-[0-9A-Za-z.-]+)?) ]]; then
            TAG="v${BASH_REMATCH[1]}"
        fi
    fi
    TAG="${TAG:-v0.1.0}"
fi
VERSAO_SEMVER="${TAG#v}"

install -d -m 0755 "$BIN_DIR" "$SYSTEMD_USER_DIR" "$DESKTOP_DIR" "$ICON_DIR"
install -d -m 0700 "$AGI_CONFIG_DIR" "$AGI_STATE_DIR"

instalar_atomico() {
    local origem="$1"
    local destino="$2"
    local modo="$3"
    local dir_destino
    dir_destino=$(dirname -- "$destino")
    local temp
    temp=$(mktemp "$dir_destino/.agi-inst.XXXXXX")
    cp "$origem" "$temp"
    chmod "$modo" "$temp"
    mv -f "$temp" "$destino"
}

instalar_atomico "$EXTRACT_DIR/agi-daemon" "$BIN_DIR/agi-daemon" 0755
instalar_atomico "$EXTRACT_DIR/agi-ui" "$BIN_DIR/agi-ui" 0755
instalar_atomico "$EXTRACT_DIR/agi" "$BIN_DIR/agi" 0755

SERVICE_STAGED="$TMP_DIR/agi-daemon.service"
if [[ "$BIN_DIR" == "$HOME_DIR/.local/bin" ]]; then
    cp "$EXTRACT_DIR/agi-daemon.service" "$SERVICE_STAGED"
else
    awk -v exec_line="ExecStart=$BIN_DIR/agi-daemon" '
        /^ExecStart=/ { print exec_line; next }
        { print }
    ' "$EXTRACT_DIR/agi-daemon.service" > "$SERVICE_STAGED"
fi
instalar_atomico "$SERVICE_STAGED" "$SYSTEMD_USER_DIR/agi-daemon.service" 0644

BIN_UI_ESCAPADO="${BIN_DIR// /\\s}/agi-ui"
DESKTOP_STAGED="$TMP_DIR/AGI.desktop"
awk -v exec_line="Exec=$BIN_UI_ESCAPADO" -v try_line="TryExec=$BIN_UI_ESCAPADO" '
    /^Exec=/ { print exec_line; next }
    /^TryExec=/ { print try_line; next }
    { print }
' "$EXTRACT_DIR/AGI.desktop" > "$DESKTOP_STAGED"
instalar_atomico "$DESKTOP_STAGED" "$DESKTOP_DIR/AGI.desktop" 0644

instalar_atomico "$EXTRACT_DIR/agi.svg" "$ICON_DIR/agi.svg" 0644

if command -v update-desktop-database >/dev/null 2>&1; then
    update-desktop-database "$DESKTOP_DIR" >/dev/null 2>&1 || true
fi
if command -v gtk-update-icon-cache >/dev/null 2>&1; then
    gtk-update-icon-cache -f -t "$DATA_HOME/icons/hicolor" >/dev/null 2>&1 || true
fi

if [[ ! -f "$AGI_CONFIG_DIR/atualizacao.json" ]]; then
    CONFIG_STAGED="$TMP_DIR/atualizacao.json"
    printf '{\n  "canal": "%s",\n  "repositorio": "%s"\n}\n' "$CANAL" "$REPO_PADRAO" > "$CONFIG_STAGED"
    instalar_atomico "$CONFIG_STAGED" "$AGI_CONFIG_DIR/atualizacao.json" 0600
fi

AGORA_UTC=$(date -u +"%Y-%m-%dT%H:%M:%SZ")
VERSAO_STAGED="$TMP_DIR/versao-instalada.json"
cat > "$VERSAO_STAGED" <<EOF
{
  "versao": "$VERSAO_SEMVER",
  "tag": "$TAG",
  "canal": "$CANAL",
  "sha256": "$HASH_REAL",
  "instalado_em": "$AGORA_UTC"
}
EOF
instalar_atomico "$VERSAO_STAGED" "$AGI_STATE_DIR/versao-instalada.json" 0600

if ((!SKIP_SYSTEMD)); then
    if systemd_disponivel; then
        systemctl --user daemon-reload
        if systemctl --user is-active --quiet agi-daemon.service; then
            systemctl --user enable agi-daemon.service >/dev/null 2>&1 || true
            systemctl --user restart agi-daemon.service
        else
            systemctl --user enable --now agi-daemon.service
        fi
    else
        aviso "barramento systemd --user indisponível nesta sessão; habilite manualmente com:"
        aviso "  systemctl --user daemon-reload && systemctl --user enable --now agi-daemon.service"
    fi
fi

case ":${PATH:-}:" in
    *":$BIN_DIR:"*) ;;
    *)
        aviso "$BIN_DIR não está no seu PATH atual; adicione-o ao shell para rodar 'agi' e 'agi-ui'"
        ;;
esac

printf 'AGI %s instalado com sucesso em %s (canal: %s).\n' "$TAG" "$BIN_DIR" "$CANAL"
