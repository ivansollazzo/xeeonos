# Desktop: GNOME

The published XeeonOS images have the GNOME desktop (module
`mkosi.profiles/gnome`), kept minimal:

- **GNOME Shell on Wayland** (X11 applications run through XWayland);
- the **login screen**: GDM, also on Wayland. It starts after the
  first-boot setup (`xctl setup`), which creates the first user;
- **Settings** for network (NetworkManager), sound, Bluetooth, screens,
  power (power profiles) and printers, all in one place. Sound (PipeWire) is
  the module `audio`, Bluetooth is part of the core system, printers come
  with the extension `printing` (see [printing.md](printing.md)), scanners
  with the extension `scanner` (see [scanner.md](scanner.md));
- the applications that must be part of the system: **Ptyxis** (terminal,
  aware of distrobox containers), **Files** (Nautilus, which also opens
  archives) and **Disks** (format USB sticks, disk health, disk images).
  Screenshots are part of GNOME Shell. Every other application comes from
  Flathub, with **GNOME Software** as the app store (extension `flatpak`,
  see [flatpak.md](flatpak.md)); among them **Resources** (processes and
  system resources), **Clocks** and **Weather**;
- the services GNOME uses by itself and shows in Settings: the
  **fingerprint reader** (fprintd: login and unlock), **Thunderbolt and
  USB4** devices (bolt), automatic **rotation and brightness**
  (iio-sensor-proxy), "Launch using Discrete Graphics Card" on laptops with
  **two GPUs** (switcheroo-control), **OpenVPN** connections, files over
  **Bluetooth**;
- in Files: **phones** (MTP) and cameras, **iPhones**, **shared folders**
  of Windows, NAS and NFS;
- graphics with Mesa for Intel, AMD and Nouveau (OpenGL, Vulkan, video
  decoding); `glxinfo` and `vulkaninfo` tell which GPU draws;
- the interface font is IBM Plex Sans and the monospace font JetBrains Mono
  (both SIL Open Font License 1.1, Arch packages `ttf-ibm-plex` and
  `ttf-jetbrains-mono`); Noto fonts cover every other language, emoji
  included.

The keyboard chosen at setup is also the layout of the login screen
(`/etc/X11/xorg.conf.d/00-keyboard.conf`, read by systemd-localed), and
GNOME makes it the first user's input source at their first login.

## The XeeonOS look

Everything is in `desktop/` and built into the image by
`desktop/build.sh` (called by `mkosi.profiles/gnome/mkosi.build.chroot`);
the defaults are in `zz-xeeonos.gschema.override`.

- **Colours**: the zinc greys of the XeeonOS logo (`#18181b`, `#fafafa`)
  with GNOME's own **slate** accent (`org.gnome.desktop.interface
  accent-color`; the user can pick another in Settings > Appearance). Icons
  (Adwaita) stay GNOME's; fonts: IBM Plex Sans (interface, documents,
  login screen) and JetBrains Mono (terminal, code).
- **Wallpaper**: "Colline", five layers of glass hills over a night sky
  with coloured glows, so the glass shows the colours behind it: light
  theme in a lighter ice blue, dark theme in vivid ice blue and cyan; the
  sky darkens toward the top so it meets the top bar's veil without a band
  (`desktop/wallpaper/hills.py`, numpy + Pillow at build time, drawn at
  3840x2160 into `/usr/share/backgrounds/xeeonos/*.jxl`, listed in
  Settings > Appearance).
- **Applications** (libadwaita): `~/.config/gtk-4.0/gtk.css` imports
  `xeeonos.css`, libadwaita's colour variables in the zinc greys. Both are
  copied at every login (user unit `xeeonos-desktop-files.service`):
  `xeeonos.css` is always replaced by the one in `/usr`, `gtk.css` is
  copied only if missing (delete its `@import` line for plain Adwaita).
  Flatpak applications see the same folder (global override
  `filesystems=xdg-config/gtk-4.0:ro` in `/var/lib/flatpak/overrides/global`,
  written once), so native and Flatpak applications look the same.
  Applications with Qt keep their own look.
- **GTK 3 applications**: the theme `XeeonOS-<accent>[-dark]`
  (`desktop/gtk3`), which is
  [adw-gtk3](https://github.com/lassekongo83/adw-gtk3) (libadwaita's style
  for GTK 3, LGPL-2.1) in the same colours. GTK 3 follows neither the accent
  colour nor dark mode, only the theme's name (GSettings `gtk-theme`):
  XeeonOS Shell sets it when they change, and running applications change
  at once. A theme of another name, set by the user, stays. Flatpak
  applications get it from the global override (a copy in
  `/var/lib/xeeonos/gtk3`, made by `xeeonos-flatpak-glass.service`). More in
  `desktop/gtk3/README.md`, with the credits.
- **Terminal**: Ptyxis with the XeeonOS palette (`xeeonos.palette`, copied
  to `~/.local/share/org.gnome.Ptyxis/palettes`, default of new profiles).
- **Default terminal**: one choice for the whole desktop, in Settings >
  Apps > Default Apps > Terminal (`panels/xeeonos/xe-terminal.c`, patch
  `0013-default-terminal.patch`; the row lists the installed apps with
  `Categories=TerminalEmulator`). Everything opens "a terminal" through
  `xdg-terminal-exec` (the proposed Default Terminal Specification): GLib
  for apps with `Terminal=true`, "Open in Terminal" in Files and on the
  desktop. The row writes the choice first in `~/.config/xdg-terminals.list`;
  without one, Ptyxis (`/usr/share/xdg-terminal-exec/gnome-xdg-terminals.list`).
  "Open in Terminal" in Files (`desktop/files-terminal`, a Files extension)
  is on a folder and on the empty background, above Properties (where Files
  puts the items of extensions). It is hidden when the chosen terminal
  brings its own item into Files (GNOME Console: Files' "Open in Console";
  GNOME Terminal with its Files extension), and in places that are not
  folders on disk (Trash, Recent, Starred).
- **GNOME Shell extensions** (system ones, in
  `/usr/share/gnome-shell/extensions`, on for every user):
  - **XeeonOS Shell** (`desktop/shell`, ours): GNOME's own shell theme
    (dark, also in light mode, as in GNOME) with two touches, the only
    things its `stylesheet.css` styles:
    - the **top bar clear** over the wallpaper. Under it, in the
      background layer (above the wallpaper, below every window), the
      wallpaper blurred and a veil, both fading out over twice the bar's
      height. One rule, whatever the light/dark mode: the mean linear
      luminance of the blurred wallpaper under the bar; above 0.5 a light
      veil (white 62%) and dark text and icons, otherwise a dark veil
      (black 50%) and white text and icons. Text and icons keep the inner
      layer of GNOME's window shadow (`0 0 5px 2px` at 10%: St takes one
      shadow per element). GNOME's black bar, without veil, as soon as a
      window touches it (maximized or moved under it) and in the overview.
      While workspaces slide, GNOME shows a picture of each workspace above
      every window: each picture whose workspace has a clear bar gets its
      own veil, which slides with it (the veil no longer disappears while
      switching workspace);
    - the **dock as dark glass**: behind XeeonOS Dock, a drawing of ours
      (GNOME's window shadow, the same three layers as libadwaita's
      `window.csd`, and inside the dock's rounded corners the wallpaper
      blurred under the bar's dark veil), always dark whatever the
      wallpaper, so GNOME's white app icons stay readable. The blur of both
      is a 64-pixel copy of the wallpaper (cached in
      `~/.cache/xeeonos-shell`) stretched, so nothing is blurred again
      while the desktop is in use. The glass is drawn outside the dock,
      which would clip a shadow of its own, by the GPU: the stretched
      wallpaper as a picture, and a small shader for the rounded corners,
      the veil, the edge and the shadow (St draws a background picture as a
      rectangle even under rounded corners). It is moved and sized in the
      same frame as the dock, also while the dock grows or shrinks (drawn
      by the CPU a frame later, it ended in a straight cut during those
      animations), and a new size costs nothing. It follows every frame
      only while the dock moves and for a second after (and when windows,
      workspaces or the overview change); while nothing moves it does no
      work at all, also when a video plays or a terminal scrolls;
    - the **menus as dark glass** (quick settings, calendar, the menus of
      the bar and of the dock, the desktop's right-click menu): what is
      under the menu, windows or wallpaper, blurred live (GNOME's own
      `Shell.BlurEffect` on a copy of the windows' layer placed where the
      menu is) under a black 70% veil, clipped to the menu's rounded
      corners by a small shader, which also draws GNOME's menu shadow
      (`0 2px 4px` at 20%) around that very shape: St's own, for a box made
      clear, showed squarer corners than the glass at 125%. It lives in the menu's own BoxPointer
      border area, so it follows the menu's animations, and it is drawn
      only while the menu is open. Until the live blur is in place (the
      first frame of a menu, or if it cannot be made) the static glass is
      drawn instead (the blurred wallpaper, or GNOME's own colour over a
      window); once it is, nothing is drawn under it. The
      menu's cards and buttons, opaque in GNOME's theme, are the same
      amount of white made translucent: over GNOME's grey they look as
      before. Notifications stay opaque: GNOME stacks the notifications of
      one app behind each other, and through a translucent one the one
      behind showed (doubled text);
    - the **overview and app grid** over the blurred wallpaper under a
      black 75% veil, instead of GNOME's flat grey: the 64-pixel copy as
      an St background picture that the GPU stretches, the veil a plain
      colour over it, so the CPU draws nothing.
    - the **sidebars of windows as glass**, only in apps designed for GNOME
      (GTK 4 + libadwaita, or GTK 3, below; native or Flatpak) and only while the window
      shows a sidebar: the sidebar is its own colour at 85% over the
      blurred wallpaper (the same 64-pixel copy, stretched behind the
      window, clipped to its rounded corners by a small shader, square
      when maximized or full screen); the rest of the window stays opaque.
      libadwaita draws the sidebar over the window's background and GTK's
      CSS cannot ask "has a sidebar", so a small GIO module
      (`desktop/glass/xeeonos-glass.c`, loaded by every GTK app through
      `GIO_EXTRA_MODULES`) gives the window the class `xeeonos-glass` while
      an `AdwNavigationSplitView` or `AdwOverlaySplitView` in it is shown
      and not collapsed (an overlay split view also only while its sidebar
      is shown: Image Viewer opens with its properties hidden, and its
      title bar got glass); `xeeonos.css` makes only such windows transparent
      behind the sidebar. The module finds GTK and libadwaita in the
      process (links only GLib), so one file works in every Flatpak
      runtime and does nothing in other programs. Flatpak apps get it from
      a global override (`xeeonos-flatpak-glass.service`: the module copied
      to `/var/lib/xeeonos/gio-modules`, since Flatpak keeps `/usr` out).
      The module records each app that showed a sidebar in
      `~/.config/xeeonos/glass/seen/<app id>`, and XeeonOS Shell draws the
      blurred wallpaper only behind the windows of those apps; it also
      writes where the sidebar ends (`~/.config/xeeonos/glass/sidebar/<app
      id>`, again when the window changes size), and the wallpaper is drawn
      only under the sidebar, not under the opaque content (in a window of
      another size, wider by the difference: a sidebar never grows more
      than its window); `none` there while no window of the app shows its
      sidebar, and nothing is drawn behind them.
      **GTK 3 applications** get the same glass from the same module, only
      with the XeeonOS theme (`desktop/gtk3`). GTK 3 has no split view, so
      a sidebar is what the application marks as one: a widget with the
      style class `sidebar` on the left or right edge, at least half as
      tall as the window and at most 60% as wide (the file chooser, stack
      sidebars), or the first pane of an unfolded libhandy leaflet (Disks).
      There the window paints the 85% veil itself, and its opaque colour
      everywhere but the sidebar; `gtk3/glass.css` makes the sidebar clear.
      The glass begins below a separate title bar. Not seen by the module:
      sidebars that an application paints by itself (GIMP, Inkscape), and
      programs without a `GApplication` id. They stay opaque.

    Every part can be turned off in Settings > Appearance > Glass Effect
    (GSettings `io.github.xeeonos.desktop`: `glass`, `glass-top-bar`,
    `glass-dock`, `glass-menus`, `glass-overview`, `glass-sidebars`, and
    `glass-excluded-apps` for apps whose sidebar looks wrong). XeeonOS Shell
    applies them at once and writes `~/.config/xeeonos/glass/glass.conf`
    for the apps, which follow it live. With High Contrast on
    (Accessibility) all glass is off: GNOME's opaque look, whatever the
    switches say. A part turned off looks as in GNOME (black bar, GNOME's
    dock, menus and overview, opaque sidebars).

    Performance: the live blur of a menu costs GPU only while the menu is
    open; the static glass (stretched wallpaper and veil, only until the
    live blur is in place) is made once per wallpaper, at half size, and a
    menu only copies its piece of it; the journal gets a line only when something changes.

    Light on the CPU: what moves is checked once per frame (not once per
    signal), the wallpaper's brightness is read once per wallpaper, the
    dock's glass is drawn by the GPU (the CPU only moves it, and only when
    the dock moved), nothing runs while nothing moves, and the
    journal gets a line only when something changes state, never one per
    frame.

    As the overview opens and closes (three fingers up or down, the Super
    key), the bar stays in its place. The solid bar fades, as in GNOME (its
    own style change, 250 ms, or as long as a gesture takes to settle);
    with the clear bar, the wallpaper's picture starts as the whole screen,
    bar included, and its top edge comes down to GNOME's on the way, 1:1 with
    the gesture (GNOME's picture is only the work area: the bar's part of the
    wallpaper vanished in one frame). The dock moves with the overview, and
    with a window dragged over it.

    It also closes the login overview when XeeonOS Dock was enabled after
    the start (GNOME loads extensions asynchronously; with the dock turned
    off it leaves GNOME's overview open, where the dash opens apps), and
    shows an **update** icon in the top bar while an update or an extension
    is downloaded and installed, when an update is available, and when an
    update or extension waits for the restart; clicking it opens the
    Updates page of Settings ([settings.md](settings.md)).
  - **XeeonOS Dock** (`desktop/dock`): a fork of Dash to Dock, copied once
    into the repository (from micheleg/dash-to-dock, version 111) and kept
    by XeeonOS from then on, with no upstream sync: its own name, UUID
    (`xeeonos-dock@xeeonos.github.io`) and settings schema
    (`org.gnome.shell.extensions.xeeonos-dock`), with XeeonOS's defaults in
    the schema. It has no preferences window: its settings are the Dock
    page of Settings (size, position, hide automatically, dots of open
    apps), and its right-click menu on the app grid button has only "Dock
    Settings…", which opens that page. A click on an icon focuses the app,
    minimizes it if it is already focused, or shows the previews of its
    windows. What XeeonOS never uses is removed from the code with its
    settings (other indicator styles, custom colours and transparency,
    other click actions, app spread, panel mode; list in
    `desktop/dock/README.md`). The original authors are credited in the
    Credits section of `desktop/dock/README.md`, under the GPL licence. A floating dock at the bottom with the look of GNOME's own dash (built-in
    theme), that moves out of the way of windows, with
    Files, Firefox, Ptyxis, Calendar, Clocks, Weather, Software and
    Settings, then the trash (files can be dropped on
    it, also from the desktop icons), dots for running applications, the count of unread
    notifications on the icons and the app grid button at the end (nine
    dots about half as wide as an app icon: `view-app-grid-user-symbolic`).
  - **XeeonOS Desktop Icons** (`desktop/desktop-icons`): files, folders,
    the home folder and drives on the desktop (the trash too when turned
    on in Settings: by default it is only in the dock), which can be
    dragged onto the dock, into Files and back. A fork of Gtk4 Desktop
    Icons NG by Sundeep Mediratta (version 100.34), copied once and kept by
    XeeonOS like the dock, without the desktop widgets (no WebKit) and
    without its preferences window (`desktop-icons@xeeonos.github.io`,
    schema `org.gnome.shell.extensions.xeeonos-desktop-icons`). The
    extension starts a separate GTK 4 program; its setting `show-icons`
    stops and starts that program while the extension stays enabled. The
    desktop's right-click menu is short (new folder or document, paste,
    select all, arrange and sort, open the desktop in Files or a terminal,
    "Change Background…"). XeeonOS Shell sets the colour of the labels with
    the same rule as the top bar (dark on a light wallpaper). Credits to
    the original authors are in `desktop/desktop-icons/README.md`.
  - **Dynamic Calendar, Clocks and Weather Icons [Reborn]**
    (`desktop/live-icons`, pinned, unchanged): today's date on Calendar,
    the time on Clocks, the weather on Weather.
  - **AppIndicator** (Arch package): icons of background applications in the
    top bar.
- **Sounds** (`desktop/sounds`): the sound theme Duetto, two round notes
  that go up for "yes" (notification, device plugged in) and down for "no"
  (unplugged, low battery). GNOME Shell's own files
  (`/usr/share/gnome-shell/sounds`) are replaced with the same sounds.
  Settings > Sound > Alert Sound offers only "Duetto" and
  "None" (None turns every event sound off, as in GNOME); a user who had
  chosen one of GNOME's alerts goes back to Duetto at the next login
  (`xeeonos-desktop-files.service`). Settings >
  Sound > Login Sound (`io.github.xeeonos.desktop login-sound`, off by
  default) adds a short sound that XeeonOS Shell plays once after the login.
- **Login screen**: GDM runs GNOME Shell without extensions, so
  `desktop/build.sh` adds `desktop/gdm/xeeonos-gdm.css` (a deep blue sky in
  the colours of "Colline" with a soft glow behind the user list,
  `desktop/wallpaper/login.py`, also behind the installer and Recovery
  windows; the user list, "Non elencato?", the password field and the
  round buttons are a 10% white veil with a light edge, so the blue shows
  through) to the shell theme
  (`/usr/share/gnome-shell/gnome-shell-theme.gresource`, rebuilt from the
  installed one). The greeter is always dark with the slate accent
  (`/usr/share/gdm/dconf/50-xeeonos`, compiled by `mkosi.postinst`), like
  the boot screen; the small logo at the bottom is
  `org.gnome.login-screen logo`.

To move the live icons to a newer upstream version, change `COMMIT` in
their `upstream.conf` and look at the screenshots of "Test desktop".
XeeonOS Dock and XeeonOS Desktop Icons are ours: a new GNOME version is
supported by changing their code (and `shell-version` in their
`metadata.json`).

The default extensions are in `enabled-extensions` of
`zz-xeeonos.gschema.override`. A user who has ever turned an extension on
or off has a list of their own, which hides later changes to that
default: at login `/usr/lib/xeeonos/default-extensions`
(`xeeonos-desktop-files.service`) adds each extension that became a
default afterwards (listed in the script, today XeeonOS Desktop Icons)
to that user's list once, and remembers it in
`~/.local/state/xeeonos/default-extensions`, so turning it off later
sticks.

GNOME's workspace indicator (the dots shown for a moment when the
workspace changes, with the keyboard or the mouse wheel over the dock) is
off by default: at the bottom of the screen it covered the dock. Settings >
Multitasking > Workspaces turns it on (`io.github.xeeonos.desktop
workspace-popup`); XeeonOS Shell then shows it just above the dock of its
monitor, always at the same height: where the dock is when shown, also
while the dock slides away during the switch or stays hidden.

Turning XeeonOS Dock off (Extensions app or `gnome-extensions disable`)
gives GNOME's own behaviour: the dash in the overview, the overview open
after login, and the Dock row gone from Settings.

## Settings

- The login screen: `/etc/gdm` is a link to the defaults in
  `/usr/share/factory/etc/gdm`. To change them (for example automatic
  login: `[daemon]` `AutomaticLoginEnable=True` `AutomaticLogin=<name>` in
  `custom.conf`), replace the link with a copy.
- Like everything in `/usr`, the desktop changes only with `xctl update`.
- The partitions of the system itself (system slots, data partition) are
  not listed as disks in Files
  (`/usr/lib/udev/rules.d/85-xeeonos-system-disks.rules`).

## Without a desktop

The desktop is a module: `mkosi build` without `--profile=gnome` gives the
same system with a text console only, and another desktop would be another
module next to it. Recovery and the installer stay text-based.

## Tests

`tools/ci/desktop.sh` starts an image after an unattended setup and checks
the login screen and the keyboard layout, then an automatic login into
GNOME with that keyboard as input source and with sound, and checks that
the five extensions are active (and the desktop icons program runs,
without WebKit, and stops and starts with `show-icons`), the theme of GTK 3
applications follows the accent colour and dark mode, the wallpaper, accent and dock defaults are
set and the colour files are in the user's home (screenshots of the login
screen and of the desktop are in the job log). The virtual
machine has no GPU: GNOME Shell draws with Mesa's software renderer.
