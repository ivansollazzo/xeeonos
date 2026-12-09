#!/usr/bin/env bash
# Try one extension on the real XeeonOS it is made for, in a virtual machine
# (KVM when the runner has it): a disk made from the system's update files
# (tools/ext/mkdisk.sh), booted with tools/boot-test.sh.
#   boot 1: xctl downloads the extension from a signed source and turns it on
#           (at once, or from the next restart: both are accepted)
#   boot 2: it is merged into /usr, its units and hooks have run, and its
#           own test passes (extensions/<name>/test, run as root, if any)
#
# Usage: tools/ext/boot-check.sh <repository> <version> <name> <out dir> <system dir>
#   <repository>  the directory holding extensions/<name>/
#   <out dir>     holds xeeonos_<version>.<name>.xext and <name>.conf (and
#                 those of the extensions it needs)
#   <system dir>  the system's update files (a build's update artifact, or
#                 xeeonos-extensions' tools/fetch-system.sh --boot <version>)
# boot-test.sh is the one of this repository (tools/boot-test.sh).
set -euo pipefail
tools=$(realpath "$(dirname "$0")")
version=${2:?usage: boot-check.sh <repository> <version> <name> <out dir> <system dir>}
name=${3:?name missing}
out=$(realpath "${4:?out dir missing}")
sys=$(realpath "${5:?system dir missing}")
cd "${1:?repository missing}"
work=$(mktemp -d -p "${WORK:-${RUNNER_TEMP:-/tmp}}")
"$tools/mkdisk.sh" "$sys" "$version" "$work/disk.raw"

# A source like the published one: the two files, a manifest signed with a
# throwaway key, given to xctl as the trusted key for this test only.
http=$work/http
mkdir "$http"
ln "$out/xeeonos_$version.$name.xext" "$http/" 2>/dev/null || cp "$out/xeeonos_$version.$name.xext" "$http/"
cp "$out/$name.conf" "$http/"
# The extensions it needs (Requires=), built next to it: xctl offers to turn
# them on too (--yes answers).
yes=""
for dep in $("$tools/requires.sh" . "$name"); do
    ln "$out/xeeonos_$version.$dep.xext" "$http/" 2>/dev/null || cp "$out/xeeonos_$version.$dep.xext" "$http/"
    cp "$out/$dep.conf" "$http/"
    yes=--yes
done
(cd "$http" && sha256sum ./* | sed 's, \./, ,' > SHA256SUMS)
export GNUPGHOME=$work/gnupg
mkdir -m 700 "$GNUPGHOME"
gpg --batch --quiet --passphrase '' --quick-gen-key "XeeonOS extensions CI test key" ed25519 sign 1d
gpg --export > "$work/keyring.gpg"
gpg --batch --yes --local-user "XeeonOS extensions CI test key" --detach-sign \
    --output "$http/SHA256SUMS.gpg" "$http/SHA256SUMS"

boot() { # <step> <script> <boot-test options...>
    local n=$1
    printf '%s\n' "$2" > "$work/step-$n.sh"
    shift 2
    echo "::group::$name: boot $n"
    # A disk large enough for the biggest extension (rocm-sdk, about 12 GB,
    # downloaded into the data partition next to two 8 GB /usr slots); the
    # file is sparse, so only what is written takes room on the runner.
    DISK_SIZE=${DISK_SIZE:-64G} TIMEOUT=${TIMEOUT:-1200} "$tools/../boot-test.sh" --credential "ext-test=$work/step-$n.sh" \
        --run "/bin/bash /run/credentials/@system/ext-test" "$@" \
        "$work/disk.raw" "$work/serial-$n.log"
    echo "::endgroup::"
}

boot 1 "
systemctl start network-online.target
xctl extensions enable $name $yes --from http://10.0.2.2:8080 --keyring /run/credentials/@system/xctl.keyring
" --http "$http" --credential "xctl.keyring=$work/keyring.gpg" \
    --expect "Signature: valid" \
    --expect "Extension $name: on"

test_options=()
if [[ -f extensions/$name/test ]]; then
    test_options=(--credential "ext-own-test=extensions/$name/test")
fi
boot 2 "
xctl extensions list
test -e /usr/lib/extension-release.d/extension-release.$name && echo MERGED-$name
if [[ -e /run/credentials/@system/ext-own-test ]]; then
    bash -e /run/credentials/@system/ext-own-test 2>&1 | sed 's,^,TEST: ,'
    [[ \${PIPESTATUS[0]} == 0 ]] && echo TEST-PASSED-$name
else
    echo TEST-PASSED-$name
fi
xctl status --check
" "${test_options[@]}" \
    --expect "MERGED-$name" \
    --expect "TEST-PASSED-$name"
rm -rf "$work"
