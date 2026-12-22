#!/bin/bash
# GNOME Settings with the XeeonOS pages (README.md here), built by
# mkosi.profiles/gnome/mkosi.build.chroot and installed over the
# gnome-control-center package of Arch.
#
# Always the same version as Arch's package in this build's snapshot, from
# Arch's own recipe: the PKGBUILD at the tag <pkgver>-<pkgrel> of
# gitlab.archlinux.org/archlinux/packaging/packages/gnome-control-center.
# Its sources are fetched as makepkg would, its prepare() runs, then ours
# (panels/xeeonos copied in, patches/ applied in order), then its build().
# A new snapshot with a new version of gnome-control-center picks it up by
# itself; when a patch no longer applies, the build stops here (fix the
# patch in the snapshot's pull request).
#
# The result is kept in $BUILDDIR (one CI run builds several images) under
# the version and a hash of this folder.
set -euo pipefail
here=$SRCDIR/desktop/gnome-control-center
pkg=gnome-control-center

db=$(echo /var/lib/pacman/local/$pkg-[0-9]*)
test -d "$db" || { echo "build.sh: $pkg is not installed" >&2; exit 1; }
version=${db##*/$pkg-}     # e.g. 51.2.1-1
key=$version-$(cd "$here" && find . -type f ! -name '*~' -print0 | sort -z | xargs -0 sha256sum | sha256sum | cut -c1-16)
work=${BUILDDIR:-/var/tmp}/$pkg-$key

if [ ! -f "$work/done" ]; then
    rm -rf "${BUILDDIR:-/var/tmp}/$pkg-"*
    mkdir -p "$work/src"
    git -c advice.detachedHead=false clone -q --depth 1 --branch "$version" \
        "https://gitlab.archlinux.org/archlinux/packaging/packages/$pkg.git" "$work/recipe"
    # Without parental controls (malcontent): built with them, Settings >
    # Applications shows only an error page unless the malcontent package
    # is installed, and that package needs flatpak, an extension here.
    sed -i 's/-D malcontent=true/-D malcontent=false/' "$work/recipe/PKGBUILD"
    (
        set +u
        srcdir=$work/src
        # shellcheck disable=SC1091
        source "$work/recipe/PKGBUILD"
        set -u
        # The sources, as makepkg fetches them: "git+<url>[?signed][#tag=|#commit=<ref>]".
        for entry in "${source[@]}"; do
            url=${entry#*::}
            url=${url#git+}
            ref=${url#*#}
            [ "$ref" = "$url" ] && ref=
            url=${url%%#*}
            url=${url%%\?*}
            name=${url##*/}
            name=${name%.git}
            case $ref in
                tag=*) git -c advice.detachedHead=false clone -q --depth 1 --branch "${ref#tag=}" "$url" "$srcdir/$name" ;;
                commit=*)
                    git clone -q "$url" "$srcdir/$name"
                    git -C "$srcdir/$name" -c advice.detachedHead=false checkout -q "${ref#commit=}" ;;
                *) git clone -q "$url" "$srcdir/$name" ;;
            esac
        done
        cd "$srcdir"
        if declare -F prepare >/dev/null; then
            prepare
        fi
        cd "$srcdir/$pkgbase"
        cp -r "$here/panels/xeeonos" panels/xeeonos
        for patch in "$here"/patches/*.patch; do
            echo "build.sh: applying ${patch##*/}"
            patch -p1 --no-backup-if-mismatch --forward < "$patch"
        done
        cd "$srcdir"
        build
    )
    touch "$work/done"
fi

meson install -C "$work/src/build" --no-rebuild --destdir "${DESTDIR:?}" --quiet

# Our texts: po/<language>.po -> xeeonos-settings.mo.
for po in "$here"/po/*.po; do
    lang=$(basename "$po" .po)
    mkdir -p "$DESTDIR/usr/share/locale/$lang/LC_MESSAGES"
    msgfmt --check -o "$DESTDIR/usr/share/locale/$lang/LC_MESSAGES/xeeonos-settings.mo" "$po"
done
# Our symbolic icons, outside hicolor (the pages add the folder).
install -Dm0644 -t "$DESTDIR/usr/share/xeeonos-settings/icons" "$here"/panels/xeeonos/icons/*.svg
