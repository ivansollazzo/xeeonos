#!/usr/bin/env python3
"""What a UKI is made of: PE sections, and inside the initrd each archive
(compressed or not) with its biggest directories and files."""
import struct, sys, collections, zstandard

MIB = 1024 * 1024
data = open(sys.argv[1], "rb").read()
pe = struct.unpack_from("<I", data, 0x3C)[0]
count = struct.unpack_from("<H", data, pe + 6)[0]
opt = struct.unpack_from("<H", data, pe + 20)[0]
secs = {}
print(f"# UKI {len(data)/MIB:.1f} MiB")
for i in range(count):
    e = pe + 24 + opt + 40 * i
    name = data[e:e+8].rstrip(b"\0").decode()
    vsize, _, rsize, roff = struct.unpack_from("<IIII", data, e + 8)
    print(f"section {name:10s} {rsize/MIB:9.2f} MiB")
    secs.setdefault(name, data[roff:roff+min(vsize, rsize)])
open("linux.bin", "wb").write(secs[".linux"])
open("initrd.bin", "wb").write(secs[".initrd"])
if ".ucode" in secs: open("ucode.bin", "wb").write(secs[".ucode"])

def cpio(buf, pos):
    entries = []
    while True:
        if buf[pos:pos+5] != b"07070":
            raise ValueError(f"bad cpio at {pos}")
        f = buf[pos+6:pos+110]
        size = int(f[48:56], 16); nsize = int(f[88:96], 16); mode = int(f[8:16], 16)
        name = buf[pos+110:pos+110+nsize-1].decode(errors="replace")
        pos = (pos + 110 + nsize + 3) & ~3
        if name == "TRAILER!!!":
            return entries, pos
        if mode & 0o170000 == 0o100000:
            entries.append((name, size))
        pos = (pos + size + 3) & ~3

def report(title, entries, depth=3, n=25):
    tot = sum(s for _, s in entries)
    print(f"\n## {title}: {len(entries)} files, {tot/MIB:.1f} MiB unpacked")
    c = collections.Counter()
    for name, s in entries:
        c["/".join(name.strip("./").split("/")[:depth])] += s
    for k, v in c.most_common(n):
        print(f"{v/MIB:9.2f} MiB  {k}")
    print("biggest files:")
    for name, s in sorted(entries, key=lambda x: -x[1])[:15]:
        print(f"{s/MIB:9.2f} MiB  {name}")

buf = secs[".initrd"]; pos = 0; k = 0
while pos < len(buf):
    if buf[pos:pos+4] == b"\x28\xb5\x2f\xfd":
        d = zstandard.ZstdDecompressor().decompressobj()
        out = d.decompress(buf[pos:])
        used = len(buf) - pos - len(d.unused_data)
        print(f"\npart {k}: zstd {used/MIB:.1f} MiB -> {len(out)/MIB:.1f} MiB")
        p = 0; allent = []
        while p < len(out) and out[p:p+5] == b"07070":
            ent, p = cpio(out, p); allent += ent
            while p < len(out) and out[p] == 0: p += 1
        report(f"part {k} (compressed)", allent, 3, 30)
        pos += used
    elif buf[pos:pos+5] == b"07070":
        ent, end = cpio(buf, pos)
        print(f"\npart {k}: cpio {(end-pos)/MIB:.1f} MiB (not compressed)")
        report(f"part {k} (plain)", ent, 5, 40)
        pos = end
    elif buf[pos] == 0:
        pos += 1; continue
    else:
        print(f"unknown data at {pos}"); break
    k += 1
