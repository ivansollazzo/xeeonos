#!/usr/bin/env bash
# The name people read for a XeeonOS version (docs/updates.md), the same
# rule as xctl's version::display:
#
#   27.1-2T3, 26.12-testing.481  -> 27.1 (testing build), 26.12 (testing build)
#   27.1.1-1S25, 26.12.7         -> 27.1.1, 26.12.7
#   27.1-2D7                     -> 27.1 (development build)
#   26.12.8-0D1                  -> 26.12.8 (development build)
#   anything else (26.12-dev.3)  -> unchanged
#
# Used for PRETTY_NAME in os-release (mkosi.postinst) and the titles of the
# releases on GitHub. With a build code as second argument, the title form:
# "27.1 (testing build), build 2T3".
#
# Usage: tools/display-name.sh <version> [<build code>]
set -euo pipefail
v=${1:?usage: display-name.sh <version> [<build code>]}
code=${2:-}
base=${v%%-*}
if [[ $v =~ ^[0-9]+\.[0-9]+-([0-9]+T[0-9]+|testing\.[0-9]+(\.[0-9]+)*)$ ]]; then
    name="$base (testing build)"
elif [[ $v =~ ^[0-9]+\.[0-9]+\.[0-9]+(-[0-9]+S[0-9]+)?$ ]]; then
    name=$base
elif [[ $v =~ ^[0-9]+\.[0-9]+(\.[0-9]+)?-[0-9]+D[0-9]+$ ]]; then
    name="$base (development build)"
else
    name=$v
fi
if [[ -n $code ]]; then
    echo "$name, build $code"
else
    echo "$name"
fi
