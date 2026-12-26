//! At every boot (`xctl extensions activate`) and after every change: lay the extensions turned on over /usr, start and stop their units, run their hooks.

use super::*;

/// `xctl extensions activate`: run once at every boot (xeeonos-extensions.service),
/// before the services start. Lays the extensions that are on over /usr and
/// brings in what they add: users, device rules, units.
///
/// Normally the initrd has already laid them over /usr, right after the disk
/// was opened and before the system started (`activate --initrd`,
/// xeeonos-extensions-early.service of the initrd, docs/extensions.md): the
/// service manager and udev then started with them in place, and only what
/// the system itself must do is left (users, settings, hooks, units). If the
/// initrd did not lay them (or not the same ones), this lays them as before.
pub(super) fn activate(args: &[String]) -> Result<()> {
    if args.first().map(String::as_str) == Some("--initrd") {
        return activate_initrd();
    }
    need_root("extensions activate")?;
    let (version, mut active, local) = choose()?;
    if active.is_empty() {
        return Ok(());
    }
    let early = laid_by_initrd(&active);
    if early {
        println!("Extensions: laid over /usr by the initrd");
    } else {
        active = refresh_at_boot(active, &local)?;
        if active.is_empty() {
            return Ok(());
        }
    }
    // The same extensions as at the last boot: what it did for them
    // (users and groups in /etc, compiled settings) is still there.
    let key = activation_key(&version, &active);
    let same = fs::read_to_string(config::EXTENSIONS_ACTIVATED).is_ok_and(|k| k == key);
    after_boot_refresh(same, early)?;
    if !same {
        let _ = fs::write(config::EXTENSIONS_ACTIVATED, &key);
    }
    bring_in(&active)?;
    let names: Vec<&str> = active.iter().map(|e| e.name.as_str()).collect();
    println!("Extensions: {}", names.join(", "));
    Ok(())
}

/// `xctl extensions activate --initrd`: run by the initrd inside the system
/// (chroot /sysroot, with the initrd's /run bound on /run), before the switch
/// to it. Only chooses the extensions and makes their links in
/// /run/extensions, for the version that is starting; the initrd then lays
/// them over /sysroot/usr (systemd-sysext --root=/sysroot) and the links stay
/// in /run for the system. The system units their `Disable=` lists are
/// masked in /run too, so that the system starts without them (not started
/// and then stopped). Writes nothing on the disk.
fn activate_initrd() -> Result<()> {
    let (version, active, _) = choose()?;
    for ext in &active {
        mask_runtime(ext);
    }
    let names: Vec<&str> = active.iter().map(|e| e.name.as_str()).collect();
    if names.is_empty() {
        println!("Extensions for XeeonOS {version}: none");
    } else {
        println!("Extensions for XeeonOS {version}: {}", names.join(", "));
    }
    Ok(())
}

/// The extensions that are on and can be laid over /usr on this version,
/// their links made in /run/extensions (and no others): the running
/// version, the extensions, and those of them that come from a file.
fn choose() -> Result<(String, Vec<Extension>, Vec<String>)> {
    let version = running_version()?;
    clear_links();
    let choices = choices();
    let mut active = Vec::new();
    let mut local = Vec::new();
    for ext in known() {
        if !is_on(&ext, &choices) {
            continue;
        }
        let Some(image) = ext.image(&version) else {
            println!(
                "Extension {}: on, but not downloaded for XeeonOS {version} \
                 (sudo xctl extensions enable {})",
                ext.name, ext.name
            );
            continue;
        };
        link(&ext.name, &image)?;
        if ext.local {
            local.push(ext.name.clone());
        }
        active.push(ext);
    }
    // Needs an extension that is not in place: left out (until it is).
    loop {
        let names: Vec<String> = active.iter().map(|e| e.name.clone()).collect();
        let Some(pos) = active
            .iter()
            .position(|e| e.requires.iter().any(|d| !names.contains(d)))
        else {
            break;
        };
        let ext = active.remove(pos);
        let missing: Vec<&String> = ext.requires.iter().filter(|d| !names.contains(d)).collect();
        println!(
            "Extension {}: on, but left out: it needs {}, not in place",
            ext.name,
            missing
                .iter()
                .map(|s| s.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        );
        unlink(&ext.name);
        local.retain(|n| n != &ext.name);
    }
    // Two that cannot be on together (turned on by hand): the second, by
    // name, is left out.
    let names: Vec<String> = active.iter().map(|e| e.name.clone()).collect();
    let mut out = Vec::new();
    for (i, ext) in active.iter().enumerate() {
        if in_conflict(ext, &active[..i], &names)
            .iter()
            .any(|c| !out.contains(c))
        {
            out.push(ext.name.clone());
        }
    }
    for name in &out {
        println!("Extension {name}: on, but left out: it cannot be on together with another one");
        unlink(name);
        local.retain(|n| n != name);
    }
    active.retain(|e| !out.contains(&e.name));
    Ok((version, active, local))
}

/// Where `systemctl mask --runtime` puts its masks.
const RUNTIME_UNITS: &str = "/run/systemd/system";

/// Mask the units of `ext`'s `Disable=` for this boot (as `systemctl mask
/// --runtime`, without a service manager to ask: in the initrd).
fn mask_runtime(ext: &Extension) {
    if ext.masks.is_empty() || fs::create_dir_all(RUNTIME_UNITS).is_err() {
        return;
    }
    for unit in &ext.masks {
        let link = Path::new(RUNTIME_UNITS).join(unit);
        let _ = fs::remove_file(&link);
        let _ = std::os::unix::fs::symlink("/dev/null", &link);
    }
}

/// Undo mask_runtime() for an extension that was left out after all.
fn unmask_runtime(ext: &Extension) {
    for unit in &ext.masks {
        let link = Path::new(RUNTIME_UNITS).join(unit);
        if fs::read_link(&link).is_ok_and(|t| t == Path::new("/dev/null")) {
            let _ = fs::remove_file(&link);
        }
    }
}

/// Remove every link in /run/extensions: only the extensions chosen now stay.
fn clear_links() {
    if let Ok(dir) = fs::read_dir(config::EXTENSIONS_RUN) {
        for entry in dir.flatten() {
            if entry.file_name().to_string_lossy().ends_with(".raw") {
                let _ = fs::remove_file(entry.path());
            }
        }
    }
}

/// Did the initrd lay exactly `active` over /usr? It leaves a mark in /run
/// when it did; each extension laid over /usr shows its release file in
/// /usr/lib/extension-release.d (and only those).
fn laid_by_initrd(active: &[Extension]) -> bool {
    if !Path::new(config::EXTENSIONS_EARLY).exists() {
        return false;
    }
    let mut laid: Vec<String> = fs::read_dir("/usr/lib/extension-release.d")
        .map(|dir| {
            dir.flatten()
                .filter_map(|e| {
                    e.file_name()
                        .to_string_lossy()
                        .strip_prefix("extension-release.")
                        .map(str::to_string)
                })
                .collect()
        })
        .unwrap_or_default();
    laid.sort();
    let mut wanted: Vec<String> = active.iter().map(|e| e.name.clone()).collect();
    wanted.sort();
    if laid != wanted {
        println!(
            "Extensions: the initrd laid {}, the system wants {}: laying them again",
            if laid.is_empty() {
                "none".to_string()
            } else {
                laid.join(", ")
            },
            wanted.join(", ")
        );
        return false;
    }
    true
}

/// Lay the chosen extensions over /usr from the running system (when the
/// initrd did not). An extension from a file made for another version of
/// XeeonOS is refused: go on with XeeonOS's own. Returns those laid.
fn refresh_at_boot(mut active: Vec<Extension>, local: &[String]) -> Result<Vec<Extension>> {
    if run_program("systemd-sysext", &["refresh"]).is_err() {
        if local.is_empty() {
            return Err(err("systemd-sysext could not lay the extensions over /usr"));
        }
        for name in local {
            println!("Extension {name} (from a file): left out, the extensions did not fit.");
            unlink(name);
        }
        for ext in active.iter().filter(|e| local.contains(&e.name)) {
            unmask_runtime(ext);
        }
        active.retain(|e| !local.contains(&e.name));
        if active.is_empty() {
            return Ok(active);
        }
        run_program("systemd-sysext", &["refresh"])?;
    }
    Ok(active)
}

/// What a boot lays over /usr: the version, and each extension's image (path,
/// size, time). A new download, a file installed again or another version
/// changes it.
fn activation_key(version: &str, active: &[Extension]) -> String {
    let mut lines = vec![format!("version {version}")];
    let mut exts: Vec<&Extension> = active.iter().collect();
    exts.sort_by(|a, b| a.name.cmp(&b.name));
    for ext in exts {
        let Some(image) = ext.image(version) else {
            continue;
        };
        let (size, time) = fs::metadata(&image)
            .map(|m| {
                let time = m
                    .modified()
                    .ok()
                    .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                    .map_or(0, |d| d.as_secs());
                (m.len(), time)
            })
            .unwrap_or((0, 0));
        lines.push(format!("{} {} {size} {time}", ext.name, image.display()));
    }
    lines.join("\n") + "\n"
}

/// after_refresh() for a boot. If the boot before laid the same extensions,
/// systemd-sysusers has nothing to add and the settings compiled then are
/// copied instead of compiled again. If the initrd laid them (`early`), the
/// service manager, udev and systemd-tmpfiles started with them already in
/// /usr: nothing to do again. Otherwise (laid only now, after them): their
/// files in /etc and /var (tmpfiles), units, and device rules, applied
/// again to the devices already there (drivers already loaded stay so until
/// the next start).
fn after_boot_refresh(same: bool, early: bool) -> Result<()> {
    if same {
        println!("Extensions: the same as at the last boot");
    } else {
        run_program("systemd-sysusers", &[])?;
    }
    if !early {
        let _ = run_program("systemd-tmpfiles", &["--create", "--boot"]);
        let _ = run_program("udevadm", &["control", "--reload"]);
        let _ = run_program("udevadm", &["trigger", "--action=change"]);
    }
    let cached = Path::new(config::EXTENSIONS_SCHEMAS_CACHE).join("gschemas.compiled");
    let copied = same
        && fs::create_dir_all(config::SCHEMAS_RUN).is_ok()
        && fs::copy(
            &cached,
            Path::new(config::SCHEMAS_RUN).join("gschemas.compiled"),
        )
        .is_ok();
    if !copied {
        compile_schemas();
        let made = Path::new(config::SCHEMAS_RUN).join("gschemas.compiled");
        if made.exists() && fs::create_dir_all(config::EXTENSIONS_SCHEMAS_CACHE).is_ok() {
            let _ = fs::copy(&made, &cached);
        }
    }
    if early {
        return Ok(());
    }
    // The ports they open (docs/firewall.md): the firewall loaded before
    // them. Not waited for: this runs during the boot.
    let _ = run_program(
        "systemctl",
        &["--no-block", "try-reload-or-restart", FIREWALL],
    );
    run_program("systemctl", &["daemon-reload"])
}

/// Turn `ext` on in the running system: lay it over /usr with the others
/// already there, then do what a boot does for it.
pub(super) fn apply_on(ext: &Extension, version: &str) -> Result<()> {
    let failed = apply_on_all(std::slice::from_ref(ext), version)?;
    match failed.into_iter().next() {
        Some((name, why)) => Err(err(format!("the extension {name}: {why}"))),
        None => Ok(()),
    }
}

/// Turn these extensions on in the running system, laying them over /usr
/// together (one systemd-sysext refresh for all of them), then do what a
/// boot does for them. If they do not fit together, they are laid one by
/// one, in this order, to leave out only the ones that do not fit (and
/// those that need them). The ones left out, with why.
pub(super) fn apply_on_all(exts: &[Extension], version: &str) -> Result<Vec<(String, String)>> {
    let mut failed: Vec<(String, String)> = Vec::new();
    let mut laid: Vec<(&Extension, PathBuf)> = Vec::new();
    for ext in exts {
        match ext.image(version) {
            Some(image) => laid.push((ext, image)),
            None => failed.push((
                ext.name.clone(),
                format!("it is not on this computer for XeeonOS {version}"),
            )),
        }
    }
    if laid.is_empty() {
        return Ok(failed);
    }
    for (ext, image) in &laid {
        link(&ext.name, image)?;
    }
    let mut fit: Vec<&Extension> = laid.iter().map(|(ext, _)| *ext).collect();
    if run_program("systemd-sysext", &["refresh"]).is_err() {
        // Back to how it was, then one at a time.
        for (ext, _) in &laid {
            unlink(&ext.name);
        }
        let _ = run_program("systemd-sysext", &["refresh"]);
        fit.clear();
        for (ext, image) in &laid {
            if let Some(dep) = ext
                .requires
                .iter()
                .find(|r| failed.iter().any(|(f, _)| f == *r))
            {
                failed.push((
                    ext.name.clone(),
                    format!("it needs {dep}, which could not be turned on"),
                ));
                continue;
            }
            link(&ext.name, image)?;
            if run_program("systemd-sysext", &["refresh"]).is_err() {
                unlink(&ext.name);
                let _ = run_program("systemd-sysext", &["refresh"]);
                failed.push((
                    ext.name.clone(),
                    "it does not fit this system (made for another version of XeeonOS?)"
                        .to_string(),
                ));
            } else {
                fit.push(ext);
            }
        }
    }
    if !fit.is_empty() {
        after_refresh()?;
        let fit: Vec<Extension> = fit.into_iter().cloned().collect();
        bring_in(&fit)?;
    }
    Ok(failed)
}

/// Turn `ext` off in the running system: stop its services, give back the
/// units it masked, run its Cleanup, and take it away from /usr.
pub(super) fn apply_off(ext: &Extension) {
    apply_off_all(std::slice::from_ref(ext));
}

/// Turn these extensions off in the running system together: stop their
/// services, run their Cleanup, take them away from /usr (one
/// systemd-sysext refresh for all of them) and give back the units they
/// masked.
pub(super) fn apply_off_all(exts: &[Extension]) {
    if exts.is_empty() {
        return;
    }
    let units: Vec<&str> = exts
        .iter()
        .flat_map(|e| e.units.iter().map(String::as_str))
        .collect();
    if !units.is_empty() {
        let mut args = vec!["stop"];
        args.extend(units.iter());
        let _ = run_program("systemctl", &args);
    }
    for ext in exts {
        clean_up(ext);
        unlink(&ext.name);
    }
    if run_program("systemd-sysext", &["refresh"]).is_err() {
        for ext in exts {
            println!(
                "Extension {}: could not be taken away now; gone after the next restart",
                ext.name
            );
        }
    }
    let _ = after_refresh();
    let masks: Vec<&str> = exts
        .iter()
        .flat_map(|e| e.masks.iter().map(String::as_str))
        .collect();
    if !masks.is_empty() {
        let mut args = vec!["unmask", "--runtime"];
        args.extend(masks.iter());
        let _ = run_program("systemctl", &args);
        // What was masked and normally runs starts again.
        let again: Vec<&str> = masks
            .iter()
            .copied()
            .filter(|unit| {
                output("systemctl", &["is-enabled", unit])
                    .is_ok_and(|state| matches!(state.trim(), "enabled" | "static"))
            })
            .collect();
        if !again.is_empty() {
            let mut args = vec!["start", "--no-block"];
            args.extend(again);
            let _ = run_program("systemctl", &args);
        }
    }
}

/// /run/extensions/<name>.raw -> its image: what systemd-sysext lays over /usr.
pub(super) fn link(name: &str, image: &Path) -> Result<()> {
    let run = Path::new(config::EXTENSIONS_RUN);
    fs::create_dir_all(run)?;
    let link = run.join(format!("{name}.raw"));
    let _ = fs::remove_file(&link);
    std::os::unix::fs::symlink(image, &link)?;
    Ok(())
}

pub(super) fn unlink(name: &str) {
    let _ = fs::remove_file(Path::new(config::EXTENSIONS_RUN).join(format!("{name}.raw")));
}

/// After /usr changed: users and groups, device rules and units of the
/// extensions now there (or no longer).
pub(super) fn after_refresh() -> Result<()> {
    run_program("systemd-sysusers", &[])?;
    let _ = run_program("udevadm", &["control", "--reload"]);
    compile_schemas();
    // The ports the extensions open, from /usr/lib/xeeonos/firewall.d
    // (docs/firewall.md): open with them, closed without them.
    let _ = run_program("systemctl", &["try-reload-or-restart", FIREWALL]);
    run_program("systemctl", &["daemon-reload"])
}

/// The firewall: its rules include what the extensions on open.
const FIREWALL: &str = "xeeonos-firewall.service";

/// The settings (GSettings schemas) of the applications in the extensions.
/// The system's compiled list (/usr/share/glib-2.0/schemas/gschemas.compiled)
/// was made without them, and an application whose settings are missing
/// does not start (GNOME Software, Document Scanner). /usr cannot be
/// written: compile the system's and the extensions' together into /run,
/// which GSETTINGS_SCHEMA_DIR points to (usr/lib/environment.d).
pub(super) fn compile_schemas() {
    let schemas = "/usr/share/glib-2.0/schemas";
    if !Path::new(schemas).is_dir() || !Path::new("/usr/bin/glib-compile-schemas").exists() {
        return;
    }
    let compiled = fs::create_dir_all(config::SCHEMAS_RUN).is_ok()
        && run_program(
            "glib-compile-schemas",
            &["--targetdir", config::SCHEMAS_RUN, schemas],
        )
        .is_ok();
    if !compiled {
        println!("Extensions: could not compile the settings of their applications");
    }
}

/// The hooks and services of extensions just laid over /usr: Disable=
/// (masked for this boot only, in /run), Setup= (once), Boot=, Enable=.
pub(super) fn bring_in(exts: &[Extension]) -> Result<()> {
    let masks: Vec<&str> = exts
        .iter()
        .flat_map(|e| e.masks.iter().map(String::as_str))
        .collect();
    if !masks.is_empty() {
        let mut args = vec!["mask", "--runtime", "--now"];
        args.extend(masks.iter());
        if run_program("systemctl", &args).is_err() {
            println!("Extensions: could not mask {}", masks.join(" "));
        }
    }
    for ext in exts {
        // Setup=: once (until the extension is turned off).
        if let Some(script) = &ext.setup {
            let marker = setup_marker(&ext.name);
            if !marker.exists() && run_hook(&ext.name, "Setup", script) {
                fs::create_dir_all(config::EXTENSIONS_SETUP)?;
                fs::write(&marker, "")?;
                println!("Extension {}: set up", ext.name);
            }
        }
        // Boot=: every boot (and when it is turned on).
        if let Some(script) = &ext.boot {
            run_hook(&ext.name, "Boot", script);
        }
    }
    let units: Vec<&str> = exts
        .iter()
        .flat_map(|e| e.units.iter().map(String::as_str))
        .collect();
    if !units.is_empty() {
        let mut args = vec!["start", "--no-block"];
        args.extend(units.iter());
        run_program("systemctl", &args)?;
    }
    Ok(())
}

/// Where an extension's hook scripts are (inside its image, so only while
/// it is laid over /usr).
pub(super) fn hook_path(name: &str, script: &str) -> PathBuf {
    Path::new(config::EXTENSIONS).join(name).join(script)
}

pub(super) fn setup_marker(name: &str) -> PathBuf {
    Path::new(config::EXTENSIONS_SETUP).join(name)
}

/// Run one hook script of `name`; a failure is reported, not fatal (the
/// rest of the system must still start).
pub(super) fn run_hook(name: &str, kind: &str, script: &str) -> bool {
    let path = hook_path(name, script);
    if !path.is_file() {
        println!(
            "Extension {name}: its {kind} script {} is missing",
            path.display()
        );
        return false;
    }
    let ok = std::process::Command::new(&path)
        .env("XEEONOS_EXTENSION", name)
        .status()
        .is_ok_and(|s| s.success());
    if !ok {
        println!("Extension {name}: its {kind} script failed");
    }
    ok
}

/// What an extension does when it is turned off or removed: run its Cleanup
/// script, if its Setup ran (while the extension, and so the script, is
/// still laid over /usr).
pub(super) fn clean_up(ext: &Extension) {
    let marker = setup_marker(&ext.name);
    if !marker.exists() {
        return;
    }
    if let Some(script) = &ext.cleanup {
        if active_now().contains(&ext.name) {
            if run_hook(&ext.name, "Cleanup", script) {
                println!("Extension {}: cleaned up", ext.name);
            }
        } else {
            println!(
                "Extension {}: not in use, its Cleanup script cannot run",
                ext.name
            );
        }
    }
    // Turned on again later, its Setup runs again.
    let _ = fs::remove_file(marker);
}
