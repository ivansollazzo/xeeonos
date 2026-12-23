#!/usr/bin/env bash
# System extensions (xctl extensions, docs/extensions.md). One story on one disk:
#   1. the included ones (flatpak, printing, scanner) are on; a special one is not
#      turned off without asking; ci-hello (optional, the CI's test
#      extension, unknown to the system until then) is listed among those
#      that can be downloaded, then downloaded from a signed source and
#      turned on AT ONCE: it works and its hooks ran (Setup, Boot, Disable
#      masks a unit) in the same boot; flatpak is turned off at once
#   2. after a restart: all still so, Setup ran only once; the extensions
#      were laid over /usr by the initrd, the unit ci-hello's Disable= lists
#      was masked from the start (never started), and the rest ran after
#      udev's pass over the devices and before sysinit.target, with no
#      ordering cycle; an included
#      extension cannot be removed; ci-hello is removed at once (its
#      Cleanup runs, its program is gone, the masked unit is back), then
#      installed again from its file (not verified: with a warning) with
#      --no-apply, so only from the next restart
#   3. the extension from the file works, and its Setup ran again
#   (2 and 3: the initrd laid them over /usr before the switch to the
#   system, so the system did not lay them again)
#   4. the file is broken on purpose (its file system header wiped; a cut
#      erofs image still mounts, it is read lazily): the initrd cannot lay
#      the extensions,
#      the system does, without the broken one; the boot is not delayed
# (The real optional extensions are built and checked in the repository
# xeeonos/extensions.)
source "$(dirname "$0")/common.sh"
fresh_disk
system=$(dirname "$(find build -name SHA256SUMS -path '*update-system*' -print -quit)")
[[ -e $system/xeeonos_$VERSION.ci-hello.xext ]] || { echo "no ci-hello.xext in $system" >&2; exit 1; }

# A throwaway signing key, as for the update test.
export GNUPGHOME=$RUNNER_TEMP/test-gnupg
mkdir -m 700 "$GNUPGHOME"
gpg --batch --passphrase '' --quick-gen-key "XeeonOS CI test key" ed25519 sign 1d
gpg --export > "$RUNNER_TEMP/test-keyring.gpg"
gpg --batch --yes --local-user "XeeonOS CI test key" --detach-sign \
    --output "$system/SHA256SUMS.gpg" "$system/SHA256SUMS"

step() { # <number> <script> <boot-test options...>
    local n=$1 script=$2
    shift 2
    echo "::group::$n"
    printf '%s\n' "$script" > "out/extensions-$n.sh"
    tools/boot-test.sh --credential "ext-test=out/extensions-$n.sh" \
        --run "/bin/sh /run/credentials/@system/ext-test" "$@" \
        out/disk.raw "out/serial-extensions-$n.log"
    echo "::endgroup::"
}

step 1 "
xctl extensions list --offline
xctl extensions list --offline | grep -q ci-hello || echo NOT-KNOWN-ci-hello
xctl extensions disable flatpak </dev/null 2>&1 | sed s,^,ASK-,
systemctl start network-online.target
xctl extensions list --from http://10.0.2.2:8080 --keyring /run/credentials/@system/xctl.keyring | sed s,^,REMOTE-,
xctl extensions enable ci-hello --from http://10.0.2.2:8080 --keyring /run/credentials/@system/xctl.keyring
xeeonos-hello | sed s,^,HELLO-,
cat /var/lib/ci-hello/setup | sed s,^,SETUP-,
cat /run/ci-hello-boot | sed s,^,BOOT-,
systemctl is-enabled systemd-tmpfiles-clean.timer | sed s,^,MASK-,
xctl extensions list --offline | sed s,^,AFTER-,
xctl extensions list --installed | grep -q 'Available for' || echo INSTALLED-ONLY
xctl extensions search hello --installed | sed s,^,SEARCH-,
xctl update --extensions --check --from http://10.0.2.2:8080 --keyring /run/credentials/@system/xctl.keyring | sed s,^,EXTUPD-,
xctl extensions disable flatpak --yes
command -v flatpak >/dev/null || echo FLATPAK-gone
" --http "$system" --credential "xctl.keyring=$RUNNER_TEMP/test-keyring.gpg" \
    --expect "flatpak +on +.*\(included, special\)" \
    --expect "printing +on +.*\(included, special\)" \
    --expect "scanner +on +.*\(included, special\)" \
    --expect "NOT-KNOWN-ci-hello" \
    --expect "REMOTE-Available for XeeonOS" \
    --expect "REMOTE- +ci-hello +Test extension of the CI.*\(optional\)" \
    --expect "ASK-.*special extension and there is no terminal" \
    --expect "Signature: valid" \
    --expect "Extension ci-hello: on\." \
    --expect "HELLO-Hello from the ci-hello extension" \
    --expect "SETUP-set up" \
    --expect "BOOT-ci-hello" \
    --expect "MASK-masked-runtime" \
    --expect "AFTER- +ci-hello +on +.*\(optional\)" \
    --expect "INSTALLED-ONLY" \
    --expect "SEARCH- +ci-hello +on +Test extension" \
    --expect "EXTUPD-Extensions: up to date for XeeonOS" \
    --expect "Warning: flatpak is a special extension" \
    --expect "Extension flatpak: off\." \
    --expect "FLATPAK-gone"

step 2 "
xeeonos-hello | sed s,^,HELLO-,
test -e /run/xeeonos/extensions-early && echo EARLY-mark
journalctl -b --no-pager -u xeeonos-extensions-early.service | sed s,^,EARLY-,
journalctl -b --no-pager -u xeeonos-extensions.service | sed s,^,LATE-,
udev=\$(systemctl show -P ActiveEnterTimestampMonotonic systemd-udev-trigger.service)
ext=\$(systemctl show -P InactiveExitTimestampMonotonic xeeonos-extensions.service)
done=\$(systemctl show -P ActiveEnterTimestampMonotonic xeeonos-extensions.service)
sysinit=\$(systemctl show -P ActiveEnterTimestampMonotonic sysinit.target)
echo \"ORDER udev-trigger \$udev extensions \$ext-\$done sysinit \$sysinit\"
[ \"\$ext\" -gt 0 ] && [ \"\$ext\" -ge \"\$udev\" ] && [ \"\$done\" -le \"\$sysinit\" ] && echo ORDER-extensions-after-udev-before-sysinit
readlink /run/systemd/system/systemd-tmpfiles-clean.timer | sed s,^,EARLY-MASK-,
[ \"\$(systemctl show -P InactiveExitTimestampMonotonic systemd-tmpfiles-clean.timer)\" = 0 ] && echo MASKED-FROM-START
journalctl -b --no-pager | grep -i 'ordering cycle' || echo CYCLE-none
grep -c 'set up' /var/lib/ci-hello/setup | sed s,^,SETUP-TIMES-,
cat /run/ci-hello-boot | sed s,^,BOOT-,
grep -q '^ci-hello ' /var/lib/xeeonos/extensions-activated && echo ACTIVATED-recorded
test -s /var/cache/xctl/gsettings/gschemas.compiled && [ \"\$(sha256sum < /var/cache/xctl/gsettings/gschemas.compiled)\" = \"\$(sha256sum < /run/xeeonos/gsettings/gschemas.compiled)\" ] && echo SCHEMAS-cached
command -v flatpak >/dev/null || echo FLATPAK-still-gone
command -v lpstat >/dev/null && echo PRINTING-there
xctl extensions remove printing 2>&1 | sed s,^,REMOVE-,
xctl status --check
cp /var/lib/xeeonos/extensions/$VERSION/ci-hello.xext /var/tmp/ci-hello.xext
xctl extensions remove ci-hello
cat /var/lib/ci-hello/cleanup | sed s,^,CLEANUP-,
test -e /var/lib/ci-hello/setup || echo SETUP-undone
command -v xeeonos-hello >/dev/null || echo HELLO-gone
systemctl is-enabled systemd-tmpfiles-clean.timer | sed s,^,UNMASKED-,
xctl extensions install /var/tmp/ci-hello.xext </dev/null 2>&1 | sed s,^,ASK-,
xctl extensions install /var/tmp/ci-hello.xext --yes --no-apply
command -v xeeonos-hello >/dev/null || echo HELLO-not-yet
xctl extensions list --offline
" \
    --expect "HELLO-Hello from the ci-hello extension" \
    --expect "EARLY-mark" \
    --expect "EARLY-.*Extensions for XeeonOS .*ci-hello" \
    --expect "LATE-.*Extensions: laid over /usr by the initrd" \
    --expect "SETUP-TIMES-1" \
    --expect "ORDER-extensions-after-udev-before-sysinit" \
    --expect "EARLY-MASK-/dev/null" \
    --expect "MASKED-FROM-START" \
    --expect "CYCLE-none" \
    --expect "BOOT-ci-hello" \
    --expect "ACTIVATED-recorded" \
    --expect "SCHEMAS-cached" \
    --expect "FLATPAK-still-gone" \
    --expect "PRINTING-there" \
    --expect "REMOVE-.*cannot be removed" \
    --expect "Extensions: +ci-hello, printing" \
    --expect "check: sealed system OK" \
    --expect "Extension ci-hello: cleaned up" \
    --expect "CLEANUP-cleaned up" \
    --expect "SETUP-undone" \
    --expect "Extension ci-hello: removed\." \
    --expect "HELLO-gone" \
    --expect "UNMASKED-(static|enabled)" \
    --expect "ASK-.*not verified and there is no terminal" \
    --expect "Warning: ci-hello .* comes from a file: it is not signed" \
    --expect "Extension ci-hello: installed; on, from the next restart" \
    --expect "HELLO-not-yet" \
    --expect "ci-hello +on \(from the next restart\) +.*\(installed from a file, not verified\)"

step 3 "
xeeonos-hello | sed s,^,HELLO-,
cat /var/lib/ci-hello/setup | sed s,^,SETUP-AGAIN-,
xctl extensions list --offline
xctl status --check
journalctl -b --no-pager -u xeeonos-extensions.service | sed s,^,LATE-,
dd if=/dev/zero of=/var/lib/xeeonos/extensions-local/ci-hello.xext bs=4096 count=1 conv=notrunc
" \
    --expect "HELLO-Hello from the ci-hello extension" \
    --expect "LATE-.*Extensions: laid over /usr by the initrd" \
    --expect "SETUP-AGAIN-set up" \
    --expect "ci-hello +on +.*\(installed from a file, not verified\)" \
    --expect "flatpak +off " \
    --expect "Extensions: +ci-hello, printing" \
    --expect "check: sealed system OK"

step 4 "
journalctl -b --no-pager -u xeeonos-extensions-early.service | sed s,^,EARLY-,
test -e /run/xeeonos/extensions-early || echo EARLY-no-mark
command -v lpstat >/dev/null && echo PRINTING-there
command -v xeeonos-hello >/dev/null || echo HELLO-left-out
journalctl -b --no-pager -u xeeonos-extensions.service | sed s,^,LATE-,
" \
    --expect "EARLY-.*extensions not laid over /usr in the initrd" \
    --expect "EARLY-no-mark" \
    --expect "LATE-.*Extension ci-hello \(from a file\): left out" \
    --expect "PRINTING-there" \
    --expect "HELLO-left-out"
