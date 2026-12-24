#!/usr/bin/env python3
"""The changelog of a published version, against the previous version of
the same channel (testing against the previous testing build, stable
against the previous stable version).

    tools/changelog.py <version> <channel> [<commit>]   (commit: HEAD)

Markdown on stdout, for the GitHub release of the version (build.yml,
publish job). Sections:
  - Changes: the pull requests merged since the previous version (the
    "Create new stable" pull requests themselves are left out: their
    content is listed), each with the list under the "## Changelog"
    heading of its description, if it has one
    (.github/pull_request_template.md); then the packages and the Flatpak
    applications that the image lists and that were added or removed;
  - Arch Linux: the snapshot, the Arch news published in between, the
    security advisories (any severity) that the new snapshot fixes, and
    every package of XeeonOS whose version changes
    (tools/arch-snapshot.py);
  - Known issues: the open "accepted-bug" issues (Arch bugs shipped with a
    security fix).
The previous version is the newest tag of the channel on GitHub
(v<YY.MM>.<S> for stable, v<YY.MM>-testing.<n> for testing) other than
<version>. Needs a full clone with the tags, and gh (GH_TOKEN) for the pull
request titles and the issues. A part that cannot be worked out says so;
the script itself does not fail because of it.
"""

import importlib.util
import json
import os
import re
import subprocess
import sys
import tempfile
from fnmatch import fnmatch
from pathlib import Path

HERE = Path(__file__).resolve().parent
REPO = os.environ.get("GITHUB_REPOSITORY", "xeeonos/core")


def run(*cmd, check=True):
    return subprocess.run(cmd, capture_output=True, text=True, check=check).stdout


def gh(path, jq=None):
    cmd = ["gh", "api", path] + (["--jq", jq] if jq else [])
    return run(*cmd)


def version_key(tag):
    return [int(x) for x in re.findall(r"\d+", tag)]


def previous_tag(version, channel):
    tags = run("git", "ls-remote", "--tags", "--refs", "origin", "v*").split()
    tags = [t.rsplit("/", 1)[-1] for t in tags if t.startswith("refs/tags/")]
    if channel == "testing":
        mine = [t for t in tags if re.fullmatch(r"v\d+\.\d+-(testing\.\d+|\d+T\d+)", t)]
    else:
        mine = [t for t in tags if re.fullmatch(r"v\d+\.\d+\.\d+(-\d+S\d+)?", t)]
    mine = [t for t in mine if t != f"v{version}"]
    # Once there are names with the build code (27.1-2T3, 26.12.8-0S1), the
    # older names only count when there is nothing else: their numbers do not
    # compare with the codes (27.1-testing.481 would look newer than 27.1-2T3).
    coded = [t for t in mine if re.search(r"-\d+[TS]\d+$", t)]
    mine = coded or mine
    return max(mine, key=version_key) if mine else None


def snapshot_at(ref):
    text = run("git", "show", f"{ref}:mkosi.conf")
    m = re.search(r"^Snapshot=(\S+)", text, re.M)
    return m.group(1) if m else None


def body_changelog(body):
    """The list items under the "Changelog" heading of a pull request
    description (HTML comments and empty items left out)."""
    body = re.sub(r"<!--.*?-->", "", body or "", flags=re.S)
    items, inside = [], False
    for line in body.splitlines():
        if re.match(r"^\s{0,3}#{1,6}\s", line):
            inside = bool(re.match(r"^\s{0,3}#{1,6}\s*changelog\s*#*\s*$", line, re.I))
            continue
        m = re.match(r"^(\s*)[-*+]\s+(\S.*)$", line.rstrip())
        if inside and m:
            depth = min(len(m.group(1).expandtabs(4)) // 2, 2)
            items.append("  " * depth + "- " + m.group(2))
    return items[:30]


def pull_requests(prev, ref):
    out = run("git", "log", "--merges", "--format=%s", f"{prev}..{ref}")
    prs = []
    for line in out.splitlines():
        m = re.match(r"Merge pull request #(\d+) from \S+/(\S+)", line)
        if not m or m.group(2).startswith("new-stable-"):
            continue
        number = int(m.group(1))
        try:
            pr = json.loads(gh(f"repos/{REPO}/pulls/{number}"))
            prs.append((number, pr["title"], pr["html_url"],
                        tuple(body_changelog(pr.get("body")))))
        except Exception:
            prs.append((number, f"pull request #{number}",
                        f"https://github.com/{REPO}/pull/{number}", ()))
    return sorted(set(prs))


def _package_files():
    spec = importlib.util.spec_from_file_location("arch_snapshot", HERE / "arch-snapshot.py")
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module.PACKAGE_FILES


PREINSTALL = "mkosi.profiles/*/mkosi.extra/usr/share/flatpak/preinstall.d/*.preinstall"


def _matches(path, pattern):
    a, b = path.split("/"), pattern.split("/")
    return len(a) == len(b) and all(fnmatch(x, y) for x, y in zip(a, b))


def image_contents(ref, package_files):
    """(packages, Flatpak applications) that the image lists at <ref>."""
    files = run("git", "ls-tree", "-r", "--name-only", ref).splitlines()
    packages, apps = set(), set()
    for path in files:
        if any(_matches(path, p) for p in package_files):
            inside = False
            for line in run("git", "show", f"{ref}:{path}").splitlines():
                m = re.match(r"^Packages=(.*)", line)
                if m:
                    inside = True
                    packages.update(m.group(1).strip('"').split())
                elif inside and line.startswith((" ", "\t")):
                    text = line.strip()
                    if text and not text.startswith("#"):
                        packages.update(text.split())
                else:
                    inside = False
        elif _matches(path, PREINSTALL):
            apps.update(re.findall(r"^\[Flatpak Preinstall ([^\]\s]+)\]",
                                   run("git", "show", f"{ref}:{path}"), re.M))
    return packages, apps


def last_line(text):
    lines = text.strip().splitlines()
    return lines[-1][:300] if lines else "no output"


def arch(old, new, tmp):
    """(report state, security state) between two snapshots, or errors."""
    state, sec, errors = None, None, []
    if old == new:
        return state, sec, errors
    rp = Path(tmp, "report.json")
    r = subprocess.run([sys.executable, "-I", str(HERE / "arch-snapshot.py"), "report", old, new,
                        "--state", str(rp)], capture_output=True, text=True)
    if r.returncode in (0, 10) and rp.exists():
        state = json.loads(rp.read_text())
    else:
        errors.append(f"package report failed ({last_line(r.stderr)})")
    sp = Path(tmp, "security.json")
    r = subprocess.run([sys.executable, "-I", str(HERE / "arch-snapshot.py"), "security",
                        "--severity", "Critical,High,Medium,Low,Unknown",
                        "--image", f"old={old}", "--source", f"new={new}",
                        "--state", str(sp)], capture_output=True, text=True)
    if r.returncode == 0 and sp.exists():
        sec = json.loads(sp.read_text())
    else:
        errors.append(f"security check failed ({last_line(r.stderr)})")
    return state, sec, errors


def accepted_bugs():
    try:
        out = gh(f"repos/{REPO}/issues?labels=accepted-bug&state=open&per_page=100",
                 ".[] | select(.pull_request == null) | [.number, .title, .html_url] | @tsv")
        return [l.split("\t") for l in out.splitlines() if l]
    except Exception:
        return None


def main():
    version, channel = sys.argv[1], sys.argv[2]
    ref = sys.argv[3] if len(sys.argv) > 3 else "HEAD"
    prev = previous_tag(version, channel)
    out = []
    if not prev:
        print(f"First {channel} version: no previous version to compare with.")
        return 0
    prev_version = prev[1:]
    run("git", "fetch", "--quiet", "origin", f"refs/tags/{prev}:refs/tags/{prev}", check=False)
    old, new = snapshot_at(prev), snapshot_at(ref)

    out += [f"## Changes since {prev_version}", ""]
    prs = pull_requests(prev, ref)
    if prs:
        for n, title, url, items in prs:
            out.append(f"- {title} ([#{n}]({url}))")
            out += ["  " + i for i in items]
    else:
        out.append("No changes to XeeonOS itself.")
    try:
        files = _package_files()
        (old_pkgs, old_apps), (new_pkgs, new_apps) = (image_contents(prev, files),
                                                      image_contents(ref, files))
        rows = [("Packages added", new_pkgs - old_pkgs),
                ("Packages removed", old_pkgs - new_pkgs),
                ("Flatpak applications added", new_apps - old_apps),
                ("Flatpak applications removed", old_apps - new_apps)]
        rows = [(label, names) for label, names in rows if names]
        if rows:
            out += ["", "In the image (what its build files list, without dependencies):", ""]
            out += [f"- {label}: " + ", ".join(f"`{x}`" for x in sorted(names))
                    for label, names in rows]
    except Exception as e:
        out.append(f"\n_Could not work out the packages added or removed: {last_line(str(e))}_")

    out += ["", "## Arch Linux", ""]
    with tempfile.TemporaryDirectory() as tmp:
        state, sec, errors = arch(old, new, tmp)
    if old == new:
        out.append(f"Same Arch snapshot as {prev_version}: {new}. No package changes.")
    else:
        out.append(f"Arch snapshot **{old} → {new}**.")
        if sec is not None:
            fixed = [a for a in sec["old"]["advisories"] if "new" in a["fixed_in"]]
            out += ["", "### Security fixes", ""]
            if fixed:
                out += [f"- [{a['group']}]({a['link']}) ({a['severity']}, {a['type']}): "
                        f"{', '.join(a['packages'])} {a['installed']} → fixed in {a['fixed']}"
                        + (f" ({', '.join(a['issues'][:6])}{'…' if len(a['issues']) > 6 else ''})"
                           if a["issues"] else "")
                        for a in fixed]
            else:
                out.append("None listed by the Arch security tracker.")
        if state is not None:
            out += ["", "### Arch news", ""]
            # The report lists the news since the old snapshot up to today:
            # keep the ones published by the day of the new snapshot.
            news = [n for n in state.get("news", []) if n["date"] <= new.replace("/", "-")]
            out += ([f"- {n['date']}: [{n['title']}]({n['link']})" for n in news]
                    if news else ["None."])
            changes = state.get("changes", [])
            notable = [c for c in changes if c["important"] or c["major"]]
            out += ["", f"### Packages ({len(changes)} changed)", ""]
            if notable:
                out.append("Important ones and new major versions:")
                out.append("")
                out += [f"- **{c['package']}** {c['from']} → {c['to']}"
                        + (" (new major version)" if c["major"] else "") for c in notable]
                out.append("")
            if changes:
                out += ["<details><summary>Every package that changes</summary>", "",
                        "| Package | From | To |", "|---|---|---|"]
                out += [f"| {c['package']} | {c['from']} | {c['to']} |" for c in changes]
                out += ["", "</details>"]
        for e in errors:
            out.append(f"\n_Could not work out: {e}_")

    bugs = accepted_bugs()
    if bugs:
        out += ["", "## Known issues", "",
                "Arch bugs shipped together with a security fix:", ""]
        out += [f"- {t} ([#{n}]({u}))" for n, t, u in bugs]

    text = "\n".join(out)
    # GitHub release notes hold at most 125000 characters.
    if len(text) > 120000:
        text = text[:120000] + "\n\n_(cut: too long)_"
    print(text)
    return 0


if __name__ == "__main__":
    sys.exit(main())
