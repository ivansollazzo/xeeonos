#!/bin/bash
# Run a command up to three times (CI builds). The Arch Linux Archive
# sometimes stops sending data ("Operation too slow"): pacman then installs
# nothing, and what it already downloaded stays in the package cache, so
# the same command can simply run again.
#
# Usage: tools/retry.sh <command> [arguments…]
set -uo pipefail
for try in 1 2 3; do
    "$@" && exit 0
    status=$?
    [[ $try == 3 ]] && break
    echo "::warning::'$1' failed (exit $status, attempt $try of 3): trying again in $((try * 60)) s"
    sleep $((try * 60))
done
exit "$status"
