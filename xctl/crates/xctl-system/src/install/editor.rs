//! The windows of `xctl install-system` (whiptail): how to install, which
//! disk, and for the manual way a partition editor. Each way ends in a plan
//! (install/plan.rs), the same as the graphical installer makes.
//!
//! The partition editor shows the disk as it will be, with what changes:
//! choose a partition to shrink, delete (and restore) it or use it as the
//! EFI System Partition; choose a free area to give it to XeeonOS or create
//! a partition there. Nothing is written until the summary is confirmed.

use std::cell::RefCell;
use std::collections::HashMap;
use xctl_core::i18n::tr;

use super::disks::{self, Disk, Free, GIB, MIB, human, round_down, round_up};
use super::plan::{
    self, Create, ESP_NEEDS_BYTES, Efi, MIN_BYTES, Mode, NEW_FILESYSTEMS, NewBoot, Plan, Resize,
    Role,
};
use crate::ui;
use crate::util::{Result, err};

const TITLE: &str = "Install XeeonOS";

/// How, and where. `None`: the person went back from the first window.
pub fn choose(disks: Vec<Disk>) -> Result<Option<Plan>> {
    if disks.is_empty() {
        return Err(err("no disk found to install XeeonOS on"));
    }
    loop {
        let how = [
            ("whole", "Erase a disk and install XeeonOS"),
            ("free", "Install next to another system (in the free space)"),
            (
                "manual",
                "Manual: resize, delete and create partitions, choose the space",
            ),
        ];
        let items = pairs(&how);
        let Some(mode) = ui::menu(
            &tr(TITLE),
            &tr("How do you want to install XeeonOS?"),
            &items,
            None,
        )?
        else {
            return Ok(None);
        };
        let fits = |d: &Disk| match mode.as_str() {
            "whole" => d.size >= MIN_BYTES,
            "free" => free_space_problem(d).is_none(),
            _ => true,
        };
        let items: Vec<(String, String)> = disks
            .iter()
            .filter(|d| fits(d))
            .map(|d| (d.path.clone(), disk_line(d)))
            .collect();
        if items.is_empty() {
            let why: Vec<String> = disks.iter().filter_map(free_space_problem).collect();
            ui::message(
                &tr(TITLE),
                &tr(
                    "No disk fits. XeeonOS needs {size} on a whole disk, or {size} of free \
                     space next to another system.\n\n{why}",
                )
                .replace("{size}", &human(MIN_BYTES))
                .replace("{why}", &why.join("\n")),
            )?;
            continue;
        }
        let Some(path) = ui::menu(&tr(TITLE), &tr("Choose the disk:"), &items, None)? else {
            continue;
        };
        let plan = match mode.as_str() {
            "whole" => Plan::new(&path, Mode::Whole),
            "free" => Plan::new(&path, Mode::Free),
            _ => {
                ui::working(&tr(TITLE), &tr("Looking at the partitions..."));
                let disk = disks::disk(&path, true)?;
                match edit(&disk)? {
                    Some(plan) => plan,
                    None => continue,
                }
            }
        };
        return Ok(Some(plan));
    }
}

/// "/dev/nvme0n1  512.0 GiB  Samsung 980  (Windows 11, 100.0 GiB free)"
fn disk_line(d: &Disk) -> String {
    let mut what = d.systems();
    if d.parts.is_empty() {
        what.push("empty".into());
    } else {
        what.push(format!("{} free", human(d.largest_free())));
    }
    if d.failing {
        what.push("FAILING".into());
    }
    format!("{}  ({})", d.label(), what.join(", "))
}

fn pairs(list: &[(&str, &str)]) -> Vec<(String, String)> {
    list.iter()
        .map(|(t, d)| (t.to_string(), d.to_string()))
        .collect()
}

/// Why XeeonOS cannot go into the free space of `disk` as it is.
pub fn free_space_problem(disk: &Disk) -> Option<String> {
    if !disk.gpt {
        return Some(format!(
            "{} has no GPT partition table (an old MBR disk, or empty)",
            disk.path
        ));
    }
    if let Some((_, name)) = disk.own_type_part() {
        return Some(format!(
            "{} already has a {name} partition of another system",
            disk.path
        ));
    }
    if disk.largest_free() < MIN_BYTES {
        return Some(format!(
            "{} has {} of free space; XeeonOS needs {}",
            disk.path,
            human(disk.largest_free()),
            human(MIN_BYTES)
        ));
    }
    None
}

/// The partition editor. `None`: the person went back.
fn edit(disk: &Disk) -> Result<Option<Plan>> {
    // The free space of an ESP is measured once (it means mounting it).
    let measured: RefCell<HashMap<String, Option<u64>>> = RefCell::new(HashMap::new());
    let esp_free = |node: &str| -> Option<u64> {
        *measured
            .borrow_mut()
            .entry(node.to_string())
            .or_insert_with(|| super::esp_free(node).ok())
    };
    let mut plan = plan::suggest(disk);
    let mut history: Vec<Plan> = Vec::new();
    loop {
        let layout = plan::layout(disk, &plan, &esp_free);
        let mut items: Vec<(String, String)> = Vec::new();
        let mut xeeonos_shown = false;
        for (i, it) in layout.items.iter().enumerate() {
            let node = it.node.clone().unwrap_or_default();
            let short = node.trim_start_matches("/dev/");
            let (tag, what) = match it.role {
                Role::SlotA | Role::FirstBoot => {
                    if xeeonos_shown {
                        continue;
                    }
                    xeeonos_shown = true;
                    let size = layout.xeeonos_size().unwrap_or(it.size);
                    items.push((
                        "x".into(),
                        format!(
                            "{:<10} {:<24} {:>10}  << XeeonOS",
                            "",
                            "XeeonOS (system + data)",
                            human(size)
                        ),
                    ));
                    continue;
                }
                Role::Keep => (format!("p{node}"), String::new()),
                Role::Resized(from) => (
                    format!("p{node}"),
                    format!("<< shrink from {}", human(from)),
                ),
                Role::Deleted => (format!("p{node}"), "<< DELETE".into()),
                Role::Efi => (format!("p{node}"), "<< EFI (systemd-boot)".into()),
                Role::Created => (format!("c{i}"), "<< new".into()),
                Role::NewEsp => ("x".into(), "<< new EFI".into()),
                Role::Boot => ("x".into(), "<< new Boot (automatic)".into()),
            };
            let title = if it.fstype.is_empty() || it.role == Role::NewEsp || it.role == Role::Boot
            {
                it.title.clone()
            } else {
                format!("{} ({})", it.title, it.fstype)
            };
            items.push((
                format!("{tag}#{i}"),
                format!(
                    "{short:<10} {:<24} {:>10}  {what}",
                    cut(&title, 24),
                    human(it.size)
                ),
            ));
        }
        for (i, f) in layout.free.iter().enumerate() {
            items.push((
                format!("f{i}"),
                format!("{:<10} {:<24} {:>10}", "", "free space", human(f.size)),
            ));
        }
        items.push(("efi".into(), "-- EFI System Partition...".into()));
        if !history.is_empty() {
            items.push(("undo".into(), "-- Undo the last change".into()));
        }
        items.push(("done".into(), "-- Done".into()));

        let mut text = format!("{}\n", disk.label());
        if layout.new_boot == NewBoot::Xbootldr {
            text.push_str(&format!(
                "A boot partition (1 GiB) is added: the EFI System Partition has less than {} free.\n",
                human(ESP_NEEDS_BYTES)
            ));
        }
        match layout.errors.first() {
            Some(e) => text.push_str(&format!("! {}", cut(e, 140))),
            None => text.push_str("Ready: choose Done to see the summary."),
        }
        let Some(choice) = ui::menu(&tr("Manual installation"), &text, &items, Some("done"))?
        else {
            return Ok(None);
        };

        let before = plan.clone();
        match choice.as_str() {
            "done" => {
                if layout.errors.is_empty() {
                    return Ok(Some(plan));
                }
                ui::message(&tr("Manual installation"), &layout.errors.join("\n\n"))?;
            }
            "undo" => {
                if let Some(p) = history.pop() {
                    plan = p;
                }
                continue;
            }
            "efi" => choose_efi(disk, &mut plan)?,
            c if c.starts_with('x') => xeeonos_menu(disk, &mut plan, &esp_free)?,
            c if c.starts_with('p') => {
                let node = c[1..].split('#').next().unwrap_or_default();
                if let Some(part) = disk.part(node) {
                    partition_menu(part, &mut plan)?;
                }
            }
            c if c.starts_with('c') => {
                let index: usize = c
                    .split('#')
                    .nth(1)
                    .and_then(|n| n.parse().ok())
                    .unwrap_or(usize::MAX);
                if let Some(it) = layout.items.get(index) {
                    let remove = ui::yes_no(
                        &tr("New partition"),
                        &tr("Remove the new partition {title} ({size})?")
                            .replace("{title}", &it.title.to_string())
                            .replace("{size}", &human(it.size).to_string()),
                        false,
                    )?;
                    if remove {
                        plan.create.retain(|c| c.start != it.start);
                    }
                }
            }
            c if c.starts_with('f') => {
                let index: usize = c[1..].parse().unwrap_or(usize::MAX);
                if let Some(f) = layout.free.get(index) {
                    free_menu(*f, &mut plan)?;
                }
            }
            _ => {}
        }
        if plan != before {
            history.push(before);
        }
    }
}

fn cut(text: &str, n: usize) -> String {
    if text.chars().count() <= n {
        text.to_string()
    } else {
        let mut s: String = text.chars().take(n.saturating_sub(1)).collect();
        s.push('~');
        s
    }
}

/// A partition: shrink, delete, restore, use as the EFI System Partition.
fn partition_menu(part: &disks::Part, plan: &mut Plan) -> Result<()> {
    let deleted = plan.delete.contains(&part.node);
    let resized = plan.resize.iter().any(|r| r.partition == part.node);
    let mut items: Vec<(String, String)> = Vec::new();
    if deleted || resized {
        items.push(("restore".into(), tr("Restore: leave it as it is")));
    }
    if !deleted {
        match (&part.no_shrink, part.min_size) {
            (None, Some(min)) if min < part.size => {
                items.push(("resize".into(), format!("Resize (at least {})", human(min))))
            }
            (Some(why), _) => items.push(("cannot".into(), format!("(Cannot be resized: {why})"))),
            _ => {}
        }
        items.push(("delete".into(), tr("Delete (everything on it is lost)")));
        if part.is_esp() {
            items.push(("efi".into(), tr("Use as the EFI System Partition")));
        }
    }
    let mut text = format!("{}  {}  {}", part.node, part.title(), human(part.size));
    if let Some(u) = part.used {
        text.push_str(&format!("\n{} used", human(u)));
    }
    let Some(choice) = ui::menu(&tr("Partition"), &text, &items, None)? else {
        return Ok(());
    };
    match choice.as_str() {
        "restore" => {
            plan.delete.retain(|n| *n != part.node);
            plan.resize.retain(|r| r.partition != part.node);
        }
        "delete" => {
            plan.resize.retain(|r| r.partition != part.node);
            plan.delete.push(part.node.clone());
            if plan.efi == Some(Efi::Existing(part.node.clone())) {
                plan.efi = Some(Efi::New);
            }
            // The space freed may make a different area the obvious one;
            // the person chooses it again.
        }
        "resize" => {
            let min = part.min_size.unwrap_or(part.size);
            let Some(size) = ask_size(
                "Resize",
                &format!(
                    "New size of {} ({} now, at least {}). The space freed comes after it.",
                    part.node,
                    human(part.size),
                    human(min)
                ),
                part.size,
            )?
            else {
                return Ok(());
            };
            let size = round_up(size.max(min), MIB);
            plan.resize.retain(|r| r.partition != part.node);
            if size < part.size {
                plan.resize.push(Resize {
                    partition: part.node.clone(),
                    size,
                });
            }
        }
        "efi" => plan.efi = Some(Efi::Existing(part.node.clone())),
        _ => {}
    }
    Ok(())
}

/// A free area: for XeeonOS, or a new partition.
fn free_menu(f: Free, plan: &mut Plan) -> Result<()> {
    let mut items = Vec::new();
    if f.size >= MIN_BYTES {
        items.push(("xeeonos".to_string(), tr("Give it to XeeonOS")));
    }
    items.push(("create".to_string(), tr("Create a partition here")));
    let Some(choice) = ui::menu(
        &tr("Free space"),
        &tr("{size} of free space").replace("{size}", &human(f.size).to_string()),
        &items,
        None,
    )?
    else {
        return Ok(());
    };
    let start = round_up(f.start, MIB);
    let room = round_down(f.start + f.size, MIB).saturating_sub(start);
    match choice.as_str() {
        "xeeonos" => {
            // An area next to the one XeeonOS has grows it.
            let mut area = Free { start, size: room };
            if let Some(x) = plan.xeeonos
                && (x.start + x.size == start || start + room == x.start)
            {
                area = Free {
                    start: x.start.min(start),
                    size: x.size + room,
                };
            }
            plan.xeeonos = Some(area);
        }
        "create" => {
            let Some(size) = ask_size("New partition", "Size of the new partition:", room)? else {
                return Ok(());
            };
            let size = round_down(size.min(room), MIB);
            if size < 16 * MIB {
                ui::message(&tr("New partition"), &tr("A partition is at least 16 MiB."))?;
                return Ok(());
            }
            let fs_items: Vec<(String, String)> = NEW_FILESYSTEMS
                .iter()
                .map(|f| {
                    let what = match *f {
                        "ext4" => "ext4 (Linux)",
                        "ntfs" => "NTFS (Windows)",
                        "exfat" => "exFAT (every system)",
                        _ => "FAT32 (every system, files up to 4 GB)",
                    };
                    (f.to_string(), what.to_string())
                })
                .collect();
            let Some(filesystem) = ui::menu(
                &tr("New partition"),
                &tr("File system:"),
                &fs_items,
                Some("ext4"),
            )?
            else {
                return Ok(());
            };
            let Some(label) = ui::input(&tr("New partition"), &tr("Name (label):"), &tr("Data"))?
            else {
                return Ok(());
            };
            // In the area XeeonOS uses, the new partition comes after it.
            let mut at = start;
            if let Some(x) = plan.xeeonos
                && x.start <= start
                && start < x.start + x.size
            {
                at = x.start + x.size - size;
                plan.xeeonos = Some(Free {
                    start: x.start,
                    size: x.size - size,
                });
            }
            plan.create.push(Create {
                start: at,
                size,
                filesystem,
                label: label.trim().to_string(),
            });
        }
        _ => {}
    }
    Ok(())
}

/// The space for XeeonOS: its size, or none.
fn xeeonos_menu(
    disk: &Disk,
    plan: &mut Plan,
    esp_free: &dyn Fn(&str) -> Option<u64>,
) -> Result<()> {
    let Some(x) = plan.xeeonos else {
        return Ok(());
    };
    let items = pairs(&[
        ("size", "Change the size"),
        ("remove", "Do not use this space for XeeonOS"),
    ]);
    let text = format!(
        "XeeonOS: {} (at least {}). It holds the system (two copies, for safe \
         updates) and the encrypted user data.",
        human(x.size),
        human(MIN_BYTES)
    );
    let Some(choice) = ui::menu(&tr("XeeonOS"), &text, &items, None)? else {
        return Ok(());
    };
    match choice.as_str() {
        "remove" => plan.xeeonos = None,
        "size" => {
            // The largest it can be: the whole free area it is in.
            let mut without = plan.clone();
            without.xeeonos = None;
            let layout = plan::layout(disk, &without, esp_free);
            let max = layout
                .free
                .iter()
                .find(|f| f.start <= x.start + MIB && x.start < f.start + f.size)
                .map(|f| round_down(f.start + f.size, MIB) - x.start)
                .unwrap_or(x.size);
            let Some(size) = ask_size(
                "XeeonOS",
                &format!(
                    "Size for XeeonOS ({} to {}). What stays free must then get a partition.",
                    human(MIN_BYTES),
                    human(max)
                ),
                x.size,
            )?
            else {
                return Ok(());
            };
            let size = round_down(size.clamp(MIN_BYTES.min(max), max), MIB);
            plan.xeeonos = Some(Free {
                start: x.start,
                size,
            });
        }
        _ => {}
    }
    Ok(())
}

/// The EFI System Partition: one of the disk's, or a new one.
fn choose_efi(disk: &Disk, plan: &mut Plan) -> Result<()> {
    let mut items: Vec<(String, String)> = disk
        .parts
        .iter()
        .filter(|p| p.is_esp() && !plan.delete.contains(&p.node))
        .map(|p| (p.node.clone(), format!("{}  {}", p.node, human(p.size))))
        .collect();
    items.push((
        "new".into(),
        tr("A new one (1 GiB of the space for XeeonOS)"),
    ));
    let current = match &plan.efi {
        Some(Efi::Existing(n)) => Some(n.as_str()),
        Some(Efi::New) => Some("new"),
        None => None,
    };
    let Some(choice) = ui::menu(
        &tr("EFI System Partition"),
        &tr("Where systemd-boot goes (and the kernels, if it has room):"),
        &items,
        current,
    )?
    else {
        return Ok(());
    };
    plan.efi = Some(if choice == "new" {
        Efi::New
    } else {
        Efi::Existing(choice)
    });
    Ok(())
}

/// A size typed by the person: "40", "40G", "40.5 GiB", "500M".
fn ask_size(title: &str, text: &str, now: u64) -> Result<Option<u64>> {
    loop {
        let init = if now >= GIB {
            format!("{:.1}G", now as f64 / GIB as f64)
        } else {
            format!("{}M", now / MIB)
        };
        let Some(answer) = ui::input(
            title,
            &tr("{text}\n\nIn GiB (or M for MiB):").replace("{text}", text),
            &init,
        )?
        else {
            return Ok(None);
        };
        match parse_size(&answer) {
            Some(n) => return Ok(Some(n)),
            None => ui::message(
                title,
                &tr("\"{answer}\" is not a size, e.g. 40 or 40G or 500M.")
                    .replace("{answer}", &answer.to_string()),
            )?,
        }
    }
}

pub fn parse_size(text: &str) -> Option<u64> {
    let t = text.trim().to_ascii_lowercase().replace(',', ".");
    let (num, unit) = match t.find(|c: char| c.is_ascii_alphabetic()) {
        Some(i) => (t[..i].trim(), t[i..].trim()),
        None => (t.as_str(), "g"),
    };
    let n: f64 = num.parse().ok().filter(|n: &f64| *n > 0.0)?;
    let unit = match unit {
        "g" | "gb" | "gib" => GIB,
        "m" | "mb" | "mib" => MIB,
        "t" | "tb" | "tib" => 1024 * GIB,
        _ => return None,
    };
    Some((n * unit as f64) as u64)
}

/// What is going to happen, and the go. Deleting or erasing cannot be
/// undone: then the person types the disk's name.
pub fn confirm(disk: &Disk, plan: &Plan, ops: &[String]) -> Result<bool> {
    if !ui::interactive() {
        return Err(err("give --yes to install without a terminal to ask on"));
    }
    let losing = match plan.mode {
        Mode::Whole => true,
        Mode::Free => false,
        Mode::Manual => !plan.delete.is_empty(),
    };
    let encryption = if plan.encrypt {
        "Disk password: asked at every start (chosen at the first start)."
    } else {
        "Disk password: none (the data is encrypted all the same)."
    };
    let summary = format!(
        "{}\n\n{}\n\n{encryption}",
        disk.label(),
        ops.iter()
            .map(|o| format!("  {o}"))
            .collect::<Vec<_>>()
            .join("\n")
    );
    if losing {
        let name = disk.path.trim_start_matches("/dev/");
        let what = if plan.mode == Mode::Whole {
            "EVERYTHING on the disk will be erased."
        } else {
            "The partitions marked DELETE will be erased."
        };
        let mut text = format!("{summary}\n\n{what} To confirm, type {name}:");
        loop {
            let Some(answer) = ui::input(&tr("Summary"), &text, "")? else {
                return Ok(false);
            };
            if answer.trim() == name {
                return Ok(true);
            }
            text = format!(
                "{summary}\n\n{what}\n\"{}\" is not the disk's name. To confirm, type {name}:",
                answer.trim()
            );
        }
    } else {
        ui::yes_no(
            &tr("Summary"),
            &tr("{summary}\n\nThe boot menu also offers the other systems. Install?")
                .replace("{summary}", &summary.to_string()),
            false,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes() {
        assert_eq!(parse_size("40"), Some(40 * GIB));
        assert_eq!(parse_size("40G"), Some(40 * GIB));
        assert_eq!(parse_size(" 1,5 GiB "), Some(3 * GIB / 2));
        assert_eq!(parse_size("500M"), Some(500 * MIB));
        assert_eq!(parse_size("x"), None);
        assert_eq!(parse_size("-3"), None);
        assert_eq!(parse_size("3 parsecs"), None);
    }
}
