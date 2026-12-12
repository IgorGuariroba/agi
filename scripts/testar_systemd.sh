#!/usr/bin/env bash
# Executar na raiz do repositório, em uma sessão com systemd de usuário.
# Usa a unidade instalada com nome exclusivo e dados descartáveis.
set -euo pipefail
: "${XDG_RUNTIME_DIR:?É necessária uma sessão de usuário}"
systemctl --user show-environment >/dev/null
cargo build --locked --workspace --bins

base=$(mktemp -d /tmp/agi-systemd.XXXXXXXXXXXX)
unidade="${base##*/}.service"
destino="$XDG_RUNTIME_DIR/systemd/user/$unidade"
limpar() {
    if [[ -L "$destino" && $(readlink "$destino") == "$base/$unidade" ]]; then
        if ! systemctl --user stop "$unidade" ||
            [[ $(systemctl --user show "$unidade" --property=ActiveState --value) != inactive ]]; then
            printf 'Parada de %s não confirmada. Dados preservados em %s.\n' "$unidade" "$base" >&2
            return 1
        fi
        rm -- "$destino"
        systemctl --user daemon-reload
    fi
    rm -rf -- "$base"
}
trap limpar EXIT
mkdir -p "$base"/{bin,home,run} "$(dirname "$destino")"
for binario in agi agi-ui agi-daemon; do
    strip -o "$base/bin/$binario" "${CARGO_TARGET_DIR:-target}/debug/$binario"
done
versao=v0.1.0-alfa.1
bash packaging/empacotar.sh --tag "$versao" --bin-dir "$base/bin" --out-dir "$base/pkg"
env -i PATH="$PATH" HOME="$base/home" AGI_BIN_DIR="$base/installed" \
    bash "$base/pkg/install.sh" --archive "$base"/pkg/*.tar.gz \
    --checksum "$base"/pkg/*.tar.gz.sha256 --skip-systemd --version "$versao" --channel alfa
cp "$base/home/.config/systemd/user/agi-daemon.service" "$base/$unidade"
cat >>"$base/$unidade" <<UNIT

[Service]
Environment=HOME=$base/home XDG_RUNTIME_DIR=$base/run XDG_STATE_HOME=$base/state AGI_PROJETO=$base/home
UNIT
ln -sT "$base/$unidade" "$destino"
systemctl --user daemon-reload
systemctl --user start "$unidade"
socket="$base/run/agi/daemon.sock"
for tentativa in {1..100}; do
    [[ -S "$socket" && -f "$base/state/agi/diario.sqlite3" ]] && break
    sleep 0.1
done
systemctl --user is-active "$unidade"
test -S "$socket"
test -f "$base/state/agi/diario.sqlite3"
desktop-file-validate "$base/home/.local/share/applications/AGI.desktop"
systemctl --user stop "$unidade"
test ! -S "$socket"
echo 'Unidade instalada, iniciada e encerrada com sucesso.'
