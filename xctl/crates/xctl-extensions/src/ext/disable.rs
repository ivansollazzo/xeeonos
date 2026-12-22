//! `xctl extensions disable`: turn an extension off.

use super::*;
use xctl_core::i18n::tr;

/// `xctl extensions disable <name> [--yes] [--no-apply]`
pub(super) fn disable(args: &[String]) -> Result<()> {
    let mut name = None;
    let mut yes = false;
    let mut no_apply = false;
    for arg in args {
        match arg.as_str() {
            "--yes" => yes = true,
            "--no-apply" => no_apply = true,
            other if name.is_none() && !other.starts_with('-') => name = Some(other.to_string()),
            other => {
                return Err(err(format!(
                    "unknown option for extensions disable: {other}"
                )));
            }
        }
    }
    let name = name
        .ok_or_else(|| err("usage: xctl extensions disable <name> (see xctl extensions list)"))?;
    need_root("extensions disable")?;
    let ext = find(&name)?;
    let dependents = needing(&name, &known(), &names_on());
    if !dependents.is_empty()
        && !ask(
            yes,
            "Extensions that need it",
            &format!(
                "{} need {name}: they will be turned off too.",
                dependents.join(", ")
            ),
            "turn them off",
        )?
    {
        println!("Nothing changed.");
        return Ok(());
    }

    if ext.special {
        let warning = format!(
            "{name} is a special extension: {}.\nWithout it, what depends on it stops \
             working (nothing is deleted: turning it on again brings everything back).",
            ext.description
        );
        if yes {
            println!("Warning: {warning}");
        } else {
            if !crate::ui::interactive() {
                return Err(err(format!(
                    "{name} is a special extension and there is no terminal to ask on (give --yes)"
                )));
            }
            if !crate::ui::yes_no(
                &tr("Special extension"),
                &tr("{warning}\n\nTurn {name} off?")
                    .replace("{warning}", &warning.to_string())
                    .replace("{name}", &name.to_string()),
                true,
            )? {
                println!("Nothing changed.");
                return Ok(());
            }
        }
    }
    progress::status("install", None, "");
    turn_off_all(&dependents, no_apply)?;
    set_choice(&name, false)?;
    turned_off(&ext, no_apply);
    println!("Extension {name}: {}.", off_state(&ext, no_apply));
    Ok(())
}

/// Turn off these extensions, in this order.
pub(super) fn turn_off_all(names: &[String], no_apply: bool) -> Result<()> {
    for n in names {
        let other = find(n)?;
        set_choice(n, false)?;
        turned_off(&other, no_apply);
        println!("Extension {n}: {}.", off_state(&other, no_apply));
    }
    Ok(())
}

/// Take `ext` away from the running system, if it is laid over /usr and
/// can be (otherwise only its Cleanup runs, and it stays until the restart).
pub(super) fn turned_off(ext: &Extension, no_apply: bool) {
    if active_now().contains(&ext.name) && ext.live && !no_apply {
        apply_off(ext);
    } else {
        clean_up(ext);
    }
}

pub(super) fn off_state(ext: &Extension, no_apply: bool) -> &'static str {
    if !active_now().contains(&ext.name) {
        "off"
    } else if no_apply || ext.live {
        "off, from the next restart"
    } else {
        "off, from the next restart (it brings kernel modules)"
    }
}
