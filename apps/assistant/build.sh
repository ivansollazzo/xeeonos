#!/bin/bash
# Compile XeeonOS Assistant (apps/assistant, GTK 4 + libadwaita) and install
# it into the image with its translations (po/). Called by the build scripts
# of the modules that carry it: live (the installer) and gnome (first-boot
# setup and Recovery). Started by /usr/lib/xeeonos/assistant.
# --locked: exactly the crates pinned in apps/assistant/Cargo.lock.
set -euo pipefail

export CARGO_HOME=/var/tmp/cargo-home
target=${BUILDDIR:-/var/tmp}/xeeonos-assistant-target
app=$SRCDIR/apps/assistant

cargo build --release --locked --manifest-path "$app/Cargo.toml" --target-dir "$target"
install -Dm0755 "$target/release/xeeonos-assistant" "$DESTDIR/usr/bin/xeeonos-assistant"
for po in "$app"/po/*.po; do
    lang=$(basename "$po" .po)
    mkdir -p "$DESTDIR/usr/share/locale/$lang/LC_MESSAGES"
    msgfmt --check -o "$DESTDIR/usr/share/locale/$lang/LC_MESSAGES/xeeonos-assistant.mo" "$po"
done
