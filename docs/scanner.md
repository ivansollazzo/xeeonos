# Scanners

Extension `scanner` (`extensions/scanner`, see [extensions.md](extensions.md)):
included in the system image, on from the start, special (turning it off
asks first).

- **SANE** does the scanning, with **sane-airscan**: driverless scanning
  (eSCL, WSD), the way most scanners and all-in-one printers of the last ten
  years work, over the network or USB.
- **ipp-usb** lets USB devices speak eSCL over USB. It starts by itself when
  one is plugged in.
- **Document Scanner** (simple-scan) is in the menu. It is part of the
  extension, not from Flathub, because it needs the system's SANE.
- From a terminal: `scanimage -L` (scanners found), `scanimage > page.pnm`.

Settings are in `/etc/sane.d`, a link to the defaults in
`/usr/share/factory/etc/sane.d`. To change them (for example to add a
network scanner by its address in `airscan.conf`), replace the link with a
copy.

## Scanners of the local network

Network scanners announce themselves with mDNS (Avahi) or WS-Discovery
(WSD). While the extension is on, it opens what both need in the firewall,
from the local network only: 5353/udp, 3702/udp and the answers coming from
3702/udp ([firewall.md](firewall.md)). A network scanner can also be added
by its address in `/etc/sane.d/airscan.conf`.

## Tests

`tools/ci/included-extensions.sh`: SANE with the airscan backend on, ipp-usb ready,
Avahi running, Document Scanner there, the extension included and on. The
virtual machine has no scanner: SANE starts, looks and finds none.
