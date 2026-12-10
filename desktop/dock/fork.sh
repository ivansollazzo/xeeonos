#!/bin/bash
# XeeonOS Dock: turns a checkout of Dash to Dock (desktop/dock/upstream.conf)
# into the XeeonOS Dock and installs it into an image root, like Ubuntu
# does with its Ubuntu Dock. The changes are only the name: its own UUID
# and settings schema, so it never mixes with a Dash to Dock a user
# installs. The look (stylesheet of XeeonOS Shell) and the defaults
# (zz-xeeonos.gschema.override) live outside the dock. GPL-2.0-or-later
# like Dash to Dock; its authors stay in metadata.json and COPYING.
#
#   fork.sh <dash-to-dock checkout> <image root>
set -euo pipefail
src=$1
root=$2
uuid=xeeonos-dock@xeeonos.github.io
old_schema=org.gnome.shell.extensions.dash-to-dock
new_schema=org.gnome.shell.extensions.xeeonos-dock

cd "$src"
# Settings schema: id, enums, path, file name and the two places that open it.
sed -i -e "s/$old_schema/$new_schema/g" \
    -e "s,/org/gnome/shell/extensions/dash-to-dock/,/org/gnome/shell/extensions/xeeonos-dock/,g" \
    "schemas/$old_schema.gschema.xml" docking.js prefs.js Makefile
mv "schemas/$old_schema.gschema.xml" "schemas/$new_schema.gschema.xml"
grep -q "'$new_schema'" docking.js
grep -q "'$new_schema'" prefs.js
if grep -rq "$old_schema" --include='*.js' --include='*.xml' --include=Makefile .; then
    echo "fork.sh: $old_schema still used" >&2
    exit 1
fi

# Name and identity.
python3 - "$uuid" <<'PY'
import json, sys
m = json.load(open('metadata.json'))
m['uuid'] = sys.argv[1]
m['name'] = 'XeeonOS Dock'
m['description'] = ('The dock of XeeonOS: applications, running windows and '
                    'the app grid. Based on Dash to Dock by Michele Gaio and '
                    'its contributors (https://github.com/micheleg/dash-to-dock).')
m['url'] = 'https://github.com/ivansollazzo/xeeonos'
json.dump(m, open('metadata.json', 'w'), indent=2)
PY

# Build (stylesheet with sassc, translations, schema) as upstream does.
make _build SASS=sassc VERSION="$(python3 -c 'import json; print(json.load(open("metadata.json"))["version"])')"

dest="$root/usr/share/gnome-shell/extensions/$uuid"
rm -rf "$dest"
mkdir -p "$dest" "$root/usr/share/glib-2.0/schemas" "$root/usr/share/locale"
cp -r _build/. "$dest/"
# System-wide schema (compiled by mkosi.postinst with the XeeonOS defaults)
# and translations in the system folders, as for any extension in /usr.
cp "_build/schemas/$new_schema.gschema.xml" "$root/usr/share/glib-2.0/schemas/"
rm -rf "$dest/schemas"
cp -r _build/locale/. "$root/usr/share/locale/"
rm -rf "$dest/locale"
rm -rf _build
