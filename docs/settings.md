# Settings

The settings of XeeonOS itself are pages of GNOME Settings (Impostazioni
in Italian): XeeonOS ships its own build of gnome-control-center, Arch's
package of the same version with the XeeonOS pages added
([desktop/gnome-control-center/README.md](../desktop/gnome-control-center/README.md)).
The pages change nothing themselves: `xctl` does, exactly as in a terminal
([updates.md](updates.md), [extensions.md](extensions.md)). There is no
separate XeeonOS app.

| Where | Page | xctl |
| --- | --- | --- |
| Overview (first row, alone) | the computer (name, model, system, as in About) and the state of the system: Updates (with Install / Restart Now), Extensions, Security, Disk Health, Snapshots, Battery; each row opens its page | `status --json`, `extensions list --json --offline` |
| System | **Updates** (first row; a dot on it and on System while an update waits for the person) | `update`, `channel`, `update --set-check-interval` |
| System | **Extensions** | `extensions list --json`, `extensions enable/disable` |
| System | **Snapshots**, **Disk Health**, **Startup & Recovery** (after GNOME's rows) | `snapshots`, `health`, `boot-menu`, `rollback`, `recovery`, `report` |
| System > About | channel, sealed system, Arch snapshot, packages | `status --json` |
| System > Secure Shell | GNOME's switch runs `ssh-server on/off` (server and port 22) | `ssh-server` |
| Privacy & Security | **Disk Encryption**, **Firewall** | `encryption`, `firewall` |
| Power | **Hibernation** group (hibernate after suspend) | `power` |
| Appearance | **Glass Effect** (between Accent Color and Background): on/off, each part, apps designed for GNOME | none: GSettings `io.github.xeeonos.desktop` ([desktop.md](desktop.md)) |
| Desktop (after Appearance) | icons on or off, size, layout (aligned to grid, arranged automatically with sort order, free), group by type, home folder, trash, drives | none: GSettings of XeeonOS Desktop Icons |
| Dock (after Desktop) | size, position, when it hides (automatic: when a window covers it, always, never), dots of open apps, trash | none: the dock's own GSettings |

Opened from its icon, Settings always starts on the **Overview**, not on
the page used last; a page asked by name (below) opens that page. A page
opened from the Overview slides in over it, like a GNOME subpage, and going
back (two-finger swipe, the back arrow, Alt+Left, the mouse back button)
slides back to the Overview, also from a subpage of System. The
Overview says only what the pages say, in their words: Security is the
disk password (Disk Encryption), the firewall (Firewall) and Secure Boot
(the same EFI variable as GNOME's Device Security); Battery is GNOME's
Power text, shown only on computers with a battery. Our pages follow
GNOME's layout: what a page is about is the page's description at its
top, our rows go in GNOME's groups (Disk Encryption and Firewall in
Privacy's System group, channel and packages in About's Software
Information), indicators sit before the arrow.

GNOME's own "Software Updates" row of System is replaced by Updates. A
page opens from a terminal or a notification with
`gnome-control-center system xeeonos-updates` (also `xeeonos-extensions`,
`xeeonos-snapshots`, `xeeonos-health`, `xeeonos-recovery`),
`gnome-control-center privacy xeeonos-encryption` (or `xeeonos-firewall`)
`gnome-control-center background xeeonos-glass`,
`gnome-control-center desktop-icons` and `gnome-control-center dock`
(and `gnome-control-center overview`).

The Dock row is there only while XeeonOS Dock is on: turning the dock off
(Extensions app, `gnome-extensions disable`, or all extensions off) hides
it at once, turning it on shows it again, as GNOME hides Mobile Network
without a modem. The Desktop row works the same way with XeeonOS Desktop
Icons; its "Desktop Icons" switch only hides the icons (the extension
stays on, the row stays).

## Updates

- **A notification**, once each, shown as coming from Settings (its name
  and icon: the hint `desktop-entry=org.gnome.Settings`):
  - "XeeonOS 26.12.2 is available" when the background check
    (xeeonos-update-check.timer: 10 minutes after the start, then once a
    day, or never if the person turns it off) finds a new version. It comes
    before extensions: installing it also brings the system extensions
    turned on, built for it.
  - Otherwise "System extension updates available" with their names, when
    the extensions turned on have a newer build for the running version.
  - "System extensions are ready" when extensions turned on, off or
    updated wait for a restart to take effect, with **Restart Now**.
  - "XeeonOS 26.12.2 is ready" when a new version is installed and waits
    for the restart (from Settings, or `sudo xctl update` in a terminal),
    with **Restart Now**. It comes before the others.

  "Open" (or a click) opens the Updates page.
- **The top bar** (XeeonOS Shell, [desktop.md](desktop.md)): an icon while
  an update (system or extension, also an extension being turned on) is
  downloaded or installed, when an update is available, and when an update
  or an extension is ready for the restart. Clicking it opens the Updates
  page.
- **The page**:
  - the running version and channel, and when it last looked;
  - a new version: the running one, the new one and **Install**;
  - new builds of system extensions: the list, each with why (newer build,
    not downloaded yet), and **Update System Extensions**;
  - a version installed and waiting for the restart: **Restart Now** (it is
    not offered again before the restart);
  - **Channel** (Stable, Testing) and **Check Automatically** (once a day,
    or off).
- **While it looks or installs**: a spinner and what it is doing; a
  progress bar only while it downloads, with the percentage (MB done,
  speed, time left; for extensions, which one of how many), then "Checking
  the files…" and "Installing…". Up to date: a check mark in a circle
  (`xeeonos-up-to-date-symbolic`). **Cancel** stops it until it starts
  writing (the new `/usr`, or an extension): nothing on the system has
  changed until then. Closing Settings does not stop the update: opening
  the page again shows where it is.
- **At the end**: a new version asks for a restart (**Restart Now**);
  extensions are in use at once, except those that ask for a restart. Any
  error is shown as xctl reports it.

## Extensions

- **Installed**: the included ones (tag *Included*), those downloaded and
  those installed from a file, each with its switch. *Restart needed*: the
  change happens at the next restart.
- **Available for XeeonOS <version>**: those published for the running
  version, not downloaded yet; **Install** downloads and turns one on.
- Before a change, the page says what xctl would ask in a terminal:
  extensions it needs (turned on too), extensions in conflict (turned off),
  a special extension (Flatpak, Printing: what stops working), extensions
  that need the one turned off. Then the switch moves at once, with the
  progress on its row ("Turning on…", "Downloading 42%", "Turning off…").
- Several at once: a change asked while another runs waits in a queue
  (*Queued*, with a button that takes it out). Its questions come at the
  click, against the state the queue will leave, so the queue then goes on
  by itself, one extension after another (each its own
  `xeeonos-extension-*@<name>.service`). One that fails says why on its row
  (**Retry**) and the others go on; at the end a toast sums up ("2 turned
  on, 1 did not work · ROCm from the next restart"). If the password is
  not given, the queue stops. polkit remembers the password for a few
  minutes: a very long queue may ask again.
- A search box filters by name and description.

The list comes from `xctl extensions list --json`: first with `--offline`
(only this computer, so the installed ones show at once), then without.
`Title=`, `Description=` and `Icon=` of an extension's manifest give its
name, description and icon ([extensions.md](extensions.md)); titles and
descriptions are translated with the pages' own texts
(`desktop/gnome-control-center/po/extensions.txt`).

## The other pages

- **Disk Encryption**: the disk is always encrypted; **Ask for the Password
  at Startup** (`xctl encryption on|off`), **Change Password…**, **New
  Recovery Key…**, and **Unlock Automatically** with the TPM (`xctl
  encryption tpm on|off`, while a password is set and Secure Boot is on).
  The page reads the state from `/var/lib/xeeonos/encryption`
  (written at boot by `xeeonos-encryption-state.service` and by xctl), so
  it needs no root to show it ([encryption.md](encryption.md)).
- **Firewall**: closed to incoming connections; the open ports and
  **Open a Port…** (`xctl firewall allow|deny`). Only the ports opened by
  hand have a close button: 22 while the SSH server is on, 53317 of Sharing
  and what the included extensions open (printing, scanner) close with what
  opened them.
- **Snapshots**: the copies of the data partition, and **Take Now**; bringing one back happens in Recovery
  ([snapshots.md](snapshots.md)).
- **Disk Health**: what the daily check found, and **Check Now**.
- **Startup & Recovery**: how long the boot menu is shown, **Go Back to the
  Previous Version** (`xctl rollback`), **Restart into Recovery**
  (`xeeonos-restart-recovery.service`), **Create a Report** (`xctl report`).
- **Hibernation** (Power): hibernate after some hours of suspend, or never
  (`xctl power`).

**Password.** Every change asks for the password of an administrator,
whoever is at the computer (an administrator types their own); polkit
remembers it for 5 minutes. Restart into Recovery is the exception: an
administrator at the computer (local, active session) restarts without
it, because Recovery asks for an administrator's password first anyway
(docs/recovery.md), as when it is picked in the boot menu. The Dock and Desktop pages need none: their
settings are the person's own.

## How it works

```text
xeeonos-update-check.timer ──> xctl update --check            (root)
                               └─ /var/lib/xeeonos/update-available
                           ──> xctl update --extensions --check
                               └─ /var/lib/xeeonos/extensions-update-available
xeeonos-update-notify.path (user) ──> xeeonos-update-notifier ──> notification
Settings ──StartUnit/StopUnit (D-Bus, polkit)──> xeeonos-update.service
                                            xeeonos-update-extensions.service
                                            └─ xctl update [--extensions]  (root)
                                               ├─ /run/xeeonos-update/status
                                               └─ /var/lib/xeeonos/update-installed
Settings ──StartUnit──> xeeonos-extension-enable@<name>.service
                   xeeonos-extension-disable@<name>.service
                   └─ xctl extensions enable|disable <name> --yes  (root)
                      └─ /run/xeeonos-extension/status
Settings, XeeonOS Shell <── read the status files
other pages ──pkexec (polkit)──> xctl channel set, update --set-check-interval,
                                 encryption, firewall, ssh-server, snapshots,
                                 health, boot-menu, rollback, report, power   (root)
pages <── xctl status --json, xctl extensions list --json  (no root)
```

- **No root in Settings.** For updates and extensions it asks systemd to
  start (or stop) the services above; the polkit rule
  `/usr/share/polkit-1/rules.d/50-xeeonos-update.rules` answers
  `auth_admin_keep` for exactly those (closing Settings does not stop
  them). Every other change runs `pkexec /usr/bin/xctl …`: the polkit
  action `io.github.xeeonos.xctl`
  (`/usr/share/polkit-1/actions/io.github.xeeonos.xctl.policy`) asks for
  the password of an administrator and keeps it for 5 minutes. Passwords
  (disk encryption) go to xctl on its standard input, never on its command
  line. The services install only what is signed by XeeonOS, as always.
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
  `update-installed` and `/run/xeeonos/extensions-restart`; the `.service`
  also runs at login), started with every GNOME session
  (`graphical-session.target.wants`): `xeeonos-update-notifier`
  (`apps/update-notifier`, Rust). It stays while its notification is shown
  (so its buttons work and a newer state replaces it), then ends. What was
  notified last is kept in `~/.local/share/xeeonos/update-notified`.
  Its buttons start no process of their own: Restart Now asks logind
  (`Reboot`) and Open asks Settings (D-Bus activation, `launch-panel`),
  because clicking also closes the notification, the notifier then ends,
  and its service stopping would kill a child `systemctl reboot`.

## Languages

The texts are written in English and translated with gettext in the
domain `xeeonos-settings`: `desktop/gnome-control-center/po/<language>.po`
(Italian, German, French, Spanish, Portuguese of Brazil), for the pages,
the notifications and the extension manifests; `po/update.sh` there
refreshes them. GNOME's own texts keep GNOME's translations. See
[translations.md](translations.md).

## Tests (CI)

- Desktop: screenshots of the Updates page with a version waiting for the
  restart, of the Extensions page, of the Dock page, of the Desktop page, of the Glass Effect
  page (Settings listed among the apps designed for GNOME), and of Settings once
  XeeonOS Dock is turned off (no Dock row); gnome-control-center starts;
  the translations in every language and the icons are there; the polkit
  action for xctl asks for an administrator; the old app is gone; the
  notifier follows the state files (system extensions, a new version
  before them, extensions waiting for a restart, and a version installed
  before all); `xctl extensions list --json` lists the included extensions
  with their titles; polkit asks for the password for the update services
  (and keeps it); both update services and the extension service write
  their status file (`phase=failed` with xctl's error); the check interval
  6h, off, 1d.
- Update: a real update over HTTP with `XCTL_STATUS`: the status file goes
  through the download (with a percentage) and the installation, and ends
  with `phase=done` and the new version.
- A snapshot pull request with a new gnome-control-center fails to build
  when one of the patches no longer applies.
