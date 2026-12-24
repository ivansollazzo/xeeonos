# XeeonOS Dock

The dock of XeeonOS (GNOME Shell extension `xeeonos-dock@xeeonos.github.io`,
settings schema `org.gnome.shell.extensions.xeeonos-dock`).

It is a fork of [Dash to Dock](https://github.com/micheleg/dash-to-dock)
(the code Ubuntu Dock is also made from), GPL-2.0-or-later like the
original (COPYING here; the original README is README.dash-to-dock.md).
Copied once from commit 4f3543407fa7a866cb933a114342832a17da6f91
(extensions.gnome.org version 111, GNOME 45 to 51); there is no sync with
upstream: XeeonOS adapts it to each new GNOME itself, and copies a fix from
Dash to Dock by hand when one is useful.

What XeeonOS changed:

- the name, UUID, settings schema and gettext domain (`xeeonos-dock`), so
  it never mixes with a Dash to Dock that someone installs;
- its own preferences window is gone (prefs.js, Settings.ui): the dock has
  a page in Settings ("Dock": size, position, hiding, running indicators, trash,
  `desktop/gnome-control-center/panels/xeeonos/cc-dock-panel.c`), and the
  menu of the app grid button opens it ("Dock Settings…");
- the XeeonOS defaults are the defaults of the schema: bottom, hides when a
  window touches it, 48 px icons, the trash but no drives (files from
  the desktop can be dropped on the trash), app grid button at the end, unread counts on the icons, straight to the desktop after login;
- a new setting `running-indicators` (the dots under running apps, on by
  default);
- the hidden dock shows only when the pointer pushes against the part of
  the screen edge where the dock is, not anywhere along the edge
  (`_edgeSpan()` in `docking.js`);
- while the workspaces slide, the dock slides out or in with them, also
  under the fingers on the touchpad (`_followSwitch()` in `docking.js`,
  `overlapsOn()` in `intellihide.js`);
- the same with the overview as it opens and closes (`_followOverview()`,
  driven by GNOME's `OverviewAdjustment`), and with a window dragged over
  the dock, which pushes it out pixel by pixel (`_followWindow()`,
  `depthOf()`);
- any window that covers the dock keeps it hidden, not only those of the
  application in front (`intellihide-mode` is `ALL_WINDOWS`);
- what XeeonOS never uses is removed, with its settings: Dash to Dock's
  built-in theme is always on (its `dashtodock` class and the
  `dashtodockContainer` name are what XeeonOS Shell's glass styles) and
  draws only the dots, no other indicator style, backlit or glossy icons;
  no custom colours, opacity or transparency modes (the background is
  XeeonOS Shell's glass); fixed click actions (click = focus, minimize or
  show the window previews, shift + click = minimize, middle click = new
  window), no app spread; only the floating dock (no panel mode, shrunk
  theme or straight corners);
- translations only for the languages of XeeonOS (it, de, fr, es, pt_BR).

Kept on purpose: the trash (on by default) and the drives (off by default) in the dock (`locations.js`, `fileManager1API.js`) and the space kept free for
desktop icons (`desktopIconsIntegration.js`), used with the desktop icons;
the unread counts and progress bars (`launcherAPI.js`,
`notificationsMonitor.js`); Super+1…9 for the apps of the dock.

`install.sh` builds it (stylesheet, translations) and installs it into the
image, called by `desktop/build.sh`. The look around it (the glass behind
it) is XeeonOS Shell's (`desktop/shell`).

## Credits

XeeonOS Dock is Dash to Dock by Michele Gaio (micheleg), Marco Trevisan
and all the other Dash to Dock contributors
(<https://github.com/micheleg/dash-to-dock/graphs/contributors>), with
the translators of its translations. Dash to Dock is itself based on the
dash of GNOME Shell. The copyright of their code stays theirs; XeeonOS's
changes are under the same licence, GPL-2.0-or-later.
