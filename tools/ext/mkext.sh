#!/usr/bin/env bash
# Build system extensions (docs/extensions.md) for one XeeonOS version: the
# files their packages add to that system, made with pacman against the
# system's own package database (so only what the system does not already
# have comes in), from the same Arch snapshot. pacman runs in an Arch Linux
# container (tools/ext/mkext-install.sh); each result is packed as a
# read-only erofs image for systemd-sysext, a .xext file.
#
# The one tool for every extension: those of this repository (included:
# flatpak, printing, scanner; and the CI's test extensions) and the optional
# ones of xeeonos-extensions, whose CI runs it from here.
#
#   Default=no    optional: <out dir>/xeeonos_<version>.<name>.xext and its
#                 manifest <out dir>/<name>.conf. It fits only <version>
#                 (SYSEXT_LEVEL=<version>).
#   Default=yes   included (only with --included <dir>): <dir>/<name>.xext and
#                 <dir>/<name>.conf, which the system build copies into the
#                 image (/usr/lib/xeeonos/extensions). It fits whatever version
#                 it is inside of; not compressed (the image around it is).
#
# Usage: tools/ext/mkext.sh [--included <dir>] <repository> <pkgdb.tar> <version> <Arch snapshot> <out dir> [name...]
#   <repository>  the directory holding extensions/<name>/ (default: all of them)
# Env: MKEXT_WORK (work directory), MKEXT_CACHE (downloaded packages),
#      MKEXT_IMAGE (container image, default archlinux:base).
# Needs: docker, mkfs.erofs (erofs-utils), sudo.
set -euo pipefail
tools=$(realpath "$(dirname "$0")")
included=""
if [[ ${1:-} == --included ]]; then
    included=${2:?--included needs a directory}
    shift 2
    mkdir -p "$included"
    included=$(realpath "$included")
fi
usage="usage: mkext.sh [--included <dir>] <repository> <pkgdb.tar> <version> <snapshot> <out dir> [name...]"
repo=$(realpath "${1:?$usage}")
pkgdb=$(realpath "${2:?$usage}")
version=${3:?version missing}
snapshot=${4:?snapshot missing}
out=${5:?out dir missing}
shift 5
mkdir -p "$out"
out=$(realpath "$out")
names=("$@")
if (( ${#names[@]} == 0 )); then
    for conf in "$repo"/extensions/*/extension.conf; do
        names+=("$(basename "$(dirname "$conf")")")
    done
fi

work=${MKEXT_WORK:-$PWD/mkext.work}
mkdir -p "$work"
work=$(realpath "$work")
cache=${MKEXT_CACHE:-$work/cache}
mkdir -p "$cache"
cp "$pkgdb" "$work/pkgdb.tar"

# One extension at a time (some are several GB): install, pack, clean up.
for name in "${names[@]}"; do
    conf=$repo/extensions/$name/extension.conf
    tree=$work/tree/$name
    Default=no
    # shellcheck disable=SC1090
    source "$conf"
    if [[ $Default == yes && -z $included ]]; then
        echo "extension $name is included (Default=yes): give --included <dir>" >&2
        exit 1
    fi
    # (apparmor=unconfined: the runner may lack the AppArmor tools docker
    # needs for its default profile.)
    docker run --rm --security-opt apparmor=unconfined \
        --volume "$repo:/src:ro" --volume "$tools:/tools:ro" \
        --volume "$work:/work" --volume "$(realpath "$cache"):/cache" \
        "${MKEXT_IMAGE:-archlinux:base}" \
        /bin/bash /tools/mkext-install.sh "$snapshot" "$name"
    release=$tree/usr/lib/extension-release.d/extension-release.$name
    sudo mkdir -p "$(dirname "$release")"
    if [[ $Default == yes ]]; then
        printf 'ID=_any\n' | sudo tee "$release" >/dev/null
        xext=$included/$name.xext
        sudo mkfs.erofs --quiet "$xext" "$tree"
        cp "$conf" "$included/$name.conf"
    else
        printf 'ID=xeeonos\nSYSEXT_LEVEL=%s\n' "$version" | sudo tee "$release" >/dev/null
        xext=$out/xeeonos_$version.$name.xext
        sudo mkfs.erofs --quiet -zlz4hc "$xext" "$tree"
        cp "$conf" "$out/$name.conf"
    fi
    sudo chown "$(id -u):$(id -g)" "$xext"
    ls -lh "$xext"
    sudo rm -rf "$work/tree"
done
