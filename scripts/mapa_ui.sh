#!/usr/bin/env bash
# Mapa da UI: um módulo por linha, com a primeira linha do seu `//!`.
set -euo pipefail
cd -- "$(dirname -- "${BASH_SOURCE[0]}")/../crates/agi-ui/src"
for f in *.rs tela/*.rs; do
    printf '%-26s %s\n' "$f" "$(grep -m1 '^//!' "$f" | sed 's|^//! *||')"
done
