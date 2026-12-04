# First boot

At the first boot, before the login prompt, the setup opens: the graphical
**XeeonOS Assistant** ([assistant.md](assistant.md)) with a desktop module
(GNOME), otherwise, or without graphics, `xctl setup` in black and white
dialog windows ("Back" goes to the previous step). Both ask the same:

- the **language** (a short list, or any other locale name such as
  `nl_NL.UTF-8`: every language is in the image) and the **keyboard
  layout** (suggested from the language), only if the installer did not
  already ask them (it writes them to `EFI/xeeonos/locale` on the boot
  partition);
- the **time zone** (suggested from the language; region, then city);
- the **network**: a wired or Wi-Fi connection, automatic (DHCP) or with a
  manual address, gateway and DNS (`xctl network`, see below); "Done" skips
  it;
- the **default applications**, only with a desktop that has a list (GNOME)
  and the extension `flatpak`: install them from Flathub or not
  ([flatpak.md](flatpak.md));
- the **computer name**;
- the **first user**: full name, user name, password, and whether it is an
  administrator (member of `wheel`, can use `sudo`);
- the **disk password**, only if it was chosen in the installer: the account
  password or another one, and, with a TPM and Secure Boot on, whether the
  security chip unlocks the disk by itself. The recovery key is shown once
  at the end; in the graphical setup "Next" works only after ticking "I
  saved the key in a safe place" ([encryption.md](encryption.md)).

Language, keyboard and time zone take effect as soon as they are chosen:
after choosing the Italian keyboard, the next answer is already typed with
it. The account is created at the end.

The root account stays locked: administrators use `sudo`.

Everything is written to `/etc` and `/home` on the data partition; the sealed
`/usr` is not touched. The setup runs again after a factory reset
([recovery.md](recovery.md)), until it completes once
(`/var/lib/xeeonos/setup-done`). After that, `xctl setup` refuses to run:
change the settings one by one as below.

## Changing things later

- Language: `sudo localectl set-locale LANG=de_DE.UTF-8` (from the next
  login). Every UTF-8 language is installed; nothing to generate.
- Keyboard: `sudo localectl set-keymap de`.
- Time zone: `sudo timedatectl set-timezone Europe/Berlin`.
- Computer name: `sudo hostnamectl hostname my-pc`.
- Network: `sudo xctl network` (the same window as in the setup), or
  `nmtui`. Without a terminal:
  `sudo xctl network ethernet --address 192.168.1.20/24 --gateway 192.168.1.1 --dns 1.1.1.1`,
  `sudo xctl network ethernet --dhcp`,
  `sudo xctl network wifi "My network" --password ...`,
  `xctl network status`.
- Users: `useradd`, `passwd`, `usermod -aG wheel <user>` as usual.

With GNOME the same settings are in Settings.

## Unattended setup

Pass the answers as the system credential `xeeonos.setup`, a file of
`key=value` lines:

```
language=it_IT.UTF-8
keyboard=it
timezone=Europe/Rome
hostname=my-pc
user=ivan
fullname=Ivan
password=...
admin=yes
```

`keyboard`, `timezone`, `hostname`, `fullname`, `admin` and `apps`
(`yes`, the default, or `no`: the default applications) are optional.
`encrypt=yes` turns the disk password on (with `disk_password=`, or the
account password); the recovery key is printed on the console. CI
uses this (`tools/boot-test.sh --setup <file>`, which adds `apps=no`
unless the test says otherwise: the CI never downloads them).

The graphical setup collects the answers and passes them to
`xctl setup --answers FILE --key-file FILE` (the same keys as below, plus
`tpm=yes`; the recovery key is written to the key file and shown).
`xctl setup --info` tells it what to ask (JSON: languages, keyboards, time
zones, the installer's choices, whether a disk password was chosen).

## What is not in the image

XeeonOS changes only as a whole (`xctl update`), so Arch's tools for
installing and configuring packages are removed at the end of the build:
pacman and its configuration, the mirror list and keyring, the package
database, pacman hooks, `locale-gen`. Files only used to compile programs
(`/usr/include`, static libraries, pkg-config files) are removed too:
development happens in containers (extension distrobox).

`xctl packages [name]` lists the packages of the running version, with
their versions; the same list is published with every update
(`xeeonos_<version>.manifest`).
