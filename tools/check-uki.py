#!/usr/bin/env python3
"""Check what the initrd of a UKI carries for the screen, and its size.

    tools/check-uki.py <xeeonos_<v>.efi>

The graphics drivers of AMD, Intel and virtual machines must be in the
initrd with their firmware, nouveau must not (docs/drivers.md), and the UKI
must stay small enough for two of them (the running version and the next
one) to fit in the free space the installer asks of an existing EFI System
Partition (ESP_NEEDS_BYTES in xctl/crates/xctl-system/src/install/plan.rs).

The modules and their firmware are in an uncompressed cpio archive that
mkosi appends to the initrd, so their entries (newc headers, then the path)
can be read as they are. Only those entry names count: the text of
modules.order and other lists names every module of the kernel.
Only for the installed system's UKI: the live ISO's UKI carries the whole
live system as its initrd (compressed), every driver and firmware included,
with no switch to a /usr later.
"""

import re
import struct
import sys

MIB = 1024 * 1024
# ESP_NEEDS_BYTES (500 MiB) holds two UKIs and systemd-boot.
MAX_UKI = 240 * MIB

DRIVERS = ["amdgpu", "radeon", "i915", "xe", "bochs", "virtio-gpu", "qxl", "vmwgfx"]
FIRMWARE = ["amdgpu", "radeon", "i915"]
ABSENT = ["nouveau"]


def section(data: bytes, wanted: str) -> bytes:
    """One section of a PE file (the UKI), by name."""
    pe = struct.unpack_from("<I", data, 0x3C)[0]
    if data[pe : pe + 4] != b"PE\0\0":
        sys.exit("not a PE file")
    count = struct.unpack_from("<H", data, pe + 6)[0]
    optional = struct.unpack_from("<H", data, pe + 20)[0]
    table = pe + 24 + optional
    for i in range(count):
        entry = table + 40 * i
        name = data[entry : entry + 8].rstrip(b"\0").decode()
        virtual_size, _, raw_size, raw_offset = struct.unpack_from("<IIII", data, entry + 8)
        if name == wanted:
            return data[raw_offset : raw_offset + min(virtual_size, raw_size)]
    sys.exit(f"no {wanted} section")


def main() -> None:
    path = sys.argv[1]
    data = open(path, "rb").read()
    initrd = section(data, ".initrd")
    print(f"UKI-SIZE {len(data) / MIB:.1f} MiB (initrd {len(initrd) / MIB:.1f} MiB)")

    names = {
        m.group(1).decode()
        for m in re.finditer(rb"07070[12][0-9A-Fa-f]{104}(usr/lib/(?:modules|firmware)/[^\0]+)\0", initrd)
    }
    modules = {re.sub(r"\.ko(\.(zst|xz|gz))?$", "", n.rsplit("/", 1)[-1]) for n in names if "/kernel/" in n and ".ko" in n}
    print(f"INITRD-ENTRIES {len(names)} (modules {len(modules)})")

    failed = False
    for name in DRIVERS:
        found = name in modules
        print(f"INITRD-DRIVER-{name} {'yes' if found else 'MISSING'}")
        failed |= not found
    for name in FIRMWARE:
        count = sum(1 for n in names if n.startswith(f"usr/lib/firmware/{name}/"))
        print(f"INITRD-FIRMWARE-{name} {count} files")
        failed |= count == 0
    for name in ABSENT:
        found = name in modules
        print(f"INITRD-ABSENT-{name} {'NO, it is there' if found else 'yes'}")
        failed |= found
    if len(data) > MAX_UKI:
        print(f"UKI-TOO-BIG: over {MAX_UKI // MIB} MiB (see ESP_NEEDS_BYTES)")
        failed = True
    sys.exit(1 if failed else 0)


if __name__ == "__main__":
    main()
