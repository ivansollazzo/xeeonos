//! A plan: what the installer is going to do to a disk, decided by the
//! windows (`xctl install-system`), by the graphical installer, or given as
//! a JSON file (`--plan`). Every way of choosing ends in a plan, and a plan
//! is checked here before anything is written, whoever made it.
//!
//! Three modes:
//! - `whole`: erase the disk; a new partition table (systemd-repart);
//! - `free`: into the largest free area, next to another system;
//! - `manual`: the partition editor's choices: partitions to shrink, delete
//!   and create, the EFI System Partition to use (or a new one), and the
//!   area for XeeonOS.
//!
//! In every mode the installer creates only the boot partition (if needed)
//! and /usr slot A; slot B and the data partition are created by the
//! installed system at its first boot, in the free space after slot A
//! (/usr/lib/repart.d, the single source of truth for the layout). The data
//! partition takes all the free space there is, at the first boot and after
//! a factory reset: so in a manual plan the area for XeeonOS must be the
//! only free space left on the disk.
//!
//! ```json
//! {"disk": "/dev/vda", "mode": "manual",
//!  "resize": [{"partition": "/dev/vda2", "size": 268435456000}],
//!  "delete": ["/dev/vda3"],
//!  "create": [{"start": 1048576, "size": 1073741824, "filesystem": "ext4", "label": "Data"}],
//!  "efi": "/dev/vda1",
//!  "xeeonos": {"start": 268436504576, "size": 107374182400},
//!  "encrypt": false, "language": "it_IT.UTF-8", "keyboard": "it"}
//! ```
//! Sizes and positions are in bytes (whole MiB). `"efi": "new"` puts a new
//! EFI System Partition (1 GiB) at the start of the area for XeeonOS.

use serde_json::{Value, json};

use super::disks::{Disk, Free, GIB, MIB, Part, human, round_down, round_up};
use crate::util::{Result, err};

/// The installed system needs: ESP 1G, two /usr slots of 8G + 128M, and at
/// least 4G of data. Below this size the first boot cannot create its layout.
pub const MIN_BYTES: u64 = 24 * GIB;
/// Free space an existing EFI System Partition needs to be used: two
/// kernels (the running version and the next one, each with the graphics
/// drivers and their firmware in its initrd) and systemd-boot.
pub const ESP_NEEDS_BYTES: u64 = 500 * MIB;
/// A boot partition (ESP or XBOOTLDR) made by the installer.
pub const BOOT_BYTES: u64 = GIB;
/// Slot A: verity hash tree + /usr.
pub const VERITY_BYTES: u64 = 128 * MIB;
pub const USR_BYTES: u64 = 8 * GIB;
/// What the first boot needs after slot A: slot B and at least 4G of data.
const AFTER_SLOT_A: u64 = VERITY_BYTES + USR_BYTES + 4 * GIB;
/// Free space left elsewhere on the disk must be smaller than this (the data
/// partition would take it at the first boot).
pub const MAX_OTHER_FREE: u64 = GIB;
/// The file systems a new partition can have.
pub const NEW_FILESYSTEMS: &[&str] = &["ext4", "ntfs", "exfat", "vfat"];

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Mode {
    Whole,
    Free,
    Manual,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Resize {
    pub partition: String,
    pub size: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Create {
    pub start: u64,
    pub size: u64,
    pub filesystem: String,
    pub label: String,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Efi {
    Existing(String),
    New,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Plan {
    pub disk: String,
    pub mode: Mode,
    pub resize: Vec<Resize>,
    pub delete: Vec<String>,
    pub create: Vec<Create>,
    pub efi: Option<Efi>,
    /// Start and size of the area for XeeonOS.
    pub xeeonos: Option<Free>,
    pub encrypt: bool,
    pub language: Option<String>,
    pub keyboard: Option<String>,
    /// `free` mode: put the kernels into a new boot partition even if the
    /// EFI System Partition has room (tests).
    pub separate_boot: bool,
}

impl Plan {
    pub fn new(disk: &str, mode: Mode) -> Plan {
        Plan {
            disk: disk.to_string(),
            mode,
            resize: Vec::new(),
            delete: Vec::new(),
            create: Vec::new(),
            efi: None,
            xeeonos: None,
            encrypt: false,
            language: None,
            keyboard: None,
            separate_boot: false,
        }
    }

    pub fn parse(text: &str) -> Result<Plan> {
        let v: Value =
            serde_json::from_str(text).map_err(|e| err(format!("the plan is not JSON: {e}")))?;
        let s = |key: &str| v[key].as_str().map(str::to_string);
        let disk = s("disk").ok_or_else(|| err("the plan has no \"disk\""))?;
        let mode = match v["mode"].as_str().unwrap_or("manual") {
            "whole" => Mode::Whole,
            "free" => Mode::Free,
            "manual" => Mode::Manual,
            other => return Err(err(format!("unknown mode in the plan: {other}"))),
        };
        let mut plan = Plan::new(&disk, mode);
        let num = |v: &Value, key: &str| -> Result<u64> {
            v[key]
                .as_u64()
                .ok_or_else(|| err(format!("the plan needs a number for \"{key}\"")))
        };
        for r in v["resize"].as_array().into_iter().flatten() {
            plan.resize.push(Resize {
                partition: r["partition"]
                    .as_str()
                    .ok_or_else(|| err("a resize in the plan has no \"partition\""))?
                    .to_string(),
                size: num(r, "size")?,
            });
        }
        for d in v["delete"].as_array().into_iter().flatten() {
            plan.delete.push(
                d.as_str()
                    .ok_or_else(|| err("\"delete\" lists partitions by name"))?
                    .to_string(),
            );
        }
        for c in v["create"].as_array().into_iter().flatten() {
            plan.create.push(Create {
                start: num(c, "start")?,
                size: num(c, "size")?,
                filesystem: c["filesystem"].as_str().unwrap_or("ext4").to_string(),
                label: c["label"].as_str().unwrap_or("").to_string(),
            });
        }
        plan.efi = match v["efi"].as_str() {
            None => None,
            Some("new") => Some(Efi::New),
            Some(p) => Some(Efi::Existing(p.to_string())),
        };
        if v["xeeonos"].is_object() {
            plan.xeeonos = Some(Free {
                start: num(&v["xeeonos"], "start")?,
                size: num(&v["xeeonos"], "size")?,
            });
        }
        plan.encrypt = v["encrypt"].as_bool().unwrap_or(false);
        plan.language = s("language");
        plan.keyboard = s("keyboard");
        plan.separate_boot = v["separate_boot"].as_bool().unwrap_or(false);
        Ok(plan)
    }

    pub fn to_json(&self) -> Value {
        json!({
            "disk": self.disk,
            "mode": match self.mode { Mode::Whole => "whole", Mode::Free => "free", Mode::Manual => "manual" },
            "resize": self.resize.iter().map(|r| json!({"partition": r.partition, "size": r.size})).collect::<Vec<_>>(),
            "delete": self.delete,
            "create": self.create.iter().map(|c| json!({"start": c.start, "size": c.size, "filesystem": c.filesystem, "label": c.label})).collect::<Vec<_>>(),
            "efi": match &self.efi { None => Value::Null, Some(Efi::New) => json!("new"), Some(Efi::Existing(p)) => json!(p) },
            "xeeonos": self.xeeonos.map(|x| json!({"start": x.start, "size": x.size})),
            "encrypt": self.encrypt,
            "language": self.language,
            "keyboard": self.keyboard,
        })
    }
}

/// What a partition will be after the plan.
#[derive(Clone, Debug, PartialEq)]
pub enum Role {
    /// Left as it is.
    Keep,
    /// Shrunk, from this size.
    Resized(u64),
    /// Deleted (shown where it was; its space is free).
    Deleted,
    /// A new partition for something else (the plan's `create`).
    Created,
    /// The EFI System Partition XeeonOS uses (systemd-boot, maybe kernels).
    Efi,
    /// New partitions of XeeonOS: an EFI System Partition, a boot partition
    /// for the kernels, /usr slot A (verity and /usr together).
    NewEsp,
    Boot,
    SlotA,
    /// The rest of the area: slot B and the data, made at the first boot.
    FirstBoot,
}

/// A partition (or a free area) as it will be.
#[derive(Clone, Debug)]
pub struct Item {
    pub node: Option<String>,
    pub title: String,
    pub fstype: String,
    pub start: u64,
    pub size: u64,
    pub role: Role,
}

/// The disk after the plan, and what XeeonOS does to it.
#[derive(Clone, Debug)]
pub struct Layout {
    /// In disk order; deleted partitions are listed too.
    pub items: Vec<Item>,
    /// The free areas left (besides the rest of the area for XeeonOS).
    pub free: Vec<Free>,
    /// The new boot partition (if any), the EFI System Partition used.
    pub new_boot: NewBoot,
    pub efi: Option<String>,
    /// Problems: the plan cannot run while there are any.
    pub errors: Vec<String>,
}

/// The boot partitions the installer creates.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum NewBoot {
    /// An EFI System Partition (whole disk, a disk without one, or "new").
    Esp,
    /// A boot partition next to an EFI System Partition that is too small.
    Xbootldr,
    /// Nothing: the existing ESP is used.
    None,
}

impl Layout {
    pub fn to_json(&self) -> Value {
        json!({
            "ok": self.errors.is_empty(),
            "errors": self.errors,
            "boot": match self.new_boot { NewBoot::Esp => "esp", NewBoot::Xbootldr => "xbootldr", NewBoot::None => "existing" },
            "efi": self.efi,
            "items": self.items.iter().map(|i| json!({
                "node": i.node,
                "title": i.title,
                "filesystem": i.fstype,
                "start": i.start,
                "size": i.size,
                "role": match i.role {
                    Role::Keep => "keep".to_string(),
                    Role::Resized(_) => "resized".to_string(),
                    Role::Deleted => "deleted".to_string(),
                    Role::Created => "created".to_string(),
                    Role::Efi => "efi".to_string(),
                    Role::NewEsp => "new-esp".to_string(),
                    Role::Boot => "boot".to_string(),
                    Role::SlotA => "xeeonos".to_string(),
                    Role::FirstBoot => "xeeonos-data".to_string(),
                },
                "from": match i.role { Role::Resized(f) => Some(f), _ => None },
            })).collect::<Vec<_>>(),
            "free": self.free.iter().map(|f| json!({"start": f.start, "size": f.size})).collect::<Vec<_>>(),
        })
    }

    /// The operations, for the summary (one line each).
    pub fn operations(&self, disk: &Disk) -> Vec<String> {
        let mut ops = Vec::new();
        for i in &self.items {
            let node = i.node.clone().unwrap_or_default();
            match i.role {
                Role::Resized(from) => ops.push(format!(
                    "Resize  {node}  {}  {} -> {}",
                    i.title,
                    human(from),
                    human(i.size)
                )),
                Role::Deleted => {
                    let used = disk
                        .part(&node)
                        .and_then(|p| p.used)
                        .map(|u| format!(", {} used", human(u)))
                        .unwrap_or_default();
                    ops.push(format!(
                        "DELETE  {node}  {}  {} {}{used}",
                        i.title,
                        i.fstype.to_uppercase(),
                        human(i.size)
                    ))
                }
                Role::Created => ops.push(format!(
                    "Create  {}  {} {}",
                    i.title,
                    i.fstype.to_uppercase(),
                    human(i.size)
                )),
                Role::NewEsp => {
                    ops.push(format!("Create  EFI System Partition  {}", human(i.size)))
                }
                Role::Boot => ops.push(format!("Create  Boot (kernels)  {}", human(i.size))),
                _ => {}
            }
        }
        if let Some(x) = self.xeeonos_size() {
            ops.push(format!("Create  XeeonOS  {}", human(x)));
        }
        if let Some(e) = &self.efi {
            ops.push(format!("Use     {e}  EFI System Partition (systemd-boot)"));
        }
        ops
    }

    /// Slot A plus the rest of the area (what XeeonOS gets, boot aside).
    pub fn xeeonos_size(&self) -> Option<u64> {
        let total: u64 = self
            .items
            .iter()
            .filter(|i| matches!(i.role, Role::SlotA | Role::FirstBoot))
            .map(|i| i.size)
            .sum();
        (total > 0).then_some(total)
    }
}

/// The usable part of a disk: from 1 MiB to 1 MiB before its end (GPT
/// keeps its backup table there).
fn usable(disk: &Disk) -> (u64, u64) {
    (MIB, round_down(disk.size.saturating_sub(MIB), MIB))
}

/// The free areas between `taken` (start, size) ranges, within the disk.
fn free_between(disk: &Disk, taken: &[(u64, u64)]) -> Vec<Free> {
    let (first, last) = usable(disk);
    let mut taken: Vec<(u64, u64)> = taken.to_vec();
    taken.sort();
    let mut free = Vec::new();
    let mut pos = first;
    for (start, size) in taken {
        if start > pos {
            free.push(Free {
                start: pos,
                size: start - pos,
            });
        }
        pos = pos.max(start + size);
    }
    if last > pos {
        free.push(Free {
            start: pos,
            size: last - pos,
        });
    }
    free.retain(|f| f.size >= super::disks::MIN_FREE_AREA);
    free
}

/// Check a manual plan against the disk, and work out the disk after it.
/// `esp_free`: the free bytes of an existing EFI System Partition.
pub fn layout(disk: &Disk, plan: &Plan, esp_free: &dyn Fn(&str) -> Option<u64>) -> Layout {
    let mut errors = Vec::new();
    let mut items: Vec<Item> = Vec::new();

    if !disk.gpt && disk.table {
        errors.push(format!(
            "{} has an old MBR partition table: the partition editor works only on GPT disks",
            disk.path
        ));
    }
    if let Some((p, name)) = disk.own_type_part()
        && !plan.delete.contains(&p.node)
    {
        errors.push(format!(
            "{} is a {name} partition of another system: delete it, or XeeonOS would take it for its own",
            p.node
        ));
    }
    for d in &plan.delete {
        if disk.part(d).is_none() {
            errors.push(format!("{d} is not a partition of {}", disk.path));
        }
    }
    for r in &plan.resize {
        if plan.delete.contains(&r.partition) {
            errors.push(format!("{} is both resized and deleted", r.partition));
        }
    }

    // The existing partitions: kept, resized or deleted.
    for p in &disk.parts {
        let mut item = Item {
            node: Some(p.node.clone()),
            title: p.title(),
            fstype: p.fstype.clone(),
            start: p.start,
            size: p.size,
            role: Role::Keep,
        };
        if plan.delete.contains(&p.node) {
            item.role = Role::Deleted;
        } else if let Some(r) = plan.resize.iter().find(|r| r.partition == p.node) {
            check_resize(p, r.size, &mut errors);
            item.role = Role::Resized(p.size);
            item.size = r.size;
        }
        if plan.efi == Some(Efi::Existing(p.node.clone())) && item.role != Role::Deleted {
            item.role = if item.role == Role::Keep {
                Role::Efi
            } else {
                errors.push(format!(
                    "{}: the EFI System Partition is not resized",
                    p.node
                ));
                item.role
            };
        }
        items.push(item);
    }
    let kept = |items: &[Item]| -> Vec<(u64, u64)> {
        items
            .iter()
            .filter(|i| i.role != Role::Deleted)
            .map(|i| (i.start, i.size))
            .collect()
    };

    // New partitions for other uses.
    for c in &plan.create {
        if !NEW_FILESYSTEMS.contains(&c.filesystem.as_str()) {
            errors.push(format!(
                "unknown file system for a new partition: {}",
                c.filesystem
            ));
        }
        if c.start % MIB != 0 || c.size % MIB != 0 || c.size < 16 * MIB {
            errors
                .push("new partitions start and end on whole MiB, and are at least 16 MiB".into());
        }
        if !inside_free(&free_between(disk, &kept(&items)), c.start, c.size) {
            errors.push(format!(
                "the new partition at {} is not in free space",
                human(c.start)
            ));
        }
        items.push(Item {
            node: None,
            title: if c.label.is_empty() {
                "New partition".into()
            } else {
                c.label.clone()
            },
            fstype: c.filesystem.clone(),
            start: c.start,
            size: c.size,
            role: Role::Created,
        });
    }

    // The EFI System Partition, and whether the kernels need their own.
    let mut new_boot = NewBoot::None;
    let mut efi = None;
    match &plan.efi {
        None => errors.push("choose the EFI System Partition (or create a new one)".into()),
        Some(Efi::New) => new_boot = NewBoot::Esp,
        Some(Efi::Existing(node)) => match disk.part(node) {
            Some(p) if p.is_esp() && !plan.delete.contains(node) => {
                efi = Some(node.clone());
                if esp_free(node).unwrap_or(0) < ESP_NEEDS_BYTES {
                    new_boot = NewBoot::Xbootldr;
                }
            }
            Some(_) => errors.push(format!("{node} is not an EFI System Partition")),
            None => errors.push(format!("{node} is not a partition of {}", disk.path)),
        },
    }

    // The area for XeeonOS: boot partition (if needed), slot A, the rest.
    match plan.xeeonos {
        None => errors.push("choose the space for XeeonOS".into()),
        Some(area) => {
            let free_now = free_between(disk, &kept(&items));
            if area.start % MIB != 0 || area.size % MIB != 0 {
                errors.push("the space for XeeonOS starts and ends on whole MiB".into());
            } else if !inside_free(&free_now, area.start, area.size) {
                errors.push(format!(
                    "the space for XeeonOS ({} at {}) is not free space",
                    human(area.size),
                    human(area.start)
                ));
            } else if area.size < MIN_BYTES {
                errors.push(format!(
                    "XeeonOS needs at least {}; the space chosen is {}",
                    human(MIN_BYTES),
                    human(area.size)
                ));
            } else {
                let mut pos = area.start;
                let boot = match new_boot {
                    NewBoot::Esp => Some(Role::NewEsp),
                    NewBoot::Xbootldr => Some(Role::Boot),
                    NewBoot::None => None,
                };
                if let Some(role) = boot {
                    items.push(Item {
                        node: None,
                        title: if role == Role::NewEsp {
                            "EFI System Partition".into()
                        } else {
                            "Boot (kernels)".into()
                        },
                        fstype: "vfat".into(),
                        start: pos,
                        size: BOOT_BYTES,
                        role,
                    });
                    pos += BOOT_BYTES;
                }
                items.push(Item {
                    node: None,
                    title: "XeeonOS".into(),
                    fstype: String::new(),
                    start: pos,
                    size: VERITY_BYTES + USR_BYTES,
                    role: Role::SlotA,
                });
                pos += VERITY_BYTES + USR_BYTES;
                let rest = area.start + area.size - pos;
                if rest < AFTER_SLOT_A {
                    errors.push("the space for XeeonOS is too small".into());
                }
                items.push(Item {
                    node: None,
                    title: "XeeonOS".into(),
                    fstype: "btrfs".into(),
                    start: pos,
                    size: rest,
                    role: Role::FirstBoot,
                });
            }
        }
    }

    // Whatever is still free: the data partition would take it at the first
    // boot, so it must not be there (beyond alignment gaps).
    let taken: Vec<(u64, u64)> = items
        .iter()
        .filter(|i| i.role != Role::Deleted)
        .map(|i| (i.start, i.size))
        .collect();
    let free = free_between(disk, &taken);
    for f in &free {
        if f.size >= MAX_OTHER_FREE {
            errors.push(format!(
                "{} at {} would stay free: give it to XeeonOS, create a partition there, or \
                 make a neighbouring partition use it (XeeonOS takes all the free space at its first start)",
                human(f.size),
                human(f.start)
            ));
        }
    }
    items.sort_by_key(|i| (i.start, i.role == Role::Deleted));
    Layout {
        items,
        free,
        new_boot,
        efi,
        errors,
    }
}

fn inside_free(free: &[Free], start: u64, size: u64) -> bool {
    free.iter()
        .any(|f| start >= f.start && start + size <= f.start + f.size)
}

fn check_resize(p: &Part, size: u64, errors: &mut Vec<String>) {
    if !size.is_multiple_of(MIB) {
        errors.push(format!("{}: the new size must be whole MiB", p.node));
    }
    if size >= p.size {
        errors.push(format!(
            "{}: partitions can only be made smaller ({} now)",
            p.node,
            human(p.size)
        ));
    }
    match (p.min_size, &p.no_shrink) {
        (_, Some(why)) => errors.push(format!("{} cannot be resized: {why}", p.node)),
        (Some(min), None) if size < min => errors.push(format!(
            "{} cannot be smaller than {} (its files need the space)",
            p.node,
            human(min)
        )),
        (None, None) => errors.push(format!("{} cannot be resized", p.node)),
        _ => {}
    }
}

/// A default manual plan for a disk: its EFI System Partition (if any) and
/// the largest free area for XeeonOS.
pub fn suggest(disk: &Disk) -> Plan {
    let mut plan = Plan::new(&disk.path, Mode::Manual);
    plan.efi = disk.esp().map(|p| Efi::Existing(p.node.clone()));
    if let Some(f) = disk.free.iter().max_by_key(|f| f.size) {
        let start = round_up(f.start, MIB);
        let end = round_down(f.start + f.size, MIB);
        if end > start {
            plan.xeeonos = Some(Free {
                start,
                size: end - start,
            });
        }
        if plan.efi.is_none() {
            plan.efi = Some(Efi::New);
        }
    }
    plan
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A 100 GiB disk: EFI 100 MiB, Windows 60 GiB, a data partition of
    /// 20 GiB, and free space at the end.
    fn disk() -> Disk {
        let p = |n: u32, start: u64, size: u64, ptype: &str, fs: &str| Part {
            node: format!("/dev/vda{n}"),
            number: n,
            start,
            size,
            ptype: ptype.into(),
            fstype: fs.into(),
            min_size: if fs == "ntfs" { Some(20 * GIB) } else { None },
            no_shrink: if fs == "ntfs" {
                None
            } else {
                Some("no".into())
            },
            ..Part::default()
        };
        let parts = vec![
            p(1, MIB, 100 * MIB, super::super::disks::ESP_TYPE, "vfat"),
            p(
                2,
                101 * MIB,
                60 * GIB,
                super::super::disks::MS_DATA_TYPE,
                "ntfs",
            ),
            p(
                3,
                101 * MIB + 60 * GIB,
                20 * GIB,
                super::super::disks::MS_DATA_TYPE,
                "ntfs",
            ),
        ];
        let used_end = 101 * MIB + 80 * GIB;
        Disk {
            path: "/dev/vda".into(),
            size: 100 * GIB,
            gpt: true,
            table: true,
            sector: 512,
            free: vec![Free {
                start: used_end,
                size: 100 * GIB - MIB - used_end,
            }],
            parts,
            ..Disk::default()
        }
    }

    fn small_esp(_: &str) -> Option<u64> {
        Some(72 * MIB)
    }

    #[test]
    fn delete_and_use() {
        let d = disk();
        let mut plan = Plan::new("/dev/vda", Mode::Manual);
        plan.delete.push("/dev/vda3".into());
        plan.efi = Some(Efi::Existing("/dev/vda1".into()));
        let start = 101 * MIB + 60 * GIB;
        plan.xeeonos = Some(Free {
            start,
            size: 100 * GIB - MIB - start,
        });
        let l = layout(&d, &plan, &small_esp);
        assert!(l.errors.is_empty(), "{:?}", l.errors);
        assert_eq!(l.new_boot, NewBoot::Xbootldr);
        assert!(l.items.iter().any(|i| i.role == Role::Boot));
        assert!(l.items.iter().any(|i| i.role == Role::Deleted));
    }

    #[test]
    fn leftover_free_space_is_refused() {
        let d = disk();
        let mut plan = Plan::new("/dev/vda", Mode::Manual);
        plan.efi = Some(Efi::Existing("/dev/vda1".into()));
        let f = d.free[0];
        // Only part of the free area: the rest would stay free.
        plan.xeeonos = Some(Free {
            start: round_up(f.start, MIB),
            size: 25 * GIB,
        });
        // The free area is ~19.9 GiB: too small in any case; use a resize
        // of Windows to make room.
        plan.resize.push(Resize {
            partition: "/dev/vda2".into(),
            size: 30 * GIB,
        });
        let l = layout(&d, &plan, &|_| Some(GIB));
        assert!(!l.errors.is_empty());
    }

    #[test]
    fn shrink_limits() {
        let d = disk();
        let mut plan = Plan::new("/dev/vda", Mode::Manual);
        plan.resize.push(Resize {
            partition: "/dev/vda2".into(),
            size: 10 * GIB,
        });
        plan.resize.push(Resize {
            partition: "/dev/vda3".into(),
            size: 10 * GIB,
        });
        let l = layout(&d, &plan, &|_| Some(GIB));
        let text = l.errors.join("\n");
        assert!(text.contains("cannot be smaller"), "{text}");
    }

    #[test]
    fn new_esp_and_json() {
        let mut d = disk();
        d.parts.retain(|p| !p.is_esp());
        let mut plan = suggest(&d);
        plan.delete.push("/dev/vda3".into());
        plan.delete.push("/dev/vda2".into());
        plan.xeeonos = Some(Free {
            start: MIB,
            size: 100 * GIB - 2 * MIB,
        });
        assert_eq!(plan.efi, Some(Efi::New));
        let l = layout(&d, &plan, &|_| None);
        assert!(l.errors.is_empty(), "{:?}", l.errors);
        assert_eq!(l.new_boot, NewBoot::Esp);
        let again = Plan::parse(&plan.to_json().to_string()).unwrap();
        assert_eq!(again, plan);
    }
}
