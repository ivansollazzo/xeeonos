#!/bin/bash
# Write xeeonos-settings.pot (the texts to translate of the XeeonOS pages of
# Settings, the update notifications and the extension manifests) and
# merge it into every <language>.po (docs/translations.md).
#
#   desktop/gnome-control-center/po/update.sh
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
top=$(cd "$here/../../.." && pwd)
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT

cd "$top"
xgettext --language=C --keyword=XE_ --keyword=XE_C:1c,2 --keyword=g_dngettext:2,3 --from-code=UTF-8 --add-comments=TRANSLATORS: \
    --package-name="XeeonOS Settings" -o "$tmp/c.pot" \
    desktop/gnome-control-center/panels/xeeonos/*.c desktop/files-terminal/*.c
python3 "$top/tools/po-extract.py" xeeonos-settings "$tmp/rs.pot" \
    apps/update-notifier/src/*.rs
{
    printf 'msgid ""\nmsgstr ""\n"Content-Type: text/plain; charset=UTF-8\\n"\n\n'
    grep -v '^#' "$here/extensions.txt" | while IFS= read -r text; do
        [ -n "$text" ] || continue
        printf '#. Extension manifest (extensions.txt)\nmsgid "%s"\nmsgstr ""\n\n' "${text//\"/\\\"}"
    done
} > "$tmp/ext.pot"
msgcat --use-first -o "$here/xeeonos-settings.pot" "$tmp/c.pot" "$tmp/rs.pot" "$tmp/ext.pot"
for po in "$here"/*.po; do
    [ -e "$po" ] || continue
    msgmerge --quiet --update --backup=none "$po" "$here/xeeonos-settings.pot"
done
