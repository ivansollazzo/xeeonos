//! What is on the disks: the disks XeeonOS can be installed on, their
//! partitions (file system, label, the system inside, how far each can
//! shrink) and their free areas. The installer's windows, the graphical
//! installer (`xctl install-system --list-disks`, JSON) and the checks of a
//! plan all read the disks through here.
//!
//! Nothing is written: file systems are mounted read-only, and only to look
//! for the name of the system inside (and how full they are).

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::{Value, json};

use crate::util::{Result, err, output};

/// File system label of the live ISO (see tools/mkiso.sh).
pub const MEDIUM_LABEL: &str = "XEEONOS";
/// GPT types (Discoverable Partitions Specification).
pub const ESP_TYPE: &str = "c12a7328-f81f-11d2-ba4b-00a0c93ec93b";
pub const XBOOTLDR_TYPE: &str = "bc13c2ff-59e6-4262-a352-b275fd6f7172";
pub const ROOT_TYPE: &str = "4f68bce3-e8cd-4db1-96e7-fbcaf984b709";
pub const USR_VERITY_TYPE: &str = "77ff5f63-e7b6-4633-acf4-1565b864c0e6";
/// Microsoft basic data (NTFS, exFAT, FAT of Windows) and Linux data.
pub const MS_DATA_TYPE: &str = "ebd0a0a2-b9e5-4433-87c0-68b6b72699c7";
pub const LINUX_DATA_TYPE: &str = "0fc63daf-8483-4772-8e79-3d69d8477de4";
/// Partitions of these types would be taken for XeeonOS's own at its first
/// boot (systemd-repart matches partitions by type): XeeonOS is not
/// installed next to a system that keeps them.
pub const OWN_TYPES: &[(&str, &str)] = &[
    (ROOT_TYPE, "root"),
    (crate::config::USR_PARTITION_TYPE, "/usr"),
    (USR_VERITY_TYPE, "/usr verity"),
    (XBOOTLDR_TYPE, "boot (XBOOTLDR)"),
];

pub const MIB: u64 = 1024 * 1024;
pub const GIB: u64 = 1024 * MIB;
/// Free areas smaller than this are gaps left by alignment, not space.
pub const MIN_FREE_AREA: u64 = 16 * MIB;

/// A partition, as found on the disk.
#[derive(Clone, Debug, Default)]
pub struct Part {
    /// e.g. /dev/nvme0n1p2
    pub node: String,
    /// Its number in the partition table (2 for nvme0n1p2).
    pub number: u32,
    /// Where it starts and how big it is, in bytes.
    pub start: u64,
    pub size: u64,
    /// GPT type (lowercase UUID), or the MBR type code.
    pub ptype: String,
    /// The GPT partition name (e.g. "Basic data partition").
    pub name: String,
    /// File system: ntfs, ext4, btrfs, vfat, exfat, BitLocker, swap...
    pub fstype: String,
    /// File system label (e.g. "Windows", "Data").
    pub label: String,
    /// The system inside, if one is recognized ("Windows", "Fedora Linux 43").
    pub os: Option<String>,
    /// Bytes used by files, when known.
    pub used: Option<u64>,
    /// The smallest size it can be shrunk to (None: it cannot be shrunk).
    pub min_size: Option<u64>,
    /// Why it cannot be shrunk, if it cannot (for people).
    pub no_shrink: Option<String>,
}

impl Part {
    pub fn is_esp(&self) -> bool {
        self.ptype.eq_ignore_ascii_case(ESP_TYPE)
    }

    /// A short name for people: "Windows (C:)"-like when known.
    pub fn title(&self) -> String {
        if let Some(os) = &self.os {
            return os.clone();
        }
        if self.is_esp() {
            return "EFI System Partition".to_string();
        }
        if !self.label.is_empty() {
            return self.label.clone();
        }
        if !self.name.is_empty() && self.name != "Basic data partition" {
            return self.name.clone();
        }
        match self.fstype.as_str() {
            "" => "Partition".to_string(),
            fs => fs.to_uppercase(),
        }
    }
}

/// An unpartitioned area of a disk.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Free {
    pub start: u64,
    pub size: u64,
}

/// A disk XeeonOS could be installed on.
#[derive(Clone, Debug, Default)]
pub struct Disk {
    /// e.g. /dev/sda
    pub path: String,
    pub size: u64,
    pub model: String,
    /// "usb", "nvme", "sata"...
    pub transport: String,
    pub sector: u64,
    /// GPT partition table ("next to another system" needs one).
    pub gpt: bool,
    /// Any partition table at all (an empty disk has none).
    pub table: bool,
    pub parts: Vec<Part>,
    /// The free areas, in disk order.
    pub free: Vec<Free>,
    /// The disk reports that it is failing (SMART).
    pub failing: bool,
}

impl Disk {
    pub fn label(&self) -> String {
        format!("{}  {}  {}", self.path, human(self.size), self.model)
    }

    /// The largest free area, in bytes.
    pub fn largest_free(&self) -> u64 {
        self.free.iter().map(|f| f.size).max().unwrap_or(0)
    }

    pub fn esp(&self) -> Option<&Part> {
        self.parts.iter().find(|p| p.is_esp())
    }

    pub fn part(&self, node: &str) -> Option<&Part> {
        self.parts.iter().find(|p| p.node == node)
    }

    /// A partition of a type XeeonOS takes for its own, if there is one.
    pub fn own_type_part(&self) -> Option<(&Part, &'static str)> {
        self.parts.iter().find_map(|p| {
            OWN_TYPES
                .iter()
                .find(|(t, _)| p.ptype.eq_ignore_ascii_case(t))
                .map(|(_, name)| (p, *name))
        })
    }

    /// The systems on this disk, for people ("Windows 11, Fedora Linux 43").
    pub fn systems(&self) -> Vec<String> {
        let mut list: Vec<String> = Vec::new();
        for p in &self.parts {
            if let Some(os) = &p.os
                && !p.is_esp()
                && !list.contains(os)
            {
                list.push(os.clone());
            }
        }
        list
    }

    pub fn to_json(&self) -> Value {
        json!({
            "path": self.path,
            "size": self.size,
            "model": self.model,
            "transport": self.transport,
            "sector": self.sector,
            "gpt": self.gpt,
            "table": self.table,
            "failing": self.failing,
            "systems": self.systems(),
            "partitions": self.parts.iter().map(|p| json!({
                "node": p.node,
                "number": p.number,
                "start": p.start,
                "size": p.size,
                "type": p.ptype,
                "esp": p.is_esp(),
                "name": p.name,
                "filesystem": p.fstype,
                "label": p.label,
                "title": p.title(),
                "os": p.os,
                "used": p.used,
                "min_size": p.min_size,
                "no_shrink": p.no_shrink,
            })).collect::<Vec<_>>(),
            "free": self.free.iter().map(|f| json!({"start": f.start, "size": f.size})).collect::<Vec<_>>(),
        })
    }
}

impl Disk {
    /// A disk as `to_json` (or `--list-disks`, with `path`) described it.
    pub fn from_json(text: &str, path: &str) -> Result<Disk> {
        let v: Value =
            serde_json::from_str(text).map_err(|e| err(format!("not a disk description: {e}")))?;
        let d = match v["disks"].as_array() {
            Some(list) => list
                .iter()
                .find(|d| d["path"] == path)
                .ok_or_else(|| err(format!("{path} is not in the disk description")))?,
            None => &v,
        };
        let s = |v: &Value, k: &str| v[k].as_str().unwrap_or_default().to_string();
        let n = |v: &Value, k: &str| v[k].as_u64().unwrap_or(0);
        Ok(Disk {
            path: s(d, "path"),
            size: n(d, "size"),
            model: s(d, "model"),
            transport: s(d, "transport"),
            sector: d["sector"].as_u64().unwrap_or(512),
            gpt: d["gpt"].as_bool().unwrap_or(false),
            table: d["table"]
                .as_bool()
                .unwrap_or(!d["partitions"].as_array().is_none_or(Vec::is_empty)),
            failing: d["failing"].as_bool().unwrap_or(false),
            parts: d["partitions"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|p| Part {
                    node: s(p, "node"),
                    number: n(p, "number") as u32,
                    start: n(p, "start"),
                    size: n(p, "size"),
                    ptype: s(p, "type"),
                    name: s(p, "name"),
                    fstype: s(p, "filesystem"),
                    label: s(p, "label"),
                    os: p["os"].as_str().map(String::from),
                    used: p["used"].as_u64(),
                    min_size: p["min_size"].as_u64(),
                    no_shrink: p["no_shrink"].as_str().map(String::from),
                })
                .collect(),
            free: d["free"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|f| Free {
                    start: n(f, "start"),
                    size: n(f, "size"),
                })
                .collect(),
        })
    }
}

/// Disks that XeeonOS can be installed on: whole, writable disks, except the
/// one the live system was started from and any disk in use (in Recovery,
/// the disk of the running system). `deep`: also look inside the file
/// systems (system names, used space, how far they shrink); slower, and
/// only needed by the partition editor and the disk lists.
pub fn disks(deep: bool) -> Result<Vec<Disk>> {
    let json = output(
        "lsblk",
        &[
            "--json",
            "--bytes",
            "--nodeps",
            "--output",
            "PATH,SIZE,TYPE,RO,MODEL,TRAN",
        ],
    )?;
    let medium = medium_disk();
    let busy = busy_disks();
    let list: Value =
        serde_json::from_str(&json).map_err(|e| err(format!("cannot read lsblk output: {e}")))?;
    let mut disks = Vec::new();
    for d in list["blockdevices"].as_array().into_iter().flatten() {
        let path = d["path"].as_str().unwrap_or_default().to_string();
        // lsblk prints "ro" as a JSON boolean (newer) or as "0"/"1" (older).
        let read_only = d["ro"].as_bool().unwrap_or(d["ro"] == "1");
        if d["type"] != "disk" || read_only || path.starts_with("/dev/zram") {
            continue;
        }
        if medium.as_deref() == Some(path.as_str()) || busy.contains(&path) {
            continue;
        }
        let mut disk = Disk {
            size: d["size"].as_u64().unwrap_or(0),
            model: d["model"].as_str().unwrap_or("").trim().to_string(),
            transport: d["tran"].as_str().unwrap_or("").to_string(),
            path,
            ..Disk::default()
        };
        read_table(&mut disk);
        if deep {
            look_inside(&mut disk);
            disk.failing = smart_failing(&disk.path);
        }
        disks.push(disk);
    }
    Ok(disks)
}

/// One disk, by its path.
pub fn disk(path: &str, deep: bool) -> Result<Disk> {
    disks(deep)?
        .into_iter()
        .find(|d| d.path == path)
        .ok_or_else(|| err(format!("{path} is not a disk XeeonOS can be installed on")))
}

/// The partition table: partitions and free areas (sfdisk reads the table
/// itself; lsblk depends on what udev has probed so far, which can be
/// nothing early in the boot).
fn read_table(disk: &mut Disk) {
    let (label, sector, parts) = output("sfdisk", &["--json", &disk.path])
        .map(|j| parse_sfdisk(&j))
        .unwrap_or_else(|_| (String::new(), 512, Vec::new()));
    disk.gpt = label == "gpt";
    disk.table = !label.is_empty();
    disk.sector = sector;
    disk.parts = parts;
    disk.free = if disk.table {
        output("sfdisk", &["--list-free", &disk.path])
            .map(|t| parse_free(&t))
            .unwrap_or_default()
    } else {
        // No partition table: all of it is free (but "next to" needs GPT).
        vec![Free {
            start: MIB,
            size: disk.size.saturating_sub(2 * MIB),
        }]
    };
    disk.free = usable_free(disk.size, &disk.free);
    // File system type and label of each partition (blkid, through lsblk).
    if let Ok(j) = output(
        "lsblk",
        &["--json", "--output", "PATH,FSTYPE,LABEL", &disk.path],
    ) && let Ok(v) = serde_json::from_str::<Value>(&j)
    {
        fn walk(v: &Value, parts: &mut [Part]) {
            for d in v.as_array().into_iter().flatten() {
                let path = d["path"].as_str().unwrap_or_default();
                if let Some(p) = parts.iter_mut().find(|p| p.node == path) {
                    p.fstype = d["fstype"].as_str().unwrap_or_default().to_string();
                    p.label = d["label"].as_str().unwrap_or_default().to_string();
                }
                walk(&d["children"], parts);
            }
        }
        walk(&v["blockdevices"], &mut disk.parts);
    }
}

/// `sfdisk --json`: the table's kind ("gpt", "dos"), its sector size and
/// the partitions.
pub fn parse_sfdisk(json: &str) -> (String, u64, Vec<Part>) {
    let v: Value = serde_json::from_str(json).unwrap_or_default();
    let table = &v["partitiontable"];
    let sector = table["sectorsize"].as_u64().unwrap_or(512);
    let parts = table["partitions"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|p| {
            let node = p["node"].as_str().unwrap_or_default().to_string();
            Part {
                number: part_number(&node),
                start: p["start"].as_u64().unwrap_or(0) * sector,
                size: p["size"].as_u64().unwrap_or(0) * sector,
                ptype: p["type"].as_str().unwrap_or_default().to_lowercase(),
                name: p["name"].as_str().unwrap_or_default().to_string(),
                node,
                ..Part::default()
            }
        })
        .collect();
    (
        table["label"].as_str().unwrap_or_default().to_string(),
        sector,
        parts,
    )
}

/// The number at the end of a partition's device name: /dev/nvme0n1p12 -> 12.
pub fn part_number(node: &str) -> u32 {
    let digits: String = node
        .chars()
        .rev()
        .take_while(char::is_ascii_digit)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    digits.parse().unwrap_or(0)
}

/// `sfdisk --list-free`: the sector size, then one line per free area
/// ("Start End Sectors Size"). Gaps left by alignment are skipped.
pub fn parse_free(text: &str) -> Vec<Free> {
    let sector: u64 = text
        .lines()
        .find(|l| l.starts_with("Units:"))
        .and_then(|l| l.rsplit('=').next())
        .and_then(|r| r.split_whitespace().next())
        .and_then(|n| n.parse().ok())
        .unwrap_or(512);
    text.lines()
        .skip_while(|l| !l.trim_start().starts_with("Start"))
        .skip(1)
        .filter_map(|l| {
            let mut w = l.split_whitespace();
            let start: u64 = w.next()?.parse().ok()?;
            let _end = w.next()?;
            let sectors: u64 = w.next()?.parse().ok()?;
            Some(Free {
                start: start * sector,
                size: sectors * sector,
            })
        })
        .filter(|f| f.size >= MIN_FREE_AREA)
        .collect()
}

/// Disks with something mounted from them (also through device mapper,
/// as the running system's /usr and data are).
fn busy_disks() -> Vec<String> {
    let json = output("lsblk", &["--json", "--output", "PATH,MOUNTPOINTS"]).unwrap_or_default();
    let list: Value = serde_json::from_str(&json).unwrap_or_default();
    parse_busy(&list)
}

fn parse_busy(list: &Value) -> Vec<String> {
    fn mounted(dev: &Value) -> bool {
        dev["mountpoints"]
            .as_array()
            .is_some_and(|m| m.iter().any(|p| p.as_str().is_some_and(|p| !p.is_empty())))
            || dev["children"]
                .as_array()
                .is_some_and(|c| c.iter().any(mounted))
    }
    list["blockdevices"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|d| mounted(d))
        .filter_map(|d| d["path"].as_str().map(String::from))
        .collect()
}

/// The free areas as partitions can use them: on whole MiB, and within
/// the usable part of the disk (from 1 MiB to 1 MiB before its end, where
/// GPT keeps its backup table), as the plans count them.
pub fn usable_free(disk_size: u64, free: &[Free]) -> Vec<Free> {
    let last = round_down(disk_size.saturating_sub(MIB), MIB);
    free.iter()
        .filter_map(|f| {
            let start = round_up(f.start, MIB).max(MIB);
            let end = round_down(f.start + f.size, MIB).min(last);
            (end >= start + MIN_FREE_AREA).then(|| Free {
                start,
                size: end - start,
            })
        })
        .collect()
}

/// The disk holding the live medium (a USB stick written with the ISO), if any.
pub fn medium_disk() -> Option<String> {
    let dev = fs::canonicalize(Path::new("/dev/disk/by-label").join(MEDIUM_LABEL)).ok()?;
    let dev = dev.to_string_lossy().into_owned();
    // The ISO file system is on the whole stick, or on one of its partitions.
    match output(
        "lsblk",
        &["--noheadings", "--nodeps", "--output", "PKNAME", &dev],
    ) {
        Ok(parent) if !parent.trim().is_empty() => Some(format!("/dev/{}", parent.trim())),
        _ => Some(dev),
    }
}

/// The disk reports that it is failing (smartctl's verdict bits).
fn smart_failing(disk: &str) -> bool {
    Command::new("smartctl")
        .args(["--health", "--quietmode=silent", disk])
        .status()
        .ok()
        .and_then(|s| s.code())
        .is_some_and(|code| code & (8 | 16) != 0)
}

/// Look inside each partition: the system it holds, the space used, how far
/// it can shrink.
fn look_inside(disk: &mut Disk) {
    for p in &mut disk.parts {
        match p.fstype.as_str() {
            "ntfs" => ntfs(p),
            "ext4" | "ext3" | "ext2" => ext(p),
            "btrfs" => btrfs(p),
            "vfat" => {
                if let Some(m) = ReadOnly::mount(&p.node, "vfat", "ro") {
                    p.used = used_space(&m.0);
                    if p.is_esp() && m.0.join("EFI/Microsoft").is_dir() {
                        p.os = Some("Windows Boot Manager".into());
                    }
                }
                p.no_shrink = Some("FAT partitions are not resized".into());
            }
            "BitLocker" => {
                p.os = Some("Windows (BitLocker)".into());
                p.no_shrink = Some(
                    "it is encrypted with BitLocker: shrink it from Windows (Disk Management)"
                        .into(),
                );
            }
            "" => p.no_shrink = Some("no file system that XeeonOS knows".into()),
            other => p.no_shrink = Some(format!("{other} partitions are not resized")),
        }
    }
}

/// NTFS: ntfsresize tells how far it can shrink (and refuses a Windows that
/// is hibernated or was not shut down cleanly); the files tell which system.
fn ntfs(p: &mut Part) {
    match Command::new("ntfsresize")
        .args(["--info", "--force", "--no-action", &p.node])
        .output()
    {
        Ok(out) => {
            let text = format!(
                "{}{}",
                String::from_utf8_lossy(&out.stdout),
                String::from_utf8_lossy(&out.stderr)
            );
            match parse_ntfsresize(&text) {
                Ok(min) => p.min_size = Some(round_up(min + 512 * MIB, MIB).min(p.size)),
                Err(why) => p.no_shrink = Some(why),
            }
        }
        Err(_) => p.no_shrink = Some("ntfsresize is missing".into()),
    }
    if let Some(m) = ReadOnly::mount(&p.node, "ntfs3", "ro,force") {
        p.used = used_space(&m.0);
        if m.0.join("Windows/System32").is_dir() {
            p.os = Some(windows_name(&m.0));
        }
    }
}

/// "Windows 11", "Windows 10", or just "Windows".
fn windows_name(root: &Path) -> String {
    // Windows 11 has no file of its own; its newer build numbers are in the
    // name of the servicing stack's folder ("10.0.22621.x" and up).
    let build = fs::read_dir(root.join("Windows/WinSxS"))
        .ok()
        .and_then(|entries| {
            entries
                .flatten()
                .filter_map(|e| {
                    let name = e.file_name().to_string_lossy().into_owned();
                    let rest = name.split("_10.0.").nth(1)?;
                    rest.split('.').next()?.parse::<u32>().ok()
                })
                .max()
        });
    match build {
        Some(b) if b >= 22000 => "Windows 11".into(),
        Some(b) if b >= 10240 => "Windows 10".into(),
        _ => "Windows".into(),
    }
}

/// What ntfsresize --info says: the smallest size in bytes, or why it
/// refuses.
pub fn parse_ntfsresize(text: &str) -> std::result::Result<u64, String> {
    if text.contains("hibernat") {
        return Err(
            "Windows is hibernated: start Windows and shut it down completely (Shift + Shut down)"
                .into(),
        );
    }
    if text.contains("unclean") || text.contains("inconsistent") || text.contains("chkdsk") {
        return Err(
            "Windows was not shut down cleanly: start it and shut it down completely".into(),
        );
    }
    // "You might resize at 126894096384 bytes or 126895 MB (freeing ...)."
    text.lines()
        .find_map(|l| {
            let rest = l.split("resize at ").nth(1)?;
            rest.split_whitespace().next()?.parse::<u64>().ok()
        })
        .ok_or_else(|| "ntfsresize could not read this partition".to_string())
}

/// ext2/3/4: resize2fs -P estimates the smallest size, in blocks.
fn ext(p: &mut Part) {
    let blocks = output("resize2fs", &["-P", &p.node]).ok().and_then(|t| {
        t.lines()
            .find_map(|l| l.split("filesystem:").nth(1)?.trim().parse::<u64>().ok())
    });
    let block = output("dumpe2fs", &["-h", &p.node]).ok().and_then(|t| {
        t.lines().find_map(|l| {
            l.strip_prefix("Block size:")
                .and_then(|v| v.trim().parse::<u64>().ok())
        })
    });
    match (blocks, block) {
        (Some(n), Some(b)) => p.min_size = Some(round_up(n * b + 512 * MIB, MIB).min(p.size)),
        _ => p.no_shrink = Some("its size cannot be read (check it first with e2fsck)".into()),
    }
    // noload: a read-only look that does not even replay the journal.
    if let Some(m) = ReadOnly::mount(&p.node, "ext4", "ro,noload") {
        p.used = used_space(&m.0);
        p.os = linux_name(&m.0);
    }
}

/// Btrfs: the space it has allocated (from the superblock), plus a margin.
fn btrfs(p: &mut Part) {
    if let Some(m) = ReadOnly::mount(&p.node, "btrfs", "ro") {
        p.used = used_space(&m.0);
        p.os = linux_name(&m.0)
            .or_else(|| linux_name(&m.0.join("@")))
            .or_else(|| linux_name(&m.0.join("root")));
    }
    let used = output("btrfs", &["filesystem", "show", "--raw", &p.node])
        .ok()
        .and_then(|t| {
            t.lines().find_map(|l| {
                let w: Vec<&str> = l.split_whitespace().collect();
                let i = w.iter().position(|x| *x == "used")?;
                w.get(i + 1)?.parse::<u64>().ok()
            })
        });
    match used {
        Some(u) => p.min_size = Some(round_up(u + GIB, MIB).min(p.size)),
        None => p.no_shrink = Some("its size cannot be read".into()),
    }
}

/// The PRETTY_NAME of a Linux system whose root is at `root`.
fn linux_name(root: &Path) -> Option<String> {
    ["etc/os-release", "usr/lib/os-release"]
        .iter()
        .find_map(|f| fs::read_to_string(root.join(f)).ok())
        .and_then(|text| {
            text.lines().find_map(|l| {
                l.strip_prefix("PRETTY_NAME=")
                    .map(|v| v.trim_matches('"').to_string())
            })
        })
        .filter(|n| !n.is_empty())
}

/// Bytes used on a mounted file system.
fn used_space(dir: &Path) -> Option<u64> {
    let text = output(
        "df",
        &["--output=used", "--block-size=1", &dir.to_string_lossy()],
    )
    .ok()?;
    text.lines().nth(1)?.trim().parse().ok()
}

/// A file system mounted read-only for as long as this value lives.
pub struct ReadOnly(pub PathBuf);

impl ReadOnly {
    pub fn mount(dev: &str, fstype: &str, options: &str) -> Option<ReadOnly> {
        let dir = std::env::temp_dir().join(format!(
            "xctl-look-{}-{}",
            std::process::id(),
            dev.rsplit('/').next().unwrap_or("x")
        ));
        fs::create_dir_all(&dir).ok()?;
        let ok = Command::new("mount")
            .args(["-t", fstype, "-o", options, dev])
            .arg(&dir)
            .stderr(std::process::Stdio::null())
            .status()
            .is_ok_and(|s| s.success());
        if ok {
            Some(ReadOnly(dir))
        } else {
            let _ = fs::remove_dir(&dir);
            None
        }
    }
}

impl Drop for ReadOnly {
    fn drop(&mut self) {
        let _ = Command::new("umount").arg(&self.0).status();
        let _ = fs::remove_dir(&self.0);
    }
}

pub fn round_up(n: u64, to: u64) -> u64 {
    n.div_ceil(to) * to
}

pub fn round_down(n: u64, to: u64) -> u64 {
    n / to * to
}

/// 25769803776 -> "24.0 GiB"; small sizes in MiB.
pub fn human(bytes: u64) -> String {
    if bytes < GIB {
        format!("{} MiB", bytes / MIB)
    } else {
        format!("{:.1} GiB", bytes as f64 / GIB as f64)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn busy() {
        let list: Value = serde_json::from_str(
            r#"{"blockdevices":[
            {"path":"/dev/vda","mountpoints":[null],"children":[
              {"path":"/dev/vda1","mountpoints":["/efi"]}]},
            {"path":"/dev/vdb","mountpoints":[null],"children":[
              {"path":"/dev/vdb1","mountpoints":[null],"children":[
                {"path":"/dev/mapper/usr","mountpoints":["/usr"]}]}]},
            {"path":"/dev/vdc","mountpoints":[null],"children":[
              {"path":"/dev/vdc1","mountpoints":[null]}]}]}"#,
        )
        .unwrap();
        assert_eq!(parse_busy(&list), ["/dev/vda", "/dev/vdb"]);
    }

    #[test]
    fn numbers() {
        assert_eq!(part_number("/dev/nvme0n1p12"), 12);
        assert_eq!(part_number("/dev/sda3"), 3);
        assert_eq!(human(24 * GIB), "24.0 GiB");
        assert_eq!(human(300 * MIB), "300 MiB");
        assert_eq!(round_up(5, 4), 8);
    }

    #[test]
    fn free_areas() {
        let text = "Free space on /dev/vda: 20 GiB\nUnits: sectors of 1 * 512 = 512 bytes\n\
                    Sector size (logical/physical): 512 bytes / 512 bytes\n\n\
                    Start      End  Sectors Size\n   2048     4095     2048   1M\n\
                    1050624 42989567 41938944  20G\n";
        let free = parse_free(text);
        assert_eq!(free.len(), 1);
        assert_eq!(free[0].start, 1050624 * 512);
        assert_eq!(free[0].size, 41938944 * 512);
    }

    #[test]
    fn usable() {
        let size = 100 * GIB + 300 * 1024;
        let free = [
            Free {
                start: 17 * 1024,
                size: 1000 * 1024,
            },
            Free {
                start: 50 * GIB + 512,
                size: 50 * GIB - 512 + 300 * 1024 - 17 * 1024,
            },
        ];
        assert_eq!(
            usable_free(size, &free),
            [Free {
                start: 50 * GIB + MIB,
                size: 50 * GIB - 2 * MIB
            }]
        );
    }

    #[test]
    fn json_round_trip() {
        let disk = Disk {
            path: "/dev/vda".into(),
            size: 100 * GIB,
            sector: 4096,
            gpt: true,
            table: true,
            parts: vec![Part {
                node: "/dev/vda1".into(),
                number: 1,
                start: MIB,
                size: 100 * MIB,
                ptype: ESP_TYPE.into(),
                fstype: "vfat".into(),
                min_size: Some(20 * MIB),
                ..Part::default()
            }],
            free: vec![Free {
                start: 101 * MIB,
                size: 50 * GIB,
            }],
            ..Disk::default()
        };
        let list = serde_json::json!({"disks": [disk.to_json()]}).to_string();
        let back = Disk::from_json(&list, "/dev/vda").unwrap();
        assert_eq!(back.to_json(), disk.to_json());
        assert!(Disk::from_json(&list, "/dev/vdb").is_err());
    }

    #[test]
    fn sfdisk() {
        let json = r#"{"partitiontable":{"label":"gpt","sectorsize":512,"partitions":[
            {"node":"/dev/vda1","start":2048,"size":204800,"type":"C12A7328-F81F-11D2-BA4B-00A0C93EC93B","name":"EFI"},
            {"node":"/dev/vda2","start":206848,"size":2097152,"type":"EBD0A0A2-B9E5-4433-87C0-68B6B72699C7"}]}}"#;
        let (label, sector, parts) = parse_sfdisk(json);
        assert_eq!((label.as_str(), sector), ("gpt", 512));
        assert!(parts[0].is_esp());
        assert_eq!(parts[1].number, 2);
        assert_eq!(parts[1].start, 206848 * 512);
    }

    #[test]
    fn ntfsresize_output() {
        let ok = "ntfsresize v2022.10.3\nYou might resize at 126894096384 bytes or 126895 MB (freeing 1000 MB).";
        assert_eq!(parse_ntfsresize(ok), Ok(126894096384));
        assert!(parse_ntfsresize("The NTFS partition is hibernated.").is_err());
    }
}
