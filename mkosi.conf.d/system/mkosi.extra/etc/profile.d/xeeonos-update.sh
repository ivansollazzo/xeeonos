# At login: say so when a new XeeonOS version is available (noted by the daily
# check, xeeonos-update-check.timer) or installed and waiting for a restart,
# and when the disk has problems
# (xeeonos-health.timer).
# The note files: the version on the first line, its build code (if it has
# one) on the second; shown as xctl does (docs/updates.md, "Names people
# read"): "27.1 (testing build), build number 2T4,".
_xeeonos_name() { # <note file>
    {
        read -r version
        read -r code
    } < "$1"
    case $version in
        *.*.*-*S*) version=${version%%-*} ;;
        *-*T*) version="${version%%-*} (testing build)" ;;
        *-*D*) version="${version%%-*} (development build)" ;;
    esac
    printf '%s' "$version${code:+, build number $code,}"
    unset version code
}
installed=$(head -n 1 /var/lib/xeeonos/update-installed 2>/dev/null)
running=$(sed -n 's/^IMAGE_VERSION=//p' /usr/lib/os-release 2>/dev/null | tr -d '"')
if [ -n "$installed" ] && [ "$installed" != "$running" ]; then
    printf 'XeeonOS %s is installed: restart to start using it\n' "$(_xeeonos_name /var/lib/xeeonos/update-installed)"
elif [ -r /var/lib/xeeonos/update-available ]; then
    printf 'XeeonOS %s is available: sudo xctl update\n' "$(_xeeonos_name /var/lib/xeeonos/update-available)"
fi
if [ -r /var/lib/xeeonos/health ]; then
    sed 's/^/Disk health: PROBLEM: /' /var/lib/xeeonos/health
    echo 'Copy your files somewhere else, then see: sudo xctl report'
fi
unset installed running
unset -f _xeeonos_name
