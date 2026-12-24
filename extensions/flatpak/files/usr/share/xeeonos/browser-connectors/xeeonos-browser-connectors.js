// XeeonOS (extension flatpak, docs/flatpak.md): Firefox from Flathub reaches
// the native messaging helpers of applications (KeePassXC and others)
// through xdg-native-messaging-proxy. 2 = when Firefox runs in Flatpak.
// Off by default in Firefox; see https://bugzilla.mozilla.org/show_bug.cgi?id=1955255
pref("widget.use-xdg-desktop-portal.native-messaging-proxy", 2);
