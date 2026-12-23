#!/bin/bash
# XeeonOS Desktop Icons (README.md here): install it into an image root,
# system-wide: the extension in /usr/share/gnome-shell/extensions (the GNOME
# Shell part and the desktop program it starts, app/), its settings schema
# in /usr/share/glib-2.0/schemas (compiled by mkosi.postinst), its
# translations in /usr/share/locale.
#
#   install.sh <image root>
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
root=$1
uuid=desktop-icons@xeeonos.github.io
app=io.github.xeeonos.DesktopIcons
domain=xeeonos-desktop-icons

dest="$root/usr/share/gnome-shell/extensions/$uuid"
rm -rf "$dest"
mkdir -p "$dest"
cp "$here"/{metadata.json,extension.js,dingManager.js,gnomeShellOverride.js,visibleArea.js,windowTypeManager.js} "$dest/"
cp -r "$here"/{app,utils,dependencies} "$dest/"
chmod 0755 "$dest/app/adw-ding.js"

# The program's resources (icons, stylesheet, dialogs, its .desktop file).
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
cp -r "$here/data/." "$work/"
cp "$work/$app.desktop.in" "$work/$app.desktop"
glib-compile-resources --sourcedir="$work" --target="$dest/app/$app.data.gresource" \
    "$work/$app.data.gresource.xml"
install -Dm0644 "$work/$app.desktop" "$root/usr/share/applications/$app.desktop"
install -Dm0644 "$here/data/icons/$app.svg" "$root/usr/share/icons/hicolor/scalable/apps/$app.svg"

install -Dm0644 "$here/schemas/org.gnome.shell.extensions.$domain.gschema.xml" \
    "$root/usr/share/glib-2.0/schemas/org.gnome.shell.extensions.$domain.gschema.xml"

while read -r lang; do
    [ -n "$lang" ] || continue
    mkdir -p "$root/usr/share/locale/$lang/LC_MESSAGES"
    msgfmt -o "$root/usr/share/locale/$lang/LC_MESSAGES/$domain.mo" "$here/po/$lang.po"
done < "$here/po/LINGUAS"
