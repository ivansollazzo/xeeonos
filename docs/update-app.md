# XeeonOS Updates

"Aggiornamenti XeeonOS" in Italian: the app that installs updates on the
GNOME desktop (`apps/update`, GTK 4 + libadwaita, in Rust). It does no
update work itself: `xctl` does, exactly as in a terminal
([updates.md](updates.md)).

## What the user sees

- **A notification** when the background check finds something
  (xeeonos-update-check.timer: 10 minutes after the start, then once a day
  or as chosen in the preferences):
  - "XeeonOS 26.12.2 is available" for a new version. It always comes
    first: installing it also brings the system extensions turned on, built
    for it.
  - Otherwise "System extension updates available" with their names, when
    the extensions turned on have a newer build for the running version.

  Each one is notified once; "Open" opens the app.
- **The app** (Activities → "XeeonOS Updates"):
  - a new version: the running one, the new one (with a link to its release
    notes, for stable versions) and **Install**;
  - new builds of system extensions: the list, each with why (newer build,
    not downloaded yet), and **Update System Extensions**.
- **While it installs**: a progress bar with the percentage of the download
  (MB done, speed, time left; for extensions, which one of how many), then
  "Checking the files…" and "Installing…". **Cancel** stops it until it
  starts writing (the new `/usr`, or an extension): nothing on the system
  has changed until then. The computer stays usable, and closing the app
  does not stop the update: opening it again shows where it is.
- **At the end**: a new version asks for a restart (**Restart Now**);
  extensions are in use at once, except those with kernel modules, which
  ask for a restart too. Any error is shown as xctl reports it.
- **Preferences** (menu ☰): the channel (Stable, Testing) and how often to
  look for updates (every 6 hours, every day, every week, never).
- **Restart into Recovery…** (menu ☰): asks for confirmation, then restarts
  into Recovery once (`xeeonos-restart-recovery.service`, the same as
  `sudo xctl recovery --yes`).

**Password.** Installing, cancelling and changing the preferences always
ask for the password of an administrator, whoever is at the computer (an
administrator types their own); polkit remembers it for 5 minutes, so one
update does not ask twice.

## How it works

```text
xeeonos-update-check.timer ──> xctl update --check            (root)
                               └─ /var/lib/xeeonos/update-available
                           ──> xctl update --extensions --check
                               └─ /var/lib/xeeonos/extensions-update-available
xeeonos-update-notify.path (user) ──> xeeonos-update --notify ──> notification
app ──StartUnit/StopUnit (D-Bus, polkit)──> xeeonos-update.service
                                            xeeonos-update-extensions.service
                                            └─ xctl update [--extensions]  (root)
                                               └─ /run/xeeonos-update/status
app <── reads the status file twice a second
preferences ──StartUnit──> xeeonos-update-channel@<stable|testing>.service
                           xeeonos-update-check-interval@<6h|1d|7d|off>.service
```

- **No root in the app.** It asks systemd to start (or stop) the services
  above; the polkit rule
  `/usr/share/polkit-1/rules.d/50-xeeonos-update.rules` answers
  `auth_admin_keep` for exactly those. The services install only what is
  signed by XeeonOS, as always.
- **The status file** `/run/xeeonos-update/status`, written by xctl when
  `XCTL_STATUS` names it (never half-written), one `key=value` per line:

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

- **The check interval**: `sudo xctl update --set-check-interval
  6h|1d|7d|off` writes a drop-in for the timer
  (`/etc/systemd/system/xeeonos-update-check.timer.d/xeeonos-interval.conf`;
  1d is the timer's own), or turns it off.
- **The notification** is a user service (`xeeonos-update-notify.path`
  watches `update-available`; `.service` also runs at login), started with
  every GNOME session (`graphical-session.target.wants`). What was notified
  last is kept in `~/.local/share/xeeonos/update-notified`.

## Languages

The texts are written in English, and translated with gettext:
`apps/update/po/<language>.po` (Italian: `it.po`), compiled into the image
by `mkosi.profiles/gnome/mkosi.build.chroot`. The app follows the language
of the system. To add a language, or after changing texts:

```sh
cd apps/update
xgettext --language=C --keyword=tr --from-code=UTF-8 --add-comments=Translators \
    --no-location --package-name=xeeonos-update -o po/xeeonos-update.pot src/main.rs
msgmerge --update po/it.po po/xeeonos-update.pot     # or msginit for a new one
```

The menu entry's name and description are translated in the `.desktop` file
(`Name[it]=`).

## Tests (CI)

- Desktop: the app starts in the GNOME session; its Italian translation and
  menu entry; the notification unit is active, notifies system extensions,
  and a new version before them; polkit asks for the password (and keeps
  it); both update services write the status file (`phase=failed` with
  xctl's error, from a source that does not exist); the check interval
  6h, off, 1d.
- Update: a real update over HTTP with `XCTL_STATUS`: the status file goes
  through the download (with a percentage) and the installation, and ends
  with `phase=done` and the new version.
