#!/bin/bash
# boot.sh <bzImage> <initrd or -> <label>: boot under KVM, print the kernel's
# memory line, boot timings and (with an initrd) the modules loaded by udev.
set -u
k=$1; i=$2; label=$3
args=(-enable-kvm -cpu host -m 4096 -smp 4 -nographic -no-reboot -kernel "$k" -append "console=ttyS0 loglevel=7 ignore_loglevel panic=-1 rd.systemd.show_status=0")
if [ "$i" != - ]; then
  # A small extra archive: a unit that reports loaded modules and memory.
  d=$(mktemp -d); mkdir -p $d/etc/systemd/system/sysinit.target.wants
  cat > $d/etc/systemd/system/study.service <<'U'
[Unit]
DefaultDependencies=no
After=systemd-udev-trigger.service
[Service]
Type=oneshot
StandardOutput=tty
StandardError=tty
TTYPath=/dev/ttyS0
ExecStart=/bin/sh -c 'udevadm settle -t 30; sleep 3; echo "STUDY modules $(wc -l < /proc/modules) size_kib $(awk "{s+=\\$2} END {print int(s/1024)}" /proc/modules)"; grep -E "MemTotal|MemFree|MemAvailable|Shmem:" /proc/meminfo | sed "s/^/STUDY /"; awk "{print \\"STUDY mod \\" \\$1, \\$2}" /proc/modules'
U
  ln -s ../study.service $d/etc/systemd/system/sysinit.target.wants/study.service
  (cd $d && find . | cpio -o -H newc --quiet) > extra.cpio
  cat "$i" extra.cpio > initrd-study.bin
  args+=(-initrd initrd-study.bin)
fi
timeout 75 qemu-system-x86_64 "${args[@]}" > "boot-$label.log" 2>&1 < /dev/null
echo "## boot $label"
grep -E "Memory:|Unpacking initramfs|Freeing initrd memory|Run /init|Freeing unused kernel|STUDY (modules|Mem|Shmem)|Kernel panic" "boot-$label.log" | head -20
grep "STUDY mod " "boot-$label.log" | sort -k4 -n -r | head -25
echo "## last lines"; tail -25 "boot-$label.log"
