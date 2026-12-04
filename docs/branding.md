# Logo and boot screen

The logo lives in [`branding/`](../branding):

- `branding/logo/`: the wordmark "xeeonos" and the icon (a dark rounded
  square with the x), in SVG; `-dark` files are drawn in the dark color
  (#18181b) for light backgrounds, `-light` ones in #fafafa for dark ones.
  Letters 100 high; "xeeon" with a stroke of 16, "os" of 8.
- `branding/system/`: what goes into the system: the icons `xeeonos`
  (icon), `xeeonos-text` and `xeeonos-text-dark` (wordmark, for GNOME
  Settings > About, which reads `LOGO=xeeonos` in os-release) and the
  logo of the login screen.
- `branding/plymouth/`: the boot screen.

## Boot screen (Plymouth)

Plymouth starts in the initrd, at the very beginning, and stays until the
login screen:

- **at start**: black, the wordmark in the middle and a thin progress bar
  under it;
- **disk password** (encryption on): a lock and a field under the logo, a
  dot for every character typed;
- **when the computer shuts down or restarts**: black, nothing else.

There is no text at all: the initrd carries no fonts. The theme is a
Plymouth "script" (`xeeonos.script`); sizes follow the height of the
screen. In the initrd it draws on the firmware's framebuffer (simpledrm,
built into the kernel), so no graphics driver has to be in the initrd;
`UseSimpledrm=1` in `plymouthd.defaults` makes Plymouth use it at once
instead of waiting for a graphics driver (also at shutdown, which is quick).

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
the console the tests read. The test `branding` keeps it: it checks the
command line, that Plymouth runs with the XeeonOS theme, takes a
screenshot (at start only the logo and the bar are lit, no text:
tools/ci/check-screen.py) and powers the virtual machine off. The black
screen at shutdown is checked on a real computer: in QEMU the screen keeps
its last picture when Plymouth takes it over again.
