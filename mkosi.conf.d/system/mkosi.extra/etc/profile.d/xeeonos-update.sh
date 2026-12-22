# At login: say so when a new XeeonOS version is available (noted by the daily
# check, xeeonos-update-check.timer) or installed and waiting for a restart,
# and when the disk has problems
# (xeeonos-health.timer).
installed=$(cat /var/lib/xeeonos/update-installed 2>/dev/null)
running=$(sed -n 's/^IMAGE_VERSION=//p' /usr/lib/os-release 2>/dev/null | tr -d '"')
if [ -n "$installed" ] && [ "$installed" != "$running" ]; then
    printf 'XeeonOS %s is installed: restart to start using it\n' "$installed"
elif [ -r /var/lib/xeeonos/update-available ]; then
    printf 'XeeonOS %s is available: sudo xctl update\n' "$(cat /var/lib/xeeonos/update-available)"
fi
if [ -r /var/lib/xeeonos/health ]; then
    sed 's/^/Disk health: PROBLEM: /' /var/lib/xeeonos/health
    echo 'Copy your files somewhere else, then see: sudo xctl report'
fi
unset installed running
