#!/bin/bash
# The XeeonOS desktop look (docs/desktop.md), installed into the image by
# mkosi.profiles/gnome/mkosi.build.chroot:
#   - the wallpaper "Colline", light and dark (glass hills,
#     wallpaper/hills.py, drawn here at 3840x2160), and the login screen
#     background (wallpaper/login.py);
#   - GNOME Shell extensions in /usr/share/gnome-shell/extensions: XeeonOS
#     Shell (shell/), XeeonOS Dock (dock/, our fork of Dash to Dock, kept
#     here), XeeonOS Desktop Icons (desktop-icons/, our fork of Gtk4 DING,
#     kept here) and the live dock icons (live-icons/, fetched at the commit
#     pinned in its upstream.conf);
#   - the app grid icon of the dock (icons/);
#   - the login screen (gdm/): the shell theme of GNOME with the XeeonOS
#     background added;
#   - the theme of GTK 3 applications (gtk3/): adw-gtk3 in the XeeonOS
#     colours;
#   - the sounds (sounds/): the theme Duetto and GNOME Shell's own files;
#   - the glass module (glass/): marks the windows of libadwaita
#     applications that show a sidebar (docs/desktop.md, "Glass");
#   - "Open in Terminal" in Files (files-terminal/, docs/desktop.md,
#     "Default terminal").
# AppIndicator comes from Arch (gnome-shell-extension-appindicator).
set -euo pipefail
here=$SRCDIR/desktop
root=$DESTDIR
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

# Wallpapers.
walls=$root/usr/share/backgrounds/xeeonos
mkdir -p "$walls"
for theme in light dark; do
    python3 "$here/wallpaper/hills.py" "$theme" "$work/xeeonos-hills-$theme.png"
    cjxl --quiet -d 0.5 -e 7 "$work/xeeonos-hills-$theme.png" "$walls/xeeonos-hills-$theme.jxl"
done
# The login screen background: a smooth gradient, so a small picture is
# enough (St stretches it smoothly).
python3 "$here/wallpaper/login.py" "$walls/xeeonos-login.png"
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
cp "$here"/shell/{metadata.json,extension.js,stylesheet.css} \
    "$ext/xeeonos-shell@xeeonos.github.io/"
"$here/dock/install.sh" "$root"
"$here/desktop-icons/install.sh" "$root"
fetch "$here/live-icons/upstream.conf" "$work/live-icons"
"$here/live-icons/install.sh" "$work/live-icons" "$root"

# App grid button of the dock (XeeonOS Dock looks for
# view-app-grid-<session mode>-symbolic first).
install -Dm0644 "$here/icons/view-app-grid-user-symbolic.svg" \
    "$root/usr/share/icons/hicolor/scalable/actions/view-app-grid-user-symbolic.svg"

# The theme of GTK 3 applications.
"$here/gtk3/install.sh" "$root"

# The sounds.
"$here/sounds/install.sh" "$root"

# Glass: a GIO module (GIO_EXTRA_MODULES, environment.d and the Flatpak
# override). It links only GLib, so the same file works in every Flatpak
# runtime.
mkdir -p "$root/usr/lib/xeeonos/gio-modules"
# shellcheck disable=SC2046 # pkg-config prints several flags
gcc -shared -fPIC -O2 -Wall -Wextra -Wno-unused-parameter -Werror -Wl,-z,relro,-z,now \
    $(pkg-config --cflags gio-2.0) -o "$root/usr/lib/xeeonos/gio-modules/libxeeonos-glass.so" \
    "$here/glass/xeeonos-glass.c" $(pkg-config --libs gio-2.0)

# "Open in Terminal" in Files (files-terminal/): a Files (Nautilus)
# extension; it opens the default terminal through xdg-terminal-exec.
extdir=$(pkg-config --variable=extensiondir libnautilus-extension-4)
mkdir -p "$root$extdir"
# shellcheck disable=SC2046 # pkg-config prints several flags
gcc -shared -fPIC -O2 -Wall -Wextra -Wno-unused-parameter -Werror -Wl,-z,relro,-z,now \
    -DEXTENSION_DIR="\"$extdir\"" $(pkg-config --cflags libnautilus-extension-4) \
    -o "$root$extdir/libxeeonos-files-terminal.so" "$here/files-terminal/xeeonos-files-terminal.c" \
    $(pkg-config --libs libnautilus-extension-4)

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
