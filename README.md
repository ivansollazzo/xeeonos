# XeeonOS

XeeonOS is an image-based Linux distribution based on the packages of
[Arch Linux](https://archlinux.org), built around three principles:

- **Immutability**: the system is a sealed, read-only image; updates are atomic, with automatic rollback.
- **Simplicity**: one way to do each thing, and a system that updates and repairs itself.
- **Speed**: fast boot, a responsive desktop, fresh packages.

> Status: early development (Phase 1). Not ready for daily use.

## Branches

The channel is the branch name (see [docs/updates.md](docs/updates.md)):

| Branch | Channel | Version example |
| --- | --- | --- |
| `testing` (default branch) | What comes next: new features, new Arch snapshots; every merge published | `26.12-testing.7` |
| `stable` | Fixed versions: a pull request ("Create new stable", or a backport); every merge is published | `26.12.1`, `26.12.2` |

Changes enter a branch only through a pull request with green CI; work branches
are deleted after merge. CI builds everything once, then runs one test job per
feature in parallel ([tools/ci/](tools/ci/README.md)). `tools/version.sh`
makes the version: the month (YY.MM), the channel and the CI run number, or
the stable number YY.MM.S.

## Modules

XeeonOS is assembled from independent modules: core modules in `mkosi.conf.d/`
are always included, optional ones in `mkosi.profiles/` are picked with
`mkosi --profile=...`. See [docs/modules.md](docs/modules.md).
How to keep working on it: [docs/handoff.md](docs/handoff.md).

## Building

XeeonOS is built with [mkosi](https://github.com/systemd/mkosi) (v27.1) from a dated
snapshot of the Arch Linux Archive, set in `mkosi.conf`. mkosi uses its own Arch tools
tree, so you can build from any Linux distribution.

```sh
mkosi --force --profile=gnome,audio build    # sealed disk image with the GNOME desktop:
                                             # mkosi.output/xeeonos_<version>.raw
                                             # (without --profile: no desktop, text console only)
tools/boot-test.sh mkosi.output/xeeonos_26.11-dev.0.raw   # first boot in QEMU + `xctl status --check`
```

To produce the live ISO (needs `dosfstools`, `mtools`, `xorriso`):

```sh
mkosi --force --profile=live build   # mkosi.output/xeeonos_<version>.efi
tools/mkiso.sh mkosi.output/xeeonos_26.11-dev.0.efi xeeonos.iso
tools/boot-test.sh xeeonos.iso       # optional: boot it in QEMU
```

## Disk layout

| Partition | Content | Created |
| --- | --- | --- |
| ESP (1 GB) | systemd-boot, one UKI per version | in the image |
| `/usr` slot A (8 GB) + verity | the OS, read-only erofs, dm-verity | in the image |
| `/usr` slot B (8 GB) + verity | empty, receives the next update | first boot |
| Data (rest of the disk) | Btrfs: `/etc`, `/var`, `/home` | first boot |

Each UKI carries the verity root hash of its `/usr`. `/etc` starts empty: vendor
defaults are linked from `/usr/share/factory/etc`, and what the administrator
writes in `/etc` wins.

## Updates

`xctl update` installs the newest version of the system's channel into the
free `/usr` slot; it starts at the next restart. Updates are published to
`ghcr.io/ivansollazzo/xeeonos` and signed; only the parts of `/usr` that
changed are downloaded (delta updates). See [docs/updates.md](docs/updates.md).
On the desktop, the app XeeonOS Control Panel (`apps/control-panel`,
"Pannello di controllo XeeonOS" in Italian) notifies a new version, or new
builds of the system extensions, installs them with a progress bar, and turns
system extensions on and off ([docs/control-panel.md](docs/control-panel.md)).

A new version gets 3 attempts to start; if they all fail, the previous version
starts again by itself. `xctl rollback` goes back on request. See
[docs/rollback.md](docs/rollback.md). The boot menu is shown for 2 seconds at
power on (`xctl boot-menu` changes it, [docs/boot-menu.md](docs/boot-menu.md)).

Every push and pull request runs the same chain of jobs in GitHub Actions,
each starting only if the previous one passed: `xctl` (format, lint, unit
tests) → build (system, next version, live image: built once) → disk tests
(first boot, A/B update, rollback, setup, Recovery) → ISO (pack, boot,
install) → publish (channel branches only). The ISO is attached to the
workflow run as the `xeeonos-iso` artifact.

## Trying the ISO

- **Virtual machine**: open the ISO in GNOME Boxes, virt-manager or VirtualBox with
  **UEFI** firmware enabled.
- **USB stick**: write it with `dd`, Etcher or Ventoy, then pick the stick from your
  PC's boot menu. XeeonOS is signed with its own Secure Boot key: turn
  Secure Boot off to try it, or enroll the XeeonOS keys
  ([docs/secure-boot.md](docs/secure-boot.md)).

The live system runs entirely from RAM (allow at least 4 GB) and opens the
graphical installer by itself (XeeonOS Assistant, `apps/assistant`,
[docs/assistant.md](docs/assistant.md)); without graphics, the text
installer `xctl install-system`. It does not touch your disks unless you
install: on a whole disk, next to another system in its free space, or
manually with a partition editor. See [docs/install.md](docs/install.md).

## First boot and Recovery

At the first boot the setup (graphical with GNOME, or `xctl setup` in
dialog windows) asks for the language and keyboard (unless the installer
did), the time zone, the network, the computer name and the first user
([docs/setup.md](docs/setup.md)). The boot menu has a **Recovery** entry
(also `sudo xctl recovery`) with a menu to reinstall, go back to the
previous version, restore a snapshot, set up the network, open an
administrator terminal, install on another disk or erase everything
([docs/recovery.md](docs/recovery.md)).
The data partition is always encrypted; a disk password can be turned on
and off at any time ([docs/encryption.md](docs/encryption.md)).

## Looking after itself

Closed to incoming connections by default (`xctl firewall`,
[docs/firewall.md](docs/firewall.md)). Before every update, settings and
users' files are saved in a snapshot that Recovery can bring back
([docs/snapshots.md](docs/snapshots.md)). A daily check says when an update
is available, and another one watches the disk's health; SSD trim, a
monthly data check, firmware updates (fwupd), compressed-memory swap with a
swap file behind it, hibernation and a guard against running out of memory
are set up out of the box, and `sudo xctl report` collects what a bug report
needs ([docs/maintenance.md](docs/maintenance.md)).

## Arch Linux

XeeonOS is built from Arch Linux packages (a dated snapshot of the Arch Linux
Archive), without Arch's package manager. It is not an official Arch Linux
product: please report problems with XeeonOS
[here](https://github.com/ivansollazzo/xeeonos/issues), not to Arch Linux.

## Roadmap

0. **Foundations**: mkosi base on Arch, CI, live ISO. *(done)*
1. **Immutable system**: A/B `/usr` partitions with dm-verity, `systemd-sysupdate`, automatic rollback, installer, Recovery, Secure Boot and TPM. *(done)*
2. **Desktop**: GNOME, Flatpak, system extensions. *(done)*
3. **Releases**: `testing` and `stable` channels, versions `YY.MM.S`. *(done: 26.12.1)*
4. Next: boot menu on real hardware, security checks, branding. *(delta updates: done)*
5. `.xapp` applications: optional extension on testing, development paused.
