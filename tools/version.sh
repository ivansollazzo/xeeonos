#!/usr/bin/env bash
# Print the full XeeonOS version for this build (docs/updates.md).
#
# Versions follow the month: YY.MM (26.11, then 27.1 in January), followed
# by the build code (tools/build-code.sh, given by the CI in BUILD_CODE).
# The branch is the channel and the registry tag:
#
#   testing      -> 27.1-2T3               (every merge publishes one)
#   stable       -> 27.1.1-1S25            every merge publishes one: the
#                   workflow stable.yml sets XEEONOS_VERSION (YY.MM.S)
#   pull request -> 27.1.2-1D26            to stable: the number the merge
#                   would get (tools/next-stable.sh)
#   anything     -> 27.1-2D4               (other pull requests)
#
# Without a build code (local builds) the names are the old ones:
# 26.11-dev.0, 26.11.3-rc.12, 26.11-testing.57, 26.11.2.
# XEEONOS_MONTH (YY.MM) overrides the month, for tests.
#
# With --channel, print the channel instead (the registry tag that
# `xctl update` follows): testing or stable, or nothing for
# builds that are not published.
set -euo pipefail
cd "$(dirname "$0")/.."

month=${XEEONOS_MONTH:-$(date -u +%y.%-m)}
branch=${GITHUB_HEAD_REF:-${GITHUB_REF_NAME:-$(git rev-parse --abbrev-ref HEAD 2>/dev/null || echo dev)}}
build=${GITHUB_RUN_NUMBER:-0}
release=${XEEONOS_VERSION:-}
code=${BUILD_CODE:-}
if [[ -n $code && ! $code =~ ^[0-9]+[A-Z][0-9]+$ ]]; then
    echo "BUILD_CODE ($code) is not a build code like 2T15" >&2
    exit 1
fi

if [[ -n $release ]]; then
    if [[ ! $release =~ ^[0-9]{2}\.[0-9]{1,2}\.[0-9]+$ ]]; then
        echo "XEEONOS_VERSION ($release) is not YY.MM.S" >&2
        exit 1
    fi
    stage=release
else
    case $branch in
        testing) stage=testing ;;
        stable) stage=rc ;;
        *) stage=dev ;;
    esac
    [[ ${GITHUB_BASE_REF:-} == stable ]] && stage=rc
fi

if [[ ${1:-} == --channel ]]; then
    case $stage in
        testing) echo "$stage" ;;
        release) echo stable ;;
    esac
    exit 0
fi

if [[ -n $code ]]; then
    case $stage in
        release) echo "$release-$code" ;;
        rc) echo "$(tools/next-stable.sh)-$code" ;;
        *) echo "$month-$code" ;;
    esac
elif [[ $stage == release ]]; then
    echo "$release"
elif [[ $stage == rc ]]; then
    echo "$(tools/next-stable.sh)-rc.$build"
else
    echo "$month-$stage.$build"
fi
