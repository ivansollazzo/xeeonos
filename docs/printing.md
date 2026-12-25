# Printing

Extension `printing` (`extensions/printing`, see [extensions.md](extensions.md)):
included in the system image, on from the start, special (turning it off
asks first).

- **CUPS** does the printing. It starts by itself at the first use of a
  printer. Modern printers (USB and network) work without drivers
  (IPP Everywhere, AirPrint).
- Printers are added and managed in **Settings, Printers** (through
  cups-pk-helper), with each printer's queue there too. Adding a printer asks
  for the password of an administrator.
- From a terminal: `lpstat -p` (printers), `lp <file>` (print),
  and the CUPS page at <http://localhost:631>.

Printers and settings are in `/etc/cups` (kept across updates).

## Printers of the local network

Network printers announce themselves on the local network (mDNS). While the
extension is on, it opens the port for those announcements (5353/udp) in the
firewall, from the local network only ([firewall.md](firewall.md)), so they
are found by themselves. A network printer can also be added by its address
(for example `ipp://192.168.1.50/ipp/print`).

## Tests

`tools/ci/included-extensions.sh`: CUPS starts on demand and a printer can be added,
Avahi runs and `.local` names are resolved through it, and the Printers page
of Settings can manage printers (cups-pk-helper).
