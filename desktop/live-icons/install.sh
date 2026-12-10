#!/bin/bash
# Dynamic Calendar, Clocks and Weather Icons [Reborn]
# (desktop/live-icons/upstream.conf): installed unchanged into an image
# root, schema in the system folder (compiled by mkosi.postinst with the
# XeeonOS defaults).
#
#   install.sh <checkout> <image root>
set -euo pipefail
uuid=dynamic-calendar-and-clocks-icons-reborn@thecalamityjoe87.github.com
src=$1/$uuid
root=$2
test -f "$src/metadata.json"
dest=$root/usr/share/gnome-shell/extensions/$uuid
rm -rf "$dest"
mkdir -p "$dest" "$root/usr/share/glib-2.0/schemas"
cp -r "$src/." "$dest/"
cp "$dest"/schemas/*.gschema.xml "$root/usr/share/glib-2.0/schemas/"
rm -rf "$dest/schemas"
install -Dm0644 "$1/LICENSE" "$dest/LICENSE"
