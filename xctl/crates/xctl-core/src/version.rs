//! XeeonOS versions and channels.
//!
//! A version is named like `27.1-2T3` (testing), `27.1.1-1S25` (stable)
//! or `27.1-2D7` (not published). The name is the month (YY.MM; YY.MM.S for a stable release),
//! `-` and the build code (`BuildCode`). It names the files, the partitions,
//! the tags on the registry and on GitHub. Builds made before the codes were
//! in the name are called `26.12-testing.7`, `26.12.7`, `26.12-dev.3` or
//! `26.12.3-rc.5`: xctl understands both forms.

use std::cmp::Ordering;
use std::collections::HashMap;
use std::fs;

use crate::util::Result;

/// Read `/usr/lib/os-release` (or another file in the same format) into a
/// map of KEY -> value, removing the quotes around values.
pub fn read_os_release(path: &str) -> Result<HashMap<String, String>> {
    let text = fs::read_to_string(path)?;
    Ok(parse_os_release(&text))
}

pub fn parse_os_release(text: &str) -> HashMap<String, String> {
    text.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .filter_map(|l| l.split_once('='))
        .map(|(k, v)| {
            (
                k.to_string(),
                v.trim_matches(|c| c == '"' || c == '\'').to_string(),
            )
        })
        .collect()
}

/// The version of the running system (IMAGE_VERSION in os-release), if it
/// has one.
pub fn running() -> Option<String> {
    read_os_release(crate::config::OS_RELEASE)
        .ok()?
        .remove("IMAGE_VERSION")
}

/// The build code of the running system (XEEONOS_BUILD in os-release, or
/// the one in its name), if it has one. See `BuildCode`.
pub fn running_build() -> Option<String> {
    let mut os = read_os_release(crate::config::OS_RELEASE).ok()?;
    os.remove("XEEONOS_BUILD")
        .filter(|b| BuildCode::parse(b).is_some())
        .or_else(|| code_of(os.get("IMAGE_VERSION")?).map(str::to_string))
}

/// The build code in a technical name (`27.1-2T3` -> `2T3`), for the names
/// that carry one.
pub fn code_of(version: &str) -> Option<&str> {
    let (_, code) = version.split_once('-')?;
    BuildCode::parse(code).map(|_| code)
}

/// The name people read (Settings, notifications, xctl): the technical name
/// (`27.1-2T3`, `26.12-testing.481`) becomes `27.1 (testing build)`, a
/// stable (`27.1.1-1S25`, `26.12.7`) `27.1.1`, a development build with a
/// code (`27.1-2D7`) `27.1 (development build)`. Builds made before the
/// codes for tests (`26.12-dev.3`, `26.12.8-rc.4`) keep their name. The
/// build number goes on its own line or after a comma (`labeled`).
///
/// The same rule is in tools/display-name.sh (os-release PRETTY_NAME, the
/// titles of the releases), Settings (xe-updates.c), XeeonOS Shell
/// (extension.js), the update notifier and the assistant: change them
/// together.
pub fn display(version: &str) -> String {
    let (base, _) = version.split_once('-').unwrap_or((version, ""));
    match (channel_of(version).as_deref(), code_of(version)) {
        (Some("testing"), _) => format!("{base} (testing build)"),
        (Some("stable"), _) => base.to_string(),
        (None, Some(code)) if code.contains('D') => format!("{base} (development build)"),
        _ => version.to_string(),
    }
}

/// The readable name with the build number, when it is known:
/// `27.1 (testing build), build number 2T3`.
pub fn labeled(version: &str, code: Option<&str>) -> String {
    match code.or(code_of(version)) {
        Some(code) => format!("{}, build number {code}", display(version)),
        None => display(version),
    }
}

/// `labeled` as the subject of a sentence: `XeeonOS {subject} is installed`
/// reads "XeeonOS 27.1 (testing build), build number 2T3, is installed".
pub fn subject(version: &str, code: Option<&str>) -> String {
    match code.or(code_of(version)) {
        Some(_) => format!("{},", labeled(version, code)),
        None => display(version),
    }
}

/// The build code of `version` as the manifest tells it: its marker file
/// (`build_in`), or else the code in its name.
pub fn code_in(names: &[String], version: &str) -> Option<String> {
    // The signed manifest first: it is what the build says about itself (and
    // what test channels changes); the name is the fallback.
    build_in(names, version).or_else(|| code_of(version).map(str::to_string))
}

/// The build code of `version` in the list of files of a signed manifest:
/// the build adds a small file `xeeonos_<version>.build-<code>`, so that the
/// code is known before anything else is downloaded.
pub fn build_in(names: &[String], version: &str) -> Option<String> {
    let prefix = format!("xeeonos_{version}.build-");
    names
        .iter()
        .filter_map(|n| n.strip_prefix(&prefix))
        .find(|code| BuildCode::parse(code).is_some())
        .map(str::to_string)
}

/// A build code, like macOS's: `2T15` = cycle 2, testing (T; S stable, D a
/// build that is not published), build 15 of the cycle (tools/build-code.sh).
///
/// The cycle goes up by one on testing every time a testing commit is frozen
/// to become the next stable ("Create new stable"); that stable and its
/// later fixes stay in the old cycle. The count starts again at 1 in every
/// cycle and is shared by testing and stable. Newer means: a higher cycle,
/// or the same cycle and a higher count. The letter only tells the channel.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct BuildCode {
    pub cycle: u64,
    pub count: u64,
}

impl BuildCode {
    pub fn parse(code: &str) -> Option<BuildCode> {
        let letter = code.find(|c: char| !c.is_ascii_digit())?;
        let (cycle, rest) = code.split_at(letter);
        let digits = rest.find(|c: char| c.is_ascii_digit())?;
        let (letters, count) = rest.split_at(digits);
        if cycle.is_empty() || !letters.chars().all(|c| c.is_ascii_uppercase()) {
            return None;
        }
        if !is_number(count) {
            return None;
        }
        Some(BuildCode {
            cycle: cycle.parse().ok()?,
            count: count.parse().ok()?,
        })
    }
}

/// Is the build `new` newer than the running `current`? By build code
/// (`BuildCode`), not by version name: an update is installed only when its
/// build is newer, whatever the channel. So after a change of channel
/// (xctl channel set), nothing is installed until the chosen channel has a
/// build newer than the running one, in both directions.
///
/// Builds made before the codes have none, and are older than any build with
/// one: a running system without one takes any build with a code as newer,
/// a system with one never installs a build without one (26.12.7, offered
/// to a testing build with a code, would go back in time). Between two
/// builds without one, by version, as before.
pub fn compare_builds(
    new: &str,
    new_build: Option<&str>,
    current: &str,
    current_build: Option<&str>,
) -> Ordering {
    if new == current {
        return Ordering::Equal;
    }
    let parse = |b: Option<&str>| b.and_then(BuildCode::parse);
    let (new_code, current_code) = (
        parse(new_build).or_else(|| parse(code_of(new))),
        parse(current_build).or_else(|| parse(code_of(current))),
    );
    match (new_code, current_code) {
        (Some(n), Some(c)) => n.cmp(&c).then_with(|| compare(new, current)),
        (Some(_), None) => Ordering::Greater,
        (None, Some(_)) => Ordering::Less,
        (None, None) => compare(new, current),
    }
}

/// The channels, which are also the branches and the tags on the registry:
/// `testing` (what comes next: new features, new Arch snapshots) and
/// `stable` (fixed versions, published by hand).
pub const CHANNELS: [&str; 2] = ["stable", "testing"];

/// The channel a version belongs to (its tag on the registry):
///
/// | version                  | channel        |
/// |--------------------------|----------------|
/// | `27.1-2T3`               | `testing`      |
/// | `27.1.1-1S25`            | `stable`       |
/// | `27.1-2D7`               | none           |
/// | `26.12-testing.7`        | `testing`      |
/// | `26.12.2`                | `stable`       |
/// | `26.11-dev.8`, `-rc.3`   | none           |
///
/// `Option<String>` is Rust's way of saying "maybe a value": `Some(..)` or
/// `None`. Builds that are not published have no channel.
pub fn channel_of(version: &str) -> Option<String> {
    let (number, rest) = match version.split_once('-') {
        Some((n, r)) => (n, Some(r)),
        None => (version, None),
    };
    let parts: Vec<&str> = number.split('.').collect();
    if parts.iter().any(|p| !is_number(p)) {
        return None;
    }
    if let Some(code) = code_of(version) {
        let letter = code.trim_start_matches(|c: char| c.is_ascii_digit());
        return match (letter.chars().next(), parts.len()) {
            (Some('T'), 2) => Some("testing".to_string()),
            (Some('S'), 3) => Some("stable".to_string()),
            _ => None,
        };
    }
    match rest.map(|r| r.split('.').next().unwrap_or_default()) {
        // YY.MM.S
        None if parts.len() == 3 => Some("stable".to_string()),
        Some("testing") if parts.len() == 2 => Some("testing".to_string()),
        _ => None,
    }
}

/// Is `name` a channel users can choose?
pub fn is_valid_channel(name: &str) -> bool {
    CHANNELS.contains(&name)
}

fn is_number(s: &str) -> bool {
    !s.is_empty() && s.chars().all(|c| c.is_ascii_digit())
}

/// Compare two versions the way people expect: numbers by value, so that
/// `26.12-testing.12` is newer than `26.12-testing.9`.
///
/// First the number (`26.12.3`), then the part after `-`: a stable version
/// is newer than the builds made for it (`26.12.3` > `26.12.3-rc.5`).
///
/// Each part is cut into runs of digits and runs of other characters; runs
/// of digits compare as numbers, the rest as text. A part that is a prefix
/// of the other is older (`1.0` < `1.0.1`).
pub fn compare(a: &str, b: &str) -> Ordering {
    let (release_a, pre_a) = split_pre(a);
    let (release_b, pre_b) = split_pre(b);
    compare_runs(release_a, release_b).then_with(|| match (pre_a, pre_b) {
        (None, None) => Ordering::Equal,
        (None, Some(_)) => Ordering::Greater,
        (Some(_), None) => Ordering::Less,
        (Some(pa), Some(pb)) => compare_runs(pa, pb),
    })
}

/// `26.12.3-rc.5` -> (`26.12.3`, Some(`rc.5`)).
fn split_pre(v: &str) -> (&str, Option<&str>) {
    match v.split_once('-') {
        Some((release, pre)) => (release, Some(pre)),
        None => (v, None),
    }
}

fn compare_runs(a: &str, b: &str) -> Ordering {
    let (mut a, mut b) = (a, b);
    loop {
        match (a.is_empty(), b.is_empty()) {
            (true, true) => return Ordering::Equal,
            (true, false) => return Ordering::Less,
            (false, true) => return Ordering::Greater,
            _ => {}
        }
        let (ra, rest_a) = split_run(a);
        let (rb, rest_b) = split_run(b);
        let both_digits = ra.as_bytes()[0].is_ascii_digit() && rb.as_bytes()[0].is_ascii_digit();
        let ord = if both_digits {
            // Compare numbers without parsing (no overflow on long numbers):
            // without leading zeros, the longer number is bigger.
            let (na, nb) = (ra.trim_start_matches('0'), rb.trim_start_matches('0'));
            na.len().cmp(&nb.len()).then(na.cmp(nb))
        } else {
            ra.cmp(rb)
        };
        if ord != Ordering::Equal {
            return ord;
        }
        (a, b) = (rest_a, rest_b);
    }
}

/// Split off the first run of digits, or of non-digits, from a non-empty string.
fn split_run(s: &str) -> (&str, &str) {
    let digits = s.as_bytes()[0].is_ascii_digit();
    let end = s
        .find(|c: char| c.is_ascii_digit() != digits)
        .unwrap_or(s.len());
    s.split_at(end)
}

// Tests: run them with `cargo test`.
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn channels() {
        assert_eq!(channel_of("26.12-testing.7").as_deref(), Some("testing"));
        assert_eq!(channel_of("26.12.2").as_deref(), Some("stable"));
        assert_eq!(channel_of("27.1.1").as_deref(), Some("stable"));
        assert_eq!(channel_of("26.11-dev.8"), None);
        assert_eq!(channel_of("26.11-rc.3"), None);
        assert_eq!(channel_of("26.11.3-rc.5"), None);
        assert_eq!(channel_of("26.12"), None);
        assert_eq!(channel_of("26.12.1-testing.3"), None);
        assert_eq!(channel_of("unknown"), None);
        assert_eq!(channel_of("27.1-2T3").as_deref(), Some("testing"));
        assert_eq!(channel_of("27.1.1-1S25").as_deref(), Some("stable"));
        assert_eq!(channel_of("27.1-2D7"), None);
        assert_eq!(channel_of("27.1.1-2T3"), None);
        assert_eq!(channel_of("27.1-1S25"), None);
    }

    #[test]
    fn valid_channels() {
        for ok in ["testing", "stable"] {
            assert!(is_valid_channel(ok), "{ok}");
        }
        for bad in [
            "",
            "experimental",
            "beta",
            "1.0-stable",
            "stable/../",
            "Stable",
        ] {
            assert!(!is_valid_channel(bad), "{bad}");
        }
    }

    #[test]
    fn build_order() {
        use Ordering::*;
        let b = |c: &str| BuildCode::parse(c).unwrap();
        assert_eq!(
            b("2T15"),
            BuildCode {
                cycle: 2,
                count: 15
            }
        );
        assert_eq!(
            b("12S1"),
            BuildCode {
                cycle: 12,
                count: 1
            }
        );
        for bad in ["", "15", "T15", "2T", "2t15", "2T15x", "2-15"] {
            assert_eq!(BuildCode::parse(bad), None, "{bad}");
        }
        // The letter does not count.
        assert!(b("1S25") > b("1T24"));
        assert!(b("2T1") > b("1S26"));
        // From stable to testing: the testing build is newer, although its
        // version sorts lower.
        assert_eq!(
            compare_builds("26.12-testing.481", Some("2T3"), "26.12.7", Some("1S26")),
            Greater
        );
        // From testing to stable: a fix of the previous cycle, published
        // later, is not newer.
        assert_eq!(
            compare_builds("27.1.2", Some("1S26"), "27.1-testing.515", Some("2T1")),
            Less
        );
        // The stable made from the frozen commit is newer than the testing
        // builds before it.
        assert_eq!(
            compare_builds("27.1.1", Some("1S25"), "26.12-testing.500", Some("1T24")),
            Greater
        );
        assert_eq!(
            compare_builds("26.12.7", Some("1S1"), "26.12.7", Some("1S1")),
            Equal
        );
        // Running a build without a code (made before them).
        assert_eq!(
            compare_builds("26.12-testing.481", Some("1T5"), "26.12.7", None),
            Greater
        );
        // Offered a build without a code: older, whatever its version.
        assert_eq!(
            compare_builds("26.12.7", None, "26.12-testing.481", Some("1T5")),
            Less
        );
        assert_eq!(
            compare_builds("26.12-testing.3", None, "26.12.7", None),
            Less
        );

        let names: Vec<String> = [
            "xeeonos_26.12.7.efi",
            "xeeonos_26.12.7.build-1S26",
            "SHA256SUMS",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        assert_eq!(build_in(&names, "26.12.7").as_deref(), Some("1S26"));
        assert_eq!(build_in(&names, "26.12.8"), None);
    }

    #[test]
    fn codes_in_names() {
        use Ordering::{Greater, Less};
        assert_eq!(display("27.1-2T3"), "27.1 (testing build)");
        assert_eq!(display("27.1.1-1S25"), "27.1.1");
        assert_eq!(display("27.1-2D7"), "27.1 (development build)");
        assert_eq!(display("26.12-testing.481"), "26.12 (testing build)");
        assert_eq!(display("26.12.7"), "26.12.7");
        assert_eq!(display("26.12-dev.4"), "26.12-dev.4");
        assert_eq!(display("26.12.8-rc.4"), "26.12.8-rc.4");
        assert_eq!(
            subject("26.12-testing.481", Some("1T5")),
            "26.12 (testing build), build number 1T5,"
        );
        assert_eq!(labeled("27.1.1-1S25", None), "27.1.1, build number 1S25");
        assert_eq!(subject("26.12-dev.4", None), "26.12-dev.4");
        assert_eq!(code_of("27.1-2T3"), Some("2T3"));
        assert_eq!(code_of("26.12-testing.3"), None);
        // The code in the name decides, also against an old name.
        assert_eq!(
            compare_builds("27.1-2T3", None, "26.12-testing.481", None),
            Greater
        );
        assert_eq!(compare_builds("27.1.2-1S30", None, "27.1-2T3", None), Less);
        assert_eq!(
            compare_builds("27.1-2T3", None, "26.12.7", Some("1S26")),
            Greater
        );
    }

    #[test]
    fn version_order() {
        use Ordering::*;
        assert_eq!(compare("26.12-testing.12", "26.12-testing.9"), Greater);
        assert_eq!(compare("26.12-testing.12", "26.12-testing.12"), Equal);
        assert_eq!(compare("26.12-dev.8", "26.12-dev.8.1"), Less);
        assert_eq!(compare("1.10.0", "1.9.9"), Greater);
        assert_eq!(compare("2.0.0", "10.0.0"), Less);
        assert_eq!(compare("26.12.10", "26.12.9"), Greater);
        assert_eq!(compare("27.1.1", "26.12.3"), Greater);
        assert_eq!(compare("26.12-testing.3", "26.11-testing.40"), Greater);
        // A stable version is newer than the builds made for it, older than
        // those made for the next one.
        assert_eq!(compare("26.12.3", "26.12.3-rc.5"), Greater);
        assert_eq!(compare("26.12.3", "26.12.4-rc.1"), Less);
        // A pull request to stable builds the next number as -rc.<run>.
        assert_eq!(compare("26.11.2", "26.11.3-rc.5"), Less);
        assert_eq!(compare("26.11.3-rc.5", "26.11.3-rc.5.1"), Less);
        assert_eq!(compare("26.11.3-rc.5", "26.11.3"), Less);
        assert_eq!(compare("27.1.1-rc.3", "26.12.4-rc.9"), Greater);
    }

    #[test]
    fn os_release() {
        let m = parse_os_release(
            "NAME=\"XeeonOS\"\n# comment\nIMAGE_VERSION='26.12-dev.1'\nID=xeeonos\n",
        );
        assert_eq!(m["NAME"], "XeeonOS");
        assert_eq!(m["IMAGE_VERSION"], "26.12-dev.1");
        assert_eq!(m["ID"], "xeeonos");
    }
}
