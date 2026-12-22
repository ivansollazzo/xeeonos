# Translations

XeeonOS speaks the languages offered by the setup: English, Italian,
German, French, Spanish and Portuguese (Brazil). The texts are written in
English and translated with gettext, one `.po` file per language
(`it`, `de`, `fr`, `es`, `pt_BR`).

| What | Texts | Files |
| --- | --- | --- |
| Installer, first-boot setup, Recovery (graphical) | `apps/assistant/src` | `apps/assistant/po/` |
| XeeonOS pages of Settings, update notifications, extension titles and descriptions (domain `xeeonos-settings`) | `desktop/gnome-control-center/panels/xeeonos`, `apps/update-notifier/src`, `po/extensions.txt` | `desktop/gnome-control-center/po/` |
| Dock panel's menu entry | `Name[de]=`, ... | `desktop/gnome-control-center/panels/xeeonos/gnome-dock-panel.desktop` |
| XeeonOS Dock ("Dock Settings…") | `DOCK_SETTINGS` | `desktop/dock/appIcons.js` |
| xctl's dialog windows (installer, setup and Recovery in a terminal) | `xctl/crates` (`tr` from `xctl_core::i18n`) | `xctl/po/` |
| XeeonOS Shell (update icon in the top bar) | `WORDS` | `desktop/shell/extension.js` |
| Boot screen: wrong disk password, Caps Lock | `case` by language | `branding/plymouth/usr/lib/xeeonos/plymouth-language` |
| Boot screen: a new version that did not start | `case` by language | `/usr/lib/xeeonos/boot-failed-message` |

The apps are compiled with their translations by `apps/build.sh`, the
Settings pages by `desktop/gnome-control-center/build.sh`; xctl's by
`mkosi.conf.d/xctl/mkosi.build.chroot`, into
`/usr/share/locale/<language>/LC_MESSAGES/xctl.mo`. xctl reads that file
itself (std only) in the language of the moment, so the setup changes
language as soon as one is chosen. What xctl prints on the command line,
and its error messages, stay in English. Its JSON for the graphical
installer stays in English too: the installer translates it.

## After changing texts

```sh
desktop/gnome-control-center/po/update.sh
tools/po-extract.py xctl xctl/po/xctl.pot $(grep -rl 'i18n::tr' xctl/crates --include=*.rs | grep -v i18n.rs | sort)
(cd apps/assistant/po && python3 extract.py)
for po in apps/assistant/po/*.po xctl/po/*.po; do
    msgmerge --update --backup=none "$po" "$(dirname "$po")"/*.pot
done
# translate the new or "fuzzy" entries in each .po
```

`tools/po-extract.py` reads Rust strings as Rust does (xgettext reads them
as C and keeps the spaces after a `\` at the end of a line). Placeholders
such as `{name}` stay as they are in every language.

A new language: add it to the setup's list (`LANGUAGES` in
`xctl/crates/xctl-system/src/setup.rs`), copy a `.pot` to `<language>.po`
in each folder above (and to `po/LINGUAS` of the apps), and add it to the
tables of the shell extension, of XeeonOS Dock (`DOCK_SETTINGS`), of the
polkit action (`io.github.xeeonos.xctl.policy`) and of the two
boot-screen scripts.

## Tests (CI)

- Base: the five xctl translations are in the image.
- Desktop: the Settings pages and the installer have their translations in
  every language; the Italian and German ones say "XeeonOS is up to date"
  in their language.
