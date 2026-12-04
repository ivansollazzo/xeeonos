//! `xctl install-system`: install XeeonOS from the live ISO onto a disk.
//!
//! Three ways, chosen in the first window:
//! - on a whole disk, erasing it;
//! - next to another system, in the free space of its disk: the existing
//!   partitions are not touched (nor resized). The existing EFI System
//!   Partition is used if it has room for the kernels; otherwise a separate
//!   boot partition (XBOOTLDR, 1 GiB) is created in the free space;
//! - manually, in a partition editor: shrink, delete and create partitions,
//!   choose the EFI System Partition and the space for XeeonOS
//!   (install/editor.rs). A boot partition for the kernels is added by
//!   itself when the EFI System Partition is too small.
//!
//! Every way ends in a plan (install/plan.rs), checked before anything is
//! written; the graphical installer makes the same plans and hands them to
//! `xctl install-system --plan <file>`, and follows the installation through
//! the status file named by `--status-file` (install/progress.rs).
//!
//! The full ISO carries the system to install in its `xeeonos/` directory:
//! the same files as an update (kernel, /usr and its verity hash tree,
//! compressed, with a SHA256SUMS manifest). The network ISO (the one on
//! GitHub Releases, small enough for it) carries only the live system: the
//! system to install is downloaded from the channel the ISO was built for,
//! signed like every update. Installing means:
//!
//! 1. get the files (from the ISO, or downloaded and their signature
//!    checked), and check them against the manifest;
//! 2. create the partitions: the boot partition (if needed) and /usr slot A
//!    (verity + data), exactly as in the disk image; in a manual plan, first
//!    shrink, delete and create the partitions asked for;
//! 3. decompress /usr and its hash tree straight onto their partitions;
//! 4. install systemd-boot and the kernel into the boot partitions.
//!
//! Slot B and the data partition are not created here: the installed system
//! creates them itself at its first boot (/usr/lib/repart.d), as it does when
//! started from the disk image, so there is a single source of truth for the
//! layout.

mod apply;
pub mod checks;
pub mod disks;
mod editor;
pub mod plan;
mod progress;

use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use disks::{Disk, ESP_TYPE, MEDIUM_LABEL, XBOOTLDR_TYPE, human};
use plan::{ESP_NEEDS_BYTES, MIN_BYTES, Mode, NewBoot, Plan};
use progress::Progress;

use crate::ui;
use crate::update::{
    Cleanup, Source, check_hashes, fetch_files, fetch_manifest, manifest_files, newest_version,
    versions_in,
};
use crate::util::{self, Result, err, need_root, output, run};
use crate::{boot, bootmenu, config};

/// Where the system to install is, on the ISO.
const MEDIUM_DIR: &str = "xeeonos";
/// Written next to the kernels when a language and a keyboard were chosen
/// in the installer: the first-boot setup uses them instead of asking (and
/// again after a factory reset, which keeps the boot partitions).
pub const LOCALE_FILE: &str = "EFI/xeeonos/locale";

/// The messages of the programs the text installer runs (see `COMMAND_LOG`).
const INSTALL_LOG: &str = "/run/xeeonos-install.log";

/// The files of one XeeonOS version, ready to install.
pub struct Payload {
    version: String,
    uki: PathBuf,
    usr: PathBuf,
    usr_uuid: String,
    verity: PathBuf,
    verity_uuid: String,
}

/// What the command line asked for.
#[derive(Default)]
struct Args {
    disk: Option<String>,
    from: Option<String>,
    keyrings: Vec<PathBuf>,
    yes: bool,
    encrypt: bool,
    free_space: bool,
    separate_boot: bool,
    plan: Option<PathBuf>,
    validate: bool,
    list_disks: bool,
    check: bool,
    disk_info: Option<PathBuf>,
    language: Option<String>,
    keyboard: Option<String>,
}

fn parse_args(args: &[String]) -> Result<Args> {
    let mut a = Args {
        keyrings: vec![PathBuf::from(config::KEYRING)],
        ..Args::default()
    };
    let mut it = args.iter();
    while let Some(arg) = it.next() {
        let mut value = |what: &str| -> Result<String> {
            it.next()
                .cloned()
                .ok_or_else(|| err(format!("{arg} needs {what}")))
        };
        match arg.as_str() {
            "--disk" => a.disk = Some(value("a device")?),
            "--from" => a.from = Some(value("a source")?),
            "--keyring" => a.keyrings.push(PathBuf::from(value("a file")?)),
            "--plan" => a.plan = Some(PathBuf::from(value("a file")?)),
            "--disk-info" => a.disk_info = Some(PathBuf::from(value("a file")?)),
            "--status-file" => {
                let file = value("a file")?;
                // SAFETY: xctl has one thread; nothing reads the environment meanwhile.
                unsafe { std::env::set_var("XCTL_STATUS", file) };
            }
            "--language" => a.language = Some(value("a language")?),
            "--keyboard" => a.keyboard = Some(value("a keyboard layout")?),
            "--yes" => a.yes = true,
            "--encrypt" => a.encrypt = true,
            "--free-space" => a.free_space = true,
            "--separate-boot" => {
                a.free_space = true;
                a.separate_boot = true;
            }
            "--validate" => a.validate = true,
            "--list-disks" => a.list_disks = true,
            "--check" => a.check = true,
            other => {
                return Err(err(format!("unknown option for install-system: {other}")));
            }
        }
    }
    Ok(a)
}

pub fn run_install(args: &[String]) -> Result<()> {
    let a = parse_args(args)?;
    need_root("install-system")?;

    // Questions that change nothing: the checks, the disks, a plan.
    if a.check {
        println!("{}", checks::to_json(&checks::run()));
        return Ok(());
    }
    if a.list_disks {
        let disks = disks::disks(true)?;
        let json = serde_json::json!({
            "disks": disks.iter().map(Disk::to_json).collect::<Vec<_>>(),
            "min_size": MIN_BYTES,
            "esp_needs": ESP_NEEDS_BYTES,
            "download": needs_download(&a),
            "version": medium_version(),
        });
        println!("{json}");
        return Ok(());
    }
    if a.validate {
        let file = a
            .plan
            .as_ref()
            .ok_or_else(|| err("--validate needs --plan <file>"))?;
        let plan = Plan::parse(&fs::read_to_string(file)?)?;
        // --disk-info: the disk as --list-disks described it (looking inside
        // its file systems again for every change would be slow).
        let disk = match &a.disk_info {
            Some(f) => Disk::from_json(&fs::read_to_string(f)?, &plan.disk)?,
            None => disks::disk(&plan.disk, true)?,
        };
        let (layout, ops) = describe(&disk, &plan);
        let mut json = layout.to_json();
        json["operations"] = serde_json::json!(ops);
        println!("{json}");
        return Ok(());
    }

    if !installer_allowed() {
        return Err(err(
            "XeeonOS is already installed and running here. To reinstall it, \
             restart into Recovery (boot menu) or start the installation medium.",
        ));
    }

    // 1. What to do: a plan given as a file, the options, or the windows.
    let mut plan = match (&a.plan, &a.disk) {
        (Some(file), _) => Plan::parse(&fs::read_to_string(file)?)?,
        (None, Some(disk)) => {
            let mut p = Plan::new(
                disk,
                if a.free_space {
                    Mode::Free
                } else {
                    Mode::Whole
                },
            );
            p.separate_boot = a.separate_boot;
            p
        }
        (None, None) => {
            if !ui::interactive() {
                return Err(err("give the disk with --disk (no terminal to ask on)"));
            }
            let Some((language, keyboard)) = crate::setup::ask_installer_locale()? else {
                return Err(err("stopped; nothing was changed"));
            };
            if !show_checks()? {
                return Err(err("stopped; nothing was changed"));
            }
            // As in the graphical installer: the network before the choices,
            // when the system is downloaded.
            if needs_download(&a) {
                wait_for_network()?;
            }
            let disks = disks::disks(false)?;
            let Some(mut p) = editor::choose(disks)? else {
                return Err(err("stopped; nothing was changed"));
            };
            p.encrypt = ui::yes_no(
                "Disk password",
                "The data on the disk is always encrypted. Should a password be asked \
                 every time the computer starts?\n\n- Yes: a stolen disk cannot be read \
                 without the password. You choose it at the first start, and get a \
                 recovery key.\n- No: the computer starts without it.\n\nIt can be \
                 changed at any time (xctl encryption, or Recovery).",
                false,
            )?;
            p.language = Some(language);
            p.keyboard = Some(keyboard);
            p
        }
    };
    plan.encrypt |= a.encrypt;
    if a.language.is_some() {
        plan.language = a.language.clone();
    }
    if a.keyboard.is_some() {
        plan.keyboard = a.keyboard.clone();
    }

    // The plan is checked against the disk as it is now, whoever made it.
    let disk = disks::disk(&plan.disk, plan.mode == Mode::Manual)?;
    let (layout, ops) = describe(&disk, &plan);
    if !layout.errors.is_empty() {
        return Err(err(layout.errors.join("\n")));
    }
    if !a.yes && a.plan.is_none() && !editor::confirm(&disk, &plan, &ops)? {
        return Err(err("stopped; nothing was changed"));
    }

    // 2. The installation itself. Under the progress bar of the windows,
    // the messages of the programs (systemd-repart, mkfs, bootctl...) go to
    // a log instead of over it.
    if ui::interactive() && std::env::var_os("XCTL_STATUS").is_none() {
        let _ = fs::write(INSTALL_LOG, "");
        // SAFETY: xctl has one thread; nothing reads the environment meanwhile.
        unsafe { std::env::set_var(util::COMMAND_LOG, INSTALL_LOG) };
    }
    let steps = if needs_download(&a) { 5 } else { 4 };
    let mut progress = Progress::new(steps);
    let result = install(&a, &disk, &plan, &layout, &mut progress);
    match &result {
        Ok(done) => {
            progress.finish(None);
            println!("{done}");
            // As in the graphical installer: done, restart.
            if ui::interactive()
                && std::env::var_os("XCTL_STATUS").is_none()
                && ui::yes_no(
                    "XeeonOS is installed",
                    &format!("{done}\n\nRestart now?"),
                    false,
                )?
            {
                let _ = Command::new("systemctl").arg("reboot").status();
            }
        }
        Err(e) => {
            progress.finish(Some(&e.to_string()));
            if std::env::var_os(util::COMMAND_LOG).is_some() {
                eprintln!("The messages of the installation: {INSTALL_LOG}");
            }
        }
    }
    result.map(|_| ())
}

/// The layout a plan leads to, and its operations for people. Whole disk
/// and next to another system are described here too (their checks are the
/// ones the installer always made).
fn describe(disk: &Disk, plan: &Plan) -> (plan::Layout, Vec<String>) {
    match plan.mode {
        Mode::Manual => {
            let layout = plan::layout(disk, plan, &|node| esp_free(node).ok());
            let ops = layout.operations(disk);
            (layout, ops)
        }
        Mode::Whole | Mode::Free => {
            let mut errors = Vec::new();
            let new_boot = match check_choice(disk, plan) {
                Ok(b) => b,
                Err(e) => {
                    errors.push(e.to_string());
                    NewBoot::Esp
                }
            };
            let ops = match plan.mode {
                Mode::Whole => vec![format!("ERASE   {}  everything on it", disk.label())],
                _ => vec![
                    format!("Create  XeeonOS  in the free space of {}", disk.path),
                    match new_boot {
                        NewBoot::Esp => "Create  EFI System Partition  1.0 GiB".to_string(),
                        NewBoot::Xbootldr => "Create  Boot (kernels)  1.0 GiB".to_string(),
                        NewBoot::None => "Use     the existing EFI System Partition".to_string(),
                    },
                ],
            };
            let layout = plan::Layout {
                items: Vec::new(),
                free: Vec::new(),
                new_boot,
                efi: None,
                errors,
            };
            (layout, ops)
        }
    }
}

/// Whole disk and next to another system: does it fit, and which boot
/// partition is created?
fn check_choice(disk: &Disk, plan: &Plan) -> Result<NewBoot> {
    match plan.mode {
        Mode::Whole => {
            if disk.size < MIN_BYTES {
                return Err(err(format!(
                    "{} is too small: XeeonOS needs at least {}",
                    disk.path,
                    human(MIN_BYTES)
                )));
            }
            Ok(NewBoot::Esp)
        }
        _ => {
            if let Some(why) = editor::free_space_problem(disk) {
                return Err(err(why));
            }
            let Some(esp) = disk.esp() else {
                return Ok(NewBoot::Esp);
            };
            if plan.separate_boot {
                return Ok(NewBoot::Xbootldr);
            }
            Ok(if esp_free(&esp.node)? >= ESP_NEEDS_BYTES {
                NewBoot::None
            } else {
                NewBoot::Xbootldr
            })
        }
    }
}

/// The files come from the network: the network ISO, or --from a web
/// directory or registry.
fn needs_download(a: &Args) -> bool {
    match a.from.as_deref().map(Source::parse) {
        Some(Source::Dir(_)) => false,
        Some(_) => true,
        None => !medium_has_system(),
    }
}

/// The version on the installation medium, if it carries one.
fn medium_version() -> Option<String> {
    if !medium_has_system() {
        return None;
    }
    let mount = Mount::medium().ok()?;
    newest_version(&mount.0.join(MEDIUM_DIR)).ok().flatten()
}

fn medium_has_system() -> bool {
    // In Recovery there is usually no installation medium: do not wait for one.
    if boot::in_recovery() && !Path::new("/dev/disk/by-label").join(MEDIUM_LABEL).exists() {
        return false;
    }
    Mount::medium()
        .map(|m| m.0.join(MEDIUM_DIR).join("SHA256SUMS").exists())
        .unwrap_or(false)
}

/// Install, following the plan. Returns the message for the end.
fn install(
    a: &Args,
    disk: &Disk,
    plan: &Plan,
    layout: &plan::Layout,
    progress: &mut Progress,
) -> Result<String> {
    // 1. The files to install, checked against their manifest: from a
    //    directory (the full ISO's `xeeonos/`), or downloaded (the network
    //    ISO, or --from a web directory or registry).
    let download = std::env::temp_dir().join(format!("xctl-install-{}", std::process::id()));
    let _cleanup = Cleanup(&download);
    let (dir, _mount) = match a.from.as_deref().map(Source::parse) {
        Some(Source::Dir(d)) => (d, None),
        Some(source) => {
            progress.step("download", "Downloading XeeonOS (about 2 GB)...");
            fetch_system(&source, &download, &a.keyrings, progress)?;
            (download.clone(), None)
        }
        None if !medium_has_system() && boot::in_recovery() => {
            // In Recovery: the newest version of the channel this system follows.
            progress.step("download", "Downloading XeeonOS (about 2 GB)...");
            fetch_system(&channel_source()?, &download, &a.keyrings, progress)?;
            (download.clone(), None)
        }
        None => {
            let mount = Mount::medium()?;
            let on_medium = mount.0.join(MEDIUM_DIR);
            if on_medium.join("SHA256SUMS").exists() {
                (on_medium, Some(mount))
            } else {
                progress.step("download", "Downloading XeeonOS (about 2 GB)...");
                fetch_system(&channel_source()?, &download, &a.keyrings, progress)?;
                (download.clone(), Some(mount))
            }
        }
    };
    let payload = find_payload(&dir)?;
    progress.step(
        "verify",
        &format!("Checking the files of XeeonOS {}...", payload.version),
    );
    check_hashes(&dir).map_err(|_| err("the installation files are damaged"))?;

    // 2. Partitions.
    progress.step(
        "partitions",
        &format!("Creating the partitions on {}...", disk.path),
    );
    // (The ESP may just have been mounted to measure it: let udev finish.)
    let _ = run("udevadm", &["settle"]);
    let (esp, kernels_part) = match plan.mode {
        Mode::Whole => {
            repart_whole_disk(&disk.path, &payload)?;
            run("udevadm", &["settle"])?;
            (partition_of_type(&disk.path, ESP_TYPE)?, None)
        }
        Mode::Free => {
            append_partitions(&disk.path, &payload, layout.new_boot)?;
            run("udevadm", &["settle"])?;
            let boot = match layout.new_boot {
                NewBoot::Xbootldr => Some(partition_of_type(&disk.path, XBOOTLDR_TYPE)?),
                _ => None,
            };
            (partition_of_type(&disk.path, ESP_TYPE)?, boot)
        }
        Mode::Manual => {
            let made = apply::apply(disk, plan, layout, &payload, progress)?;
            run("udevadm", &["settle"])?;
            (made.esp, made.boot)
        }
    };

    // 3. /usr and its verity hash tree.
    progress.step("write", "Writing the system...");
    let total = size_of(&payload.verity) + size_of(&payload.usr);
    let mut done = 0;
    for (file, uuid) in [
        (&payload.verity, &payload.verity_uuid),
        (&payload.usr, &payload.usr_uuid),
    ] {
        write_partition(file, &by_partuuid(uuid), &mut |n| {
            progress.percent(((done + n) * 100 / total.max(1)) as u32);
        })?;
        done += size_of(file);
    }

    // 4. Boot loader and kernel.
    progress.step("boot", "Installing the boot loader...");
    let esp_dir = Mounted::new(&esp, "xctl-install-esp")?;
    let boot_dir = match &kernels_part {
        Some(dev) => Some(Mounted::new(dev, "xctl-install-boot")?),
        None => None,
    };
    let kernels = boot_dir.as_ref().map(Mounted::path);
    install_boot(esp_dir.path(), kernels, &payload)?;
    {
        let usr = Mounted::read_only(
            &by_partuuid(&payload.usr_uuid).to_string_lossy(),
            "xctl-install-usr",
        )?;
        install_secure_boot(esp_dir.path(), usr.path())?;
    }
    let kernels_dir = kernels.unwrap_or(esp_dir.path());
    if plan.encrypt {
        // The first-boot setup asks for the disk password (the data
        // partition does not exist yet: it is created at the first start).
        let flag = kernels_dir.join(crate::setup::ENCRYPT_FLAG);
        fs::create_dir_all(flag.parent().unwrap_or(Path::new("/")))?;
        fs::write(&flag, "")?;
    }
    if plan.language.is_some() || plan.keyboard.is_some() {
        let file = kernels_dir.join(LOCALE_FILE);
        fs::create_dir_all(file.parent().unwrap_or(Path::new("/")))?;
        let mut text = String::new();
        if let Some(l) = &plan.language {
            text.push_str(&format!("language={l}\n"));
        }
        if let Some(k) = &plan.keyboard {
            text.push_str(&format!("keyboard={k}\n"));
        }
        fs::write(&file, text)?;
    }
    progress.percent(100);
    drop(boot_dir);
    drop(esp_dir);

    Ok(format!(
        "XeeonOS {} is installed on {}. Remove the installation medium and restart.",
        payload.version, disk.path
    ))
}

/// The checks, in a window: errors stop the installation, warnings are
/// shown and the person decides. Returns whether to go on.
fn show_checks() -> Result<bool> {
    let list = checks::run();
    let errors: Vec<_> = list
        .iter()
        .filter(|c| c.level == checks::Level::Error)
        .collect();
    let warnings: Vec<_> = list
        .iter()
        .filter(|c| c.level == checks::Level::Warning)
        .collect();
    if !errors.is_empty() {
        let text: Vec<String> = errors
            .iter()
            .map(|c| format!("{}: {}", c.title, c.text))
            .collect();
        ui::message("XeeonOS cannot be installed here", &text.join("\n\n"))?;
        return Ok(false);
    }
    if warnings.is_empty() {
        return Ok(true);
    }
    let text: Vec<String> = warnings
        .iter()
        .map(|c| format!("- {}: {}", c.title, c.text))
        .collect();
    ui::yes_no(
        "Before installing",
        &format!("{}\n\nInstall anyway?", text.join("\n")),
        false,
    )
}

fn size_of(file: &Path) -> u64 {
    fs::metadata(file).map(|m| m.len()).unwrap_or(0)
}

/// Free bytes in an existing EFI System Partition (mounted read-only).
pub fn esp_free(esp: &str) -> Result<u64> {
    let mnt = TempDir::new("xctl-install-esp-check")?;
    run("mount", &["-o", "ro", esp, &mnt.0.to_string_lossy()])?;
    let df = output(
        "df",
        &["--output=avail", "--block-size=1", &mnt.0.to_string_lossy()],
    );
    let _ = run("umount", &[&mnt.0.to_string_lossy()]);
    df?.lines()
        .nth(1)
        .and_then(|l| l.trim().parse().ok())
        .ok_or_else(|| err(format!("cannot read the free space of {esp}")))
}

/// Where the network ISO downloads the system: the registry tag of the
/// channel it was built for (testing, stable).
fn channel_source() -> Result<Source> {
    let channel = crate::channel::current()?.ok_or_else(|| {
        err("this installation medium carries no system and follows no channel; use --from <source>")
    })?;
    let tag = crate::channel::resolve(&channel)?;
    Ok(Source::Oci(format!("{}:{tag}", config::REGISTRY)))
}

/// Download the system to install into `dir`: the signed manifest (its
/// signature checked), then only the files that are installed (kernel, /usr,
/// verity), not the extensions or the package list. They stay in memory
/// (the live system runs from RAM) until the installation is done.
fn fetch_system(
    source: &Source,
    dir: &Path,
    keyrings: &[PathBuf],
    progress: &mut Progress,
) -> Result<()> {
    let _ = fs::remove_dir_all(dir);
    fs::create_dir_all(dir)?;
    // The questions about the network and the download's own progress line
    // draw on the screen: the progress bar steps aside meanwhile.
    progress.pause();
    wait_for_network()?;
    fetch_manifest(source, dir, keyrings)?;
    let names = manifest_files(&fs::read_to_string(dir.join("SHA256SUMS"))?)?;
    let wanted = files_to_install(&names)?;
    fetch_files(source, dir, &wanted)
}

/// Of the files of an update, those that are installed: the kernel, /usr
/// and its verity hash tree of the newest version.
fn files_to_install(names: &[String]) -> Result<Vec<String>> {
    let version = versions_in(names)
        .into_iter()
        .max_by(|a, b| crate::version::compare(a, b))
        .ok_or_else(|| err("the source contains no XeeonOS version"))?;
    let kernel = format!("xeeonos_{version}.efi");
    let usr = format!("xeeonos_{version}.usr-");
    Ok(names
        .iter()
        .filter(|n| **n == kernel || (n.starts_with(&usr) && n.ends_with(".raw.zst")))
        .cloned()
        .collect())
}

/// The download needs the network. Interactively, until there is a
/// connection, offer the network settings (Wi-Fi needs a password); without
/// a terminal, give it a minute and let the download report the error.
fn wait_for_network() -> Result<()> {
    let online = |seconds: &str| {
        Command::new("nm-online")
            .args(["--quiet", "--timeout", seconds])
            .status()
            .is_ok_and(|s| s.success())
    };
    if !ui::interactive() {
        online("60");
        return Ok(());
    }
    ui::working("Installing XeeonOS", "Connecting to the network...");
    while !online("15") {
        let set_up = ui::yes_no(
            "Network",
            "This installation medium downloads XeeonOS (about 2 GB): it needs a \
             connection to the Internet, and there is none.\n\nSet up the network now?",
            false,
        )?;
        if !set_up {
            return Err(err("no network; nothing was changed"));
        }
        crate::network::screen()?;
    }
    Ok(())
}

/// Find the kernel, /usr and verity files of the (single) version in `dir`.
fn find_payload(dir: &Path) -> Result<Payload> {
    let version = newest_version(dir)
        .map_err(|e| err(format!("cannot read {}: {e}", dir.display())))?
        .ok_or_else(|| err(format!("no XeeonOS version in {}", dir.display())))?;
    let mut usr = None;
    let mut verity = None;
    for entry in fs::read_dir(dir)? {
        let name = entry?.file_name().to_string_lossy().into_owned();
        // xeeonos_<v>.usr-x86-64[-verity].<uuid>.raw.zst
        let Some(rest) = name.strip_prefix(&format!("xeeonos_{version}.")) else {
            continue;
        };
        let Some(rest) = rest.strip_suffix(".raw.zst") else {
            continue;
        };
        match rest.split_once('.') {
            Some(("usr-x86-64", uuid)) => usr = Some((dir.join(&name), uuid.to_string())),
            Some(("usr-x86-64-verity", uuid)) => verity = Some((dir.join(&name), uuid.to_string())),
            _ => {}
        }
    }
    let missing = |what: &str| err(format!("the {what} of XeeonOS {version} is missing"));
    let (usr, usr_uuid) = usr.ok_or_else(|| missing("/usr partition"))?;
    let (verity, verity_uuid) = verity.ok_or_else(|| missing("verity partition"))?;
    Ok(Payload {
        uki: dir.join(format!("xeeonos_{version}.efi")),
        version,
        usr,
        usr_uuid: dashed_uuid(&usr_uuid)?,
        verity,
        verity_uuid: dashed_uuid(&verity_uuid)?,
    })
}

/// `7581d84d0bdc1119dfef227c25b31ee9` -> `7581d84d-0bdc-1119-dfef-227c25b31ee9`
fn dashed_uuid(hex: &str) -> Result<String> {
    if hex.len() != 32 || !hex.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err(err(format!("not a partition UUID: {hex}")));
    }
    let h = hex.to_ascii_lowercase();
    Ok(format!(
        "{}-{}-{}-{}-{}",
        &h[0..8],
        &h[8..12],
        &h[12..16],
        &h[16..20],
        &h[20..32]
    ))
}

fn by_partuuid(uuid: &str) -> PathBuf {
    Path::new("/dev/disk/by-partuuid").join(uuid)
}

/// The whole disk: a new partition table, made by systemd-repart.
fn repart_whole_disk(disk: &str, payload: &Payload) -> Result<()> {
    let defs = TempDir::new("xctl-install-repart")?;
    write_definitions(&defs.0, payload, NewBoot::Esp)?;
    // SYSTEMD_LOG_TARGET=console: its messages on the screen, also when the
    // installer runs as a service (tests), not only in the journal.
    let status = util::log_output(Command::new("systemd-repart").args([
        "--empty=force",
        "--dry-run=no",
        &format!("--definitions={}", defs.0.display()),
        disk,
    ]))
    .env("SYSTEMD_LOG_TARGET", "console")
    .status()
    .map_err(|e| err(format!("cannot run systemd-repart: {e}")))?;
    if status.success() {
        Ok(())
    } else {
        Err(err(format!(
            "creating the partitions on {disk} failed (see the messages above)"
        )))
    }
}

/// Next to another system: the new partitions go into the free space with
/// `sfdisk --append`, which never touches the existing ones. (systemd-repart
/// refuses to place new partitions after partitions it does not manage.)
fn append_partitions(disk: &str, p: &Payload, boot: NewBoot) -> Result<()> {
    use disks::USR_VERITY_TYPE;
    let v = &p.version;
    let mut script = String::new();
    match boot {
        NewBoot::Esp => script.push_str(&format!("size=1GiB, type={ESP_TYPE}, name=\"ESP\"\n")),
        NewBoot::Xbootldr => script.push_str(&format!(
            "size=1GiB, type={XBOOTLDR_TYPE}, name=\"XBOOTLDR\"\n"
        )),
        NewBoot::None => {}
    }
    script.push_str(&format!(
        "size=128MiB, type={USR_VERITY_TYPE}, uuid={}, name=\"xeeonos_{v}\"\n",
        p.verity_uuid
    ));
    script.push_str(&format!(
        "size=8GiB, type={}, uuid={}, name=\"xeeonos_{v}\"\n",
        config::USR_PARTITION_TYPE,
        p.usr_uuid
    ));
    let mut child = util::log_output(Command::new("sfdisk").args(["--append", "--quiet", disk]))
        .stdin(Stdio::piped())
        .spawn()
        .map_err(|e| err(format!("cannot run sfdisk: {e}")))?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin.write_all(script.as_bytes())?;
    }
    if !child.wait()?.success() {
        return Err(err(format!("creating the partitions on {disk} failed")));
    }
    run("udevadm", &["settle"])?;
    // The new boot partition needs a file system (FAT, as the ESP).
    let (kind, label) = match boot {
        NewBoot::Esp => (ESP_TYPE, "ESP"),
        NewBoot::Xbootldr => (XBOOTLDR_TYPE, "XBOOTLDR"),
        NewBoot::None => return Ok(()),
    };
    let part = partition_of_type(disk, kind)?;
    run("mkfs.vfat", &["-F", "32", "-n", label, &part])
}

/// The systemd-repart definitions: the same ESP and slot A as the disk image
/// (see mkosi.conf.d/system/mkosi.extra/usr/lib/repart.d/). The partition
/// UUIDs must be the ones in the file names: the kernel finds its /usr by
/// them (they are derived from the verity root hash).
fn write_definitions(dir: &Path, p: &Payload, boot: NewBoot) -> Result<()> {
    let v = &p.version;
    let boot_file = match boot {
        NewBoot::Esp => Some((
            "00-esp.conf",
            "[Partition]\nType=esp\nFormat=vfat\nSizeMinBytes=1G\nSizeMaxBytes=1G\n".to_string(),
        )),
        NewBoot::Xbootldr => Some((
            "01-xbootldr.conf",
            "[Partition]\nType=xbootldr\nFormat=vfat\nSizeMinBytes=1G\nSizeMaxBytes=1G\n"
                .to_string(),
        )),
        NewBoot::None => None,
    };
    let files = [
        (
            "10-usr-verity.conf",
            format!(
                "[Partition]\nType=usr-verity\nLabel=xeeonos_{v}\nUUID={}\nSizeMinBytes=128M\nSizeMaxBytes=128M\n",
                p.verity_uuid
            ),
        ),
        (
            "11-usr.conf",
            format!(
                "[Partition]\nType=usr\nLabel=xeeonos_{v}\nUUID={}\nSizeMinBytes=8G\nSizeMaxBytes=8G\n",
                p.usr_uuid
            ),
        ),
    ];
    for (name, content) in boot_file.into_iter().chain(files) {
        fs::write(dir.join(name), content)?;
    }
    Ok(())
}

/// Decompress a `.raw.zst` file onto a partition. `on_progress` is told
/// how many compressed bytes zstd has read so far.
fn write_partition(file: &Path, device: &Path, on_progress: &mut dyn FnMut(u64)) -> Result<()> {
    let target = fs::OpenOptions::new()
        .write(true)
        .open(device)
        .map_err(|e| err(format!("cannot open {}: {e}", device.display())))?;
    // `Stdio::from(file)`: zstd writes straight into the partition; the
    // compressed file goes in through its standard input, so its progress
    // can be followed.
    let mut child =
        util::log_errors(Command::new("zstd").args(["--decompress", "--stdout", "--quiet"]))
            .stdin(Stdio::piped())
            .stdout(Stdio::from(target))
            .spawn()
            .map_err(|e| err(format!("cannot run zstd: {e}")))?;
    let mut input = fs::File::open(file)?;
    let fed = (|| -> std::io::Result<()> {
        let mut stdin = child.stdin.take().ok_or(std::io::ErrorKind::BrokenPipe)?;
        let mut buf = vec![0u8; 4 * 1024 * 1024];
        let mut done = 0u64;
        loop {
            let n = input.read(&mut buf)?;
            if n == 0 {
                return Ok(());
            }
            stdin.write_all(&buf[..n])?;
            done += n as u64;
            on_progress(done);
        }
    })();
    let status = child.wait()?;
    if fed.is_err() || !status.success() {
        return Err(err(format!("writing {} failed", device.display())));
    }
    // Make sure everything reached the disk.
    fs::File::open(device)?.sync_all()?;
    Ok(())
}

/// The first partition of GPT type `kind` on `disk` (the ESP or the boot
/// partition, just created or already there).
fn partition_of_type(disk: &str, kind: &str) -> Result<String> {
    let json = output("sfdisk", &["--json", disk]).unwrap_or_default();
    let (_, _, parts) = disks::parse_sfdisk(&json);
    parts
        .into_iter()
        .find(|p| p.ptype.eq_ignore_ascii_case(kind))
        .map(|p| p.node)
        .ok_or_else(|| err(format!("no partition of type {kind} found on {disk}")))
}

/// systemd-boot (also as the fallback loader EFI/BOOT/BOOTX64.EFI, so the
/// disk starts even without a firmware boot entry) and the kernel, into the
/// boot partition if there is one, else into the ESP. systemd-boot also
/// shows the other systems it finds (e.g. Windows).
fn install_boot(esp: &Path, boot: Option<&Path>, p: &Payload) -> Result<()> {
    let mut args = vec![
        "install".to_string(),
        format!("--esp-path={}", esp.display()),
    ];
    if let Some(b) = boot {
        args.push(format!("--boot-path={}", b.display()));
    }
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    run("bootctl", &args)?;
    let linux = boot.unwrap_or(esp).join("EFI/Linux");
    fs::create_dir_all(&linux)?;
    fs::copy(&p.uki, linux.join(format!("xeeonos_{}.efi", p.version)))?;
    fs::File::open(&linux)?.sync_all()?;
    Ok(())
}

/// The boot menu and Secure Boot (docs/boot-menu.md, docs/secure-boot.md).
/// loader.conf is written by XeeonOS (`bootmenu`), not left as bootctl's
/// default (which hides the menu). A signed version carries, in its /usr
/// (`usr`, mounted), systemd-boot signed with the same key and the keys to
/// enroll: the signed systemd-boot goes in place of the copies bootctl
/// installed, and the keys in loader/keys/auto, where systemd-boot finds
/// them when the firmware is in Setup Mode, with `secure-boot-enroll force`
/// in loader.conf: with the firmware in Setup Mode the keys go in by
/// themselves at the first start and Secure Boot is on, with no menu to
/// find; otherwise nothing happens. (An unsigned version has neither.)
/// Once Secure Boot is on, `xctl boot-menu --sync` removes keys and line.
fn install_secure_boot(esp: &Path, usr: &Path) -> Result<()> {
    let signed = usr.join("lib/systemd/boot/efi/systemd-bootx64.efi.signed");
    let keys = usr.join("share/xeeonos/secureboot");
    let keys = (signed.exists() && keys.join("db.auth").exists()).then_some(keys);
    if keys.is_some() {
        let signed_data = fs::read(&signed)?;
        // What bootctl copied: this system's systemd-boot, signed or not.
        let local = Path::new("/usr/lib/systemd/boot/efi/systemd-bootx64.efi");
        let installed: Vec<Vec<u8>> = [local.to_path_buf(), local.with_extension("efi.signed")]
            .iter()
            .filter_map(|p| fs::read(p).ok())
            .collect();
        for dest in ["EFI/systemd/systemd-bootx64.efi", "EFI/BOOT/BOOTX64.EFI"] {
            let dest = esp.join(dest);
            // Only systemd-boot is replaced (the fallback path may hold
            // another system's boot loader).
            if fs::read(&dest).is_ok_and(|d| installed.contains(&d)) {
                fs::write(&dest, &signed_data)?;
            }
        }
    }
    let menu = bootmenu::default_menu(esp);
    bootmenu::write(esp, menu, keys.as_deref(), false)?;
    Ok(())
}

/// A temporary directory, removed when dropped.
struct TempDir(PathBuf);

impl TempDir {
    fn new(name: &str) -> Result<TempDir> {
        let path = std::env::temp_dir().join(format!("{name}.{}", std::process::id()));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path)?;
        Ok(TempDir(path))
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// A partition mounted on a temporary directory while this value lives.
/// (Unmounted first, then the directory is removed.)
struct Mounted(TempDir);

impl Mounted {
    fn new(device: &str, name: &str) -> Result<Mounted> {
        let dir = TempDir::new(name)?;
        run("mount", &[device, &dir.0.to_string_lossy()])?;
        Ok(Mounted(dir))
    }

    /// Read-only (e.g. the /usr partition just written, before verity).
    fn read_only(device: &str, name: &str) -> Result<Mounted> {
        let dir = TempDir::new(name)?;
        run("mount", &["-o", "ro", device, &dir.0.to_string_lossy()])?;
        Ok(Mounted(dir))
    }

    fn path(&self) -> &Path {
        &self.0.0
    }
}

impl Drop for Mounted {
    fn drop(&mut self) {
        let _ = run("umount", &[&self.path().to_string_lossy()]);
    }
}

/// The installer runs only from the live ISO or from Recovery, never on a
/// running installed system (it would erase the disk it is running from).
fn installer_allowed() -> bool {
    Path::new(config::LIVE_MARKER).exists() || boot::in_recovery()
}

/// The live medium, mounted read-only for as long as this value lives.
struct Mount(PathBuf);

impl Mount {
    fn medium() -> Result<Mount> {
        let dev = Path::new("/dev/disk/by-label").join(MEDIUM_LABEL);
        // Early in the boot, udev may not have named the disks yet: wait
        // for it, and give a slow drive (USB, DVD) up to 30 seconds.
        let _ = run("udevadm", &["settle", "--timeout=30"]);
        for _ in 0..30 {
            if dev.exists() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_secs(1));
        }
        if !dev.exists() {
            return Err(err(
                "the XeeonOS installation medium was not found; use --from <directory>",
            ));
        }
        let dir = PathBuf::from("/run/xctl-medium");
        fs::create_dir_all(&dir)?;
        run(
            "mount",
            &["-o", "ro", &dev.to_string_lossy(), &dir.to_string_lossy()],
        )?;
        Ok(Mount(dir))
    }
}

impl Drop for Mount {
    fn drop(&mut self) {
        let _ = run("umount", &[&self.0.to_string_lossy()]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn installed_files() {
        let names: Vec<String> = [
            "SHA256SUMS",
            "ci-hello.conf",
            "xeeonos_26.11-testing.9.build.txt",
            "xeeonos_26.11-testing.9.ci-hello.xext",
            "xeeonos_26.11-testing.9.efi",
            "xeeonos_26.11-testing.9.pkgdb.tar.zst",
            "xeeonos_26.11-testing.9.usr-x86-64-verity.3cbb.raw.zst",
            "xeeonos_26.11-testing.9.usr-x86-64.d699.raw.zst",
        ]
        .map(String::from)
        .to_vec();
        assert_eq!(
            files_to_install(&names).unwrap(),
            [
                "xeeonos_26.11-testing.9.efi",
                "xeeonos_26.11-testing.9.usr-x86-64-verity.3cbb.raw.zst",
                "xeeonos_26.11-testing.9.usr-x86-64.d699.raw.zst",
            ]
        );
        assert!(files_to_install(&["SHA256SUMS".to_string()]).is_err());
    }

    #[test]
    fn uuid() {
        assert_eq!(
            dashed_uuid("7581d84d0bdc1119dfef227c25b31ee9").unwrap(),
            "7581d84d-0bdc-1119-dfef-227c25b31ee9"
        );
        assert!(dashed_uuid("xyz").is_err());
    }

    #[test]
    fn payload() {
        let dir = std::env::temp_dir().join(format!("xctl-test-payload.{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        for name in [
            "xeeonos_1.0.0.efi",
            "xeeonos_1.0.0.usr-x86-64.7581d84d0bdc1119dfef227c25b31ee9.raw.zst",
            "xeeonos_1.0.0.usr-x86-64-verity.41e02eb07aa378f6e8b066d00c62e820.raw.zst",
            "SHA256SUMS",
        ] {
            fs::write(dir.join(name), "").unwrap();
        }
        let p = find_payload(&dir).unwrap();
        assert_eq!(p.version, "1.0.0");
        assert_eq!(p.usr_uuid, "7581d84d-0bdc-1119-dfef-227c25b31ee9");
        assert_eq!(p.verity_uuid, "41e02eb0-7aa3-78f6-e8b0-66d00c62e820");
        fs::remove_dir_all(&dir).unwrap();
    }
}
