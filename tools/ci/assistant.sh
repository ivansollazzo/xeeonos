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
#   3. Recovery starts the graphical Recovery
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
    --run "/bin/sh -c 'grep -qw xeeonos[.]recovery /proc/cmdline && echo IN-RECOVERY; while [ ! -e /run/xeeonos-assistant/tour-done ]; do sleep 2; done; echo RECOVERY-TOUR-FINISHED'" \
    --expect "IN-RECOVERY" \
    --expect "ASSISTANT-STARTED" \
    --expect "ASSISTANT-TOUR-DONE" \
    --expect "RECOVERY-TOUR-FINISHED" \
    out/disk.raw out/serial-assistant-recovery.log
check_shots recovery
echo "::endgroup::"
