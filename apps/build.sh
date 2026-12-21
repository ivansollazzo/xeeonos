#!/bin/bash
# Compile XeeonOS apps (apps/, one Cargo workspace) and install them into
# the image with their translations (po/). Called by the build scripts of
# the modules that carry them:
#   gnome  control-panel assistant   (XeeonOS Control Panel; first-boot setup, Recovery)
#   live   assistant          (the installer)
# The build directory ($BUILDDIR, mkosi.builddir) is shared by all the
# builds of a CI run: the apps are compiled once, the next builds reuse them.
# --locked: exactly the crates pinned in apps/Cargo.lock.
#
# Usage: apps/build.sh <app>...
set -euo pipefail

apps=$SRCDIR/apps
cache=${BUILDDIR:-/var/tmp}
export CARGO_HOME=$cache/cargo-home
target=$cache/apps-target

packages=()
for app in "$@"; do
    packages+=(-p "xeeonos-$app")
done
cargo build --release --locked --manifest-path "$apps/Cargo.toml" --target-dir "$target" "${packages[@]}"

# Translations: po/<language>.po -> /usr/share/locale/<language>/LC_MESSAGES/<domain>.mo
translations() {
    local dir=$1 domain=$2 po lang
    for po in "$dir"/po/*.po; do
        lang=$(basename "$po" .po)
        mkdir -p "$DESTDIR/usr/share/locale/$lang/LC_MESSAGES"
        msgfmt --check -o "$DESTDIR/usr/share/locale/$lang/LC_MESSAGES/$domain.mo" "$po"
    done
}

for app in "$@"; do
    install -Dm0755 "$target/release/xeeonos-$app" "$DESTDIR/usr/bin/xeeonos-$app"
    translations "$apps/$app" "xeeonos-$app"
    case $app in
        control-panel)
            # Menu entry and D-Bus activation.
            id=io.github.xeeonos.ControlPanel
            install -Dm0644 "$apps/control-panel/data/$id.desktop" "$DESTDIR/usr/share/applications/$id.desktop"
            install -Dm0644 "$apps/control-panel/data/$id.service" "$DESTDIR/usr/share/dbus-1/services/$id.service"
            # Its own symbolic icons (the check mark in a circle of "up to date"),
            # outside hicolor: the app adds the folder to its icon theme.
            for icon in "$apps"/control-panel/data/icons/*.svg; do
                install -Dm0644 "$icon" "$DESTDIR/usr/share/xeeonos-control-panel/icons/$(basename "$icon")"
            done
            ;;
    esac
done
