#!/usr/bin/env bash
# The build code of this build, like macOS's (docs/updates.md): `2T15` =
# cycle 2, testing, build 15 of the cycle. `xctl update` installs a build
# only if its code is newer than the running one's, whatever the channel:
# a higher cycle, or the same cycle and a higher count. The letter only
# tells the channel: T testing, S stable, D a build that is not published
# (pull requests).
#
# Cycles: "Create new stable" (release.yml) freezes a testing commit to
# become the next stable, and marks it with the ref refs/xeeonos/cycles/<n>
# (`--new-cycle <commit>`). Testing builds belong to the cycle after the
# last one marked; stable builds to the last one marked on their history
# (the stable made from the frozen commit, and its later fixes).
# Counts: one per cycle, shared by testing and stable, starting at 1. A
# published build reserves its count by creating the ref
# refs/xeeonos/builds/<cycle>/<count> (`--reserve`): creating a ref that
# exists fails, so two builds never get the same code, even at the same
# time; a failed or repeated build leaves a gap, which does no harm. Other
# builds take the next count without reserving it.
#
# Usage: tools/build-code.sh [--reserve]            print this build's code
#        tools/build-code.sh --new-cycle <commit>  mark a new cycle
# Needs GITHUB_REPOSITORY and gh (with GH_TOKEN). Without them (local
# builds) it prints nothing: the build has no code.
set -euo pipefail
cd "$(dirname "$0")/.."

[[ -n ${GITHUB_REPOSITORY:-} ]] && command -v gh >/dev/null || exit 0
repo=$GITHUB_REPOSITORY

# The numbers under refs/xeeonos/<path>/ with their commits ("<n> <sha>"),
# highest first.
refs() {
    gh api "repos/$repo/git/matching-refs/xeeonos/$1/" \
        --jq ".[] | select(.ref | test(\"^refs/xeeonos/$1/[0-9]+\$\")) | \"\(.ref | split(\"/\") | last) \(.object.sha)\"" |
        sort -rn
}

# Create refs/xeeonos/<path>/<n> at <sha>: the first free n from <from> on.
create() { # <path> <from> <sha>
    local n=$2 out
    for _ in $(seq 50); do
        if out=$(gh api -X POST "repos/$repo/git/refs" -f "ref=refs/xeeonos/$1/$n" -f "sha=$3" --silent 2>&1); then
            echo "$n"
            return 0
        fi
        # Taken by another build at the same time: the next one.
        grep -q "Reference already exists" <<< "$out" || { echo "cannot create refs/xeeonos/$1/$n: $out" >&2; return 1; }
        n=$((n + 1))
    done
    echo "no free refs/xeeonos/$1/<n> after 50 tries" >&2
    return 1
}

highest() { # <path>: the highest number under it, 0 if none
    refs "$1" | head -n 1 | cut -d' ' -f1 | grep . || echo 0
}

if [[ ${1:-} == --new-cycle ]]; then
    sha=${2:?usage: build-code.sh --new-cycle <commit>}
    sha=$(git rev-parse "$sha^{commit}")
    create cycles "$(( $(highest cycles) + 1 ))" "$sha"
    exit 0
fi

reserve=no
for arg in "$@"; do
    case $arg in
        --reserve) reserve=yes ;;
        *) echo "unknown option: $arg" >&2; exit 2 ;;
    esac
done

head=$(git rev-parse HEAD)
branch=${GITHUB_HEAD_REF:-${GITHUB_REF_NAME:-}}
if [[ -n ${XEEONOS_VERSION:-} ]]; then
    letter=S stable=yes
elif [[ ${GITHUB_BASE_REF:-} == stable || ( -z ${GITHUB_BASE_REF:-} && $branch == stable ) ]]; then
    letter=D stable=yes
elif [[ -z ${GITHUB_BASE_REF:-} && $branch == testing ]]; then
    letter=T stable=no
else
    letter=D stable=no
fi

if [[ $stable == yes ]]; then
    # The last cycle marked on this build's history.
    cycle=0
    while read -r n sha; do
        [[ -n $n ]] || continue
        status=$(gh api "repos/$repo/compare/$sha...$head" --jq .status)
        if [[ $status == ahead || $status == identical ]]; then
            cycle=$n
            break
        fi
    done < <(refs cycles)
else
    cycle=$(( $(highest cycles) + 1 ))
fi

count=$(( $(highest "builds/$cycle") + 1 ))
if [[ $reserve == yes ]]; then
    count=$(create "builds/$cycle" "$count" "$head")
fi
echo "$cycle$letter$count"
