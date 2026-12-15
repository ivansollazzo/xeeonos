#!/usr/bin/env bash
# Hibernation: the VM hibernates into the swap file and powers off; at the
# next start the initrd unlocks the data partition and resumes the session,
# so the command of the first boot simply goes on (the one of the second
# boot runs only if the resume failed). A file in /dev/shm (memory only)
# proves that the session survived.
# Two boots sharing the UEFI variables (systemd notes where the image is in
# HibernateLocation, and the next start in LoaderEntryOneShot).
source "$(dirname "$0")/common.sh"
fresh_disk
vars=(--efivars out/vars.fd)

# Suspend, then hibernate (xctl power, docs/power.md): "Suspend" goes through
# xctl, which picks suspend-then-hibernate after 3 hours by default, and
# only suspend when the delay is 0. (QEMU cannot suspend: the choice is
# checked, the hibernation itself below.) Before hibernating, memory is kept
# free for the drivers (xeeonos-hibernate-memory; the VM has no video memory
# of its own, so 256 MiB), and nothing is done for the suspend step.
tools/boot-test.sh "${vars[@]}" \
    --run "/bin/sh -c 'xctl power | sed s,^,POWER-,; systemctl cat systemd-suspend.service | grep -q xctl.power && echo SUSPEND-VIA-XCTL; xctl power --suspend --dry-run | sed s,^,DEFAULT-,; xctl power --set-hibernate-delay 5; systemd-analyze cat-config systemd/sleep.conf | grep HibernateDelaySec | tail -n1 | sed s,^,DELAY-,; xctl power --set-hibernate-delay 0; xctl power --suspend --dry-run | sed s,^,OFF-,; xctl power --set-hibernate-delay 3; xctl power | sed s,^,BACK-,; SYSTEMD_SLEEP_ACTION=suspend /usr/lib/systemd/system-sleep/xeeonos-hibernate-memory pre suspend-then-hibernate; SYSTEMD_SLEEP_ACTION=hibernate /usr/lib/systemd/system-sleep/xeeonos-hibernate-memory pre suspend-then-hibernate | sed s,^,RESERVE-,; sed s,^,RESERVED-, /sys/power/reserved_size'" \
    --expect "POWER-Suspend: suspend, then hibernate after 3 hours" \
    --expect "SUSPEND-VIA-XCTL" \
    --expect "DEFAULT-suspend-then-hibernate" \
    --expect "DELAY-HibernateDelaySec=5h" \
    --expect "OFF-suspend" \
    --expect "BACK-Suspend: suspend, then hibernate after 3 hours" \
    --expect "RESERVE-Hibernation: 256 MiB kept free for the drivers" \
    --expect "RESERVED-268435456" \
    out/disk.raw out/serial-hibernate-0-power.log

tools/boot-test.sh "${vars[@]}" \
    --run "/bin/sh -c 'echo alive > /dev/shm/session; echo HIBERNATING; systemctl hibernate; sleep 5; cat /dev/shm/session | sed s,^,RESUMED-,; xctl status --check'" \
    --expect "HIBERNATING" \
    out/disk.raw out/serial-hibernate-1-sleep.log
tools/boot-test.sh "${vars[@]}" \
    --run "/bin/sh -c 'echo NOT-RESUMED'" \
    --expect "RESUMED-alive" \
    --expect "check: sealed system OK" \
    out/disk.raw out/serial-hibernate-2-resume.log
