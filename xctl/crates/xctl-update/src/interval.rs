//! `xctl update --set-check-interval`: how often xeeonos-update-check.timer looks for a
//! new version (and new builds of the system extensions turned on).
//!
//! The timer itself says once a day; another interval is a drop-in in
//! /etc, "off" turns the timer off (`xctl update --check` by hand, or the
//! XeeonOS pages of Settings, still work).

use std::fs;
use std::path::Path;

use crate::util::{Result, err, need_root, output_opt, run};

const TIMER: &str = "xeeonos-update-check.timer";
const DROP_IN: &str = "/etc/systemd/system/xeeonos-update-check.timer.d/xeeonos-interval.conf";
/// The intervals offered, as systemd time spans ("1d": the timer's own).
pub const CHOICES: [&str; 4] = ["6h", "1d", "7d", "off"];

/// The interval now: "off" when the timer is off, else the drop-in's (or
/// the default, 1d).
pub fn current() -> String {
    let enabled = output_opt("systemctl", &["is-enabled", TIMER]).unwrap_or_default();
    if enabled.trim() != "enabled" {
        return "off".into();
    }
    fs::read_to_string(DROP_IN)
        .ok()
        .and_then(|s| parse_drop_in(&s))
        .unwrap_or_else(|| "1d".into())
}

fn parse_drop_in(text: &str) -> Option<String> {
    text.lines()
        .filter_map(|l| l.strip_prefix("OnUnitActiveSec="))
        .rfind(|v| !v.is_empty())
        .map(str::to_string)
}

fn drop_in(interval: &str) -> String {
    format!(
        "# Written by `xctl update --set-check-interval`.\n[Timer]\nOnUnitActiveSec=\nOnUnitActiveSec={interval}\n"
    )
}

/// `xctl update --set-check-interval <value>`
pub fn set(value: Option<&str>) -> Result<()> {
    match value {
        Some(value) if CHOICES.contains(&value) => {
            need_root("update --set-check-interval")?;
            let path = Path::new(DROP_IN);
            match value {
                "1d" | "off" => {
                    if path.exists() {
                        fs::remove_file(path)?;
                    }
                }
                v => {
                    fs::create_dir_all(path.parent().unwrap_or(Path::new("/")))?;
                    fs::write(path, drop_in(v))?;
                }
            }
            run("systemctl", &["daemon-reload"])?;
            if value == "off" {
                run("systemctl", &["disable", "--now", TIMER])?;
            } else {
                run("systemctl", &["enable", TIMER])?;
                // Restarted: the new interval counts from now.
                run("systemctl", &["restart", TIMER])?;
            }
            println!("Check interval: {value}");
            Ok(())
        }
        _ => Err(err("usage: xctl update --set-check-interval 6h|1d|7d|off")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drop_ins() {
        assert_eq!(parse_drop_in(&drop_in("6h")).as_deref(), Some("6h"));
        assert_eq!(parse_drop_in("[Timer]\nOnUnitActiveSec=\n"), None);
    }
}
