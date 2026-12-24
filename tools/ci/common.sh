# Shared by the CI test scripts (sourced).
set -euo pipefail
mkdir -p out
# How long one boot may take before the test fails. The CI opens KVM to the
# runner (.github/actions/vm-tools); without it QEMU emulates the processor
# and installing an update of the desktop image (about 2 GB) takes close to
# five minutes by itself.
if [[ -w /dev/kvm ]]; then
    export TIMEOUT=${TIMEOUT:-600}
else
    export TIMEOUT=${TIMEOUT:-900}
fi

# A fresh copy of the installed-system disk image in out/disk.raw.
# (Found wherever it is under build/: newer versions of download-artifact put
# a single artifact directly in build/, older ones in build/disk-image/.)
fresh_disk() {
    local image
    image=$(find build -name "xeeonos_$VERSION.raw.zst" -print -quit)
    [[ -n $image ]] || { echo "xeeonos_$VERSION.raw.zst not found in build/" >&2; exit 1; }
    zstd -d --sparse --quiet --force "$image" -o out/disk.raw
}

# The live ISO, carrying the system to install, in out/.
pack_iso() {
    tools/mkiso.sh "build/live/xeeonos_$VERSION.efi" "out/xeeonos-$VERSION.iso" build/update-system
}

# How xctl writes <version> for people (docs/updates.md), as a regex for
# --expect: `26.12-testing.7` reads "26.12 (testing build), build number
# 1T5,"; pull requests' names (26.12-dev.7) stay as they are.
shown() { # <version>
    local name
    name=$(tools/display-name.sh "$1" | sed 's/[.()]/\\&/g')
    echo "(${1//./\\.}|$name)(, build number [0-9A-Z]+)?,?"
}
