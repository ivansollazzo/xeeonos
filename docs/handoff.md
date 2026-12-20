# XeeonOS: how to carry on alone

A guide for Ivan (updated on 9 December 2026): the state of the project, the
everyday work, versions and channels, what is left to do.

## Where we are

- **Base system** (phase 1): sealed image (`/usr` erofs + dm-verity), signed
  A/B updates from ghcr (`xctl update`), automatic return to the previous
  version, channels (`xctl channel`), installation from the ISO, Recovery,
  LUKS2 encryption, data snapshots, firewall. Tried live on the ThinkPad
  T14 AMD.
- **Secure Boot and TPM** (phase 2): published builds are signed with your
  key, which enrolls itself at the first boot after installation. The
  ThinkPad runs with Secure Boot on and TPM unlock; the update signing key
  has a copy off the PC.
- **Desktop** (phase 3): GNOME on Wayland with GDM, PipeWire audio,
  Bluetooth; module `tools` (SSH, server off, `xctl ssh-server on|off`;
  FUSE 2 for AppImages); system extensions (`xctl extensions`: flatpak and
  printing included; the optional ones, podman, distrobox, docker, rocm,
  rocm-sdk and the T14 touchpad, in the repository `xeeonos/extensions`).
- **Releases**: `testing` and `stable`, moved by a calendar of workflows
  (below). Stable so far: 26.11.1, 26.11.2, 26.12.1, 26.12.2,
  26.12.3.
- **`.xapp` apps**: optional extension `xapp` of `xeeonos/extensions`, on
  testing only. It works (signed format, sandbox, permissions, `xapp
  create` wizard), but development is **paused** since 3 December 2026: it
  is fixed only if it breaks. The recipes live in `xeeonos/xapplications`.

Everything has its own page in `docs/`: `modules.md` is the index of the
modules, `extensions.md` of the extensions.

## Everyday work

1. One branch per change, starting from `testing`.
2. A pull request to `testing` (for a fix already out on stable, then a
   backport to `stable`). The CI (`.github/workflows/build.yml`) builds
   everything and runs one test per feature (`tools/ci/<name>.sh`), in
   parallel: about an hour and a half.
3. If a test fails: open the job and read the end of the log (the virtual
   machine's console is copied there; the full logs are in the artifacts
   `serial-logs-<test>`). Fix it and push: the CI starts again.
   - If only tests or documentation changed after a **failed or
     cancelled** run, the CI reuses the images and only runs the tests
     again (much faster). A push cancels the running run: fix as soon as
     you understand the problem, without waiting for the other tests.
   - In pull requests only the tests touched by the change really run
     (`tools/ci/affects.txt`); the others turn green at once. After the
     merge, on the branch, all of them always run.
   - A test that fails by chance: "Re-run failed jobs", once only.
4. All green: "Ready for review" → "Merge pull request" → "Confirm merge" →
   "Delete branch".
5. After the merge, the CI of `testing` publishes the new version on
   `ghcr.io/xeeonos/core:testing`, signed.

A new test: a script in `tools/ci/`, a line in the matrix of `build.yml`, a
line in `tools/ci/README.md`, and after the merge its name ("Test <name>")
among the required checks of the ruleset of the branches `testing` and
`stable` (Settings → Rules → Rulesets).

To try an image by hand: download the artifact `disk-image` or
`xeeonos-iso` of the run and start it in a UEFI virtual machine.

## The calendar (Arch snapshot and stable)

Nothing needs a click any more ([updates.md](updates.md#arch-snapshots)
has the details). Times are in Rome:

| When | Workflow | What |
|---|---|---|
| Tuesday 22:00 | **Update Arch snapshot** | testing moves to Monday's Arch snapshot |
| Every other Monday 19:00, from 2026-12-21 | **Create new stable** | stable gets the newest green testing commit whose snapshot has been on testing for at least 5 days |
| Every day, and whenever a testing build turns green | **Security check** | Critical and High security fixes: testing at once, then stable as an extra version |

Each one opens a pull request that merges itself when its CI is green
and publishes; red CI publishes nothing (and GitHub tells you the run
failed). The pull request to stable is merged only after its own Build
has finished green (stable-merge.yml), not by GitHub's auto-merge.

**What you get, as GitHub issues** (they notify you, and you are assigned):

- `arch-news`: Arch published news since the current snapshot. The
  weekly update stays on the old snapshot until you read it. Read it, make
  a pull request to testing if XeeonOS needs a change, then **close the
  issue**: from the next Tuesday the news no longer holds anything back
  (or run Update Arch snapshot by hand).
- `arch-bug`: an open critical/high Arch bug of a package that would
  change holds the snapshot back. Nothing to do: the workflow closes it when
  the bug no longer holds it back.
- `security`: a security update is on its way. Nothing to do: it closes
  by itself once testing and stable both have the fix. **Except** when Arch
  news or bugs hold it back: then a comment on the issue asks you to
  decide. Wait (it goes out by itself once nothing holds it back), or ship
  it now: Actions → Update Arch snapshot → "Run workflow" with the date in
  the comment and `accept_problems` on.
- `accepted-bug`: a security fix you shipped together with a known Arch
  bug. Every later snapshot update checks it: it closes the issue once
  testing is on a snapshot with the fix, and comments otherwise.
- `stable-waits`: testing has accepted bugs, so stable does not move by
  itself. Try testing on your PC, then **close the issue**: stable starts
  at once. Or leave it: once the bugs are fixed on testing, stable goes
  by itself.

**By hand**, when you want: Actions → **Update Arch snapshot** → "Run
workflow" (a date `YYYY/MM/DD`, or empty for the newest); Actions → **Create
new stable** → "Run workflow" on `testing` (testing as it is now).

The schedules run from the default branch (`stable`): a change to them
takes effect once it reaches stable.

The secret `XEEONOS_BOT_TOKEN` is needed (already set up): GitHub → your
avatar → Settings → Developer settings → Fine-grained tokens → Generate
new token; resource owner `xeeonos`, the repositories xeeonos/core and
xeeonos/extensions; permissions "Contents" and "Pull requests" read and
write. Then in the organization: Settings → Secrets and variables → Actions
→ New organization secret, name `XEEONOS_BOT_TOKEN`.

## Versions and channels

Versions follow the month (`YY.MM`: 26.11, in January 27.1). Branch =
channel (details in `docs/updates.md`):

| Branch | What | Versions |
|---|---|---|
| `testing` | what comes next: new features, new snapshots; every merge publishes | `26.12-testing.7` |
| `stable` | fixed versions, from testing or backports | `26.12.1`, `26.12.2` |

`testing` is where the work happens: new features and fixes go there with
a pull request; if a fix is also needed on stable, a second pull request
to `stable` (backport).

**Stable versions**: everything enters `stable` through a pull request,
and **every merge publishes**. The ordinary ones come from the calendar
above; the rest (xctl fixes, made with Claude Code) is a pull request made
for the purpose. Pull requests to stable run every test, plus the update
from today's stable version. At the merge, the workflow **Publish stable**
works out the number (`YY.MM.S`: S grows at every publication of the month,
then starts again: 26.12.1, 26.12.2, 27.1.1), builds, runs every test again
and, only if everything is green, publishes the signed version on the
channel `stable` and creates the GitHub release `v26.12.2` with the ISO
(marked "Latest"; it also creates the tag `v26.12.2`). Every merge on
`testing` puts its ISO in a pre-release (`v26.12-testing.7`): only the
newest stays. The releases carry the **network** ISO (only the live
system, about 750 MB: it downloads XeeonOS from the channel while
installing, Internet needed); the **full** ISO (2.6 GB, installs offline)
is over GitHub's 2 GB limit and stays in the run's artifact
`xeeonos-iso`. If something is red nothing comes out: "Re-run failed
jobs", or a new pull request with the fix to `stable`.

A system changes channel with `sudo xctl channel set testing` (or
`stable`), then `sudo xctl update`.

Extensions fit exactly one version: every published version has its own.
The optional ones are built and published by the repository
`xeeonos/extensions` (branches `testing` and `stable` as here), by itself,
every time XeeonOS publishes a version, and each one comes out as soon as
it is green: only it builds and publishes the optional ones, xeeonos builds
only the included ones. The tools that build and try extensions are one
set, in `tools/ext/` of this repository; the workflow `extension.yml` of
xeeonos/extensions uses them ([extensions.md](extensions.md)).

## The keys

- Update signing: secret `XEEONOS_SIGNING_KEY` + your copy. Fingerprint
  `58AE3043…A7ACBBA98DC0A7D8`. If you lose it, installed systems no longer
  accept updates: keep a copy off the PC.
- Secure Boot: secret `XEEONOS_SECUREBOOT_KEY` + your copy (certificate
  valid until 2046).
- Never put them in the repository or in a message.

## What is left to do

Done since December 2026: hidden boot menu (only XeeonOS + Recovery,
automatic return to the last good version; [boot-menu.md](boot-menu.md)),
the app XeeonOS Control Panel ([control-panel.md](control-panel.md)), delta updates
([updates.md](updates.md#delta-updates)), logo, Plymouth and quiet boot,
suspend then hibernate (`xctl power`), graphical installer, setup and
Recovery, video and keyboard drivers in the initrd, the calendar of Arch
snapshots and stable versions with the daily security check.

Still to do:

1. An updates page in GNOME Settings.
2. `.xapp`, when it resumes: a limited goal ("xapp 1.0"): ordinary apps
   (GTK, Qt, Firefox, VLC…), the hard ones (Steam, Electron) stay Flatpak;
   `xeeonos/xapplications` on `testing` with a few reference apps tried at
   every build; then xapp on stable, signed update feed, AppStream.

## Ideas and decisions taken (not to be reopened without a reason)

- Arch base with a dated snapshot, mkosi, A/B `/usr`, UKI, systemd-boot
  with three tries; no pacman in the image.
- Only Intel, AMD and Nouveau GPUs.
- NetworkManager; Btrfs on LUKS2 always (password off = empty key).
- Apps: minimal native ones, Flatpak and AppImage for the rest; `.xapp`
  paused (optional extension on testing).
- Extensions: included (in the image, Special), optional (downloaded,
  signed) or from a file (not verified, with a warning).
- Snapshots move only whole (never single packages), on the calendar or
  for a security fix.
- No backward compatibility needed while installs are fresh.
