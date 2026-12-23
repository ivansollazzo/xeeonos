//! `xctl extensions disable`: turn an extension off.

use super::*;
use xctl_core::i18n::tr;

/// `xctl extensions disable <name>... [--yes] [--no-apply]`
///
/// Several at once: every name is checked first, one question covers them
/// all (special extensions, those that need them), and they are taken away
/// from /usr together.
pub(super) fn disable(args: &[String]) -> Result<()> {
    let (names, options) = names_and_options(args, &[]);
    let mut yes = false;
    let mut no_apply = false;
    for option in &options {
        match option.as_str() {
            "--yes" => yes = true,
            "--no-apply" => no_apply = true,
            other => {
                return Err(err(format!(
                    "unknown option for extensions disable: {other}"
                )));
            }
        }
    }
    if names.is_empty() {
        return Err(err(
            "usage: xctl extensions disable <name>... (see xctl extensions list)",
        ));
    }
    need_root("extensions disable")?;
    // All known first: a name that is not, nothing changes.
    let mut exts = Vec::new();
    for name in &names {
        exts.push(find(name)?);
    }
    let all = known();
    let on = names_on();
    let mut questions: Vec<String> = Vec::new();
    let mut dependents: Vec<String> = Vec::new();
    for name in &names {
        let these: Vec<String> = needing(name, &all, &on)
            .into_iter()
            .filter(|d| !names.contains(d))
            .collect();
        if !these.is_empty() {
            questions.push(format!(
                "{} need {name}: they will be turned off too.",
                these.join(", ")
            ));
            for d in these {
                if !dependents.contains(&d) {
                    dependents.push(d);
                }
            }
        }
    }
    let specials: Vec<&Extension> = exts.iter().filter(|e| e.special).collect();
    for ext in &specials {
        questions.push(format!(
            "{} is a special extension: {}.\nWithout it, what depends on it stops \
             working (nothing is deleted: turning it on again brings everything back).",
            ext.name, ext.description
        ));
    }
    if !questions.is_empty() {
        let text = questions.join("\n");
        if yes {
            for line in &questions {
                if specials
                    .iter()
                    .any(|e| line.starts_with(&format!("{} is a special", e.name)))
                {
                    println!("Warning: {line}");
                } else {
                    println!("{line}");
                }
            }
        } else if !crate::ui::interactive() {
            return Err(err(match specials.first() {
                Some(e) => format!(
                    "{} is a special extension and there is no terminal to ask on (give --yes)",
                    e.name
                ),
                None => {
                    format!("{text}\nThere is no terminal to ask on: give --yes to turn them off.")
                }
            }));
        } else {
            let (title, question) = if specials.is_empty() {
                (tr("Extensions that need it"), text.clone())
            } else {
                (
                    tr("Special extension"),
                    tr("{warning}\n\nTurn {name} off?")
                        .replace("{warning}", &text)
                        .replace("{name}", &names.join(", ")),
                )
            };
            if !crate::ui::yes_no(&title, &question, !specials.is_empty())? {
                println!("Nothing changed.");
                return Ok(());
            }
        }
    }
    progress::status("install", None, "");
    // Those that need them first, then them: all taken away together.
    let mut off: Vec<Extension> = Vec::new();
    for n in &dependents {
        off.push(find(n)?);
    }
    off.extend(exts);
    for ext in &off {
        set_choice(&ext.name, false)?;
    }
    turned_off_all(&off, no_apply);
    let mut results = Vec::new();
    for ext in &off {
        let state = off_state(ext, no_apply);
        println!("Extension {}: {state}.", ext.name);
        results.push((ext.name.clone(), state.to_string()));
    }
    finish(&names, &results, &[], "off")
}

/// Turn off these extensions, in this order.
pub(super) fn turn_off_all(names: &[String], no_apply: bool) -> Result<()> {
    let mut off = Vec::new();
    for n in names {
        off.push(find(n)?);
        set_choice(n, false)?;
    }
    turned_off_all(&off, no_apply);
    for ext in &off {
        println!("Extension {}: {}.", ext.name, off_state(ext, no_apply));
    }
    Ok(())
}

/// Take these extensions away from the running system together, those
/// laid over /usr that can be (the others: only their Cleanup runs, and
/// they stay until the restart).
pub(super) fn turned_off_all(exts: &[Extension], no_apply: bool) {
    let active = active_now();
    let (now, later): (Vec<Extension>, Vec<Extension>) = exts
        .iter()
        .cloned()
        .partition(|e| active.contains(&e.name) && e.live && !no_apply);
    for ext in &later {
        clean_up(ext);
    }
    apply_off_all(&now);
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
