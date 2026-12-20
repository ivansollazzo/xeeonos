//! `xctl extensions enable`: turn an extension on (an optional one is downloaded first).

use super::*;

/// `xctl extensions enable <name> [--from <source>] [--keyring <file>] [--yes] [--no-apply]`
pub(super) fn enable(args: &[String]) -> Result<()> {
    // The name first, then the options.
    let (name, options) = match args.split_first() {
        Some((name, rest)) if !name.starts_with('-') => (Some(name.clone()), rest),
        _ => (None, args),
    };
    let mut options = options.to_vec();
    let yes = options.iter().any(|o| o == "--yes");
    options.retain(|o| o != "--yes");
    let (from, keyrings, no_apply) = source_options(&options, &["--no-apply"])?;
    let name =
        name.ok_or_else(|| err("usage: xctl extensions enable <name> (see xctl extensions list)"))?;
    need_root("extensions enable")?;
    let version = running_version()?;
    // The copy built for the running version: by default from the
    // extensions' registry, where every version has its own tag.
    let source = Source::parse(&from.unwrap_or_else(|| default_source(&version)));
    progress::status("check", Some(&version), "");
    let ext = match find(&name) {
        Ok(ext) => ext,
        // Not known here yet: an optional extension, known by its source.
        Err(_) => Extension {
            name: name.clone(),
            ..Default::default()
        },
    };
    if ext.image(&version).is_none() {
        progress::status("download", None, "");
        download(&ext, &version, &source, &keyrings)?;
    }
    // Downloaded just now: its manifest is known from here on.
    let ext = find(&name)?;

    // What it needs: known here, or published for this version.
    let all = known();
    let on = names_on();
    let mut remote: Option<Vec<Extension>> = None;
    if ext
        .requires
        .iter()
        .any(|d| !all.iter().any(|a| &a.name == d))
    {
        remote = Some(published(&source, &version, &keyrings)?);
    }
    let lookup = |n: &str| -> Option<Vec<String>> {
        all.iter()
            .chain(remote.iter().flatten())
            .find(|e| e.name == n)
            .map(|e| e.requires.clone())
    };
    let deps = needed(&name, &lookup);
    if let Some(missing) = deps.iter().find(|d| lookup(d).is_none()) {
        return Err(err(format!(
            "{name} needs the extension {missing}, which is not published for XeeonOS {version}"
        )));
    }
    let deps_off: Vec<String> = deps.into_iter().filter(|d| !on.contains(d)).collect();
    if !deps_off.is_empty()
        && !ask(
            yes,
            "Extensions needed",
            &format!(
                "{name} needs: {}.\nThey will be turned on too.",
                deps_off.join(", ")
            ),
            "turn them on",
        )?
    {
        println!("Nothing changed.");
        return Ok(());
    }

    // What cannot be on with it (or with what it needs), and what needs that.
    let mut turning_on = deps_off.clone();
    turning_on.push(name.clone());
    let mut conflicting: Vec<String> = Vec::new();
    for n in &turning_on {
        let Some(e) = all
            .iter()
            .chain(remote.iter().flatten())
            .find(|e| &e.name == n)
        else {
            continue;
        };
        for c in in_conflict(e, &all, &on) {
            for x in needing(&c, &all, &on).into_iter().chain([c]) {
                if !conflicting.contains(&x) && !turning_on.contains(&x) {
                    conflicting.push(x);
                }
            }
        }
    }
    if !conflicting.is_empty()
        && !ask(
            yes,
            "Extensions in conflict",
            &format!(
                "{name} cannot be on together with: {}.\nThey will be turned off.",
                conflicting.join(", ")
            ),
            "turn them off",
        )?
    {
        println!("Nothing changed.");
        return Ok(());
    }
    progress::status("install", None, "");
    turn_off_all(&conflicting, no_apply)?;
    for d in &deps_off {
        let dep = match find(d) {
            Ok(dep) => dep,
            Err(_) => Extension {
                name: d.clone(),
                ..Default::default()
            },
        };
        if dep.image(&version).is_none() {
            progress::status("download", None, "");
            download(&dep, &version, &source, &keyrings)?;
            progress::status("install", None, "");
        }
        set_choice(d, true)?;
        let dep = find(d)?;
        let state = turned_on(&dep, &version, no_apply)?;
        println!("Extension {d}: {state}.");
    }
    set_choice(&name, true)?;
    // What it needs comes only at the next restart (kernel modules): so
    // does it.
    let active = active_now();
    let wait = no_apply || needed(&name, &lookup).iter().any(|d| !active.contains(d));
    let state = turned_on(&ext, &version, wait)?;
    println!("Extension {name}: {state}.");
    Ok(())
}

/// Lay `ext`, just turned on, over the running system if it can be; what
/// that means, for the message.
pub(super) fn turned_on(ext: &Extension, version: &str, no_apply: bool) -> Result<&'static str> {
    Ok(if active_now().contains(&ext.name) {
        "on"
    } else if no_apply {
        "on, from the next restart"
    } else if !ext.live {
        "on, from the next restart (it brings kernel modules: restart to use it)"
    } else {
        apply_on(ext, version)?;
        "on"
    })
}

/// Download the image of `ext` for `version` (and its manifest) from
/// `source`, checking them against the signed manifest like an update.
pub(super) fn download(
    ext: &Extension,
    version: &str,
    source: &Source,
    keyrings: &[PathBuf],
) -> Result<()> {
    let cache = Path::new(config::EXTENSIONS_CACHE);
    let _ = fs::remove_dir_all(cache);
    fs::create_dir_all(cache)?;
    let _cleanup = update::Cleanup(cache);

    update::fetch_manifest(source, cache, keyrings)?;
    let names = update::manifest_files(&fs::read_to_string(cache.join("SHA256SUMS"))?)?;
    let files = files_of(&ext.name, version, &names).ok_or_else(|| {
        err(format!(
            "the extension {} is not published for XeeonOS {version}",
            ext.name
        ))
    })?;
    update::fetch_files(source, cache, &files)?;
    update::check_hashes(cache)?;
    store(cache, version, &ext.name)
}
