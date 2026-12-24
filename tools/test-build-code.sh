#!/usr/bin/env bash
# Test tools/build-code.sh: when a cycle of build codes ends (docs/updates.md).
# A throwaway git repository stands for GitHub: a small `gh` (first in PATH)
# answers the few API calls build-code.sh makes from it (refs, tags,
# compare). Run by the CI job xctl; needs git and jq.
#
#   testing ──A──B──F──C──D          F: the commit frozen for the next stable
#   stable  ─S7────────(F)  bp       S7: 26.12.7; bp: a backport on stable
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

repo=$work/repo
mkdir -p "$repo/tools" "$work/bin"
cp "$here/build-code.sh" "$repo/tools/"
git -C "$repo" init -q -b testing
git -C "$repo" config user.email ci@example.invalid
git -C "$repo" config user.name CI
commit() { git -C "$repo" checkout -q testing 2>/dev/null || true; git -C "$repo" commit -q --allow-empty -m "$1" && git -C "$repo" rev-parse HEAD; }
git -C "$repo" add tools
A=$(commit A)
git -C "$repo" branch stable
B=$(commit B)
F=$(commit F)
C=$(commit C)
git -C "$repo" checkout -q stable
S7=$(commit "26.12.7 (a backport)")
git -C "$repo" tag v26.12.7
git -C "$repo" checkout -q testing

# The GitHub API, as build-code.sh uses it.
cat > "$work/bin/gh" <<'EOF'
#!/usr/bin/env bash
set -euo pipefail
cd "$FAKE_REPO"
method=GET jq_filter=. path= fields=()
while (( $# )); do
    case $1 in
        api) ;;
        -X) method=$2; shift ;;
        --jq) jq_filter=$2; shift ;;
        -f) fields+=("$2"); shift ;;
        --silent) ;;
        *) path=$1 ;;
    esac
    shift
done
path=${path#repos/*/*/}
case $method:$path in
    GET:git/matching-refs/*)
        prefix=refs/${path#git/matching-refs/}
        git for-each-ref --format='%(refname) %(objectname)' refs | { grep "^$prefix" || true; } |
            jq -R 'split(" ") | {ref: .[0], object: {sha: .[1]}}' | jq -s "$jq_filter" | jq -r '.[]? // .' ;;
    GET:compare/*)
        range=${path#compare/} base=${range%...*} head=${range#*...}
        b=$(git rev-parse "$base^{commit}") h=$(git rev-parse "$head^{commit}")
        mb=$(git merge-base "$b" "$h")
        if [[ $b == "$h" ]]; then status=identical
        elif [[ $mb == "$b" ]]; then status=ahead
        elif [[ $mb == "$h" ]]; then status=behind
        else status=diverged; fi
        jq -n --arg s "$status" --arg m "$mb" '{status: $s, merge_base_commit: {sha: $m}}' | jq -r "$jq_filter" ;;
    POST:git/refs)
        ref= sha=
        for f in "${fields[@]}"; do
            case $f in ref=*) ref=${f#ref=} ;; sha=*) sha=${f#sha=} ;; esac
        done
        if git show-ref -q --verify "$ref"; then echo "Reference already exists" >&2; exit 1; fi
        git update-ref "$ref" "$sha" ;;
    *) echo "fake gh: $method $path" >&2; exit 1 ;;
esac
EOF
chmod +x "$work/bin/gh"
export PATH=$work/bin:$PATH FAKE_REPO=$repo GITHUB_REPOSITORY=xeeonos/core
unset GITHUB_HEAD_REF GITHUB_BASE_REF XEEONOS_VERSION

failed=0
check() { # <what> <expected> <got>
    if [[ $2 == "$3" ]]; then echo "ok   $1: $3"
    else echo "FAIL $1: expected '$2', got '$3'"; failed=1; fi
}
at() { git -C "$repo" checkout -q "$1"; }
testing_code() { (at testing; GITHUB_REF_NAME=testing "$repo/tools/build-code.sh" "$@"); }
stable_code() { (at "$1"; shift; GITHUB_REF_NAME=stable XEEONOS_VERSION=$1 "$repo/tools/build-code.sh" "${@:2}"); }
stable_freeze() { (at "$1"; GITHUB_REF_NAME=stable XEEONOS_VERSION=$2 "$repo/tools/build-code.sh" --freeze); }

# A backport before any cycle ended (26.12.8): cycle 0, it ends nothing.
check "backport 26.12.8" 0S1 "$(stable_code stable 26.12.8 --reserve)"
check "backport 26.12.8 ends no cycle" "" "$(stable_freeze stable 26.12.8)"
git -C "$repo" tag v26.12.8-0S1 stable
check "testing" 1T1 "$(testing_code --reserve)"

# Create new stable freezes F and reserves its code (1S2) at once: testing
# builds meanwhile are newer (1T3), the stable keeps 1S2 when published.
git -C "$repo" branch -f new-stable "$F"
check "freeze of F" 1S2 "$(at testing; "$repo/tools/build-code.sh" --reserve-freeze "$F")"
check "testing meanwhile" 1T3 "$(testing_code --reserve)"
check "the stable from F, when it is built" 1S2 "$(stable_code new-stable 27.1.1 --reserve)"
check "it would end cycle 1 on F" "$F" "$(stable_freeze new-stable 27.1.1)"

# Skipped (closed, red, never merged): nothing marked, testing goes on.
D=$(commit D)
check "testing after a skipped stable" 1T4 "$(testing_code --reserve)"
# A second freeze, of D, after the skipped one: still cycle 1.
git -C "$repo" branch -f new-stable "$D"
check "freeze of D" 1S5 "$(at testing; "$repo/tools/build-code.sh" --reserve-freeze "$D")"
check "the stable from D" 1S5 "$(stable_code new-stable 27.1.1 --reserve)"
check "it would end cycle 1 on D" "$D" "$(stable_freeze new-stable 27.1.1)"

# Published: cycle 1 ends on D; the next testing build starts cycle 2.
"$repo/tools/build-code.sh" --close-cycle 1 "$D"
git -C "$repo" tag v27.1.1-1S5 "$D"
check "testing after the published stable" 2T1 "$(testing_code --reserve)"
# A re-run of the publication marks nothing more.
"$repo/tools/build-code.sh" --close-cycle 1 "$D"
check "re-run: still one cycle" "1" "$(git -C "$repo" for-each-ref refs/xeeonos/cycles | wc -l)"
check "testing after the re-run" 2T2 "$(testing_code --reserve)"
# A re-run of the stable build itself: the same cycle, not a new one.
check "re-run of the stable build" 1S6 "$(stable_code new-stable 27.1.1 --reserve)"

# A backport on top of 27.1.1: cycle 1, it ends nothing.
git -C "$repo" branch -f stable "$D"
at stable
commit "a fix" >/dev/null
at testing
check "backport 27.1.2" 1S7 "$(stable_code stable 27.1.2 --reserve)"
check "backport 27.1.2 ends no cycle" "" "$(stable_freeze stable 27.1.2)"
check "testing" 2T3 "$(testing_code)"

exit $failed
