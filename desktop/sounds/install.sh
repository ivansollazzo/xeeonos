#!/bin/bash
# The XeeonOS sounds (README.md), called by desktop/build.sh:
#   install.sh <root>
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
theme=$1/usr/share/sounds/xeeonos
shell=$1/usr/share/gnome-shell/sounds

install -Dm0644 "$here/xeeonos/index.theme" "$theme/index.theme"
install -Dm0644 -t "$theme/stereo" "$here"/xeeonos/stereo/*.oga

# Other names for the same event. Without them the inherited theme
# (freedesktop) would answer with a sound of another family.
also() { ln -s "$1.oga" "$theme/stereo/$2.oga"; }
also bell bell-window-system
also message-new-instant message
also message-new-instant message-new-email
also dialog-information dialog-question
also screen-capture camera-shutter

# GNOME Shell plays these from its own folder, not from the sound theme.
# Every sound it ships must have ours: a new one fails the build here.
for file in /usr/share/gnome-shell/sounds/*; do
    install -Dm0644 "$here/xeeonos/stereo/$(basename "$file")" "$shell/$(basename "$file")"
done
