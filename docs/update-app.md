# Aggiornamento XeeonOS

The app that installs system updates on the GNOME desktop
(`apps/update`, GTK 4 + libadwaita, in Rust). It does no update work
itself: `xctl` does, exactly as `sudo xctl update` in a terminal
([updates.md](updates.md)).

## What the user sees

- **A notification** "È disponibile XeeonOS 26.12.2" when the daily check
  finds a new version (xeeonos-update-check.timer, 10 minutes after the
  start and then once a day: `xctl update --check`). Each version is
  notified once; "Apri" opens the app.
- **The app** (Activities → "Aggiornamento XeeonOS"): the running version,
  the new one (with a link to its release notes, for stable versions) and
  **Installa**. While it installs: a progress bar with the percentage of the
  download (MB done, speed, time left), then "Verifica dei file…" and
  "Installazione…". The computer stays usable, and closing the app does not
  stop the update: opening it again shows where it is.
- At the end: "XeeonOS 26.12.2 è pronto" and **Riavvia ora**. Any error is
  shown as xctl reports it; nothing on the system was changed.

## How it works

```text
xeeonos-update-check.timer ──> xctl update --check (root)
                                  └─ /var/lib/xeeonos/update-available
xeeonos-update-notify.path (user) ──> xeeonos-update --notify ──> notification
app "Installa" ──StartUnit (D-Bus, polkit)──> xeeonos-update.service
                                               └─ xctl update (root)
                                                  └─ /run/xeeonos-update/status
app <── reads the status file twice a second
```

- **No root in the app.** It asks systemd to start
  `xeeonos-update.service` (`xctl update` with `XCTL_STATUS` set). polkit
  decides who may: an administrator (group `wheel`) in the active session at
  the computer, without a password
  (`/usr/share/polkit-1/rules.d/50-xeeonos-update.rules`); anyone else is
  asked for the password of an administrator. The service installs only a
  version signed by XeeonOS, as always.
- **The status file** `/run/xeeonos-update/status`, written by xctl (never
  half-written), one `key=value` per line:

  ```text
  phase=download        check, download, verify, install, done,
                        up-to-date, waiting (extensions not published yet), failed
  version=26.12.2
  percent=48            downloads only: of all the files of the update
  detail=...            failed: the error; waiting: the extensions
  bytes=812000000       downloads only: done, of total, per second
  total=1674000000
  rate=9800000
  ```

- **The notification** is a user service (`xeeonos-update-notify.path`
  watches `update-available`; `.service` also runs at login), started with
  every GNOME session (`graphical-session.target.wants`). The last version notified is kept in
  `~/.local/share/xeeonos/update-notified`.

The texts are in Italian for now (translations later). Later: a page in
GNOME Settings, and smaller downloads (delta updates).

## Tests (CI)

- Desktop: the app starts in the GNOME session; the notification units are
  on; polkit lets the administrator's session start the update service; the
  service writes the status file (`phase=failed` with xctl's error, from a
  source that does not exist).
- Update: a real update over HTTP with `XCTL_STATUS`: the status file goes
  through the download (with a percentage) and the installation, and ends
  with `phase=done` and the new version.
