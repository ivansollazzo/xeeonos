# Duetto, the XeeonOS sounds

Duetto ("duet") is the sound theme `duetto`: two short round notes that go **up for "yes"** and
**down for "no"**. Plugging something in and taking it out are the same two
notes, mirrored.

| Sound | Notes | Played by |
| --- | --- | --- |
| `message-new-instant` | up | notifications of apps that ask for a sound |
| `device-added` / `device-removed` | up / down | GNOME Shell, USB and other devices |
| `power-plug` / `power-unplug` | up / down | GNOME Settings Daemon |
| `complete` | three, up | GNOME Shell, end of a break or of a time limit |
| `dialog-information` | up | apps |
| `battery-low`, `battery-caution` | down, once or twice | GNOME Settings Daemon |
| `dialog-warning` | the same note twice | apps |
| `dialog-error` | two low clashing hits | apps |
| `bell` | one | the alert sound (Tab without results in a terminal...) |
| `audio-volume-change` | one, quiet | GNOME Shell, volume keys |
| `screen-capture` | the shutter of a camera | GNOME Shell, screenshots |
| `desktop-login` | three, up | XeeonOS Shell, after the login; off by default (Settings > Sound > Login Sound) |

- `duetto/` is the theme as installed in `/usr/share/sounds`. Names it does
  not have come from the freedesktop theme.
- GNOME Shell plays its sounds from `/usr/share/gnome-shell/sounds`, not from
  the theme, so `install.sh` replaces those files too.
- The default is `org.gnome.desktop.sound theme-name` in
  `zz-xeeonos.gschema.override`.
- `generate.py` draws every file from the notes written in it. The files are
  kept in the repository, so the image has exactly the ones that were chosen.
  To change a sound: edit the notes, run `./generate.py duetto/stereo`,
  listen.

Loudness (EBU R128, loudest moment): -18 LUFS, a little more for low battery
and errors, less for the bell, much less (-24) for volume and screenshots.

## Credits

The sounds are original, made for XeeonOS. No recording or melody of others
is in them. Their character was studied on two themes: the round, dry tone on
Yaru by the Ubuntu community (<https://github.com/ubuntu/yaru>,
`yaru-theme-sound`, CC-BY-SA-4.0), the notes that flow into each other on
Ocean by KDE (<https://invent.kde.org/plasma/ocean-sound-theme>,
LGPL-2.0-or-later). The event names follow the freedesktop.org Sound Naming
Specification.
