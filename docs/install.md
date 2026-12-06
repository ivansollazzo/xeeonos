# Installing

There are two ISOs (see [updates.md](updates.md)):

- the **full ISO** carries the system to install (`xeeonos/` on the ISO: the
  same files as an update), so installing needs no network;
- the **network ISO** (the one on GitHub Releases) carries only the live
  system: the installer downloads the system from the channel the ISO was
  built for (testing or stable), the same signed files as an update, and
  checks their signature. Without a connection it offers the network
  settings (Wi-Fi). The download (about 2 GB) is kept in memory until the
  installation is done.

The ISO can be written onto a USB stick as it is (dd, Etcher, GNOME Disks:
its file system is labeled `XEEONOS`), burnt to a DVD, or kept as a file
on a stick that starts many ISOs (Ventoy): then no device carries the
label, and the installer looks for the ISO file (any name ending in `.iso`,
up to three folders deep) on the USB and removable disks and opens the one
whose volume is labeled `XEEONOS`. The medium is looked for once (the
answer is kept in `/run/xeeonos-medium`); without one, the system is
downloaded from the channel, as with the network ISO. The stick holding the
medium is never offered as a disk to install on.

## The graphical installer

Started from the ISO, the computer opens the **XeeonOS Assistant**
([assistant.md](assistant.md)) by itself, full screen: nothing has to be
typed. Its pages:

1. **Welcome**: the language (the installer changes language at once) and
   the keyboard layout. Both are written for the installed system, so its
   first-boot setup does not ask them again.
2. **Before installing**, only when something is wrong: no UEFI, Secure
   Boot, too little memory, no disk big enough, a laptop on battery.
   Problems stop the installation; warnings can be skipped.
3. **Network**, only for the network ISO: cable or Wi-Fi.
4. **How**: erase a disk, install next to another system, or manual.
5. **Disk**: the disks with their size, model, the systems on them
   (Windows, another Linux) and why a disk cannot be used.
6. **Partitions** (manual only, see below).
7. **Disk password**: ask for a password at every start or not (the data is
   always encrypted; see [encryption.md](encryption.md)).
8. **Summary**: what will be done. If anything is erased, the disk's name
   must be typed to confirm.
9. **Installing**: one progress bar with the steps (download, check,
   partitions, system, boot loader). The computer does not go to sleep
   meanwhile.
10. **Done**: restart. If it fails: try again, show the details, or save the
    log to a USB stick (any FAT, exFAT or NTFS stick other than the ISO).

The installer starts once the graphics card has its driver
(`xeeonos-graphics.service`, see [drivers.md](drivers.md#graphics-at-start)):
started on the firmware's screen, it would lose it when the driver takes
over, and the text version would start instead.

If there is no graphics (no GPU, or the assistant does not start), or
"Use the Text Version" is chosen in its power menu, the text installer
below starts instead. The kernel parameter `xeeonos.text` always starts the
text version. Closing the graphical installer leaves the root shell of the
live system; `/usr/lib/xeeonos/assistant install` opens it again.

## The text installer

```sh
xctl install-system                    # dialog windows: how, which disk, confirm
xctl install-system --disk /dev/nvme0n1                 # whole disk
xctl install-system --disk /dev/nvme0n1 --free-space    # next to another system
xctl install-system --plan plan.json                    # a plan (see below)
```

The text installer is a set of black and white dialog windows (whiptail,
like `nmtui`), with the same steps and checks as the graphical one. The
installation shows a progress bar. The ways to install:

1. **Erase a disk and install XeeonOS**: everything on the chosen disk is
   erased (you confirm by typing the disk's name). The disk needs at least
   24 GiB.
2. **Install next to another system**: XeeonOS goes into the free space of
   a disk that already has another system (Windows, another Linux). The
   other partitions are not changed. It needs at least 24 GiB of free space
   in one piece, and a GPT disk.
   - If the disk has an EFI System Partition with at least 300 MiB free, the
     boot loader and the kernels go there.
   - If it is smaller (Windows makes one of 100 MiB), XeeonOS creates its own
     boot partition (XBOOTLDR, 1 GiB) for the kernels; the EFI System
     Partition gets only systemd-boot.
   - If there is none, a new EFI System Partition (1 GiB) is created.
   The boot menu (systemd-boot) also offers the other system.
3. **Manual**: a partition editor (below).

## Manual partitioning

The same in the graphical installer (a bar of the disk and a list) and in
the text one (a menu). Nothing is written before the summary.

- **Resize** (shrink) an NTFS, ext4 or Btrfs partition: at least the space
  its files use; the space freed comes after it. (Shrink BitLocker volumes
  in Windows.)
- **Delete** a partition; **Restore** takes the deletion back. **Undo
  Changes** takes everything back.
- **Create** a partition in free space: ext4, NTFS, exFAT or FAT32, with a
  name.
- **Use** of each partition: *Leave as Is*, *EFI* (an existing EFI System
  Partition) or *XeeonOS*; a free area can be *Used for XeeonOS*, with a
  size.
- **The space for XeeonOS**: at least 24 GiB, in one piece. XeeonOS creates
  its partitions there (`/usr` slot A now, slot B and the encrypted data at
  the first start, which takes all of it).
- **EFI**: an existing EFI System Partition, or a new one (1 GiB, taken from
  the space for XeeonOS). If the chosen one has less than 300 MiB free, a
  boot partition (XBOOTLDR, 1 GiB) is added by itself, also from the space
  for XeeonOS.
- Free space left over must be under 1 GiB: XeeonOS takes all free space at
  its first start, so space meant for something else needs a partition.

XeeonOS is not installed next to a system that already uses partitions of
the types XeeonOS uses for itself (root, `/usr`, XBOOTLDR, as on systemd's
Discoverable Partitions): XeeonOS would take them for its own at its first
boot.

## Plans

Every way of installing ends in a **plan** (JSON), checked before anything
is written. The graphical installer writes one and passes it to xctl:

```json
{"disk": "/dev/vda", "mode": "manual",
 "resize": [{"partition": "/dev/vda2", "size": 268435456000}],
 "delete": ["/dev/vda3"],
 "create": [{"start": 1048576, "size": 1073741824, "filesystem": "ext4", "label": "Data"}],
 "efi": "/dev/vda1",
 "xeeonos": {"start": 268436504576, "size": 107374182400},
 "encrypt": false, "language": "it_IT.UTF-8", "keyboard": "it"}
```

Sizes and positions in bytes, on whole MiB; `"efi": "new"` creates one;
`"mode"` is also `whole` or `free` (then only `disk` is needed).

Questions that change nothing, used by the graphical installer:

| Command | Answer (JSON) |
|---|---|
| `xctl install-system --check` | the checks before installing |
| `xctl install-system --list-disks` | disks, partitions, free areas, other systems, minimum size, whether the system is downloaded, its version |
| `xctl install-system --plan FILE --validate [--disk-info FILE]` | the result of a plan (partitions, operations, errors), without writing |
| `xctl install-system --plan FILE --status-file FILE` | installs, writing the progress to the file (`key=value` lines: phase, step, percent, overall...) |

The language and keyboard of the plan go to `EFI/xeeonos/locale` on the
boot partition, where the first-boot setup finds them.

`xctl install-system` works only in the live ISO or in Recovery
([recovery.md](recovery.md)). On a running installed system it refuses:
reinstalling there would erase the disk the system is running from.

## What it does

1. Checks the files on the ISO against their `SHA256SUMS` (or downloads
   them and checks their signature).
2. Resizes and deletes partitions, creates the new ones (the plan), then the
   XeeonOS partitions with `systemd-repart`: the EFI System Partition (1 GiB)
   on a whole disk, and `/usr` slot A (verity hash tree + `/usr`), with the
   partition UUIDs from the file names (the kernel finds its `/usr` by them).
3. Decompresses `/usr` and its hash tree onto their partitions.
4. Installs systemd-boot (`bootctl install`, which also adds the firmware boot
   entry and the fallback loader `EFI/BOOT/BOOTX64.EFI`) and the kernel.

Slot B and the data partition are created by the installed system at its
first boot, from its own `/usr/lib/repart.d`, exactly as when it starts from
the disk image.

`--from <dir>` installs the version in another directory (made with
`tools/mkupdate.sh`) instead of the one on the ISO. `--free-space` uses the
free space instead of the whole disk; `--separate-boot` also creates the
boot partition even if the EFI System Partition has room. `--yes` skips the
confirmation, for automated tests.

## Limits for now

- Started through Ventoy, the live system may not see the ISO's files: write
  the ISO to the stick directly (dd, Etcher), or use `--from`.
- No on-screen keyboard in the graphical installer.

## Tests

CI (`tools/ci/iso-install.sh`) boots the ISO with a blank 24 GiB disk, runs
`xctl install-system --disk /dev/vda --yes`, then boots that disk and checks
that the system is sealed; then it does the same with the network ISO, which
downloads the system from a local web directory (`--from http://...`,
signed with a throwaway key). `tools/ci/iso-alongside.sh` does the same on a
disk with "another system" (a 100 MiB EFI System Partition and a data
partition with a marker) using `--free-space`: the installed system must
start from its own boot partition, and the other partition must be
unchanged. Then a manual plan: shrink an ext4 partition (its files stay),
create an NTFS partition, delete one, keep the small EFI partition (a boot
partition is added); the installed system must start.
`tools/ci/assistant.sh` steps through the pages of the graphical installer,
setup and Recovery, with a screenshot of each.
