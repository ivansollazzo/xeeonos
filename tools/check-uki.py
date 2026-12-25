#!/usr/bin/env python3
"""Check what the initrd of a UKI carries for the screen and the keyboard,
and its size.

    tools/check-uki.py <xeeonos_<v>.efi>

The graphics drivers of AMD, Intel and virtual machines must be in the
initrd with their firmware, nouveau must not (docs/drivers.md), and the UKI
must stay small enough for two of them (the running version and the next
one) to fit in the free space the installer asks of an existing EFI System
Partition (ESP_NEEDS_BYTES in xctl/crates/xctl-system/src/install/plan.rs).
The disk password is typed in the initrd, so the drivers of USB keyboards
(and of the USB controllers they hang from) must be there too, built into
the kernel or as modules; and the keyboard layout of the system needs the
console keymaps and the XKB data (docs/encryption.md).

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
import subprocess
import sys

MIB = 1024 * 1024
# ESP_NEEDS_BYTES (500 MiB) holds two UKIs and systemd-boot.
MAX_UKI = 240 * MIB

DRIVERS = ["amdgpu", "radeon", "i915", "xe", "bochs", "virtio-gpu", "qxl", "vmwgfx"]
FIRMWARE = ["amdgpu", "radeon", "i915"]
ABSENT = ["nouveau"]
# Modules (or built into the kernel: modules.builtin) for keyboards.
KEYBOARD = ["xhci_pci", "xhci_hcd", "ehci_pci", "ehci_hcd", "ohci_pci", "uhci_hcd",
            "usbhid", "hid_generic", "hid_logitech_dj", "hid_apple", "i2c_hid_acpi", "atkbd"]
# Files for the keyboard layout: the console keymaps and the XKB layouts
# (xkeyboard-config keeps them in xkeyboard-config-2/ since 2.45, with
# X11/xkb only a link to it). Any of each line's paths.
LAYOUT_FILES = [
    ["usr/share/kbd/keymaps/"],
    ["usr/share/xkeyboard-config-2/symbols/it", "usr/share/X11/xkb/symbols/it"],
]
# To lay the system extensions over /usr before the switch to the system
# (xeeonos-extensions-early.service): the modules an extension image needs
# (loop device, erofs, overlay over /usr) and the programs of the script.
EARLY_MODULES = ["loop", "dm_mod", "overlay", "erofs"]
EARLY_FILES = [
    ["usr/bin/systemd-sysext"],
    ["usr/bin/chroot"],
    ["usr/bin/timeout"],
    ["usr/bin/mountpoint"],
    ["usr/lib/xeeonos/extensions-early"],
    ["usr/lib/systemd/system/xeeonos-extensions-early.service"],
]
# The boot screen's fonts (Plymouth without fontconfig opens these names):
# Adwaita Sans for its words, Adwaita Mono for the log shown with Esc (bold
# for the names of the services, which systemd writes in bold).
FONT_FILES = [
    ["usr/share/fonts/Plymouth.ttf"],
    ["usr/share/fonts/Plymouth-monospace.ttf"],
    ["usr/share/fonts/Plymouth-monospace-bold.ttf"],
    ["usr/share/fonts/Adwaita/AdwaitaSans-Regular.ttf"],
    ["usr/share/fonts/Adwaita/AdwaitaMono-Regular.ttf"],
    ["usr/share/fonts/Adwaita/AdwaitaMono-Bold.ttf"],
    ["usr/lib/xeeonos/plymouth-slow"],
]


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


def cpio_files(data: bytes, wanted: str) -> bytes:
    """The contents of the (uncompressed, newc) cpio entries whose path ends
    with `wanted`, one after the other."""
    found = b""
    for m in re.finditer(rb"07070[12]([0-9A-Fa-f]{104})", data):
        fields = m.group(1)
        size = int(fields[48:56], 16)
        name_size = int(fields[88:96], 16)
        start = m.end()
        name = data[start : start + name_size - 1].decode(errors="replace")
        if not name.endswith(wanted):
            continue
        offset = (start + name_size + 3) & ~3
        found += data[offset : offset + size]
    return found


def cpio_sizes(data: bytes) -> dict[str, int]:
    """Size of each entry of the newc cpio archives in `data`, by path."""
    sizes = {}
    for m in re.finditer(rb"07070[12]([0-9A-Fa-f]{104})", data):
        fields = m.group(1)
        size = int(fields[48:56], 16)
        name_size = int(fields[88:96], 16)
        name = data[m.end() : m.end() + name_size - 1].decode(errors="replace").lstrip("./")
        if name and name != "TRAILER!!!":
            sizes[name] = size
    return sizes


def group(path: str) -> str:
    """What a file of the initrd belongs to, for the size list: firmware by
    vendor, modules by kernel folder, the rest by folder."""
    parts = path.split("/")
    if path.startswith("usr/lib/firmware/"):
        return "/".join(parts[:4])
    if path.startswith("usr/lib/modules/") and "kernel" in parts:
        i = parts.index("kernel")
        return "modules: " + "/".join(parts[i + 1 : i + 3])
    return "/".join(parts[:3])


def print_sizes(sizes: dict[str, int], label: str) -> None:
    """The 12 biggest groups of files (uncompressed sizes)."""
    groups: dict[str, int] = {}
    for path, size in sizes.items():
        groups[group(path)] = groups.get(group(path), 0) + size
    for name, size in sorted(groups.items(), key=lambda g: -g[1])[:12]:
        print(f"INITRD-SIZE {label} {size / MIB:6.1f} MiB  {name}")


def initrd_archive(initrd: bytes) -> bytes:
    """The initrd's own files (not the modules), uncompressed: its zstd
    compressed cpio archive, found by the zstd magic number."""
    start = 0
    while (start := initrd.find(b"\x28\xb5\x2f\xfd", start)) >= 0:
        out = subprocess.run(["zstd", "-dcq"], input=initrd[start:], capture_output=True).stdout
        if len(re.findall(rb"07070[12]", out[:1 << 20])) > 100:
            return out
        start += 4
    return b""


def initrd_paths(initrd: bytes) -> set[str]:
    """The paths of the initrd's own files (not the modules): its zstd
    compressed cpio archive, found by the zstd magic number. zstd stops with
    an error at the uncompressed archive that follows; what it wrote before
    is the whole archive."""
    start = 0
    while (start := initrd.find(b"\x28\xb5\x2f\xfd", start)) >= 0:
        out = subprocess.run(["zstd", "-dcq"], input=initrd[start:], capture_output=True).stdout
        paths = {
            m.group(1).decode(errors="replace").lstrip("./")
            for m in re.finditer(rb"07070[12][0-9A-Fa-f]{104}([^\0]+)\0", out)
        }
        if len(paths) > 100:
            return paths
        start += 4
    return set()


def main() -> None:
    path = sys.argv[1]
    data = open(path, "rb").read()
    initrd = section(data, ".initrd")
    print(f"UKI-SIZE {len(data) / MIB:.1f} MiB (initrd {len(initrd) / MIB:.1f} MiB)")

    names = {
        m.group(1).decode()
        for m in re.finditer(rb"07070[12][0-9A-Fa-f]{104}(usr/lib/(?:modules|firmware)/[^\0]+)\0", initrd)
    }
    modules = {re.sub(r"\.ko(\.(zst|xz|gz))?$", "", n.rsplit("/", 1)[-1]).replace("-", "_") for n in names if "/kernel/" in n and ".ko" in n}
    builtin = {
        re.sub(r"\.ko$", "", line.rsplit("/", 1)[-1]).replace("-", "_")
        for line in cpio_files(initrd, "/modules.builtin").decode(errors="replace").split()
    }
    print(f"INITRD-ENTRIES {len(names)} (modules {len(modules)})")

    failed = False
    for name in DRIVERS:
        found = name.replace("-", "_") in modules
        print(f"INITRD-DRIVER-{name} {'yes' if found else 'MISSING'}")
        failed |= not found
    for name in FIRMWARE:
        count = sum(1 for n in names if n.startswith(f"usr/lib/firmware/{name}/"))
        print(f"INITRD-FIRMWARE-{name} {count} files")
        failed |= count == 0
    for name in KEYBOARD:
        where = "module" if name in modules else "built-in" if name in builtin else "MISSING"
        print(f"INITRD-KEYBOARD-{name} {where}")
        failed |= where == "MISSING"
    # The rest of the initrd (its files, not the modules) is compressed:
    # mkosi writes it as zstd, which Python reads only from 3.14 on, so the
    # zstd command decompresses it.
    files = initrd_paths(initrd)
    # Where the size goes (uncompressed): the modules and firmware archive
    # as it is in the UKI, and the initrd's own files.
    print_sizes({n: s for n, s in cpio_sizes(initrd).items()
                 if n.startswith(("usr/lib/modules/", "usr/lib/firmware/"))}, "modules")
    print_sizes(cpio_sizes(initrd_archive(initrd)), "files")
    for prefixes in LAYOUT_FILES:
        count = sum(1 for n in files if n.startswith(tuple(prefixes)))
        print(f"INITRD-LAYOUT-{prefixes[0]} {count if count else 'MISSING'}")
        if not count:
            print("  xkb files:", sorted(n for n in files if "xkb" in n)[:10])
        failed |= count == 0
    for name in EARLY_MODULES:
        where = "module" if name in modules else "built-in" if name in builtin else "MISSING"
        print(f"INITRD-EXTENSIONS-{name} {where}")
        failed |= where == "MISSING"
    for paths in EARLY_FILES:
        found = any(n in files for n in paths)
        print(f"INITRD-EXTENSIONS-{paths[0]} {'yes' if found else 'MISSING'}")
        failed |= not found
    for paths in FONT_FILES:
        found = any(n in files for n in paths)
        print(f"INITRD-SCREEN-{paths[0]} {'yes' if found else 'MISSING'}")
        failed |= not found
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
