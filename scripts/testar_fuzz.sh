#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
segundos=${1:-30}
[[ "$segundos" =~ ^[1-9][0-9]*$ ]] || { echo 'Duração inválida' >&2; exit 2; }
cargo +nightly-2026-12-11 check --locked --manifest-path fuzz/Cargo.toml
mkdir -p fuzz/corpus/decodificar_protocolo fuzz/corpus/roundtrip_protocolo
cargo +nightly-2026-12-11 fuzz run decodificar_protocolo \
    fuzz/corpus/decodificar_protocolo fuzz/seeds/decodificar_protocolo \
    -- -max_total_time="$segundos"
cargo +nightly-2026-12-11 fuzz run roundtrip_protocolo \
    fuzz/corpus/roundtrip_protocolo -- -max_total_time="$segundos"
