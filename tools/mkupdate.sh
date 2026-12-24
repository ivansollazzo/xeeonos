#!/usr/bin/env bash
# Assemble the update for one XeeonOS version: the files `xctl update` and
# systemd-sysupdate consume, plus a signed manifest.
#
#   xeeonos_<v>.efi                             kernel (UKI)
#   xeeonos_<v>.usr-x86-64.<uuid>.raw.zst        /usr partition
#   xeeonos_<v>.usr-x86-64-verity.<uuid>.raw.zst verity hash partition
#   xeeonos_<v>.manifest                         list of packages (if built)
#   xeeonos_<v>.build-<code>                     the build code (XEEONOS_BUILD
#                                                in os-release), in the file
#                                                name: `xctl update` reads it
#                                                from the signed manifest alone
#   SHA256SUMS, SHA256SUMS.gpg                   manifest + detached signature
#
# and, for delta updates (mkdelta, docs/updates.md), the same /usr
# image cut into chunks, with a signed manifest of its own (builds before
# delta updates download every file SHA256SUMS lists: they must not see
# these):
#
#   xeeonos_<v>.usr-x86-64.<uuid>.raw.chunks        the chunks, compressed
#   xeeonos_<v>.usr-x86-64.<uuid>.raw.chunks-index  their list
#   SHA256SUMS.delta, SHA256SUMS.delta.gpg
#
# Usage: tools/mkupdate.sh <mkosi output dir> <version> <update dir>
# Env:   SIGNING_KEY  GnuPG key (id or fingerprint) used to sign SHA256SUMS,
#                     from the default GnuPG home (or GNUPGHOME). Without it
#                     the update is left unsigned and xctl will refuse it.
set -euo pipefail

src=${1:?usage: mkupdate.sh <mkosi output dir> <version> <update dir>}
version=${2:?version missing}
out=${3:?update dir missing}

mkdir -p "$out"
cp "$src/xeeonos_$version.efi" "$out/"
if [[ -e $src/xeeonos_$version.manifest ]]; then
    cp "$src/xeeonos_$version.manifest" "$out/"
fi
# The build code, from the os-release inside the kernel (UKI), if it has one
# (CI builds: tools/build-code.sh).
osrel=$(mktemp)
objcopy -O binary --only-section=.osrel "$src/xeeonos_$version.efi" "$osrel"
build=$(sed -n 's/^XEEONOS_BUILD="\{0,1\}\([0-9]*[A-Z][0-9]*\)"\{0,1\}$/\1/p' "$osrel")
rm -f "$osrel" "$out/xeeonos_$version".build-*
if [[ -n $build ]]; then
    echo "$build" > "$out/xeeonos_$version.build-$build"
else
    echo "note: xeeonos_$version.efi has no build code (XEEONOS_BUILD)" >&2
fi
for part in "$src/xeeonos_$version".usr-x86-64.*.raw "$src/xeeonos_$version".usr-x86-64-verity.*.raw; do
    [[ -e $part ]] || { echo "missing partition file in $src: $part" >&2; exit 1; }
    zstd --quiet --force -T0 -19 --long=27 "$part" -o "$out/$(basename "$part").zst"
done

# The chunks of /usr (not of its verity partition: it is small and changes
# whole).
# (mkdelta: a crate of the xctl workspace, xctl/crates/mkdelta.)
xctl=$(dirname "$0")/../xctl
cargo build --quiet --release --locked -p mkdelta --manifest-path "$xctl/Cargo.toml"
"$xctl/target/release/mkdelta" "$(echo "$src/xeeonos_$version".usr-x86-64.*.raw)" "$out"
(cd "$out" && sha256sum -- xeeonos_*.chunks xeeonos_*.chunks-index > SHA256SUMS.delta)

# (With the optional extensions built for the CI, and their manifests.)
(
    cd "$out"
    shopt -s nullglob
    files=()
    for f in xeeonos_* ./*.conf; do
        [[ $f == *.chunks || $f == *.chunks-index ]] || files+=("$f")
    done
    sha256sum -- "${files[@]}" | sed 's, \./, ,' > SHA256SUMS
)
if [[ -n ${SIGNING_KEY:-} ]]; then
    for manifest in SHA256SUMS SHA256SUMS.delta; do
        gpg --batch --yes --local-user "$SIGNING_KEY" --detach-sign \
            --output "$out/$manifest.gpg" "$out/$manifest"
    done
else
    echo "warning: SIGNING_KEY not set, update left unsigned" >&2
fi
ls -lh "$out"
