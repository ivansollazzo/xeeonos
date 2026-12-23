# XeeonOS Assistant

"Assistente XeeonOS" in Italian: the graphical installer, first-boot setup
and Recovery (`apps/assistant`, GTK 4 + libadwaita, in Rust). It does no
work itself: it asks, then runs `xctl`, which does exactly what its text
version does ([install.md](install.md), [setup.md](setup.md),
[recovery.md](recovery.md)). The text versions stay: they are used when
there are no graphics.

## Where it runs

| Mode | Started by | Module |
|---|---|---|
| `--install` | the root shell of the live ISO, on tty1 (`/etc/profile.d/xeeonos-installer.sh`) | live |
| `--setup` | `xeeonos-setup.service`, at the first boot | gnome |
| `--recovery` | `xeeonos-recovery.service`, in Recovery | gnome |

Each goes through `/usr/lib/xeeonos/assistant install|setup|recovery`,
which runs the app alone on the screen in **mutter**, the compositor of
GNOME, without the rest of GNOME (no panels, no shell): the same pointer,
scaling and keyboard handling as the desktop. mutter needs a login session
on the console: the root shell of the live system, or the session that
`xeeonos-setup.service` and `xeeonos-recovery.service` open on tty1
(`PAMName=login`). It gets a session bus of its own (`dbus-run-session`).
Without a GPU (a virtual machine) everything is drawn with the CPU. The
keyboard layout chosen in the installer reaches the setup through localed,
where mutter reads it when it starts.

The text version (`xctl install-system`, `xctl setup`, `xctl recovery`)
starts instead when:

- the kernel command line has `xeeonos.text`;
- there is no graphics device (`/dev/dri/card*`), or the app, mutter or
  dbus-run-session are missing (an image without the gnome module);
- the app does not start, or ends with an error; or no window appears
  within 45 seconds (a graphics driver that hangs: mutter is stopped);
- the person chooses "Use the Text Version" in its power menu (exit code 3);
- automated tests run a command (`systemd.run=`), or the setup is
  unattended (credential `xeeonos.setup`).

Its messages go to `/run/xeeonos-assistant/log`. Closing the installer
leaves the root shell of the live system. The setup
cannot be closed. Recovery comes back when it is closed, like the text
menu.

## How it talks to xctl

Only through commands, with JSON answers:

- installer: `xctl install-system --check`, `--list-disks`,
  `--plan FILE --validate --disk-info FILE` (each change in the partition
  editor), then `--plan FILE --status-file FILE` under `systemd-inhibit` (no
  sleep, no power key). The progress file (`key=value` lines) moves the
  progress bar;
- setup: `xctl setup --info`, then `xctl setup --answers FILE --key-file
  FILE` (both files mode 0600, in `/run`);
- Recovery: `xctl recovery --info`, then `xctl recovery reinstall|rollback`,
  `xctl snapshots restore`, `xctl encryption on|off --password-stdin`,
  `xctl encryption tpm on|off`, `xctl recovery erase --yes`, with `XCTL_STATUS` for the
  progress;
- network: `nmcli` (Wi-Fi list, connect with a password).

`XEEONOS_XCTL` replaces the xctl it runs (development, with a fake one).

## Accessibility and power

The header has an accessibility menu (large text, high contrast) and a power
menu (power off, restart, text version; not in the setup). There is no
on-screen keyboard for now.

## Translations

Texts are in English in the code, inside `tr("...")`; translations are in
`apps/assistant/po/` (gettext, domain `xeeonos-assistant`, languages in
`po/LINGUAS`). The language follows the one chosen on the first page of the
installer (it changes at once), or the installer's choice in the setup.

To update them after changing texts:

```sh
cd apps/assistant/po
python3 extract.py                          # writes xeeonos-assistant.pot
msgmerge --update it.po xeeonos-assistant.pot
# translate the new or "fuzzy" entries in it.po
```

(`extract.py` reads Rust strings as Rust does; xgettext would keep the
spaces after a `\` at the end of a line.) `apps/build.sh assistant` compiles
the app and the translations into the image (called by the build scripts of
the live and gnome modules). Both apps are one Cargo workspace (`apps/`).

## Development

```sh
cd apps/assistant
cargo build
XEEONOS_XCTL=/path/to/xctl ./target/debug/xeeonos-assistant --install --tour
```

`--tour` (or `XEEONOS_ASSISTANT_TOUR=1`; on a real system the kernel
parameter `xeeonos.assistant-tour`) steps through every page by itself,
ten seconds each, changing nothing, and prints `ASSISTANT-PAGE <name>` for
each page, then closes.

## Tests

`tools/ci/assistant.sh` boots the live ISO, a fresh installed system and its
Recovery with `xeeonos.assistant-tour`: each page is saved as a screenshot
(uploaded with the boot logs, `serial-logs-assistant`) and must show a
window, not a text console.
