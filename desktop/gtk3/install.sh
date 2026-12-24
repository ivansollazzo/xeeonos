#!/bin/bash
# The GTK 3 theme (README.md): install.sh <root>. Made from adw-gtk3 (Arch
# package adw-gtk-theme, installed only while the image is built) and the
# XeeonOS colours, into <root>/usr/share/themes:
#   XeeonOS                   adw-gtk3 with the colours, light and dark
#   XeeonOS-<accent>[-dark]   the same with one of GNOME's accent colours
# XeeonOS Shell picks the one for the user's settings.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
themes=$1/usr/share/themes
upstream=/usr/share/themes/adw-gtk3
base=$themes/XeeonOS/gtk-3.0

# GNOME's accent colours, as in libadwaita
# (https://gitlab.gnome.org/GNOME/libadwaita, adw-accent-color.c).
accents=(blue=#3584e4 teal=#2190a4 green=#3a944a yellow=#c88800
    orange=#ed5b00 red=#e62d42 pink=#d56199 purple=#9141ac slate=#6f8396)

index() { # index <theme>: what GNOME's tools read about it
    printf '[X-GNOME-Metatheme]\nName=%s\nType=X-GNOME-Metatheme\nComment=%s\nEncoding=UTF-8\nGtkTheme=%s\n' \
        "$1" "XeeonOS colours on adw-gtk3 (github.com/lassekongo83/adw-gtk3, LGPL-2.1)" "$1" > "$themes/$1/index.theme"
}

mkdir -p "$base"
cp -r "$upstream/gtk-3.0/assets" "$base/"
cp "$upstream/gtk-3.0/gtk.css" "$base/adw-gtk3.css"
cp "$upstream/gtk-3.0/gtk-dark.css" "$base/adw-gtk3-dark.css"
cp "$here"/colors-{light,dark}.css "$here/glass.css" "$base/"
printf '@import url("adw-gtk3.css");\n@import url("colors-light.css");\n@import url("glass.css");\n' > "$base/gtk.css"
printf '@import url("adw-gtk3-dark.css");\n@import url("colors-dark.css");\n@import url("glass.css");\n' > "$base/gtk-dark.css"
index XeeonOS
cat > "$themes/XeeonOS/README" <<'TEXT'
adw-gtk3 by lassekongo83 and its contributors, licence LGPL-2.1
(adw-gtk3.css, adw-gtk3-dark.css and assets, unchanged):
https://github.com/lassekongo83/adw-gtk3
With the colours of XeeonOS (colors-light.css, colors-dark.css), same
licence: https://github.com/xeeonos/core/tree/testing/desktop/gtk3
TEXT
# A colour that adw-gtk3 no longer has would be ignored without a word.
for name in $(sed -n 's/^@define-color \([a-z_]*\) .*/\1/p' "$here"/colors-*.css | sort -u) accent_bg_color; do
    grep -q "^@define-color $name " "$base/adw-gtk3.css" || { echo "adw-gtk3 has no colour $name" >&2; exit 1; }
done

for accent in "${accents[@]}"; do
    name=XeeonOS-${accent%%=*}
    mkdir -p "$themes/$name/gtk-3.0" "$themes/$name-dark/gtk-3.0"
    for variant in gtk gtk-dark; do
        printf '@import url("../../XeeonOS/gtk-3.0/%s.css");\n@define-color accent_bg_color %s;\n' \
            "$variant" "${accent#*=}" > "$themes/$name/gtk-3.0/$variant.css"
    done
    # GNOME's dark mode: dark also for applications that ask for nothing.
    cp "$themes/$name/gtk-3.0/gtk-dark.css" "$themes/$name-dark/gtk-3.0/gtk.css"
    index "$name"
    index "$name-dark"
done
