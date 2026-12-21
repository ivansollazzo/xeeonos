# Translations

XeeonOS speaks the languages offered by the setup: English, Italian,
German, French, Spanish and Portuguese (Brazil). The texts are written in
English and translated with gettext, one `.po` file per language
(`it`, `de`, `fr`, `es`, `pt_BR`).

| What | Texts | Files |
| --- | --- | --- |
| Installer, first-boot setup, Recovery (graphical) | `apps/assistant/src` | `apps/assistant/po/` |
| XeeonOS Control Panel | `apps/control-panel/src` | `apps/control-panel/po/` |
| xctl's dialog windows (installer, setup and Recovery in a terminal) | `xctl/crates` (`tr` from `xctl_core::i18n`) | `xctl/po/` |
| Menu entry of the Control Panel | `Name[de]=`, ... | `apps/control-panel/data/*.desktop` |
| XeeonOS Shell (quick settings tile) | `WORDS` | `desktop/shell/extension.js` |
| Boot screen: wrong disk password, Caps Lock | `case` by language | `branding/plymouth/usr/lib/xeeonos/plymouth-language` |
| Boot screen: a new version that did not start | `case` by language | `/usr/lib/xeeonos/boot-failed-message` |

The apps are compiled with their translations by `apps/build.sh`; xctl's by
`mkosi.conf.d/xctl/mkosi.build.chroot`, into
`/usr/share/locale/<language>/LC_MESSAGES/xctl.mo`. xctl reads that file
itself (std only) in the language of the moment, so the setup changes
language as soon as one is chosen. What xctl prints on the command line,
and its error messages, stay in English. Its JSON for the graphical
installer stays in English too: the installer translates it.

## After changing texts

```sh
tools/po-extract.py xeeonos-control-panel apps/control-panel/po/xeeonos-control-panel.pot apps/control-panel/src/*.rs
tools/po-extract.py xctl xctl/po/xctl.pot $(grep -rl 'i18n::tr' xctl/crates --include=*.rs | grep -v i18n.rs | sort)
(cd apps/assistant/po && python3 extract.py)
for po in apps/*/po/*.po xctl/po/*.po; do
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
tables of the shell extension and the two boot-screen scripts.

## Tests (CI)

- Base: the five xctl translations are in the image.
- Desktop: the Control Panel and the installer have their translations in
  every language; the Italian and German ones say "XeeonOS is up to date"
  in their language; the menu entry has its Italian name.
