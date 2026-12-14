#!/usr/bin/env bash
# Cada execução precisa passar. Nenhuma repetição mascara uma falha anterior.
set -euo pipefail
cd "$(dirname "$0")/.."
for rodada in {1..5}; do
    echo "Concorrência $rodada/5"
    # Os testes de diário fazem fork em paralelo com a reabertura dos locks.
    cargo test --locked -p agi-daemon --test diario --test publicador --test ouvinte -- --test-threads=4
    cargo test --locked -p agi-daemon --test turnos chamada_recriada_no_resume
    cargo test --locked -p agi-atualizacao --test atualizacao_segura cancelar_espera_grafica
done
