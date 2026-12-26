#!/usr/bin/env bash
# GNOME (mkosi.profiles/gnome): after the first-boot setup, the login screen
# (GDM: GNOME Shell of its own greeter user, Wayland) starts, with the keyboard chosen
# at setup; then the user's GNOME session starts (automatic login, set by the
# test) with that keyboard as its input source and with sound (PipeWire), and
# the applications of the included extensions start. No
# GPU in the VM: GNOME Shell draws with Mesa's software renderer.
source "$(dirname "$0")/common.sh"
fresh_disk
printf '%s\n' language=it_IT.UTF-8 hostname=xeeonos-ci user=test \
    "fullname=Test User" password=test-password admin=yes > out/setup.txt
cat > out/desktop-test.sh <<'SCRIPT'
wait_for() { # <user> <process>: up to 3 minutes
    for _ in $(seq 180); do
        pgrep -u "$1" -x "$2" >/dev/null && return
        sleep 1
    done
}
# The login screen runs as a user of its own, made by GDM when it starts
# (gdm-greeter, gdm-greeter-2, ...): its name is known only then.
greeter() {
    ps -eo user:32=,comm= | awk '$1 ~ /^gdm-greeter/ && $2 == "gnome-shell" { print $1; exit }'
}
wait_for_greeter() { # up to 3 minutes
    for _ in $(seq 180); do
        test -n "$(greeter)" && return
        sleep 1
    done
}
diag() { # <user>: why their GNOME Shell is not there, in the log
    {
        ps -eo user:12,pid,comm | grep -E 'gdm|gnome|USER'
        loginctl list-sessions --no-pager
        getent passwd "$1"
        systemctl status --no-pager -n 0 "user@$(id -u "$1").service" gdm.service
        journalctl -b --no-pager -n 150 -u gdm.service -u "user@$(id -u "$1").service" \
            -t gdm -t gdm-session-worker -t gnome-shell -t gnome-session-binary
    } 2>&1 | cut -c1-300 | sed s,^,DIAG-,
}
# The test command replaces the normal boot target (systemd.run=): start the
# graphical one, as a normal boot does.
systemctl start --no-block graphical.target
wait_for_greeter
user=$(greeter)
if test -n "$user"; then
    pgrep -u "$user" -l -x gnome-shell | sed s,^,GREETER-,
    # Time for a screenshot of the login screen (its logo: 32 pixels high).
    echo SHOW-GREETER
    sleep 35
    # The password page (Enter on the user, a few letters typed, then
    # Escape back to the list), pressed from outside.
    echo SHOW-PASSWORD
    sleep 30
else
    diag gdm-greeter
fi
systemctl is-active display-manager.service | sed s,^,GDM-,
# The check that makes a new version count as started (docs/rollback.md)
# finds the login screen.
systemctl start xeeonos-desktop-check.service
journalctl -b --no-pager -o cat -u xeeonos-desktop-check.service | grep '^The desktop is up' | sed s,^,BOOTCHECK-,
systemctl list-dependencies --plain --no-pager boot-complete.target | grep -q xeeonos-desktop-check.service && echo BOOTCHECK-required
# The login screen waited for the graphics driver (bochs, the VM's card):
# started on the firmware's screen, it would lose it to the driver.
journalctl -b --no-pager -o cat -u xeeonos-graphics.service | grep ^Graphics: | sed s,^,GFX-,
systemctl list-dependencies --after --plain --no-pager gdm.service | grep -q xeeonos-graphics.service && echo GDM-AFTER-GRAPHICS
localectl status | grep 'X11 Layout' | sed s,^,KB-,
# Automatic login (a copy of the default file instead of the link).
rm /etc/gdm
mkdir /etc/gdm
printf '[daemon]\nAutomaticLoginEnable=True\nAutomaticLogin=test\n' > /etc/gdm/custom.conf
systemctl restart display-manager.service
wait_for test gnome-shell
pgrep -u test -l -x gnome-shell | sed s,^,DESKTOP-,
pgrep -u test -x gnome-shell >/dev/null || diag test
sleep 15
uid=$(id -u test)
# The XeeonOS look (docs/desktop.md): the five extensions are active, the
# defaults are set, the colour files are in the home, the login screen theme
# has the XeeonOS background; screenshots of the empty desktop and of a
# maximized Ptyxis (bar solid, XeeonOS palette) for the log.
as_test() {
    runuser -u test -- env DBUS_SESSION_BUS_ADDRESS="unix:path=/run/user/$uid/bus" \
        XDG_RUNTIME_DIR="/run/user/$uid" "$@"
}
# No screen lock during the test: GNOME locks after 5 minutes without
# input, and the steps below send none for longer than that (the lock
# screen turns off the extensions that do not run on it, XeeonOS Shell
# among them, and the later checks then fail).
as_test gsettings set org.gnome.desktop.session idle-delay 0
as_test gsettings set org.gnome.desktop.screensaver lock-enabled false
for uuid in xeeonos-shell@xeeonos.github.io xeeonos-dock@xeeonos.github.io \
    desktop-icons@xeeonos.github.io appindicatorsupport@rgcjonas.gmail.com \
    dynamic-calendar-and-clocks-icons-reborn@thecalamityjoe87.github.com; do
    info=$(as_test env LC_ALL=C.UTF-8 LANGUAGE=C gnome-extensions info "$uuid" 2>&1)
    echo "$info" | sed s,^,EXTENSION-INFO-,
    state=$(echo "$info" | sed -n 's/^ *State: *//p')
    echo "EXTENSION-$uuid-${state:-missing}"
done
as_test gsettings get org.gnome.desktop.interface accent-color | sed s,^,ACCENT-,
as_test gsettings get org.gnome.desktop.background picture-uri-dark | sed s,^,WALLPAPER-,
test -s /usr/share/backgrounds/xeeonos/xeeonos-hills-dark.jxl && test -s /usr/share/backgrounds/xeeonos/xeeonos-hills-light.jxl \
    && echo WALLPAPER-FILE-OK
as_test gsettings get org.gnome.desktop.sound theme-name | sed s,^,SOUND-THEME-,
# An alert of GNOME's chosen before XeeonOS had its own: back to Duetto at login.
as_test gsettings set org.gnome.desktop.sound theme-name __custom
as_test systemctl --user restart xeeonos-desktop-files.service
as_test gsettings get org.gnome.desktop.sound theme-name | sed s,^,SOUND-MIGRATED-,
as_test gsettings get io.github.xeeonos.desktop login-sound | sed s,^,SOUND-login-,
sounds_ok=1
for file in /usr/share/gnome-shell/sounds/*; do
    ours=/usr/share/sounds/duetto/stereo/$(basename "$file")
    [[ -s $ours && $(sha256sum < "$file") == "$(sha256sum < "$ours")" ]] || { sounds_ok=0; echo "SOUND-FILE-not-ours-$file"; }
done
[[ $sounds_ok = 1 && -s /usr/share/sounds/duetto/stereo/bell-window-system.oga ]] && echo SOUND-FILES-duetto
as_test gsettings get org.gnome.shell.extensions.xeeonos-dock show-trash | sed s,^,DOCK-trash-,
as_test gsettings get org.gnome.shell.extensions.xeeonos-dock show-mounts | sed s,^,DOCK-drives-,
as_test gsettings get org.gnome.shell.extensions.xeeonos-desktop-icons show-trash | sed s,^,ICONS-trash-,
as_test gsettings get org.gnome.shell favorite-apps | sed s,^,FAVORITES-,
test "$(sha256sum < /home/test/.config/gtk-4.0/xeeonos.css)" = "$(sha256sum < /usr/share/xeeonos/gtk-4.0/xeeonos.css)" &&
    echo GTKCSS-copied
grep -q '^@import url("xeeonos.css");' /home/test/.config/gtk-4.0/gtk.css && echo GTKCSS-imported
test -s /home/test/.local/share/org.gnome.Ptyxis/palettes/xeeonos.palette && echo PALETTE-copied
grep -Eq '^filesystems=(.*;)?xdg-config/gtk-4.0:ro;' /var/lib/flatpak/overrides/global && echo FLATPAK-override
grep -aq xeeonos-login.png /usr/share/gnome-shell/gnome-shell-theme.gresource && echo GDM-THEME-xeeonos
test -x /usr/bin/ptyxis && echo TERMINAL-ptyxis
# For the log: what the shell said about the extensions, and the palette
# folders Ptyxis knows (its palette key is not documented).
journalctl -b --no-pager -o cat _UID="$uid" | grep -iE 'xeeonos|extension|dash|appindicator|dynamic' \
    | tail -40 | cut -c1-300 | sed s,^,SHELL-LOG-,
journalctl -b --no-pager -o short-monotonic | grep -E 'XeeonOS Shell|gnome-shell.*(JS|rror)' \
    | tail -40 | cut -c1-300 | sed s,^,XSHELL-LOG-,
as_test gsettings list-keys org.gnome.Ptyxis.Profile | tr '\n' ' ' | sed s,^,PTYXIS-KEYS-,; echo
as_test gsettings get org.gnome.Ptyxis.Profile:/org/gnome/Ptyxis/Profiles/ci/ palette | sed s,^,PTYXIS-PALETTE-,
as_test gsettings get org.gnome.Ptyxis interface-style | sed s,^,PTYXIS-STYLE-,
# XeeonOS Desktop Icons (desktop/desktop-icons): its program runs, without
# WebKit (no desktop widgets); a few files on the desktop for the
# screenshot; the labels follow the wallpaper (XeeonOS Shell); the switch
# of Settings (show-icons) stops and starts the program.
desktop_dir=$(as_test xdg-user-dir DESKTOP 2>/dev/null)
[[ -n $desktop_dir && $desktop_dir != /home/test ]] || desktop_dir=/home/test/Desktop
echo "ICONS-folder-$desktop_dir"
as_test mkdir -p "$desktop_dir/Progetti"
as_test sh -c "echo XeeonOS > '$desktop_dir/Note.txt'"
as_test cp /usr/share/pixmaps/xeeonos-logo-light.svg "$desktop_dir/Logo.svg" 2>/dev/null || true
icons_pid() { pgrep -u test -f 'desktop-icons@xeeonos.github.io/app/adw-ding.js' | head -1; }
sleep 10
pid=$(icons_pid)
if [[ -n $pid ]]; then
    echo ICONS-running
    grep -q -i webkit "/proc/$pid/maps" && echo ICONS-webkit-loaded || echo ICONS-no-webkit
    grep VmRSS "/proc/$pid/status" | tr -s ' \t' ' ' | sed s,^,ICONS-memory-,
fi
as_test gsettings set org.gnome.shell.extensions.xeeonos-desktop-icons show-icons false
sleep 10
[[ -z $(icons_pid) ]] && echo ICONS-off-stopped
as_test gsettings set org.gnome.shell.extensions.xeeonos-desktop-icons show-icons true
sleep 15
[[ -n $(icons_pid) ]] && echo ICONS-on-running
as_test gsettings get org.gnome.shell.extensions.xeeonos-desktop-icons dark-text-in-labels | sed s,^,ICONS-dark-labels-,
echo SHOW-DESKTOP
sleep 30
session_vars=$(runuser -u test -- env XDG_RUNTIME_DIR="/run/user/$uid" systemctl --user show-environment \
    | grep -E '^(DBUS_SESSION_BUS_ADDRESS|XDG_RUNTIME_DIR|WAYLAND_DISPLAY|XDG_DATA_DIRS|GIO_EXTRA_MODULES)=')
# (GIO_EXTRA_MODULES: the glass module, as in apps that GNOME starts.)
# Settings refuses to start outside GNOME, and the user manager does not carry this.
session_vars="$session_vars XDG_CURRENT_DESKTOP=GNOME"
# A window that does not touch the bar, opened on the empty desktop: the
# bar stays clear the whole time (on 26.12 testing it went black for a
# moment, while the new window waited for its first picture).
solid() { journalctl -b --no-pager -o cat _UID="$uid" | grep -c 'XeeonOS Shell: top bar solid'; }
before=$(solid)
runuser -u test -- env $session_vars gnome-control-center system >/tmp/settings-flash.log 2>&1 &
sleep 25
journalctl -b --no-pager -o cat _UID="$uid" | grep 'XeeonOS Shell: window glass of org.gnome.Settings frame' \
    | tail -1 | sed 's,^.*frame ,FLASH-settings frame ,'
test "$(solid)" = "$before" && echo FLASH-bar-stayed-clear
pkill -u test -x gnome-control-c || true
sleep 5
runuser -u test -- env $session_vars ptyxis --maximize -- sh -c 'xctl status; sleep 400' >/tmp/ptyxis.log 2>&1 &
sleep 20
echo SHOW-WINDOW
sleep 30
# Where the last menu of a kind was (journal of XeeonOS Shell), for the
# check of its corners in the screenshot <shot>: geom <shot> <class>.
geom() {
    journalctl -b --no-pager -o cat _UID="$uid" | grep 'XeeonOS Shell: menu at ' | grep -- "$2" \
        | tail -1 | sed "s,^.*menu at ,GEOM-$1 ,"
}
# Settings (a sidebar: glass behind it) over the maximized terminal (dark,
# where glass that spills out of the window's corners shows), for the
# corners of the window glass at every scale (Ivan's 4K at 150% showed the
# glass past the rounded top-left corner). GLASSWIN- lines: where XeeonOS
# Shell put the glass.
glass_window() { # <name>
    # A red wallpaper (so the glass, the blurred wallpaper, is red) and the
    # dark style; behind Settings a maximized terminal window of its own
    # (dark), which closes by itself when its command ends, after the shot
    # (Ptyxis stays running without windows). Red outside the window's
    # rounded corners = glass that spills out.
    printf '%s\n' '<svg xmlns="http://www.w3.org/2000/svg" width="64" height="64"><rect width="64" height="64" fill="#ff0000"/></svg>' \
        > /tmp/xeeonos-red.svg
    chmod 644 /tmp/xeeonos-red.svg
    local wall wall_dark
    wall=$(as_test gsettings get org.gnome.desktop.background picture-uri)
    wall_dark=$(as_test gsettings get org.gnome.desktop.background picture-uri-dark)
    as_test gsettings set org.gnome.desktop.background picture-uri file:///tmp/xeeonos-red.svg
    as_test gsettings set org.gnome.desktop.background picture-uri-dark file:///tmp/xeeonos-red.svg
    as_test gsettings set org.gnome.desktop.interface color-scheme prefer-dark
    runuser -u test -- env $session_vars ptyxis --new-window --maximize -- sleep 90 >>/tmp/ptyxis.log 2>&1 &
    sleep 15
    runuser -u test -- env $session_vars gnome-control-center system >>/tmp/settings-glass.log 2>&1 &
    sleep 25
    echo "SHOW-GLASSWIN-$1"
    sleep 25
    journalctl -b --no-pager -o cat _UID="$uid" | grep 'XeeonOS Shell: window glass of org.gnome.Settings frame' \
        | tail -1 | sed "s,^.*frame ,GLASSWIN-$1 frame ,"
    pkill -u test -x gnome-control-c || true
    as_test gsettings set org.gnome.desktop.background picture-uri "$wall"
    as_test gsettings set org.gnome.desktop.background picture-uri-dark "$wall_dark"
    as_test gsettings set org.gnome.desktop.interface color-scheme default
    sleep 5
}
# Two notifications of one app: GNOME stacks them, one behind the other,
# in the calendar's list (the one behind showed through on 26.12 testing).
# Sent as Settings, which is not running (as Ptyxis, the window in front,
# they did not stay in the list).
notify() {
    as_test gdbus call --session --dest org.freedesktop.Notifications \
        --object-path /org/freedesktop/Notifications \
        --method org.freedesktop.Notifications.Notify \
        "'XeeonOS CI'" 0 "''" "'$1'" "'$2'" "@as []" "{'desktop-entry': <'org.gnome.Settings'>}" -- -1 2>&1 \
        | sed s,^,NOTIFY-SENT-,
}
notify "First notification" "Behind the second one"
sleep 2
notify "Second notification" "In front of the first one"
# The menus over a window: blurred live, never see-through (Ivan's quick
# settings on 26.12 testing showed the window sharp through them).
echo SHOW-QS-window
sleep 35
geom qs-window quick-settings
echo SHOW-CAL-window
sleep 35
geom cal-window datemenu
glass_window 100
# The calendar opened while a banner is up and another app keeps updating
# its own (Ivan on 26.12 testing: a mail banner on the screen, Sharing
# receiving three files behind it, a click on the clock and the session
# restarted). The menu glass laid the stage out inside the calendar's
# repaint and St freed the buffer it was drawing into (SIGSEGV in
# cogl_buffer_unmap). The calendar is opened and closed a few times while
# the second notification changes every 0.3 s (urgent, with a progress
# value, as Sharing does); the same shell must still be running.
calnotify_pid=$(pgrep -u test -x gnome-shell | head -n 1)
# (Closed afterwards: the later calendar pictures keep their two.)
closenote() {
    as_test gdbus call --session --dest org.freedesktop.Notifications \
        --object-path /org/freedesktop/Notifications \
        --method org.freedesktop.Notifications.CloseNotification "$1" >/dev/null 2>&1 || true
}
banner_id=$(as_test gdbus call --session --dest org.freedesktop.Notifications \
    --object-path /org/freedesktop/Notifications \
    --method org.freedesktop.Notifications.Notify \
    "'XeeonOS CI'" 0 "''" "'Mail banner'" "'Stays up while the user is idle'" "@as []" \
    "{'desktop-entry': <'org.gnome.Settings'>}" -- -1 2>/dev/null | sed -n 's/^(uint32 \([0-9]*\),)$/\1/p')
(
    id=0
    for i in $(seq 1 120); do
        id=$(as_test gdbus call --session --dest org.freedesktop.Notifications \
            --object-path /org/freedesktop/Notifications \
            --method org.freedesktop.Notifications.Notify \
            "'XeeonOS CI'" "$id" "'emblem-shared-symbolic'" "'Receiving from phone'" "'File 1 of 3, $((i % 100))%'" \
            "@as []" "{'desktop-entry': <'org.gnome.Settings'>, 'urgency': <byte 2>, 'value': <int32 $((i % 100))>}" -- -1 2>/dev/null \
            | sed -n 's/^(uint32 \([0-9]*\),)$/\1/p')
        id=${id:-0}
        sleep 0.3
    done
    echo "$id" >/tmp/calnotify-id
) &
calnotify_loop=$!
sleep 3
echo SHOW-CALNOTIFY
sleep 30
wait "$calnotify_loop" 2>/dev/null || true
closenote "${banner_id:-0}"
closenote "$(cat /tmp/calnotify-id 2>/dev/null || echo 0)"
test -n "$calnotify_pid" && test "$(pgrep -u test -x gnome-shell | head -n 1)" = "$calnotify_pid" &&
    echo CALNOTIFY-shell-alive
journalctl -b --no-pager -o cat _UID="$uid" --since=-1min | grep -E 'Bail out|SIGSEGV|dumped core' \
    | tail -5 | cut -c1-300 | sed s,^,CALNOTIFY-LOG-,
# Switching workspace (to the empty one and back): the bar's veil slides
# with its workspace (journal line checked below).
echo SHOW-SWITCH
sleep 20
# One glass per dock, created once (PR #96 stacked ~200 over the dock):
# counted before the scale changes below, which make the docks again.
glasses=$(journalctl -b --no-pager -o cat _UID="$uid" | grep -c 'XeeonOS Shell: dock glass on')
# A user from before XeeonOS Desktop Icons (their own list of extensions,
# without it): at the next login it is turned on once, and stays off when
# the user turns it off (/usr/lib/xeeonos/default-extensions, run by
# xeeonos-desktop-files.service). Tried on a copy of the state, then put back.
# (After the glasses are counted: changing the list makes the dock again.)
defext_saved=$(as_test gsettings get org.gnome.shell enabled-extensions)
as_test gsettings set org.gnome.shell enabled-extensions "['xeeonos-shell@xeeonos.github.io', 'xeeonos-dock@xeeonos.github.io']"
as_test mv /home/test/.local/state/xeeonos/default-extensions /tmp/defext-state 2>/dev/null
as_test /usr/lib/xeeonos/default-extensions | sed s,^,DEFEXT-,
as_test gsettings get org.gnome.shell enabled-extensions | grep -q "desktop-icons@xeeonos.github.io" && echo DEFEXT-old-user-on
as_test gsettings set org.gnome.shell enabled-extensions "['xeeonos-shell@xeeonos.github.io', 'xeeonos-dock@xeeonos.github.io']"
as_test /usr/lib/xeeonos/default-extensions
as_test gsettings get org.gnome.shell enabled-extensions | grep -q "desktop-icons@xeeonos.github.io" || echo DEFEXT-turned-off-stays-off
as_test gsettings set org.gnome.shell enabled-extensions "$defext_saved"
sleep 10
# The same at 125% (Ivan's ThinkPad: fractional scale, where the quick
# settings were see-through).
gdctl() { runuser -u test -- env $session_vars gdctl "$@"; }
as_test gsettings set org.gnome.mutter experimental-features "['scale-monitor-framebuffer']"
connector=$(gdctl show 2>/dev/null | sed -n 's/^.*Monitor \([A-Za-z0-9-]*\).*$/\1/p' | head -1)
connector=${connector:-Virtual-1}
echo "SCALE-connector $connector"
gdctl set --logical-monitor --primary --monitor "$connector" --scale 1.25 2>&1 | sed s,^,SCALE-,
sleep 10
gdctl show 2>&1 | grep -i scale | sed s,^,SCALE-,
echo SHOW-QS-window125
sleep 35
geom qs-window125 quick-settings
echo SHOW-CAL-window125
sleep 35
geom cal-window125 datemenu
# And at 150% and 200% (Ivan: the corners at every scale), on a larger
# mode: 1280x800 has no 150% (GNOME wants whole logical pixels), and 200%
# needs at least 1600x960 (800x480 logical pixels). 1920x1200 has both
# (the VM's card has 16 MiB: nothing larger).
modes=$(gdctl show --modes 2>&1)
echo "$modes" | grep -oE '[0-9]+x[0-9]+@[0-9.]+' | sort -u | tr '\n' ' ' | sed s,^,SCALE-modes\ ,; echo
big=$(echo "$modes" | grep -oE '1920x1200@[0-9.]+' | head -1)
echo "SCALE-big-mode ${big:-none}"
scale() { # <scale>
    if [[ -n $big ]]; then
        gdctl set --logical-monitor --primary --monitor "$connector" --mode "$big" --scale "$1" 2>&1 | sed s,^,SCALE-,
    else
        gdctl set --logical-monitor --primary --monitor "$connector" --scale "$1" 2>&1 | sed s,^,SCALE-,
    fi
    sleep 15
    gdctl show 2>&1 | grep -i scale | sed s,^,SCALE-,
}
# Settings fits unmaximized at 125% only on the larger mode (1536x960
# logical pixels; at 200% it never does: it opens maximized, square).
scale 1.25
glass_window 125
scale 1.5
echo SHOW-QS-window150
sleep 45
geom qs-window150 quick-settings
echo SHOW-CAL-window150
sleep 45
geom cal-window150 datemenu
glass_window 150
scale 2
echo SHOW-QS-window200
sleep 45
geom qs-window200 quick-settings
echo SHOW-CAL-window200
sleep 45
geom cal-window200 datemenu
# From 125% back to 100% with the dock hidden behind a maximized window,
# then the window closed: the dock, made again for the new scale, slides
# in with its glass in step (DOCKSTEP- lines below; on #132 the dock was
# drawn 80 px high over a 64 px glass for one frame).
scale 1.25
runuser -u test -- env $session_vars ptyxis --new-window --maximize -- sleep 40 >>/tmp/ptyxis.log 2>&1 &
sleep 15
gdctl set --logical-monitor --primary --monitor "$connector" --scale 1 2>&1 | sed s,^,SCALE-,
sleep 10
gdctl show 2>&1 | grep -iE 'scale|current' | sed s,^,SCALE-back-,
sed s,^,PTYXIS-LOG-, /tmp/ptyxis.log | head -20
pkill -u test -x ptyxis || true
sleep 5
# The shell up close, in light and in dark: quick settings (Super+S), the
# calendar (Super+V), the app grid (Super+A) and a search. The keys are
# pressed from outside (boot-test.sh steps), on each SHOW- line.
for scheme in light dark; do
    if [[ $scheme = dark ]]; then
        as_test gsettings set org.gnome.desktop.interface color-scheme prefer-dark
        sleep 15
    fi
    for part in QS CAL GRID SEARCH; do
        echo "SHOW-$part-$scheme"
        sleep 35
        case $part in
            QS) geom "qs-$scheme" quick-settings ;;
            CAL) geom "cal-$scheme" datemenu ;;
        esac
    done
done
as_test gsettings set org.gnome.desktop.interface color-scheme default
# Settings (docs/settings.md) with a new version installed and waiting
# for the restart: its Updates page says so, and so does the icon in the
# top bar. Then its Extensions page and the Dock page (each asked of the
# running window, which shows it), and the Dock row gone while XeeonOS Dock
# is off: the window, still on the Dock page, moves to the next row.
sleep 10
echo 99.2.1 > /var/lib/xeeonos/update-installed
sleep 15
runuser -u test -- env $session_vars gnome-control-center system xeeonos-updates >/tmp/settings.log 2>&1 &
sleep 15
echo SHOW-SETTINGS-updates
sleep 25
settings_page() { # <args>: hands itself to the running window and ends
    timeout 20 runuser -u test -- env $session_vars gnome-control-center "$@" >>/tmp/settings.log 2>&1
    echo "SETTINGS-page-$1-exit-$?"
    sleep 10
}
# The Overview (first page): the same update with Restart Now, the state
# of the system in the words of the pages.
settings_page overview
echo SHOW-SETTINGS-overview
sleep 25
settings_page system xeeonos-extensions
echo SHOW-SETTINGS-extensions
sleep 25
settings_page desktop-icons
echo SHOW-SETTINGS-desktop
sleep 25
settings_page multitasking
echo SHOW-SETTINGS-multitasking
sleep 25
settings_page sound
echo SHOW-SETTINGS-sound
sleep 25
# The default terminal (docs/desktop.md): Apps > Default Apps with the
# Terminal row (Ptyxis, the only one installed); xdg-terminal-exec picks
# Ptyxis for the session.
settings_page applications default-apps
echo SHOW-SETTINGS-default-apps
sleep 25
runuser -u test -- env $session_vars xdg-terminal-exec --print-id 2>&1 | sed s,^,TERMINAL-default-,
test -s /usr/share/locale/it/LC_MESSAGES/xeeonos-settings.mo &&
    grep -q 'Apri nel terminale' /usr/share/locale/it/LC_MESSAGES/xeeonos-settings.mo && echo TERMINAL-IT-translated
as_test gsettings get io.github.xeeonos.desktop workspace-popup | sed s,^,WSPOPUP-default-,
# Privacy & Security: Disk Encryption, Firewall and the Browsers group with
# the switch for the browser connectors (extension flatpak), on.
settings_page privacy
echo SHOW-SETTINGS-privacy
sleep 25
# Firewall: the SSH server on (22, no close button), the port of Sharing
# (53317, no close button), one port opened by hand (8080, close button),
# and what the extensions printing and scanner open (local network only,
# no close button). Put back as it was afterwards.
xctl ssh-server on >/dev/null
xctl firewall allow 53317/tcp >/dev/null; xctl firewall allow 53317/udp >/dev/null
xctl firewall allow 8080/tcp >/dev/null
settings_page privacy xeeonos-firewall
echo SHOW-SETTINGS-firewall
sleep 25
xctl ssh-server off >/dev/null
for p in 53317/tcp 53317/udp 8080/tcp; do xctl firewall deny $p >/dev/null; done
# The proxy behind it, on the session bus of the user (started on demand):
# a helper registered for Chromium only is not found (it looks only in the
# Firefox folders of the home), the same one registered for Firefox is.
as_test mkdir -p /home/test/.mozilla/native-messaging-hosts /home/test/.config/chromium/NativeMessagingHosts
printf '{"name": "org.xeeonos.ci", "description": "CI", "path": "/bin/cat", "type": "stdio", "allowed_extensions": ["ci@xeeonos.org"]}' \
    | as_test tee /home/test/.config/chromium/NativeMessagingHosts/org.xeeonos.ci.json >/dev/null
nmp() {
    as_test gdbus call --session --dest org.freedesktop.NativeMessagingProxy --object-path /org/freedesktop/nativemessagingproxy \
        --method org.freedesktop.NativeMessagingProxy.GetManifest "$@" 2>&1
}
nmp org.xeeonos.ci chromium {} | sed s,^,NMP-chromium-,
as_test cp /home/test/.config/chromium/NativeMessagingHosts/org.xeeonos.ci.json /home/test/.mozilla/native-messaging-hosts/
nmp org.xeeonos.ci mozilla {} | sed s,^,NMP-mozilla-,
settings_page dock
echo SHOW-SETTINGS-dock
sleep 25
as_test gnome-extensions disable xeeonos-dock@xeeonos.github.io
sleep 10
echo SHOW-SETTINGS-nodock
sleep 25
as_test gnome-extensions enable xeeonos-dock@xeeonos.github.io
sleep 10
# Glass Effect (docs/desktop.md): Settings shows a sidebar, so the glass
# module in it recorded it (seen/) and XeeonOS Shell draws the blurred
# wallpaper behind its window (journal, LOOK- lines); its Glass Effect page
# lists it. High Contrast turns every part off (glass.conf for the apps,
# the Shell's "glass on: none"), and off again brings them back.
glassdir=/home/test/.config/xeeonos/glass
ls "$glassdir/seen" 2>/dev/null | sed s,^,GLASS-SEEN-,
sed s,^,GLASS-CONF-, "$glassdir/glass.conf"
settings_page background xeeonos-glass
echo SHOW-SETTINGS-glass
sleep 25
as_test gsettings set org.gnome.desktop.a11y.interface high-contrast true
sleep 5
grep '^Sidebars=' "$glassdir/glass.conf" | sed s,^,GLASS-HC-on-,
as_test gsettings set org.gnome.desktop.a11y.interface high-contrast false
sleep 5
grep '^Sidebars=' "$glassdir/glass.conf" | sed s,^,GLASS-HC-off-,
# For the log: what GNOME Shell and the extensions did around High Contrast
# (state of XeeonOS Shell, shell processes, the journal of the last minutes).
for uuid in xeeonos-shell@xeeonos.github.io desktop-icons@xeeonos.github.io; do
    as_test env LC_ALL=C.UTF-8 LANGUAGE=C gnome-extensions info "$uuid" | sed -n "s/^ *State: */HCDIAG-$uuid-/p"
done
pgrep -u test -l -x gnome-shell | sed s,^,HCDIAG-shell-,
journalctl -b --no-pager -o short-monotonic --since=-4min | grep -E 'gnome-shell|XeeonOS|JS |adw-ding|DesktopIcons|systemd-coredump' \
    | tail -80 | cut -c1-300 | sed s,^,HCDIAG-,
# Flatpak apps load the same module (global override, a copy in /var).
if test -x /usr/bin/flatpak; then
    flatpak override --system --show | grep -E '^GIO_EXTRA_MODULES=|xeeonos' | sed s,^,GLASS-FLATPAK-,
    test "$(sha256sum < /usr/lib/xeeonos/gio-modules/libxeeonos-glass.so)" = \
        "$(sha256sum < /var/lib/xeeonos/gio-modules/libxeeonos-glass.so)" && echo GLASS-FLATPAK-module-copied
fi
sed s,^,SETTINGS-LOG-, /tmp/settings.log | head -20
pkill -u test -x gnome-control-c || true
rm -f /var/lib/xeeonos/update-installed
sleep 5
# A window opened again, now that Settings is already known (seen/):
# glass behind it at once, without turning the glass off and on (a new
# window has no application id yet when GNOME creates it; on a real
# login every app is already known, and its windows got no glass).
behind() {
    journalctl -b --no-pager -o cat _UID="$uid" | grep -c 'XeeonOS Shell: window glass behind org.gnome.Settings'
}
before=$(behind)
runuser -u test -- env $session_vars gnome-control-center >>/tmp/settings.log 2>&1 &
sleep 15
test "$(behind)" -gt "$before" && echo GLASS-REOPEN-glass
pkill -u test -x gnome-control-c || true
sleep 5
# Files opened on its Trash and closed, with the glass on (26.12
# testing.481 crashed the whole session there): Files stays running after
# its last window, its glass module writes "none" for the sidebar, and
# XeeonOS Shell read it again for the window still on the screen for its
# close animation, which has no monitor any more (mutter aborts on its work
# area). The same shell must still be running afterwards.
shell_pid=$(pgrep -u test -x gnome-shell | head -n 1)
# Started as a service first, as GNOME does (D-Bus activation): only then
# does Files outlive its window (started directly, it quit with it, and its
# module never wrote "none").
runuser -u test -- env $session_vars nautilus --gapplication-service >/tmp/nautilus.log 2>&1 &
sleep 10
runuser -u test -- env $session_vars nautilus --new-window trash:/// >>/tmp/nautilus.log 2>&1 &
sleep 25
journalctl -b --no-pager -o cat _UID="$uid" | grep -q 'XeeonOS Shell: window glass behind org.gnome.Nautilus' &&
    echo TRASH-glass
sed s,^,TRASH-sidebar-, "$glassdir/sidebar/org.gnome.Nautilus" 2>/dev/null
# "Open in Terminal" (desktop/files-terminal): Files loaded the extension.
files_pid=$(pgrep -u test -x nautilus | head -n 1)
test -n "$files_pid" && grep -q libxeeonos-files-terminal.so "/proc/$files_pid/maps" && echo FILES-TERMINAL-loaded
# Ctrl+W: closes the only tab, and so the window, not the application.
as_test gdbus call --session --dest org.gnome.Nautilus --object-path /org/gnome/Nautilus/window/1 \
    --method org.gtk.Actions.Activate close-current-view '[]' '{}' 2>&1 | sed s,^,TRASH-close-,
sleep 15
# (For the log only: as a service Files quits by itself after ~10 s
# without windows. That it was still there when its window closed shows in
# TRASH-sidebar-none: the module wrote it.)
pgrep -u test -x nautilus >/dev/null && echo TRASH-files-still-running
sed s,^,TRASH-sidebar-after-, "$glassdir/sidebar/org.gnome.Nautilus" 2>/dev/null
grep -q '^none' "$glassdir/sidebar/org.gnome.Nautilus" 2>/dev/null && echo TRASH-sidebar-none
journalctl -b --no-pager -o cat _UID="$uid" | grep -q 'XeeonOS Shell: window glass of org.gnome.Nautilus closing' &&
    echo TRASH-glass-closing
test -n "$shell_pid" && test "$(pgrep -u test -x gnome-shell | head -n 1)" = "$shell_pid" && echo TRASH-shell-alive
journalctl -b --no-pager -o cat _UID="$uid" | grep -q 'Bail out!' || echo TRASH-no-abort
journalctl -b --no-pager -o cat _UID="$uid" | grep -E 'Bail out|assertion|XeeonOS Shell: window glass.*Nautilus' \
    | tail -10 | cut -c1-300 | sed s,^,TRASH-LOG-,
sed s,^,TRASH-NAUTILUS-, /tmp/nautilus.log | head -10
pkill -u test -x nautilus || true
sleep 5
# The right-click menu of an empty folder background in Files, for the eye:
# "Open in Terminal" above Properties (Shift+F10 opens it).
runuser -u test -- env $session_vars nautilus --new-window ~test >/tmp/nautilus-menu.log 2>&1 &
sleep 20
echo SHOW-FILES-open
sleep 8
echo SHOW-FILES-menu
sleep 15
pkill -u test -x nautilus || true
sleep 5
# GTK 3 applications (desktop/gtk3): the theme follows the accent colour and
# dark mode, GTK 3 finds it and its colours, a theme of the user's stays;
# Disks (GTK 3) in both modes, for the eye.
gtk3() { # <name>: the theme's name, and its colours as GTK 3 sees them
    as_test gsettings get org.gnome.desktop.interface gtk-theme | sed "s,^,GTK3-$1-,"
    runuser -u test -- env $session_vars gjs -c 'imports.gi.versions.Gtk = "3.0";
        const Gtk = imports.gi.Gtk;
        Gtk.init(null);
        const style = new Gtk.Window().get_style_context();
        print(["window_bg_color", "accent_bg_color"].map(n => style.lookup_color(n)[1].to_string()).join(" "));' \
        2>/tmp/gtk3.log | sed "s,^,GTK3-$1-colours ,"
    sed "s,^,GTK3-LOG-," /tmp/gtk3.log | tail -5
}
gtk3 light
runuser -u test -- env $session_vars gnome-disks >/tmp/disks.log 2>&1 &
sleep 15
echo SHOW-GTK3-light
sleep 25
as_test gsettings set org.gnome.desktop.interface color-scheme prefer-dark
as_test gsettings set org.gnome.desktop.interface accent-color teal
sleep 5
gtk3 dark
echo SHOW-GTK3-dark
sleep 25
pkill -u test -x gnome-disks || true
as_test gsettings set org.gnome.desktop.interface gtk-theme Adwaita
as_test gsettings reset org.gnome.desktop.interface color-scheme
sleep 3
as_test gsettings get org.gnome.desktop.interface gtk-theme | sed s,^,GTK3-user-,
as_test gsettings reset org.gnome.desktop.interface gtk-theme
as_test gsettings reset org.gnome.desktop.interface accent-color
sleep 3
if test -x /usr/bin/flatpak; then
    flatpak override --system --show | grep -E '^GTK_DATA_PREFIX=' | sed s,^,GTK3-FLATPAK-,
    test -s /var/lib/xeeonos/gtk3/share/themes/XeeonOS-slate-dark/gtk-3.0/gtk.css && echo GTK3-FLATPAK-copied
fi
# Both default wallpapers ("Colline") are dark, so the top bar never turns
# light with them: a pale wallpaper for a moment, in the light style, so
# the light bar (light veil, dark text) is still exercised.
printf '%s\n' '<svg xmlns="http://www.w3.org/2000/svg" width="64" height="64"><rect width="64" height="64" fill="#e8eef5"/></svg>' \
    > /tmp/xeeonos-pale.svg
chmod 644 /tmp/xeeonos-pale.svg
pale_saved=$(as_test gsettings get org.gnome.desktop.background picture-uri)
as_test gsettings set org.gnome.desktop.background picture-uri file:///tmp/xeeonos-pale.svg
sleep 8
echo SHOW-PALE-bar
sleep 20
as_test gsettings set org.gnome.desktop.background picture-uri "$pale_saved"
sleep 5
# What XeeonOS Shell did with the top bar and the dock meanwhile.
journalctl -b --no-pager -o cat _UID="$uid" | grep -E 'XeeonOS Shell: (top bar|dock glass|bar veil|look|menu|overview glass|no small|glass on|window glass|icon labels)' \
    | uniq | sed s,^,LOOK-,
echo "LOOK-GLASSES-$glasses"
# The bar's black part and the dock slid with the workspaces (SHOW-SWITCH).
journalctl -b --no-pager -o cat _UID="$uid" | grep -E 'XeeonOS (Shell: bar strips|Dock: followed)' | head -5 | sed s,^,SWITCH-,
# The bar changed and the dock went with the overview, opened and closed (SHOW- steps above).
journalctl -b --no-pager -o cat _UID="$uid" | grep -E 'XeeonOS (Shell: bar (clear|fades) with|Dock: followed the overview)' | head -6 | sed s,^,OVERVIEW-,
# Any window that covers the dock keeps it hidden, not only the one in front.
as_test gsettings get org.gnome.shell.extensions.xeeonos-dock intellihide-mode | sed s,^,DOCK-hides-for-,
journalctl -b --no-pager -o cat _UID="$uid" | grep -E 'JS ERROR|JS WARNING|Gjs-WARNING|Exception' \
    | tail -30 | cut -c1-300 | sed s,^,JSERR-,
as_test gsettings get org.gnome.desktop.interface font-name | sed s,^,FONT-,
as_test gsettings get org.gnome.desktop.interface monospace-font-name | sed s,^,MONOFONT-,
fc-list : family | grep -qx 'IBM Plex Sans' && echo FONT-IBMPlexSans-installed
fc-list : family | grep -qx 'JetBrains Mono' && echo FONT-JetBrainsMono-installed
runuser -u test -- env DBUS_SESSION_BUS_ADDRESS="unix:path=/run/user/$uid/bus" \
    gsettings get org.gnome.desktop.input-sources sources | sed s,^,SOURCES-,
if test -S "/run/user/$uid/pipewire-0"; then echo SOUND-ready; fi
runuser -u test -- env DBUS_SESSION_BUS_ADDRESS="unix:path=/run/user/$uid/bus" \
    gsettings get org.gnome.desktop.wm.preferences button-layout | sed s,^,BUTTONS-,
# The applications of the included extensions start (their settings are
# compiled with the system's at boot, GSETTINGS_SCHEMA_DIR): still running
# after 20 seconds (124: stopped by timeout) or handed to the instance
# already running (0).
session_env=$(runuser -u test -- env XDG_RUNTIME_DIR="/run/user/$uid" \
    systemctl --user show-environment)
echo "$session_env" | grep -E '^(GSETTINGS_SCHEMA_DIR|GIO_EXTRA_MODULES)=' | sed s,^,ENV-,
for app in gnome-software simple-scan gnome-control-center; do
    runuser -u test -- env $(echo "$session_env" | grep -E \
        '^(DBUS_SESSION_BUS_ADDRESS|XDG_RUNTIME_DIR|WAYLAND_DISPLAY|GSETTINGS_SCHEMA_DIR|XDG_DATA_DIRS)=') XDG_CURRENT_DESKTOP=GNOME \
        timeout 20 "$app" >/tmp/$app.log 2>&1
    rc=$?
    if test $rc = 124 || test $rc = 0; then
        echo "APP-$app-starts"
    else
        echo "APP-$app-failed $rc"
        sed "s,^,DIAG-$app: ," /tmp/$app.log | tail -20
    fi
done
# The system's fonts are cached in /usr (made in the build): the session
# and its apps found no font folder to scan again, so nothing of the
# system's fonts landed in the user's or the system's writable cache.
echo "FONTCACHE-usr-$(ls /usr/lib/fontconfig/cache | wc -l)"
echo "FONTCACHE-rebuilt-$(ls /var/cache/fontconfig "/home/test/.cache/fontconfig" 2>/dev/null | grep -c 'cache-')"
# The dock's glass kept in step with the dock in every frame, also while
# the dock grew and shrank for the windows of the applications above.
echo "DOCKSTEP-out-$(journalctl -b --no-pager -o cat _UID="$uid" | grep -c 'XeeonOS Shell: dock glass out of step')"
# With the time, and the glass's own lines around it, to tell which step it was.
journalctl -b --no-pager -o short-monotonic | grep -E 'XeeonOS Shell: dock glass|SHOW-' |
    grep -B8 -A2 'out of step' | head -40 | sed s,^,DOCKSTEP-LOG-,
echo "DOCKSTEP-sizes-$(journalctl -b --no-pager -o cat _UID="$uid" | grep -oE 'XeeonOS Shell: dock glass shown [0-9]+x' | sort -u | wc -l)"
# The XeeonOS pages of Settings (docs/settings.md):
# - their translations, in every language of the setup (with the
#   assistant's), and their icons;
# - the password for xctl (pkexec, polkit action io.github.xeeonos.xctl);
# - the notifications, shown as Settings (xeeonos-update-notifier, started
#   by its path unit whenever xctl writes a state file): new builds of
#   system extensions, a new version before them, extensions waiting for a
#   restart before that, and a new version installed (waiting for a
#   restart) before all;
# - the list of extensions for the Extensions page (xctl extensions list
#   --json);
# - polkit always asks for the password of an administrator (and keeps
#   it for a while), checked for the session's GNOME Shell;
# - the update services write the status file (here from a source that
#   does not exist: they fail and say why);
# - the check interval (xctl update --set-check-interval, as the Updates
#   page runs it).
grep -q 'XeeonOS è aggiornato' /usr/share/locale/it/LC_MESSAGES/xeeonos-settings.mo && echo SETTINGS-IT-translated
missing=0
for lang in it de fr es pt_BR; do
    for domain in xeeonos-settings xeeonos-assistant; do
        test -s "/usr/share/locale/$lang/LC_MESSAGES/$domain.mo" || { echo "SETTINGS-MISSING-$lang-$domain"; missing=1; }
    done
done
[[ $missing == 0 ]] && echo SETTINGS-LANGUAGES-checked
grep -q 'XeeonOS ist auf dem neuesten Stand' /usr/share/locale/de/LC_MESSAGES/xeeonos-settings.mo && echo SETTINGS-DE-translated
test -f /usr/share/xeeonos-settings/icons/xeeonos-up-to-date-symbolic.svg && echo SETTINGS-icon-up-to-date
pkaction --action-id io.github.xeeonos.xctl --verbose 2>&1 | grep -q 'implicit active: *auth_admin_keep' && echo SETTINGS-xctl-action
test -e /usr/bin/xeeonos-control-panel || echo SETTINGS-old-app-gone
# Built without parental controls: with them, Settings > Applications shows
# only an error page unless malcontent is installed (and it needs flatpak).
grep -qa libmalcontent /usr/bin/gnome-control-center || echo SETTINGS-no-parental-controls
runuser -u test -- env XDG_RUNTIME_DIR="/run/user/$uid" \
    systemctl --user is-active xeeonos-update-notify.path | sed s,^,NOTIFY-,
notified=/home/test/.local/share/xeeonos/update-notified
notify_step() { # <file> <text>: what xctl writes; the notifier follows
    mkdir -p "$(dirname "$1")"
    echo "$2" > "$1"
    sleep 5
    sed s,^,NOTIFIED-, "$notified"
}
rm -f /var/lib/xeeonos/update-available
notify_step /var/lib/xeeonos/extensions-update-available 'rocm newer build'
notify_step /var/lib/xeeonos/update-available 99.1.1
notify_step /run/xeeonos/extensions-restart rocm
notify_step /var/lib/xeeonos/update-installed 99.2.1
journalctl -b --no-pager -o cat _UID="$uid" | grep xeeonos-update-notifier | tail -5 | sed s,^,NOTIFY-LOG-,
rm -f /var/lib/xeeonos/update-available /var/lib/xeeonos/extensions-update-available \
    /var/lib/xeeonos/update-installed /run/xeeonos/extensions-restart
# (As the app asks: also looking for published ones, which prints what it
# downloads before the JSON line.)
runuser -u test -- xctl extensions list --json > /tmp/ext.json 2>&1
python3 -c 'import json; d=json.loads([l for l in open("/tmp/ext.json") if l.startswith("{")][-1]); print("EXTJSON-" + " ".join(sorted(e["name"] + ":" + e["title"] for e in d["installed"])))' \
    || sed s,^,EXTJSON-ERROR-, /tmp/ext.json
pkcheck --action-id org.freedesktop.systemd1.manage-units \
    --process "$(pgrep -u test -x gnome-shell | head -n 1)" \
    --detail unit xeeonos-update.service --detail verb start > /tmp/pkcheck.out 2>&1
echo "POLKIT-exit-$?"
# (What polkit answered, for the log: pkcheck does not always print the
# details, such as polkit.retains_authorization_after_challenge.)
sed s,^,POLKIT-OUT-, /tmp/pkcheck.out
# Restarting into Recovery: no password for an administrator at the
# computer (Recovery asks for it itself); exit 0 = allowed at once.
pkcheck --action-id org.freedesktop.systemd1.manage-units \
    --process "$(pgrep -u test -x gnome-shell | head -n 1)" \
    --detail unit xeeonos-restart-recovery.service --detail verb start > /tmp/pkcheck.out 2>&1
echo "POLKIT-recovery-exit-$?"
for unit in xeeonos-update xeeonos-update-extensions; do
    mkdir -p /run/systemd/system/$unit.service.d
done
printf '[Service]\nExecStart=\nExecStart=/usr/bin/xctl update --from /nonexistent\n' \
    > /run/systemd/system/xeeonos-update.service.d/test.conf
printf '[Service]\nExecStart=\nExecStart=/usr/bin/xctl update --extensions --from /nonexistent\n' \
    > /run/systemd/system/xeeonos-update-extensions.service.d/test.conf
systemctl daemon-reload
systemctl start xeeonos-update.service
sed s,^,UPDSTATUS-, /run/xeeonos-update/status
systemctl start xeeonos-update-extensions.service
sed s,^,EXTSTATUS-, /run/xeeonos-update/status
# Turning an extension on from the app (its unit, through polkit for the
# app): one that does not exist ends with its reason in the status file.
systemctl start xeeonos-extension-enable@ci-none.service
sed s,^,EXTUNIT-, /run/xeeonos-extension/status
timer=xeeonos-update-check.timer
dropin=/etc/systemd/system/$timer.d/xeeonos-interval.conf
xctl update --set-check-interval 6h
grep -q '^OnUnitActiveSec=6h$' $dropin && echo INTERVAL-6h-$(systemctl is-enabled $timer)
xctl update --set-check-interval off
echo INTERVAL-off-$(systemctl is-enabled $timer)
xctl update --set-check-interval 1d
test -e $dropin || echo INTERVAL-1d-$(systemctl is-enabled $timer)
# The GNOME services and helpers of the module are there (also Users and
# Online Accounts of Settings: accountsservice, gnome-online-accounts; the
# data of Contacts and Calendar: evolution-data-server).
missing=""
for f in /usr/bin/gnome-disks /usr/lib/fprintd /usr/bin/boltctl \
    /usr/bin/monitor-sensor /usr/lib/gvfsd-mtp /usr/lib/gvfsd-gphoto2 \
    /usr/lib/gvfsd-afc /usr/lib/gvfsd-smb /usr/lib/gvfsd-nfs \
    /usr/lib/bluetooth/obexd /usr/lib/NetworkManager/VPN/nm-openvpn-service.name \
    /usr/bin/xdg-open /usr/bin/glxinfo /usr/bin/vulkaninfo \
    /usr/lib/accounts-daemon /usr/lib/goa-daemon \
    /usr/lib/evolution-source-registry /usr/lib/evolution-addressbook-factory \
    /usr/lib/evolution-calendar-factory; do
    test -e "$f" || missing="$missing $f"
done
echo "GNOME-missing:${missing:- none}"
systemctl is-active switcheroo-control.service | sed s,^,SWITCHEROO-,
# The system's own partitions are not shown as disks (Files, through UDisks).
for d in /dev/mapper/root /dev/mapper/usr /dev/disk/by-partlabel/xeeonos-root; do
    udevadm info -q property "$d" | grep -q '^UDISKS_IGNORE=1' && echo "HIDDEN-$(basename "$d")"
done
# Nor are the images of the system extensions (loop devices).
extensions=0 shown=""
for l in /sys/block/loop*; do
    backing=$(cat "$l/loop/backing_file" 2>/dev/null) || continue
    case $backing in
        /usr/lib/xeeonos/extensions/* | /var/lib/xeeonos/extensions/* | /run/extensions/* | *.xext) ;;
        *) continue ;;
    esac
    extensions=$((extensions + 1))
    udevadm info -q property "/dev/${l##*/}" | grep -q '^UDISKS_IGNORE=1' || shown="$shown ${l##*/}:$backing"
done
echo "EXT-LOOPS-$extensions shown:${shown:- none}"
# The XeeonOS logo on the login screen (not Arch's); "Log Out" with a single user.
# (The file must exist too.)
runuser -u test -- env DBUS_SESSION_BUS_ADDRESS="unix:path=/run/user/$uid/bus" \
    gsettings get org.gnome.login-screen logo | sed s,^,LOGO-,
test -s /usr/share/pixmaps/xeeonos-logo-light.svg && echo LOGO-FILE-OK
runuser -u test -- env DBUS_SESSION_BUS_ADDRESS="unix:path=/run/user/$uid/bus" \
    gsettings get org.gnome.shell always-show-log-out | sed s,^,LOGOUT-,
SCRIPT
rm -f out/screen-*.ppm
rc=0
TIMEOUT=3000 tools/boot-test.sh \
    --setup out/setup.txt \
    --wait "SHOW-GREETER" 20 \
    --shot "SHOW-GREETER" out/screen-greeter.ppm \
    --keys "SHOW-PASSWORD" "ret" --wait "SHOW-PASSWORD" 6 \
    --keys "SHOW-PASSWORD" "x x x x x x x x" --wait "SHOW-PASSWORD" 2 \
    --shot "SHOW-PASSWORD" out/screen-password.ppm --keys "SHOW-PASSWORD" "esc" \
    --wait "SHOW-DESKTOP" 20 \
    --shot "SHOW-DESKTOP" out/screen-desktop.ppm \
    --wait "SHOW-WINDOW" 15 \
    --shot "SHOW-WINDOW" out/screen-window.ppm \
    --keys "SHOW-QS-window" "meta_l-s" --wait "SHOW-QS-window" 8 \
    --shot "SHOW-QS-window" out/screen-qs-window.ppm --keys "SHOW-QS-window" "esc" \
    --keys "SHOW-CAL-window" "meta_l-v" --wait "SHOW-CAL-window" 8 \
    --shot "SHOW-CAL-window" out/screen-cal-window.ppm --keys "SHOW-CAL-window" "esc" \
    --wait "SHOW-GLASSWIN-100" 12 --shot "SHOW-GLASSWIN-100" out/screen-glasswin-100.ppm \
    --keys "SHOW-CALNOTIFY" "meta_l-v" --wait "SHOW-CALNOTIFY" 4 --keys "SHOW-CALNOTIFY" "esc" \
    --wait "SHOW-CALNOTIFY" 2 --keys "SHOW-CALNOTIFY" "meta_l-v" --wait "SHOW-CALNOTIFY" 4 \
    --keys "SHOW-CALNOTIFY" "esc" --wait "SHOW-CALNOTIFY" 2 --keys "SHOW-CALNOTIFY" "meta_l-v" \
    --wait "SHOW-CALNOTIFY" 4 --shot "SHOW-CALNOTIFY" out/screen-calnotify.ppm --keys "SHOW-CALNOTIFY" "esc" \
    --keys "SHOW-SWITCH" "meta_l-pgdn" --wait "SHOW-SWITCH" 5 \
    --keys "SHOW-SWITCH" "meta_l-pgup" \
    --keys "SHOW-QS-window125" "meta_l-s" --wait "SHOW-QS-window125" 8 \
    --shot "SHOW-QS-window125" out/screen-qs-window125.ppm --keys "SHOW-QS-window125" "esc" \
    --keys "SHOW-CAL-window125" "meta_l-v" --wait "SHOW-CAL-window125" 8 \
    --shot "SHOW-CAL-window125" out/screen-cal-window125.ppm --keys "SHOW-CAL-window125" "esc" \
    --wait "SHOW-GLASSWIN-125" 12 --shot "SHOW-GLASSWIN-125" out/screen-glasswin-125.ppm \
    --keys "SHOW-QS-window150" "meta_l-s" --wait "SHOW-QS-window150" 12 \
    --shot "SHOW-QS-window150" out/screen-qs-window150.ppm --keys "SHOW-QS-window150" "esc" \
    --keys "SHOW-CAL-window150" "meta_l-v" --wait "SHOW-CAL-window150" 12 \
    --shot "SHOW-CAL-window150" out/screen-cal-window150.ppm --keys "SHOW-CAL-window150" "esc" \
    --wait "SHOW-GLASSWIN-150" 12 --shot "SHOW-GLASSWIN-150" out/screen-glasswin-150.ppm \
    --keys "SHOW-QS-window200" "meta_l-s" --wait "SHOW-QS-window200" 12 \
    --shot "SHOW-QS-window200" out/screen-qs-window200.ppm --keys "SHOW-QS-window200" "esc" \
    --keys "SHOW-CAL-window200" "meta_l-v" --wait "SHOW-CAL-window200" 12 \
    --shot "SHOW-CAL-window200" out/screen-cal-window200.ppm --keys "SHOW-CAL-window200" "esc" \
    --keys "SHOW-QS-light" "meta_l-s" --wait "SHOW-QS-light" 8 \
    --shot "SHOW-QS-light" out/screen-qs-light.ppm --keys "SHOW-QS-light" "esc" \
    --keys "SHOW-CAL-light" "meta_l-v" --wait "SHOW-CAL-light" 8 \
    --shot "SHOW-CAL-light" out/screen-cal-light.ppm --keys "SHOW-CAL-light" "esc" \
    --keys "SHOW-GRID-light" "meta_l-a" --wait "SHOW-GRID-light" 10 \
    --shot "SHOW-GRID-light" out/screen-grid-light.ppm --keys "SHOW-GRID-light" "esc esc" \
    --keys "SHOW-SEARCH-light" "meta_l" --wait "SHOW-SEARCH-light" 5 \
    --keys "SHOW-SEARCH-light" "f i" --wait "SHOW-SEARCH-light" 8 \
    --shot "SHOW-SEARCH-light" out/screen-search-light.ppm --keys "SHOW-SEARCH-light" "esc esc esc" \
    --keys "SHOW-QS-dark" "meta_l-s" --wait "SHOW-QS-dark" 8 \
    --shot "SHOW-QS-dark" out/screen-qs-dark.ppm --keys "SHOW-QS-dark" "esc" \
    --keys "SHOW-CAL-dark" "meta_l-v" --wait "SHOW-CAL-dark" 8 \
    --shot "SHOW-CAL-dark" out/screen-cal-dark.ppm --keys "SHOW-CAL-dark" "esc" \
    --keys "SHOW-GRID-dark" "meta_l-a" --wait "SHOW-GRID-dark" 10 \
    --shot "SHOW-GRID-dark" out/screen-grid-dark.ppm --keys "SHOW-GRID-dark" "esc esc" \
    --keys "SHOW-SEARCH-dark" "meta_l" --wait "SHOW-SEARCH-dark" 5 \
    --keys "SHOW-SEARCH-dark" "f i" --wait "SHOW-SEARCH-dark" 8 \
    --shot "SHOW-SEARCH-dark" out/screen-search-dark.ppm --keys "SHOW-SEARCH-dark" "esc esc esc" \
    --wait "SHOW-SETTINGS-updates" 12 \
    --shot "SHOW-SETTINGS-updates" out/screen-settings-updates.ppm \
    --wait "SHOW-SETTINGS-overview" 12 \
    --shot "SHOW-SETTINGS-overview" out/screen-settings-overview.ppm \
    --wait "SHOW-SETTINGS-extensions" 12 \
    --shot "SHOW-SETTINGS-extensions" out/screen-settings-extensions.ppm \
    --wait "SHOW-SETTINGS-desktop" 12 \
    --shot "SHOW-SETTINGS-desktop" out/screen-settings-desktop.ppm \
    --wait "SHOW-SETTINGS-multitasking" 12 \
    --shot "SHOW-SETTINGS-multitasking" out/screen-settings-multitasking.ppm \
    --wait "SHOW-SETTINGS-sound" 12 \
    --shot "SHOW-SETTINGS-sound" out/screen-settings-sound.ppm \
    --wait "SHOW-SETTINGS-default-apps" 12 \
    --shot "SHOW-SETTINGS-default-apps" out/screen-settings-default-apps.ppm \
    --wait "SHOW-SETTINGS-privacy" 12 \
    --shot "SHOW-SETTINGS-privacy" out/screen-settings-privacy.ppm \
    --wait "SHOW-SETTINGS-firewall" 12 \
    --shot "SHOW-SETTINGS-firewall" out/screen-settings-firewall.ppm \
    --wait "SHOW-SETTINGS-dock" 12 \
    --shot "SHOW-SETTINGS-dock" out/screen-settings-dock.ppm \
    --wait "SHOW-SETTINGS-nodock" 12 \
    --shot "SHOW-SETTINGS-nodock" out/screen-settings-nodock.ppm \
    --wait "SHOW-SETTINGS-glass" 12 \
    --shot "SHOW-SETTINGS-glass" out/screen-settings-glass.ppm \
    --wait "SHOW-FILES-open" 12 --keys "SHOW-FILES-open" "shift-f10" \
    --shot "SHOW-FILES-menu" out/screen-files-menu.ppm --keys "SHOW-FILES-menu" "esc" \
    --wait "SHOW-GTK3-light" 12 \
    --shot "SHOW-GTK3-light" out/screen-gtk3-light.ppm \
    --wait "SHOW-GTK3-dark" 12 \
    --shot "SHOW-GTK3-dark" out/screen-gtk3-dark.ppm \
    --wait "SHOW-PALE-bar" 12 \
    --shot "SHOW-PALE-bar" out/screen-pale-bar.ppm \
    --credential desktop-test=out/desktop-test.sh \
    --run "/bin/sh /run/credentials/@system/desktop-test" \
    --expect "GREETER-[0-9]+ gnome-shell" \
    --expect "GDM-active" \
    --expect "BOOTCHECK-The desktop is up \(session [0-9a-z]+, greeter, user gdm-greeter" \
    --expect "BOOTCHECK-required" \
    --expect "GFX-Graphics: [0-9a-f:.]+ bochs[-_]drm \(card[0-9]+\), ready" \
    --expect "GDM-AFTER-GRAPHICS" \
    --expect "KB-.*X11 Layout: it" \
    --expect "DESKTOP-[0-9]+ gnome-shell" \
    --expect "SOURCES-.*'xkb', 'it'" \
    --expect "SOUND-ready" \
    --expect "BUTTONS-'appmenu:minimize,maximize,close'" \
    --expect "ENV-GSETTINGS_SCHEMA_DIR=/run/xeeonos/gsettings" \
    --expect "ENV-GIO_EXTRA_MODULES=/usr/lib/xeeonos/gio-modules" \
    --expect "GLASS-SEEN-org.gnome.Settings" \
    --expect "GLASS-CONF-Sidebars=true" \
    --expect "SETTINGS-page-background-exit-0" \
    --expect "GLASS-HC-on-Sidebars=false" \
    --expect "GLASS-HC-off-Sidebars=true" \
    --expect "GLASS-REOPEN-glass" \
    --expect "TRASH-glass" \
    --expect "TRASH-sidebar-none" \
    --expect "TRASH-glass-closing" \
    --expect "TRASH-shell-alive" \
    --expect "CALNOTIFY-shell-alive" \
    --expect "TRASH-no-abort" \
    --expect "FILES-TERMINAL-loaded" \
    --expect "TERMINAL-default-org.gnome.Ptyxis.desktop" \
    --expect "TERMINAL-IT-translated" \
    --expect "SETTINGS-page-applications-exit-0" \
    --expect "GTK3-light-'XeeonOS-slate'" \
    --expect "GTK3-light-colours rgb\(250,250,250\) rgb\(111,131,150\)" \
    --expect "GTK3-dark-'XeeonOS-teal-dark'" \
    --expect "GTK3-dark-colours rgb\(30,30,33\) rgb\(33,144,164\)" \
    --expect "GTK3-user-'Adwaita'" \
    --expect "GTK3-FLATPAK-GTK_DATA_PREFIX=/var/lib/xeeonos/gtk3" \
    --expect "GTK3-FLATPAK-copied" \
    --expect "WSPOPUP-default-false" \
    --expect "NMP-chromium-.*Could not find native messaging host" \
    --expect "NMP-mozilla-.*org.xeeonos.ci.*/bin/cat" \
    --expect "GLASS-FLATPAK-GIO_EXTRA_MODULES=/var/lib/xeeonos/gio-modules" \
    --expect "GLASS-FLATPAK-module-copied" \
    --expect "LOOK-XeeonOS Shell: glass on: top-bar dock menus overview sidebars" \
    --expect "LOOK-XeeonOS Shell: glass on: none" \
    --expect "LOOK-XeeonOS Shell: window glass behind org.gnome.Settings" \
    --expect "LOOK-XeeonOS Shell: window glass under the sidebar of org.gnome.Settings" \
    --expect "LOOK-XeeonOS Shell: window glass under the sidebar of org.gnome.DiskUtility" \
    --expect "APP-gnome-software-starts" \
    --expect "FONTCACHE-usr-[1-9]" \
    --expect "FONTCACHE-rebuilt-0" \
    --expect "APP-simple-scan-starts" \
    --expect "APP-gnome-control-center-starts" \
    --expect "SETTINGS-icon-up-to-date" \
    --expect "SETTINGS-LANGUAGES-checked" \
    --expect "SETTINGS-DE-translated" \
    --expect "SETTINGS-IT-translated" \
    --expect "SETTINGS-xctl-action" \
    --expect "SETTINGS-old-app-gone" \
    --expect "SETTINGS-no-parental-controls" \
    --expect "SETTINGS-page-system-exit-0" \
    --expect "SETTINGS-page-desktop-icons-exit-0" \
    --expect "SETTINGS-page-dock-exit-0" \
    --expect "NOTIFY-active" \
    --expect "NOTIFIED-extensions rocm newer build" \
    --expect "NOTIFIED-system 99.1.1" \
    --expect "NOTIFIED-restart rocm" \
    --expect "NOTIFIED-installed 99.2.1" \
    --expect "EXTJSON-.*flatpak:Flatpak printing:Printing scanner:Scanner" \
    --expect "EXTUNIT-phase=failed" \
    --expect "POLKIT-exit-2" \
    --expect "POLKIT-recovery-exit-0" \
    --expect "UPDSTATUS-phase=failed" \
    --expect "UPDSTATUS-detail=/nonexistent has no SHA256SUMS" \
    --expect "EXTSTATUS-phase=failed" \
    --expect "EXTSTATUS-detail=/nonexistent has no SHA256SUMS" \
    --expect "INTERVAL-6h-enabled" \
    --expect "INTERVAL-off-disabled" \
    --expect "INTERVAL-1d-enabled" \
    --expect "GNOME-missing: none" \
    --expect "SWITCHEROO-active" \
    --expect "HIDDEN-root" \
    --expect "HIDDEN-usr" \
    --expect "HIDDEN-xeeonos-root" \
    --expect "EXT-LOOPS-[1-9][0-9]* shown: none" \
    --expect "LOGO-'/usr/share/pixmaps/xeeonos-logo-light.svg'" \
    --expect "LOGO-FILE-OK" \
    --expect "LOGOUT-true" \
    --expect "EXTENSION-xeeonos-shell@xeeonos.github.io-ACTIVE" \
    --expect "EXTENSION-xeeonos-dock@xeeonos.github.io-ACTIVE" \
    --expect "EXTENSION-desktop-icons@xeeonos.github.io-ACTIVE" \
    --expect "DEFEXT-Turned on desktop-icons@xeeonos.github.io" \
    --expect "DEFEXT-old-user-on" \
    --expect "DEFEXT-turned-off-stays-off" \
    --expect "ICONS-running" \
    --expect "ICONS-no-webkit" \
    --expect "ICONS-off-stopped" \
    --expect "ICONS-on-running" \
    --expect "LOOK-XeeonOS Shell: icon labels (dark|light)" \
    --expect "EXTENSION-appindicatorsupport@rgcjonas.gmail.com-ACTIVE" \
    --expect "EXTENSION-dynamic-calendar-and-clocks-icons-reborn@thecalamityjoe87.github.com-ACTIVE" \
    --expect "ACCENT-'slate'" \
    --expect "WALLPAPER-'file:///usr/share/backgrounds/xeeonos/xeeonos-hills-dark.jxl'" \
    --expect "WALLPAPER-FILE-OK" \
    --expect "SOUND-THEME-'duetto'" \
    --expect "SOUND-MIGRATED-'duetto'" \
    --expect "SOUND-login-false" \
    --expect "SOUND-FILES-duetto" \
    --expect "DOCK-trash-true" \
    --expect "DOCK-drives-false" \
    --expect "ICONS-trash-false" \
    --expect "FAVORITES-\['org.gnome.Nautilus.desktop', 'org.mozilla.firefox.desktop', 'org.gnome.Ptyxis.desktop'" \
    --expect "GTKCSS-copied" \
    --expect "GTKCSS-imported" \
    --expect "PALETTE-copied" \
    --expect "FLATPAK-override" \
    --expect "GDM-THEME-xeeonos" \
    --expect "FONT-'IBM Plex Sans 11'" \
    --expect "MONOFONT-'JetBrains Mono 10'" \
    --expect "FONT-IBMPlexSans-installed" \
    --expect "LOOK-GLASSES-1([^0-9]|$)" \
    --expect "LOOK-XeeonOS Shell: dock glass shown [0-9]+x[0-9]+\+[0-9]+\+[0-9]+ opacity 255([^ ]|$)" \
    --expect "DOCKSTEP-out-0([^0-9]|$)" \
    --expect "DOCKSTEP-sizes-([2-9]|[1-9][0-9])" \
    --expect "LOOK-XeeonOS Shell: top bar clear \(on light\)" \
    --expect "LOOK-XeeonOS Shell: top bar solid" \
    --expect "FLASH-bar-stayed-clear" \
    --expect "SWITCH-XeeonOS Shell: bar strips while switching workspace: 1" \
    --expect "SWITCH-XeeonOS Dock: followed the workspaces \(0 1" \
    --expect "OVERVIEW-XeeonOS Shell: bar clear with the overview" \
    --expect "OVERVIEW-XeeonOS Dock: followed the overview" \
    --expect "DOCK-hides-for-'ALL_WINDOWS'" \
    --expect "LOOK-XeeonOS Shell: top bar clear \(on dark\)" \
    --expect "LOOK-XeeonOS Shell: look light \(luminance 0\.[5-9]" \
    --expect "LOOK-XeeonOS Shell: look dark \(luminance 0\.[0-4]" \
    --expect "LOOK-XeeonOS Shell: bar veil painted [0-9]+x[0-9]+" \
    --expect "LOOK-XeeonOS Shell: menu live blur \(.*quick-settings" \
    --expect "LOOK-XeeonOS Shell: menu live blur \(.*datemenu-popover" \
    --expect "LOOK-XeeonOS Shell: bar veil while switching workspace" \
    --expect "LOOK-XeeonOS Shell: overview glass on 1 monitors([^0-9]|$)" \
    --expect "FONT-JetBrainsMono-installed" \
    --expect "TERMINAL-ptyxis" \
    --expect "PTYXIS-PALETTE-'xeeonos'" \
    --expect "PTYXIS-STYLE-'system'" \
    --expect "XeeonOS Shell: login overview done \(overview visible: false\)" \
    out/disk.raw out/serial-desktop.log || rc=$?
# The screenshots in the log, also when something above failed.
for shot in greeter password desktop window qs-window cal-window qs-window125 cal-window125 \
    qs-window150 cal-window150 qs-window200 cal-window200 \
    qs-light cal-light grid-light search-light qs-dark cal-dark grid-dark search-dark \
    glasswin-100 glasswin-125 glasswin-150 \
    settings-updates settings-overview settings-extensions settings-desktop settings-dock settings-multitasking settings-sound \
    settings-default-apps settings-privacy settings-firewall settings-nodock settings-glass files-menu gtk3-light gtk3-dark; do
    if [[ -e out/screen-$shot.ppm ]]; then
        python3 tools/ci/check-screen.py "out/screen-$shot.ppm" show-full
    fi
done
# The corners of the menus, at every scale (Ivan's ThinkPad at 125% showed
# a squarer shadow around round corners): the corner of the box around
# the menu must look like what is outside the menu, not like a shadow.
# The menu's place is from the journal (GEOM- lines), the corners are also
# printed zoomed for the log.
corners=0
for shot in qs-window cal-window qs-window125 cal-window125 qs-window150 cal-window150 \
    qs-window200 cal-window200 qs-light cal-light qs-dark cal-dark; do
    geometry=$(grep -a "GEOM-$shot " out/serial-desktop.log | tail -1 | sed "s,^.*GEOM-$shot ,," | tr -d '\r')
    if [[ -e out/screen-$shot.ppm && -n $geometry ]]; then
        python3 tools/ci/check-screen.py "out/screen-$shot.ppm" corners $geometry || corners=1
    else
        echo "CORNERS $shot: no screenshot or no place in the journal"
        corners=1
    fi
done
(( rc == 0 )) || exit "$rc"
(( corners == 0 )) || { echo "FAIL: menu corners (see CORNERS lines)"; exit 1; }
python3 tools/ci/check-screen.py out/screen-greeter.ppm gdm-logo
