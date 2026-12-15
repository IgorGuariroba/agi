#!/usr/bin/env bash
# Espelha localmente as verificações do CI (rust, seguranca e qualidade).
set -euo pipefail

raiz="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$raiz"
# Temporários de testes e builds em disco: o /tmp (tmpfs) tem cota e estoura com testes de UI.
export TMPDIR="${AGI_TMPDIR:-$HOME/.cache/agi-testes}"
mkdir -p "$TMPDIR"

echo "==> Formatação e lints Rust"
cargo fmt --all --check
cargo fmt --manifest-path fuzz/Cargo.toml --check
cargo clippy --locked --workspace --all-targets --all-features -- -D warnings
cargo clippy --locked --manifest-path fuzz/Cargo.toml --all-targets -- -D warnings

echo "==> Testes Rust e doctests"
if command -v cargo-nextest >/dev/null 2>&1; then
    cargo nextest run --locked --workspace
else
    cargo test --locked --workspace
fi
cargo test --locked --doc --workspace

bash scripts/testar_concorrencia.sh
if command -v cargo-fuzz >/dev/null 2>&1; then
    bash scripts/testar_fuzz.sh
else
    echo "Aviso: cargo-fuzz ausente. A execução dos dois alvos fica para o CI."
fi
python3 -m unittest scripts/verificar_desempenho.py
python3 scripts/verificar_desempenho.py "${AGI_BASE_BENCH:-HEAD}"

echo "==> Documentação sem avisos"
RUSTDOCFLAGS="-D warnings" cargo doc --locked --no-deps --workspace

echo "==> Scripts Python e roadmap"
python3 scripts/verificar_roadmap.py
python_paridade=python3
if [[ -x target/paridade/python/bin/python3 ]]; then
    python_paridade=target/paridade/python/bin/python3
fi
"$python_paridade" scripts/verificar_paridade.py
"$python_paridade" -m unittest scripts/test_paridade.py
bash scripts/testar_checks_release.sh
python3 -m unittest scripts/proxima_versao.py scripts/ui_wayland.py

echo "==> Qualidade e segurança"
cargo shear
typos
if command -v taplo >/dev/null 2>&1; then
    taplo fmt --check
fi
if command -v actionlint >/dev/null 2>&1; then
    actionlint -color
fi
if command -v zizmor >/dev/null 2>&1; then
    zizmor .github/workflows
fi
if command -v markdownlint-cli2 >/dev/null 2>&1; then
    markdownlint-cli2
fi
if command -v lychee >/dev/null 2>&1; then
    lychee --offline --no-progress --include-fragments --exclude-path "(^|/)target/paridade/" '**/*.md'
fi

echo "==> Cobertura de linhas (mínimo 80%)"
if command -v cargo-llvm-cov >/dev/null 2>&1; then
    if command -v cargo-nextest >/dev/null 2>&1; then
        cargo llvm-cov nextest --locked --workspace \
            --ignore-filename-regex '(^|/)src/main\.rs$' \
            --summary-only --fail-under-lines 80
    else
        cargo llvm-cov --locked --workspace \
            --ignore-filename-regex '(^|/)src/main\.rs$' \
            --summary-only --fail-under-lines 80
    fi
else
    echo "Aviso: cargo-llvm-cov não instalado; cobertura de 80% será verificada no CI."
    echo "Para ativar localmente: cargo install cargo-llvm-cov && rustup component add llvm-tools-preview"
fi
