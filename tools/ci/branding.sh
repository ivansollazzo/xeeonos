#!/usr/bin/env bash
# The boot screen and the silent start (docs/branding.md).
# One boot with Plymouth on (the other tests turn it off): the kernel command
# line asks for a silent start, Plymouth runs with the XeeonOS theme, and the
# screen shows the logo and nothing else. Then the virtual machine powers
# off. (The black screen at shutdown is checked on real hardware: in QEMU
# the screen keeps its last picture when Plymouth takes it over again.)
# While Plymouth runs it owns the console, so the answers go straight to the
# serial port. plymouth.ignore-serial-consoles: draw on the screen although
# the console is the serial port (as on a real computer).
source "$(dirname "$0")/common.sh"
fresh_disk

tools/boot-test.sh --plymouth \
    --cmdline "plymouth.ignore-serial-consoles" \
    --screenshot "SHOW-BOOT-SCREEN" out/screen-boot.ppm \
    --run "/bin/sh -c 'exec > /dev/ttyS0 2>&1; \
grep -q quiet.splash.loglevel=3 /proc/cmdline && echo CMDLINE-SILENT; \
sed s,^,PRINTK-, /proc/sys/kernel/printk; \
plymouth --ping && echo PLYMOUTH-RUNNING; \
plymouth-set-default-theme | sed s,^,THEME-,; \
echo SHOW-BOOT-SCREEN; sleep 20; echo SCREENS-DONE'" \
    --expect "CMDLINE-SILENT" \
    --expect "PRINTK-3\\s" \
    --expect "PLYMOUTH-RUNNING" \
    --expect "THEME-xeeonos" \
    --expect "SCREENS-DONE" \
    --expect "reboot: Power down" \
    out/disk.raw out/serial-branding.log

python3 tools/ci/check-screen.py out/screen-boot.ppm logo
