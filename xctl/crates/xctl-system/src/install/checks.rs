//! Before installing: can XeeonOS work on this computer? (`xctl
//! install-system --check`, and the first window of the installers.)
//!
//! Each check is ok, a warning (the installation can go on: the person is
//! told) or an error (it cannot: the text says how to fix it).

use std::fs;
use std::path::Path;

use serde_json::{Value, json};

use super::disks::{self, GIB};
use crate::secureboot;
use xctl_core::i18n::tr;

/// Below this, XeeonOS is not installed; below RAM_WARN it works, slowly.
const RAM_MIN: u64 = 2 * GIB;
const RAM_WARN: u64 = 4 * GIB;
/// Battery level below which, without the charger, the installer warns.
const BATTERY_WARN: u32 = 50;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Level {
    Ok,
    Warning,
    Error,
}

#[derive(Clone, Debug)]
pub struct Check {
    pub id: &'static str,
    pub title: &'static str,
    pub level: Level,
    pub text: String,
    /// For the graphical installer, which says it in the person's
    /// language: which text it is, and the values in it.
    pub key: &'static str,
    pub values: Value,
}

pub fn run() -> Vec<Check> {
    let mut list = vec![uefi(), secure_boot(), memory()];
    list.extend(disk_health());
    if let Some(c) = power() {
        list.push(c);
    }
    list
}

pub fn to_json(list: &[Check]) -> Value {
    json!(
        list.iter()
            .map(|c| json!({
                "id": c.id,
                "title": c.title,
                "level": match c.level { Level::Ok => "ok", Level::Warning => "warning", Level::Error => "error" },
                "text": c.text,
                "key": c.key,
                "values": c.values,
            }))
            .collect::<Vec<_>>()
    )
}

/// A check's title and text for the dialog windows, in the language of the
/// moment: the texts of the graphical installer (`key` and `values`), else
/// xctl's English. (The JSON stays in English: the graphical installer
/// translates it itself.)
pub fn shown(c: &Check) -> (String, String) {
    let title = match c.id {
        "memory" => tr("Memory"),
        "disks" => tr("Disk health"),
        "power" => tr("Power supply"),
        _ => c.title.to_string(),
    };
    let text = match c.key {
        "uefi-ok" => tr("The computer started in UEFI mode."),
        "uefi-error" => tr(
            "The computer started in legacy BIOS mode: XeeonOS needs UEFI. Turn on UEFI in the firmware settings (and turn off CSM or Legacy), then start the installation medium again.",
        ),
        "secureboot-on" => tr("On."),
        "secureboot-setup" => tr(
            "In setup mode: the keys of XeeonOS are enrolled at the first start, and Secure Boot turns on.",
        ),
        "secureboot-off" => tr("Off. XeeonOS works without it; it can be turned on later."),
        "memory-error" => tr("{gb} GB: XeeonOS needs at least 2 GB of memory."),
        "memory-warning" => tr("{gb} GB: XeeonOS works, but 4 GB or more are recommended."),
        "memory-ok" => tr("{gb} GB."),
        "disks-ok" => tr("Disks found: {n}; none reports problems."),
        "disks-warning" => tr(
            "{disks}: reports that it is failing (SMART). Better not to install on it, and to copy its files somewhere safe.",
        ),
        "power-mains" => tr("Charger connected (battery {level}%)."),
        "power-ok" => tr("Battery {level}%."),
        "power-warning" => tr("Battery {level}%: connect the charger before installing."),
        _ => return (title, c.text.clone()),
    };
    let value = |k: &str| match &c.values[k] {
        Value::String(s) => s.clone(),
        other => other.to_string(),
    };
    let text = ["gb", "n", "disks", "level"]
        .iter()
        .fold(text, |t, k| t.replace(&format!("{{{k}}}"), &value(k)));
    (title, text)
}

fn uefi() -> Check {
    let ok = Path::new("/sys/firmware/efi").is_dir();
    Check {
        id: "uefi",
        title: "UEFI",
        level: if ok { Level::Ok } else { Level::Error },
        key: if ok { "uefi-ok" } else { "uefi-error" },
        values: json!({}),
        text: if ok {
            "The computer started in UEFI mode.".into()
        } else {
            "The computer started in legacy BIOS mode: XeeonOS needs UEFI. Turn on UEFI \
             in the firmware settings (and turn off CSM or Legacy), then start the \
             installation medium again."
                .into()
        },
    }
}

fn secure_boot() -> Check {
    let state = secureboot::state();
    let key = match state {
        secureboot::State::On => "secureboot-on",
        secureboot::State::Setup => "secureboot-setup",
        secureboot::State::Off => "secureboot-off",
    };
    let text = match state {
        secureboot::State::On => "On.".to_string(),
        secureboot::State::Setup => {
            "In setup mode: the keys of XeeonOS are enrolled at the first start, and \
             Secure Boot turns on."
                .to_string()
        }
        secureboot::State::Off => {
            "Off. XeeonOS works without it; it can be turned on later (docs/secure-boot.md)."
                .to_string()
        }
    };
    Check {
        id: "secureboot",
        title: "Secure Boot",
        level: Level::Ok,
        text,
        key,
        values: json!({}),
    }
}

fn memory() -> Check {
    let total = fs::read_to_string("/proc/meminfo")
        .ok()
        .and_then(|t| {
            t.lines().find_map(|l| {
                l.strip_prefix("MemTotal:")?
                    .split_whitespace()
                    .next()?
                    .parse::<u64>()
                    .ok()
            })
        })
        .unwrap_or(0)
        * 1024;
    // The firmware and the kernel keep some memory: a "4 GB" computer
    // reports a little less.
    let gb = (total as f64 / GIB as f64).round();
    let (level, text, key) = if total + GIB / 2 < RAM_MIN {
        (
            Level::Error,
            format!("{gb:.0} GB: XeeonOS needs at least 2 GB of memory."),
            "memory-error",
        )
    } else if total + GIB / 2 < RAM_WARN {
        (
            Level::Warning,
            format!("{gb:.0} GB: XeeonOS works, but 4 GB or more are recommended."),
            "memory-warning",
        )
    } else {
        (Level::Ok, format!("{gb:.0} GB."), "memory-ok")
    };
    Check {
        id: "memory",
        title: "Memory",
        level,
        text,
        key,
        values: json!({"gb": gb as u64}),
    }
}

/// One warning per disk that reports that it is failing.
fn disk_health() -> Vec<Check> {
    let disks = disks::disks(false).unwrap_or_default();
    let failing: Vec<String> = disks
        .iter()
        .filter(|d| {
            std::process::Command::new("smartctl")
                .args(["--health", "--quietmode=silent", &d.path])
                .status()
                .ok()
                .and_then(|s| s.code())
                .is_some_and(|c| c & (8 | 16) != 0)
        })
        .map(|d| format!("{} ({})", d.model, d.path.trim_start_matches("/dev/")))
        .collect();
    vec![if failing.is_empty() {
        Check {
            id: "disks",
            title: "Disk health",
            level: Level::Ok,
            key: "disks-ok",
            values: json!({"n": disks.len()}),
            text: format!(
                "{} found; none reports problems.",
                match disks.len() {
                    1 => "1 disk".to_string(),
                    n => format!("{n} disks"),
                }
            ),
        }
    } else {
        Check {
            id: "disks",
            title: "Disk health",
            level: Level::Warning,
            key: "disks-warning",
            values: json!({"disks": failing.join(", ")}),
            text: format!(
                "{} reports that it is failing (SMART): better not to install on it, \
                 and to copy its files somewhere safe.",
                failing.join(", ")
            ),
        }
    }]
}

/// Laptops: on battery and low, warn (an installation stopped halfway
/// leaves the disk unusable).
fn power() -> Option<Check> {
    let mut battery = None;
    let mut mains = false;
    for entry in fs::read_dir("/sys/class/power_supply").ok()?.flatten() {
        let dir = entry.path();
        let read = |f: &str| {
            fs::read_to_string(dir.join(f))
                .unwrap_or_default()
                .trim()
                .to_string()
        };
        match read("type").as_str() {
            "Battery" => battery = read("capacity").parse::<u32>().ok().or(battery),
            "Mains" | "USB" => mains |= read("online") == "1",
            _ => {}
        }
    }
    let level = battery?;
    Some(if mains || level >= BATTERY_WARN {
        Check {
            id: "power",
            title: "Power",
            level: Level::Ok,
            key: if mains { "power-mains" } else { "power-ok" },
            values: json!({"level": level}),
            text: if mains {
                format!("Charger connected (battery {level}%).")
            } else {
                format!("Battery {level}%.")
            },
        }
    } else {
        Check {
            id: "power",
            title: "Power",
            level: Level::Warning,
            key: "power-warning",
            values: json!({"level": level}),
            text: format!("Battery {level}%: connect the charger before installing."),
        }
    })
}
