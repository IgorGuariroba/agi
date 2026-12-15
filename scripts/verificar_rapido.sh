#!/usr/bin/env bash
# Verificação rápida durante a implementação: só o que mudou desde a master.
# Antes do PR, rode a completa: scripts/verificar_ci.sh.
set -euo pipefail
cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.."
# Temporários de testes e builds em disco: o /tmp (tmpfs) tem cota e estoura com testes de UI.
export TMPDIR="${AGI_TMPDIR:-$HOME/.cache/agi-testes}"
mkdir -p "$TMPDIR"
base="$(git merge-base HEAD master)"
mudados="$( { git diff --name-only "$base"; git ls-files --others --exclude-standard; } | sort -u)"

cargo fmt --all --check
for crate in $(grep -o '^crates/[^/]*' <<<"$mudados" | sort -u); do
    echo "==> clippy $crate"
    cargo clippy --locked -p "$(basename "$crate")" --all-targets --all-features -- -D warnings
done
mds="$(grep '\.md$' <<<"$mudados" | while read -r f; do [[ -f $f ]] && echo "$f"; done || true)"
if [[ -n $mds ]] && command -v markdownlint-cli2 >/dev/null 2>&1; then
    echo "==> markdownlint"
    # shellcheck disable=SC2086
    markdownlint-cli2 $mds
fi
if grep -q '^docs/paridade/\|^scripts/.*paridade' <<<"$mudados"; then
    echo "==> paridade"
    py=python3; [[ -x target/paridade/python/bin/python3 ]] && py=target/paridade/python/bin/python3
    "$py" scripts/verificar_paridade.py
fi
echo "ok"
