#!/usr/bin/env bash
# The extensions an extension needs (Requires= in its extension.conf),
# directly or through others, those it needs first, one per line.
#
# Usage: tools/ext/requires.sh <repository> <name>
#   <repository>  the directory holding extensions/<name>/extension.conf
set -euo pipefail
cd "${1:?usage: requires.sh <repository> <name>}"
declare -a seen=() out=()
visit() {
    local name=$1 dep Requires=""
    [[ " ${seen[*]} " == *" $name "* ]] && return
    seen+=("$name")
    [[ -f extensions/$name/extension.conf ]] || { echo "unknown extension: $name" >&2; exit 1; }
    Requires=$(Requires=""; source "extensions/$name/extension.conf"; echo "$Requires")
    for dep in $Requires; do
        visit "$dep"
        [[ " ${out[*]} " == *" $dep "* || $dep == "${seen[0]}" ]] || out+=("$dep")
    done
}
visit "${2:?name missing}"
printf '%s\n' "${out[@]}"
