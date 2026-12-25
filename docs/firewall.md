# Firewall

XeeonOS is closed to incoming connections from the first boot. Only these
come in:

- answers to connections this computer opened (web pages, updates, ...);
- the computer talking to itself (loopback);
- ping (ICMP), which networks need to work well;
- the network's automatic configuration (DHCP and DHCPv6).

Going out is free.

## Commands

    xctl firewall                  # on or off, and the open ports
    sudo xctl firewall allow 22/tcp
    sudo xctl firewall deny 22/tcp

A port is written `<number>/tcp` or `<number>/udp`. The list of open ports is
`/etc/xeeonos/firewall-allow`, one per line; it is kept across updates and
brought back by a snapshot restore ([snapshots.md](snapshots.md)).

## What the extensions open

An extension can open what it needs with a file
`/usr/lib/xeeonos/firewall.d/<name>.conf`. The file is part of the
extension, so it is in `/usr` only while the extension is on: its ports open
when it is turned on and close when it is turned off (`xctl extensions`
reloads the firewall; at boot the extensions are already there).

    Ports="5353/udp 3702/udp"   # connections coming in to these ports
    FromPorts="3702/udp"        # packets coming in from these ports
    Local=yes                   # only from the local network

`FromPorts` is for the answers to a question sent to a multicast address
(WS-Discovery): connection tracking does not pair them with the question.
The local network is the private and link-local addresses (10.0.0.0/8,
172.16.0.0/12, 192.168.0.0/16, 169.254.0.0/16, fc00::/7, fe80::/10).

The included ones:

| Extension | Opens (local network only) | For |
|---|---|---|
| printing | 5353/udp | mDNS: finding network printers |
| scanner | 5353/udp, 3702/udp, from 3702/udp | mDNS and WS-Discovery: finding network scanners |

Not opened: 631/tcp (IPP). This computer prints by connecting out to the
printer; opening it would only let others reach this computer's CUPS.

`xctl firewall` lists them after the open ports.

## How it works

`xeeonos-firewall.service` runs `xctl firewall load` early at boot, before
the network starts. It loads one nftables table, `inet xeeonos`, with an
input chain whose policy is drop. `allow` and `deny` rewrite the list and
reload the table at once. Stopping the service removes the table (everything
open).

## Tests

`tools/ci/base.sh` checks that the service is active, that the input policy
is drop, and that `allow`/`deny` open and close a port.
`tools/ci/included-extensions.sh` checks that printing and scanner open their
ports from the local network only, and that turning scanner off closes its
ports and turning it on opens them again.
