# XeeonOS Desktop Icons

The icons on the XeeonOS desktop: files and folders of `~/Desktop`, the
home folder, the trash and drives. Files can be dragged onto the XeeonOS
Dock (into an app, the trash or a drive), into GNOME Files and back.

It is a GNOME Shell extension (`desktop-icons@xeeonos.github.io`, schema
`org.gnome.shell.extensions.xeeonos-desktop-icons`) that starts a separate
GTK 4 / libadwaita program (`app/adw-ding.js`, app id
`io.github.xeeonos.DesktopIcons`) and places its windows on the desktop.
The extension is enabled by default; its setting `show-icons` (Settings,
Desktop page: `desktop/gnome-control-center/panels/xeeonos/cc-desktop-icons-panel.c`) stops and starts the program while the extension stays on.

## Credits

This is a fork of **Gtk4 Desktop Icons NG (adw-ding)** by
**Sundeep Mediratta** (smedius), <https://gitlab.com/smedius/desktop-icons-ng>,
taken at version **100.34** (commit `41c1717235edd36dd54e28a189bc98b21326fb1b`,
2026-12-19).

As its README states, Gtk4 DING started as a port of **Desktop Icons NG
(DING)** by **Sergio Costas** (rastersoft), which is itself a fork and
rewrite of the official **Desktop Icons** extension, originally by
**Carlos Soriano**. Many files also carry code by Sergio Costas.

All the code keeps its original copyright headers. It is free software
under the GNU General Public License, version 3 or later (see `COPYING`).
Thanks to all of them: XeeonOS only trimmed and adapted their work.

## What XeeonOS changed

Copied once, with no automatic upstream sync: XeeonOS adapts it to new
GNOME versions itself and copies upstream fixes by hand when useful.

- Removed the desktop widgets (HTML widget engine, pinned widget windows,
  widget chooser); `app/noWidgets.js` stands in for the widget manager.
  WebKit and libsoup are no longer loaded.
- Removed the preferences window and `prefs.js`: the settings are on the
  Desktop page of XeeonOS Settings (`gnome-control-center desktop-icons`).
- Shorter desktop menu: no "Desktop Settings" submenu and no shell menu
  entry; "Sort By" submenu and "Change Background…" in the main menu.
- New names (UUID, schema, app id, gettext domain) so it can sit next to
  an installed upstream copy; the program always runs from the extension
  folder, never an `adw-ding` found in `PATH`.
- New setting `show-icons`.
- The label colour follows the wallpaper: XeeonOS Shell writes
  `dark-text-in-labels` with the same rule as the top bar.
- Translations kept for the XeeonOS languages only (de, es, fr, it, pt_BR).
- Installed by `install.sh` (no meson), called from `desktop/build.sh`.
