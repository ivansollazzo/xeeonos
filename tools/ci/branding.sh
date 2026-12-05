#!/usr/bin/env bash
# The boot screen and the silent start (docs/branding.md).
# Two boots with Plymouth on (the other tests turn it off).
#
# 1. The kernel command line asks for a silent start, Plymouth runs with the
#    XeeonOS theme and the screen shows the logo and the bar, nothing else.
#    The system's language becomes Italian (copied to the UEFI variable that
#    the initrd reads) and the disk password is turned on. When the start is
#    over (xeeonos-boot-done.service) the progress bar is full.
# 2. The initrd asks the disk password on the boot screen: the field with no
#    text under it; after a wrong password a red text (in Italian); with Caps
#    Lock on a grey one; with the right password the system starts.
#
# The black screen at shutdown is checked on real hardware: in QEMU the
# screen keeps its last picture when Plymouth takes it over again.
# While Plymouth runs it owns the console, so the answers go straight to the
# serial port. plymouth.ignore-serial-consoles: draw on the screen although
# the console is the serial port (as on a real computer).
source "$(dirname "$0")/common.sh"
fresh_disk
rm -f out/efivars-branding.fd out/screen-*.ppm

tools/boot-test.sh --plymouth --efivars out/efivars-branding.fd \
    --cmdline "plymouth.ignore-serial-consoles" \
    --screenshot "SHOW-BOOT-SCREEN" out/screen-boot.ppm \
    --screenshot "SHOW-BAR-FULL" out/screen-bar-full.ppm \
    --run "/bin/sh -c 'exec > /dev/ttyS0 2>&1; \
grep -q quiet.splash.loglevel=3 /proc/cmdline && echo CMDLINE-SILENT; \
sed s,^,PRINTK-, /proc/sys/kernel/printk; \
plymouth --ping && echo PLYMOUTH-RUNNING; \
plymouth-set-default-theme | sed s,^,THEME-,; \
echo SHOW-BOOT-SCREEN; sleep 15; \
localectl set-locale LANG=it_IT.UTF-8; \
/usr/lib/xeeonos/boot-language | sed s,^,LANG-,; \
printf test-disk-pw | xctl encryption on --password-stdin > /dev/null && echo PASSWORD-ON; \
systemctl start xeeonos-boot-done.service; sleep 2; \
echo SHOW-BAR-FULL; sleep 15; echo SCREENS-DONE'" \
    --expect "CMDLINE-SILENT" \
    --expect "PRINTK-3\\s" \
    --expect "PLYMOUTH-RUNNING" \
    --expect "THEME-xeeonos" \
    --expect "LANG-Boot screen language: it" \
    --expect "PASSWORD-ON" \
    --expect "SCREENS-DONE" \
    --expect "reboot: Power down" \
    out/disk.raw out/serial-branding-1.log

python3 tools/ci/check-screen.py out/screen-boot.ppm logo
python3 tools/ci/check-screen.py out/screen-bar-full.ppm bar-full

# Plymouth takes over the console, so nothing of the initrd reaches the
# serial port while it runs: the steps are timed from the start of the
# firmware's boot entry. The password is asked on the boot screen within
# ~15 s (KVM) and waits (here up to the 300 s the initrd waits for the
# disk). The started system then shows what the initrd's
# xeeonos-plymouth-language.service did.
asked="BdsDxe: starting Boot"
tools/boot-test.sh --plymouth --efivars out/efivars-branding.fd \
    --cmdline "plymouth.ignore-serial-consoles systemd.default_device_timeout_sec=300" \
    --wait "$asked" 40 \
    --shot "$asked" out/screen-password.ppm \
    --keys "$asked" "w r o n g ret" \
    --wait "$asked" 25 \
    --shot "$asked" out/screen-password-wrong.ppm \
    --keys "$asked" "caps_lock" \
    --shot "$asked" out/screen-password-caps.ppm \
    --keys "$asked" "caps_lock t e s t minus d i s k minus p w ret" \
    --run "/bin/sh -c 'exec > /dev/ttyS0 2>&1; echo UNLOCKED; \
ls /sys/firmware/efi/efivars | grep XeeonOS | sed s,^,EFIVAR-,; \
journalctl -b --no-pager -o cat -u xeeonos-plymouth-language.service | sed s,^,INITRD-,'" \
    --expect "$asked" \
    --expect "EFIVAR-XeeonOSLanguage-" \
    --expect "INITRD-Boot screen language: it" \
    --expect "UNLOCKED" \
    --expect "reboot: Power down" \
    out/disk.raw out/serial-branding-2.log

python3 tools/ci/check-screen.py out/screen-password.ppm password
python3 tools/ci/check-screen.py out/screen-password-wrong.ppm wrong
python3 tools/ci/check-screen.py out/screen-password-caps.ppm caps
