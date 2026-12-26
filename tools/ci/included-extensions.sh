#!/usr/bin/env bash
# The extensions included in the system, one boot for all three:
#
# Extension flatpak (extensions/flatpak, included): Flatpak with Flathub set up for the
# whole system, visible to the user of the setup, and GNOME Software with its
# Flatpak support; the default applications of GNOME (preinstall list,
# service, the setup's "no", xctl status).
#
# Extension printing (extensions/printing, included): CUPS starts on demand and can
# add a printer, network printers can be found (Avahi, .local names), and
# the Printers page of GNOME Settings can manage printers (cups-pk-helper).
#
# Extension scanner (extensions/scanner, included): SANE with the driverless
# backend (sane-airscan) on, ipp-usb ready for USB devices, Avahi running to
# find network scanners, and Document Scanner. The VM has no scanner: the
# test checks that everything is in place and that SANE starts and looks.
#
# Both open their ports in the firewall (local network only) while on.
source "$(dirname "$0")/common.sh"
fresh_disk
printf '%s\n' language=en_US.UTF-8 hostname=xeeonos-ci user=test \
    "fullname=Test User" password=test-password admin=yes > out/setup.txt
cat > out/included-test.sh <<'SCRIPT'
# Who laid the extensions at this first boot (the initrd, or the system).
journalctl -b --no-pager -o cat -u xeeonos-extensions-early.service -u xeeonos-extensions.service | sed s,^,EXT-,
# --- flatpak
flatpak --version | sed s,^,VERSION-,
flatpak remotes --system --columns=name,url | sed s,^,SYSTEM-,
su - test -c 'flatpak remotes --columns=name,options' | sed s,^,USER-,
# Installed applications appear in the menus through these directories.
su - test -c 'echo $XDG_DATA_DIRS' | sed s,^,DATADIRS-,
test -x /usr/bin/gnome-software && echo SOFTWARE-present
find /usr/lib/gnome-software -name '*flatpak*' | sed s,^,BACKEND-,
# Its icon in the menus and the dock: GTK and GNOME Shell look in the
# folders of the hicolor theme (no index there: it would leave out the
# extensions' icons, docs/extensions.md).
test -e /usr/share/icons/hicolor/icon-theme.cache || echo NO-ICON-INDEX
icon=$(sed -n 's/^Icon=//p' /usr/share/applications/org.gnome.Software.desktop | head -n1)
find /usr/share/icons/hicolor -name "$icon.*" | head -n1 | sed s,^,ICON-software-,
# The default applications (desktop list, extension service): the CI
# answers "no" at setup (tools/boot-test.sh), so nothing is downloaded.
grep -c '^\[Flatpak Preinstall ' /usr/share/flatpak/preinstall.d/gnome.preinstall | sed s,^,LIST-,
test -L /usr/lib/systemd/system/timers.target.wants/xeeonos-flatpak-preinstall.timer && echo TIMER-link
flatpak preinstall --help >/dev/null && echo PREINSTALL-supported
test -e /var/lib/xeeonos/flatpak-preinstall-off && echo OFF-chosen
/usr/lib/xeeonos/flatpak-preinstall && echo SCRIPT-quiet
xctl status | grep '^Apps:' | sed s,^,STATUS-,
# Browser connectors: permission for Firefox only and its setting (the
# proxy itself needs a desktop session: tools/ci/desktop.sh).
flatpak override --system --show org.mozilla.firefox | sed s,^,OVERRIDE-,
cat /var/lib/flatpak/extension/org.mozilla.firefox.systemconfig/x86_64/stable/defaults/pref/xeeonos-browser-connectors.js | sed s,^,FFPREF-,
# --- printing
# Started by the extension at boot (xctl extensions activate), and pulled in by
# sockets.target through the link the extension carries in /usr.
systemctl is-active cups.socket | sed s,^,SOCKET-,
test -L /usr/lib/systemd/system/sockets.target.wants/cups.socket && echo WANTS-link
# CUPS writes its printers in /etc/cups: a real directory, not the link.
test ! -L /etc/cups && test -w /etc/cups/cupsd.conf && echo ETC-writable
lpstat -r | sed s,^,CUPS-,
lpadmin -p ci -E -v socket://127.0.0.1:9100 -m raw 2>&1 | sed s,^,LPADMIN-,
lpstat -p ci | sed s,^,PRINTER-,
systemctl is-active avahi-daemon.service | sed s,^,AVAHI-,
grep '^hosts:' /etc/nsswitch.conf | sed s,^,NSS-,
test -x /usr/lib/cups-pk-helper-mechanism && echo PKHELPER-present
# --- scanner
scanimage --version | sed s,^,SANE-,
grep -qx airscan /etc/sane.d/dll.d/airscan && echo AIRSCAN-on
test -e /usr/lib/sane/libsane-airscan.so.1 && echo AIRSCAN-backend
# No scanner in the VM: SANE starts, looks (network included) and says so.
timeout 60 scanimage -L 2>&1 | sed s,^,LIST-,
systemctl cat ipp-usb.service >/dev/null && echo IPPUSB-present
systemctl is-active avahi-daemon.service | sed s,^,AVAHI-,
test -x /usr/bin/simple-scan && echo SIMPLESCAN-present
# Its icon in the menus and the dock: GTK and GNOME Shell look in the
# folders of the hicolor theme (no index there: it would leave out the
# extensions' icons, docs/extensions.md).
test -e /usr/share/icons/hicolor/icon-theme.cache || echo NO-ICON-INDEX
icon=$(sed -n 's/^Icon=//p' /usr/share/applications/org.gnome.SimpleScan.desktop | head -n1)
find /usr/share/icons/hicolor -name "$icon.*" | head -n1 | sed s,^,ICON-simplescan-,
xctl extensions list --offline | grep scanner | sed s,^,EXT-,
# --- the ports printing and scanner open (docs/firewall.md): local network
# only, and gone with the extension.
nft list chain inet xeeonos input > /tmp/fw.txt
grep -q 'ip saddr @local4 udp dport 5353 accept comment "printing"' /tmp/fw.txt && echo FW-printing
grep -q 'ip6 saddr @local6 udp dport { 5353, 3702 } accept comment "scanner"' /tmp/fw.txt && echo FW-scanner
grep -q 'ip saddr @local4 udp sport 3702 accept comment "scanner"' /tmp/fw.txt && echo FW-wsd
grep -q 'dport 631' /tmp/fw.txt || echo FW-no-631
xctl firewall | grep '^Extension' | sed s,^,FWSTATUS-,
xctl extensions disable --yes scanner >/dev/null 2>&1
nft list chain inet xeeonos input | grep -q '"scanner"' || echo FW-scanner-closed
xctl extensions enable scanner >/dev/null 2>&1
nft list chain inet xeeonos input | grep -q 'sport 3702' && echo FW-scanner-again
xctl status --check
SCRIPT
tools/boot-test.sh \
    --setup out/setup.txt \
    --credential included-test=out/included-test.sh \
    --run "/bin/sh /run/credentials/@system/included-test" \
    --expect "VERSION-Flatpak [0-9]" \
    --expect "SYSTEM-flathub.*https://dl.flathub.org/repo/" \
    --expect "USER-flathub.*system" \
    --expect "DATADIRS-.*/var/lib/flatpak/exports/share" \
    --expect "SOFTWARE-present" \
    --expect "BACKEND-.*flatpak" \
    --expect "NO-ICON-INDEX" \
    --expect "ICON-software-/usr/share/icons/hicolor/" \
    --expect "LIST-18" \
    --expect "TIMER-link" \
    --expect "PREINSTALL-supported" \
    --expect "OFF-chosen" \
    --expect "SCRIPT-quiet" \
    --expect "STATUS-Apps: +not installed \(chosen at the first start\)" \
    --expect "OVERRIDE-org.freedesktop.NativeMessagingProxy=talk" \
    --expect "FFPREF-pref\(\"widget.use-xdg-desktop-portal.native-messaging-proxy\", 2\);" \
    --expect "SOCKET-active" \
    --expect "WANTS-link" \
    --expect "ETC-writable" \
    --expect "CUPS-scheduler is running" \
    --expect "PRINTER-printer ci is idle" \
    --expect "AVAHI-active" \
    --expect "NSS-hosts:.*mdns_minimal" \
    --expect "PKHELPER-present" \
    --expect "SANE-scanimage .*backend version" \
    --expect "AIRSCAN-on" \
    --expect "AIRSCAN-backend" \
    --expect "LIST-.*No scanners were identified" \
    --expect "IPPUSB-present" \
    --expect "SIMPLESCAN-present" \
    --expect "ICON-simplescan-/usr/share/icons/hicolor/" \
    --expect "EXT-.*scanner +on .*included, special" \
    --expect "FW-printing" \
    --expect "FW-scanner" \
    --expect "FW-wsd" \
    --expect "FW-no-631" \
    --expect "FWSTATUS-Extension scanner: 5353/udp 3702/udp from 3702/udp \(local network only\)" \
    --expect "FW-scanner-closed" \
    --expect "FW-scanner-again" \
    --expect "check: sealed system OK" \
    out/disk.raw out/serial-included-extensions.log
