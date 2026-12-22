//! `xctl power`: what "Suspend" does (docs/power.md).
//!
//! Suspend, then hibernate: closing the lid, "Suspend" in the system menu
//! or a computer left alone suspends as usual (back in a second); after
//! some hours asleep (3 by default) the computer wakes up for a moment,
//! hibernates and powers off, so a laptop never runs out of battery while
//! it sleeps. systemd does the work (suspend-then-hibernate, which also
//! hibernates earlier when the battery is about to run out).
//!
//! GNOME and logind always ask for a plain suspend: the drop-in
//! systemd-suspend.service.d/50-xeeonos-power.conf runs `xctl power
//! --suspend` instead, which picks suspend-then-hibernate, or a plain
//! suspend when it is turned off (`--set-hibernate-delay 0`) or when this
//! computer cannot hibernate (swap too small): a suspend always works.
//!
//! The choice is kept in /etc/xeeonos/hibernate-delay (absent: 3 hours),
//! and the delay itself in a drop-in of sleep.conf.

use std::fs;
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::Command;

use crate::util::{Result, err, need_root, output_opt};

/// The choice of `xctl power --set-hibernate-delay`, in hours.
const CHOICE: &str = "/etc/xeeonos/hibernate-delay";
/// Where systemd reads the delay (HibernateDelaySec=); the system's own
/// default, 3h, is in /usr/lib/systemd/sleep.conf.d/50-xeeonos.conf.
const SLEEP_DROP_IN: &str = "/etc/systemd/sleep.conf.d/50-xeeonos.conf";
pub const DEFAULT_HOURS: u32 = 3;
const MAX_HOURS: u32 = 48;
const SLEEP: &str = "/usr/lib/systemd/systemd-sleep";

/// The hours before hibernating (0: never, only suspend).
pub fn hours() -> u32 {
    fs::read_to_string(CHOICE)
        .ok()
        .and_then(|s| parse(&s))
        .unwrap_or(DEFAULT_HOURS)
}

fn parse(s: &str) -> Option<u32> {
    s.trim().parse().ok().filter(|h| *h <= MAX_HOURS)
}

fn describe(hours: u32) -> String {
    match hours {
        0 => "suspend only (never hibernates by itself)".into(),
        1 => "suspend, then hibernate after 1 hour".into(),
        h => format!("suspend, then hibernate after {h} hours"),
    }
}

/// Whether this computer can hibernate (enough swap, hibernation allowed),
/// as logind sees it.
pub fn can_hibernate() -> bool {
    output_opt(
        "busctl",
        &[
            "call",
            "org.freedesktop.login1",
            "/org/freedesktop/login1",
            "org.freedesktop.login1.Manager",
            "CanHibernate",
        ],
    )
    .is_some_and(|answer| answer.trim() == "s \"yes\"")
}

/// What systemd-sleep is asked to do.
fn operation(hours: u32, can_hibernate: bool) -> &'static str {
    if hours > 0 && can_hibernate {
        "suspend-then-hibernate"
    } else {
        "suspend"
    }
}

fn sleep_drop_in(hours: u32) -> String {
    format!(
        "# Written by `xctl power --set-hibernate-delay`.\n[Sleep]\nHibernateDelaySec={hours}h\n"
    )
}

fn set(value: &str) -> Result<()> {
    let hours = parse(value).ok_or_else(|| {
        err(format!(
            "'{value}': give the hours before hibernating, from 1 to {MAX_HOURS}, or 0 to only suspend"
        ))
    })?;
    need_root("power --set-hibernate-delay")?;
    let (choice, drop_in) = (Path::new(CHOICE), Path::new(SLEEP_DROP_IN));
    if hours == DEFAULT_HOURS {
        for path in [choice, drop_in] {
            if path.exists() {
                fs::remove_file(path)?;
            }
        }
    } else {
        fs::create_dir_all(choice.parent().unwrap_or(Path::new("/")))?;
        fs::write(choice, format!("{hours}\n"))?;
        if hours > 0 {
            fs::create_dir_all(drop_in.parent().unwrap_or(Path::new("/")))?;
            fs::write(drop_in, sleep_drop_in(hours))?;
        } else if drop_in.exists() {
            fs::remove_file(drop_in)?;
        }
    }
    println!("Suspend: {}", describe(hours));
    Ok(())
}

pub fn run_power(args: &[String]) -> Result<()> {
    let words: Vec<&str> = args.iter().map(String::as_str).collect();
    match words.as_slice() {
        [] | ["status"] => {
            let hours = hours();
            println!("Suspend: {}", describe(hours));
            if hours > 0 && !can_hibernate() {
                println!(
                    "  (this computer cannot hibernate now, e.g. not enough swap: it only suspends)"
                );
            }
            println!(
                "Change it with: sudo xctl power --set-hibernate-delay <hours (1-{MAX_HOURS}), 0 = only suspend>"
            );
            Ok(())
        }
        ["--set-hibernate-delay", value] => set(value),
        // Run by systemd-suspend.service (as root) in place of a plain
        // suspend. --dry-run: only say what it would do.
        ["--suspend", rest @ ..] => {
            let op = operation(hours(), can_hibernate());
            if rest == ["--dry-run"] {
                println!("{op}");
                return Ok(());
            }
            let e = Command::new(SLEEP).arg(op).exec();
            Err(err(format!("cannot run {SLEEP}: {e}")))
        }
        _ => Err(err("usage: xctl power [--set-hibernate-delay <hours>]")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn choices() {
        assert_eq!(parse("3\n"), Some(3));
        assert_eq!(parse("0"), Some(0));
        assert_eq!(parse("49"), None);
        assert_eq!(parse("two"), None);
        assert_eq!(operation(3, true), "suspend-then-hibernate");
        assert_eq!(operation(0, true), "suspend");
        assert_eq!(operation(3, false), "suspend");
        assert_eq!(describe(1), "suspend, then hibernate after 1 hour");
        assert!(sleep_drop_in(5).contains("HibernateDelaySec=5h"));
    }
}
