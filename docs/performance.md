# Performance

What XeeonOS sets up so that the computer stays responsive, on every
supported computer (Intel, AMD and Nouveau graphics). Nothing here is
specific to one model.

## Processor speed

On AMD processors the kernel uses `amd-pstate` in active mode
(`amd_pstate=active` on the kernel command line, module `system`): the
processor itself picks its speed, following the energy preference that
power-profiles-daemon sets (Settings > Power > Power Mode). It reacts
faster than the older `acpi-cpufreq` and uses less power at rest. The
kernel does not pick it by itself on every Ryzen. A processor that cannot
do it (no CPPC in its firmware) keeps the usual driver; on Intel the option
does nothing (`intel_pstate` is already the default).

Check:

```sh
cat /sys/devices/system/cpu/cpufreq/policy0/scaling_driver   # amd-pstate-epp
```

## Memory

Compressed swap in memory (zram, up to half of the RAM) comes first, a swap
file on the data partition behind it, and systemd-oomd stops the programs
that keep the memory under pressure (docs/maintenance.md). On top of that,
the kernel never pushes out of memory what was used in the last second
(`/sys/kernel/mm/lru_gen/min_ttl_ms` = 1000, tmpfiles
`xeeonos-memory.conf`, module `base`): when the memory runs out, the
computer does not crawl swapping the pages it is using right now, and the
program that fills it is stopped sooner.

```sh
cat /sys/kernel/mm/lru_gen/enabled /sys/kernel/mm/lru_gen/min_ttl_ms
```

## Disk

The data partition is always encrypted (LUKS2, docs/encryption.md), also
with the disk password off. The initrd opens it with
`no-read-workqueue,no-write-workqueue`: dm-crypt encrypts and decrypts each
block at once instead of passing it through kernel work queues meant for
slow disks, which lowers the latency of every read and write on an SSD.

```sh
sudo dmsetup table root | grep -o 'no_[a-z_]*workqueue'
```

## Background work

Updates (`xeeonos-update`, `xeeonos-update-check`,
`xeeonos-update-extensions`), the monthly Btrfs scrub, the daily disk health
check and the Flatpak preinstall run with `CPUWeight=idle` and
`IOWeight=10`: they get the processor only when nothing else wants it, so
the desktop does not stutter while a new version downloads and installs.

The disk share works where the disk's scheduler honours weights. SATA and
USB disks and SD cards get BFQ (`60-xeeonos-io-scheduler.rules`, module
`drivers`); NVMe disks keep `none`, fast enough that the share matters
little (there, I/O priorities such as `IOSchedulingClass` are ignored).

```sh
cat /sys/block/*/queue/scheduler
systemctl show xeeonos-update.service -p CPUWeight -p IOWeight
```

## CPU scheduler

The installed system runs the CPU scheduler `scx_lavd` (sched_ext, package
`scx-scheds`, `xeeonos-scheduler.service`, module `system`). It is made for
interactive use: when the processor is busy (a build, an update, a game),
the desktop, sound and games stay smooth. It is a BPF program loaded by the
service; if it stops or misbehaves, the kernel goes back to its own
scheduler (EEVDF) by itself, and Recovery runs without it.

```sh
cat /sys/kernel/sched_ext/state /sys/kernel/sched_ext/root/ops   # enabled, lavd_...
sudo systemctl disable --now xeeonos-scheduler.service             # back to the kernel's own
```

The optional extension `gaming` (xeeonos/extensions) adds GameMode and no
split-lock slowdown on top; the scheduler is already here.

## System files

`/usr` (the erofs image of each slot) is compressed with lz4hc at level 12
(`mkosi.conf.d/system/mkosi.repart/11-usr.conf`), not zstd: a little
larger, but decompressed several times faster and with less CPU, and
the system reads `/usr` at every start and at the first opening of every
app. The font cache of the system's fonts is made in the build
(`/usr/lib/fontconfig/cache`): no computer rebuilds it after an update.
