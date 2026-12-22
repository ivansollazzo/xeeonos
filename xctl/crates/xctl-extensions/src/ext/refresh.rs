//! `xctl update --extensions`: new builds of the extensions turned on, and the files of old versions.

use super::*;

/// `xctl update --extensions [--check] [--from <source>] [--keyring <file>]`:
/// the optional extensions turned on, for the installed version, again from
/// their registry when it has a newer build of them (xeeonos/extensions can
/// publish an extension again for the same XeeonOS version, with a fix), or
/// when they are on but not downloaded. The system is not touched.
pub fn refresh(from: Option<String>, keyrings: &[PathBuf], check: bool) -> Result<()> {
    if !check {
        need_root("update --extensions")?;
    }
    let version = running_version()?;
    let source = Source::parse(&from.unwrap_or_else(|| default_source(&version)));
    let dir = if check {
        std::env::temp_dir().join(format!("xctl-ext-check-{}", std::process::id()))
    } else {
        PathBuf::from(config::EXTENSIONS_CACHE)
    };
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir)?;
    let _cleanup = update::Cleanup(&dir);
    progress::status("check", Some(&version), "");
    update::fetch_manifest(&source, &dir, keyrings)?;
    let manifest = fs::read_to_string(dir.join("SHA256SUMS"))?;
    let hashes = update::manifest_hashes(&manifest);
    let names = update::manifest_files(&manifest)?;

    let choices = choices();
    let mut stale = Vec::new();
    for ext in known() {
        if !is_on(&ext, &choices) || ext.local || ext.included_image().is_some() {
            continue;
        }
        let file = update_file(&version, &ext.name);
        let Some((_, published)) = hashes.iter().find(|(n, _)| *n == file) else {
            println!(
                "Extension {}: not published for XeeonOS {version} (yet)",
                ext.name
            );
            continue;
        };
        let stored = ext.stored_image(&version);
        let why = if !stored.exists() {
            "not downloaded"
        } else if update::file_hash(&stored)? != *published {
            "newer build"
        } else {
            continue;
        };
        stale.push((ext, why));
    }
    // The note for the XeeonOS pages of Settings (only root can write it).
    if check && is_root() {
        let lines: Vec<String> = stale
            .iter()
            .map(|(ext, why)| format!("{} {why}", ext.name))
            .collect();
        set_update_note(&lines);
    }
    if stale.is_empty() {
        progress::status("up-to-date", Some(&version), "");
        println!("Extensions: up to date for XeeonOS {version}.");
        return Ok(());
    }
    if check {
        for (ext, why) in &stale {
            println!("Extension {}: can be updated ({why})", ext.name);
        }
        println!("Update them with: sudo xctl update --extensions");
        return Ok(());
    }

    let active = active_now();
    let mut refresh_now = false;
    let mut later = Vec::new();
    for (i, (ext, why)) in stale.iter().enumerate() {
        progress::item(Some(&format!("{} {}/{}", ext.name, i + 1, stale.len())));
        progress::status("download", Some(&version), "");
        let files = files_of(&ext.name, &version, &names).ok_or_else(|| {
            err(format!(
                "the extension {} is not published for XeeonOS {version}",
                ext.name
            ))
        })?;
        println!("Extension {}: updating ({why})", ext.name);
        update::fetch_files(&source, &dir, &files)?;
        progress::status("verify", None, "");
        update::check_hashes(&dir)?;
        progress::status("install", None, "");
        store(&dir, &version, &ext.name)?;
        if active.contains(&ext.name) {
            if ext.live {
                // The link in /run/extensions points to the stored file:
                // laying the extensions over /usr again uses the new one.
                refresh_now = true;
            } else {
                later.push(ext.name.clone());
            }
        }
        println!("Extension {}: updated.", ext.name);
    }
    progress::item(None);
    if refresh_now {
        progress::status("install", None, "");
        run_program("systemd-sysext", &["refresh"])?;
        after_refresh()?;
    }
    if !later.is_empty() {
        println!(
            "In use from the next restart: {} (kernel modules).",
            later.join(", ")
        );
    }
    set_update_note(&[]);
    super::note_restart(&later);
    // detail: those that need a restart (the app offers one).
    progress::status("done", None, &later.join(" "));
    Ok(())
}

/// Write (or, with no lines, remove) the note of extensions to update.
pub fn set_update_note(lines: &[String]) {
    let file = Path::new(config::EXT_UPDATE_AVAILABLE);
    if lines.is_empty() {
        let _ = fs::remove_file(file);
        return;
    }
    if let Some(dir) = file.parent() {
        let _ = fs::create_dir_all(dir);
    }
    let _ = fs::write(file, lines.join("\n") + "\n");
}

/// Remove the downloaded extensions of versions that are no longer
/// installed (`keep`: the versions in the boot menu).
pub fn prune(keep: &[String]) {
    let Ok(dir) = fs::read_dir(config::EXTENSIONS_STORE) else {
        return;
    };
    for entry in dir.flatten() {
        let version = entry.file_name().to_string_lossy().into_owned();
        if !keep.contains(&version) {
            let _ = fs::remove_dir_all(entry.path());
        }
    }
}
