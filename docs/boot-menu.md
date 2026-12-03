# Boot menu

At power on, systemd-boot shows its menu for **2 seconds**: the newest
version of XeeonOS is highlighted and starts by itself; with the arrow keys
you can pick the previous version or Recovery (see [rollback.md](rollback.md)
and [recovery.md](recovery.md)).

The same on every computer: `loader/loader.conf` on the EFI System Partition
belongs to XeeonOS. The installer writes it, and at every start
`xeeonos-boot-menu.service` (`xctl boot-menu --sync`) writes it again if it
is not what it should be, so a change made by hand, or by another tool, is
undone. (bootctl's own default file, which XeeonOS used before 26.12, hides
the menu: timeout 0. On some firmware, e.g. ThinkPads, the key that should
show a hidden menu is never seen in time.)

```text
# XeeonOS boot menu. Written by xctl: change it with `sudo xctl boot-menu`
# (changes made here are undone at the next start).
timeout 2
editor no
secure-boot-enroll force      (only until Secure Boot is on, see below)
```

- `editor no`: the kernel command line cannot be changed from the menu (with
  Secure Boot, that would get around it).
- No `default` line: the newest version that is not marked as bad starts
  (automatic rollback).
- A timeout changed from the menu itself (keys `+`, `-`, `t`) is kept by
  systemd-boot in an EFI variable that wins over loader.conf: it is removed
  at the next start too.

## Changing it

```sh
xctl boot-menu               # how it is now
sudo xctl boot-menu 5        # shown for 5 seconds (1 to 30)
sudo xctl boot-menu hidden   # hidden: hold a key (Space) at power on to show it
sudo xctl boot-menu default  # back to 2 seconds
```

The choice is kept in `/etc/xeeonos/boot-menu` (absent: 2 seconds), so it
stays across updates. "hidden" is `timeout menu-hidden`: on firmware that
passes keys late, the menu may then never show; `sudo xctl boot-menu 2`
brings it back (from Recovery too).

## Secure Boot keys

While the XeeonOS keys are not yet in the firmware, they stay in
`loader/keys/auto/` and loader.conf has `secure-boot-enroll force`: as soon
as the firmware is put in Setup Mode, the next start enrolls them
([secure-boot.md](secure-boot.md)). Once Secure Boot is on, the keys and the
line are removed from the boot partition; if it is off again (keys cleared
in the firmware), they are put back. Unsigned builds have neither.
