#!/bin/bash
# XeeonOS Dock (README.md here): build it (stylesheet with sassc,
# translations) and install it into an image root, system-wide: the
# extension in /usr/share/gnome-shell/extensions, its settings schema in
# /usr/share/glib-2.0/schemas (compiled by mkosi.postinst), its translations
# in /usr/share/locale.
#
#   install.sh <image root>
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
root=$1
uuid=xeeonos-dock@xeeonos.github.io
schema=org.gnome.shell.extensions.xeeonos-dock

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
cp -r "$here/." "$work/"
cd "$work"
make _build SASS=sassc VERSION="$(python3 -c 'import json; print(json.load(open("metadata.json"))["version"])')"

dest="$root/usr/share/gnome-shell/extensions/$uuid"
rm -rf "$dest"
mkdir -p "$dest" "$root/usr/share/glib-2.0/schemas" "$root/usr/share/locale"
cp -r _build/. "$dest/"
cp "_build/schemas/$schema.gschema.xml" "$root/usr/share/glib-2.0/schemas/"
rm -rf "$dest/schemas"
cp -r _build/locale/. "$root/usr/share/locale/"
rm -rf "$dest/locale"
