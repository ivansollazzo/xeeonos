//! `xctl extensions enable`: turn an extension on (an optional one is downloaded first).

use super::*;

/// `xctl extensions enable <name>... [--from <source>] [--keyring <file>] [--yes] [--no-apply]`
///
/// Several at once: every name is checked first (one that is neither here
/// nor published: nothing changes), one question covers them all, and they
/// are laid over /usr together. One that cannot be downloaded or laid is
/// left out, the others go on; a summary at the end says how each ended.
pub(super) fn enable(args: &[String]) -> Result<()> {
    let (names, options) = names_and_options(args, &["--from", "--keyring"]);
    let mut options = options;
    let yes = options.iter().any(|o| o == "--yes");
    options.retain(|o| o != "--yes");
    let (from, keyrings, no_apply) = source_options(&options, &["--no-apply"])?;
    if names.is_empty() {
        return Err(err(
            "usage: xctl extensions enable <name>... (see xctl extensions list)",
        ));
    }
    need_root("extensions enable")?;
    let version = running_version()?;
    // The copy built for the running version: by default from the
    // extensions' registry, where every version has its own tag.
    let source = Source::parse(&from.unwrap_or_else(|| default_source(&version)));
    progress::status("check", Some(&version), "");

    // What is known here, and (only if needed) what is published.
    let all = known();
    let on = names_on();
    let mut remote: Vec<Extension> = Vec::new();
    let mut remote_error: Option<String> = None;
    // Published ones are looked up only for a name, or something one needs,
    // not known here.
    let local = |n: &str| all.iter().find(|e| e.name == n).map(|e| e.requires.clone());
    if names
        .iter()
        .any(|n| local(n).is_none() || needed(n, &local).iter().any(|d| local(d).is_none()))
    {
        match published(&source, &version, &keyrings) {
            Ok(list) => remote = list,
            Err(e) => remote_error = Some(e.to_string()),
        }
    }
    let manifest = |n: &str| all.iter().chain(remote.iter()).find(|e| e.name == n);
    let lookup = |n: &str| manifest(n).map(|e| e.requires.clone());

    // Names neither here nor published: a typing mistake, nothing changes.
    if remote_error.is_none()
        && let Some(unknown) = names.iter().find(|n| manifest(n).is_none())
    {
        return Err(err(format!(
            "unknown extension '{unknown}': not on this computer and not published for \
             XeeonOS {version} (see xctl extensions list). Nothing changed."
        )));
    }

    // What each one needs; one that cannot be turned on is left out.
    let mut failed: Vec<(String, String)> = Vec::new();
    let mut wanted: Vec<String> = Vec::new();
    for name in &names {
        if manifest(name).is_none() {
            let why = remote_error.clone().unwrap_or_default();
            failed.push((name.clone(), why));
            continue;
        }
        let deps = needed(name, &lookup);
        if let Some(missing) = deps.iter().find(|d| manifest(d).is_none()) {
            failed.push((
                name.clone(),
                match &remote_error {
                    Some(e) => format!("it needs {missing}, which could not be looked up: {e}"),
                    None => format!(
                        "it needs the extension {missing}, which is not published for XeeonOS {version}"
                    ),
                },
            ));
            continue;
        }
        wanted.push(name.clone());
    }

    // Everything turned on: what they need first, then them.
    let mut deps_off: Vec<String> = Vec::new();
    let mut questions: Vec<String> = Vec::new();
    let mut what = "go on";
    let mut title = "Extensions";
    for name in &wanted {
        let off: Vec<String> = needed(name, &lookup)
            .into_iter()
            .filter(|d| !on.contains(d) && !wanted.contains(d))
            .collect();
        if !off.is_empty() {
            questions.push(format!("{name} needs: {}.", off.join(", ")));
            for d in off {
                if !deps_off.contains(&d) {
                    deps_off.push(d);
                }
            }
        }
    }
    if !deps_off.is_empty() {
        questions.push("They will be turned on too.".to_string());
        what = "turn them on";
        title = "Extensions needed";
    }
    let mut turning_on = deps_off.clone();
    turning_on.extend(wanted.iter().cloned());

    // Two of them that cannot be on together: nothing to choose for the
    // user here, nothing changes.
    for a in &turning_on {
        for b in &turning_on {
            if a < b
                && let (Some(ea), Some(eb)) = (manifest(a), manifest(b))
                && (ea.conflicts.contains(b) || eb.conflicts.contains(a))
            {
                return Err(err(format!(
                    "{a} and {b} cannot be on together: turn on one of them. Nothing changed."
                )));
            }
        }
    }

    // What is on now and cannot be on with them (or with what they need),
    // and what needs that.
    let mut conflicting: Vec<String> = Vec::new();
    for n in &turning_on {
        let Some(e) = manifest(n) else { continue };
        let mut these: Vec<String> = Vec::new();
        for c in in_conflict(e, &all, &on) {
            for x in needing(&c, &all, &on).into_iter().chain([c]) {
                if !these.contains(&x) && !turning_on.contains(&x) {
                    these.push(x);
                }
            }
        }
        if !these.is_empty() {
            questions.push(format!(
                "{n} cannot be on together with: {}.\nThey will be turned off.",
                these.join(", ")
            ));
            if deps_off.is_empty() {
                what = "turn them off";
                title = "Extensions in conflict";
            }
            for x in these {
                if !conflicting.contains(&x) {
                    conflicting.push(x);
                }
            }
        }
    }
    // Those that bring kernel modules: they start working at the next restart.
    let later: Vec<String> = turning_on
        .iter()
        .filter(|n| !on.contains(n) && manifest(n).is_some_and(|e| !e.live))
        .cloned()
        .collect();
    if !later.is_empty() && !no_apply {
        let line = format!(
            "{} bring kernel modules: they start working at the next restart.",
            later.join(", ")
        );
        if questions.is_empty() {
            println!("{line}");
        } else {
            questions.push(line);
        }
    }
    if !questions.is_empty() && !ask(yes, title, &questions.join("\n"), what)? {
        println!("Nothing changed.");
        return Ok(());
    }

    // Download what is not here yet, one after another; one that fails is
    // left out, with what needs it.
    let missing: Vec<String> = turning_on
        .iter()
        .filter(|n| find(n).ok().and_then(|e| e.image(&version)).is_none())
        .cloned()
        .collect();
    for (i, n) in missing.iter().enumerate() {
        if missing.len() > 1 {
            progress::item(Some(&format!("{n} {}/{}", i + 1, missing.len())));
        }
        progress::status("download", None, "");
        let ext = find(n).unwrap_or_else(|_| Extension {
            name: n.clone(),
            ..Default::default()
        });
        if let Err(e) = download(&ext, &version, &source, &keyrings) {
            failed.push((n.clone(), e.to_string()));
        }
    }
    progress::item(None);
    // What needs one that failed cannot be turned on either.
    loop {
        let before = failed.len();
        for n in &turning_on {
            if failed.iter().any(|(f, _)| f == n) {
                continue;
            }
            if let Some(dep) = lookup(n)
                .unwrap_or_default()
                .iter()
                .find(|d| failed.iter().any(|(f, _)| f == *d))
            {
                failed.push((
                    n.clone(),
                    format!("it needs {dep}, which could not be turned on"),
                ));
            }
        }
        if failed.len() == before {
            break;
        }
    }
    turning_on.retain(|n| !failed.iter().any(|(f, _)| f == n));
    // Turned off only for what is really turned on.
    let still: Vec<String> = conflicting
        .iter()
        .filter(|c| {
            turning_on.iter().any(|n| {
                manifest(n).is_some_and(|e| {
                    in_conflict(e, &all, &on)
                        .iter()
                        .any(|x| x == *c || needing(x, &all, &on).contains(c))
                })
            })
        })
        .cloned()
        .collect();

    progress::status("install", None, "");
    turn_off_all(&still, no_apply)?;
    // Downloaded just now: their manifests are known from here on.
    let mut exts: Vec<Extension> = Vec::new();
    for n in &turning_on {
        set_choice(n, true)?;
        exts.push(find(n)?);
    }
    // Laid over /usr now: the live ones not there yet, unless one they
    // need comes only at the next restart (kernel modules).
    let active = active_now();
    let waits = |e: &Extension| {
        no_apply
            || !e.live
            || needed(&e.name, &lookup)
                .iter()
                .any(|d| !active.contains(d) && manifest(d).is_some_and(|m| !m.live))
    };
    let now: Vec<Extension> = exts
        .iter()
        .filter(|e| !active.contains(&e.name) && !waits(e))
        .cloned()
        .collect();
    for (n, why) in apply_on_all(&now, &version)? {
        // Not laid: not on either (unless it was on before).
        if !on.contains(&n) {
            set_choice(&n, false)?;
        }
        failed.push((n, why));
    }
    let mut results: Vec<(String, String)> = Vec::new();
    for e in &exts {
        if failed.iter().any(|(f, _)| f == &e.name) {
            continue;
        }
        let state = on_state(e, &active, waits(e), no_apply);
        println!("Extension {}: {state}.", e.name);
        results.push((e.name.clone(), state.to_string()));
    }
    finish(&names, &results, &failed, "on")
}

/// The end of a command with one or more names: the extensions that
/// failed, with why, a summary when there were several, and the error.
pub(super) fn finish(
    names: &[String],
    results: &[(String, String)],
    failed: &[(String, String)],
    what: &str,
) -> Result<()> {
    for (n, why) in failed {
        println!("Extension {n}: not turned {what}: {why}");
    }
    if names.len() > 1 {
        let parts: Vec<String> = names
            .iter()
            .map(|n| {
                if failed.iter().any(|(f, _)| f == n) {
                    format!("{n}: failed")
                } else {
                    let state = results
                        .iter()
                        .find(|(r, _)| r == n)
                        .map_or(what, |(_, s)| s.as_str());
                    format!("{n}: {state}")
                }
            })
            .collect();
        println!("Summary: {}", parts.join(" · "));
    }
    let mine: Vec<&(String, String)> = failed.iter().filter(|(f, _)| names.contains(f)).collect();
    match (failed.len(), names.len()) {
        (0, _) => Ok(()),
        (_, 1) if mine.len() == 1 => Err(err(format!("{}: {}", mine[0].0, mine[0].1))),
        _ => Err(err(format!(
            "{} could not be turned {what}: {}",
            if failed.len() == 1 {
                "1 extension".to_string()
            } else {
                format!("{} extensions", failed.len())
            },
            failed
                .iter()
                .map(|(n, _)| n.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        ))),
    }
}

/// The names given on the command line, and the options (with the value
/// of those in `with_value`), in their order.
pub(super) fn names_and_options(
    args: &[String],
    with_value: &[&str],
) -> (Vec<String>, Vec<String>) {
    let (mut names, mut options) = (Vec::new(), Vec::new());
    let mut it = args.iter();
    while let Some(arg) = it.next() {
        if arg.starts_with('-') {
            options.push(arg.clone());
            if with_value.contains(&arg.as_str())
                && let Some(value) = it.next()
            {
                options.push(value.clone());
            }
        } else if !names.contains(arg) {
            names.push(arg.clone());
        }
    }
    (names, options)
}

/// How an extension just turned on ended, for the message.
fn on_state(e: &Extension, active_before: &[String], waits: bool, no_apply: bool) -> &'static str {
    if active_before.contains(&e.name) || active_now().contains(&e.name) {
        "on"
    } else if no_apply || e.live && waits {
        "on, from the next restart"
    } else {
        "on, from the next restart (it brings kernel modules: restart to use it)"
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    fn strings(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn several_names() {
        let (names, options) = names_and_options(
            &strings(&[
                "docker", "--from", "http://x", "gaming", "--yes", "docker", "xshare",
            ]),
            &["--from", "--keyring"],
        );
        assert_eq!(names, strings(&["docker", "gaming", "xshare"]));
        assert_eq!(options, strings(&["--from", "http://x", "--yes"]));
    }
}
