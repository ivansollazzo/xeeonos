//! The boot menu: one kernel (UKI) per installed version, and automatic
//! rollback through boot counting.
//!
//! Each version has a file `xeeonos_<version>.efi` in `<ESP>/EFI/Linux`.
//! A freshly installed version gets a counter in its name:
//!
//! ```text
//! xeeonos_26.12-testing.43+3-0.efi       3 attempts left, 0 done
//! ```
//!
//! At every boot of that version, systemd-boot moves one attempt from "left"
//! to "done" (`+2-1`, `+1-2`, `+0-3`) before starting it. When the system
//! reaches `boot-complete.target`, `systemd-bless-boot` removes the counter:
//! the version is good. If all attempts fail, the entry ends up with 0 left:
//! systemd-boot considers it bad, sorts it last and starts the previous
//! version instead.
//!
//! `xctl rollback` uses the same mechanism: it marks the running version as
//! bad (`+0`), so the next restart goes back to the previous one.
//!
//! Only the running version stays in the boot menu (it shows as "XeeonOS"
//! and "Recovery"): once it has started correctly, the others are moved to
//! `<ESP>/EFI/xeeonos/previous`, which systemd-boot does not read ("parked",
//! `park`, at every start). The previous version is kept there, with its
//! /usr slot, for `xctl rollback`, which puts it back. Right after an
//! update, while the new version is on trial, the previous one is still in
//! the menu: if the new one fails to start, systemd-boot starts it by
//! itself (docs/rollback.md).

use crate::i18n::tr;
use std::fs;
use std::path::{Path, PathBuf};

use crate::config;
use crate::util::{Result, err, need_root, output_opt};
use crate::version::compare;

/// One version in the boot menu.
///
/// `#[derive(...)]` asks the compiler to write some standard code for us:
/// `Debug` (printing with `{:?}`, needed by the tests) and `PartialEq`
/// (comparing with `==`).
#[derive(Debug, PartialEq)]
pub struct Entry {
    pub file: String,
    pub version: String,
    /// `None`: no counter, the version has started correctly before.
    pub tries_left: Option<u32>,
    pub tries_done: u32,
    /// Moved out of the boot menu, into PARKED.
    pub parked: bool,
}

/// Where the versions out of the boot menu are, on the ESP.
pub const PARKED: &str = "EFI/xeeonos/previous";
/// Where systemd-boot finds the kernels.
pub const MENU: &str = "EFI/Linux";

impl Entry {
    /// No attempts left: it failed to start (or was rolled back).
    pub fn is_bad(&self) -> bool {
        self.tries_left == Some(0)
    }

    /// A short description for `xctl status`.
    pub fn state(&self) -> String {
        let state = match self.tries_left {
            None => "good".to_string(),
            Some(0) => "bad, will not be started".to_string(),
            Some(n) => format!("new, {n} attempt(s) left"),
        };
        if self.parked {
            format!("{state}, kept for rollback (not in the boot menu)")
        } else {
            state
        }
    }

    /// The kernel file on the ESP.
    pub fn path(&self, esp: &Path) -> PathBuf {
        esp.join(if self.parked { PARKED } else { MENU })
            .join(&self.file)
    }
}

/// Parse a file name like `xeeonos_<version>[+<left>[-<done>]].efi`.
/// Anything else (another OS's kernel, a stray file) gives `None`.
pub fn parse_entry(file: &str) -> Option<Entry> {
    // `?` on an Option: return None right away if there is no such prefix.
    let name = file.strip_prefix("xeeonos_")?.strip_suffix(".efi")?;
    let (version, counter) = match name.split_once('+') {
        Some((v, c)) => (v, Some(c)),
        None => (name, None),
    };
    if version.is_empty() {
        return None;
    }
    let (tries_left, tries_done) = match counter {
        None => (None, 0),
        Some(c) => {
            let (left, done) = c.split_once('-').unwrap_or((c, "0"));
            // `.ok()?` turns a parse error into None as well.
            (Some(left.parse().ok()?), done.parse().ok()?)
        }
    };
    Some(Entry {
        file: file.to_string(),
        version: version.to_string(),
        tries_left,
        tries_done,
        parked: false,
    })
}

/// Where the kernels are: the boot partition (XBOOTLDR, /boot) if XeeonOS
/// was installed next to another system with a small EFI System Partition,
/// otherwise the EFI System Partition (normally /efi).
pub fn esp() -> PathBuf {
    output_opt("bootctl", &["--print-boot-path"])
        .filter(|p| !p.is_empty())
        .map_or_else(|| PathBuf::from("/efi"), PathBuf::from)
}

/// All installed XeeonOS versions (in the boot menu and parked), newest
/// first.
pub fn entries(esp: &Path) -> Result<Vec<Entry>> {
    let dir = esp.join(MENU);
    let mut list = Vec::new();
    for item in
        fs::read_dir(&dir).map_err(|e| err(format!("cannot read {}: {e}", dir.display())))?
    {
        if let Some(entry) = parse_entry(&item?.file_name().to_string_lossy()) {
            list.push(entry);
        }
    }
    if let Ok(parked) = fs::read_dir(esp.join(PARKED)) {
        for item in parked {
            if let Some(mut entry) = parse_entry(&item?.file_name().to_string_lossy()) {
                entry.parked = true;
                list.push(entry);
            }
        }
    }
    // `sort_by` takes a function that compares two elements; `b, a` (swapped)
    // sorts in descending order.
    list.sort_by(|a, b| compare(&b.version, &a.version));
    Ok(list)
}

/// Versions that failed to start or were rolled back. Used by `xctl update`
/// so that it does not install them again. Empty if the ESP cannot be read.
pub fn bad_versions() -> Vec<String> {
    entries(&esp())
        .unwrap_or_default()
        .into_iter()
        .filter(Entry::is_bad)
        .map(|e| e.version)
        .collect()
}

/// The version to go back to from `current`: the other one that has started
/// correctly here (no counter: not bad, not still waiting for its first
/// start). Not by version number: after a change of channel (xctl channel)
/// the version left can have a higher number than the running one
/// (26.12.7 -> 26.12-testing.481).
pub fn previous<'a>(entries: &'a [Entry], current: &str) -> Option<&'a Entry> {
    entries
        .iter()
        .filter(|e| e.version != current && e.tries_left.is_none())
        .max_by(|a, b| compare(&a.version, &b.version))
}

/// The UEFI variable that makes systemd-boot start one version first
/// (`bootctl set-preferred`), whatever its number, as long as it has
/// attempts left: once they are used up, systemd-boot skips it and starts
/// the version before, as for any failed update.
const PREFERRED_VAR: &str =
    "/sys/firmware/efi/efivars/LoaderEntryPreferred-4a67b082-0a4c-41cf-b6c7-440b29bb8c4f";

/// Start `version` at the next boots (see PREFERRED_VAR): `xctl update` sets
/// it for the version it installs. systemd-boot itself sorts by version
/// number, and after a change of channel the new version can have a lower
/// number than the running one.
pub fn prefer(version: &str) -> Result<()> {
    // systemd-boot keeps its entry ids in lower case (26.12.8-0S1 ->
    // xeeonos_26.12.8-0s1.efi): the same here, so the id always matches.
    crate::util::run(
        "bootctl",
        &[
            "set-preferred",
            &format!("xeeonos_{version}.efi").to_lowercase(),
        ],
    )
}

/// Forget the preferred version, once it has started correctly (or when
/// going back from it): from then on the menu holds only the running
/// version, and the next update sets its own.
pub fn clear_preferred() -> Result<bool> {
    if !Path::new(PREFERRED_VAR).exists() {
        return Ok(false);
    }
    crate::util::run("bootctl", &["set-preferred", ""])?;
    Ok(true)
}

/// Is the /usr of this version still on the disk (its slot is labeled with
/// it)?
pub fn has_usr(version: &str) -> bool {
    Path::new("/dev/disk/by-partlabel")
        .join(format!("xeeonos_{version}"))
        .exists()
}

/// Move a kernel file on the ESP, making sure it reaches the disk (FAT).
fn move_file(from: &Path, to: &Path) -> Result<()> {
    if let Some(dir) = to.parent() {
        fs::create_dir_all(dir)?;
    }
    fs::rename(from, to)?;
    for dir in [from.parent(), to.parent()].into_iter().flatten() {
        fs::File::open(dir)?.sync_all()?;
    }
    Ok(())
}

/// Leave only the running version in the boot menu, once it has started
/// correctly (no counter): the others go to PARKED, except a newer one
/// still waiting for its first start. Parked versions whose
/// /usr is gone (overwritten by an update) are deleted. Returns what moved.
pub fn park(esp: &Path, running: &str) -> Result<Vec<String>> {
    let list = entries(esp)?;
    let mut moved = Vec::new();
    let good = list
        .iter()
        .any(|e| e.version == running && !e.parked && e.tries_left.is_none());
    for entry in &list {
        if entry.version == running {
            continue;
        }
        if entry.parked {
            if !has_usr(&entry.version) {
                fs::remove_file(entry.path(esp))?;
            }
        } else if good && !matches!(entry.tries_left, Some(n) if n > 0) {
            // (A version still on trial, installed by an update this
            // boot, stays: it starts at the next restart.)
            move_file(&entry.path(esp), &esp.join(PARKED).join(&entry.file))?;
            moved.push(entry.version.clone());
        }
    }
    Ok(moved)
}

/// Delete the parked versions: an update is about to write into the /usr
/// slot they use.
pub fn drop_parked(esp: &Path) -> Result<()> {
    for entry in entries(esp)? {
        if entry.parked {
            fs::remove_file(entry.path(esp))?;
        }
    }
    Ok(())
}

/// True when this boot is Recovery: the boot menu entry adds a word to the
/// kernel command line (see mkosi.conf.d/system/recovery.profile).
pub fn in_recovery() -> bool {
    has_recovery_word(&fs::read_to_string("/proc/cmdline").unwrap_or_default())
}

fn has_recovery_word(cmdline: &str) -> bool {
    cmdline
        .split_whitespace()
        .any(|w| w == config::RECOVERY_CMDLINE)
}

/// `xctl rollback`
pub fn rollback(args: &[String]) -> Result<()> {
    let mut yes = false;
    for arg in args {
        match arg.as_str() {
            "--yes" => yes = true,
            other => return Err(err(format!("unknown option for rollback: {other}"))),
        }
    }
    need_root("rollback")?;

    let current = crate::version::running().unwrap_or_default();
    let esp = esp();
    let list = entries(&esp)?;

    let running = list
        .iter()
        .find(|e| e.version == current && !e.parked)
        .ok_or_else(|| err(format!("XeeonOS {current} is not in the boot menu")))?;
    let target = previous(&list, &current)
        .ok_or_else(|| err("there is no previous version to go back to"))?;

    // The previous version also needs its /usr: its slot is labeled with it.
    if !has_usr(&target.version) {
        return Err(err(format!(
            "the /usr of XeeonOS {} is no longer on this disk",
            target.version
        )));
    }

    // The names people read; two builds that read the same are told apart
    // by the build number, or by the technical name when there is none.
    let current_name =
        crate::version::labeled(&current, crate::version::running_build().as_deref());
    let target_name = if crate::version::display(&target.version)
        == crate::version::display(&current)
        && crate::version::code_of(&target.version).is_none()
    {
        target.version.clone()
    } else {
        crate::version::labeled(&target.version, None)
    };

    if !yes {
        if !crate::ui::interactive() {
            return Err(err(
                "no terminal to ask \"Go back to the previous version?\" on (give --yes)",
            ));
        }
        let question = format!(
            "Go back to XeeonOS {target_name}?\n\nXeeonOS {current_name} will be turned off until \
             the next `sudo xctl update`, which installs it again. Your files and settings are \
             not touched."
        );
        if !crate::ui::yes_no(&tr("Rollback"), &question, true)? {
            println!("Nothing changed.");
            return Ok(());
        }
    }

    // The previous version back into the boot menu, if it was parked.
    if target.parked {
        move_file(&target.path(&esp), &esp.join(MENU).join(&target.file))?;
    }
    // Mark the running version as bad: 0 attempts left.
    let bad = format!("xeeonos_{}+0-{}.efi", running.version, running.tries_done);
    move_file(&running.path(&esp), &running.path(&esp).with_file_name(bad))?;
    // systemd-boot would skip it anyway (no attempts left): no preference
    // left behind.
    clear_preferred()?;

    println!("XeeonOS {current_name} is disabled. Restart to go back to XeeonOS {target_name}.");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse() {
        let e = parse_entry("xeeonos_26.12-testing.42.efi").unwrap();
        assert_eq!(e.version, "26.12-testing.42");
        assert_eq!(e.tries_left, None);
        assert!(!e.is_bad());

        let e = parse_entry("xeeonos_26.12-testing.43+2-1.efi").unwrap();
        assert_eq!(e.version, "26.12-testing.43");
        assert_eq!((e.tries_left, e.tries_done), (Some(2), 1));

        let e = parse_entry("xeeonos_1.0.0+0.efi").unwrap();
        assert!(e.is_bad());

        assert_eq!(parse_entry("arch-linux.efi"), None);
        assert_eq!(parse_entry("xeeonos_1.0.0+x.efi"), None);
        assert_eq!(parse_entry("xeeonos_.efi"), None);
    }

    #[test]
    fn recovery_cmdline() {
        assert!(has_recovery_word("root=dissect xeeonos.recovery quiet"));
        assert!(!has_recovery_word("root=dissect xeeonos.recovery=0"));
        assert!(!has_recovery_word(""));
    }

    #[test]
    fn previous_version() {
        let list: Vec<Entry> = [
            "xeeonos_1.0.3+0-3.efi", // bad
            "xeeonos_1.0.2.efi",     // running
            "xeeonos_1.0.1.efi",
            "xeeonos_1.0.0.efi",
        ]
        .iter()
        .filter_map(|f| parse_entry(f))
        .collect();
        assert_eq!(previous(&list, "1.0.2").unwrap().version, "1.0.1");
        // Not by number: the other version that started here.
        assert_eq!(previous(&list, "1.0.0").unwrap().version, "1.0.2");
        // After a change of channel: the version left has a higher number.
        let list: Vec<Entry> = [
            "xeeonos_26.12.7.efi",               // left (stable)
            "xeeonos_26.12-testing.481+2-1.efi", // running, on trial
        ]
        .iter()
        .filter_map(|f| parse_entry(f))
        .collect();
        assert_eq!(
            previous(&list, "26.12-testing.481").unwrap().version,
            "26.12.7"
        );
        // A version installed but not started yet, or failed: never.
        let list: Vec<Entry> = [
            "xeeonos_26.12-testing.481+3-0.efi", // waits for the restart
            "xeeonos_26.12-testing.470+0-3.efi", // failed
            "xeeonos_26.12.7.efi",               // running
        ]
        .iter()
        .filter_map(|f| parse_entry(f))
        .collect();
        assert_eq!(previous(&list, "26.12.7"), None);
    }

    #[test]
    fn park_others() {
        let esp = std::env::temp_dir().join(format!("xctl-park-{}", std::process::id()));
        let menu = esp.join(MENU);
        fs::create_dir_all(&menu).unwrap();
        let files = [
            "xeeonos_1.0.1+2-1.efi", // running, not yet good
            "xeeonos_1.0.0.efi",
            "xeeonos_1.0.2+0-3.efi", // bad
            "xeeonos_1.0.3+3-0.efi", // installed, not started yet
        ];
        for f in files {
            fs::write(menu.join(f), f).unwrap();
        }
        // Not good yet: nothing moves (the previous one is the fallback).
        assert!(park(&esp, "1.0.1").unwrap().is_empty());
        // Good: the others leave the menu, except the one on trial.
        fs::rename(menu.join(files[0]), menu.join("xeeonos_1.0.1.efi")).unwrap();
        let mut moved = park(&esp, "1.0.1").unwrap();
        moved.sort();
        assert_eq!(moved, ["1.0.0", "1.0.2"]);
        let list = entries(&esp).unwrap();
        let parked: Vec<_> = list
            .iter()
            .filter(|e| e.parked)
            .map(|e| &e.version)
            .collect();
        assert_eq!(parked, ["1.0.2", "1.0.0"]);
        assert!(esp.join(PARKED).join("xeeonos_1.0.0.efi").exists());
        assert!(menu.join("xeeonos_1.0.3+3-0.efi").exists());
        assert_eq!(
            list.iter()
                .find(|e| e.version == "1.0.2")
                .map(Entry::is_bad),
            Some(true)
        );
        drop_parked(&esp).unwrap();
        assert!(entries(&esp).unwrap().iter().all(|e| !e.parked));
        fs::remove_dir_all(&esp).unwrap();
    }
}
