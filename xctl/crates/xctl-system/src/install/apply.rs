//! Carry out the disk part of a manual plan (checked by plan::layout):
//! shrink, delete and create partitions, then the partitions of XeeonOS in
//! the area chosen for it. The order keeps the data of other systems safe:
//! a file system is shrunk before its partition, and nothing is created
//! where something still is.

use std::fs;
use std::io::Write;
use std::process::{Command, Stdio};

use super::disks::{self, Disk, ESP_TYPE, LINUX_DATA_TYPE, MS_DATA_TYPE, XBOOTLDR_TYPE};
use super::plan::{Layout, NewBoot, Plan, Role};
use super::progress::Progress;
use crate::util::{Result, err, run};

/// The partitions of XeeonOS that the installer made: where systemd-boot
/// and the kernels go.
pub struct Made {
    pub esp: String,
    pub boot: Option<String>,
}

pub fn apply(
    disk: &Disk,
    plan: &Plan,
    layout: &Layout,
    payload: &super::Payload,
    progress: &mut Progress,
) -> Result<Made> {
    let sector = disk.sector.max(512);
    // A disk without a partition table gets an empty GPT first.
    if !disk.table {
        sfdisk(&disk.path, &[], "label: gpt\n")?;
    }

    // 1. Shrink: the file system first, then its partition.
    let shrinks: Vec<_> = plan.resize.iter().collect();
    for (i, r) in shrinks.iter().enumerate() {
        let part = disk
            .part(&r.partition)
            .ok_or_else(|| err(format!("{} is gone", r.partition)))?;
        progress.detail(&format!(
            "Resizing {} ({}/{})...",
            part.title(),
            i + 1,
            shrinks.len()
        ));
        shrink_filesystem(part, r.size)?;
        sfdisk(
            &disk.path,
            &["-N", &part.number.to_string()],
            &format!("{},{}\n", part.start / sector, r.size / sector),
        )?;
    }

    // 2. Delete.
    if !plan.delete.is_empty() {
        progress.detail("Deleting partitions...");
        let mut args = vec!["--delete".to_string(), disk.path.clone()];
        for node in &plan.delete {
            args.push(disks::part_number(node).to_string());
        }
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        run("sfdisk", &args)?;
    }

    // 3. New partitions for other uses, with their file systems.
    for c in &plan.create {
        progress.detail(&format!("Creating the partition {}...", c.label));
        let kind = match c.filesystem.as_str() {
            "ext4" => LINUX_DATA_TYPE,
            _ => MS_DATA_TYPE,
        };
        sfdisk(
            &disk.path,
            &["--append"],
            &format!(
                "start={}, size={}, type={kind}\n",
                c.start / sector,
                c.size / sector
            ),
        )?;
        settle();
        let node = node_at(&disk.path, c.start)?;
        let label = &c.label;
        match c.filesystem.as_str() {
            "ext4" => run("mkfs.ext4", &["-q", "-F", "-L", label, &node])?,
            "ntfs" => run("mkntfs", &["--quick", "--force", "--label", label, &node])?,
            "exfat" => run("mkfs.exfat", &["-L", label, &node])?,
            _ => run("mkfs.vfat", &["-F", "32", "-n", &fat_label(label), &node])?,
        }
    }

    // 4. XeeonOS: the boot partition (if needed) and slot A.
    progress.detail("Creating the partitions of XeeonOS...");
    let v = &payload.version;
    let mut script = String::new();
    let mut new_boot_at = None;
    for item in &layout.items {
        let (start, size) = (item.start / sector, item.size / sector);
        match item.role {
            Role::NewEsp => {
                script.push_str(&format!(
                    "start={start}, size={size}, type={ESP_TYPE}, name=\"ESP\"\n"
                ));
                new_boot_at = Some(item.start);
            }
            Role::Boot => {
                script.push_str(&format!(
                    "start={start}, size={size}, type={XBOOTLDR_TYPE}, name=\"XBOOTLDR\"\n"
                ));
                new_boot_at = Some(item.start);
            }
            Role::SlotA => {
                let verity = super::plan::VERITY_BYTES / sector;
                script.push_str(&format!(
                    "start={start}, size={verity}, type={}, uuid={}, name=\"xeeonos_{v}\"\n",
                    disks::USR_VERITY_TYPE,
                    payload.verity_uuid
                ));
                script.push_str(&format!(
                    "start={}, size={}, type={}, uuid={}, name=\"xeeonos_{v}\"\n",
                    start + verity,
                    size - verity,
                    crate::config::USR_PARTITION_TYPE,
                    payload.usr_uuid
                ));
            }
            _ => {}
        }
    }
    sfdisk(&disk.path, &["--append"], &script)?;
    settle();

    let new_boot = match new_boot_at {
        Some(at) => {
            let node = node_at(&disk.path, at)?;
            let label = if layout.new_boot == NewBoot::Esp {
                "ESP"
            } else {
                "XBOOTLDR"
            };
            run("mkfs.vfat", &["-F", "32", "-n", label, &node])?;
            Some(node)
        }
        None => None,
    };
    let made = match layout.new_boot {
        NewBoot::Esp => Made {
            esp: new_boot.ok_or_else(|| err("the new EFI System Partition is missing"))?,
            boot: None,
        },
        NewBoot::Xbootldr => Made {
            esp: layout
                .efi
                .clone()
                .ok_or_else(|| err("no EFI System Partition chosen"))?,
            boot: new_boot,
        },
        NewBoot::None => Made {
            esp: layout
                .efi
                .clone()
                .ok_or_else(|| err("no EFI System Partition chosen"))?,
            boot: None,
        },
    };
    Ok(made)
}

/// Shrink a file system to `size` bytes (a whole number of MiB).
fn shrink_filesystem(part: &disks::Part, size: u64) -> Result<()> {
    let node = part.node.as_str();
    match part.fstype.as_str() {
        "ntfs" => {
            // --force: no question (the checks were made before).
            run(
                "ntfsresize",
                &["--force", "--size", &format!("{}k", size / 1000), node],
            )
        }
        "ext4" | "ext3" | "ext2" => {
            // resize2fs wants a freshly checked file system. e2fsck: 0 = clean,
            // 1 = errors fixed; anything else stops here.
            let code = Command::new("e2fsck")
                .args(["-f", "-y", node])
                .status()
                .map_err(|e| err(format!("cannot run e2fsck: {e}")))?
                .code()
                .unwrap_or(8);
            if code > 1 {
                return Err(err(format!(
                    "{node} has errors that e2fsck cannot fix; nothing was resized"
                )));
            }
            run("resize2fs", &[node, &format!("{}K", size / 1024)])
        }
        "btrfs" => {
            let dir = std::env::temp_dir().join(format!("xctl-shrink-{}", std::process::id()));
            fs::create_dir_all(&dir)?;
            let dir_s = dir.to_string_lossy().into_owned();
            run("mount", &["-t", "btrfs", node, &dir_s])?;
            let result = run(
                "btrfs",
                &["filesystem", "resize", &size.to_string(), &dir_s],
            );
            let _ = run("umount", &[&dir_s]);
            let _ = fs::remove_dir(&dir);
            result
        }
        other => Err(err(format!("{node}: {other} partitions are not resized"))),
    }
}

/// Run sfdisk on `disk` with `script` on its standard input.
fn sfdisk(disk: &str, args: &[&str], script: &str) -> Result<()> {
    let mut child = Command::new("sfdisk")
        .arg("--quiet")
        .args(args)
        .arg(disk)
        .stdin(Stdio::piped())
        .spawn()
        .map_err(|e| err(format!("cannot run sfdisk: {e}")))?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin.write_all(script.as_bytes())?;
    }
    if child.wait()?.success() {
        Ok(())
    } else {
        Err(err(format!("changing the partitions of {disk} failed")))
    }
}

fn settle() {
    let _ = run("udevadm", &["settle"]);
}

/// The partition of `disk` that starts at `start` bytes.
fn node_at(disk: &str, start: u64) -> Result<String> {
    let json = crate::util::output("sfdisk", &["--json", disk])?;
    let (_, _, parts) = disks::parse_sfdisk(&json);
    parts
        .into_iter()
        .find(|p| p.start == start)
        .map(|p| p.node)
        .ok_or_else(|| {
            err(format!(
                "the new partition at byte {start} of {disk} is missing"
            ))
        })
}

/// FAT labels: 11 characters, upper case.
fn fat_label(label: &str) -> String {
    let l: String = label
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
        .take(11)
        .collect();
    if l.is_empty() {
        "DATA".into()
    } else {
        l.to_uppercase()
    }
}
