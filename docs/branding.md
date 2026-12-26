# Logo and boot screen

The logo lives in [`branding/`](../branding):

- `branding/logo/`: the wordmark "xeeonos" and the icon (a dark rounded
  square with the x), in SVG; `-dark` files are drawn in the dark color
  (#18181b) for light backgrounds, `-light` ones in #fafafa for dark ones.
  Letters 100 high; "xeeon" with a stroke of 16, "os" of 8.
- `branding/system/`: what goes into the system: the icons `xeeonos`
  (icon), `xeeonos-text` and `xeeonos-text-dark` (wordmark, for GNOME
  Settings > About, which reads `LOGO=xeeonos` in os-release) and the
  logo of the login screen (`xeeonos-logo-light.svg`, 32 pixels high:
  GNOME shows it at its own size, sharp at any scale).
- `branding/plymouth/`: the boot screen.

## Boot screen (Plymouth)

Plymouth starts in the initrd, at the very beginning, and stays until the
login screen:

- **at start**: black, the wordmark in the middle and a thin progress bar
  under it;
- **disk password** (encryption on): a lock and a field under the logo, a
  dot for every character typed; under the field, only when needed, "Wrong
  password. Try again." (red, after a wrong password; the password is asked
  until it is right) or "Caps Lock is on"
  (grey), in the language of the system;
- **when the computer shuts down or restarts**: black, nothing else. A
  black picture covers the whole screen: Plymouth repaints only what its
  pictures cover, and without one the screen kept what was there before
  (the logo of the start, or the login screen). The screen of a shutdown
  comes from a new Plymouth in shutdown mode; if the boot screen's one is
  still running (GDM closes it at the login screen, but sometimes misses
  it), the new one ends at once and the old one would show the logo and
  the bar. So the units `plymouth-reboot`, `-poweroff`, `-halt` and
  `-kexec` first close it (drop-ins `xeeonos-quit-boot.conf`,
  `/usr/lib/xeeonos/plymouth-quit-boot`).

The theme is a Plymouth "script" (`xeeonos.script`); sizes follow the
height of the screen. Plymouth waits for the real graphics driver
(`UseSimpledrm=0`, `DeviceTimeout=10` in `plymouthd.defaults`): the drivers
of AMD, Intel and virtual machines are in the initrd, ready within a second
in a virtual machine and in about 6 seconds with amdgpu on an RX 6800 (a
very large module); the screen stays black until then. On other cards
(NVIDIA) it draws on the firmware's framebuffer (simpledrm) after 10
seconds, until the driver loads from `/usr`
([drivers.md](drivers.md)). It never starts on simpledrm when the real
driver is coming: moving from one to the other while drawing froze some
computers.

The live ISO shows the same boot screen (it starts with `quiet splash` and
`plymouth.ignore-serial-consoles`, since its last console is the serial
port), until the installer opens.

### The progress bar

Plymouth cannot know how long a start takes: it guesses from the times of
earlier starts, which the initrd (inside the signed UKI) never has, so it
assumes one minute and its estimate stops halfway on a quicker computer.
The theme follows the larger of Plymouth's estimate and a curve of its own
(half after 8 seconds, slower and slower, never past 95%), and
`xeeonos-boot-done.service` fills the bar when the start is over, just
before the login screen (or the first-boot setup, or Recovery) takes the
screen.

### The language of the texts

The password is asked before the disk is open, so the initrd cannot read
the system's language from `/etc/locale.conf`. `xeeonos-boot-language.service`
copies it (the code, e.g. `it`) into the UEFI variable
`XeeonOSLanguage-583aeff8-76a3-40b0-9a0f-ec4a26907dfb` at every start and at
shutdown, when it has changed; in the initrd
`xeeonos-plymouth-language.service` reads it and sends the texts to the
theme (`/usr/lib/xeeonos/plymouth-language`: Italian, German, French,
Spanish, Portuguese; English otherwise). The font is Adwaita Sans, the
same as GNOME's, in the initrd too (`mkosi.initrd.conf`), with Adwaita Mono
(regular and bold: systemd writes the names of the services in bold) for the
full log that Esc shows: Plymouth, without fontconfig in the initrd, opens
`/usr/share/fonts/Plymouth.ttf`, `Plymouth-monospace.ttf` and
`Plymouth-monospace-bold.ttf`, links to the three
(`branding/plymouth/usr/share/fonts`). The installed system has the same
links and fonts: Plymouth goes on running inside it once the initrd is
over, and opens the font files again for every line, so the log of the
rest of the start needs them there too. Without the bold face the
names of the services were squares, and Plymouth ran `fc-match` for every
line once the system had started, which held Recovery back for about 90
seconds. (`plymouth.prefer-fbcon`, the kernel's own console for the log,
crashes the script plugin of this Plymouth in `ply_console_viewer_hide`.)

### When a step takes long

Plymouth hears from systemd only which services start, never that the
start is waiting (for a device, a disk, a service that does not end), so a
long wait looked like a frozen computer. `xeeonos-plymouth-slow.service`
(`/usr/lib/xeeonos/plymouth-slow`) watches systemd's jobs once a second
while Plymouth runs: in the initrd, in the system until the login screen,
and at shutdown and restart (pulled in by `plymouth-poweroff`, `-reboot`,
`-halt`, `-kexec.service`). When the same job has been running for 30
seconds at the start (several steps of a normal start take a few seconds),
or 5 seconds at a shutdown or restart, the theme shows a short line and, under it, what is awaited and
for how long, against systemd's limit for it:

    L'avvio richiede più tempo del solito
    In attesa di /dev/tpm0 · 32 s su 1 min 30 s

under the bar at the start; "Spegnimento in corso" / "Riavvio in corso"
in the middle of the black screen at a shutdown or restart (the screen
stays plain black when every step is quick). The text goes when the job
is done, and while the disk password is asked. Same languages as above
(the UEFI variable in the initrd, `/etc/locale.conf` in the system).

## Silent start

The kernel command line asks for silence: `quiet splash loglevel=3
rd.udev.log_level=3 systemd.show_status=auto rd.systemd.show_status=auto
vt.global_cursor_default=0`. The kernel prints only errors, systemd only a
unit that fails, and there is no blinking cursor. The boot menu is hidden
too ([boot-menu.md](boot-menu.md)).

Recovery and the first-boot setup close the boot screen before their
dialogs (`plymouth quit`).

## Tests

The CI turns Plymouth off in its tests (`plymouth.enable=0`): it takes over
the console the tests read. The test `branding` keeps it, in two starts.
The first checks the command line, that Plymouth runs with the XeeonOS
theme and that only the logo and the bar are lit (a screenshot:
tools/ci/check-screen.py); it sets the language to Italian, turns the disk
password on and checks that the bar is full after
`xeeonos-boot-done.service`; then, with the boot screen's Plymouth still
running and the logo on the screen, it starts `plymouth-reboot.service`:
the boot one must be closed, a new one in reboot mode must run and the
screen must turn black. A unit that starts for 60 s (no text after 20 s,
the text after 34 s) and one whose stop does not end show the slow-step text, under the bar and in the middle of
the black screen. The second types on the boot screen, with a USB keyboard and no PS/2 one,
and with the Italian layout set in the first start (the password's "-" is
the key of "/" on a US keyboard): the field with no text under it, a wrong password (red text),
Caps Lock (grey text), the full log with Esc (printed to look at: letters,
not squares), then the right password, and the system starts. The
test `desktop` checks the logo on the login screen (20-44 pixels high).
The screenshots are uploaded with the boot logs (PNG).
