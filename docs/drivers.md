# Drivers

Module `mkosi.conf.d/drivers`, part of every XeeonOS, the live ISO included
(so the ISO already works on the computer it installs, and reads every
disk). Limited to the supported hardware: Intel, AMD and Nouveau graphics,
no NVIDIA proprietary driver.

| Area | Packages |
| --- | --- |
| File systems | `dosfstools` (FAT), `exfatprogs` (exFAT), `ntfsprogs` (NTFS: check, repair and format Windows disks), `e2fsprogs` (ext4) |
| Processor | `intel-ucode`, `amd-ucode` (microcode, loaded early) |
| Graphics, Wi-Fi, Bluetooth | `linux-firmware-intel`, `-amdgpu`, `-radeon`, `-nvidia` (Nouveau), `-realtek`, `-atheros`, `-mediatek`, `-broadcom` |
| Laptop sound | `sof-firmware`, `alsa-ucm-conf` (recent Intel and AMD laptops), `linux-firmware-cirrus` (speaker amplifiers) |
| Wi-Fi rules | `wireless-regdb`: channels and power allowed in each country |
| USB modems | `usb_modeswitch`: 4G sticks and adapters that first show up as a CD-ROM |

The kernel reads FAT, exFAT, NTFS, ext4 and Btrfs by itself; these are the
tools to create, check and repair them (also used by Disks). Btrfs and
encryption tools are in the module `system`.

Optional, for some computers (extensions, see
[xeeonos-extensions](https://github.com/ivansollazzo/xeeonos-extensions)):
`thermald` (Intel processors), `tlp` (hand-tuned power saving), and drivers
for single models such as `thinkpad-t14-amd-touchpad`.

## Keyboards at start

The disk password is typed in the initrd, before `/usr` is open, so the
drivers of every keyboard are there: the USB controllers (xHCI, EHCI, OHCI,
UHCI), all HID drivers (USB keyboards, Logitech receivers, Apple keyboards,
laptops' I2C keyboards), PS/2 and Thunderbolt (keyboards on a dock), as
Arch's own initramfs does. mkosi's default set has only the USB keyboard
driver, without the controller it hangs from: on a real computer no USB
keyboard worked at the password (in the virtual machines of the tests the
keyboard was PS/2). `tools/check-uki.py`, in the build, checks them, and the
test `branding` types the password on a USB keyboard alone.

## Graphics at start

The drivers of AMD (amdgpu, radeon), Intel (i915, xe) and virtual machines
(bochs, virtio-gpu, qxl, vmwgfx) are in the initrd, with their firmware:
the card gets its real driver within the first seconds (amdgpu on an RX
6800: about 6, a very large module), and the boot screen waits for it
(black meanwhile) and then draws with it from the start. Before, the boot
screen started on the screen the firmware set up (simpledrm) and had to
move to the real driver while drawing: on some cards (an AMD RX 6800) that
froze the computer, with a grey screen and three small squares. This makes
the UKI larger (`tools/check-uki.py`, in the build, prints its size and
checks the drivers and their firmware are in it). The live ISO needs none of this: its whole
system is its initrd, with every driver and firmware from the start.

The other cards (NVIDIA: nouveau, or the `nvidia` extension) keep their
driver in `/usr`: nouveau's firmware is over 100 MB, and the extension
must be able to keep nouveau from loading, which it could not do inside
the signed UKI. There the boot screen waits up to 10 seconds for a driver,
then draws on simpledrm, and the driver takes the screen over a few seconds
later. Anything graphical started before that
(the login screen, the first-boot setup, Recovery, the installer of the live
ISO) would lose its screen: a frozen picture, or the text installer instead
of the graphical one. So `xeeonos-graphics.service` (`xctl graphics-wait`, in
every system and in the live ISO) runs first and ends when every graphics
card has its driver and its screen, or will get none: no driver matches it,
or the matching one is loaded and did not take it (a card too new for it).
Without a card, or with `nomodeset`, it ends at once; it never waits more
than 30 seconds (a driver that hangs). Meanwhile the boot screen stays. The
journal says what it found:
`journalctl -b -u xeeonos-graphics` ("Graphics: 0000:0c:00.0 amdgpu (card1),
ready after 9.8 s.").

## USB sticks and SD cards: ejecting at once

Linux keeps what is written in memory and writes it to the disk later, up
to a share of the memory (10-20%, several GB). On a slow USB stick a copy
seems over at once, and the real writing happens when the stick is
ejected: "Writing data, do not unplug", for minutes. For the disks that are
unplugged (USB, SD cards, removable media) at most 64 MiB wait to be
written (`/usr/lib/udev/rules.d/61-xeeonos-removable-writeback.rules`:
`bdi/max_bytes` with `bdi/strict_limit`): a copy shows how fast the stick
really is, and ejecting is immediate. Internal disks keep the usual
behaviour (fast). Not the `sync` mount option: it makes every write wait
and wears flash memory out.

## Tests

`tools/ci/tools.sh` checks that the file system tools, the firmware for
sound, Broadcom and Cirrus, and the regulatory database are there, and,
with a USB stick attached to the VM, its writing limit and that after a
copy of 200 MiB little is left to write. `tools/ci/desktop.sh` and
`tools/ci/assistant.sh` check that the login screen and the installer of
the live ISO start after `xeeonos-graphics.service`, which found the VM's
graphics card with its driver (bochs).
