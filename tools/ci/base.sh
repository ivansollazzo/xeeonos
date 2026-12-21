#!/usr/bin/env bash
# The base services of the installed system, on a fresh disk: swap in
# compressed memory and the swap file, the out-of-memory guard, the firewall,
# the scheduled jobs, disk health, crash logs, firmware updates and the bug
# report; the boot menu (loader.conf written by XeeonOS, xctl boot-menu).
# (No double quotes in the command: it goes inside systemd.run="...".)
# (systemd.run= replaces the boot target: sysinit.target is reached, so zram
# and the firewall are up; timers are only checked as enabled.)
source "$(dirname "$0")/common.sh"
fresh_disk
tools/boot-test.sh \
    --run "/bin/sh -c '\
S=systemctl; swapon --show=NAME,TYPE,PRIO | sed s,^,SWAP-,; \
\$S start systemd-oomd.service; for i in \$(seq 15); do oomctl dump | grep -A1 Swap.Monitored | grep -q Path:./\$ && { echo OOMD-WATCHES-SWAP; break; }; sleep 2; done; \
echo PSTORE-\$(\$S is-enabled systemd-pstore.service); \
xctl health; \
\$S is-active xeeonos-firewall.service | sed s,^,FIREWALL-,; \
nft list chain inet xeeonos input | grep -q policy.drop && echo INPUT-CLOSED; \
xctl firewall allow 2222/tcp; nft list chain inet xeeonos input | grep -q tcp.dport.2222.accept && echo PORT-OPEN; \
xctl firewall deny 2222/tcp; nft list chain inet xeeonos input | grep -q 2222 || echo PORT-CLOSED; \
xctl firewall status; \
for t in xeeonos-update-check xeeonos-scrub xeeonos-health fstrim fwupd-refresh; do echo TIMER-\$t.timer-\$(\$S is-enabled \$t.timer); done; \
xctl update --check; \
\$S cat fwupd.service >/dev/null && command -v fwupdmgr >/dev/null && echo HAS-FWUPD; \
xctl report && tar --zstd -tf /var/tmp/xeeonos-report-*.tar.zst | grep -c .txt | sed s,^,REPORT-FILES-,'" \
    --expect "SWAP-/dev/zram0 +partition +100" \
    --expect "SWAP-/swap/swapfile +file +10" \
    --expect "OOMD-WATCHES-SWAP" \
    --expect "PSTORE-enabled" \
    --expect "Disk health: good" \
    --expect "FIREWALL-active" \
    --expect "INPUT-CLOSED" \
    --expect "PORT-OPEN" \
    --expect "PORT-CLOSED" \
    --expect "Firewall: +on" \
    --expect "TIMER-xeeonos-update-check.timer-enabled" \
    --expect "TIMER-xeeonos-scrub.timer-enabled" \
    --expect "TIMER-xeeonos-health.timer-enabled" \
    --expect "TIMER-fstrim.timer-enabled" \
    --expect "TIMER-fwupd-refresh.timer-enabled" \
    --expect "(development build without an update channel: nothing to check|Checking ghcr\.io/.*:$(tools/version.sh --channel)\.\.\.)" \
    --expect "HAS-FWUPD" \
    --expect "REPORT-FILES-18" \
    out/disk.raw out/serial-base.log

# The options of the data partition (compressed, noatime), the translations of
# xctl, and the boot menu, in a second start of the same disk (the kernel
# command line, which carries the test command, has a size limit; keep each
# command well under about 1100 characters): the boot menu is hidden by default,
# xctl boot-menu --set-timeout, put back at every start; a stray kernel of
# another system makes the default 5 seconds (installed next to another one).
tools/boot-test.sh \
    --run "/bin/sh -c '\
O=\$(findmnt -no OPTIONS /); for o in compress=zstd:1 noatime; do echo ,\$O, | grep -q ,\$o, && echo ROOTFS-\$o; done; \
ls /usr/share/locale/*/LC_MESSAGES/xctl.mo | wc -l | sed s,^,XCTL-TRANSLATIONS-,; \
S=systemctl; L=\$(bootctl -p)/loader/loader.conf; \$S start xeeonos-boot-menu.service; \
grep -qx timeout.menu-hidden \$L && grep -qx editor.no \$L && echo MENU-HIDDEN; \
grep -qx secure-boot-enroll.force \$L && test -e \$(bootctl -p)/loader/keys/auto/db.auth && echo MENU-ENROLL; \
xctl boot-menu --set-timeout 5 && grep -qx timeout.5 \$L && echo MENU-5S; \
xctl boot-menu --set-timeout 0 && grep -qx timeout.menu-hidden \$L && echo timeout 2 > \$L && \$S restart xeeonos-boot-menu.service && grep -qx timeout.menu-hidden \$L && grep -qx editor.no \$L && echo MENU-RESTORED; \
rm /etc/xeeonos/boot-menu; touch \$(bootctl -p)/EFI/Linux/other.efi; \$S restart xeeonos-boot-menu.service; grep -qx timeout.5 \$L && echo MENU-OTHER-SYSTEM; rm \$(bootctl -p)/EFI/Linux/other.efi; \
xctl boot-menu --set-timeout 99 || echo MENU-REFUSED'" \
    --expect "ROOTFS-compress=zstd:1" \
    --expect "ROOTFS-noatime" \
    --expect "XCTL-TRANSLATIONS-5" \
    --expect "MENU-HIDDEN" \
    --expect "MENU-ENROLL" \
    --expect "MENU-5S" \
    --expect "MENU-RESTORED" \
    --expect "MENU-OTHER-SYSTEM" \
    --expect "MENU-REFUSED" \
    out/disk.raw out/serial-base-boot-menu.log
