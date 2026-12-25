# GNOME Settings with the XeeonOS pages

XeeonOS ships its own build of GNOME Settings (gnome-control-center): the
package of Arch in the build's snapshot, same version, with the XeeonOS
pages added. What the pages do: [docs/settings.md](../../docs/settings.md).

```text
build.sh              fetches Arch's recipe, adds ours, builds, installs
panels/xeeonos/       our pages, in C (GTK 4 + libadwaita), GPL-3.0-or-later
  xe-util.c             running xctl (pkexec), `xctl status --json`, units
  xe-updates.c          System > Updates (+ the dot on System)
  xe-extensions.c       System > Extensions
  xe-security.c         Privacy & Security > Disk Encryption, Firewall
  xe-maintenance.c      System > Snapshots, Disk Health, Startup & Recovery
  xe-glass.c            Appearance > Glass Effect (row and page)
  xe-terminal.c         Apps > Default Apps > Terminal (xdg-terminal-exec)
  xe-hooks.c            what the patches call: rows in System, Privacy,
                        Power (Hibernation), About, Secure Shell,
                        Multitasking (workspace indicator), Sound (login sound)
  cc-desktop-icons-panel.c  the Desktop panel (XeeonOS Desktop Icons, desktop/desktop-icons)
  cc-overview-panel.c   the Overview panel, the first page of Settings
  cc-dock-panel.c       the Dock panel (XeeonOS Dock, desktop/dock)
  icons/                our symbolic icons (/usr/share/xeeonos-settings/icons)
patches/              small changes to GNOME's files, applied in order
  0001                  registers the Dock panel and our folder, the dot
  0002                  System: our rows, GNOME's Software Updates row out
  0003                  Privacy & Security, Power
  0004                  About
  0005                  Secure Shell through xctl
  0006                  Appearance: the Glass Effect row
  0007                  opens a subpage also when its panel is already shown
  0008                  registers the Overview, first in the sidebar, and
                        opens Settings on it (not on the page used last)
  0009                  Multitasking: the workspace indicator switch
  0010                  a page opened from the Overview slides in over it;
                        back (swipe, arrow, Alt+Left) returns to the Overview
  0011                  Sound: the login sound switch
  0012                  Sound > Alert Sound: only None and Duetto, in place
                        of GNOME's four sounds
  0013                  Apps > Default Apps: the Terminal row; `applications
                        default-apps` on the command line opens that page
po/                   our texts (domain xeeonos-settings), update.sh
```

## How it is built

`mkosi.profiles/gnome/mkosi.build.chroot` runs `build.sh` after the apps:

1. The version of gnome-control-center installed in the build (Arch's, of
   the snapshot), e.g. `51.2.1-1`.
2. Arch's recipe at that tag:
   `gitlab.archlinux.org/archlinux/packaging/packages/gnome-control-center`.
   Its sources are fetched as makepkg would, and its `prepare()` runs.
3. Ours: `panels/xeeonos` copied in, `patches/` applied in order.
4. Its `build()`, then `meson install` into the image, over Arch's files.
   Our translations are compiled next to it.

The result is kept per version and per hash of this folder, so the images
of one CI run build it once.

## A new snapshot

A new snapshot with a new gnome-control-center is picked up by itself.
When a patch no longer applies, the build stops with the patch's name: fix
the patch in the snapshot's pull request (apply the others, change the
file, `git diff` into the patch). Our pages use only public GNOME and
libadwaita API besides `cc-panel.h` and the shell model, so they rarely
need changes.

## After changing texts

`po/update.sh`, then translate the new entries of each `.po`
([docs/translations.md](../../docs/translations.md)). The titles and
descriptions of the system extensions are listed in `po/extensions.txt`.

## Credits

GNOME Settings (gnome-control-center) is the work of the GNOME project and
its contributors (<https://gitlab.gnome.org/GNOME/gnome-control-center>),
GPL-2.0-or-later; the build recipe is Arch Linux's package. XeeonOS only
adds its pages and the small patches above, under GPL-3.0-or-later (which
the combined program is then distributed under). The copyright of GNOME's
code stays its authors'.
