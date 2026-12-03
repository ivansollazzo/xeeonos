# Suspend and hibernation

"Suspend" (closing the lid, Suspend in the system menu, a computer left
alone) **suspends, then hibernates**:

1. The computer suspends as usual: back in a second.
2. After **3 hours** asleep it wakes up for a moment, hibernates (the
   session goes into the swap file, in the encrypted data partition) and
   powers off. It also hibernates earlier when the battery is about to run
   out. So a laptop never runs out of battery while it sleeps.
3. At the next power on, after the disk password if there is one, the
   session is back as it was.

systemd does the work (`suspend-then-hibernate`). GNOME always asks for a
plain suspend: `systemd-suspend.service` runs `xctl power --suspend`
instead (drop-in `50-xeeonos-power.conf`), which asks for
suspend-then-hibernate, or for a plain suspend when the delay is 0 or when
the computer cannot hibernate (swap too small): a suspend always works.

Note: this is not the "connected standby" of Windows and macOS, which
fetch mail while asleep. Asleep, the network is off.

## Changing it

```sh
xctl power                               # how it is now
sudo xctl power --set-hibernate-delay 6  # hibernate after 6 hours (1 to 48)
sudo xctl power --set-hibernate-delay 0  # only suspend, never hibernate
sudo xctl power --set-hibernate-delay 3  # back to the default
```

The choice is kept in `/etc/xeeonos/hibernate-delay` (absent: 3 hours), the
delay itself in `/etc/systemd/sleep.conf.d/50-xeeonos.conf` (the system's
default is in `/usr/lib/systemd/sleep.conf.d/50-xeeonos.conf`).

Hibernation itself: [maintenance.md](maintenance.md#hibernation).
