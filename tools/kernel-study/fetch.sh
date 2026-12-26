#!/bin/bash
# fetch.sh <dir> name=version ...  (Arch Linux Archive)
set -euo pipefail
dir=$1; shift; mkdir -p "$dir"
for nv in "$@"; do
  n=${nv%%=*}; v=${nv#*=}
  for a in x86_64 any; do
    u="https://archive.archlinux.org/packages/${n:0:1}/$n/$n-$v-$a.pkg.tar.zst"
    if curl -fsSL --retry 3 -o "$dir/$n.pkg.tar.zst" "$u"; then echo "got $n $v ($a)"; break; fi
  done
  [ -s "$dir/$n.pkg.tar.zst" ] || { echo "missing $n $v"; exit 1; }
done
