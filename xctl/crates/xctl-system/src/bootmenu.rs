//! `xctl boot-menu`: the boot menu of systemd-boot (docs/boot-menu.md).
//!
//! loader/loader.conf on the EFI System Partition belongs to XeeonOS: the
//! installer writes it, and at every start (xeeonos-boot-menu.service,
//! `xctl boot-menu --sync`) it is written again if it is not what it should
//! be. So every computer has the same boot menu, whatever was there before
//! (bootctl's default file hides the menu: timeout 0).
//!
//! What it holds:
//! - `timeout`: the menu is shown for 2 seconds (or what was chosen with
//!   `xctl boot-menu <seconds>`, kept in /etc/xeeonos/boot-menu), or hidden
//!   (`menu-hidden`: a key held at power on shows it, where the firmware
//!   passes keys in time);
//! - `editor no`: the kernel command line cannot be changed from the menu;
//! - `secure-boot-enroll force`, only while the XeeonOS keys still have to
//!   go into the firmware (docs/secure-boot.md). Once Secure Boot is on, the
//!   line and the keys in loader/keys/auto are removed; if it is off again
//!   (keys cleared in the firmware), they are put back.
//!
//! No `default` line: systemd-boot starts the newest version that is not
//! marked as bad (automatic rollback, docs/rollback.md).

use std::fs;
use std::path::{Path, PathBuf};

use crate::config;
use crate::secureboot;
use crate::util::{Result, err, need_root, output_opt, run};

/// The choice of `xctl boot-menu` (absent: the default).
pub const CHOICE: &str = "/etc/xeeonos/boot-menu";
/// Seconds the menu is shown when nothing was chosen.
pub const DEFAULT_SECONDS: u32 = 2;
const MAX_SECONDS: u32 = 30;
/// systemd-boot keeps a timeout changed from the menu (keys +, -, t) in
/// this EFI variable, and it wins over loader.conf: it is removed.
const TIMEOUT_VAR: &str =
    "/sys/firmware/efi/efivars/LoaderConfigTimeout-4a67b082-0a4c-41cf-b6c7-440b29bb8c4f";
const KEY_FILES: [&str; 3] = ["PK.auth", "KEK.auth", "db.auth"];

/// How the menu is shown.
#[derive(Debug, PartialEq, Clone, Copy)]
pub enum Menu {
    Seconds(u32),
    Hidden,
}

impl Menu {
    fn parse(s: &str) -> Option<Menu> {
        match s.trim() {
            "hidden" => Some(Menu::Hidden),
            n => match n.parse::<u32>() {
                Ok(n) if (1..=MAX_SECONDS).contains(&n) => Some(Menu::Seconds(n)),
                _ => None,
            },
        }
    }

    fn word(self) -> String {
        match self {
            Menu::Seconds(n) => n.to_string(),
            Menu::Hidden => "hidden".into(),
        }
    }

    fn describe(self) -> String {
        match self {
            Menu::Seconds(1) => "shown for 1 second".into(),
            Menu::Seconds(n) => format!("shown for {n} seconds"),
            Menu::Hidden => "hidden (hold a key at power on to show it)".into(),
        }
    }
}

/// The choice saved in /etc/xeeonos/boot-menu (the default if none, or
/// if the file holds something else).
pub fn choice() -> Menu {
    fs::read_to_string(CHOICE)
        .ok()
        .and_then(|s| Menu::parse(&s))
        .unwrap_or(Menu::Seconds(DEFAULT_SECONDS))
}

/// The text of loader.conf.
pub fn loader_conf(menu: Menu, enroll: bool) -> String {
    let timeout = match menu {
        Menu::Seconds(n) => n.to_string(),
        Menu::Hidden => "menu-hidden".into(),
    };
    let mut conf = format!(
        "# XeeonOS boot menu. Written by xctl: change it with `sudo xctl boot-menu`\n\
         # (changes made here are undone at the next start).\n\
         timeout {timeout}\n\
         editor no\n"
    );
    if enroll {
        conf.push_str("secure-boot-enroll force\n");
    }
    conf
}

/// Write loader.conf and the keys to enroll on the EFI System Partition
/// `esp`, if they are not as they should be. `keys`: the XeeonOS keys of
/// this version (None: unsigned build); `enrolled`: Secure Boot is on.
/// Returns true if something changed.
pub fn write(esp: &Path, menu: Menu, keys: Option<&Path>, enrolled: bool) -> Result<bool> {
    let enroll = keys.is_some() && !enrolled;
    let mut changed = false;

    let auto = esp.join("loader/keys/auto");
    if let (true, Some(keys)) = (enroll, keys) {
        for name in KEY_FILES {
            let want = fs::read(keys.join(name))?;
            if fs::read(auto.join(name)).ok().as_ref() != Some(&want) {
                fs::create_dir_all(&auto)?;
                fs::write(auto.join(name), &want)?;
                changed = true;
            }
        }
    } else if enrolled && auto.exists() {
        fs::remove_dir_all(&auto)?;
        changed = true;
    }
    if changed {
        fs::File::open(esp.join("loader"))?.sync_all()?;
    }

    let path = esp.join("loader/loader.conf");
    let want = loader_conf(menu, enroll);
    if fs::read_to_string(&path).ok().as_deref() != Some(want.as_str()) {
        fs::create_dir_all(esp.join("loader"))?;
        // The ESP is FAT: write a new file, then replace the old one.
        let tmp = esp.join("loader/loader.conf.new");
        fs::write(&tmp, &want)?;
        fs::File::open(&tmp)?.sync_all()?;
        fs::rename(&tmp, &path)?;
        fs::File::open(esp.join("loader"))?.sync_all()?;
        changed = true;
    }
    Ok(changed)
}

/// The EFI System Partition of the running system (where loader.conf is,
/// also when the kernels are on a separate boot partition).
fn esp() -> Option<PathBuf> {
    output_opt("bootctl", &["--print-esp-path"])
        .filter(|p| !p.is_empty())
        .map(PathBuf::from)
}

/// Bring the ESP of the running system in line with the choice.
fn sync() -> Result<bool> {
    let esp = esp().ok_or_else(|| err("cannot find the EFI System Partition"))?;
    let keys = Path::new(secureboot::KEYS);
    let keys = keys.join("db.auth").exists().then_some(keys);
    let enrolled = secureboot::state() == secureboot::State::On;
    let mut changed = write(&esp, choice(), keys, enrolled)?;
    if Path::new(TIMEOUT_VAR).exists() {
        run("bootctl", &["set-timeout", ""])?;
        changed = true;
    }
    Ok(changed)
}

/// `xctl boot-menu`
pub fn run_boot_menu(args: &[String]) -> Result<()> {
    let words: Vec<&str> = args.iter().map(String::as_str).collect();
    match words.as_slice() {
        [] | ["status"] => {
            println!("Boot menu: {}", choice().describe());
            println!("Change it with: sudo xctl boot-menu <seconds (1-{MAX_SECONDS})>|hidden");
            Ok(())
        }
        // At every start (xeeonos-boot-menu.service). Not on the live
        // system, whose boot partition is the installation medium.
        ["--sync"] => {
            need_root("boot-menu --sync")?;
            if Path::new(config::LIVE_MARKER).exists() {
                return Ok(());
            }
            if sync()? {
                println!("Boot menu: loader.conf written ({})", choice().describe());
            }
            Ok(())
        }
        [value] => {
            let menu = match *value {
                "default" => Menu::Seconds(DEFAULT_SECONDS),
                v => Menu::parse(v).ok_or_else(|| {
                    err(format!(
                        "'{v}': give a number of seconds from 1 to {MAX_SECONDS}, \
                         or 'hidden' (or 'default': {DEFAULT_SECONDS} seconds)"
                    ))
                })?,
            };
            need_root("boot-menu")?;
            if menu == Menu::Seconds(DEFAULT_SECONDS) {
                if Path::new(CHOICE).exists() {
                    fs::remove_file(CHOICE)?;
                }
            } else {
                fs::create_dir_all(Path::new(CHOICE).parent().unwrap_or(Path::new("/")))?;
                fs::write(CHOICE, format!("{}\n", menu.word()))?;
            }
            sync()?;
            println!("Boot menu: {}", menu.describe());
            Ok(())
        }
        _ => Err(err("usage: xctl boot-menu [<seconds>|hidden|default]")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse() {
        assert_eq!(Menu::parse("2\n"), Some(Menu::Seconds(2)));
        assert_eq!(Menu::parse("hidden"), Some(Menu::Hidden));
        assert_eq!(Menu::parse("0"), None);
        assert_eq!(Menu::parse("31"), None);
        assert_eq!(Menu::parse("x"), None);
    }

    #[test]
    fn conf() {
        assert_eq!(
            loader_conf(Menu::Seconds(2), true),
            "# XeeonOS boot menu. Written by xctl: change it with `sudo xctl boot-menu`\n\
             # (changes made here are undone at the next start).\n\
             timeout 2\neditor no\nsecure-boot-enroll force\n"
        );
        assert!(loader_conf(Menu::Hidden, false).contains("timeout menu-hidden\neditor no\n"));
        assert!(!loader_conf(Menu::Hidden, false).contains("enroll"));
    }

    #[test]
    fn write_esp() {
        let dir = std::env::temp_dir().join(format!("xctl-bootmenu-{}", std::process::id()));
        let esp = dir.join("esp");
        let keys = dir.join("keys");
        fs::create_dir_all(esp.join("loader")).unwrap();
        fs::create_dir_all(&keys).unwrap();
        for k in KEY_FILES {
            fs::write(keys.join(k), k).unwrap();
        }
        // bootctl's default file.
        fs::write(esp.join("loader/loader.conf"), "#timeout 3\n").unwrap();

        // Keys not enrolled yet: keys copied, enroll line.
        assert!(write(&esp, Menu::Seconds(2), Some(&keys), false).unwrap());
        let conf = fs::read_to_string(esp.join("loader/loader.conf")).unwrap();
        assert!(conf.contains("timeout 2\n") && conf.contains("secure-boot-enroll force"));
        assert_eq!(
            fs::read(esp.join("loader/keys/auto/db.auth")).unwrap(),
            b"db.auth"
        );
        // Nothing to do the second time.
        assert!(!write(&esp, Menu::Seconds(2), Some(&keys), false).unwrap());

        // Enrolled: keys and line removed.
        assert!(write(&esp, Menu::Hidden, Some(&keys), true).unwrap());
        let conf = fs::read_to_string(esp.join("loader/loader.conf")).unwrap();
        assert!(conf.contains("timeout menu-hidden") && !conf.contains("enroll"));
        assert!(!esp.join("loader/keys/auto").exists());

        // Unsigned build: no keys, no line.
        assert!(write(&esp, Menu::Seconds(5), None, false).unwrap());
        assert!(!esp.join("loader/keys/auto").exists());
        fs::remove_dir_all(&dir).unwrap();
    }
}
