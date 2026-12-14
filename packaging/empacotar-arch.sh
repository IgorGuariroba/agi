#!/usr/bin/env bash
# Usa o tarball desta execução antes de existir uma release no GitHub.
set -euo pipefail
cd "$(dirname "$0")/.."
tag=${1:?informe a tag da release}
if [[ ! "$tag" =~ ^v[0-9]+\.[0-9]+\.[0-9]+(-[0-9A-Za-z.-]+)?$ ]]; then
    echo "Tag inválida: $tag" >&2
    exit 2
fi
versao=${tag#v}
pkgver=${versao/-/}
arquivo="agi-$tag-linux-x86_64.tar.gz"
(cd dist && sha256sum --check "$arquivo.sha256")
trabalho=$(mktemp -d)
trap 'rm -rf "$trabalho"' EXIT
cp "dist/$arquivo" LICENSE "$trabalho/"
# Mantém dependências e package() da receita do AUR. Substitui apenas os
# metadados da versão publicada pelos do artefato local.
sed -e "s/^pkgver=.*/pkgver=$pkgver/" -e 's/^pkgrel=.*/pkgrel=1/' \
    -e '/^_tag=/,/^$/d' packaging/aur/agi-bin/PKGBUILD > "$trabalho/PKGBUILD"
(
    cd "$trabalho"
    printf '\nsource=(%s LICENSE)\n' "$arquivo"
    printf 'sha256sums=(%s %s)\n' "$(sha256sum "$arquivo" | cut -d' ' -f1)" \
        "$(sha256sum LICENSE | cut -d' ' -f1)"
) >> "$trabalho/PKGBUILD"

# O makepkg não precisa das dependências gráficas para copiar os binários.
docker run --rm --network none --user "$(id -u):$(id -g)" \
    -e HOME=/tmp -v "$trabalho:/build" -w /build \
    archlinux:base-devel@sha256:4ae23828f35c51930f5c86bb48832100e371907cd9762bd1a1ff5dcee6dae062 \
    makepkg --nodeps
pacote="agi-bin-$pkgver-1-x86_64.pkg.tar.zst"
# Antes de atestar, confira se o makepkg preservou os três ELFs auditáveis.
for caminho in usr/bin/agi-daemon usr/lib/agi/agi-ui usr/lib/agi/agi; do
    tar --zstd -xOf "$trabalho/$pacote" "$caminho" | cmp - "$trabalho/src/${caminho##*/}"
done
mv "$trabalho/$pacote" dist/
(cd dist && sha256sum "$pacote" > "$pacote.sha256")
