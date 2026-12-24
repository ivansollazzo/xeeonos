//! `xctl update`: download, verify and install a new XeeonOS version.
//!
//! An update is a directory of files (see tools/mkupdate.sh in the repo):
//!
//!   xeeonos_<v>.efi                              kernel (UKI)
//!   xeeonos_<v>.usr-x86-64.<uuid>.raw.zst         /usr partition
//!   xeeonos_<v>.usr-x86-64-verity.<uuid>.raw.zst  its dm-verity hash tree
//!   xeeonos_<v>.usr-x86-64.<uuid>.raw.chunks(-index)  the same /usr in
//!                                                 chunks, for delta updates
//!   xeeonos_<v>.<name>.xext                       optional extensions (xctl extensions)
//!   SHA256SUMS, SHA256SUMS.gpg                    manifest + signature
//!
//! Steps: fetch the signed manifest (a few hundred bytes), check its
//! signature against the keys shipped in /usr, and read the version from the
//! kernel's name in it. Only when that version is newer than the running one
//! (and did not already fail here) fetch the files it lists, check their
//! hashes, then let systemd-sysupdate write them into the free /usr slot and
//! the ESP. The running system is never modified: the new version starts at
//! the next boot. `--check` stops after the version check, without root.

use std::cmp::Ordering;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::boot;
use crate::channel;
use crate::config;
use crate::util::{Result, err, need_root, output, run as run_program};
// Getting the files (xctl-fetch), also for the installer and the extensions.
use crate::version::compare;
pub use xctl_fetch::manifest::{
    Cleanup, Source, check_hashes, download_size, download_with, fetch_files, fetch_manifest,
    is_plain_file_name, manifest_files, newest_version, versions_in,
};
use xctl_fetch::progress;

pub fn run(args: &[String]) -> Result<()> {
    // One update at a time (the app's service and `sudo xctl update` in a
    // terminal would share the download directory). The lock goes when
    // the program ends; --check needs none.
    let _lock = if args.iter().any(|a| a == "--check") {
        None
    } else {
        Some(lock()?)
    };
    let result = run_update(args);
    // The XeeonOS pages of Settings show the error (xctl-fetch progress).
    if let Err(e) = &result {
        progress::status("failed", None, &e.to_string());
    }
    result
}

fn run_update(args: &[String]) -> Result<()> {
    // Parse the options.
    let mut from = None;
    let mut check = false;
    let mut extensions = false;
    let mut keyrings = vec![PathBuf::from(config::KEYRING)];
    let mut it = args.iter();
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "--from" => {
                from = Some(
                    it.next()
                        .ok_or_else(|| err("--from needs a source"))?
                        .clone(),
                )
            }
            "--check" => check = true,
            "--extensions" => extensions = true,
            "--set-check-interval" => {
                return crate::interval::set(it.next().map(String::as_str));
            }
            "--keyring" => keyrings.push(PathBuf::from(
                it.next().ok_or_else(|| err("--keyring needs a file"))?,
            )),
            other => return Err(err(format!("unknown option for update: {other}"))),
        }
    }
    // Only the extensions of the installed version (xctl-extensions).
    if extensions {
        return crate::ext::refresh(from, &keyrings, check);
    }
    if !check {
        need_root("update")?;
    }

    let current = crate::version::running().unwrap_or_default();

    // Without --from, use the channel's tag on the registry.
    let from_given = from.is_some();
    let source = match from {
        Some(f) => Source::parse(&f),
        None => {
            let Some(channel) = channel::current()? else {
                if check {
                    // The daily check on a development build: nothing to follow.
                    println!(
                        "This is a development build without an update channel: nothing to check."
                    );
                    return Ok(());
                }
                return Err(err(
                    "this is a development build without an update channel; use --from <source>",
                ));
            };
            let tag = channel::resolve(&channel)?;
            Source::Oci(format!("{}:{tag}", config::REGISTRY))
        }
    };

    // Start from an empty download directory, and clean it up at the end
    // whatever happens (the `Cleanup` value removes it when dropped).
    // (--check runs without root: it uses a private temporary directory.)
    let check_dir = std::env::temp_dir().join(format!("xctl-check-{}", std::process::id()));
    let cache = if check {
        check_dir.as_path()
    } else {
        Path::new(config::CACHE)
    };
    // An update cut short (no network, computer turned off) leaves its
    // files in the download directory: the next attempt keeps those that
    // are still part of the update and continues the one left half way.
    if check {
        let _ = fs::remove_dir_all(cache);
    } else if !cache.is_dir() {
        make_cache_subvolume(cache);
    }
    fs::create_dir_all(cache)?;
    let _cleanup = check.then(|| Cleanup(cache));
    let result = download_and_install(&source, cache, &keyrings, check, from_given, &current);
    // Done or nothing to do: the download directory is not needed any more.
    // After an error it stays, for the next attempt.
    match &result {
        Ok(()) => {
            let _ = fs::remove_dir_all(cache);
        }
        Err(_) if !check => {
            println!("The files downloaded so far are kept: the next attempt continues from there.")
        }
        Err(_) => {}
    }
    result
}

/// The rest of `xctl update`, from the signed manifest on (see `run_update`).
fn download_and_install(
    source: &Source,
    cache: &Path,
    keyrings: &[PathBuf],
    check: bool,
    from_given: bool,
    current: &str,
) -> Result<()> {
    let current = current.to_string();

    // First only the signed manifest: it says which version the source has.
    progress::status("check", None, "");
    fetch_manifest(source, cache, keyrings)?;
    let names = manifest_files(&fs::read_to_string(cache.join("SHA256SUMS"))?)?;
    // What a previous attempt left that is not part of this update.
    prune(cache, &names, &["extensions"]);
    let new = versions_in(&names)
        .into_iter()
        .max_by(|a, b| compare(a, b))
        .ok_or_else(|| err("the source contains no XeeonOS version"))?;
    // Whatever the outcome, the "update available" note is refreshed below.
    set_available(None);
    // Newer or not is decided by the build codes (version::compare_builds),
    // not by the version names: after a change of channel the newer build
    // can have a version that sorts lower (26.12.7 -> 26.12-testing.481).
    let new_build = crate::version::code_in(&names, &new);
    let current_build = crate::version::running_build();
    // What people read: "27.1 (testing build), build number 2T3".
    let (new_name, current_name) = (
        crate::version::subject(&new, new_build.as_deref()),
        crate::version::labeled(&current, current_build.as_deref()),
    );
    // "(running: ...)": the build number alone when the two names read the
    // same (two testing builds of the same month).
    let running_name = match &current_build {
        Some(code) if crate::version::display(&new) == crate::version::display(&current) => {
            code.clone()
        }
        _ => current_name.clone(),
    };
    match crate::version::compare_builds(
        &new,
        new_build.as_deref(),
        &current,
        current_build.as_deref(),
    ) {
        Ordering::Equal => {
            set_installed(None);
            progress::status("up-to-date", Some(&current), "");
            println!("XeeonOS {current_name} is up to date.");
            return Ok(());
        }
        Ordering::Less => {
            set_installed(None);
            progress::status("up-to-date", Some(&current), "");
            let source = crate::version::labeled(&new, new_build.as_deref());
            println!(
                "The source has XeeonOS {source}, which is older than the running XeeonOS \
                 {current_name}: nothing to do."
            );
            if let Some(note) = channel_note(&current, current_build.as_deref()) {
                println!("{note}");
            }
            return Ok(());
        }
        Ordering::Greater => {}
    }
    if let (Some(c), Some(n)) = (
        crate::version::channel_of(&current),
        crate::version::channel_of(&new),
    ) && c != n
    {
        println!("Change of channel: from {c} to {n}.");
        println!("XeeonOS {new_name} is newer than the running XeeonOS {current_name}.");
    }
    // A version turned off here (it failed to start 3 times, or the
    // administrator went back from it with `xctl rollback`): `sudo xctl
    // update` installs it again from scratch, but the daily check does not
    // offer it again, unless update.conf says OfferFailed=yes.
    let turned_off = boot::bad_versions().contains(&new);
    if check && turned_off && !offer_failed() {
        println!(
            "XeeonOS {new_name} is turned off on this computer (it did not start, or you went back \
             from it): not offered again. To install it again: sudo xctl update"
        );
        return Ok(());
    }
    // Installed already, waiting for the restart: nothing to offer.
    if check && waits_for_restart(&new) {
        set_installed(Some((&new, new_build.as_deref())));
        println!("XeeonOS {new_name} is installed. Restart to start using it.");
        return Ok(());
    }
    if check {
        set_available(Some((&new, new_build.as_deref())));
        println!(
            "XeeonOS {new_name} is available (running: {running_name}). Install it with: sudo \
             xctl update"
        );
        return Ok(());
    }

    // The new version's copy of the optional extensions turned on here (xctl
    // ext), published by the extensions' repository for every version (or,
    // with --from, in the same source). If one is not published yet, wait:
    // install nothing now, so the system does not lose it.
    progress::status("download", Some(&new), "");
    let wanted = crate::ext::enabled_optional();
    let ext_dir = cache.join("extensions");
    let mut ext_files = Vec::new();
    if !wanted.is_empty() {
        let ext_source = if from_given {
            source.clone()
        } else {
            Source::parse(&crate::ext::default_source(&new))
        };
        fs::create_dir_all(&ext_dir)?;
        let published = fetch_manifest(&ext_source, &ext_dir, keyrings)
            .and_then(|()| manifest_files(&fs::read_to_string(ext_dir.join("SHA256SUMS"))?))
            .unwrap_or_default();
        prune(&ext_dir, &published, &[]);
        let mut missing = Vec::new();
        for name in &wanted {
            match crate::ext::files_of(name, &new, &published) {
                Some(files) => ext_files.extend(files),
                None => missing.push(name.as_str()),
            }
        }
        if !missing.is_empty() {
            progress::status("waiting", Some(&new), &missing.join(", "));
            println!(
                "XeeonOS {new_name} is out, but the extension(s) {} turned on here are not \
                 published for it yet (they are built right after every version): \
                 nothing installed. Try again later, or turn them off \
                 (sudo xctl extensions disable <name>) to update without them.",
                missing.join(", ")
            );
            return Ok(());
        }
        check_data_space(&ext_source, &ext_dir, &ext_files, 0)?;
        fetch_files(&ext_source, &ext_dir, &ext_files)?;
        check_hashes(&ext_dir)?;
    }

    // Only now the large files of the system (not the extensions published
    // with it and their manifests, nor the package list for building them,
    // nor the chunks for delta updates). The /usr image, if possible, only in the parts this
    // computer does not have yet (crate::delta); otherwise whole.
    let mut files: Vec<String> = names
        .iter()
        .filter(|file| {
            crate::ext::extension_of(file).is_none()
                && !file.ends_with(".conf")
                && !file.ends_with(".pkgdb.tar.zst")
                && !file.ends_with(".build.txt")
                && !file.contains(".build-")
                && !file.ends_with(".chunks")
                && !file.ends_with(".chunks-index")
        })
        .cloned()
        .collect();
    if let Some(whole) = crate::delta::rebuild(source, cache, &names, &new, keyrings) {
        files.retain(|f| *f != whole);
    }
    progress::status("download", Some(&new), "");
    check_data_space(source, cache, &files, 0)?;
    fetch_files(source, cache, &files)?;
    progress::status("verify", Some(&new), "");
    check_hashes(cache)?;
    // The copy of a turned-off version still on the disk may be damaged:
    // it is written again from the verified download, never reused.
    if turned_off {
        forget(&new)?;
    }
    check_boot_space(cache, &new, &current)?;
    // A copy of the data to go back to (xctl snapshots), if it can be taken.
    match crate::snapshots::create(&format!("before-{new}")) {
        Ok(name) => println!("Snapshot of the data: {name}"),
        Err(e) => println!("No snapshot of the data: {e}"),
    }
    progress::status("install", Some(&new), "");
    // The version kept for rollback (out of the boot menu) uses the /usr
    // slot the new one goes into: its kernel goes too.
    boot::drop_parked(&boot::esp())?;
    // (labeled: no comma before the bracket.)
    let installing = crate::version::labeled(&new, new_build.as_deref());
    println!("Installing XeeonOS {installing} (running: {running_name})...");
    // The files were verified above against the signed manifest. While
    // they are written, turning the computer off waits (GNOME says why):
    // the running system would be safe, but the update would start over.
    run_program(
        "systemd-inhibit",
        &[
            "--what=shutdown",
            "--who=XeeonOS",
            "--why=Installing an update of XeeonOS",
            "--mode=block",
            config::SYSUPDATE,
            "update",
            &new,
        ],
    )?;
    // systemd-boot starts the version with the highest number: after a
    // change of channel that may be the running one. The new version is
    // preferred until it has started correctly (xctl boot-menu --sync then
    // forgets it); if it fails to start 3 times, systemd-boot skips it and
    // starts the running one again, as for any failed update.
    if let Err(e) = boot::prefer(&new) {
        if compare(&new, &current) == Ordering::Less {
            return Err(err(format!(
                "XeeonOS {new_name} is written to the disk, but the boot menu cannot be told to \
                 start it ({e}): it would not start. Please report this problem."
            )));
        }
        // It starts anyway: its number is the highest in the boot menu.
        println!("Note: no preferred version in the boot menu ({e}).");
    }
    for name in &wanted {
        crate::ext::store(&ext_dir, &new, name)?;
        println!(
            "Extension {name}: installed for XeeonOS {}.",
            crate::version::display(&new)
        );
    }
    // Downloaded extensions of versions that are gone from the boot menu.
    if let Ok(entries) = boot::entries(&boot::esp()) {
        let keep: Vec<String> = entries.into_iter().map(|e| e.version).collect();
        crate::ext::prune(&keep);
    }
    // The extensions of the new version are installed with it.
    crate::ext::set_update_note(&[]);
    set_installed(Some((&new, new_build.as_deref())));
    progress::status("done", Some(&new), "");
    println!("XeeonOS {new_name} is installed. Restart to start using it.");
    Ok(())
}

/// After "older than the running version": when the channel chosen is not
/// the one of the running version (xctl channel set), say why nothing is
/// installed yet.
fn channel_note(current: &str, build: Option<&str>) -> Option<String> {
    let chosen = channel::current().ok().flatten()?;
    let running = crate::version::channel_of(current)?;
    let here = match build {
        Some(code) => format!("build {code}"),
        None => format!("XeeonOS {}", crate::version::display(current)),
    };
    (chosen != running).then(|| {
        format!(
            "The channel is now {chosen}, but its latest build is older: XeeonOS installs only \
             newer builds. You stay on {here} until {chosen} publishes a newer one, then it is \
             installed as a normal update."
        )
    })
}

/// Only one `xctl update` at a time: an exclusive lock on a file in /run,
/// held until the returned file is closed (when xctl ends).
fn lock() -> Result<fs::File> {
    fs::create_dir_all(LOCK_DIR)?;
    let file = fs::File::create(Path::new(LOCK_DIR).join("update.lock"))?;
    match file.try_lock() {
        Ok(()) => Ok(file),
        Err(fs::TryLockError::WouldBlock) => Err(err(
            "another update is already running (Settings or a terminal); \
             wait for it to end",
        )),
        Err(fs::TryLockError::Error(e)) => Err(err(format!("cannot lock the update: {e}"))),
    }
}

const LOCK_DIR: &str = "/run/xctl";

/// Remove from the download directory `dir` what is not one of `names`
/// (left by an attempt at another version), apart from the manifest and
/// the subdirectories in `keep`.
fn prune(dir: &Path, names: &[String], keep: &[&str]) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name == "SHA256SUMS" || name == "SHA256SUMS.gpg" || keep.contains(&name.as_str()) {
            continue;
        }
        if !names.contains(&name) {
            let path = entry.path();
            let _ = if path.is_dir() {
                fs::remove_dir_all(&path)
            } else {
                fs::remove_file(&path)
            };
        }
    }
}

/// Is there room on the data partition for the files still to download
/// (plus `extra` bytes, plus 256 MB to spare)? Checked before downloading,
/// so that the disk does not fill up half way. When the source does not
/// say the sizes, the download goes on and reports a full disk itself.
fn check_data_space(source: &Source, dir: &Path, names: &[String], extra: u64) -> Result<()> {
    let Some(need) = download_size(source, dir, names) else {
        return Ok(());
    };
    let need = need + extra;
    let free = crate::util::free_space(dir)?;
    if need + 256 * MB > free {
        return Err(err(format!(
            "not enough free space on the disk for the update: it needs {} MB, {} MB are free. \
             Free some space (e.g. remove applications or files you no longer use) and try \
             again. Nothing was changed.",
            need / MB + 256,
            free / MB
        )));
    }
    Ok(())
}

/// The download directory as a Btrfs subvolume of its own, so that the
/// snapshot of the data taken before installing (xctl snapshots) does not
/// keep a copy of the downloaded update (about 2 GB each). Where that is not
/// possible (not Btrfs), the caller creates a plain directory.
fn make_cache_subvolume(cache: &Path) {
    if let Some(parent) = cache.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let _ = Command::new("btrfs")
        .args(["--quiet", "subvolume", "create"])
        .arg(cache)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status();
}

/// Does update.conf ask the daily check to offer turned-off versions too?
/// (`OfferFailed=yes`; the default is no.)
fn offer_failed() -> bool {
    fs::read_to_string(config::UPDATE_CONF)
        .unwrap_or_default()
        .lines()
        .filter_map(|l| l.split_once('='))
        .any(|(k, v)| k.trim() == "OfferFailed" && matches!(v.trim(), "yes" | "true" | "1"))
}

/// Remove an installed, turned-off version, so that systemd-sysupdate
/// installs it again from scratch: its kernel leaves the boot menu, and its
/// /usr partitions are labeled "_empty", the label sysupdate gives (and
/// looks for in) a free slot. Never the running version (the caller only
/// passes a newer one).
fn forget(version: &str) -> Result<()> {
    let esp = boot::esp();
    for entry in boot::entries(&esp)? {
        if entry.version == version {
            fs::remove_file(entry.path(&esp))?;
        }
    }
    let label = format!("xeeonos_{version}");
    let list = output(
        "lsblk",
        &[
            "--raw",
            "--noheadings",
            "--output",
            "PARTLABEL,PKNAME,PARTN",
        ],
    )?;
    for line in list.lines() {
        let mut w = line.split_whitespace();
        if let (Some(l), Some(disk), Some(n)) = (w.next(), w.next(), w.next())
            && l == label
        {
            // The disk is in use: write the table only, sysupdate reads it
            // from the disk itself.
            run_program(
                "sfdisk",
                &[
                    "--quiet",
                    "--no-reread",
                    "--no-tell-kernel",
                    "--part-label",
                    &format!("/dev/{disk}"),
                    n,
                    "_empty",
                ],
            )?;
        }
    }
    println!("The copy of XeeonOS {version} on this computer was removed; installing it again.");
    Ok(())
}

/// Is there room on the boot partition for the new kernel? Checked before
/// anything is written, so that an update never stops half way.
/// systemd-sysupdate keeps 2 versions (InstancesMax=2): before writing the
/// new one it removes every version but the running one, so their space
/// counts as free.
fn check_boot_space(dir: &Path, new: &str, current: &str) -> Result<()> {
    let need = fs::metadata(dir.join(format!("xeeonos_{new}.efi")))?.len();
    let esp = boot::esp();
    let mut free = crate::util::free_space(&esp)?;
    for entry in boot::entries(&esp)? {
        if entry.version != current
            && let Ok(meta) = fs::metadata(entry.path(&esp))
        {
            free += meta.len();
        }
    }
    if !fits(need, free) {
        return Err(err(format!(
            "not enough space on the boot partition ({}) for XeeonOS {new}: it needs {} MB, \
             {} MB can be made free. Nothing was changed. Please report this problem.",
            esp.display(),
            need / MB,
            free / MB
        )));
    }
    Ok(())
}

const MB: u64 = 1024 * 1024;

/// The kernel fits, with 16 MB to spare (boot loader files, the file system).
fn fits(need: u64, free: u64) -> bool {
    need + 16 * MB <= free
}

/// Remember (or forget) that a newer version is available, for the message
/// at login and `xctl status`. Only root can write it (the daily check runs as
/// root); for others this does nothing.
fn set_available(version: Option<(&str, Option<&str>)>) {
    let file = Path::new(config::UPDATE_AVAILABLE);
    match version {
        Some(v) => {
            if let Some(dir) = file.parent() {
                let _ = fs::create_dir_all(dir);
            }
            let _ = fs::write(file, noted(v));
        }
        None => {
            let _ = fs::remove_file(file);
        }
    }
}

/// Remember (or forget) the version installed that waits for a restart.
/// Only root can write it; for others this does nothing.
fn set_installed(version: Option<(&str, Option<&str>)>) {
    let file = Path::new(config::UPDATE_INSTALLED);
    match version {
        Some(v) => {
            if let Some(dir) = file.parent() {
                let _ = fs::create_dir_all(dir);
            }
            let _ = fs::write(file, noted(v));
        }
        None => {
            let _ = fs::remove_file(file);
        }
    }
}

/// The note files: the version on the first line, its build code (if it has
/// one) on the second. Settings, XeeonOS Shell and the notifier read them.
fn noted((version, build): (&str, Option<&str>)) -> String {
    match build {
        Some(code) => format!("{version}\n{code}\n"),
        None => format!("{version}\n"),
    }
}

/// Is `version` in the boot menu, not turned off (so it starts at the next
/// restart)? False when the boot menu cannot be read (not root).
fn waits_for_restart(version: &str) -> bool {
    boot::entries(&boot::esp())
        .unwrap_or_default()
        .iter()
        .any(|e| e.version == version && !e.parked && !e.is_bad())
}

/// The version installed that waits for a restart, if any.
pub fn installed() -> Option<String> {
    read_note(config::UPDATE_INSTALLED).map(|(v, _)| v)
}

/// The version noted by the last check, if a newer one is available.
pub fn available() -> Option<String> {
    read_note(config::UPDATE_AVAILABLE).map(|(v, _)| v)
}

/// A note file (`noted`): the version and its build code, if any.
pub fn read_note(path: &str) -> Option<(String, Option<String>)> {
    let text = fs::read_to_string(path).ok()?;
    let mut lines = text.lines().map(str::trim);
    let version = lines.next().filter(|v| !v.is_empty())?.to_string();
    let build = lines
        .next()
        .filter(|b| crate::version::BuildCode::parse(b).is_some())
        .map(str::to_string);
    Some((version, build))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prune_keeps_the_update() {
        let dir = std::env::temp_dir().join(format!("xctl-prune-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("extensions")).unwrap();
        fs::create_dir_all(dir.join("delta")).unwrap();
        for f in [
            "SHA256SUMS",
            "SHA256SUMS.gpg",
            "xeeonos_2.efi",
            "xeeonos_1.efi",
        ] {
            fs::write(dir.join(f), "x").unwrap();
        }
        prune(&dir, &["xeeonos_2.efi".to_string()], &["extensions"]);
        let mut left: Vec<String> = fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        left.sort();
        assert_eq!(
            left,
            [
                "SHA256SUMS",
                "SHA256SUMS.gpg",
                "extensions",
                "xeeonos_2.efi"
            ]
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn boot_space() {
        assert!(fits(450 * MB, 500 * MB));
        assert!(!fits(450 * MB, 460 * MB));
    }
}
