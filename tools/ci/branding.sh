#!/usr/bin/env bash
# The boot screen and the silent start (docs/branding.md).
# One boot with Plymouth on (the other tests turn it off): the kernel command
# line asks for a silent start, Plymouth runs with the XeeonOS theme, and the
# screen shows the logo and nothing else. Then the shutdown screen: black
# (a new Plymouth in shutdown mode, started once the first one has gone).
# While Plymouth runs it owns the console, so the answers go straight to the
# serial port. plymouth.ignore-serial-consoles: draw on the screen although
# the console is the serial port (as on a real computer).
source "$(dirname "$0")/common.sh"
fresh_disk

tools/boot-test.sh --plymouth \
    --cmdline "plymouth.ignore-serial-consoles" \
    --screenshot "SHOW-BOOT-SCREEN" out/screen-boot.ppm \
    --screenshot "SHOW-SHUTDOWN-SCREEN" out/screen-shutdown.ppm \
    --screenshot "SHOW-SHUTDOWN-LATER" out/screen-shutdown-later.ppm \
    --run "/bin/sh -c 'exec > /dev/ttyS0 2>&1; \
grep -q quiet.splash.loglevel=3 /proc/cmdline && echo CMDLINE-SILENT; \
sed s,^,PRINTK-, /proc/sys/kernel/printk; \
plymouth --ping && echo PLYMOUTH-RUNNING; \
plymouth-set-default-theme | sed s,^,THEME-,; \
echo SHOW-BOOT-SCREEN; sleep 20; \
plymouth quit; while plymouth --ping; do sleep 0.2; done; \
plymouthd --mode=shutdown --attach-to-session --debug --debug-file=/run/plymouth-shutdown.log; until plymouth --ping; do sleep 0.2; done; \
plymouth show-splash && echo SHUTDOWN-SPLASH-SHOWN; sleep 2; \
echo SHOW-SHUTDOWN-SCREEN; sleep 10; echo SHOW-SHUTDOWN-LATER; sleep 10; plymouth quit; \
grep -v -e input -e /dev/tty /run/plymouth-shutdown.log | grep -i -e script -e splash -e theme -e plugin -e mode -e scanning -e flush | head -40 | sed s,^,PLYDEBUG-,; echo SCREENS-DONE'" \
    --expect "CMDLINE-SILENT" \
    --expect "PRINTK-3\\s" \
    --expect "PLYMOUTH-RUNNING" \
    --expect "THEME-xeeonos" \
    --expect "SHUTDOWN-SPLASH-SHOWN" \
    --expect "SCREENS-DONE" \
    out/disk.raw out/serial-branding.log

python3 tools/ci/check-screen.py out/screen-boot.ppm logo
python3 tools/ci/check-screen.py out/screen-shutdown.ppm black || shutdown_failed=1
python3 tools/ci/check-screen.py out/screen-shutdown-later.ppm black
[[ -z ${shutdown_failed:-} ]]
