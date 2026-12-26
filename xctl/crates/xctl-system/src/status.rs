//! `xctl status`: what is running, and is the system sealed?

use std::fs;
use std::path::Path;

use crate::boot;
use crate::channel;
use crate::config;
use crate::util::{Result, err, output_opt};
use crate::version::read_os_release;

/// A /usr slot (partition) on the system disk.
struct Slot {
    device: String, // e.g. "vda3"
    label: String,  // e.g. "xeeonos_26.12-1T42", or "_empty"
}

pub fn run(args: &[String]) -> Result<()> {
    match args.first().map(String::as_str) {
        None => show(false),
        Some("--check") => show(true),
        Some("--json") => {
            println!("{}", json()?);
            Ok(())
        }
        Some(other) => Err(err(format!("unknown option for status: {other}"))),
    }
}

/// `xctl status --json`: what GNOME Settings shows of XeeonOS (its pages
/// Updates, Disk Encryption, Firewall, Snapshots, Disk Health, Startup &
/// Recovery, About and Power read it), without root: one call, a few
/// milliseconds. Changing anything is done by the other commands.
pub fn json() -> Result<serde_json::Value> {
    let os = read_os_release(config::OS_RELEASE)?;
    let version = os.get("IMAGE_VERSION").cloned().unwrap_or_default();
    let installed = crate::update::installed().filter(|v| *v != version);
    // The version to go back to (the boot partition is often readable by
    // root only: then null, and Settings offers it anyway).
    let previous = boot::entries(&boot::esp()).ok().and_then(|list| {
        boot::previous(&list, &version)
            .filter(|e| boot::has_usr(&e.version))
            .map(|e| e.version.clone())
    });
    let (encrypted, password, tpm) = match crate::encryption::data_partition() {
        Err(_) => (false, None, None),
        Ok(_) => match crate::encryption::state() {
            Some((p, t)) => (true, Some(p), Some(t)),
            None => (true, None, None),
        },
    };
    let (ssh_running, ssh_enabled, ssh_port) = crate::ssh::state().unwrap_or((false, false, false));
    let secure_boot = match crate::secureboot::state() {
        crate::secureboot::State::On => "on",
        crate::secureboot::State::Setup => "setup",
        crate::secureboot::State::Off => "off",
    };
    let packages = std::fs::read_to_string("/usr/share/xeeonos/packages")
        .map(|t| t.lines().filter(|l| !l.trim().is_empty()).count())
        .unwrap_or(0);
    Ok(serde_json::json!({
        "version": version,
        "build": os.get("BUILD_ID"),
        "build_code": os.get("XEEONOS_BUILD"),
        "snapshot": os.get("XEEONOS_ARCH_SNAPSHOT"),
        "channel": channel::current().ok().flatten(),
        "check_interval": xctl_update::interval::current(),
        "update": {
            "available": crate::update::available(),
            "installed": installed,
            "previous": previous,
        },
        "encryption": {
            "encrypted": encrypted,
            "password": password,
            "tpm": tpm,
            "tpm_possible": crate::encryption::tpm_possible(),
        },
        "secure_boot": secure_boot,
        "firewall": {
            "active": crate::firewall::active(),
            "open": crate::firewall::allowed().unwrap_or_default(),
            "extensions": crate::firewall::openings().iter().map(|o| serde_json::json!({
                "name": o.name,
                "ports": o.ports,
                "from_ports": o.from_ports,
                "local": o.local,
            })).collect::<Vec<_>>(),
        },
        "ssh": {
            "running": ssh_running,
            "enabled": ssh_enabled,
            "port_open": ssh_port,
        },
        "boot_menu_seconds": crate::bootmenu::seconds(),
        "hibernate": {
            "hours": crate::power::hours(),
            "possible": crate::power::can_hibernate(),
        },
        "health": crate::health::problems(),
        "snapshots": crate::snapshots::list().unwrap_or_default(),
        "packages": packages,
    }))
}

fn show(check: bool) -> Result<()> {
    let os = read_os_release(config::OS_RELEASE)?;
    let version = os.get("IMAGE_VERSION").map_or("unknown", String::as_str);
    let build = os.get("BUILD_ID").map_or("unknown", String::as_str);
    let channel = channel::current()?;

    // How is /usr mounted? On a sealed system it is a dm-verity device
    // (/dev/mapper/usr), read-only.
    // With system extensions (xctl extensions) a second, read-only layer is mounted
    // over it: the first mount is the system's own, and every layer must be
    // read-only.
    let usr_mounts = output_opt(
        "findmnt",
        &[
            "--noheadings",
            "--list",
            "--output",
            "SOURCE,OPTIONS",
            "/usr",
        ],
    )
    .unwrap_or_default();
    let (usr_source, usr_read_only) = usr_mount(&usr_mounts);

    let mut usr_verity = false;
    let mut running_slot = None;
    // Read the device-mapper details from /sys, which (unlike `dmsetup`)
    // works without root: /dev/mapper/usr -> /dev/dm-N -> /sys/block/dm-N.
    if usr_source.starts_with("/dev/mapper/")
        && let Ok(dev) = fs::canonicalize(&usr_source)
        && let Some(dm) = dev.file_name().and_then(|n| n.to_str())
    {
        let sys = Path::new("/sys/block").join(dm);
        // cryptsetup names verity devices "CRYPT-VERITY-...".
        usr_verity = fs::read_to_string(sys.join("dm/uuid"))
            .is_ok_and(|uuid| uuid.starts_with("CRYPT-VERITY-"));
        running_slot = usr_data_partition(&sys);
    }

    let root_fs =
        output_opt("findmnt", &["--noheadings", "--output", "FSTYPE", "/"]).unwrap_or_default();

    // The readable name (version::display), then the build number: the code
    // that decides which build is newer (xctl update).
    println!("XeeonOS {}", crate::version::display(version));
    if let Some(code) = crate::version::running_build() {
        println!("Build number: {code}");
    }
    println!("Built on:     {}", built_on(build));
    println!("Version:      {version}");
    if let Some(snapshot) = os.get("XEEONOS_ARCH_SNAPSHOT") {
        println!("Based on:     Arch Linux (snapshot {snapshot})");
    }
    println!(
        "Channel:      {}",
        channel.as_deref().unwrap_or("none (development build)")
    );
    println!(
        "/usr:         {usr_source} (read-only: {}, verity: {})",
        yes_no(usr_read_only),
        yes_no(usr_verity)
    );
    if let Some(extensions) = crate::ext::summary() {
        println!("Extensions:   {extensions} (xctl extensions)");
    }
    if let Some(apps) = crate::apps::summary() {
        println!("Apps:         {apps} (default applications, Flathub)");
    }
    println!("Data (/):     {root_fs}");
    // Without root rights the LUKS header cannot be read: say only whether
    // the data partition is encrypted.
    let encryption = match crate::encryption::data_partition() {
        Err(_) => "no".to_string(),
        Ok(dev) if crate::util::is_root() => match crate::encryption::password_set(&dev) {
            Ok(true) if crate::encryption::tpm_set(&dev).unwrap_or(false) => {
                "yes, password on, opened by the TPM".to_string()
            }
            Ok(true) => "yes, password on".to_string(),
            Ok(false) => "yes, password off (opens by itself)".to_string(),
            Err(_) => "yes".to_string(),
        },
        Ok(_) => "yes".to_string(),
    };
    println!("Encrypted:    {encryption}");
    println!("Secure Boot:  {}", crate::secureboot::describe());
    for v in crate::boot::bad_versions() {
        if v != version {
            println!(
                "Update:       XeeonOS {} is turned off here (it did not start, or you went back from it); sudo xctl update installs it again",
                crate::version::display(&v)
            );
        }
    }
    let note = |path| {
        crate::update::read_note(path)
            .map(|(v, b)| (v.clone(), crate::version::subject(&v, b.as_deref())))
    };
    if let Some((_, name)) = note(crate::config::UPDATE_INSTALLED).filter(|(v, _)| v != version) {
        println!("Update:       XeeonOS {name} is installed: restart to start using it");
    } else if let Some((_, name)) = note(crate::config::UPDATE_AVAILABLE) {
        println!("Update:       XeeonOS {name} is available (sudo xctl update)");
    }
    for problem in crate::health::problems() {
        println!("Disk health:  PROBLEM: {problem} (see xctl health)");
    }
    if let Some(last) = crate::snapshots::list()
        .ok()
        .and_then(|l| l.last().cloned())
    {
        println!("Snapshot:     {last} (newest; see xctl snapshots)");
    }

    let mut slots = Vec::new();
    // `if let ... && let ...` ("let chains"): both must match.
    if let Some(running) = &running_slot
        && let Some(disk) = output_opt(
            "lsblk",
            &[
                "--noheadings",
                "--nodeps",
                "--output",
                "PKNAME",
                &format!("/dev/{running}"),
            ],
        )
    {
        slots = usr_slots(&disk);
        println!("/usr slots on /dev/{disk}:");
        for slot in &slots {
            let label = if slot.label == "_empty" {
                "(empty)"
            } else {
                &slot.label
            };
            let mark = if &slot.device == running {
                "  (running)"
            } else {
                ""
            };
            println!("  /dev/{}  {label}{mark}", slot.device);
        }
    }

    // The boot menu: one kernel per version, with its boot-counting state.
    if let Ok(entries) = boot::entries(&boot::esp()) {
        println!("Boot menu (newest first):");
        let width = entries.iter().map(|e| e.version.len()).max().unwrap_or(0);
        for e in &entries {
            let running = if e.version == version {
                ", running"
            } else {
                ""
            };
            // `{:<width$}` pads the version to the same width on every line.
            println!("  {:<width$}  {}{running}", e.version, e.state());
        }
    }

    if check {
        let mut problems = Vec::new();
        if !usr_read_only {
            problems.push("/usr is not read-only".to_string());
        }
        if !usr_verity {
            problems.push("/usr is not protected by dm-verity".to_string());
        }
        if root_fs != "btrfs" {
            problems.push("the data partition is not Btrfs".to_string());
        }
        if slots.len() < 2 {
            problems.push(format!("expected 2 /usr slots, found {}", slots.len()));
        }
        if !problems.is_empty() {
            for p in &problems {
                println!("check: {p}");
            }
            return Err(err("the system is not sealed"));
        }
        println!("check: sealed system OK");
    }
    Ok(())
}

/// From findmnt's "SOURCE OPTIONS" lines for /usr: the source of the first
/// mount (the system's), and whether every mount there is read-only.
fn usr_mount(lines: &str) -> (String, bool) {
    let mounts: Vec<(&str, &str)> = lines
        .lines()
        .filter_map(|l| l.trim().split_once(char::is_whitespace))
        .collect();
    let source = mounts.first().map_or("", |m| m.0).to_string();
    let read_only = !mounts.is_empty()
        && mounts
            .iter()
            .all(|m| m.1.trim().split(',').any(|o| o == "ro"));
    (source, read_only)
}

/// BUILD_ID (`20270104`, the day of the build) as `2027-01-04`.
fn built_on(build: &str) -> String {
    if build.len() == 8 && build.bytes().all(|b| b.is_ascii_digit()) {
        format!("{}-{}-{}", &build[..4], &build[4..6], &build[6..])
    } else {
        build.to_string()
    }
}

fn yes_no(b: bool) -> &'static str {
    if b { "yes" } else { "no" }
}

/// The verity device sits on two partitions (data and hash tree); return the
/// data one, i.e. the partition whose GPT type is /usr.
fn usr_data_partition(sys: &Path) -> Option<String> {
    // /sys/block/dm-N/slaves/ lists the partitions under the device.
    let mut devs: Vec<String> = fs::read_dir(sys.join("slaves"))
        .ok()?
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .collect();
    devs.sort();
    devs.into_iter().find(|dev| {
        output_opt(
            "lsblk",
            &[
                "--noheadings",
                "--nodeps",
                "--output",
                "PARTTYPE",
                &format!("/dev/{dev}"),
            ],
        )
        .is_some_and(|t| t.eq_ignore_ascii_case(config::USR_PARTITION_TYPE))
    })
}

/// All /usr partitions on a disk, in disk order.
fn usr_slots(disk: &str) -> Vec<Slot> {
    let list = output_opt(
        "lsblk",
        &[
            "--list",
            "--noheadings",
            "--output",
            "NAME,PARTTYPE,PARTLABEL",
            &format!("/dev/{disk}"),
        ],
    )
    .unwrap_or_default();
    list.lines()
        .filter_map(|line| {
            let mut cols = line.split_whitespace();
            let (device, ptype) = (cols.next()?, cols.next()?);
            let label = cols.next().unwrap_or("");
            ptype
                .eq_ignore_ascii_case(config::USR_PARTITION_TYPE)
                .then(|| Slot {
                    device: device.to_string(),
                    label: label.to_string(),
                })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn usr_mounts() {
        // Sealed, no extensions.
        assert_eq!(
            usr_mount("/dev/mapper/usr ro,relatime\n"),
            ("/dev/mapper/usr".to_string(), true)
        );
        // With extensions: an overlay over it, also read-only.
        assert_eq!(
            usr_mount("/dev/mapper/usr ro,relatime\nsysext   ro,nodev,lowerdir=/a:/usr\n"),
            ("/dev/mapper/usr".to_string(), true)
        );
        assert!(!usr_mount("/dev/mapper/usr ro\noverlay rw,lowerdir=/usr\n").1);
        assert!(!usr_mount("/dev/vda2 rw,relatime\n").1);
        assert!(!usr_mount("").1);
    }
}
