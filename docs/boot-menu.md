# Boot menu

At power on there is no menu: XeeonOS starts at once, with its boot screen
([branding.md](branding.md)). The menu holds only two entries, **XeeonOS**
and **Recovery** (the running version, and its Recovery: see
[recovery.md](recovery.md)); holding a key (Space) at power on shows it,
on computers whose firmware passes keys in time.

Recovery can also be reached without a key: "Restart into Recovery…" in the
menu of the app XeeonOS Control Panel, or `sudo xctl recovery`, restart into it
once. If a new version cannot start, the previous one starts by itself
([rollback.md](rollback.md)).

Installed next to another system (Windows, another Linux on the same boot
partition), the menu is shown for 5 seconds instead, to choose.

## The previous version

Only the running version is in the menu. Once it has started correctly
(systemd-bless-boot), `xeeonos-boot-menu.service` moves the others from
`EFI/Linux` to `EFI/xeeonos/previous` on the boot partition, which
systemd-boot does not read: the previous version stays there, with its
`/usr` slot, for `sudo xctl rollback`, which puts it back in the menu. The
next update deletes it (its slot receives the new version). Right after an
update, while the new version is on trial, the previous one is in the menu
too, so that systemd-boot can fall back to it.

## loader.conf

`loader/loader.conf` on the EFI System Partition belongs to XeeonOS. The
installer writes it, and at every start `xeeonos-boot-menu.service`
(`xctl boot-menu --sync`) writes it again if it is not what it should be, so
a change made by hand, or by another tool, is undone.

```text
# XeeonOS boot menu. Written by xctl: change it with `sudo xctl boot-menu --set-timeout`
# (changes made here are undone at the next start).
timeout menu-hidden
editor no
secure-boot-enroll force      (only until Secure Boot is on, see below)
```

- `timeout menu-hidden`: no menu, unless a key is held at power on.
- `editor no`: the kernel command line cannot be changed from the menu (with
  Secure Boot, that would get around it).
- No `default` line: the newest version that is not marked as bad starts
  (automatic rollback).
- A timeout changed from the menu itself (keys `+`, `-`, `t`) is kept by
  systemd-boot in an EFI variable that wins over loader.conf: it is removed
  at the next start too.

## Changing it

```sh
xctl boot-menu                       # how it is now
sudo xctl boot-menu --set-timeout 5  # shown for 5 seconds (1 to 30)
sudo xctl boot-menu --set-timeout 0  # hidden (the default)
```

The choice is kept in `/etc/xeeonos/boot-menu` (absent: hidden, or 5
seconds next to another system), so it stays across updates.

## Secure Boot keys

While the XeeonOS keys are not yet in the firmware, they stay in
`loader/keys/auto/` and loader.conf has `secure-boot-enroll force`: as soon
as the firmware is put in Setup Mode, the next start enrolls them
([secure-boot.md](secure-boot.md)). Once Secure Boot is on, the keys and the
line are removed from the boot partition; if it is off again (keys cleared
in the firmware), they are put back. Unsigned builds have neither.
