#!/usr/bin/env python3
"""Sizes of the kernel and firmware packages: modules grouped by directory,
firmware by package and by top directory, firmware named by the modules."""
import os, subprocess, sys, tarfile, collections, io

pkgdir = sys.argv[1]
MIB = 1024 * 1024

def members(path):
    raw = subprocess.run(["zstd", "-dc", path], capture_output=True, check=True).stdout
    with tarfile.open(fileobj=io.BytesIO(raw)) as t:
        for m in t.getmembers():
            if m.isfile():
                yield m.name, m.size

def show(title, counter, total, n=40):
    print(f"\n## {title} (total {total/MIB:.1f} MiB)")
    for k, v in counter.most_common(n):
        print(f"{v/MIB:9.2f} MiB  {k}")

# Kernel
mods = collections.Counter(); mods2 = collections.Counter()
count = 0; total = 0; other = {}
for name, size in members(f"{pkgdir}/linux.pkg.tar.zst"):
    if "/kernel/" in name and name.endswith(".ko.zst"):
        rel = name.split("/kernel/", 1)[1].split("/")
        mods["/".join(rel[:2])] += size
        mods2["/".join(rel[:3])] += size
        count += 1; total += size
    else:
        other[name] = size
print(f"# linux package\nmodules: {count} files, {total/MIB:.1f} MiB")
for k, v in sorted(other.items(), key=lambda x: -x[1])[:8]:
    print(f"other: {v/MIB:8.2f} MiB {k}")
show("modules by directory (2 levels)", mods, total, 30)
show("modules by directory (3 levels)", mods2, total, 50)

# Firmware
fw_top = collections.Counter(); fw_total = 0
print("\n# firmware and microcode packages")
for f in sorted(os.listdir(pkgdir)):
    if f.startswith("linux.pkg"): continue
    s = 0
    for name, size in members(f"{pkgdir}/{f}"):
        if name.startswith("."): continue
        s += size
        if "/firmware/" in name:
            parts = name.split("/firmware/", 1)[1].split("/")
            key = "/".join(parts[:2]) if parts[0] in ("nvidia", "mediatek", "intel", "amd", "qcom") and len(parts) > 2 else parts[0]
            fw_top[key] += size
    fw_total += s
    print(f"{s/MIB:9.2f} MiB  {f.replace('.pkg.tar.zst','')}")
print(f"firmware+microcode total: {fw_total/MIB:.1f} MiB")
show("firmware by directory", fw_top, sum(fw_top.values()), 45)
