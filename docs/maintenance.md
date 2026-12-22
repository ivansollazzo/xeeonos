# Maintenance

What XeeonOS does by itself to stay healthy, and how to report a problem.

The data partition (Btrfs) is mounted with `compress=zstd:1,noatime`
(`rootflags=` on the kernel command line): what is written is compressed with
fast zstd, and reading a file does not write its access time, so there is
less to write and snapshots stay small. Files written before keep the form
they had.

| What | When | Unit |
|---|---|---|
| Check for a new version (downloads only the signed manifest) | 10 minutes after boot, then daily | `xeeonos-update-check.timer` |
| Snapshot of settings and users' files | before every update | `xctl update` ([snapshots.md](snapshots.md)) |
| TRIM of the SSD | weekly | `fstrim.timer` |
| Check of every file on the data partition (Btrfs scrub) | monthly | `xeeonos-scrub.timer` |
| Firmware metadata (fwupd, LVFS) | daily | `fwupd-refresh.timer` |
| Disk health: Btrfs error counters and the disks' SMART verdict | daily, and after every scrub | `xeeonos-health.timer` |
| Room on the boot partition for the new version | before every update | `xctl update` |

When an update is available, or the disk has a problem (`xctl health`),
`xctl status` and the login message say so;
installing it stays a choice: `sudo xctl update`. Firmware updates are listed
with `fwupdmgr get-updates` and installed with `sudo fwupdmgr update`.

## Memory

Swap is first compressed memory (zram, zstd, priority 100), up to half of
the RAM and at most 8 GB; the kernel settings that suit it are in
`/usr/lib/sysctl.d/90-xeeonos-zram.conf`. Behind it is a swap file as large
as the RAM, but at most a quarter of the data partition (`/swap/swapfile`,
priority 10), created at the first boot by
`xeeonos-swapfile.service` in its own Btrfs subvolume (encrypted with the
rest of the data, and left out of the snapshots) and switched on at every
boot by `swap-swapfile.swap`.

When memory runs out anyway, systemd-oomd stops the group of programs
responsible instead of letting the computer freeze: a user's programs that
keep the memory under pressure more than half of the time for 20 seconds,
or the biggest user of swap when swap is 90% full.

## Hibernation

`systemctl hibernate` saves the memory into the swap file and powers off;
the next start unlocks the data partition and resumes the session (systemd
notes where the image is in the UEFI variable HibernateLocation; no `resume=`
setting is needed). A session can only resume with the kernel that saved it,
so if an update was installed before hibernating,
`/usr/lib/systemd/system-sleep/xeeonos-same-version` makes the next start
use the running version once; the new version starts at the restart after.
The image is in the encrypted data partition, protected like the rest of the
data.

The image is made at the last moment, after the drivers have stopped the
devices, and stopping a device can take memory (a graphics card with its own
video memory moves it into the RAM). The kernel keeps only 1 MiB free for
that, so with a busy desktop the image would not fit ("Error -12 creating
image") and the computer would go back to sleep instead.
`/usr/lib/systemd/system-sleep/xeeonos-hibernate-memory` first sets
`/sys/power/reserved_size`, for any hardware, to the video memory in use
(where the driver tells it, e.g. amdgpu) plus a quarter, plus 1/16 of the
RAM (at least 256 MiB), at most half of the RAM.

## Crashes

When the kernel crashes, its last messages are kept by the firmware and
saved by systemd-pstore at the next start, in `/var/lib/systemd/pstore`;
`xctl report` includes them.

## Reporting a problem

    sudo xctl report

writes `/var/tmp/xeeonos-report-<date>.tar.zst`: versions, boot entries,
disks and their health (SMART), network, firewall, snapshots, failed
services, hardware, kernel crashes and the logs of this boot and of the
previous one. No passwords, keys or users' files.
Attach it to the [bug report](https://github.com/xeeonos/core/issues).

## Arch snapshot

The snapshot (`Snapshot=` in `mkosi.conf`) moves by itself: every Tuesday
on testing, every other Monday on stable, and at once for a security fix,
with checks on the Arch news, bug tracker and security tracker
(`tools/arch-snapshot.py`). See [updates.md](updates.md#arch-snapshots)
for the calendar, the issues it opens (`arch-news`, `arch-bug`,
`accepted-bug`, `security`) and what to do with them. The workflows need
the repository secret `XEEONOS_BOT_TOKEN` (a fine-grained token with
Contents and Pull requests read/write), because pull requests opened with
the workflow's own token do not start the CI.
