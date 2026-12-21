# XeeonOS Control Panel

"Pannello di controllo XeeonOS" in Italian: the settings of XeeonOS itself
on the GNOME desktop (`apps/control-panel`, GTK 4 + libadwaita, in Rust),
in the style of GNOME Settings: a sidebar with one section per subject.
It changes nothing itself: `xctl` does, exactly as in a terminal
([updates.md](updates.md), [extensions.md](extensions.md)).

Sections:

- **Updates**: new versions of XeeonOS and new builds of the system
  extensions, with their preferences (channel, how often to look).
- **Extensions**: the system extensions, turned on and off.

Other `xctl` settings get their own section later. The main menu (☰)
restarts into Recovery and shows About. `xeeonos-control-panel extensions`
opens it on a section (on the window already open too; the app action
`open-section` does the same).

## Updates

- **A notification**, once each:
  - "XeeonOS 26.12.2 is available" when the background check
    (xeeonos-update-check.timer: 10 minutes after the start, then once a
    day or as chosen in the preferences) finds a new version. It comes
    before extensions: installing it also brings the system extensions
    turned on, built for it.
  - Otherwise "System extension updates available" with their names, when
    the extensions turned on have a newer build for the running version.
  - "System extensions are ready" when extensions turned on, off or
    updated wait for a restart to take effect (kernel modules), with
    **Restart Now**.
  - "XeeonOS 26.12.2 is ready" when a new version is installed and waits
    for the restart (from the app, or `sudo xctl update` in a terminal),
    with **Restart Now**. It comes before the others.

  "Open" (or a click) opens the app.
- **The top bar** (XeeonOS Shell, [desktop.md](desktop.md)): while an
  update (system or extension, also an extension being turned on) is
  downloaded or installed, an icon in the top bar only. An icon and a tile
  in the quick settings when an update is available, and when an update or
  an extension is ready for the restart. The tile opens the app.
- **The section**:
  - the running version and channel, and when it last looked;
  - a new version: the running one, the new one (with a link to its release
    notes, for stable versions) and **Install**;
  - new builds of system extensions: the list, each with why (newer build,
    not downloaded yet), and **Update System Extensions**;
  - a version installed and waiting for the restart: **Restart Now** (it is
    not offered again before the restart).
- **While it looks or installs**: a spinner and what it is doing
  ("Looking for updates…", "Checking the files…"); a progress bar only
  while it downloads, with the percentage
  (MB done, speed, time left; for extensions, which one of how many), then
  "Checking the files…" and "Installing…". Up to date: a check mark in a
  circle (`xeeonos-up-to-date-symbolic`, shipped with the app). **Cancel** stops it until it
  starts writing (the new `/usr`, or an extension): nothing on the system
  has changed until then. The computer stays usable, and closing the window
  does not stop the update: opening it again shows where it is.
- **At the end**: a new version asks for a restart (**Restart Now**);
  extensions are in use at once, except those with kernel modules, which
  ask for a restart too. Any error is shown as xctl reports it.
- **Update preferences** (the button in the header): the channel (Stable,
  Testing) and how often to look for updates (every 6 hours, every day,
  every week, never).

## Extensions

- **Installed**: the included ones (tag *Included*), those downloaded and
  those installed from a file, each with its switch. *Restart needed*: the
  change happens at the next restart (kernel modules).
- **Available for XeeonOS <version>**: those published for the running
  version, not downloaded yet; turning one on downloads it. *Needs X*: it
  needs another extension that is off.
- Before a change, the app says what xctl would ask in a terminal:
  extensions it needs (turned on too), extensions in conflict (turned off),
  a special extension (Flatpak, Printing: what stops working), extensions
  that need the one turned off. Then the switch moves at once, with a
  spinner and the progress on its row ("Turning on…", "Downloading 42%",
  "Turning off…"), and a message at the end. The other switches stay as
  they are; one change at a time.
- A search box filters by name and description.

The list comes from `xctl extensions list --json`: first with `--offline`
(only this computer, so the installed ones show at once), then without,
while a spinner by *Available* says it is still looking. `Title=` and `Icon=` of
an extension's manifest give its name and icon here
([extensions.md](extensions.md)).

## Restart into Recovery

The main menu asks for confirmation, then restarts into Recovery once
(`xeeonos-restart-recovery.service`, the same as `sudo xctl recovery
--yes`).

**Password.** Installing, cancelling, changing the update preferences and
turning extensions on or off always ask for the password of an
administrator, whoever is at the computer (an administrator types their
own); polkit remembers it for 5 minutes, so one update does not ask twice.

## How it works

```text
xeeonos-update-check.timer ──> xctl update --check            (root)
                               └─ /var/lib/xeeonos/update-available
                           ──> xctl update --extensions --check
                               └─ /var/lib/xeeonos/extensions-update-available
xeeonos-update-notify.path (user) ──> xeeonos-control-panel --notify ──> notification
app ──StartUnit/StopUnit (D-Bus, polkit)──> xeeonos-update.service
                                            xeeonos-update-extensions.service
                                            └─ xctl update [--extensions]  (root)
                                               ├─ /run/xeeonos-update/status
                                               └─ /var/lib/xeeonos/update-installed
app ──StartUnit──> xeeonos-extension-enable@<name>.service
                   xeeonos-extension-disable@<name>.service
                   └─ xctl extensions enable|disable <name> --yes  (root)
                      └─ /run/xeeonos-extension/status
app, XeeonOS Shell <── read the status files
preferences ──StartUnit──> xeeonos-update-channel@<stable|testing>.service
                           xeeonos-update-check-interval@<6h|1d|7d|off>.service
```

- **No root in the app.** It asks systemd to start (or stop) the services
  above; the polkit rule
  `/usr/share/polkit-1/rules.d/50-xeeonos-update.rules` answers
  `auth_admin_keep` for exactly those. The services install only what is
  signed by XeeonOS, as always.
- **The status files** `/run/xeeonos-update/status` and
  `/run/xeeonos-extension/status`, written by xctl when `XCTL_STATUS` names
  one (never half-written), one `key=value` per line:

  ```text
  phase=download        check, prepare (delta update: comparing with the
                        running /usr), download, verify, install, done,
                        up-to-date, waiting (extensions not published yet), failed
  version=26.12.2
  percent=48            downloads only
  item=rocm 2/3         extensions: which one, of how many
  detail=...            failed: the error; waiting: the extensions;
                        done (extensions): those that need a restart
  bytes=812000000       downloads only: done, of total, per second
  total=1674000000
  rate=9800000
  ```

- **Extensions waiting for the restart**: `xctl extensions enable|disable`
  and `xctl update --extensions` add their names to
  `/run/xeeonos/extensions-restart` (gone with the restart).
- **A version waiting for the restart**: `xctl update` writes it to
  `/var/lib/xeeonos/update-installed`; the next check removes it once it
  runs. The check does not offer it again meanwhile, and `xctl status` and
  the login message say to restart.
- **The check interval**: `sudo xctl update --set-check-interval
  6h|1d|7d|off` writes a drop-in for the timer
  (`/etc/systemd/system/xeeonos-update-check.timer.d/xeeonos-interval.conf`;
  1d is the timer's own), or turns it off.
- **The notification** is a user service (`xeeonos-update-notify.path`
  watches `update-available`, `extensions-update-available`,
  `update-installed` and `/run/xeeonos/extensions-restart`; `.service` also runs at login), started with every
  GNOME session (`graphical-session.target.wants`). What was notified last
  is kept in `~/.local/share/xeeonos/update-notified`.

## Languages

The texts are written in English, and translated with gettext:
`apps/control-panel/po/<language>.po` (Italian: `it.po`), compiled into the
image by `mkosi.profiles/gnome/mkosi.build.chroot`. The app follows the
language of the system. To add a language, or after changing texts:

```sh
cd apps/control-panel
xgettext --language=C --keyword=tr --from-code=UTF-8 --add-comments=Translators \
    --no-location --package-name=xeeonos-control-panel \
    -o po/xeeonos-control-panel.pot src/*.rs
msgmerge --update po/it.po po/xeeonos-control-panel.pot     # or msginit for a new one
```

The menu entry's name and description are translated in the `.desktop` file
(`Name[it]=`).

## Tests (CI)

- Desktop: the app starts in the GNOME session; screenshots of the Updates
  section with a version waiting for the restart, of the quick settings
  tile, and of the Extensions section; its Italian translation and menu
  entry; the notification unit is active, notifies system extensions, a new
  version before them, extensions waiting for a restart, and a version
  installed before all; `xctl extensions
  list --json` lists the included extensions with their titles; polkit asks
  for the password (and keeps it); both update services and the extension
  service write their status file (`phase=failed` with xctl's error); the
  check interval 6h, off, 1d.
- Update: a real update over HTTP with `XCTL_STATUS`: the status file goes
  through the download (with a percentage) and the installation, and ends
  with `phase=done` and the new version.
