#!/bin/bash
# Measurement only (not a test): how much of a new /usr image a system that
# has the previous one already holds, cut in content-defined chunks
# (tools/ci/delta-measure.rs), for chunk sizes of 64 KiB, 256 KiB and 1 MiB;
# and the size of a zstd --patch-from patch, for comparison.
#
# Usage: tools/ci/delta-measure.sh <old version> <new version>
set -euo pipefail
old=$1 new=$2
repo=ivansollazzo/xeeonos
token=$(curl -fsS "https://ghcr.io/token?scope=repository:$repo:pull" | jq -r .token)

usr_image() {
    local manifest digest
    manifest=$(curl -fsS -H "Authorization: Bearer $token" \
        -H 'Accept: application/vnd.oci.image.manifest.v1+json' \
        "https://ghcr.io/v2/$repo/manifests/$1")
    digest=$(jq -r '.layers[] | select(.annotations["org.opencontainers.image.title"] | test("usr-x86-64\\.[0-9a-f]+\\.raw\\.zst$")) | .digest' <<< "$manifest")
    curl -fsSL --retry 5 -H "Authorization: Bearer $token" "https://ghcr.io/v2/$repo/blobs/$digest" |
        zstd -d -q -o "$2"
}

usr_image "$old" old.raw &
usr_image "$new" new.raw &
wait
ls -l old.raw new.raw
zstd -q -T0 -19 new.raw -o full.zst 2>/dev/null || zstd -q -T0 new.raw -o full.zst
echo "MEASURE| $old -> $new"
echo "MEASURE| full image: $(( $(stat -c %s new.raw) >> 20 )) MiB raw, $(( $(stat -c %s full.zst) >> 20 )) MiB zstd"
rustc -O -o delta-measure tools/ci/delta-measure.rs
for kib in 64 256 1024; do
    line=$(./delta-measure "$kib" old.raw new.raw)
    zstd -q -T0 -19 -f missing.bin -o missing.zst
    echo "MEASURE| $line, to download (zstd): $(( $(stat -c %s missing.zst) >> 20 )) MiB"
done
if zstd -q -T0 -19 --long=31 --patch-from=old.raw new.raw -o patch.zst; then
    echo "MEASURE| zstd --patch-from: $(( $(stat -c %s patch.zst) >> 20 )) MiB"
else
    echo "MEASURE| zstd --patch-from: failed"
fi
