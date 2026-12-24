# The theme of GTK 3 applications

GTK 3 applications (GIMP, Inkscape, Disks, many from Flathub) know nothing
of libadwaita: with GTK 3's own theme they look like GNOME of ten years
ago next to the others. This theme gives them the look of libadwaita in
the XeeonOS colours, the same values as `gtk-4.0/xeeonos.css`.

It is [adw-gtk3](https://github.com/lassekongo83/adw-gtk3), unchanged,
with a few of its named colours set after it:

- `colors-light.css`, `colors-dark.css`: the XeeonOS colours;
- `install.sh`: puts the theme together while the image is built, from the
  Arch package `adw-gtk-theme` of the image's snapshot (a build package:
  only the result is in the image). It stops if adw-gtk3 no longer has a
  colour that we set;
- `glass.css`: what is clear in a window with a glass sidebar (the module
  in `desktop/glass` finds the sidebar, see `docs/desktop.md`).

## One theme per accent colour

GTK 3 follows neither GNOME's accent colour nor its dark mode. It follows
the name of its theme (GSettings `org.gnome.desktop.interface gtk-theme`),
also while an application runs. So there is one small theme for each of
GNOME's accent colours, light (`XeeonOS-slate`) and dark
(`XeeonOS-slate-dark`), that imports the common one (`XeeonOS`) and sets
the accent; XeeonOS Shell (`Gtk3Theme` in `desktop/shell/extension.js`)
sets the right name when the user changes accent or mode. An application
that asks GTK 3 for a dark look (video players) gets `gtk-dark.css`, also
in light mode.

A theme that the user sets and that is not one of these stays. High
Contrast (Accessibility) is GTK 3's own theme, whatever `gtk-theme` says.
`~/.config/gtk-3.0/gtk.css` is the user's: XeeonOS does not touch it.

## Flatpak

Flatpak hides `/usr/share/themes` from its applications.
`xeeonos-flatpak-glass.service` copies the themes to
`/var/lib/xeeonos/gtk3/share/themes` at every boot, and the global
override shows that folder to the applications and names it in
`GTK_DATA_PREFIX`, one of the places where GTK 3 looks for themes.

## Credits

The theme is adw-gtk3 by lassekongo83 and its contributors
(<https://github.com/lassekongo83/adw-gtk3/graphs/contributors>), a GTK 3
port of the style of libadwaita, by the GNOME project
(<https://gitlab.gnome.org/GNOME/libadwaita>). The accent colours are
libadwaita's. The copyright of their work stays theirs; adw-gtk3 is under
the licence LGPL-2.1, and so are XeeonOS's changes in this folder. The
files in the image say so too (`index.theme` and `README` in
`/usr/share/themes/XeeonOS`).
