# XeeonOS Dock

The dock of XeeonOS (GNOME Shell extension `xeeonos-dock@xeeonos.github.io`,
settings schema `org.gnome.shell.extensions.xeeonos-dock`).

It is a fork of [Dash to Dock](https://github.com/micheleg/dash-to-dock)
(the code Ubuntu Dock is also made from) by Michele Gallo and its
contributors, GPL-2.0-or-later like the original (COPYING here; the
original README is README.dash-to-dock.md). Copied once from commit
4f3543407fa7a866cb933a114342832a17da6f91 (extensions.gnome.org version 111,
GNOME 45 to 51); there is no sync with upstream: XeeonOS adapts it to each
new GNOME itself.

What XeeonOS changed:

- the name, UUID, settings schema and gettext domain (`xeeonos-dock`), so
  it never mixes with a Dash to Dock that someone installs;
- its own preferences window is gone (prefs.js, Settings.ui): the dock has
  a page in Settings ("Dock": size, position, hiding, running indicators,
  `desktop/gnome-control-center/panels/xeeonos/cc-dock-panel.c`), and the
  menu of the app grid button opens it ("Dock Settings…");
- the XeeonOS defaults are the defaults of the schema: bottom, hides when a
  window touches it, 48 px icons, the trash and mounted drives (files from
  the desktop can be dropped on them), app grid button at the
  end, unread counts on the icons, its own theme, straight to the desktop
  after login, click = focus, minimize or show the window previews;
- a new setting `running-indicators` (the dots under running apps, on by
  default).

`install.sh` builds it (stylesheet, translations) and installs it into the
image, called by `desktop/build.sh`. The look around it (the glass behind
it) is XeeonOS Shell's (`desktop/shell`).
