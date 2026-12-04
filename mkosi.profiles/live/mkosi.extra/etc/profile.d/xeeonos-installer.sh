# Live ISO: the installer starts by itself once, in the root shell that logs
# in on the first console (graphical, or the text version; see
# /usr/lib/xeeonos/assistant). Closing it leaves this shell, where
# `/usr/lib/xeeonos/assistant install` starts it again. Not with automated
# tests that run their own command (systemd.run=).
if [ "$(tty)" = /dev/tty1 ] && [ ! -e /run/xeeonos-installer-started ]; then
    touch /run/xeeonos-installer-started
    case " $(cat /proc/cmdline) " in
        *" systemd.run="*) ;;
        *) /usr/lib/xeeonos/assistant install ;;
    esac
fi
