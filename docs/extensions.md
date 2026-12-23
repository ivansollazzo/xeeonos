# System extensions

The system image is sealed: nothing can be installed into `/usr`. A system
extension adds software to it anyway, without breaking the seal: it is a
small read-only image of its own (a `.xext` file: a
[systemd extension image](https://uapi-group.org/specifications/specs/extension_image/)
with a XeeonOS manifest inside), laid over `/usr` at every boot
(`systemd-sysext`, from the initrd: see "When they are laid over `/usr`").
That happens before the system starts, so the kernel modules, module
options and device rules of an extension are already there when the
drivers load: a driver replaced by an extension is never loaded in its
stock version first.

```
xctl extensions list                      # installed ones and their state, then those
                                          # available for this version
xctl extensions list --installed          # only the installed ones (--available: only the others)
xctl extensions search docker             # find by name or description
sudo xctl update --extensions             # bring downloaded extensions up to date (--check: only look)
sudo xctl extensions enable docker        # download (signed) and turn on
sudo xctl extensions disable docker       # turn off
sudo xctl extensions enable docker gaming # several at once (disable too)
sudo xctl extensions remove docker        # turn off and delete
sudo xctl extensions install my.xext      # from a file: not verified, asks first
```

Changes take effect **at once**, without restarting: the extensions are
laid over `/usr` again (`systemd-sysext refresh`), and the extension's
services start or stop and its hooks run in the running system. Two
exceptions wait for the next restart: an extension with `Live=no` (one that
brings kernel modules, which cannot be swapped in a running system) and any
change made with `--no-apply` (enable, disable, install). Programs already
running from an extension that is turned off keep running until they exit.

**Several at once** (`enable a b c`, `disable a b c`): every name is checked
first, and a name that is neither on this computer nor published changes
nothing (a typing mistake). Then one question covers them all: the
extensions they need, those turned off because they cannot be on together,
special ones being turned off, and those that start only at the next
restart. Two names that cannot be on together stop the command before
anything changes. The downloads come one after another, and the extensions
are laid over (or taken away from) `/usr` with a single refresh; if they do
not fit together, they are laid one by one to leave out only the one that
does not fit. One that cannot be downloaded or laid is left out, with the
extensions that need it, and the others go on: a summary at the end says
how each one ended, and the command fails if any did.

`xctl extensions list` shows two sections: **Installed** (included,
downloaded, from a file) and **Available for XeeonOS <version>** (the
running version); `--installed` and `--available` show only one of them,
and `xctl extensions search <text>` looks in both, by name and description.
The second one is read from the extensions' registry: the manifests
(`<name>.conf`) published next to the images and listed in the signed
`SHA256SUMS`, so an extension added to xeeonos/extensions later shows up
without a system update. Without a network, or with `--offline`, only the
first section is shown.

## Kinds

| Kind | Where it comes from | Can be |
| --- | --- | --- |
| Included | inside the system image (`/usr/lib/xeeonos/extensions/<name>.xext`): sealed and updated with the system, on from the start, also when installed from the ISO without a network | turned off and on |
| Optional | built for every version by the repository [xeeonos/extensions](https://github.com/xeeonos/extensions) and published as `ghcr.io/xeeonos/extensions:<version>` (`xeeonos_<version>.<name>.xext` and its manifest `<name>.conf`, signed with the update key) | downloaded, turned on and off, removed |
| From a file | `sudo xctl extensions install <file.xext>`: anything, not signed and not checked by XeeonOS (a warning says so) | turned on and off, removed |

**Special** extensions take away something the rest of the system relies on
when they are turned off: XeeonOS shows a warning and asks first.

Every extension is built for one exact version of XeeonOS, from the same Arch
snapshot. `sudo xctl update` also downloads the new version's copy of the
optional extensions that are on, and keeps the old one for going back
(`xctl rollback`). Every XeeonOS build tells xeeonos/extensions, which builds
and publishes its extensions by itself soon after; until they are out,
`sudo xctl update` waits (installs nothing and says why), so an update never
takes an extension away. An extension from a file made for another version is left
out at boot (`xctl extensions list` still shows it).

Recovery always starts without extensions.

## The extensions

| Name | Kind | What |
| --- | --- | --- |
| `flatpak` | included, special | Applications from Flathub, GNOME Software (see [flatpak.md](flatpak.md)) |
| `printing` | included, special | Printers: CUPS, network printers, Printers page (see [printing.md](printing.md)) |
| `scanner` | included, special | Scanners: SANE, driverless scanning (network and USB), Document Scanner (see [scanner.md](scanner.md)) |
| `podman`, `distrobox`, `docker`, `rocm`, `rocm-sdk`, `thermald`, `tlp`, `dev-tools`, `thinkpad-t14-amd-touchpad` | optional | see [xeeonos/extensions](https://github.com/xeeonos/extensions) |
| `ci-hello` | optional, CI only | the test extension of `tools/ci/extensions.sh` |

## Making one

The included ones are here, the optional ones in xeeonos/extensions, made
the same way. One directory per extension in `extensions/<name>/`:

- `extension.conf`, the manifest (shell syntax):
  - `Description=`, shown by `xctl extensions list`;
  - `Title=`, the name people read in Settings ("Virtual
    Machines"; default: the extension's name), and `Icon=`, a symbolic
    icon of the icon theme (default: `application-x-addon-symbolic`);
  - `Special=yes|no`, `Default=yes|no` (yes: included in the system image);
  - `Packages=`, Arch packages: only what the system does not already have
    goes into the extension;
  - hooks, what it does to the system besides adding files:
    - `Enable=`, units to start with it (`docker.socket`);
    - `Disable=`, units of the system stopped and masked while it is on
      (masked for the current boot only, in `/run`: turned off, it leaves
      nothing behind);
    - `Setup=`, a script run once, when it is first turned on (at once, or
      at the next boot);
    - `Cleanup=`, a script run when it is turned off or removed (only if
      its `Setup=` ran), to undo what `Setup=` did; turned on again,
      `Setup=` runs again;
    - `Boot=`, a script run at every boot with it on (and when it is
      turned on);
  - dependencies:
    - `Requires=`, extensions it needs (one or more): turning it on asks
      to turn them on too (downloading them); turning one of them off, or
      removing it, asks and turns this one off too. At boot, an extension
      whose requirements are not all in place is left out, with a message.
      `xctl extensions list` shows them ("needs: ...");
    - `Conflicts=`, extensions that cannot be on together with it (named
      on either side): turning it on asks to turn them off;
  - `Live=no` for an extension that brings kernel modules: turning it on
    or off waits for the next restart.

    The scripts are file names in `files/usr/lib/xeeonos/extensions/<name>/`
    (executable), run as root with `XEEONOS_EXTENSION=<name>`; a failing
    script is reported and the boot goes on.
- `files/`, files of its own (only under `/usr`; defaults for `/etc` go in
  `/usr/share/factory/etc`, with a `tmpfiles.d` line that links or copies
  them).
- `build.sh` (optional), an extra build step.

`tools/ext/mkext.sh` builds them (CI builds the included ones before the
system). It is the only build tool for extensions: the optional ones of
xeeonos/extensions are built with it too, by that repository's own
workflow (`.github/workflows/extension.yml` there), which also checks each
image (`tools/ext/check.sh`) and tries it in a virtual machine
(`tools/ext/boot-check.sh`), then publishes it. Only xeeonos/extensions
builds and publishes the optional extensions. Only `/usr`
is laid over the system: what packages put in `/etc` moves to
`/usr/share/factory/etc`, `/opt/<x>` to `/usr/lib/xeeonos/opt/<x>` (with a link
back), directories in `/var` become `tmpfiles.d` lines. The packages' own
install hooks do not run: what they would do at install time is done when
the extensions are laid over `/usr` (`xctl extensions activate`, and when one
is turned on or off): users (`systemd-sysusers`), device rules, units, and
the settings of their applications (GSettings schemas, compiled with the
system's into `/run/xeeonos/gsettings`, where `GSETTINGS_SCHEMA_DIR` points:
without them GNOME Software or Document Scanner would not start). A boot that
lays the same extensions as the boot before (same version, same images:
`/var/lib/xeeonos/extensions-activated`) skips `systemd-sysusers` and copies
the settings compiled then (`/var/cache/xctl/gsettings`) instead of compiling
them again. Their icons
are found because the system has no index of the hicolor icon theme
(`icon-theme.cache`): GTK and GNOME Shell read its folders, where the
extensions' icons are, instead of an index made without them.

### When they are laid over `/usr`

Right after the disk is opened, still in the initrd, before the switch to
the system (`xeeonos-extensions-early.service` of the initrd,
`/usr/lib/xeeonos/extensions-early`). The system's own `xctl` chooses them
(`chroot /sysroot xctl extensions activate --initrd`: the extensions that
are on, for the version that is starting, their links made in
`/run/extensions`) and `systemd-sysext --root=/sysroot` lays them over
`/sysroot/usr`. Nothing is put into the initrd: only `/usr` changes, as
always. So the service manager, its generators, udev, `systemd-sysusers`,
`systemd-tmpfiles` and every unit start with the extensions already in
`/usr`, as if they were part of it: their units, device rules, kernel
modules (`modprobe.d`, `modules-load.d`), `sysctl.d` and `binfmt.d` files
count from the start, with nothing loaded again later.

The same step masks, in `/run`, the system units that their `Disable=`
lists (the initrd's `/run` becomes the system's): the system starts
without them, they are never started and then stopped.

A mark (`/run/xeeonos/extensions-early`) tells `xctl extensions activate`
that they are in place. It runs as `xeeonos-extensions.service`, in the
ordinary place of the start: after the system's own setup
(`sysinit.target`: file systems, udev and its pass over the devices,
users, tmpfiles) and before the services (`basic.target`), so before the
login screen and the first-boot setup too. Nothing in `sysinit.target`
waits for it: it cannot hold the start of devices (a 90 s wait for the TPM
once came from an extensions service ordered before udev). It checks that
the extensions over `/usr` are the ones it wants, then does the rest:
users (if they changed), settings (GSettings), `Setup=`, `Boot=`,
`Enable=`. If the initrd could not lay them (a broken image, a missing
module: the reason is in the journal), or laid others, `xctl` lays them
itself and applies what the system's setup did without them: their files
in `/etc` and `/var` (tmpfiles), units, device rules (applied again to the
devices already there); drivers already loaded stay so until the next
start. An extension from a file that does not fit is left out. Never a
failed or delayed boot. Not in Recovery (no extensions there). Turning one
on or off later works in the running system.

### Rules for every extension

What the system does and when:

1. In the initrd, before anything starts: the extensions that are on are
   laid over `/usr`; the units of their `Disable=` are masked for the boot.
2. From then on an extension is part of `/usr`: its units and their
   `.wants` links, device rules, kernel modules with `modprobe.d` and
   `modules-load.d`, `sysctl.d`, `sysusers.d`, `tmpfiles.d` and `binfmt.d`
   count from the first moment, as the system's own files.
3. After `sysinit.target`, before `basic.target`: `Enable=` units started,
   `Setup=` (once) and `Boot=` (every boot) run, settings prepared.
4. If the initrd could not: as in 3, after laying them and applying their
   files, units and device rules; drivers already loaded stay until the
   next start.

What an extension does: only files in `/usr`; static files rather than
scripts (`sysctl.d` rather than a `Boot=` script, `.wants` links or
`Enable=` to start units, `Disable=` to turn system units off); `Setup=`
and `Boot=` only for what a file cannot do (a firewall port). `Live=no`
when it needs its drivers at boot.

What an extension must not do: unload or reload kernel modules, restart
udev, order itself before udev or count on an order relative to
`xeeonos-extensions.service`, ship services that repair a boot where it
came late.

An extension from outside: any `systemd-sysext` image whose
`usr/lib/extension-release.d/extension-release.<name>` says `ID=xeeonos` and
`SYSEXT_LEVEL=<version>` (or `ID=_any`), with its manifest in
`usr/lib/xeeonos/extensions/<name>.conf`.

## Tests

`tools/ci/extensions.sh`: the included ones are on; turning off a special one
asks; ci-hello (unknown to the system before) is listed among those that can
be downloaded, is downloaded with a valid signature and its manifest, works,
runs its hooks (Setup once, Boot, Disable masks a unit, Cleanup when
removed), and is installed again from its file with the warning; an
included one cannot be removed.
`included-extensions.sh` tests what the included ones bring (Flatpak,
printing, scanners), in one boot.
