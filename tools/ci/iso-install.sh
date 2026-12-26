#!/usr/bin/env bash
# The live ISO boots, installs XeeonOS on a blank disk, and the installed
# system boots; the network ISO (live only) downloads the system, installs
# it, and that boots too. Last, the ISO kept as a file on a USB stick (as
# Ventoy does): the installer finds it and installs from it, offline.
source "$(dirname "$0")/common.sh"
pack_iso

echo "::group::1. The live system boots"
tools/boot-test.sh "out/xeeonos-$VERSION.iso" out/serial-live.log
echo "::endgroup::"

echo "::group::2. Install on a blank disk"
tools/boot-test.sh \
    --disk out/target.raw \
    --run "/bin/sh -c 'test -e /etc/arch-release || echo LIVE-NO-ARCH-RELEASE; /usr/bin/xctl install-system --disk /dev/vda --yes && exit 0; echo DIAG; ls -l /dev/disk/by-label; lsblk; ls /usr/lib/modules/*/kernel/drivers | head; journalctl -k -b --no-pager | grep -i -e sr0 -e sr_mod -e initramfs -e ahci -e ata; exit 1'" \
    --expect "LIVE-NO-ARCH-RELEASE" \
    --expect "XeeonOS $(shown "$VERSION") is installed on /dev/vda" \
    "out/xeeonos-$VERSION.iso" out/serial-install.log
echo "::endgroup::"

echo "::group::3. The installed system boots (with the boot menu the installer wrote)"
tools/boot-test.sh \
    --run "/bin/sh -c 'xctl status; xctl status --check; sed s,^,LOADER-, \$(bootctl -p)/loader/loader.conf; journalctl -b -o cat -u xeeonos-repart-announce.service | sed s,^,ANNOUNCE-,'" \
    --expect "LOADER-timeout menu-hidden" \
    --expect "ANNOUNCE-Finished Announce the system disk again after repartitioning" \
    --expect "LOADER-editor no" \
    --expect "Version: +$VERSION[[:cntrl:]]*$" \
    --expect "check: sealed system OK" \
    out/target.raw out/serial-installed.log
rm out/target.raw
echo "::endgroup::"

echo "::group::4. The network ISO downloads the system, installs it, and it boots"
# The network ISO carries only the live system (it is the one on GitHub
# Releases): the system is downloaded, here from a local web directory,
# signed with a throwaway key as in the update test.
tools/mkiso.sh "build/live/xeeonos_$VERSION.efi" "out/xeeonos-$VERSION-net.iso"
export GNUPGHOME=$RUNNER_TEMP/net-gnupg
mkdir -m 700 "$GNUPGHOME"
gpg --batch --passphrase '' --quick-gen-key "XeeonOS CI test key" ed25519 sign 1d
gpg --export > "$RUNNER_TEMP/net-keyring.gpg"
mkdir -p out/net-source
cp -l build/update-system/* out/net-source/ 2>/dev/null || cp build/update-system/* out/net-source/
gpg --batch --yes --local-user "XeeonOS CI test key" --detach-sign \
    --output out/net-source/SHA256SUMS.gpg out/net-source/SHA256SUMS
tools/boot-test.sh \
    --disk out/target.raw \
    --http out/net-source \
    --credential "xctl.keyring=$RUNNER_TEMP/net-keyring.gpg" \
    --run "/bin/sh -c 'systemctl start network-online.target && /usr/bin/xctl install-system --disk /dev/vda --yes --from http://10.0.2.2:8080 --keyring /run/credentials/@system/xctl.keyring'" \
    --expect "XeeonOS $(shown "$VERSION") is installed on /dev/vda" \
    "out/xeeonos-$VERSION-net.iso" out/serial-install-net.log
rm -r out/net-source
tools/boot-test.sh \
    --expect "Version: +$VERSION[[:cntrl:]]*$" \
    --expect "check: sealed system OK" \
    out/target.raw out/serial-installed-net.log
rm out/target.raw
echo "::endgroup::"

echo "::group::5. The ISO as a file on a USB stick (Ventoy): found and installed from"
# Ventoy starts an ISO kept as a file on its stick: no device carries the
# label XEEONOS. Here the live system starts from a network ISO with another
# label (so nothing is found by label, and there is no network to download
# from) and a USB stick (a FAT32 partition, as mtools can write it without root) holds
# the full ISO in a folder: the installer opens it and installs offline.
ISO_LABEL=XEEONOS_OTHER tools/mkiso.sh "build/live/xeeonos_$VERSION.efi" out/other-label.iso
iso_kib=$(( ($(stat -c %s "out/xeeonos-$VERSION.iso") + 1023) / 1024 ))
if (( iso_kib >= 4 * 1024 * 1024 )); then
    echo "the ISO is 4 GiB or more: it does not fit in a FAT32 file; use exFAT here" >&2
    exit 1
fi
# A partition table with one partition from 1 MiB, as Ventoy makes.
rm -f out/ventoy.raw
part_kib=$(( iso_kib + 65536 ))
truncate --size=$(( (part_kib + 2048) * 1024 )) out/ventoy.raw
echo 'start=2048, type=EBD0A0A2-B9E5-4433-87C0-68B6B72699C7' | sfdisk --quiet --label gpt out/ventoy.raw
mkfs.fat -F 32 -n VENTOY --offset=2048 out/ventoy.raw "$part_kib" >/dev/null
mmd -i out/ventoy.raw@@1M ::/ISO
mcopy -i out/ventoy.raw@@1M "out/xeeonos-$VERSION.iso" "::/ISO/xeeonos-$VERSION.iso"
tools/boot-test.sh \
    --disk out/target.raw \
    --usb-disk out/ventoy.raw \
    --run "/bin/sh -c 'test -e /dev/disk/by-label/XEEONOS || echo NO-LABEL; /usr/bin/xctl install-system --disk /dev/vda --yes; sed s,^,MEDIUM-, /run/xeeonos-medium; tail -n 3 /run/xeeonos-install.log | sed s,^,LOG-,'" \
    --expect "NO-LABEL" \
    --expect "XeeonOS $(shown "$VERSION") is installed on /dev/vda" \
    --expect "MEDIUM-iso /dev/sd[a-z]+1 /dev/sd[a-z]+ ISO/xeeonos-$VERSION.iso" \
    out/other-label.iso out/serial-install-ventoy.log
rm out/target.raw out/ventoy.raw out/other-label.iso
echo "::endgroup::"
