#!/usr/bin/env bash
set -euo pipefail

uso() {
    cat <<'EOF'
Uso: empacotar.sh --tag <vX.Y.Z> --bin-dir <dir> --out-dir <dir>

Gera o pacote .tar.gz, o arquivo .sha256 e copia o install.sh para <out-dir>.
EOF
}

TAG=""
BIN_DIR=""
OUT_DIR=""

while (($# > 0)); do
    case "$1" in
        --tag)
            TAG="${2:-}"
            shift 2
            ;;
        --bin-dir)
            BIN_DIR="${2:-}"
            shift 2
            ;;
        --out-dir)
            OUT_DIR="${2:-}"
            shift 2
            ;;
        -h|--help)
            uso
            exit 0
            ;;
        *)
            printf 'Argumento desconhecido: %s\n' "$1" >&2
            uso >&2
            exit 2
            ;;
    esac
done

if [[ -z "$TAG" || -z "$BIN_DIR" || -z "$OUT_DIR" ]]; then
    uso >&2
    exit 2
fi

if [[ ! "$TAG" =~ ^v[0-9]+\.[0-9]+\.[0-9]+(-[0-9A-Za-z.-]+)?$ ]]; then
    printf 'Tag inválida: %s (esperado vX.Y.Z ou vX.Y.Z-alfa.1)\n' "$TAG" >&2
    exit 2
fi

SCRIPT_DIR=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)
REPO_DIR=$(cd -- "$SCRIPT_DIR/.." && pwd)

for bin in agi-daemon agi-ui agi; do
    if [[ ! -x "$BIN_DIR/$bin" ]]; then
        printf 'Binário ausente ou sem permissão de execução: %s\n' "$BIN_DIR/$bin" >&2
        exit 1
    fi
done

for arq in \
    "$REPO_DIR/packaging/agi-daemon.service" \
    "$REPO_DIR/packaging/AGI.desktop" \
    "$REPO_DIR/packaging/install.sh" \
    "$REPO_DIR/assets/icon.svg"
do
    if [[ ! -f "$arq" ]]; then
        printf 'Arquivo de empacotamento ausente: %s\n' "$arq" >&2
        exit 1
    fi
done

STAGING_DIR=$(mktemp -d)
cleanup() {
    rm -rf "$STAGING_DIR"
}
trap cleanup EXIT

install -m 0755 "$BIN_DIR/agi-daemon" "$STAGING_DIR/agi-daemon"
install -m 0755 "$BIN_DIR/agi-ui" "$STAGING_DIR/agi-ui"
install -m 0755 "$BIN_DIR/agi" "$STAGING_DIR/agi"
install -m 0644 "$REPO_DIR/packaging/agi-daemon.service" "$STAGING_DIR/agi-daemon.service"
install -m 0644 "$REPO_DIR/packaging/AGI.desktop" "$STAGING_DIR/AGI.desktop"
install -m 0644 "$REPO_DIR/assets/icon.svg" "$STAGING_DIR/agi.svg"

mkdir -p "$OUT_DIR"
PACOTE_NOME="agi-${TAG}-linux-x86_64.tar.gz"
PACOTE_CAMINHO="$OUT_DIR/$PACOTE_NOME"

tar --owner=0 --group=0 --numeric-owner \
    -C "$STAGING_DIR" \
    -czf "$PACOTE_CAMINHO" \
    agi-daemon agi-ui agi agi-daemon.service AGI.desktop agi.svg

install -m 0755 "$REPO_DIR/packaging/install.sh" "$OUT_DIR/install.sh"

(
    cd "$OUT_DIR"
    sha256sum "$PACOTE_NOME" > "${PACOTE_NOME}.sha256"
    sha256sum "install.sh" > "install.sh.sha256"
)

printf 'Pacote gerado: %s\n' "$PACOTE_CAMINHO"
printf 'Checksum gerado: %s.sha256\n' "$PACOTE_CAMINHO"
printf 'Instalador copiado: %s/install.sh\n' "$OUT_DIR"
