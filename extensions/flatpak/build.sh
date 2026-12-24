#!/bin/bash
# Build step of the extension flatpak (run by tools/ext/mkext-install.sh in
# its Arch container): xdg-native-messaging-proxy, which Arch does not
# package. It lets a browser installed from Flathub reach the "native
# messaging" helpers of applications outside its sandbox, such as the
# browser extension of KeePassXC (docs/flatpak.md, "Browser connectors").
#
# Source: https://github.com/flatpak/xdg-native-messaging-proxy, release
# 0.1.0, by the Flatpak project,
# LGPL-2.0-or-later (its COPYING is installed with it). Built unchanged.
#
# Usage: build.sh <extension tree> <Arch snapshot>
set -euo pipefail
root=${1:?tree missing}
version=0.1.0
commit=6ed8dc156702494471e7dab4c03b9bdbe48d4573
sha256=c61c3eab1059fb9734ec57d1936378f681e09821ea0ac7aa43eb9c0faddcac7c

# Build tools, in the container only (the runtime libraries, libdex and
# json-glib, are in the extension's Packages).
pacman --config /tmp/pacman.conf --cachedir /cache --noconfirm --needed -Syuu \
    gcc meson pkgconf glib2 glib2-devel libdex json-glib >/dev/null

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
curl -fsSL -o "$work/src.tar.gz" \
    "https://codeload.github.com/flatpak/xdg-native-messaging-proxy/tar.gz/$commit"
echo "$sha256  $work/src.tar.gz" | sha256sum -c --quiet
tar -xzf "$work/src.tar.gz" -C "$work"
src=$work/xdg-native-messaging-proxy-$commit
# The tests need pytest and a session bus: not run here (the CI tries the
# proxy in the system instead, tools/ci/included-extensions.sh).
sed -i "s/^subdir('tests')$//" "$src/meson.build"
meson setup "$work/build" "$src" --prefix=/usr --libexecdir=lib --buildtype=release >/dev/null
meson compile -C "$work/build" >/dev/null
DESTDIR=$root meson install -C "$work/build" --no-rebuild >/dev/null
install -Dm0644 "$src/COPYING" "$root/usr/share/licenses/xdg-native-messaging-proxy/COPYING"
test -x "$root/usr/lib/xdg-native-messaging-proxy"
echo "xdg-native-messaging-proxy $version"
