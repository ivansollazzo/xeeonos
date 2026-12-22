#!/bin/bash
# Compile XeeonOS apps (apps/, one Cargo workspace) and install them into
# the image with their translations (po/). Called by the build scripts of
# the modules that carry them:
#   gnome  assistant update-notifier  (first-boot setup, Recovery; update notifications)
#   live   assistant                  (the installer)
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
    # update-notifier has none: its texts are in Settings' XeeonOS pages
    # (desktop/gnome-control-center/po, domain xeeonos-settings).
    [ -d "$dir/po" ] || return 0
    for po in "$dir"/po/*.po; do
        lang=$(basename "$po" .po)
        mkdir -p "$DESTDIR/usr/share/locale/$lang/LC_MESSAGES"
        msgfmt --check -o "$DESTDIR/usr/share/locale/$lang/LC_MESSAGES/$domain.mo" "$po"
    done
}

for app in "$@"; do
    install -Dm0755 "$target/release/xeeonos-$app" "$DESTDIR/usr/bin/xeeonos-$app"
    translations "$apps/$app" "xeeonos-$app"
done
