# Applications from Flathub (Flatpak)

Extension `flatpak` (`extensions/flatpak`, see [extensions.md](extensions.md)):
included in the system image, on from the start, special (turning it off
asks first).

The system image cannot be changed, so applications are not installed into
it: they come from [Flathub](https://flathub.org/) as Flatpak applications.

- Flathub is already set up, **for the whole system**: an application is
  installed once, in `/var/lib/flatpak`, for every user. It is on the data
  partition, so applications stay across system updates and are updated on
  their own.
- **GNOME Software** is the app store: search, install, update and remove
  applications there. Installing asks for the password of an administrator.
  The permissions of each application are in Settings, Apps.
- From a terminal:

  ```
  flatpak search <name>
  flatpak install flathub <application>
  flatpak update
  flatpak uninstall <application>
  ```

## Default applications

The desktop brings a list of applications to install from Flathub
(`/usr/share/flatpak/preinstall.d/`, format
[flatpak-preinstall(1)](https://man.archlinux.org/man/flatpak-preinstall.1)).
With GNOME (`mkosi.profiles/gnome`):

| Application | Flathub ID |
| --- | --- |
| Firefox (web) | `org.mozilla.firefox` |
| Convey (mail) | `net.donnybeelo.Convey` |
| Text Editor | `org.gnome.TextEditor` |
| Image Viewer (Loupe) | `org.gnome.Loupe` |
| Document Viewer (Papers) | `org.gnome.Papers` |
| Calculator | `org.gnome.Calculator` |
| Video Player (Showtime) | `org.gnome.Showtime` |
| Camera (Snapshot) | `org.gnome.Snapshot` |
| Calendar | `org.gnome.Calendar` |
| Contacts | `org.gnome.Contacts` |
| Clocks | `org.gnome.clocks` |
| Weather | `org.gnome.Weather` |
| Resources (processes, system resources) | `net.nokyan.Resources` |
| Disk Usage Analyzer | `org.gnome.baobab` |
| Characters | `org.gnome.Characters` |
| Fonts | `org.gnome.font-viewer` |
| Extension Manager | `com.mattjakeman.ExtensionManager` |
| Flatseal (permissions) | `com.github.tchx84.Flatseal` |

- The first-boot setup asks whether to install them (default: yes).
- They are downloaded **in the background, as soon as there is a network**:
  `xeeonos-flatpak-preinstall.timer` tries at boot and every 15 minutes
  (`/usr/lib/xeeonos/flatpak-preinstall`, `flatpak preinstall`). Without
  a network nothing happens and it tries again later; an interrupted
  download continues.
- Once installed, it stops. An update whose list adds applications installs
  those. An application the user removes is **never installed again**
  (Flatpak remembers it).
- `xctl status` shows how far they are (`Apps:`).
- An administrator can add a list of their own in
  `/etc/flatpak/preinstall.d/`.

## Browser connectors

Some applications talk to a browser extension through "native messaging":
KeePassXC fills in passwords in Firefox, for example. The browser starts a
small helper program of the application and talks to it. A browser from
Flathub cannot start programs outside its sandbox, so this does not work by
itself. The extension `flatpak` makes it work for every application that
registers such a helper, not only KeePassXC:

- **xdg-native-messaging-proxy** (built by `extensions/flatpak/build.sh`,
  Arch does not package it) runs outside the sandbox, on the session bus of
  the user (`org.freedesktop.NativeMessagingProxy`, started on demand). It
  finds the helper and starts it for the browser.
- **Only browsers may talk to it**: `browser-connectors-setup` (the
  extension's `Setup=`) gives the browsers listed in
  `/usr/share/xeeonos/browser-connectors/browsers` (today Firefox, `org.mozilla.firefox`)
  the permission `--talk-name=org.freedesktop.NativeMessagingProxy`, as a
  system override (`flatpak override --system --show org.mozilla.firefox`).
  No other application gets it. It is given once: taken away later (for
  example with Flatseal), it is not given back.
- **Firefox uses it** with the setting
  `widget.use-xdg-desktop-portal.native-messaging-proxy = 2`, off in Firefox
  by default. Firefox from Flathub reads default settings from
  `/var/lib/flatpak/extension/org.mozilla.firefox.systemconfig/x86_64/stable/defaults/pref/`
  on the host: a `tmpfiles.d` line copies
  `/usr/share/xeeonos/browser-connectors/xeeonos-browser-connectors.js` there at boot.
- **Helpers only from the home**: the proxy looks only in
  `~/.mozilla/native-messaging-hosts` and
  `~/.config/mozilla/native-messaging-hosts` (`XNMP_HOST_LOCATIONS`, in a
  drop-in of its user service). KeePassXC from Flathub registers its helper
  there by itself (Settings, Browser Integration, Firefox).
- **A switch for each user**: Settings, Privacy & Security, Browsers, "Flatpak App
  Connections" (on by default). Off writes
  `org.freedesktop.NativeMessagingProxy=none` in the user's own override of
  each listed browser (`~/.local/share/flatpak/overrides/`, it wins over the
  system one), on takes that line away; no password needed. The browser
  sees the change at its next start. The group is not shown without the
  extension.
- Turning the extension off takes the permission and the setting back
  (`browser-connectors-cleanup`, its `Cleanup=`).

Browsers based on Chromium (Chrome, Brave, Chromium) from Flathub do not
use the proxy yet: there it still does not work.

**What it opens.** The proxy's own documentation says it plainly: a helper
runs outside the sandbox, so a browser taken over by an attacker could use
the helpers that are registered to do what they allow, and the helper's
extension check is up to the browser. With the limits above, that means
only Firefox, and only the helpers that applications installed in the home
of that user. XeeonOS registers none of its own. KeePassXC asks before it
gives a password to a browser it does not know yet.

To try it with KeePassXC: install KeePassXC and Firefox from Flathub; in
KeePassXC, Settings, Browser Integration, turn it on and tick Firefox; in
Firefox, install the KeePassXC-Browser add-on and connect it.

## How Flathub is set up

`/usr/share/flatpak/remotes.d/flathub.flatpakrepo` (address and signing key
of Flathub, the file Flathub publishes). Flatpak adds it by itself as a
system remote.

## Tests

`tools/ci/included-extensions.sh`: Flathub is there for the system and for the user
created by the setup, installed applications would appear in the menus, and
GNOME Software has its Flatpak support; the GNOME list has its 15
applications, the service is enabled, the setup's "no" is kept and shown by
`xctl status` (nothing is downloaded in CI); the browser connectors: Firefox's
permission and setting are in place. `tools/ci/desktop.sh`: in the desktop
session the proxy finds a helper registered for Firefox in the home but not
one in the Chromium folder, and Settings shows the switch (screenshot of
Privacy & Security).

## Credits

- [xdg-native-messaging-proxy](https://github.com/flatpak/xdg-native-messaging-proxy),
  release 0.1.0, by the Flatpak project, LGPL-2.0-or-later: built unchanged
  by `extensions/flatpak/build.sh`, its license in
  `/usr/share/licenses/xdg-native-messaging-proxy/COPYING`.
- The way to turn it on for Firefox from Flathub (D-Bus permission and
  setting) follows Mozilla's
  [bug 1955255](https://bugzilla.mozilla.org/show_bug.cgi?id=1955255) and
  [bug 2078349](https://bugzilla.mozilla.org/show_bug.cgi?id=2078349), and
  the setup of [Bluefin](https://github.com/projectbluefin/common).
- Where Firefox from Flathub reads system settings:
  [bug 1814897](https://bugzilla.mozilla.org/show_bug.cgi?id=1814897).
