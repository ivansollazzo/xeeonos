#!/usr/bin/env python3
"""Checks on the Arch Linux snapshots XeeonOS is built from.

    tools/arch-snapshot.py report OLD NEW [--acknowledged FILE]
                                         [--accepted FILE] [--state FILE]
    tools/arch-snapshot.py security --image NAME=DATE... --source NAME=DATE...
                                    [--severity Critical,High] [--state FILE]

Dates are snapshot dates of the Arch Linux Archive (YYYY/MM/DD). The
packages of XeeonOS are the ones listed in the image (mkosi.conf.d,
mkosi.profiles, the included extensions) and everything they depend on.

report (.github/workflows/snapshot.yml): what changes when XeeonOS moves
from OLD to NEW, in Markdown on stdout:
  - the Arch Linux news published since OLD. They announce the changes that
    need care (manual steps, replaced packages, ...), so each one is a
    PROBLEM until it is acknowledged: its link is in the --acknowledged file
    (one link per line: the workflow lists the closed "arch-news" issues);
  - the open bugs of severity critical or high, reported since OLD on the
    Arch bug tracker (gitlab.archlinux.org) for a package of XeeonOS that
    changes: each one is a PROBLEM;
  - the packages of XeeonOS whose version changes, the important ones and
    the new major versions first (information, not a problem);
  - for each bug in the --accepted file (one bug tracker link per line: the
    open "accepted-bug" issues), whether OLD (testing now) or NEW has its
    fix: the bug is closed and was closed before the day of the snapshot.
A news feed or bug tracker that cannot be read is a PROBLEM too.
--state FILE gets all of it as JSON, for the workflow.
Exit code: 0 when there is no problem, 10 when there is one.

security (.github/workflows/security.yml): the advisories of the Arch
security tracker (security.archlinux.org) of the given severities that
affect a package of an --image, with the fix already in Arch: for each, the
--source snapshots that have the fix. JSON in --state, Markdown on stdout.
Exit code 0.

Arch supports only whole upgrades, so a single package cannot be held back
or taken from a newer snapshot: XeeonOS always moves the whole snapshot.
"""

import argparse
import email.utils
import io
import json
import re
import subprocess
import sys
import tarfile
import urllib.parse
import urllib.request
import xml.etree.ElementTree as ET
from datetime import datetime, timezone
from pathlib import Path

ARCHIVE = "https://archive.archlinux.org/repos"
NEWS = "https://archlinux.org/feeds/news/"
SECURITY = "https://security.archlinux.org/all.json"
GITLAB = "https://gitlab.archlinux.org/api/v4"
PACKAGES_GROUP = "archlinux/packaging/packages"
BUG_LABELS = ["severity::1-critical", "severity::2-high"]
REPOS = ["core", "extra"]
# Read first: the parts of the system that can stop it from starting.
IMPORTANT = {
    "linux", "linux-firmware", "systemd", "glibc", "btrfs-progs",
    "cryptsetup", "networkmanager", "nftables", "fwupd", "util-linux",
    "dbus", "openssl", "sudo", "intel-ucode", "amd-ucode", "mesa",
}
# Where the image lists its packages.
PACKAGE_FILES = [
    "mkosi.conf.d/*/mkosi.conf",
    "mkosi.profiles/gnome/mkosi.conf",
    "mkosi.profiles/audio/mkosi.conf",
    "extensions/flatpak/extension.conf",
    "extensions/printing/extension.conf",
    "extensions/scanner/extension.conf",
]


def fetch(url):
    req = urllib.request.Request(url, headers={"User-Agent": "xeeonos-arch-snapshot"})
    with urllib.request.urlopen(req, timeout=120) as r:
        return r.read()


_dbs = {}


def read_db(date):
    """{name: {version, base, depends, provides}} for one snapshot."""
    if date in _dbs:
        return _dbs[date]
    pkgs = {}
    for repo in REPOS:
        data = fetch(f"{ARCHIVE}/{date}/{repo}/os/x86_64/{repo}.db")
        if data[:4] == b"\x28\xb5\x2f\xfd":  # zstd, which tarfile may not read
            data = subprocess.run(["zstd", "-dc"], input=data, capture_output=True,
                                  check=True).stdout
        with tarfile.open(fileobj=io.BytesIO(data)) as tar:
            for member in tar:
                if not member.name.endswith("/desc"):
                    continue
                fields, key = {}, None
                for line in tar.extractfile(member).read().decode().splitlines():
                    if line.startswith("%") and line.endswith("%"):
                        key = line.strip("%")
                        fields[key] = []
                    elif line and key:
                        fields[key].append(line)
                name = fields["NAME"][0]
                pkgs[name] = {
                    "version": fields["VERSION"][0],
                    "base": fields.get("BASE", [name])[0],
                    "depends": fields.get("DEPENDS", []),
                    "provides": fields.get("PROVIDES", []),
                }
    _dbs[date] = pkgs
    return pkgs


def bare(dep):
    """'glibc>=2.40' -> 'glibc'"""
    return re.split(r"[<>=:]", dep, maxsplit=1)[0].strip()


def wanted():
    """The package names the image lists."""
    names = []
    for pattern in PACKAGE_FILES:
        for conf in sorted(Path(".").glob(pattern)):
            inside = False
            for line in conf.read_text().splitlines():
                m = re.match(r'^Packages=(.*)', line)
                if m:
                    inside = True
                    names += m.group(1).strip('"').split()
                elif inside and line.startswith((" ", "\t")):
                    text = line.strip()
                    if text and not text.startswith("#"):
                        names += text.split()
                else:
                    inside = False
    return names


def closure(pkgs, roots):
    """The roots and everything they depend on."""
    providers = {}
    for name, p in pkgs.items():
        for prov in p["provides"]:
            providers.setdefault(bare(prov), name)
    seen, todo = set(), list(roots)
    while todo:
        name = bare(todo.pop())
        name = name if name in pkgs else providers.get(name)
        if name and name not in seen:
            seen.add(name)
            todo += pkgs[name]["depends"]
    return seen


def ours(date):
    pkgs = read_db(date)
    return {name: pkgs[name] for name in closure(pkgs, wanted())}


def major(name, version):
    """'2:1.2.3-1' -> '2:1'; for the kernel, the series: '6.18.1-1' -> ':6.18'"""
    epoch, _, rest = version.rpartition(":")
    parts = re.split(r"[.+_-]", rest)
    return f"{epoch}:" + ".".join(parts[: 2 if name == "linux" else 1])


# Version comparison of pacman (alpm_pkg_vercmp / rpmvercmp).
def _at(s, i):
    return s[i] if i < len(s) else ""


def rpmvercmp(a, b):
    if a == b:
        return 0
    i = j = 0
    while i < len(a) and j < len(b):
        si, sj = i, j
        while i < len(a) and not a[i].isalnum():
            i += 1
        while j < len(b) and not b[j].isalnum():
            j += 1
        if i >= len(a) or j >= len(b):
            break
        if (i - si) != (j - sj):
            return -1 if (i - si) < (j - sj) else 1
        si, sj = i, j
        numeric = a[i].isdigit()
        test = str.isdigit if numeric else str.isalpha
        while i < len(a) and test(a[i]):
            i += 1
        while j < len(b) and test(b[j]):
            j += 1
        x, y = a[si:i], b[sj:j]
        if not y:
            return 1 if numeric else -1
        if numeric:
            x, y = x.lstrip("0"), y.lstrip("0")
            if len(x) != len(y):
                return 1 if len(x) > len(y) else -1
        if x != y:
            return 1 if x > y else -1
    ca, cb = _at(a, i), _at(b, j)
    if not ca and not cb:
        return 0
    if (not ca and not cb.isalpha()) or ca.isalpha():
        return -1
    return 1


def _evr(v):
    epoch, _, rest = v.rpartition(":")
    ver, _, rel = rest.rpartition("-") if "-" in rest else (rest, "", "")
    return epoch or "0", ver, rel


def vercmp(a, b):
    if a == b:
        return 0
    (e1, v1, r1), (e2, v2, r2) = _evr(a), _evr(b)
    return rpmvercmp(e1, e2) or rpmvercmp(v1, v2) or (
        rpmvercmp(r1, r2) if r1 and r2 else 0)


def news(old):
    """[{date, title, link}] published since the old snapshot."""
    start = datetime.strptime(old, "%Y/%m/%d").replace(tzinfo=timezone.utc)
    items = []
    for item in ET.fromstring(fetch(NEWS)).iter("item"):
        when = email.utils.parsedate_to_datetime(item.findtext("pubDate"))
        if when >= start:
            items.append({"date": when.date().isoformat(),
                          "title": item.findtext("title"),
                          "link": item.findtext("link").strip()})
    return items


def gitlab(path, **query):
    url = f"{GITLAB}/{path}"
    if query:
        url += "?" + urllib.parse.urlencode(query)
    return json.loads(fetch(url))


def bugs(old, bases):
    """Open critical/high bugs reported since OLD for the given pkgbases."""
    group = urllib.parse.quote(PACKAGES_GROUP, safe="")
    since = datetime.strptime(old, "%Y/%m/%d").strftime("%Y-%m-%dT00:00:00Z")
    found = {}
    for label in BUG_LABELS:
        page = 1
        while True:
            items = gitlab(f"groups/{group}/issues", state="opened", labels=label,
                           created_after=since, scope="all", per_page=100, page=page)
            for it in items:
                ref = it.get("references", {}).get("full", "")
                base = ref.rsplit("/", 1)[-1].split("#", 1)[0]
                if base in bases:
                    found[it["web_url"]] = {
                        "url": it["web_url"], "title": it["title"],
                        "package": base, "severity": label.split("-", 1)[1],
                        "created": it["created_at"][:10]}
            if len(items) < 100:
                break
            page += 1
    return sorted(found.values(), key=lambda b: (b["severity"], b["package"]))


def bug_fixed(url, new):
    """Is the bug of this link closed, before the day of the NEW snapshot?"""
    m = re.match(r"https://gitlab\.archlinux\.org/(.+?)/-/(?:issues|work_items)/(\d+)", url)
    if not m:
        return None
    project = urllib.parse.quote(m.group(1), safe="")
    it = gitlab(f"projects/{project}/issues/{m.group(2)}")
    if it.get("state") != "closed" or not it.get("closed_at"):
        return False
    return it["closed_at"][:10].replace("-", "/") < new


def lines(path):
    if not path or not Path(path).exists():
        return []
    return [l.strip() for l in Path(path).read_text().splitlines() if l.strip()]


def report(args):
    old, new = args.old, args.new
    before, after = ours(old), ours(new)
    changes = []
    for name in sorted(set(before) | set(after)):
        a = before.get(name, {}).get("version", "(new)")
        b = after.get(name, {}).get("version", "(removed)")
        if a != b:
            big = a[0] != "(" and b[0] != "(" and major(name, a) != major(name, b)
            changes.append({"package": name, "from": a, "to": b,
                            "important": name in IMPORTANT, "major": big})
    changed_bases = {after[c["package"]]["base"] for c in changes if c["package"] in after}

    errors = []
    acknowledged = set(lines(args.acknowledged))
    try:
        items = news(old)
    except Exception as e:
        items = []
        errors.append(f"Could not read the Arch news ({e}): check {NEWS} by hand.")
    for it in items:
        it["acknowledged"] = it["link"] in acknowledged
    # Without the news or the bug tracker nobody knows what changes: a
    # failed check is a problem too.
    unchecked = bool(errors)
    try:
        found = bugs(old, changed_bases)
    except Exception as e:
        found = []
        unchecked = True
        errors.append(f"Could not read the Arch bug tracker ({e}).")
    accepted = []
    for url in lines(args.accepted):
        try:
            # On testing already (OLD), or only in the snapshot proposed (NEW).
            now, fixed = bug_fixed(url, old), bug_fixed(url, new)
        except Exception as e:
            now = fixed = None
            errors.append(f"Could not read {url} ({e}).")
        accepted.append({"url": url, "fixed_on_testing": now, "fixed": fixed})

    blocking_news = [it for it in items if not it["acknowledged"]]
    problem = bool(blocking_news or found or unchecked)
    state = {"old": old, "new": new, "problem": problem, "unchecked": unchecked,
             "news": items, "bugs": found, "changes": changes,
             "accepted": accepted, "errors": errors}
    if args.state:
        Path(args.state).write_text(json.dumps(state, indent=2))

    out = [f"## Arch news since {old}", ""]
    if items:
        for it in items:
            mark = "acknowledged" if it["acknowledged"] else "**not acknowledged yet**"
            out.append(f"- {it['date']}: [{it['title']}]({it['link']}) ({mark})")
    else:
        out.append("None.")
    out += ["", "## Open critical and high bugs of the packages that change", ""]
    if found:
        out += [f"- {b['severity']}, {b['package']}: [{b['title']}]({b['url']}) ({b['created']})"
                for b in found]
    else:
        out.append("None.")
    if accepted:
        out += ["", "## Accepted bugs (shipped for a critical security fix)", ""]
        for a in accepted:
            word = ("fixed on testing already" if a["fixed_on_testing"] else
                    {True: "fixed in this snapshot", False: "**still not fixed**",
                     None: "unknown"}[a["fixed"]])
            out.append(f"- {a['url']}: {word}")
    if errors:
        out += ["", "## Could not check", ""] + [f"- {e}" for e in errors]
    out += ["", f"## Packages of XeeonOS that change ({len(changes)} of {len(after)})", ""]
    if changes:
        out += ["| | Package | From | To |", "|---|---|---|---|"]
        for c in sorted(changes, key=lambda c: (not c["important"], not c["major"], c["package"])):
            notes = (["important"] if c["important"] else []) + (["new major version"] if c["major"] else [])
            mark = ("⚠️ " if c["important"] and c["major"] else "") + ", ".join(notes)
            out.append(f"| {mark} | {c['package']} | {c['from']} | {c['to']} |")
    else:
        out.append("None.")
    print("\n".join(out))
    return 10 if problem else 0


def security(args):
    wanted_sev = {s.strip().lower() for s in args.severity.split(",")}
    images = dict(x.split("=", 1) for x in args.image)
    sources = dict(x.split("=", 1) for x in args.source)
    groups = json.loads(fetch(SECURITY))
    result = {}
    for image, date in images.items():
        pkgs = ours(date)
        hits = []
        for g in groups:
            if str(g.get("severity", "")).lower() not in wanted_sev or not g.get("fixed"):
                continue
            mine = [p for p in g.get("packages", []) if p in pkgs
                    and vercmp(pkgs[p]["version"], g["fixed"]) < 0]
            if not mine:
                continue
            fixed_in = []
            for name, sdate in sources.items():
                spkgs = read_db(sdate)
                if all(p in spkgs and vercmp(spkgs[p]["version"], g["fixed"]) >= 0 for p in mine):
                    fixed_in.append(name)
            hits.append({"group": g["name"], "severity": g["severity"],
                         "type": g.get("type", ""), "packages": mine,
                         "installed": pkgs[mine[0]]["version"], "fixed": g["fixed"],
                         "issues": g.get("issues", []), "fixed_in": fixed_in,
                         "link": f"https://security.archlinux.org/{g['name']}"})
        result[image] = {"snapshot": date, "advisories": hits}
    if args.state:
        Path(args.state).write_text(json.dumps(result, indent=2))
    out = []
    for image, r in result.items():
        out += [f"## {image} (Arch snapshot {r['snapshot']})", ""]
        if not r["advisories"]:
            out += ["Nothing to fix.", ""]
            continue
        out += ["| Advisory | Severity | Packages | Installed | Fixed in | Fix available in |",
                "|---|---|---|---|---|---|"]
        for h in r["advisories"]:
            out.append(f"| [{h['group']}]({h['link']}) | {h['severity']} | {', '.join(h['packages'])} "
                       f"| {h['installed']} | {h['fixed']} | {', '.join(h['fixed_in']) or 'not yet'} |")
        out.append("")
    print("\n".join(out))
    return 0


def main():
    ap = argparse.ArgumentParser(description=__doc__,
                                 formatter_class=argparse.RawDescriptionHelpFormatter)
    sub = ap.add_subparsers(dest="cmd", required=True)
    r = sub.add_parser("report")
    r.add_argument("old")
    r.add_argument("new")
    r.add_argument("--acknowledged")
    r.add_argument("--accepted")
    r.add_argument("--state")
    s = sub.add_parser("security")
    s.add_argument("--image", action="append", required=True)
    s.add_argument("--source", action="append", default=[])
    s.add_argument("--severity", default="Critical,High")
    s.add_argument("--state")
    args = ap.parse_args()
    return report(args) if args.cmd == "report" else security(args)


if __name__ == "__main__":
    sys.exit(main())
