# Updates

XeeonOS updates the whole system at once, A/B style: the new version is
written into the free `/usr` slot while the current one keeps running, and it
starts at the next restart. Nothing is installed automatically by default.

## What an update is

One directory of files per version, built by CI with `tools/mkupdate.sh`:

| File | Content |
| --- | --- |
| `xeeonos_<v>.efi` | Unified Kernel Image (kernel + initrd + command line with the verity hash of its `/usr`) |
| `xeeonos_<v>.usr-x86-64.<uuid>.raw.zst` | the `/usr` partition (erofs) |
| `xeeonos_<v>.usr-x86-64-verity.<uuid>.raw.zst` | its dm-verity hash tree |
| `SHA256SUMS`, `SHA256SUMS.gpg` | manifest and its GnuPG signature |
| `xeeonos_<v>.usr-x86-64.<uuid>.raw.chunks` | the same `/usr` in chunks, for delta updates |
| `xeeonos_<v>.usr-x86-64.<uuid>.raw.chunks-index` | the list of the chunks |
| `SHA256SUMS.delta`, `SHA256SUMS.delta.gpg` | manifest of the chunks and its signature |

The chunks have a manifest of their own because builds from before delta
updates download every file `SHA256SUMS` lists: they keep downloading the
whole image, as before, without the chunks.

## Where updates come from

Every push to `testing`, and every stable release, publishes its update to the GitHub container
registry as an OCI artifact, readable without login:

    ghcr.io/xeeonos/core:<version>   e.g. 27.1-2T3, 27.1.1-1S25
    ghcr.io/xeeonos/core:<channel>   testing, stable

Pull requests never publish.

## On the system

```sh
xctl status                      # version, channel, /usr slots
xctl update --check              # is there a newer version? (no root, no download)
sudo xctl update                 # install the newest version of the channel
xctl update --from /run/media/usb/update        # from a directory
xctl update --from http://server/xeeonos/       # from a web directory
xctl channel                     # show the channel
xctl channel list                # the channels published on the registry
sudo xctl channel set testing    # switch channel (stored in /etc/xeeonos/channel)
sudo xctl channel reset          # back to the channel of the running version
```

`xctl update` downloads only the signed manifest first (a few hundred bytes)
and checks its signature with the keys in `/usr/lib/xeeonos/update-keyring.gpg`.
The manifest names the version (`xeeonos_<version>.efi`) and its build code
(`xeeonos_<version>.build-<code>`). If that build is not newer than the
running one, or already failed to start on this computer, it stops there:
nothing else is downloaded. Otherwise it downloads the files the manifest
lists, checks their hashes, and only then runs `systemd-sysupdate`, which
writes them into the free slot (`/usr/lib/sysupdate.d/`). `--check` stops
after the version check.

### Build codes and changing channel

Every build has a **build code**, like macOS's: `2T15` = cycle 2, testing,
build 15 of the cycle (`S` stable, `D` a build that is not published). It is
written by `mkosi.postinst` into os-release (`XEEONOS_BUILD`, shown by `xctl
status` and Settings > About) and by `tools/mkupdate.sh` into the signed
manifest, so it is known before anything is downloaded. **An update is
installed only if its build is newer than the running one, whatever the
channel:** a higher cycle, or the same cycle and a higher count. The letter
only tells the channel; the version names (27.1.1-1S25, 27.1-2T3) are not
compared. Names without a code (26.12.7 and older) have no channel and
are older than any build with one.

- **Cycles.** A cycle ends when a stable made from a testing commit
  ("Create new stable") is really **published**: the publication marks the
  frozen testing commit (`refs/xeeonos/cycles/<n>`). That stable and its
  later fixes stay in cycle n; the next testing build starts n+1. The
  stable's code is reserved at the freeze; while its pull request is open,
  testing goes on in cycle n with higher counts, so a testing build never
  moves to a stable older than itself. A stable that is skipped (its pull request red, closed or never
  merged) marks nothing: testing stays in its cycle, and the count the
  stable took is only a gap. A backport stable (nothing new from testing,
  like 26.12.8) never ends a cycle: it stays in the cycle of the stable
  before it (0 for the stables before the codes). Merges, Arch snapshots and
  the month do not change it. `tools/test-build-code.sh` checks these cases.
- **Counts.** One per cycle, shared by testing and stable, starting at 1. A
  published build reserves its count when its build starts (job "Reserve the
  build code": it creates `refs/xeeonos/builds/<cycle>/<count>`, and creating
  a ref that exists fails), so no two builds get the same code. A failed or
  repeated build leaves a gap, which does no harm. Pull requests take the
  next count without reserving it.

**Names people read.** Settings, notifications, `xctl` and os-release's
`PRETTY_NAME` show `XeeonOS 27.1 (testing build)` for a testing build and
`XeeonOS 27.1.1` for a stable one; the code is shown apart as the **build
number** ("Numero build" in Italian). Where two testing builds of the same
month meet, the build number tells them apart ("Build number 2T4 · installed
now 2T3"), and notifications say "A new testing build is available". The
rule is in `version::display` (xctl), `tools/display-name.sh` (PRETTY_NAME,
release titles), `xe_version_display` (Settings), `displayVersion` (XeeonOS
Shell) and the update notifier: change them together. The files
`/var/lib/xeeonos/update-available` and `update-installed` hold the version
on the first line and its build code on the second.

| Build | Code |
|---|---|
| last testing of cycle 1 | 1T24 |
| stable 27.1.1, frozen from it (pull request open) | 1S25 |
| testing while that pull request is open | 1T26 |
| stable 27.1.1 published: first testing after it | 2T1 |
| (stable skipped instead: next testing) | (1T27) |
| stable 27.1.2, only a fix | 1S28 |

So after `sudo xctl channel set <channel>`, in both directions, XeeonOS moves
to the other channel as soon as it has a build newer than the running one,
and until then stays where it is and says so: from 1S25 to testing, 2T1 is
installed; from 2T1 to stable, 1S28 is not (a fix of the previous cycle),
the next stable of cycle 2 is.

Builds made before the codes (26.12.7 and earlier) have none and count as
older than any build with one; between two builds without one, the versions
are compared, as before. The first stable with a code is the backport
26.12.8 (`26.12.8-0S1`, cycle 0); 27.1.1 ends cycle 1.

systemd-boot (and systemd-sysupdate) sort versions by name, so a new build
whose name sorts lower than the running one would not start by itself:
`xctl update` sets it as the preferred boot entry (`bootctl set-preferred`,
UEFI variable `LoaderEntryPreferred`). systemd-boot starts it while it has
attempts left (boot counting, [rollback.md](rollback.md)); if all 3 fail it
skips it and starts the version left, as for any failed update. Once the new
version has started correctly, `xctl boot-menu --sync` forgets the preference.
Test channels (`tools/ci/channels.sh`) tries it on every change of these
parts.

## Delta updates

Most of `/usr` does not change from one version to the next, so `xctl
update` downloads only what is new (`xctl/crates/xctl-update/src/delta.rs`):

1. The build (`tools/mkupdate.sh` → `mkdelta`, `xctl/crates/mkdelta`) cuts the `/usr` image
   into content-defined chunks (FastCDC, 16 to 256 KiB, 64 KiB on average,
   `xctl/crates/xctl-delta`): the same files give the same chunks even when
   everything around them moved. It publishes every different chunk once,
   each compressed on its own (zstd -19), one after the other in `.chunks`,
   and their list in `.chunks-index`: the sha256 and length of every chunk
   in the order of the image, where it is in `.chunks`, and the sha256 of
   the whole image. `SHA256SUMS.delta` (signed) holds the hash of both.
2. `xctl update` checks the signature of `SHA256SUMS.delta`, downloads the
   index and checks its hash, then cuts the running `/usr` the same way. It
   reads it through its dm-verity device, so what it reads is checked by
   the kernel. The app shows "Comparing with the installed version…".
3. The chunks it does not have are downloaded as HTTP ranges of `.chunks`
   (neighbouring ones in one range, up to 16 MiB; all with one curl
   connection). From the registry, the address of the CDN behind it is
   asked once every 200 ranges.
4. The new image is rebuilt as `xeeonos_<v>.usr-x86-64.<uuid>.raw` (not
   compressed, zeros left as holes), each downloaded chunk checked against
   the index, and the whole image against the signed sha256. Then
   `systemd-sysupdate` writes it as usual (`20-usr.transfer` takes `.raw`
   as well as `.raw.zst`). The verity partition and the kernel are always
   downloaded whole (small, and they change entirely).

Anything that goes wrong (no chunks published, a server that does not send
parts of files, a hash that does not match, more than 80% of the image to
download anyway) makes it say why and download the whole image, as before.
`Delta=no` in `/etc/xeeonos/update.conf` turns delta updates off.

Measured on real images: an update within one Arch snapshot downloads
134 to 270 MiB instead of about 1750 MiB; a new Arch snapshot about 550 to
580 MiB.

Before writing the new version, `xctl update` takes a snapshot of the
settings and users' files ([snapshots.md](snapshots.md)). A timer runs
`xctl update --check` every day (`sudo xctl update --set-check-interval
6h|1d|7d|off` changes how often), then `xctl update --extensions --check`;
`xctl status` and the login message say when a new version is available
([maintenance.md](maintenance.md)). On the GNOME desktop a notification
says so too (or that system extensions have newer builds), and the Updates
page of Settings installs them with a progress bar
([settings.md](settings.md)).

## Channels and versions

The channel is the branch, with the same name everywhere (branch, `xctl
channel`, registry tag). Versions follow the month (YY.MM: 26.11, then 27.1
in January):

| Branch / channel | What | Versions |
|---|---|---|
| `testing` | What comes next: new features, new Arch snapshots; every merge is published | `27.1-2T3` |
| `stable` | Fixed versions; changes only through a pull request | `26.12.8-0S1`, `27.1.1-1S25` (before the build codes: `26.12.7`) |

**Everything enters stable through a pull request, and every merge is
published.** There are two ways in:

- **Ordinary updates**, by themselves (see "Arch snapshots" below):
  every Tuesday **Update Arch snapshot** moves `testing` to a new Arch
  snapshot; every other Monday **Create new stable**
  (`.github/workflows/release.yml`) freezes a green commit of testing in a
  branch `new-stable-<run>` and opens a pull request from it to `stable`.
  Both pull requests merge themselves when green. The one to stable waits
  for its own Build (`.github/workflows/stable-merge.yml`, label
  `stable-auto-merge`), never just for the checks its commit already has
  from testing. Create new stable can also be run by hand (Run workflow, on
  `testing`).
- **Everything else, by hand**: a pull request to `stable` made for the
  purpose: a fix of xctl or of the configuration taken from testing
  (cherry-pick, same Arch snapshot), or an urgent security update, which
  moves the whole Arch snapshot (never single packages).

A pull request to stable is built as the version it would become
(`26.12.9-1D4`: the next number from `tools/next-stable.sh` and a development code) and runs **every** test (none is skipped as
"not touched"), plus one more:

- **Test stable-update** (`tools/ci/stable-update.sh`): a disk made from the
  stable version published today, with some data and an optional extension
  turned on, updates itself to the pull request's build with its own xctl;
  the new version must start with the data and the extension.

The optional extensions are not built here: only
[xeeonos/extensions](https://github.com/xeeonos/extensions)
builds, tries and publishes them, for every published version.

When it is green and merged, `.github/workflows/stable.yml` publishes it by
itself:

1. works out the number YY.MM.S: the month of today, S one more than the
   last version of this month (tags `v26.12.*`); S grows at every
   publication (a new snapshot, something important, a backport);
2. builds that commit and runs everything again, the test above
   included (`build.yml`);
3. only if all are green: publishes the signed update as `26.12.2` and on
   the channel `stable`, and the GitHub release `v26.12.2` with the ISO
   (which tags the commit `v26.12.2`). If anything is red, nothing is
   published ("Re-run failed jobs" tries again). The optional extensions
   are then published by xeeonos/extensions, which builds them for every
   published version; `xctl update` waits for the ones turned on.

On `stable` a ruleset requires a pull request with every check green; nobody
pushes to it directly.

**Two ISOs.** The **full ISO** carries the system and installs offline; at
2.6 GB it is over GitHub's 2 GiB limit for release files, so it stays in
the run's artifact `xeeonos-iso` (14 days). The **network ISO** carries only
the live system (about 750 MB): `xctl install-system` downloads the system
from the channel the ISO was built for, the same signed files as an update
(it asks to set up the network if there is none). Both are tested
(`Test iso-install`).

**The network ISO is on GitHub Releases**, the one the tests installed from,
with `SHA256SUMS` signed by the update signing key (`SHA256SUMS.gpg`):

| Channel | Release | Kept |
|---|---|---|
| `testing` | pre-release `v27.1-2T3`, never "Latest" | only the newest (older testing pre-releases and their tags are deleted) |
| `stable` | release `v26.12.2`, marked "Latest" | all |

**Every release has a changelog**, against the previous version of the
same channel (testing against the previous testing build, stable against
the previous stable version), made at publication by
`tools/changelog.py`: the pull requests merged since then (each with the
items under the `## Changelog` heading of its description, see
`.github/pull_request_template.md`), the packages and Flatpak applications
added to or removed from the image, the Arch
snapshot (old → new) with the security advisories it fixes (any
severity), the Arch news in between, the important packages and new major
versions, every package that changes (folded), and the known issues (open
`accepted-bug` issues). It is the text of the GitHub release, and it is in
the summary of the publishing run.

GitHub takes files up to 2 GiB: a bigger network ISO would not be published
(the run shows a warning); it stays in the run's artifact `xeeonos-iso-net`.

**Extensions** fit exactly one version (`SYSEXT_LEVEL=<version>`, see
[extensions.md](extensions.md)): every published version has its own.

Updates only go forward, by build code (see "Build codes and changing
channel"): a channel whose newest build is older than the running one offers
nothing until it has a newer one.

### Arch snapshots

XeeonOS is built from a dated snapshot of the Arch Linux Archive
(`Snapshot=` in `mkosi.conf`). It moves by itself, on a fixed calendar
(times in Rome; GitHub's schedules are in UTC, so each workflow has a
winter and a summer schedule and `tools/rome-time.sh` keeps the right one):

| When | Workflow | What |
|---|---|---|
| Tuesday 22:00 | **Update Arch snapshot** (`snapshot.yml`) | testing moves to Monday's snapshot |
| Every other Monday 19:00, from 2026-12-21 | **Create new stable** (`release.yml`) | stable gets the newest green testing commit whose snapshot has been on testing for at least 5 days |
| Every day 06:30 (winter), and whenever a testing build turns green | **Security check** (`security.yml`) | security fixes, at once (below) |

**Before moving testing**, `tools/arch-snapshot.py report` checks:

- the **Arch news** published since the current snapshot: each one holds
  the snapshot back until it is read. It gets an issue labelled
  `arch-news`; close it once XeeonOS is ready for the news (with a pull
  request to testing if it needs a change);
- the **Arch bug tracker** (gitlab.archlinux.org): open bugs of severity
  critical or high, reported since the current snapshot, for a package of
  XeeonOS that changes. Each one holds the snapshot back and gets an issue
  labelled `arch-bug`, which the workflow closes by itself when the bug no
  longer holds it back.

If anything holds it back, testing stays on its snapshot that week, and
the run comments on the issues that hold it. A news feed or bug tracker
that cannot be read holds it back too: the run fails, so GitHub notifies
you, and says why. Otherwise the pull request
`arch-snapshot-testing` is opened with auto-merge: green, it merges and
testing publishes; red, nothing is published (the failed run notifies).

**Security.** Every day `tools/arch-snapshot.py security` compares the
advisories of the Arch security tracker (security.archlinux.org), severity
Critical or High, with the packages of testing and of stable:

1. testing lacks a fix that the newest Arch snapshot has: Update Arch
   snapshot runs at once with that snapshot;
2. stable lacks a fix that the newest green build of testing has: Create
   new stable runs at once with that commit, as an extra stable version
   (`26.12.3`), outside the two-week calendar. The check runs again each
   time a testing build turns green, so stable follows as soon as testing
   is ready.

Each advisory acted upon gets an issue labelled `security`, closed by
itself once neither branch is affected. Medium and low advisories wait for
the weekly update.

**A security update and a problem at the same time: you decide.** If Arch
news or bugs hold back the snapshot that has the fix (Critical or High
alike), nothing goes out by itself: the run comments on the `security`
issue what holds it back and how to ship anyway. Either wait (it goes out
by itself once nothing holds it back: news read, bug closed in Arch), or
ship it now: Actions → Update Arch snapshot → Run workflow with that date
and `accept_problems` on. The bugs shipped that way get an issue labelled
`accepted-bug`; every later Update Arch snapshot checks whether a snapshot
has the fix (the bug is closed in Arch before that day): it closes the
issue once testing is on such a snapshot (merged, not only proposed), and
comments on it otherwise.

**Stable waits for an OK while testing has accepted bugs.** As long as an
`accepted-bug` issue is open, neither the calendar nor the security check
moves stable: they open an issue labelled `stable-waits` instead. Closing
it is the OK (Create new stable runs at once, with the newest green testing
build); running Create new stable by hand is an OK too. If you leave it
open, the Update Arch snapshot run that closes the last `accepted-bug`
issue (its fix is on testing) closes it and starts Create new stable by
itself.

**Notifications.** The issues are opened by the workflows' own token, so
they notify the owner of the repository (who is assigned to them): only
when something holds a snapshot back, when a security update goes out or
needs your decision, when stable waits for your OK, or when an accepted
bug is still not fixed. The pull requests are opened with
`XEEONOS_BOT_TOKEN` (pull requests opened with the workflow's own token
would not start the CI).

**By hand.** Actions → Update Arch snapshot → Run workflow (a date, or
empty for the newest); Actions → Create new stable → Run workflow on
`testing` (testing as it is now, or the commit the calendar would take).
Arch supports only whole upgrades: XeeonOS always moves the whole
snapshot, never single packages.

Scheduled workflows run from the default branch (`stable`): a change to a
schedule takes effect once it reaches stable.

## Signing key

The current key is **XeeonOS updates**, fingerprint
`58AE 3043 5152 8B13 481B  1317 A7AC BBA9 8DC0 A7D8` (ed25519), committed in
`mkosi.conf.d/xctl/mkosi.extra/usr/lib/xeeonos/update-keyring.gpg`.

### One-time setup (done)

Updates are only published once the signing key exists. On your own computer:

```sh
gpg --quick-gen-key "XeeonOS updates" ed25519 sign never   # no passphrase
gpg --armor --export-secret-keys "XeeonOS updates"          # -> repository secret
gpg --export "XeeonOS updates" > update-keyring.gpg        # -> public key
```

1. Save the armored secret key as the repository secret `XEEONOS_SIGNING_KEY`
   (Settings → Secrets and variables → Actions).
2. Commit the public key as
   `mkosi.conf.d/xctl/mkosi.extra/usr/lib/xeeonos/update-keyring.gpg`.
3. After the first publish, make the `xeeonos` package public (GitHub →
   Packages → xeeonos → Package settings → Change visibility).

Images built before step 2 carry no key and can only be updated with
`xctl update --keyring <file>`.

## Tests

CI builds every change twice (version N and N+1), boots N, updates it to N+1
over HTTP with a throwaway key, and boots again to check that N+1 runs from
the other slot (`tools/ci/update.sh`). Against a source holding only the
signed manifest (no images), `--check` must report the new version before the
update, and once updated both `--check` and `xctl update` must say "up to
date": had they tried to download anything, they would have failed. Rollback tests follow (see [rollback.md](rollback.md)).
