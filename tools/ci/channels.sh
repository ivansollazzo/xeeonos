#!/usr/bin/env bash
# Changing channel (xctl channel set): `xctl update` installs a build only if
# its build code (tools/build-code.sh: <cycle><letter><count>) is newer than
# the running one's, whatever its version name. After a
# change of channel the newer build can have a version that sorts lower
# (stable 26.12.7 -> testing 26.12-testing.481), and the other way round
# (testing -> stable) nothing is installed until stable has a newer build.
#
# The two builds of this run stand for the two channels: the next version
# ($NEXT: newer code, higher version) plays the role of the running build,
# this build ($VERSION, lower version) the other channel's. The code of the
# build offered is the one in its signed manifest (xeeonos_<v>.build-<code>):
# the test gives it the code each step needs and signs the manifest again
# (a throwaway key). One story on one disk:
#   1. a disk with $NEXT, as the installer writes it
#   2. the other channel has an older build: nothing installed
#   3. the other channel has a newer build with a lower version: installed
#   4. it starts (systemd-boot prefers it although its version sorts lower);
#      once it started correctly, the preference goes and $NEXT is kept for
#      rollback
#   5. a build with a higher version but an older code: not installed
#   6. xctl rollback goes back to $NEXT, the version left (higher version)
#   7. $NEXT starts again
# (A newer build with a higher version, the usual case, is test update.)
source "$(dirname "$0")/common.sh"
sys=$(dirname "$(find build -name SHA256SUMS -path '*update-system*' -print -quit)")
next=$(dirname "$(find build -name SHA256SUMS -path '*update-next*' -print -quit)")
[[ -e $sys/xeeonos_$VERSION.efi && -e $next/xeeonos_$NEXT.efi ]] ||
    { echo "update files of $VERSION and $NEXT not found in build/" >&2; exit 1; }

code() { # <update dir> <version>: the build code in its manifest
    sed -n "s/^[0-9a-f]*  xeeonos_$2\.build-\([0-9]*[A-Z][0-9]*\)$/\1/p" "$1/SHA256SUMS"
}
c_sys=$(code "$sys" "$VERSION")
c_next=$(code "$next" "$NEXT")
echo "Build codes: $VERSION = $c_sys, $NEXT = $c_next"
[[ $c_sys =~ ^([0-9]+)[A-Z]([0-9]+)$ ]] || { echo "no build code in the manifest of $VERSION" >&2; exit 1; }
cycle_sys=${BASH_REMATCH[1]} count_sys=${BASH_REMATCH[2]}
[[ $c_next =~ ^([0-9]+)[A-Z]([0-9]+)$ ]] || { echo "no build code in the manifest of $NEXT" >&2; exit 1; }
cycle_next=${BASH_REMATCH[1]} count_next=${BASH_REMATCH[2]}
(( cycle_next > cycle_sys || (cycle_next == cycle_sys && count_next > count_sys) )) ||
    { echo "the code of $NEXT must be newer than the code of $VERSION" >&2; exit 1; }

export GNUPGHOME=$RUNNER_TEMP/test-gnupg
mkdir -m 700 "$GNUPGHOME"
gpg --batch --passphrase '' --quick-gen-key "XeeonOS CI test key" ed25519 sign 1d
gpg --export > "$RUNNER_TEMP/test-keyring.gpg"
keyring=(--credential "xctl.keyring=$RUNNER_TEMP/test-keyring.gpg")

# A copy of an update (links: the files are large) whose manifest says
# build code <code>, signed with the test key.
offer() { # <update dir> <version> <code> <out dir>
    local dir=$1 v=$2 n=$3 out=$4
    mkdir -p "$out"
    cp -l "$dir"/* "$out/"
    rm -f "$out/xeeonos_$v".build-* "$out"/*.gpg
    echo "$n" > "$out/xeeonos_$v.build-$n"
    grep -v "  xeeonos_$v\.build-" "$dir/SHA256SUMS" > "$out/SHA256SUMS.new"
    (cd "$out" && sha256sum -- "xeeonos_$v.build-$n") >> "$out/SHA256SUMS.new"
    rm "$out/SHA256SUMS"   # (a link to the original)
    mv "$out/SHA256SUMS.new" "$out/SHA256SUMS"
    for manifest in SHA256SUMS SHA256SUMS.delta; do
        gpg --batch --yes --local-user "XeeonOS CI test key" --detach-sign \
            --output "$out/$manifest.gpg" "$out/$manifest"
    done
}
# The other channel's build as it is (older), from a later cycle (newer),
# and the next version with a code just before this build's.
offer "$sys" "$VERSION" "$c_sys" out/channel-older
offer "$sys" "$VERSION" "$((cycle_next + 1))T1" out/channel-newer
offer "$next" "$NEXT" "${cycle_sys}S$((count_sys - 1))" out/channel-higher-version-older

# The UEFI variables are kept from one boot to the next, as on a real
# computer: the preferred version (bootctl set-preferred) is one of them.
efivars=(--efivars out/channels-efivars.fd)
rm -f out/channels-efivars.fd
fetch="systemctl start network-online.target; X='--from http://10.0.2.2:8080 --keyring /run/credentials/@system/xctl.keyring'"
# Is a kernel of <version> in the boot menu?
in_menu() { echo "ls \$(bootctl -p)/EFI/Linux | grep -Eq '^xeeonos_${1//./\\.}(\\+[0-9-]+)?\\.efi\$'"; }

step() { # <number> <title> <script> <boot-test options...>
    local n=$1 title=$2 script=$3
    shift 3
    echo "::group::$n. $title"
    printf '%s\n' "$script" > "out/channels-$n.sh"
    tools/boot-test.sh "${efivars[@]}" --credential "step=out/channels-$n.sh" \
        --run "/bin/sh /run/credentials/@system/step" "$@" \
        out/disk.raw "out/serial-channels-$n.log"
    echo "::endgroup::"
}

echo "::group::1. A disk with XeeonOS $NEXT"
WORK=$RUNNER_TEMP tools/ext/mkdisk.sh "$next" "$NEXT" out/disk.raw
echo "::endgroup::"
step 1 "XeeonOS $NEXT starts" "xctl status" \
    --expect "Version: +$NEXT[[:cntrl:]]*$" \
    --expect "Build number: +$c_next" \
    --expect "$NEXT +good, running"

step 2 "The other channel has an older build: nothing installed" "
$fetch
xctl update --check \$X
xctl update \$X
$(in_menu "$VERSION") && echo INSTALLED-$VERSION || echo NOT-INSTALLED
" --http out/channel-older "${keyring[@]}" \
    --expect "The source has XeeonOS $VERSION(, build number [0-9A-Z]+)?, which is older than the running XeeonOS $NEXT(, build number [0-9A-Z]+)?: nothing to do" \
    --expect "NOT-INSTALLED"
[[ $(grep -c "which is older than the running" "out/serial-channels-2.log") -ge 2 ]]

step 3 "The other channel has a newer build, with a lower version: installed" "
$fetch
xctl update --check \$X
xctl update \$X
" --http out/channel-newer "${keyring[@]}" \
    --expect "XeeonOS $VERSION(, build number [0-9A-Z]+)?,? is available \\(running: $NEXT(, build number [0-9A-Z]+)?\\)" \
    --expect "XeeonOS $VERSION(, build number [0-9A-Z]+)?,? is installed"

step 4 "XeeonOS $VERSION starts; the preference goes once it started correctly" "
xctl status
xctl boot-menu --sync
B=\$(bootctl -p)
ls \$B/EFI/xeeonos/previous | sed s,^,KEPT-,
ls /sys/firmware/efi/efivars | grep -q '^LoaderEntryPreferred-' && echo PREFERRED-LEFT || echo PREFERRED-NONE
xctl status --check
" \
    --expect "Version: +$VERSION[[:cntrl:]]*$" \
    --expect "$VERSION +good, running" \
    --expect "KEPT-xeeonos_$NEXT\.efi" \
    --expect "PREFERRED-NONE" \
    --expect "check: sealed system OK"

step 5 "A build with a higher version but an older code: nothing installed" "
$fetch
xctl update \$X
" --http out/channel-higher-version-older "${keyring[@]}" \
    --expect "The source has XeeonOS $NEXT(, build number [0-9A-Z]+)?, which is older than the running XeeonOS $VERSION(, build number [0-9A-Z]+)?: nothing to do"

step 6 "xctl rollback goes back to the version left, $NEXT" "
xctl rollback --yes
" \
    --expect "XeeonOS $VERSION(, build number [0-9A-Z]+)? is disabled\. Restart to go back to XeeonOS $NEXT(, build number [0-9A-Z]+)?\."

step 7 "XeeonOS $NEXT starts again" "xctl status; xctl status --check" \
    --expect "Version: +$NEXT[[:cntrl:]]*$" \
    --expect "$NEXT +good, running" \
    --expect "$VERSION +bad" \
    --expect "check: sealed system OK"
