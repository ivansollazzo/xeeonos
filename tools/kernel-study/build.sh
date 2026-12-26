#!/bin/bash
# build.sh <arch|trim>: build Arch's linux 7.3.9.arch1 with its config, or
# with trim.config on top, in an Arch container pinned to the snapshot.
set -euo pipefail
mode=$1; here=$(cd "$(dirname "$0")" && pwd)
echo 'Server = https://archive.archlinux.org/repos/2026/12/15/$repo/os/$arch' > /etc/pacman.d/mirrorlist
pacman -Syyuu --noconfirm --needed bc cpio gettext libelf openssl pahole perl python rust rust-bindgen rust-src tar xxhash xz zstd >/dev/null
cd /tmp
curl -fsSL https://cdn.kernel.org/pub/linux/kernel/v7.x/linux-7.3.9.tar.xz | tar xJ
curl -fsSL https://github.com/archlinux/linux/releases/download/v7.3.9-arch1/linux-v7.3.9-arch1.patch.zst | zstd -dc > arch.patch
cd linux-7.3.9; patch -Np1 -s < ../arch.patch
echo "-1" > localversion.10-pkgrel
cp "$here/config.x86_64" .config
if [ "$mode" = trim ]; then
  while IFS= read -r l; do
    case "$l" in \#*|"") continue;; esac
    s=${l%%=*}; v=${l#*=}; s=${s#CONFIG_}
    if [ "$v" = n ]; then scripts/config --disable "$s"; else scripts/config --set-val "$s" "$v"; fi
  done < "$here/trim.config"
fi
make olddefconfig >/dev/null
echo "config: $(grep -c '=y$' .config) built in (=y), $(grep -c '=m$' .config) modules (=m)"
cp .config "/out/config-$mode"
start=$(date +%s)
make -j"$(nproc)" all >/out/make-$mode.log 2>&1 || { tail -50 /out/make-$mode.log; exit 1; }
end=$(date +%s)
echo "BUILD-TIME $mode $(( (end-start)/60 )) min on $(nproc) CPUs"
ZSTD_CLEVEL=19 make INSTALL_MOD_PATH=/tmp/inst INSTALL_MOD_STRIP=1 DEPMOD=/doesnt/exist modules_install >/dev/null
echo "INSTALL-TIME $mode $(( ($(date +%s)-end)/60 )) min"
cp "$(make -s image_name)" "/out/vmlinuz-$mode"
echo "vmlinuz: $(stat -c %s /out/vmlinuz-$mode) bytes"
echo "modules: $(find /tmp/inst -name '*.ko.zst' | wc -l) files, $(du -sm --apparent-size /tmp/inst/lib/modules 2>/dev/null || du -sm --apparent-size /tmp/inst/usr/lib/modules)"
size vmlinux
