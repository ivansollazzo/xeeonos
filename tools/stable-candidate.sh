#!/usr/bin/env bash
# The testing commit that "Create new stable" (.github/workflows/release.yml)
# proposes for stable. Prints "<commit> <Arch snapshot>", or nothing when no
# commit qualifies.
#
#   tools/stable-candidate.sh head        testing as it is now (by hand)
#   tools/stable-candidate.sh green       the newest testing commit whose
#                                         Build (push) is green (security)
#   tools/stable-candidate.sh settled     the newest green testing commit whose
#                                         Arch snapshot entered testing at
#                                         least MIN_DAYS (5) days ago, or
#                                         is the one stable already has
#                                         (the schedule, every 2 weeks)
#
# Run in a full clone (fetch-depth: 0) with origin/testing and origin/stable
# fetched; asks
# GitHub (gh, GH_TOKEN) for the Build runs of testing.
set -euo pipefail
cd "$(dirname "$0")/.."
mode=${1:?head, green or settled}
min_days=${MIN_DAYS:-5}
repo=${GITHUB_REPOSITORY:-ivansollazzo/xeeonos}

snapshot_at() { git show "$1:mkosi.conf" | sed -n 's/^Snapshot=//p'; }

# When the snapshot of commit $1 entered testing: the newest commit of the
# first-parent history (the merges into testing) that changed Snapshot=.
entered() {
    git log --first-parent --diff-merges=first-parent -G '^Snapshot=' \
        --no-patch -1 --format=%ct "$1" -- mkosi.conf
}

if [[ $mode == head ]]; then
    sha=$(git rev-parse origin/testing)
    echo "$sha $(snapshot_at "$sha")"
    exit 0
fi

now=$(date +%s)
on_stable=$(snapshot_at origin/stable 2>/dev/null || true)
shas=$(gh api "repos/$repo/actions/workflows/build.yml/runs?branch=testing&event=push&status=success&per_page=50" \
    --jq '.workflow_runs[].head_sha')
for sha in $shas; do
    # Only commits that are still part of testing.
    git merge-base --is-ancestor "$sha" origin/testing 2>/dev/null || continue
    if [[ $mode == settled ]]; then
        since=$(entered "$sha")
        if [[ $(snapshot_at "$sha") != "$on_stable" ]] &&
           (( now - ${since:-$now} < min_days * 86400 )); then
            continue
        fi
    fi
    echo "$sha $(snapshot_at "$sha")"
    break
done
