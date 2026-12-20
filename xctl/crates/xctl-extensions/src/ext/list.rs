//! `xctl extensions list` and `search`: the installed extensions and those that can be downloaded.

use super::*;

/// What `list` and `search` show.
#[derive(Default)]
pub(super) struct ListOptions {
    /// Only the installed ones (no network needed).
    installed_only: bool,
    /// Only those that can be downloaded.
    available_only: bool,
    /// Only those whose name or description contains this (any case).
    filter: Option<String>,
    /// For programs (XeeonOS Control Panel): JSON instead of text.
    json: bool,
}

/// `xctl extensions list [--installed|--available] [--json] [--from <source>] [--keyring <file>] [--offline]`
pub(super) fn list(args: &[String]) -> Result<()> {
    let mut opts = ListOptions::default();
    let mut rest = Vec::new();
    for arg in args {
        match arg.as_str() {
            "--installed" => opts.installed_only = true,
            "--available" => opts.available_only = true,
            "--json" => opts.json = true,
            _ => rest.push(arg.clone()),
        }
    }
    if opts.installed_only && opts.available_only {
        return Err(err("--installed and --available: give one of the two"));
    }
    show(&rest, &opts)
}

/// `xctl extensions search <text> [list options]`: the installed and the
/// downloadable extensions whose name or description contains <text>.
pub(super) fn search(args: &[String]) -> Result<()> {
    let (text, rest) = match args.split_first() {
        Some((text, rest)) if !text.starts_with('-') => (text.clone(), rest),
        _ => return Err(err("usage: xctl extensions search <text>")),
    };
    let mut opts = ListOptions {
        filter: Some(text.to_lowercase()),
        ..Default::default()
    };
    let mut others = Vec::new();
    for arg in rest {
        match arg.as_str() {
            "--installed" => opts.installed_only = true,
            "--available" => opts.available_only = true,
            _ => others.push(arg.clone()),
        }
    }
    show(&others, &opts)
}

/// Does `ext` match the search text (name or description, any case)?
pub(super) fn matches(ext: &Extension, filter: &Option<String>) -> bool {
    filter.as_ref().is_none_or(|f| {
        ext.name.to_lowercase().contains(f) || ext.description.to_lowercase().contains(f)
    })
}

/// Colours for the state, only on a terminal.
pub(super) fn paint(state: &str, width: usize) -> String {
    let padded = format!("{state:<width$}");
    if !std::io::IsTerminal::is_terminal(&std::io::stdout()) {
        return padded;
    }
    let code = if state == "on" {
        "32" // green
    } else if state == "off" {
        "2" // dim
    } else if state.is_empty() {
        return padded;
    } else {
        "33" // yellow: on or off from the next restart, not downloaded
    };
    format!("\x1b[{code}m{padded}\x1b[0m")
}

/// The two sections: the installed extensions (those of this version, the
/// downloaded ones and those from a file), then those available for this
/// version: their manifests, published with the signed manifest of the
/// extensions' registry.
pub(super) fn show(args: &[String], opts: &ListOptions) -> Result<()> {
    let (from, keyrings, offline) = source_options(args, &["--offline"])?;
    let version = running_version()?;
    let all = known();
    let choices = choices();
    let active = active_now();
    let mut installed = Vec::new();
    let mut json_installed = Vec::new();
    for ext in all.iter().filter(|e| matches(e, &opts.filter)) {
        let on = is_on(ext, &choices);
        let running = active.contains(&ext.name);
        let state = match (on, running) {
            (true, true) => "on",
            (false, false) => "off",
            (true, false) if ext.image(&version).is_none() => "on (not downloaded)",
            (true, false) => "on (from the next restart)",
            (false, true) => "off (from the next restart)",
        };
        let kind = match (ext.local, ext.included_image().is_some(), ext.special) {
            (true, _, _) => "installed from a file, not verified",
            (false, true, true) => "included, special",
            (false, true, false) => "included",
            (false, false, true) => "optional, special",
            (false, false, false) => "optional",
        };
        json_installed.push(json_entry(
            ext,
            Some((on, running, ext.image(&version).is_some())),
        ));
        installed.push((
            ext.name.clone(),
            state.to_string(),
            format!("{} ({kind}){}", ext.description, relations(ext)),
        ));
    }
    let mut json_available = Vec::new();

    // What can be downloaded: not when offline, or asked not to look.
    let mut available = Vec::new();
    let mut note = None;
    if !opts.installed_only {
        if offline {
            note = Some("not checked (--offline)".to_string());
        } else {
            let source = Source::parse(&from.unwrap_or_else(|| default_source(&version)));
            if !matches!(source, Source::Dir(_)) && !network_up() {
                note = Some("not checked: no network".to_string());
            } else {
                match published(&source, &version, &keyrings) {
                    Ok(list) => {
                        for ext in list.iter().filter(|e| {
                            !all.iter().any(|a| a.name == e.name) && matches(e, &opts.filter)
                        }) {
                            json_available.push(json_entry(ext, None));
                            let kind = if ext.special {
                                "optional, special"
                            } else {
                                "optional"
                            };
                            available.push((
                                ext.name.clone(),
                                String::new(),
                                format!("{} ({kind}){}", ext.description, relations(ext)),
                            ));
                        }
                    }
                    Err(e) => note = Some(format!("could not be checked ({e})")),
                }
            }
        }
    }

    if opts.json {
        let answer = serde_json::json!({
            "version": version,
            "installed": json_installed,
            "available": json_available,
            "note": note,
        });
        println!("{answer}");
        return Ok(());
    }

    let width = installed
        .iter()
        .chain(&available)
        .map(|r| r.0.len())
        .max()
        .unwrap_or(0);
    let row = |(name, state, what): &(String, String, String)| {
        println!("  {name:<width$}  {}  {what}", paint(state, 27));
    };
    let none = if opts.filter.is_some() {
        "  nothing found"
    } else {
        "  none"
    };
    if !opts.available_only {
        println!("Installed:");
        if installed.is_empty() {
            println!("{none}");
        }
        installed.iter().for_each(row);
    }
    if !opts.installed_only {
        if !opts.available_only {
            println!();
        }
        println!("Available for XeeonOS {version}:");
        match (&note, available.is_empty()) {
            (Some(note), _) => println!("  {note}"),
            (None, true) => println!("{none}"),
            (None, false) => available.iter().for_each(row),
        }
    }
    println!();
    println!("Turn on or off with: sudo xctl extensions enable|disable <name>");
    Ok(())
}

/// What an extension needs and cannot be on with, for the list.
pub(super) fn relations(ext: &Extension) -> String {
    let mut text = String::new();
    if !ext.requires.is_empty() {
        text.push_str(&format!("; needs: {}", ext.requires.join(", ")));
    }
    if !ext.conflicts.is_empty() {
        text.push_str(&format!("; not with: {}", ext.conflicts.join(", ")));
    }
    text
}

/// One extension for `list --json`; `state` (installed ones only): turned
/// on, in use now, downloaded for this version.
fn json_entry(ext: &Extension, state: Option<(bool, bool, bool)>) -> serde_json::Value {
    let mut entry = serde_json::json!({
        "name": ext.name,
        "title": if ext.title.is_empty() { &ext.name } else { &ext.title },
        "icon": if ext.icon.is_empty() { "application-x-addon-symbolic" } else { &ext.icon },
        "description": ext.description,
        "special": ext.special,
        "live": ext.live,
        "requires": ext.requires,
        "conflicts": ext.conflicts,
    });
    if let Some((on, running, downloaded)) = state {
        entry["on"] = on.into();
        entry["running"] = running.into();
        entry["downloaded"] = downloaded.into();
        entry["included"] = ext.included_image().is_some().into();
        entry["local"] = ext.local.into();
    }
    entry
}
