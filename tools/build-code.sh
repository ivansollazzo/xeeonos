#!/usr/bin/env bash
# The build code of this build, like macOS's (docs/updates.md): `2T15` =
# cycle 2, testing, build 15 of the cycle. `xctl update` installs a build
# only if its code is newer than the running one's, whatever the channel:
# a higher cycle, or the same cycle and a higher count. The letter only
# tells the channel: T testing, S stable, D a build that is not published
# (pull requests).
#
# Cycles: a cycle ends when a stable made from a testing commit ("Create
# new stable", release.yml) is really published: the publication marks the
# frozen testing commit with the ref refs/xeeonos/cycles/<n>
# (`--close-cycle <n> <commit>`). A stable that is skipped (its pull
# request red, closed or never merged) marks nothing: testing stays in its
# cycle, and the count it took is only a gap. A backport (a stable whose
# testing commits are all in the previous stable already) never marks one.
# Testing builds belong to the cycle after the last one marked. A stable
# build: a backport stays in the cycle of the previous stable (0 for the
# stables before the codes); a stable with new testing commits is the end
# of the open cycle, the testing one (`--freeze` prints the commit the
# publication will mark). Its count is reserved at the freeze
# (`--reserve-freeze`, release.yml), on the frozen commit: lower than the
# testing builds made while its pull request is open, so a testing build
# never moves to a stable older than itself; its publication takes that
# count again (refs/xeeonos/frozen/<cycle>/<count> says which one).
# Counts: one per cycle, shared by testing and stable, starting at 1. A
# published build reserves its count by creating the ref
# refs/xeeonos/builds/<cycle>/<count> (`--reserve`): creating a ref that
# exists fails, so two builds never get the same code, even at the same
# time; a failed or repeated build leaves a gap, which does no harm. Other
# builds take the next count without reserving it.
#
# Usage: tools/build-code.sh [--reserve]   print this build's code
#        tools/build-code.sh --freeze      a stable with new testing commits:
#                                          the frozen commit (else nothing)
#        tools/build-code.sh --reserve-freeze <commit>
#                                          at the freeze: reserve the code
#                                          of the stable made from <commit>
#        tools/build-code.sh --close-cycle <n> <commit>
#                                          mark cycle n as ended (published)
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

if [[ ${1:-} == --close-cycle ]]; then
    n=${2:?usage: build-code.sh --close-cycle <n> <commit>}
    sha=${3:?usage: build-code.sh --close-cycle <n> <commit>}
    [[ $sha =~ ^[0-9a-f]{40}$ ]] || sha=$(git rev-parse "$sha^{commit}")
    # Again (a re-run of the publication): already marked, nothing to do.
    have=$(refs cycles | awk -v n="$n" '$1 == n { print $2 }')
    if [[ -n $have ]]; then
        [[ $have == "$sha" ]] || echo "cycle $n is marked on ${have:0:7} already, not on ${sha:0:7}" >&2
        exit 0
    fi
    out=$(gh api -X POST "repos/$repo/git/refs" -f "ref=refs/xeeonos/cycles/$n" -f "sha=$sha" --silent 2>&1) ||
        grep -q "Reference already exists" <<< "$out" ||
        { echo "cannot create refs/xeeonos/cycles/$n: $out" >&2; exit 1; }
    exit 0
fi

# A stable build: "<cycle> <frozen commit>" for a stable with new testing
# commits (the end of the open cycle), "<cycle> -" for a backport.
stable_cycle() {
    local head=$1 base prev status
    # The newest testing commit this build has.
    base=$(gh api "repos/$repo/compare/testing...$head" --jq .merge_base_commit.sha)
    # In a stable whose cycle has ended already (a backport after it, or a
    # re-run): the first cycle marked on a commit that has it.
    local n sha
    while read -r n sha; do
        [[ -n $n ]] || continue
        status=$(gh api "repos/$repo/compare/$base...$sha" --jq .status)
        if [[ $status == ahead || $status == identical ]]; then
            echo "$n -"
            return
        fi
    done < <(refs cycles | sort -n)
    # The previous stable version (not this one, on a re-run).
    local this=${XEEONOS_VERSION:-none}
    this=${this//./\\.}
    prev=$(gh api "repos/$repo/git/matching-refs/tags/v" --jq '.[].ref | ltrimstr("refs/tags/")' |
        grep -E '^v[0-9]+\.[0-9]+\.[0-9]+(-[0-9]+S[0-9]+)?$' |
        grep -vE "^v$this(-|\$)" |
        sort -t. -k1,1V -k2,2n -k3,3n | tail -n 1 || true)
    if [[ -n $prev ]]; then
        status=$(gh api "repos/$repo/compare/$base...$prev" --jq .status)
        if [[ $status == ahead || $status == identical ]]; then
            # Nothing new from testing: a backport, in the previous stable's
            # cycle (0 for the stables before the codes).
            if [[ $prev =~ -([0-9]+)S[0-9]+$ ]]; then
                echo "${BASH_REMATCH[1]} -"
            else
                echo "0 -"
            fi
            return
        fi
    fi
    echo "$(( $(highest cycles) + 1 )) $base"
}

if [[ ${1:-} == --reserve-freeze ]]; then
    sha=${2:?usage: build-code.sh --reserve-freeze <commit>}
    sha=$(git rev-parse "$sha^{commit}")
    cycle=$(( $(highest cycles) + 1 ))
    count=$(create "builds/$cycle" "$(( $(highest "builds/$cycle") + 1 ))" "$sha")
    # Which count is the frozen stable's (a testing build may have reserved
    # one on the same commit).
    create "frozen/$cycle" "$count" "$sha" >/dev/null
    echo "${cycle}S$count"
    exit 0
fi

if [[ ${1:-} == --freeze ]]; then
    [[ -n ${XEEONOS_VERSION:-} ]] || exit 0
    read -r _ frozen < <(stable_cycle "$(git rev-parse HEAD)")
    [[ $frozen == - ]] || echo "$frozen"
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

frozen=-
if [[ $stable == yes ]]; then
    read -r cycle frozen < <(stable_cycle "$head")
else
    cycle=$(( $(highest cycles) + 1 ))
fi

count=$(( $(highest "builds/$cycle") + 1 ))
# A published stable with new testing commits: the count reserved at its
# freeze, on the frozen commit (the lowest, if it was frozen twice).
reserved=
if [[ $letter == S && $frozen != - ]]; then
    reserved=$(refs "frozen/$cycle" | awk -v sha="$frozen" '$2 == sha { print $1 }' | sort -n | head -n 1)
fi
if [[ -n $reserved ]]; then
    count=$reserved
elif [[ $reserve == yes ]]; then
    count=$(create "builds/$cycle" "$count" "$head")
fi
echo "$cycle$letter$count"
