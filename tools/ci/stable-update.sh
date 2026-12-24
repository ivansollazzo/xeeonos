#!/usr/bin/env bash
# From the stable version people have today to this build (pull requests to
# stable, and the publishing of every stable version: docs/updates.md). One
# story on one disk, made from the files published as
# ghcr.io/xeeonos/core:stable, as the installer writes them:
#   1. the old version starts; some settings and data are written, and the
#      CI's optional test extension (ci-hello, published with it and signed
#      with the XeeonOS key) is downloaded and turned on
#   2. still on the old version, its own xctl updates to this build over HTTP
#      (a throwaway key): the extension turned on comes along, for the new
#      version, from the same source
#   3. this build starts from the other slot, the data are there, the
#      extension works, the seal is intact
# The disk is made by tools/ext/mkdisk.sh.
source "$(dirname "$0")/common.sh"
new=$(dirname "$(find build -name SHA256SUMS -path '*update-system*' -print -quit)")
[[ -e $new/xeeonos_$VERSION.efi ]] || { echo "no update files of $VERSION in build/" >&2; exit 1; }

echo "::group::0. The stable version published today"
old_dir=out/old-stable
mkdir -p "$old_dir"
repo=${XEEONOS_REPOSITORY:-xeeonos/core}
token=$(curl -sS "https://ghcr.io/token?scope=repository:$repo:pull" | jq -r '.token // empty')
if [[ -z $token ]]; then
    # ghcr.io refuses a token for a package that does not exist (or is not
    # public): a new package has no stable version until the first one is
    # published, and then there is nothing to update from.
    echo "::warning::No stable version published at ghcr.io/$repo yet: nothing to update from, test skipped"
    echo "::endgroup::"
    exit 0
fi
auth=(-H "Authorization: Bearer $token")
manifest=$(curl -sSL "${auth[@]}" -H "Accept: application/vnd.oci.image.manifest.v1+json" \
    -w '\n%{http_code}' "https://ghcr.io/v2/$repo/manifests/stable")
code=${manifest##*$'\n'}
manifest=${manifest%$'\n'*}
if [[ $code == 404 ]]; then
    # The package exists (testing builds), but no stable version was
    # published at this address yet: the first stable has nothing to update from.
    echo "::warning::No stable version published at ghcr.io/$repo yet: nothing to update from, test skipped"
    echo "::endgroup::"
    exit 0
fi
[[ $code == 200 ]] || { echo "ghcr.io answered $code for $repo:stable" >&2; exit 1; }
jq -r '.layers[] | "\(.digest) \(.annotations["org.opencontainers.image.title"])"' <<< "$manifest" |
    while read -r digest file; do
        [[ $file =~ ^[A-Za-z0-9._-]+$ ]] || { echo "odd file name: $file" >&2; exit 1; }
        curl -sSfL "${auth[@]}" "https://ghcr.io/v2/$repo/blobs/$digest" -o "$old_dir/$file"
        [[ $(sha256sum "$old_dir/$file" | cut -d' ' -f1) == "${digest#sha256:}" ]] ||
            { echo "$file: wrong checksum" >&2; exit 1; }
    done
old=$(find "$old_dir" -name 'xeeonos_*.efi' -printf '%f\n' | sed 's/^xeeonos_//; s/\.efi$//')
echo "Stable today: XeeonOS $old; this build: XeeonOS $VERSION"
[[ -e $old_dir/xeeonos_$old.ci-hello.xext ]] || { echo "no ci-hello in $old" >&2; exit 1; }
WORK=$RUNNER_TEMP tools/ext/mkdisk.sh "$old_dir" "$old" out/disk.raw
echo "::endgroup::"

# The new version's files, signed with a throwaway key for step 2.
export GNUPGHOME=$RUNNER_TEMP/test-gnupg
mkdir -m 700 "$GNUPGHOME"
gpg --batch --passphrase '' --quick-gen-key "XeeonOS CI test key" ed25519 sign 1d
gpg --export > "$RUNNER_TEMP/test-keyring.gpg"
gpg --batch --yes --local-user "XeeonOS CI test key" --detach-sign \
    --output "$new/SHA256SUMS.gpg" "$new/SHA256SUMS"

step() { # <number> <title> <script> <boot-test options...>
    local n=$1 title=$2 script=$3
    shift 3
    echo "::group::$n. $title"
    printf '%s\n' "$script" > "out/stable-update-$n.sh"
    tools/boot-test.sh --credential "step=out/stable-update-$n.sh" \
        --run "/bin/sh /run/credentials/@system/step" "$@" \
        out/disk.raw "out/serial-stable-update-$n.log"
    echo "::endgroup::"
}

step 1 "XeeonOS $old: data and an extension" "
xctl status
mkdir -p /var/lib/xeeonos-ci && echo kept > /var/lib/xeeonos-ci/mark
echo kept > /etc/xeeonos-ci.conf
systemctl start network-online.target
xctl extensions enable ci-hello --from http://10.0.2.2:8080
xeeonos-hello | sed s,^,HELLO-,
" --http "$old_dir" \
    --expect "XeeonOS $old \(build" \
    --expect "Signature: valid" \
    --expect "Extension ci-hello: on" \
    --expect "HELLO-Hello from the ci-hello extension"

step 2 "XeeonOS $old updates to $VERSION" "
systemctl start network-online.target
xctl update --from http://10.0.2.2:8080 --keyring /run/credentials/@system/xctl.keyring
" --http "$new" --credential "xctl.keyring=$RUNNER_TEMP/test-keyring.gpg" \
    --expect "XeeonOS $VERSION(, build number [0-9A-Z]+)?,? is installed"

step 3 "XeeonOS $VERSION starts" "
xctl status
cat /var/lib/xeeonos-ci/mark | sed s,^,VAR-,
cat /etc/xeeonos-ci.conf | sed s,^,ETC-,
xeeonos-hello | sed s,^,HELLO-,
xctl extensions list --offline
xctl status --check
" \
    --expect "Version: +$VERSION[[:cntrl:]]*$" \
    --expect "$VERSION +good, running" \
    --expect "VAR-kept" \
    --expect "ETC-kept" \
    --expect "HELLO-Hello from the ci-hello extension" \
    --expect "ci-hello +on " \
    --expect "check: sealed system OK"
