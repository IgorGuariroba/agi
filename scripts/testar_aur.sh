#!/usr/bin/env bash
# Requer Arch Linux com base-devel, bubblewrap e desktop-file-utils.
set -euo pipefail

cd "$(dirname "$0")/../packaging/aur/agi-bin"
diff -u .SRCINFO <(makepkg --printsrcinfo)
temporario=$(mktemp -d)
trap 'rm -rf "$temporario"' EXIT
cmp ../../../LICENSE LICENSE
cp PKGBUILD LICENSE "$temporario/"
cd "$temporario"
export PKGDEST="$temporario" BUILDDIR="$temporario"
makepkg --cleanbuild
mkdir raiz
bsdtar -xf "$(makepkg --packagelist)" -C raiz
cmp LICENSE raiz/usr/share/licenses/agi-bin/LICENSE
desktop-file-validate raiz/usr/share/applications/AGI.desktop
test -s raiz/usr/share/icons/hicolor/scalable/apps/agi.svg

# Sobrepõe o pacote ao /usr apenas no namespace do teste.
bwrap --ro-bind / / --overlay-src /usr --overlay-src "$PWD/raiz/usr" \
    --tmp-overlay /usr --tmpfs /tmp --setenv HOME /tmp --setenv PATH /usr/bin \
    --unsetenv XDG_CONFIG_HOME --unsetenv XDG_STATE_HOME --unsetenv XDG_DATA_HOME \
    bash -eu -c '
        systemd-analyze --user verify /usr/lib/systemd/user/agi-daemon.service
        test -x /usr/bin/agi-daemon
        test -x /usr/lib/agi/agi-ui
        agi versao
        if agi atualizar --pacote /tmp/inexistente 2>/tmp/erro; then
            exit 1
        fi
        grep -q agi-bin /tmp/erro
        AGI_RELEASES_DIR=/usr/lib/agi /usr/lib/agi/agi atualizar verificar --sem-systemd
    '
