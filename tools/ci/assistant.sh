#!/usr/bin/env bash
# XeeonOS Assistant (apps/assistant), the graphical installer, first-boot
# setup and Recovery: with xeeonos.assistant-tour its pages step by
# themselves (nothing is changed) and print their names on the serial
# console; each page is saved as a screenshot (out/assistant-*.png, uploaded
# with the logs) and must show a window, not a text console.
#
#   1. the live ISO starts the graphical installer by itself (tty1)
#   2. the installed system's first boot starts the graphical setup; then it
#      restarts into Recovery
#   3. Recovery starts the graphical Recovery (its rows pressed), without
#      the first-boot setup and without a password (nobody to ask yet)
#   4. a whole installation and first-boot setup through the windows
#      (xeeonos.assistant-drive: the buttons are pressed by themselves)
#   5. a compositor that never shows the window (xeeonos.assistant-test-hang):
#      it is stopped and the text version takes over
#   6. the live ISO starts quietly, with the boot screen (logo and bar), and
#      the installer on tty1 waits for the graphics driver (bochs, the VM's
#      card), which takes the screen over from the firmware's (simpledrm)
source "$(dirname "$0")/common.sh"
pack_iso
fresh_disk
vars=(--efivars out/vars.fd)
tour=(--cmdline xeeonos.assistant-tour)

# --screenshot options, one per page: out/assistant-<part>-<n>-<page>.ppm
shots() {
    local part=$1 n=0 page
    shift
    for page in "$@"; do
        n=$((n + 1))
        printf -- '--screenshot\0ASSISTANT-PAGE %s([[:space:]]|$)\0out/assistant-%s-%02d-%s.ppm\0' \
            "$page" "$part" "$n" "$page"
    done
}
check_shots() {
    local f
    for f in out/assistant-"$1"-*.ppm; do
        [[ -e $f ]] || continue
        python3 tools/ci/check-screen.py "$f" window
        mv "$f.png" "${f%.ppm}.png" && rm "$f"
    done
}

echo "::group::1. The graphical installer"
mapfile -d '' opts < <(shots install welcome checks how disk partitions password summary)
# (A blank disk to install on: the tour chooses it, nothing is written.)
tools/boot-test.sh "${tour[@]}" "${opts[@]}" --disk out/blank.raw \
    --expect "ASSISTANT-STARTED" \
    --expect "ASSISTANT-PAGE summary" \
    --expect "ASSISTANT-TOUR-DONE" \
    "out/xeeonos-$VERSION.iso" out/serial-assistant-install.log
! grep -q "ASSISTANT-TOUR-ERROR" out/serial-assistant-install.log
rm out/blank.raw
check_shots install
echo "::endgroup::"

echo "::group::2. The graphical first-boot setup"
mapfile -d '' opts < <(shots setup language keyboard timezone network apps account disk-password recovery-key done)
tools/boot-test.sh "${vars[@]}" "${tour[@]}" --first-boot "${opts[@]}" \
    --run "/bin/sh -c 'test -e /run/xeeonos-assistant/tour-done && echo SETUP-TOUR-FINISHED; test -e /var/lib/xeeonos/setup-done || echo NOTHING-SET-UP; xctl recovery --yes'" \
    --expect "ASSISTANT-STARTED" \
    --expect "ASSISTANT-TOUR-DONE" \
    --expect "SETUP-TOUR-FINISHED" \
    --expect "NOTHING-SET-UP" \
    --expect "Restarting into Recovery" \
    out/disk.raw out/serial-assistant-setup.log
check_shots setup
echo "::endgroup::"

echo "::group::3. The graphical Recovery"
mapfile -d '' opts < <(shots recovery recovery restore erase encryption)
tools/boot-test.sh "${vars[@]}" "${tour[@]}" "${opts[@]}" \
    --run "/bin/sh -c 'grep -qw xeeonos[.]recovery /proc/cmdline && echo IN-RECOVERY; systemctl show -P ConditionResult xeeonos-setup.service | sed s,^,SETUP-RAN-,; while [ ! -e /run/xeeonos-assistant/tour-done ]; do sleep 2; done; echo RECOVERY-TOUR-FINISHED'" \
    --expect "IN-RECOVERY" \
    --expect "SETUP-RAN-no" \
    --expect "ASSISTANT-STARTED" \
    --expect "ASSISTANT-PAGE restore" \
    --expect "ASSISTANT-PAGE erase" \
    --expect "ASSISTANT-PAGE encryption" \
    --expect "ASSISTANT-TOUR-DONE" \
    --expect "RECOVERY-TOUR-FINISHED" \
    out/disk.raw out/serial-assistant-recovery.log
# The tour presses the rows of the main page: each must open its page.
! grep -q "ASSISTANT-TOUR-ERROR" out/serial-assistant-recovery.log
check_shots recovery
echo "::endgroup::"

echo "::group::4. Install through the graphical installer (its buttons pressed)"
# xeeonos.assistant-drive: the main button of every page is pressed by
# itself, as a person would: language, Install, erase a disk, the disk, no
# disk password, the disk's name typed, Erase and Install. Then the
# installed system's first boot runs the graphical setup the same way
# (account "Ada Lovelace") without asking again for the language and the
# keyboard, and the system starts with that user.
drive=(--cmdline xeeonos.assistant-drive)
tools/boot-test.sh "${drive[@]}" --disk out/target.raw \
    --screenshot "ASSISTANT-PAGE summary" out/assistant-drive-1-summary.ppm \
    --screenshot "ASSISTANT-PAGE done" out/assistant-drive-2-done.ppm \
    --expect "ASSISTANT-DRIVE-PRESS welcome" \
    --expect "ASSISTANT-DRIVE-PRESS summary" \
    --expect "ASSISTANT-DRIVE-DONE" \
    "out/xeeonos-$VERSION.iso" out/serial-assistant-drive-install.log
! grep -q "ASSISTANT-DRIVE-ERROR" out/serial-assistant-drive-install.log
check_shots drive
tools/boot-test.sh "${drive[@]}" --first-boot \
    --screenshot "ASSISTANT-PAGE recovery-key|ASSISTANT-PAGE done" out/assistant-drive-3-setup.ppm \
    --run "/bin/sh -c 'test -e /var/lib/xeeonos/setup-done && echo SETUP-DONE; id -nu 1000 | sed s,^,USER-,; xctl status --check'" \
    --expect "ASSISTANT-DRIVE-PRESS account" \
    --expect "ASSISTANT-DRIVE-DONE" \
    --expect "SETUP-DONE" \
    --expect "USER-[a-z]" \
    --expect "check: sealed system OK" \
    out/target.raw out/serial-assistant-drive-setup.log
! grep -q "ASSISTANT-DRIVE-ERROR" out/serial-assistant-drive-setup.log
# The language and the keyboard chosen in the installer are not asked again.
if grep -Eq "ASSISTANT-PAGE (language|keyboard)\b" out/serial-assistant-drive-setup.log; then
    echo "the setup asked again for the language or the keyboard chosen in the installer" >&2
    exit 1
fi
check_shots drive
rm out/target.raw
echo "::endgroup::"

echo "::group::5. The text version when the graphics do not work"
tools/boot-test.sh --cmdline "xeeonos.assistant-tour xeeonos.assistant-test-hang" \
    --expect "no window after 45 s; stopping the graphics" \
    --expect "ASSISTANT-TEXT-FALLBACK" \
    "out/xeeonos-$VERSION.iso" out/serial-assistant-fallback.log
echo "::endgroup::"

echo "::group::6. The boot screen of the live ISO; the installer waits for the graphics driver"
# (Plymouth owns the console: the answers go straight to the serial port.)
tools/boot-test.sh --plymouth \
    --screenshot "LIVE-SHOW-BOOT-SCREEN" out/screen-live-boot.ppm \
    --run "/bin/sh -c 'exec > /dev/ttyS0 2>&1; \
grep -q quiet.splash /proc/cmdline && echo LIVE-CMDLINE-SILENT; \
plymouth --ping && echo LIVE-PLYMOUTH-RUNNING; \
plymouth-set-default-theme | sed s,^,LIVE-THEME-,; \
echo LIVE-SHOW-BOOT-SCREEN; sleep 15; \
systemctl start xeeonos-graphics.service; \
journalctl -b --no-pager -o cat -u xeeonos-graphics.service | grep ^Graphics: | sed s,^,LIVE-GFX-,; \
systemctl list-dependencies --after --plain --no-pager getty@tty1.service | grep -q xeeonos-graphics.service && echo LIVE-INSTALLER-AFTER-GRAPHICS; \
plymouth quit'" \
    --expect "LIVE-CMDLINE-SILENT" \
    --expect "LIVE-PLYMOUTH-RUNNING" \
    --expect "LIVE-THEME-xeeonos" \
    --expect "LIVE-GFX-Graphics: [0-9a-f:.]+ bochs[-_]drm \\(card[0-9]+\\), ready" \
    --expect "LIVE-INSTALLER-AFTER-GRAPHICS" \
    "out/xeeonos-$VERSION.iso" out/serial-assistant-live-boot.log
python3 tools/ci/check-screen.py out/screen-live-boot.ppm logo
echo "::endgroup::"
