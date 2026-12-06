//! The installation medium: the USB stick (or DVD) that the live ISO was
//! started from, whose `xeeonos/` directory carries the system to install.
//!
//! Two ways to find it:
//! - the ISO written as it is onto a stick (dd, Etcher, GNOME Disks) or a
//!   DVD: its file system is labeled `XEEONOS` (/dev/disk/by-label/XEEONOS);
//! - the ISO kept as a file on a stick that starts many ISOs (Ventoy, or
//!   any USB disk): no device carries the label, so the ISO files on the
//!   USB and removable disks are looked at, and the one whose ISO 9660
//!   volume is labeled `XEEONOS` is opened (mounted through a loop device).
//!
//! It is looked for once: the answer is kept in /run (`CACHE`), so that the
//! installer's windows and the steps of an installation never wait again.
//! Without a medium the system is downloaded from the channel.

use std::fs;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use serde_json::Value;

use super::disks::MEDIUM_LABEL;
use crate::boot;
use crate::util::{Result, err, output, run};

/// Where the medium is, once found (for the other runs of xctl in this boot).
const CACHE: &str = "/run/xeeonos-medium";
/// Where the medium's file system is mounted while it is read.
const MOUNT_DIR: &str = "/run/xctl-medium";
/// Where the stick holding an ISO file is mounted meanwhile.
const HOST_DIR: &str = "/run/xctl-medium-host";
/// How long to wait for the label of a slow drive (DVD, old USB stick),
/// once, after udev has handled every device found so far.
const WAIT_SECONDS: u64 = 5;
/// How deep below the top of a stick ISO files are looked for (Ventoy
/// allows folders).
const ISO_DEPTH: usize = 3;

/// Where the installation medium is.
#[derive(Debug, Clone, PartialEq)]
pub enum Medium {
    /// A device whose file system is the ISO (the whole stick, a DVD).
    Device(String),
    /// An ISO file on a partition of a stick: the partition, the file's
    /// path inside it, and the disk the partition is on.
    IsoFile {
        partition: String,
        file: PathBuf,
        disk: String,
    },
}

impl Medium {
    fn to_line(&self) -> String {
        match self {
            Medium::Device(dev) => format!("device {dev}"),
            Medium::IsoFile {
                partition,
                file,
                disk,
            } => format!("iso {partition} {disk} {}", file.display()),
        }
    }

    fn from_line(line: &str) -> Option<Option<Medium>> {
        let line = line.trim_end_matches('\n');
        if line == "none" {
            return Some(None);
        }
        if let Some(dev) = line.strip_prefix("device ") {
            return Some(Some(Medium::Device(dev.to_string())));
        }
        let rest = line.strip_prefix("iso ")?;
        let mut parts = rest.splitn(3, ' ');
        let partition = parts.next()?.to_string();
        let disk = parts.next()?.to_string();
        let file = PathBuf::from(parts.next()?);
        Some(Some(Medium::IsoFile {
            partition,
            file,
            disk,
        }))
    }
}

/// The installation medium, looked for once in this boot (see `CACHE`).
/// In Recovery a medium is rarely there: it is not waited for, and a
/// missing one is not remembered (a stick can be plugged in later).
pub fn find() -> Option<Medium> {
    if let Some(cached) = fs::read_to_string(CACHE)
        .ok()
        .and_then(|s| Medium::from_line(&s))
    {
        return cached;
    }
    let recovery = boot::in_recovery();
    let found = look(!recovery);
    if found.is_some() || !recovery {
        let line = found.as_ref().map_or("none".to_string(), Medium::to_line);
        let _ = fs::write(CACHE, line + "\n");
    }
    found
}

/// The disk holding the medium (not offered as a place to install).
pub fn disk() -> Option<String> {
    match find()? {
        Medium::Device(dev) => Some(parent_disk(&dev)),
        Medium::IsoFile { disk, .. } => Some(disk),
    }
}

fn look(wait: bool) -> Option<Medium> {
    let by_label = Path::new("/dev/disk/by-label").join(MEDIUM_LABEL);
    if wait {
        // udev may still be naming the disks early in the boot.
        let _ = run("udevadm", &["settle", "--timeout=30"]);
        for _ in 0..WAIT_SECONDS * 2 {
            if by_label.exists() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(500));
        }
    }
    if let Ok(dev) = fs::canonicalize(&by_label) {
        return Some(Medium::Device(dev.to_string_lossy().into_owned()));
    }
    look_for_iso_file()
}

/// The ISO file on a USB or removable disk (Ventoy and the like).
fn look_for_iso_file() -> Option<Medium> {
    let json = output(
        "lsblk",
        // --tree: the partitions inside their disk ("children"), which
        // lsblk only nests with NAME or --tree.
        &[
            "--json",
            "--tree",
            "--paths",
            "--output",
            "PATH,TYPE,FSTYPE,TRAN,RM",
        ],
    )
    .ok()?;
    let list: Value = serde_json::from_str(&json).ok()?;
    for (partition, disk) in candidate_partitions(&list) {
        let _ = fs::create_dir_all(HOST_DIR);
        if run("mount", &["-o", "ro", &partition, HOST_DIR]).is_err() {
            continue;
        }
        let found = find_iso(Path::new(HOST_DIR), ISO_DEPTH);
        let _ = run("umount", &[HOST_DIR]);
        if let Some(file) = found {
            let file = file.strip_prefix(HOST_DIR).unwrap_or(&file).to_path_buf();
            return Some(Medium::IsoFile {
                partition,
                file,
                disk,
            });
        }
    }
    None
}

/// The partitions (with a file system that can hold files) of the USB and
/// removable disks, with their disk: where an ISO file can be kept.
pub fn candidate_partitions(list: &Value) -> Vec<(String, String)> {
    let mut found = Vec::new();
    for d in list["blockdevices"].as_array().into_iter().flatten() {
        if d["type"] != "disk" {
            continue;
        }
        // lsblk prints "rm" as a JSON boolean (newer) or as "0"/"1" (older).
        let removable = d["rm"].as_bool().unwrap_or(d["rm"] == "1");
        if !(removable || d["tran"] == "usb") {
            continue;
        }
        let disk = d["path"].as_str().unwrap_or_default().to_string();
        let mut devices: Vec<&Value> = d["children"].as_array().into_iter().flatten().collect();
        // A stick formatted without partitions.
        devices.push(d);
        for p in devices {
            let fstype = p["fstype"].as_str().unwrap_or_default();
            let holds_files = matches!(
                fstype,
                "exfat" | "vfat" | "ntfs" | "ext4" | "ext3" | "ext2" | "btrfs"
            );
            if let (true, Some(path)) = (holds_files, p["path"].as_str()) {
                found.push((path.to_string(), disk.clone()));
            }
        }
    }
    found
}

/// The first XeeonOS ISO in `dir` (and its folders, `depth` levels down).
fn find_iso(dir: &Path, depth: usize) -> Option<PathBuf> {
    let mut entries: Vec<_> = fs::read_dir(dir).ok()?.flatten().collect();
    // The newest name first (xeeonos-26.12.2.iso before xeeonos-26.12.1.iso).
    entries.sort_by_key(|e| std::cmp::Reverse(e.file_name()));
    let mut folders = Vec::new();
    for entry in entries {
        let path = entry.path();
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        if kind.is_dir() {
            if !entry.file_name().to_string_lossy().starts_with('.') {
                folders.push(path);
            }
        } else if kind.is_file()
            && path
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("iso"))
            && iso_label(&path).as_deref() == Some(MEDIUM_LABEL)
        {
            return Some(path);
        }
    }
    if depth == 0 {
        return None;
    }
    folders.into_iter().find_map(|f| find_iso(&f, depth - 1))
}

/// The volume label of an ISO 9660 image: its primary volume descriptor is
/// the 17th 2 KiB sector ("CD001" at byte 1, the label at bytes 40-71).
pub fn iso_label(file: &Path) -> Option<String> {
    let mut f = fs::File::open(file).ok()?;
    f.seek(SeekFrom::Start(16 * 2048)).ok()?;
    let mut pvd = [0u8; 72];
    f.read_exact(&mut pvd).ok()?;
    if pvd[0] != 1 || &pvd[1..6] != b"CD001" {
        return None;
    }
    Some(String::from_utf8_lossy(&pvd[40..72]).trim_end().to_string())
}

/// The disk a device is on (itself if it is a whole disk).
fn parent_disk(dev: &str) -> String {
    match output(
        "lsblk",
        &["--noheadings", "--nodeps", "--output", "PKNAME", dev],
    ) {
        Ok(parent) if !parent.trim().is_empty() => format!("/dev/{}", parent.trim()),
        _ => dev.to_string(),
    }
}

/// The medium, mounted read-only for as long as this value lives.
pub struct Mount {
    dir: PathBuf,
    host: bool,
}

impl Mount {
    /// Mount the medium, if there is one.
    pub fn open() -> Result<Option<Mount>> {
        let Some(medium) = find() else {
            return Ok(None);
        };
        let dir = PathBuf::from(MOUNT_DIR);
        fs::create_dir_all(&dir)?;
        let dir_s = dir.to_string_lossy().into_owned();
        match medium {
            Medium::Device(dev) => {
                run("mount", &["-o", "ro", &dev, &dir_s])?;
                Ok(Some(Mount { dir, host: false }))
            }
            Medium::IsoFile {
                partition, file, ..
            } => {
                fs::create_dir_all(HOST_DIR)?;
                run("mount", &["-o", "ro", &partition, HOST_DIR])?;
                let iso = Path::new(HOST_DIR).join(&file);
                // (A loop device of its own, freed when unmounted.)
                if let Err(e) = run(
                    "mount",
                    &[
                        "-o",
                        "ro,loop",
                        "-t",
                        "iso9660",
                        &iso.to_string_lossy(),
                        &dir_s,
                    ],
                ) {
                    let _ = run("umount", &[HOST_DIR]);
                    return Err(err(format!(
                        "cannot open {} on {partition}: {e}",
                        file.display()
                    )));
                }
                Ok(Some(Mount { dir, host: true }))
            }
        }
    }

    pub fn path(&self) -> &Path {
        &self.dir
    }
}

impl Drop for Mount {
    fn drop(&mut self) {
        let _ = run("umount", &[&self.dir.to_string_lossy()]);
        if self.host {
            let _ = run("umount", &[HOST_DIR]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cache_lines() {
        for m in [
            None,
            Some(Medium::Device("/dev/sdb".into())),
            Some(Medium::IsoFile {
                partition: "/dev/sdc1".into(),
                file: PathBuf::from("ISO/xeeonos 26.12.iso"),
                disk: "/dev/sdc".into(),
            }),
        ] {
            let line = m.as_ref().map_or("none".to_string(), Medium::to_line);
            assert_eq!(Medium::from_line(&line), Some(m));
        }
        assert_eq!(Medium::from_line("garbage"), None);
    }

    #[test]
    fn partitions_of_usb_and_removable_disks_only() {
        let list: Value = serde_json::from_str(
            r#"{"blockdevices": [
              {"path": "/dev/nvme0n1", "type": "disk", "fstype": null, "tran": "nvme", "rm": false,
               "children": [{"path": "/dev/nvme0n1p1", "type": "part", "fstype": "vfat", "tran": null, "rm": false}]},
              {"path": "/dev/sdb", "type": "disk", "fstype": null, "tran": "usb", "rm": true,
               "children": [
                 {"path": "/dev/sdb1", "type": "part", "fstype": "exfat", "tran": null, "rm": true},
                 {"path": "/dev/sdb2", "type": "part", "fstype": "vfat", "tran": null, "rm": true}]},
              {"path": "/dev/sdc", "type": "disk", "fstype": "ntfs", "tran": "usb", "rm": "0"},
              {"path": "/dev/sr0", "type": "rom", "fstype": "iso9660", "tran": "sata", "rm": true}
            ]}"#,
        )
        .unwrap();
        assert_eq!(
            candidate_partitions(&list),
            [
                ("/dev/sdb1".to_string(), "/dev/sdb".to_string()),
                ("/dev/sdb2".to_string(), "/dev/sdb".to_string()),
                ("/dev/sdc".to_string(), "/dev/sdc".to_string()),
            ]
        );
    }

    #[test]
    fn finds_the_xeeonos_iso() {
        let dir = std::env::temp_dir().join(format!("xctl-medium-test.{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("Linux/XeeonOS")).unwrap();
        let iso = |label: &str| {
            let mut data = vec![0u8; 16 * 2048 + 2048];
            data[16 * 2048] = 1;
            data[16 * 2048 + 1..16 * 2048 + 6].copy_from_slice(b"CD001");
            let mut l = [b' '; 32];
            l[..label.len()].copy_from_slice(label.as_bytes());
            data[16 * 2048 + 40..16 * 2048 + 72].copy_from_slice(&l);
            data
        };
        fs::write(dir.join("other.iso"), iso("ARCH_202612")).unwrap();
        fs::write(dir.join("notes.txt"), "x").unwrap();
        fs::write(dir.join("Linux/XeeonOS/xeeonos.ISO"), iso("XEEONOS")).unwrap();
        assert_eq!(
            iso_label(&dir.join("other.iso")).as_deref(),
            Some("ARCH_202612")
        );
        assert_eq!(iso_label(&dir.join("notes.txt")), None);
        assert_eq!(
            find_iso(&dir, ISO_DEPTH),
            Some(dir.join("Linux/XeeonOS/xeeonos.ISO"))
        );
        assert_eq!(find_iso(&dir, 1), None);
        fs::remove_dir_all(&dir).unwrap();
    }
}
