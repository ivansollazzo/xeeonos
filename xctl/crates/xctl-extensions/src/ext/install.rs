//! `xctl extensions install <file>`: an extension image made by someone else (not verified).

use super::*;
use xctl_core::i18n::tr;

/// `xctl extensions install <file> [--yes]`: an extension image from a file. Nobody
/// signed it and XeeonOS cannot check it: say so and ask first.
pub(super) fn install(args: &[String]) -> Result<()> {
    let mut file = None;
    let mut yes = false;
    let mut no_apply = false;
    for arg in args {
        match arg.as_str() {
            "--yes" => yes = true,
            "--no-apply" => no_apply = true,
            other if file.is_none() && !other.starts_with('-') => file = Some(PathBuf::from(other)),
            other => {
                return Err(err(format!(
                    "unknown option for extensions install: {other}"
                )));
            }
        }
    }
    let file =
        file.ok_or_else(|| err("usage: xctl extensions install <file.xext> [--yes] [--no-apply]"))?;
    need_root("extensions install")?;
    if !file.is_file() {
        return Err(err(format!("{} is not a file", file.display())));
    }
    let ext = manifest_inside(&file)?;
    let name = &ext.name;
    if manifests(Path::new(config::EXTENSIONS))
        .iter()
        .any(|e| &e.name == name && e.image(&running_version().unwrap_or_default()).is_some())
        && !Path::new(config::EXTENSIONS_LOCAL)
            .join(format!("{name}.conf"))
            .exists()
    {
        return Err(err(format!(
            "an extension named {name} is already part of XeeonOS (see xctl extensions list)"
        )));
    }

    let warning = format!(
        "{name} ({}) comes from a file: it is not signed and XeeonOS has not checked it. \
         Once on, its programs are part of the system and can do anything on this \
         computer. Install it only if you trust where it comes from.",
        ext.description
    );
    if yes {
        println!("Warning: {warning}");
    } else {
        if !crate::ui::interactive() {
            return Err(err(
                "an extension from a file is not verified and there is no terminal to ask on \
                 (give --yes)",
            ));
        }
        if !crate::ui::yes_no(
            &tr("Extension from a file"),
            &tr("{warning}\n\nInstall {name}?")
                .replace("{warning}", &warning.to_string())
                .replace("{name}", &name.to_string()),
            true,
        )? {
            println!("Nothing changed.");
            return Ok(());
        }
    }

    let dir = Path::new(config::EXTENSIONS_LOCAL);
    fs::create_dir_all(dir)?;
    let image = dir.join(format!("{name}.xext"));
    let partial = image.with_extension("partial");
    fs::copy(&file, &partial)?;
    fs::rename(&partial, &image)?;
    fs::write(dir.join(format!("{name}.conf")), manifest_text(&ext))?;
    set_choice(name, true)?;
    let name = name.clone();
    let mut ext = ext;
    ext.local = true;
    let state = turned_on(&ext, &running_version()?, no_apply)?;
    println!("Extension {name}: installed; {state}.");
    Ok(())
}

/// Read the manifest inside an extension image
/// (usr/lib/xeeonos/extensions/<name>.conf): mount it read-only for a moment.
pub(super) fn manifest_inside(image: &Path) -> Result<Extension> {
    let at = std::env::temp_dir().join(format!("xctl-ext-{}", std::process::id()));
    fs::create_dir_all(&at)?;
    let _cleanup = update::Cleanup(&at);
    output(
        "mount",
        &[
            "--options",
            "loop,ro,nodev,nosuid,noexec",
            &image.to_string_lossy(),
            &at.to_string_lossy(),
        ],
    )
    .map_err(|e| {
        err(format!(
            "{} is not an extension image ({e})",
            image.display()
        ))
    })?;
    let found = manifests(&at.join(config::EXTENSIONS.trim_start_matches('/')));
    let _ = output("umount", &[&at.to_string_lossy()]);
    let mut found = found.into_iter();
    match (found.next(), found.next()) {
        (Some(ext), None) if update::is_plain_file_name(&ext.name) => Ok(ext),
        _ => Err(err(format!(
            "{} has no manifest ({}/<name>.conf)",
            image.display(),
            config::EXTENSIONS
        ))),
    }
}

/// A manifest as text again (what `parse` reads).
pub(super) fn manifest_text(ext: &Extension) -> String {
    let mut text = format!(
        "Description=\"{}\"\nSpecial={}\nDefault=no\nEnable=\"{}\"\nDisable=\"{}\"\n",
        ext.description.replace('"', "'"),
        if ext.special { "yes" } else { "no" },
        ext.units.join(" "),
        ext.masks.join(" ")
    );
    if !ext.live {
        text.push_str("Live=no\n");
    }
    if !ext.requires.is_empty() {
        text.push_str(&format!("Requires=\"{}\"\n", ext.requires.join(" ")));
    }
    if !ext.conflicts.is_empty() {
        text.push_str(&format!("Conflicts=\"{}\"\n", ext.conflicts.join(" ")));
    }
    for (key, value) in [
        ("Setup", &ext.setup),
        ("Cleanup", &ext.cleanup),
        ("Boot", &ext.boot),
    ] {
        if let Some(value) = value {
            text.push_str(&format!("{key}={value}\n"));
        }
    }
    text
}
