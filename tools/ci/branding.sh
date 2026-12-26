#!/usr/bin/env bash
# The boot screen and the silent start (docs/branding.md).
# Two boots with Plymouth on (the other tests turn it off).
#
# 1. The kernel command line asks for a silent start, Plymouth runs with the
#    XeeonOS theme and the screen shows the logo and the bar, nothing else.
#    The system's language and keyboard become Italian (copied to the UEFI
#    variables that the initrd reads) and the disk password is turned on. A
#    step that takes long (a unit that starts for 25 s): after 5 s the line
#    and what is awaited, in Italian, under the bar. When the start is
#    over (xeeonos-boot-done.service) the progress bar is full. Then the
#    screen of a restart, with the boot screen's Plymouth still running (as
#    when GDM misses it): plymouth-reboot.service closes it and a new
#    Plymouth in reboot mode paints the screen all black, though the logo
#    was on the screen before; a stop that takes long: the line in the
#    middle of the black screen.
# 2. The initrd asks the disk password on the boot screen: the field with no
#    text under it; after a wrong password a red text (in Italian); with Caps
#    Lock on a grey one; with the right password the system starts. The
#    keyboard is a USB one, with no PS/2 keyboard (as on most computers): its
#    drivers must be in the initrd. The password has a "-", typed with the
#    Italian layout (the key that is "/" on a US keyboard): the initrd uses
#    the system's layout. Esc shows the full log (in Adwaita Mono, not
#    squares: the screenshot is printed in the log to look at).
#
# While Plymouth runs it owns the console, so the answers go straight to the
# serial port. plymouth.ignore-serial-consoles: draw on the screen although
# the console is the serial port (as on a real computer).
source "$(dirname "$0")/common.sh"
fresh_disk
rm -f out/efivars-branding.fd out/screen-*.ppm

# The first start's script: passed as a credential, not on the kernel
# command line (the firmware's EFI stub cuts a command line past ~800 bytes).
cat > out/branding-1.sh <<'EOF'
exec > /dev/ttyS0 2>&1
grep -q quiet.splash.loglevel=3 /proc/cmdline && echo CMDLINE-SILENT
sed s,^,PRINTK-, /proc/sys/kernel/printk
plymouth --ping && echo PLYMOUTH-RUNNING
plymouth-set-default-theme | sed s,^,THEME-,
echo SHOW-BOOT-SCREEN; sleep 15
localectl set-locale LANG=it_IT.UTF-8; localectl set-keymap it
/usr/lib/xeeonos/boot-language | sed s,^,LANG-,
printf test-disk-pw | xctl encryption on --password-stdin > /dev/null && echo PASSWORD-ON
# A step that takes long (60 s), with the watcher started again in Italian:
# no text after 20 s (at the start it waits 30 s), the text after 34 s.
systemctl restart xeeonos-plymouth-slow.service
systemd-run --no-block --unit=ci-slow-step --description=CI-slow-step -p Type=oneshot sleep 60; sleep 20
journalctl -b --no-pager -o cat -u xeeonos-plymouth-slow.service | grep -c ^Slow: | sed s,^,SLOW-EARLY-,
sleep 14
echo SHOW-SLOW-BOOT; sleep 8; systemctl kill -s KILL ci-slow-step
journalctl -b --no-pager -o cat -u xeeonos-plymouth-slow.service | sed s,^,SLOW-,
systemctl start xeeonos-boot-done.service; sleep 2
echo SHOW-BAR-FULL; sleep 15
# Esc in the started system (Plymouth goes on inside /usr, with its fonts
# there): the log, with the names of services started now readable. Its
# fallback (fc-match, which only worked now and then) is blocked, and
# Plymouth's debug log (plymouth.debug) must have no font it could not load:
# the fonts in /usr are used, every time, not by luck.
mount --bind /dev/null /usr/bin/fc-match && echo FC-MATCH-BLOCKED
echo PRESS-ESC-LOG; sleep 8
systemctl restart systemd-hostnamed.service systemd-timedated.service; sleep 3
ls -L /usr/share/fonts/Plymouth.ttf /usr/share/fonts/Plymouth-monospace.ttf /usr/share/fonts/Plymouth-monospace-bold.ttf > /dev/null && echo FONTS-IN-SYSTEM
echo SHOW-ESC-LOG-SYSTEM; sleep 8
echo PRESS-ESC-BACK; sleep 8
umount /usr/bin/fc-match
grep -c "Text '.*' has dimensions" /run/plymouth-debug.log | sed s,^,FONT-TEXTS-,
grep -c "Could not load font" /run/plymouth-debug.log | sed s,^,FONT-ERRORS-,
bootpid=$(cat /run/plymouth/pid)
systemctl start plymouth-reboot.service && echo REBOOT-SPLASH-STARTED
newpid=$(pidof plymouthd)
[ -n "$newpid" ] && [ "$newpid" != "$bootpid" ] && grep -a -q mode=reboot /proc/$newpid/cmdline && echo REBOOT-MODE-PLYMOUTH
journalctl -b --no-pager -o cat -u plymouth-reboot.service | sed s,^,REBOOT-UNIT-,; sleep 5
echo SHOW-SHUTDOWN-SCREEN; sleep 10
# A stop that does not end (SIGCONT does not stop sleep): the shutdown text.
systemctl is-active xeeonos-plymouth-slow.service | sed s,^,SLOW-WATCH-,
# As at a usual shutdown, where the boot screen (and its watcher) ended at
# the login screen: the watcher starts with the new Plymouth already there.
systemctl restart xeeonos-plymouth-slow.service; systemctl is-active xeeonos-plymouth-slow.service | sed s,^,SLOW-WATCH-NEW-,
systemd-run --unit=ci-slow-stop --description=CI-slow-stop -p KillSignal=SIGCONT -p TimeoutStopSec=90 sleep infinity
systemctl stop --no-block ci-slow-stop; sleep 9
echo SHOW-SLOW-SHUTDOWN; sleep 8; systemctl kill -s KILL ci-slow-stop
journalctl -b --no-pager -o cat -u xeeonos-plymouth-slow.service | grep ^Slow: | sed s,^,STOP-,
plymouth quit; echo SCREENS-DONE
EOF

tools/boot-test.sh --plymouth --efivars out/efivars-branding.fd \
    --cmdline "plymouth.ignore-serial-consoles plymouth.debug=stream:/run/plymouth-debug.log" \
    --screenshot "SHOW-BOOT-SCREEN" out/screen-boot.ppm \
    --screenshot "SHOW-SLOW-BOOT" out/screen-slow-boot.ppm \
    --screenshot "SHOW-BAR-FULL" out/screen-bar-full.ppm \
    --keys "PRESS-ESC-LOG" "esc" \
    --screenshot "SHOW-ESC-LOG-SYSTEM" out/screen-esc-log-system.ppm \
    --keys "PRESS-ESC-BACK" "esc" \
    --screenshot "SHOW-SHUTDOWN-SCREEN" out/screen-shutdown.ppm \
    --screenshot "SHOW-SLOW-SHUTDOWN" out/screen-slow-shutdown.ppm \
    --credential "branding-1=out/branding-1.sh" \
    --run "/bin/sh /run/credentials/@system/branding-1" \
    --expect "CMDLINE-SILENT" \
    --expect "PRINTK-3\\s" \
    --expect "PLYMOUTH-RUNNING" \
    --expect "THEME-xeeonos" \
    --expect "LANG-Boot screen language: it" \
    --expect "LANG-Boot keyboard: it \(it\)" \
    --expect "PASSWORD-ON" \
    --expect "FONTS-IN-SYSTEM" \
    --expect "FC-MATCH-BLOCKED" \
    --expect "FONT-TEXTS-[1-9]" \
    --expect "FONT-ERRORS-0\s" \
    --expect "REBOOT-SPLASH-STARTED" \
    --expect "REBOOT-MODE-PLYMOUTH" \
    --expect "REBOOT-UNIT-The boot screen was still running" \
    --expect "SLOW-EARLY-0" \
    --expect "SLOW-Slow: ci-slow-step.service \(start\), mode boot" \
    --expect "SLOW-WATCH-active" \
    --expect "SLOW-WATCH-NEW-active" \
    --expect "STOP-Slow: ci-slow-stop.service \(stop\), mode reboot" \
    --expect "SCREENS-DONE" \
    --expect "reboot: Power down" \
    out/disk.raw out/serial-branding-1.log

python3 tools/ci/check-screen.py out/screen-boot.ppm logo
python3 tools/ci/check-screen.py out/screen-bar-full.ppm bar-full
python3 tools/ci/check-screen.py out/screen-esc-log-system.ppm text
python3 tools/ci/check-screen.py out/screen-slow-boot.ppm slow-boot
python3 tools/ci/check-screen.py out/screen-shutdown.ppm black
python3 tools/ci/check-screen.py out/screen-slow-shutdown.ppm slow-shutdown

# Plymouth takes over the console, so nothing of the initrd reaches the
# serial port while it runs: the steps are timed from the start of the
# firmware's boot entry. The password is asked on the boot screen within
# ~15 s (KVM) and waits (here up to the 300 s the initrd waits for the
# disk). The started system then shows what the initrd's
# xeeonos-plymouth-language.service did.
asked="BdsDxe: starting Boot"
tools/boot-test.sh --plymouth --efivars out/efivars-branding.fd --usb-keyboard \
    --cmdline "plymouth.ignore-serial-consoles systemd.default_device_timeout_sec=300" \
    --wait "$asked" 40 \
    --shot "$asked" out/screen-password.ppm \
    --keys "$asked" "w r o n g ret" \
    --wait "$asked" 25 \
    --shot "$asked" out/screen-password-wrong.ppm \
    --keys "$asked" "caps_lock" \
    --shot "$asked" out/screen-password-caps.ppm \
    --keys "$asked" "esc" \
    --wait "$asked" 3 \
    --shot "$asked" out/screen-esc-log.ppm \
    --keys "$asked" "esc" \
    --keys "$asked" "caps_lock t e s t slash d i s k slash p w ret" \
    --run "/bin/sh -c 'exec > /dev/ttyS0 2>&1; echo UNLOCKED; \
ls /sys/firmware/efi/efivars | grep XeeonOS | sed s,^,EFIVAR-,; \
grep -q USB.Keyboard /proc/bus/input/devices && echo USB-KEYBOARD; \
grep -q AT.Translated /proc/bus/input/devices || echo NO-PS2-KEYBOARD; \
journalctl -b --no-pager -o cat -u xeeonos-plymouth-language.service -u xeeonos-initrd-keymap.service | sed s,^,INITRD-,'" \
    --expect "$asked" \
    --expect "EFIVAR-XeeonOSLanguage-" \
    --expect "EFIVAR-XeeonOSKeymap-" \
    --expect "USB-KEYBOARD" \
    --expect "NO-PS2-KEYBOARD" \
    --expect "INITRD-Boot screen language: it" \
    --expect "INITRD-Boot keyboard: KEYMAP=it XKBLAYOUT=it" \
    --expect "UNLOCKED" \
    --expect "reboot: Power down" \
    out/disk.raw out/serial-branding-2.log

python3 tools/ci/check-screen.py out/screen-password.ppm password
python3 tools/ci/check-screen.py out/screen-password-wrong.ppm wrong
python3 tools/ci/check-screen.py out/screen-password-caps.ppm caps
python3 tools/ci/check-screen.py out/screen-esc-log.ppm text
