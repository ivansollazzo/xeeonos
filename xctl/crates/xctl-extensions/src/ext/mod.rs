//! `xctl extensions`: system extensions.
//!
//! An extension adds software to /usr without changing the sealed system
//! image: it is a small read-only image of its own, laid over /usr at boot
//! (systemd-sysext). Its file, <name>.xext, is a systemd extension image
//! (erofs) with a XeeonOS manifest inside. Each one is built together with a XeeonOS version, from
//! the same Arch snapshot, and only fits that exact version.
//!
//! Two kinds (see docs/extensions.md):
//!
//!   included  its image is part of the system image itself
//!             (/usr/lib/xeeonos/extensions/<name>.xext): always there, sealed
//!             and updated with the system. It can only be turned off and on.
//!   optional  built for every XeeonOS version by the repository
//!             xeeonos-extensions and published as
//!             ghcr.io/ivansollazzo/xeeonos-extensions:<version>
//!             (xeeonos_<version>.<name>.xext and its manifest <name>.conf,
//!             with a manifest signed by the update key). `xctl extensions enable`
//!             downloads both into /var/lib/xeeonos/extensions/<version>/,
//!             and `xctl update` fetches the new version's copy of every
//!             enabled one (and waits while one is not published yet).
//!
//!   from a file  an extension image made by someone else, installed with
//!             `xctl extensions install <file>`: not signed, not checked by XeeonOS
//!             (a warning says so), kept in /var/lib/xeeonos/extensions-local.
//!
//! What every extension is (description, Special, Default, services, hooks)
//! is written in its manifest, <name>.conf: a copy of its extension.conf.
//!
//! Hooks: what an extension does to the system besides adding files.
//!
//!   Enable=   units started while it is on (and at every boot)
//!   Disable=  units of the system stopped and masked while it is on (the
//!             mask is only for this boot: turned off, the extension leaves
//!             nothing behind)
//!   Setup=    a script run once, at the first boot with the extension on
//!   Cleanup=  a script run when it is turned off or removed (only if its
//!             Setup ran), to undo what Setup did
//!   Boot=     a script run at every boot with the extension on
//!
//! Dependencies (also in the manifest):
//!
//!   Requires=  extensions it needs: turning it on offers to turn them on
//!              too (downloading them); turning one of them off or
//!              removing it turns this one off too, after asking. At boot,
//!              an extension whose requirements are not all in place is
//!              left out.
//!   Conflicts= extensions that cannot be on together with it: turning it
//!              on offers to turn them off.
//!
//! Turning one on or off takes effect at once: the extensions are laid over
//! /usr again (systemd-sysext refresh), its services start or stop and its
//! hooks run, in the running system. Except an extension with `Live=no`
//! (one that brings kernel modules, which cannot be swapped in a running
//! system): that one, and every change made with `--no-apply`, waits for
//! the next restart.
//!
//! The scripts are in the extension image, in
//! /usr/lib/xeeonos/extensions/<name>/, and run as root. The
//! system image holds the manifests of the included ones
//! (/usr/lib/xeeonos/extensions), a downloaded one keeps its own next to its
//! image, and every extension image holds its own.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use crate::config;
use crate::update::{self, Source};
use crate::util::{Result, err, is_root, need_root, output, run as run_program};
use xctl_fetch::progress;

mod activate;
mod disable;
mod enable;
mod install;
mod list;
mod refresh;
mod remove;

use activate::*;
use disable::*;
use enable::*;
use install::*;
use list::*;
pub use refresh::{prune, refresh, set_update_note};
use remove::*;

/// One extension, as described by its `.conf` file.
#[derive(Debug, PartialEq)]
pub struct Extension {
    pub name: String,
    /// The name people read (Title=, "Virtual Machines"); empty: the name.
    pub title: String,
    /// A symbolic icon of the icon theme (Icon=); empty: a generic one.
    pub icon: String,
    pub description: String,
    /// Turning it off takes away something most of the system relies on:
    /// warn and ask first.
    pub special: bool,
    /// On unless the administrator turned it off.
    pub default: bool,
    /// Units to start once the extension is in place (Enable=).
    pub units: Vec<String>,
    /// Units of the system to stop and mask while it is on (Disable=).
    pub masks: Vec<String>,
    /// Scripts (in /usr/lib/xeeonos/extensions/<name>/): once, at turning
    /// off, at every boot.
    pub setup: Option<String>,
    pub cleanup: Option<String>,
    pub boot: Option<String>,
    /// Can be laid over /usr and taken away in the running system (Live=,
    /// default yes; no for kernel modules).
    pub live: bool,
    /// Installed from a file by the administrator (`xctl extensions install`).
    pub local: bool,
    /// Extensions it needs (Requires=) and that cannot be on with it
    /// (Conflicts=).
    pub requires: Vec<String>,
    pub conflicts: Vec<String>,
}

impl Default for Extension {
    fn default() -> Self {
        Extension {
            name: String::new(),
            title: String::new(),
            icon: String::new(),
            description: String::new(),
            special: false,
            default: false,
            units: Vec::new(),
            masks: Vec::new(),
            setup: None,
            cleanup: None,
            boot: None,
            live: true,
            local: false,
            requires: Vec::new(),
            conflicts: Vec::new(),
        }
    }
}

impl Extension {
    /// Its image inside the system image, if it is an included one.
    fn included_image(&self) -> Option<PathBuf> {
        let image = Path::new(config::EXTENSIONS).join(format!("{}.xext", self.name));
        image.exists().then_some(image)
    }

    /// Where the downloaded image for `version` is kept.
    fn stored_image(&self, version: &str) -> PathBuf {
        Path::new(config::EXTENSIONS_STORE)
            .join(version)
            .join(format!("{}.xext", self.name))
    }

    /// The image to use on `version`, if there is one on this computer.
    fn image(&self, version: &str) -> Option<PathBuf> {
        if self.local {
            let image = Path::new(config::EXTENSIONS_LOCAL).join(format!("{}.xext", self.name));
            return image.exists().then_some(image);
        }
        self.included_image().or_else(|| {
            let stored = self.stored_image(version);
            stored.exists().then_some(stored)
        })
    }
}

/// Parse an extension.conf: `Key=value` lines, the value optionally in
/// double quotes (the build script reads the same file as shell variables).
fn parse(name: &str, text: &str) -> Extension {
    let mut ext = Extension {
        name: name.to_string(),
        ..Default::default()
    };
    for line in text.lines() {
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let value = value.trim().trim_matches('"');
        match key.trim() {
            "Description" => ext.description = value.to_string(),
            "Title" => ext.title = value.to_string(),
            "Icon" => ext.icon = value.to_string(),
            "Special" => ext.special = value == "yes",
            "Default" => ext.default = value == "yes",
            "Enable" => ext.units = words(value),
            "Disable" => ext.masks = words(value),
            "Setup" => ext.setup = script(value),
            "Cleanup" => ext.cleanup = script(value),
            "Boot" => ext.boot = script(value),
            "Live" => ext.live = value != "no",
            "Requires" => ext.requires = words(value),
            "Conflicts" => ext.conflicts = words(value),
            _ => {}
        }
    }
    ext
}

fn words(value: &str) -> Vec<String> {
    value.split_whitespace().map(str::to_string).collect()
}

/// A hook script's name: a plain file name in the extension's directory
/// (anything else is ignored).
fn script(value: &str) -> Option<String> {
    update::is_plain_file_name(value).then(|| value.to_string())
}

/// The manifests (<name>.conf) in a directory.
fn manifests(dir: &Path) -> Vec<Extension> {
    let mut list = Vec::new();
    if let Ok(dir) = fs::read_dir(dir) {
        for entry in dir.flatten() {
            let file = entry.file_name().to_string_lossy().into_owned();
            if let Some(name) = file.strip_suffix(".conf")
                && let Ok(text) = fs::read_to_string(entry.path())
            {
                list.push(parse(name, &text));
            }
        }
    }
    list
}

/// The extensions of this version of XeeonOS, and those installed from a
/// file, by name.
pub fn known() -> Vec<Extension> {
    let mut list = manifests(Path::new(config::EXTENSIONS_LOCAL));
    for ext in &mut list {
        ext.local = true;
    }
    let mut more = manifests(Path::new(config::EXTENSIONS));
    // The optional ones downloaded for this version.
    if let Ok(version) = running_version() {
        more.extend(manifests(
            &Path::new(config::EXTENSIONS_STORE).join(version),
        ));
    }
    for ext in more {
        // (An active extension from a file shows its own manifest there too.)
        if !list.iter().any(|l| l.name == ext.name) {
            list.push(ext);
        }
    }
    list.sort_by(|a, b| a.name.cmp(&b.name));
    list
}

fn find(name: &str) -> Result<Extension> {
    known().into_iter().find(|e| e.name == name).ok_or_else(|| {
        err(format!(
            "unknown extension '{name}' (see xctl extensions list)"
        ))
    })
}

/// The administrator's choices: `<name>=on|off` lines in
/// /etc/xeeonos/extensions. An extension not listed follows its Default.
fn choices() -> BTreeMap<String, bool> {
    parse_choices(&fs::read_to_string(config::EXTENSIONS_CHOICES).unwrap_or_default())
}

fn parse_choices(text: &str) -> BTreeMap<String, bool> {
    text.lines()
        .filter_map(|l| l.trim().split_once('='))
        .map(|(name, state)| (name.trim().to_string(), state.trim() == "on"))
        .collect()
}

fn set_choice(name: &str, on: bool) -> Result<()> {
    let mut all = choices();
    all.insert(name.to_string(), on);
    let text: String = all
        .iter()
        .map(|(n, on)| format!("{n}={}\n", if *on { "on" } else { "off" }))
        .collect();
    let file = Path::new(config::EXTENSIONS_CHOICES);
    if let Some(dir) = file.parent() {
        fs::create_dir_all(dir)?;
    }
    fs::write(file, text)?;
    Ok(())
}

fn is_on(ext: &Extension, choices: &BTreeMap<String, bool>) -> bool {
    choices.get(&ext.name).copied().unwrap_or(ext.default)
}

/// The names of the optional (downloaded) extensions that are turned on:
/// `xctl update` fetches their copy for the new version.
pub fn enabled_optional() -> Vec<String> {
    let choices = choices();
    known()
        .into_iter()
        .filter(|e| is_on(e, &choices) && !e.local && e.included_image().is_none())
        .map(|e| e.name)
        .collect()
}

/// The name of an extension's file in an update: xeeonos_<v>.<name>.xext
pub fn update_file(version: &str, name: &str) -> String {
    format!("xeeonos_{version}.{name}.xext")
}

/// The extension a file of an update belongs to, if it is one.
pub fn extension_of(file: &str) -> Option<&str> {
    let (_, name) = file.strip_suffix(".xext")?.rsplit_once('.')?;
    Some(name)
}

fn running_version() -> Result<String> {
    crate::version::running().ok_or_else(|| err("this system has no version (IMAGE_VERSION)"))
}

pub fn run(args: &[String]) -> Result<()> {
    match args.first().map(String::as_str) {
        None => list(&[]),
        Some("list") => list(&args[1..]),
        Some("search") => search(&args[1..]),
        Some("enable") => reported(enable(&args[1..])),
        Some("disable") => reported(disable(&args[1..])),
        Some("install") => install(&args[1..]),
        Some("remove") => remove(&args[1..]),
        Some("activate") => activate(),
        Some(other) => Err(err(format!(
            "unknown extensions command '{other}' (expected list, search <text>, enable <name>, \
             disable <name>, install <file> or remove <name>)"
        ))),
    }
}

/// Tell XeeonOS Control Panel how turning an extension on or off ended,
/// through the status file (xeeonos-extension-enable@.service): `done`, with
/// the extensions whose change waits for a restart, or `failed`, with why.
/// Nothing happens when no app follows.
fn reported(result: Result<()>) -> Result<()> {
    match &result {
        Ok(()) => {
            let on = names_on();
            let active = active_now();
            let mut later: Vec<String> =
                on.iter().filter(|n| !active.contains(n)).cloned().collect();
            later.extend(active.iter().filter(|n| !on.contains(n)).cloned());
            note_restart(&later);
            progress::status("done", None, &later.join(" "));
        }
        Err(e) => progress::status("failed", None, &e.to_string()),
    }
    result
}

/// Add `names` to the extensions waiting for a restart (config::EXT_RESTART),
/// for the notification and the top bar. Only root can write it.
pub fn note_restart(names: &[String]) {
    let file = Path::new(config::EXT_RESTART);
    let mut all: Vec<String> = fs::read_to_string(file)
        .unwrap_or_default()
        .split_whitespace()
        .map(str::to_string)
        .collect();
    for n in names {
        if !all.contains(n) {
            all.push(n.clone());
        }
    }
    if all.is_empty() {
        return;
    }
    if let Some(dir) = file.parent() {
        let _ = fs::create_dir_all(dir);
    }
    let _ = fs::write(file, all.join(" ") + "\n");
}

/// The extensions `name` needs, directly or through others, those it needs
/// first (each once; a loop is cut where it closes). `requires` gives an
/// extension's Requires= (None: unknown here).
fn needed(name: &str, requires: &dyn Fn(&str) -> Option<Vec<String>>) -> Vec<String> {
    fn visit(
        name: &str,
        requires: &dyn Fn(&str) -> Option<Vec<String>>,
        seen: &mut Vec<String>,
        out: &mut Vec<String>,
    ) {
        if seen.iter().any(|s| s == name) {
            return;
        }
        seen.push(name.to_string());
        for dep in requires(name).unwrap_or_default() {
            visit(&dep, requires, seen, out);
            if !out.contains(&dep) && dep != seen[0] {
                out.push(dep);
            }
        }
    }
    let (mut seen, mut out) = (Vec::new(), Vec::new());
    visit(name, requires, &mut seen, &mut out);
    out
}

/// The extensions among `on` that need `name`, directly or through others,
/// the ones that need them first (to be turned off in this order).
fn needing(name: &str, all: &[Extension], on: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut queue = vec![name.to_string()];
    while let Some(current) = queue.pop() {
        for ext in all {
            if on.contains(&ext.name)
                && ext.name != name
                && ext.requires.contains(&current)
                && !out.contains(&ext.name)
            {
                out.push(ext.name.clone());
                queue.push(ext.name.clone());
            }
        }
    }
    out.reverse();
    out
}

/// The extensions among `on` that cannot be on together with `ext` (its
/// Conflicts=, or theirs naming it).
fn in_conflict(ext: &Extension, all: &[Extension], on: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for other in all {
        if other.name != ext.name
            && on.contains(&other.name)
            && (ext.conflicts.contains(&other.name) || other.conflicts.contains(&ext.name))
            && !out.contains(&other.name)
        {
            out.push(other.name.clone());
        }
    }
    out
}

/// The names of the extensions turned on.
fn names_on() -> Vec<String> {
    let choices = choices();
    known()
        .into_iter()
        .filter(|e| is_on(e, &choices))
        .map(|e| e.name)
        .collect()
}

/// Ask a yes/no question, or take `yes` (--yes) as the answer.
fn ask(yes: bool, title: &str, text: &str, what: &str) -> Result<bool> {
    if yes {
        println!("{text}");
        return Ok(true);
    }
    if !crate::ui::interactive() {
        return Err(err(format!(
            "{text}\nThere is no terminal to ask on: give --yes to {what}."
        )));
    }
    crate::ui::yes_no(title, text, false)
}

/// Is there a network connection (asked once, without waiting)?
fn network_up() -> bool {
    std::process::Command::new("nm-online")
        .args(["--quiet", "--timeout=3"])
        .status()
        .is_ok_and(|s| s.success())
}

/// The options shared by list and enable: --from <source>,
/// --keyring <file>, and the flags in `flags` (true if one was given).
fn source_options(args: &[String], flags: &[&str]) -> Result<(Option<String>, Vec<PathBuf>, bool)> {
    let mut from = None;
    let mut keyrings = vec![PathBuf::from(config::KEYRING)];
    let mut flag = false;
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
            "--keyring" => keyrings.push(PathBuf::from(
                it.next().ok_or_else(|| err("--keyring needs a file"))?,
            )),
            other if flags.contains(&other) => flag = true,
            other => return Err(err(format!("unknown option: {other}"))),
        }
    }
    Ok((from, keyrings, flag))
}

/// The manifests of the optional extensions published for `version` at
/// `source`: every <name>.conf listed in its signed manifest next to the
/// image xeeonos_<version>.<name>.xext, checked against it.
fn published(source: &Source, version: &str, keyrings: &[PathBuf]) -> Result<Vec<Extension>> {
    let dir = std::env::temp_dir().join(format!("xctl-ext-list-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir)?;
    let _cleanup = update::Cleanup(&dir);
    update::fetch_manifest(source, &dir, keyrings)?;
    let names = update::manifest_files(&fs::read_to_string(dir.join("SHA256SUMS"))?)?;
    let confs: Vec<String> = names
        .iter()
        .filter_map(|n| n.strip_suffix(".conf"))
        .filter(|name| names.contains(&update_file(version, name)))
        .map(|name| format!("{name}.conf"))
        .collect();
    if confs.is_empty() {
        return Ok(Vec::new());
    }
    update::fetch_files(source, &dir, &confs)?;
    update::check_hashes(&dir)?;
    let mut list = manifests(&dir);
    list.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(list)
}

/// The extensions laid over /usr right now (the links made by `activate`).
fn active_now() -> Vec<String> {
    let mut names = Vec::new();
    if let Ok(dir) = fs::read_dir(config::EXTENSIONS_RUN) {
        for entry in dir.flatten() {
            if let Some(name) = entry.file_name().to_string_lossy().strip_suffix(".raw") {
                names.push(name.to_string());
            }
        }
    }
    names
}

/// Where the optional extensions for `version` are published.
pub fn default_source(version: &str) -> String {
    format!("oci://{}:{version}", config::EXT_REGISTRY)
}

/// The files to download for extension `name` on `version`, among the
/// `published` ones: its image, and its manifest if published too.
pub fn files_of(name: &str, version: &str, published: &[String]) -> Option<Vec<String>> {
    let image = update_file(version, name);
    if !published.contains(&image) {
        return None;
    }
    let mut files = vec![image];
    let conf = format!("{name}.conf");
    if published.contains(&conf) {
        files.push(conf);
    }
    Some(files)
}

/// Put a downloaded, verified extension file (and its manifest, if it came
/// with it) into the store.
pub fn store(dir: &Path, version: &str, name: &str) -> Result<()> {
    let ext = Extension {
        name: name.to_string(),
        ..Default::default()
    };
    let image = ext.stored_image(version);
    if let Some(parent) = image.parent() {
        fs::create_dir_all(parent)?;
    }
    // Written under another name first: a half-written image is never used.
    let partial = image.with_extension("partial");
    copy_image(&dir.join(update_file(version, name)), &partial)?;
    fs::rename(&partial, &image)?;
    let conf = dir.join(format!("{name}.conf"));
    if conf.exists() {
        fs::copy(&conf, image.with_extension("conf"))?;
    }
    Ok(())
}

/// Copy an extension image. Some are several GB (rocm-sdk): on Btrfs the
/// copy shares the blocks of the original (reflink), so the download and
/// its stored copy do not take the space twice.
fn copy_image(from: &Path, to: &Path) -> Result<()> {
    let _ = fs::remove_file(to);
    let (from_s, to_s) = (from.to_string_lossy(), to.to_string_lossy());
    if run_program("cp", &["--reflink=auto", "--", &from_s, &to_s]).is_err() {
        fs::copy(from, to)?;
    }
    Ok(())
}

/// One line for `xctl status`: the extensions in use.
pub fn summary() -> Option<String> {
    let mut active = active_now();
    active.sort();
    (!active.is_empty()).then(|| active.join(", "))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn conf() {
        let ext = parse(
            "docker",
            "# comment\nDescription=\"Docker containers\"\nSpecial=no\nDefault=no\n\
             Packages=\"docker docker-compose\"\nEnable=\"docker.socket containerd.service\"\n",
        );
        assert_eq!(ext.description, "Docker containers");
        assert!(!ext.special && !ext.default);
        assert_eq!(ext.units, vec!["docker.socket", "containerd.service"]);
        let ext = parse("flatpak", "Special=yes\nDefault=yes\n");
        assert!(ext.special && ext.default && ext.units.is_empty());
        // Live by default; not one that brings kernel modules.
        assert!(ext.live);
        let ext = parse("touchpad", "Live=no\n");
        assert!(!ext.live);
        assert!(!parse("touchpad", &manifest_text(&ext)).live);
    }

    #[test]
    fn hooks() {
        let ext = parse(
            "ci-hello",
            "Disable=\"a.timer b.service\"\nSetup=setup\nCleanup=\"cleanup\"\nBoot=../boot\n",
        );
        assert_eq!(ext.masks, vec!["a.timer", "b.service"]);
        assert_eq!(ext.setup.as_deref(), Some("setup"));
        assert_eq!(ext.cleanup.as_deref(), Some("cleanup"));
        // Not a plain file name: ignored.
        assert_eq!(ext.boot, None);
        // Written again for an extension from a file, read back the same.
        let again = parse("ci-hello", &manifest_text(&ext));
        assert_eq!(again.masks, ext.masks);
        assert_eq!(again.setup, ext.setup);
        assert_eq!(again.cleanup, ext.cleanup);
    }

    #[test]
    fn on_and_off() {
        let choices = parse_choices("docker=on\nflatpak=off\n\n");
        let ext = |name: &str, default| Extension {
            name: name.into(),
            default,
            ..Default::default()
        };
        assert!(is_on(&ext("docker", false), &choices));
        assert!(!is_on(&ext("flatpak", true), &choices));
        assert!(is_on(&ext("printing", true), &choices));
        assert!(!is_on(&ext("rocm", false), &choices));
    }

    #[test]
    fn dependencies() {
        let ext = |name: &str, requires: &[&str], conflicts: &[&str]| Extension {
            name: name.into(),
            requires: requires.iter().map(|s| s.to_string()).collect(),
            conflicts: conflicts.iter().map(|s| s.to_string()).collect(),
            ..Default::default()
        };
        let all = vec![
            ext("cuda", &["nvidia"], &[]),
            ext("nvidia", &[], &[]),
            ext("ml", &["cuda", "python"], &[]),
            ext("python", &[], &[]),
            ext("rocm", &[], &["rocm-sdk"]),
            ext("rocm-sdk", &[], &[]),
            ext("loop-a", &["loop-b"], &[]),
            ext("loop-b", &["loop-a"], &[]),
        ];
        let lookup = |n: &str| all.iter().find(|e| e.name == n).map(|e| e.requires.clone());
        // What it needs first, each once.
        assert_eq!(needed("ml", &lookup), vec!["nvidia", "cuda", "python"]);
        assert_eq!(needed("nvidia", &lookup), Vec::<String>::new());
        assert_eq!(needed("loop-a", &lookup), vec!["loop-b"]);
        // Who needs it, among those on, the furthest first.
        let on: Vec<String> = ["nvidia", "cuda", "ml", "python"]
            .map(String::from)
            .to_vec();
        assert_eq!(needing("nvidia", &all, &on), vec!["ml", "cuda"]);
        assert_eq!(needing("python", &all, &on), vec!["ml"]);
        assert!(needing("ml", &all, &on).is_empty());
        // Conflicts, named on either side.
        let on = vec!["rocm-sdk".to_string()];
        assert_eq!(in_conflict(&all[4], &all, &on), vec!["rocm-sdk"]);
        let on = vec!["rocm".to_string()];
        assert_eq!(in_conflict(&all[5], &all, &on), vec!["rocm"]);
        // Read from a manifest and written back the same.
        let parsed = parse("ml", "Requires=\"cuda python\"\nConflicts=rocm\n");
        assert_eq!(parsed.requires, vec!["cuda", "python"]);
        assert_eq!(parsed.conflicts, vec!["rocm"]);
        let again = parse("ml", &manifest_text(&parsed));
        assert_eq!(again.requires, parsed.requires);
        assert_eq!(again.conflicts, parsed.conflicts);
        assert_eq!(relations(&parsed), "; needs: cuda, python; not with: rocm");
    }

    #[test]
    fn file_names() {
        let file = update_file("26.12-testing.7", "docker");
        assert_eq!(file, "xeeonos_26.12-testing.7.docker.xext");
        assert_eq!(extension_of(&file), Some("docker"));
        assert_eq!(extension_of("xeeonos_0.1.0.usr-x86-64.abc.raw.zst"), None);
        assert_eq!(extension_of("xeeonos_0.1.0.efi"), None);
    }
}
