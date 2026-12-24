#!/usr/bin/env bash
# Install next to another system. The disk has "another system": a small EFI
# System Partition (100 MiB, too small for the kernels) and a data partition
# with a marker, then free space. XeeonOS goes into the free space with its
# own boot partition (XBOOTLDR); the other partitions must stay as they were.
# Then manual partitioning, from a plan (see below).
source "$(dirname "$0")/common.sh"
pack_iso
export DISK_SIZE=30G

truncate --size=30G out/other.raw
printf 'label: gpt\nstart=1MiB, size=100MiB, type=C12A7328-F81F-11D2-BA4B-00A0C93EC93B\nsize=2GiB, type=0FC63DAF-8483-4772-8E79-3D69D8477DE4\n' \
    | sfdisk --quiet out/other.raw
truncate --size=100M out/esp.img && mkfs.vfat -F 32 out/esp.img
dd if=out/esp.img of=out/other.raw bs=1M seek=1 conv=notrunc status=none
printf 'OTHER-SYSTEM-MARKER' | dd of=out/other.raw bs=1M seek=101 conv=notrunc status=none
rm out/esp.img

tools/boot-test.sh \
    --disk out/other.raw \
    --run "/bin/sh -c '/usr/bin/xctl install-system --disk /dev/vda --free-space --yes || { echo DIAG; systemd-repart --version; sfdisk -d /dev/vda; SYSTEMD_LOG_LEVEL=debug /usr/bin/xctl install-system --disk /dev/vda --free-space --yes; }; lsblk -o NAME,SIZE,PARTTYPENAME,LABEL /dev/vda'" \
    --expect "XeeonOS $(shown "$VERSION") is installed on /dev/vda" \
    "out/xeeonos-$VERSION.iso" out/serial-install-free.log
tools/boot-test.sh \
    --run "/bin/sh -c 'bootctl --print-boot-path | sed s,^,BOOT-PATH-,; head -c 19 /dev/vda2; echo; lsblk -o NAME,SIZE,PARTTYPENAME,LABEL /dev/vda; xctl status --check'" \
    --expect "BOOT-PATH-/boot" \
    --expect "OTHER-SYSTEM-MARKER" \
    --expect "check: sealed system OK" \
    out/other.raw out/serial-installed-free.log
rm out/other.raw

# Manual partitioning (the plan the graphical installer and the text editor
# write): a disk with a small EFI partition, an ext4 partition with a marker
# (shrunk from 4 to 2 GiB), a partition to delete and free space. The plan
# also creates an NTFS partition; XeeonOS takes the rest, with its own boot
# partition. The marker must survive the shrinking, the NTFS partition must
# exist, the deleted one must be gone, and the installed system must boot.
export DISK_SIZE=40G
truncate --size=40G out/manual.raw
printf 'label: gpt\nstart=1MiB, size=100MiB, type=C12A7328-F81F-11D2-BA4B-00A0C93EC93B\nsize=4GiB, type=0FC63DAF-8483-4772-8E79-3D69D8477DE4\nsize=1GiB, type=0FC63DAF-8483-4772-8E79-3D69D8477DE4, name=Old\n' \
    | sfdisk --quiet out/manual.raw
truncate --size=100M out/esp.img && mkfs.vfat -F 32 out/esp.img
dd if=out/esp.img of=out/manual.raw bs=1M seek=1 conv=notrunc,sparse status=none
mkdir -p out/linux-files && echo MANUAL-EXT4-MARKER > out/linux-files/marker
truncate --size=4G out/linux.img && mkfs.ext4 -q -L Linux -d out/linux-files out/linux.img
dd if=out/linux.img of=out/manual.raw bs=1M seek=101 conv=notrunc,sparse status=none
rm -r out/esp.img out/linux.img out/linux-files
MIB=$((1024 * 1024))
GIB=$((1024 * MIB))
# Sizes in bytes, on whole MiB; the usable end of the disk is 1 MiB before
# its end (the backup GPT).
cat > out/plan.json <<JSON
{"disk": "/dev/vda", "mode": "manual",
 "resize": [{"partition": "/dev/vda2", "size": $((2 * GIB))}],
 "delete": ["/dev/vda3"],
 "create": [{"start": $((2149 * MIB)), "size": $((1 * GIB)), "filesystem": "ntfs", "label": "Shared"}],
 "efi": "/dev/vda1",
 "xeeonos": {"start": $((3173 * MIB)), "size": $(((40959 - 3173) * MIB))},
 "encrypt": false, "language": "it_IT.UTF-8", "keyboard": "it"}
JSON
cat out/plan.json
tools/boot-test.sh \
    --disk out/manual.raw \
    --credential "xctl.plan=out/plan.json" \
    --run "/bin/sh -c 'p=/run/credentials/@system/xctl.plan; /usr/bin/xctl install-system --plan \$p --validate; /usr/bin/xctl install-system --plan \$p --status-file /run/status && grep -q ^overall=100 /run/status && echo STATUS-FILE-OK; lsblk -o NAME,SIZE,FSTYPE,PARTTYPENAME,LABEL /dev/vda'" \
    --expect "XeeonOS $(shown "$VERSION") is installed on /dev/vda" \
    --expect "STATUS-FILE-OK" \
    "out/xeeonos-$VERSION.iso" out/serial-install-manual.log
tools/boot-test.sh \
    --run "/bin/sh -c 'lsblk -o NAME,SIZE,FSTYPE,PARTTYPENAME,LABEL,PARTLABEL /dev/vda; bootctl --print-boot-path | sed s,^,BOOT-PATH-,; mkdir -p /run/m && mount -o ro LABEL=Linux /run/m && cat /run/m/marker; echo EXT4-SIZE-\$(lsblk -bno SIZE /dev/disk/by-label/Linux); echo NTFS-\$(blkid -o value -s TYPE /dev/disk/by-label/Shared); test -e /dev/disk/by-partlabel/Old || echo OLD-PARTITION-GONE; cat \$(bootctl -x)/EFI/xeeonos/locale | sed s,^,LOCALE-,; xctl status --check'" \
    --expect "BOOT-PATH-/boot" \
    --expect "MANUAL-EXT4-MARKER" \
    --expect "EXT4-SIZE-$((2 * GIB))" \
    --expect "NTFS-ntfs" \
    --expect "OLD-PARTITION-GONE" \
    --expect "LOCALE-keyboard=it" \
    --expect "check: sealed system OK" \
    out/manual.raw out/serial-installed-manual.log
rm out/manual.raw out/plan.json
