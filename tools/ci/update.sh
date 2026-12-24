#!/usr/bin/env bash
# First boot, A/B update over HTTP, rollback and installing the version left
# again, and the automatic fallback after a broken update. These steps form one story on one disk: each step starts
# from the disk the previous one left.
source "$(dirname "$0")/common.sh"
BROKEN=$VERSION.2   # a broken version after the next one

# A throwaway signing key for the test updates.
export GNUPGHOME=$RUNNER_TEMP/test-gnupg
mkdir -m 700 "$GNUPGHOME"
gpg --batch --passphrase '' --quick-gen-key "XeeonOS CI test key" ed25519 sign 1d
gpg --export > "$RUNNER_TEMP/test-keyring.gpg"
for manifest in SHA256SUMS SHA256SUMS.delta; do   # (.delta: the chunks, delta updates)
    gpg --batch --yes --local-user "XeeonOS CI test key" --detach-sign \
        --output "build/update-next/$manifest.gpg" "build/update-next/$manifest"
done
keyring=(--credential "xctl.keyring=$RUNNER_TEMP/test-keyring.gpg")
# systemd.run= replaces the boot target, so the normal services (network
# included) are not started: start the network first.
update="/bin/sh -c 'systemctl start network-online.target && /usr/bin/xctl update --from http://10.0.2.2:8080 --keyring /run/credentials/@system/xctl.keyring'"
check="/bin/sh -c 'systemctl start network-online.target && /usr/bin/xctl update --check --from http://10.0.2.2:8080 --keyring /run/credentials/@system/xctl.keyring && /usr/bin/xctl update --from http://10.0.2.2:8080 --keyring /run/credentials/@system/xctl.keyring'"
# Only the signed manifest of the next version, without its images: the
# version check must work with it, and must not try to download anything else
# (it would fail here).
mkdir -p out/manifest-only
cp build/update-next/SHA256SUMS build/update-next/SHA256SUMS.gpg out/manifest-only/
# The next version without its chunks: delta updates must fall back to the
# whole image (links, not copies: the files are large).
mkdir -p out/update-no-delta
cp -l build/update-next/* out/update-no-delta/
rm out/update-no-delta/*.chunks

echo "::group::1. First boot, sealed /usr"
fresh_disk
tools/boot-test.sh out/disk.raw out/serial-1-firstboot.log
echo "::endgroup::"

echo "::group::1b. The version check sees the next version, downloading only the manifest"
tools/boot-test.sh --http out/manifest-only "${keyring[@]}" \
    --run "/bin/sh -c 'systemctl start network-online.target && /usr/bin/xctl update --check --from http://10.0.2.2:8080 --keyring /run/credentials/@system/xctl.keyring'" \
    --expect "XeeonOS $NEXT(, build number [0-9A-Z]+)?,? is available \\(running: $VERSION(, build number [0-9A-Z]+)?\\)" \
    out/disk.raw out/serial-1b-check.log
echo "::endgroup::"

echo "::group::2. Delta update to the next version over HTTP (with the status file of the app)"
# Only the chunks of /usr the running version does not have are downloaded
# (the next version is built from the same packages: few). As the app
# Settings follows it (xeeonos-update.service sets XCTL_STATUS): the
# status file is sampled while it runs.
tools/boot-test.sh --http build/update-next "${keyring[@]}" \
    --run "/bin/sh -c 'systemctl start network-online.target && { (while sleep 0.5; do cat /run/xctl-status 2>/dev/null; done) > /run/status-samples & XCTL_STATUS=/run/xctl-status /usr/bin/xctl update --from http://10.0.2.2:8080 --keyring /run/credentials/@system/xctl.keyring; sed s,^,STATUS-, /run/xctl-status; grep percent= /run/status-samples | tail -n 1 | sed s,^,LASTPCT-,; grep -q phase=install /run/status-samples && echo SAW-INSTALL; grep -q phase=prepare /run/status-samples && echo SAW-PREPARE; }'" \
    --expect "Delta update: [0-9]+ of [0-9]+ MiB of /usr already here" \
    --expect "Delta update: the new /usr image is complete and verified" \
    --expect "XeeonOS $NEXT(, build number [0-9A-Z]+)?,? is installed" \
    --expect "STATUS-phase=done" \
    --expect "STATUS-version=$NEXT" \
    --expect "LASTPCT-percent=[1-9][0-9]*" \
    --expect "SAW-INSTALL" \
    --expect "SAW-PREPARE" \
    out/disk.raw out/serial-2-update.log
echo "::endgroup::"

echo "::group::3. The next version boots from slot B"
tools/boot-test.sh \
    --expect "Version: +$NEXT[[:cntrl:]]*$" \
    --expect "xeeonos_$NEXT  \(running\)" \
    --expect "xeeonos_${VERSION}[[:space:]]*\$" \
    --expect "$NEXT +good, running" \
    --expect "Snapshot: +.*-before-$NEXT" \
    --expect "check: sealed system OK" \
    out/disk.raw out/serial-3-after-update.log
echo "::endgroup::"

echo "::group::3b. Already up to date: nothing is downloaded"
tools/boot-test.sh --http out/manifest-only "${keyring[@]}" --run "$check" \
    --expect "XeeonOS $NEXT(, build number [0-9A-Z]+)? is up to date" \
    out/disk.raw out/serial-3b-up-to-date.log
[[ $(grep -c "is up to date" out/serial-3b-up-to-date.log) -ge 2 ]]
echo "::endgroup::"

# Only the running version stays in the boot menu once it started correctly
# (xeeonos-boot-menu.service, at every start; the tests replace the normal
# start, so it is started by hand): the previous one is kept out of the
# menu, and xctl rollback puts it back.
echo "::group::4. The previous version out of the boot menu; xctl rollback"
tools/boot-test.sh --run "/bin/sh -c 'B=\$(bootctl -p); systemctl start xeeonos-boot-menu.service; ls \$B/EFI/Linux | sed s,^,MENU-,; ls \$B/EFI/xeeonos/previous | sed s,^,KEPT-,; bootctl list --no-pager | grep -c title: | sed s,^,ENTRIES-,; /usr/bin/xctl rollback --yes; ls \$B/EFI/Linux | sed s,^,AFTER-,'" \
    --expect "MENU-xeeonos_$NEXT\.efi" \
    --expect "KEPT-xeeonos_$VERSION\.efi" \
    --expect "XeeonOS $NEXT(, build number [0-9A-Z]+)? is disabled\. Restart to go back to XeeonOS $VERSION(, build number [0-9A-Z]+)?\." \
    --expect "AFTER-xeeonos_$VERSION\.efi" \
    out/disk.raw out/serial-4-rollback.log
echo "::endgroup::"

echo "::group::5. The previous version boots again"
tools/boot-test.sh \
    --expect "Version: +$VERSION[[:cntrl:]]*$" \
    --expect "$VERSION +good, running" \
    --expect "$NEXT +bad" \
    --expect "check: sealed system OK" \
    --expect "XeeonOS $NEXT is turned off here" \
    out/disk.raw out/serial-5-after-rollback.log
echo "::endgroup::"

# A version turned off (by a rollback, or after failing to start) is not
# offered again by the daily check, but `xctl update` installs it again,
# writing it from scratch (the copy on the disk may be damaged).
# (Without its chunks: the whole image is downloaded instead.)
echo "::group::5b. Turned off: not offered by the check, installed again by xctl update"
tools/boot-test.sh --http out/update-no-delta "${keyring[@]}" --run "$check" \
    --expect "XeeonOS $NEXT is turned off on this computer" \
    --expect "Delta update not possible \(.*\): downloading the whole image" \
    --expect "The copy of XeeonOS $NEXT on this computer was removed" \
    --expect "XeeonOS $NEXT(, build number [0-9A-Z]+)?,? is installed" \
    out/disk.raw out/serial-5b-reinstall.log
echo "::endgroup::"

echo "::group::5c. The version installed again boots"
tools/boot-test.sh \
    --expect "Version: +$NEXT[[:cntrl:]]*$" \
    --expect "$NEXT +good, running" \
    --expect "check: sealed system OK" \
    out/disk.raw out/serial-5c-after-reinstall.log
echo "::endgroup::"

# The next version under a newer number, with the start of its /usr
# overwritten: it installs fine (the files match the signed manifest) but
# cannot start, because dm-verity refuses the damaged blocks. It replaces the
# next version's slot, so no intact copy of that /usr is left to start from.
# (A copy of the first version would not do: the boot menu sorts by the
# version inside the kernel file, so it would come after the running one.)
# Back to the first version, so that the broken one replaces the next one.
echo "::group::5d. xctl rollback again"
tools/boot-test.sh --run "/usr/bin/xctl rollback --yes" \
    --expect "XeeonOS $NEXT(, build number [0-9A-Z]+)? is disabled\. Restart to go back to XeeonOS $VERSION(, build number [0-9A-Z]+)?\." \
    out/disk.raw out/serial-5d-rollback-again.log
echo "::endgroup::"

echo "::group::6. Install a broken version"
src=out/broken-src
mkdir -p "$src"
cp "build/update-next/xeeonos_$NEXT.efi" "$src/xeeonos_$BROKEN.efi"
for f in build/update-next/xeeonos_"$NEXT".usr-*.raw.zst; do
    name=$(basename "$f" .zst)
    zstd -d --sparse --quiet "$f" -o "$src/xeeonos_$BROKEN${name#xeeonos_$NEXT}"
done
dd if=/dev/urandom of="$(echo "$src"/xeeonos_"$BROKEN".usr-x86-64.*.raw)" bs=1M count=1 conv=notrunc
SIGNING_KEY="XeeonOS CI test key" tools/mkupdate.sh "$src" "$BROKEN" out/update-broken
rm -rf "$src"
tools/boot-test.sh --http out/update-broken "${keyring[@]}" --run "$update" \
    --expect "XeeonOS $BROKEN(, build number [0-9A-Z]+)?,? is installed" \
    out/disk.raw out/serial-6-update-broken.log
echo "::endgroup::"

echo "::group::7. After 3 failed attempts, the previous version starts"
TIMEOUT=900 tools/boot-test.sh --allow-reboot \
    --expect "XeeonOS: this version failed to start; restarting" \
    --expect "Version: +$VERSION[[:cntrl:]]*$" \
    --expect "$VERSION +good, running" \
    --expect "$BROKEN +bad" \
    --expect "check: sealed system OK" \
    out/disk.raw out/serial-7-fallback.log
echo "::endgroup::"
