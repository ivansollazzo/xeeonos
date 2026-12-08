//! `xctl extensions remove`: turn an optional extension off and delete it.

use super::*;

/// `xctl extensions remove <name>`: turn an optional extension off and delete its
/// images (downloaded, or installed from a file). An included one is part of the system image: it can
/// only be turned off.
pub(super) fn remove(args: &[String]) -> Result<()> {
    let yes = args.iter().any(|a| a == "--yes");
    let rest: Vec<&String> = args.iter().filter(|a| *a != "--yes").collect();
    let [name] = rest[..] else {
        return Err(err(
            "usage: xctl extensions remove <name> [--yes] (see xctl extensions list)",
        ));
    };
    need_root("extensions remove")?;
    let ext = find(name)?;
    if ext.included_image().is_none() {
        let dependents = needing(name, &known(), &names_on());
        if !dependents.is_empty() {
            if !ask(
                yes,
                "Extensions that need it",
                &format!(
                    "{} need {name}: they will be turned off too.",
                    dependents.join(", ")
                ),
                "turn them off",
            )? {
                println!("Nothing changed.");
                return Ok(());
            }
            turn_off_all(&dependents, false)?;
        }
    }
    if ext.included_image().is_none() {
        turned_off(&ext, false);
    }
    if ext.local {
        let dir = Path::new(config::EXTENSIONS_LOCAL);
        let _ = fs::remove_file(dir.join(format!("{name}.xext")));
        let _ = fs::remove_file(dir.join(format!("{name}.conf")));
    } else if ext.included_image().is_some() {
        return Err(err(format!(
            "{name} is included in the system and cannot be removed; \
             turn it off with: sudo xctl extensions disable {name}"
        )));
    }
    if let Ok(dir) = fs::read_dir(config::EXTENSIONS_STORE) {
        for version in dir.flatten() {
            let _ = fs::remove_file(version.path().join(format!("{name}.xext")));
            // The version's directory too, once empty.
            let _ = fs::remove_dir(version.path());
        }
    }
    set_choice(name, false)?;
    if active_now().contains(name) {
        println!("Extension {name}: removed (in use until the next restart).");
    } else {
        println!("Extension {name}: removed.");
    }
    Ok(())
}
