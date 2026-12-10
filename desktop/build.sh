#!/bin/bash
# The XeeonOS desktop look (docs/desktop.md), installed into the image by
# mkosi.profiles/gnome/mkosi.build.chroot:
#   - wallpapers: the cut X of the logo, light and dark (wallpaper/*.svg,
#     drawn here at 3840x2160);
#   - GNOME Shell extensions in /usr/share/gnome-shell/extensions: XeeonOS
#     Shell (shell/), XeeonOS Dock (dock/, a Dash to Dock) and the live
#     dock icons (live-icons/), both fetched at the commit pinned in their
#     upstream.conf;
#   - the app grid icon of the dock (icons/);
#   - the login screen (gdm/): the shell theme of GNOME with the XeeonOS
#     background added.
# AppIndicator comes from Arch (gnome-shell-extension-appindicator).
set -euo pipefail
here=$SRCDIR/desktop
root=$DESTDIR
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

# Wallpapers.
walls=$root/usr/share/backgrounds/xeeonos
mkdir -p "$walls"
for name in xeeonos-x-light xeeonos-x-dark; do
    rsvg-convert -w 3840 -h 2160 -o "$work/$name.png" "$here/wallpaper/$name.svg"
    cjxl --quiet -d 0.5 -e 7 "$work/$name.png" "$walls/$name.jxl"
done
# The login screen background: already blurred, so a small picture is
# enough (St stretches it smoothly).
rsvg-convert -w 1920 -h 1080 -o "$walls/xeeonos-x-dark-blur.png" "$here/wallpaper/xeeonos-x-dark-blur.svg"
install -Dm0644 "$here/wallpaper/xeeonos.xml" "$root/usr/share/gnome-background-properties/xeeonos.xml"

# Extensions.
ext=$root/usr/share/gnome-shell/extensions
fetch() { # fetch <upstream.conf> <dir>: the pinned commit, no history
    local URL COMMIT
    # shellcheck disable=SC1090
    source "$1"
    git init -q "$2"
    git -C "$2" fetch -q --depth 1 "$URL" "$COMMIT"
    git -C "$2" checkout -q FETCH_HEAD
}
mkdir -p "$ext/xeeonos-shell@xeeonos.github.io"
cp "$here"/shell/{metadata.json,extension.js,stylesheet-dark.css,stylesheet-light.css} \
    "$ext/xeeonos-shell@xeeonos.github.io/"
fetch "$here/dock/upstream.conf" "$work/dock"
"$here/dock/fork.sh" "$work/dock" "$root"
fetch "$here/live-icons/upstream.conf" "$work/live-icons"
"$here/live-icons/install.sh" "$work/live-icons" "$root"

# App grid button of the dock (Dash to Dock looks for
# view-app-grid-<session mode>-symbolic first).
install -Dm0644 "$here/icons/view-app-grid-user-symbolic.svg" \
    "$root/usr/share/icons/hicolor/scalable/actions/view-app-grid-user-symbolic.svg"

# Login screen: GDM runs GNOME Shell without extensions, so its look comes
# from the shell theme itself. Unpack the theme of the installed GNOME
# Shell, add gdm/xeeonos-gdm.css to its stylesheets and pack it again.
resource=/usr/share/gnome-shell/gnome-shell-theme.gresource
theme=$work/theme
mkdir -p "$theme"
files=()
for path in $(gresource list "$resource"); do
    rel=${path#/org/gnome/shell/theme/}
    mkdir -p "$theme/$(dirname "$rel")"
    gresource extract "$resource" "$path" > "$theme/$rel"
    files+=("$rel")
done
found=0
for css in "$theme"/gnome-shell*.css; do
    cat "$here/gdm/xeeonos-gdm.css" >> "$css"
    found=$((found + 1))
done
test "$found" -gt 0
{
    echo '<?xml version="1.0" encoding="UTF-8"?>'
    echo '<gresources><gresource prefix="/org/gnome/shell/theme">'
    for rel in "${files[@]}"; do
        echo "<file>$rel</file>"
    done
    echo '</gresource></gresources>'
} > "$work/theme.gresource.xml"
mkdir -p "$root/usr/share/gnome-shell"
glib-compile-resources --sourcedir="$theme" \
    --target="$root/usr/share/gnome-shell/gnome-shell-theme.gresource" "$work/theme.gresource.xml"
