//! `xctl graphics-wait`: wait, at start, until the graphics cards have their
//! drivers (xeeonos-graphics.service, before the login screen, the
//! first-boot setup, Recovery and the installer of the live ISO).
//!
//! The kernel starts on the firmware's screen (simpledrm); the real driver
//! of a graphics card (amdgpu, i915, xe, nouveau...) loads a few seconds
//! later, and takes the screen over from simpledrm. A graphical program
//! started on simpledrm before that (GDM, mutter) loses its screen: a frozen
//! picture, or the text version of the installer. So the graphical programs
//! wait for this command, which ends when every graphics card (a PCI device
//! of class "display"):
//! - has its driver and the driver's screen (a DRM card), or
//! - will get no driver: none matches it, or the one that matches is loaded
//!   and did not take it (a card it does not support);
//!
//! or after a time limit (a driver that hangs). Without a card, or with
//! `nomodeset`, it ends at once: simpledrm is the screen.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use crate::util::{Result, err};

/// The longest wait, in seconds (`--timeout` changes it).
const TIMEOUT: u64 = 30;

/// What a graphics card is waiting for.
#[derive(Debug, PartialEq)]
pub enum Card {
    /// Its driver and screen are there.
    Ready { driver: String, drm: String },
    /// No driver will take it (simpledrm stays the screen).
    NoDriver,
    /// Its driver is loading (or about to): wait.
    Waiting(String),
}

/// One graphics card (PCI address) and its state.
#[derive(Debug, PartialEq)]
pub struct Found {
    pub address: String,
    pub card: Card,
}

pub fn run_graphics_wait(args: &[String]) -> Result<()> {
    let mut timeout = TIMEOUT;
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--timeout" => {
                timeout = it
                    .next()
                    .and_then(|v| v.parse().ok())
                    .ok_or_else(|| err("--timeout needs a number of seconds"))?
            }
            other => return Err(err(format!("unknown option for graphics-wait: {other}"))),
        }
    }
    let start = Instant::now();
    // The devices found at start (udev's "coldplug"): their drivers are
    // loaded by udev, and settle returns when it has handled them all (a
    // driver's module is initialized when modprobe returns).
    let _ = Command::new("udevadm")
        .args(["settle", &format!("--timeout={timeout}")])
        .status();
    let sys = Path::new("/sys");
    let limit = Duration::from_secs(timeout);
    let cards = loop {
        let cards = scan(sys, &modules_for);
        let waiting = cards.iter().any(|c| matches!(c.card, Card::Waiting(_)));
        if !waiting || start.elapsed() >= limit {
            break cards;
        }
        std::thread::sleep(Duration::from_millis(200));
    };
    let seconds = start.elapsed().as_secs_f32();
    if cards.is_empty() {
        println!("Graphics: no graphics card; the firmware's screen ({seconds:.1} s).");
    }
    for c in &cards {
        match &c.card {
            Card::Ready { driver, drm } => {
                println!(
                    "Graphics: {} {driver} ({drm}), ready after {seconds:.1} s.",
                    c.address
                )
            }
            Card::NoDriver => println!(
                "Graphics: {} has no driver; the firmware's screen ({seconds:.1} s).",
                c.address
            ),
            Card::Waiting(why) => println!(
                "Graphics: {} not ready after {seconds:.1} s ({why}); going on.",
                c.address
            ),
        }
    }
    Ok(())
}

/// The modules whose aliases match a device's modalias (`modprobe -R`).
fn modules_for(modalias: &str) -> Vec<String> {
    Command::new("modprobe")
        .args(["--resolve-alias", modalias])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| {
            String::from_utf8_lossy(&o.stdout)
                .split_whitespace()
                .map(String::from)
                .collect()
        })
        .unwrap_or_default()
}

/// The graphics cards under `sys` (normally /sys) and their state;
/// `modules` names the driver modules that match a modalias.
pub fn scan(sys: &Path, modules: &dyn Fn(&str) -> Vec<String>) -> Vec<Found> {
    let mut found = Vec::new();
    let Ok(entries) = fs::read_dir(sys.join("bus/pci/devices")) else {
        return found;
    };
    let mut devices: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
    devices.sort();
    for dev in devices {
        let class = read(&dev.join("class"));
        // 0x03xxxx: display controllers (VGA, 3D, other).
        if !class.starts_with("0x03") {
            continue;
        }
        let address = dev
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        found.push(Found {
            address,
            card: card_state(sys, &dev, modules),
        });
    }
    found
}

fn card_state(sys: &Path, dev: &Path, modules: &dyn Fn(&str) -> Vec<String>) -> Card {
    if let Ok(driver) = fs::read_link(dev.join("driver")) {
        let driver = file_name(&driver);
        if let Some(drm) = drm_card(dev) {
            return Card::Ready { driver, drm };
        }
        // Taken, but no screen yet: the driver is still setting it up
        // (its module initializing), or it is a driver without a screen
        // (vfio-pci for a virtual machine...).
        let module = fs::read_link(dev.join("driver/module"))
            .map(|m| file_name(&m))
            .unwrap_or_default();
        return match module_state(sys, &module).as_deref() {
            Some("coming") => Card::Waiting(format!("{driver} is starting")),
            _ => Card::NoDriver,
        };
    }
    // No driver yet: one is coming if a module that matches it is loading.
    let modalias = read(&dev.join("modalias"));
    for m in modules(&modalias) {
        if module_state(sys, &m).as_deref() == Some("coming") {
            return Card::Waiting(format!("{m} is loading"));
        }
    }
    Card::NoDriver
}

/// The screen (DRM card) of a device, e.g. "card1".
fn drm_card(dev: &Path) -> Option<String> {
    let mut cards: Vec<String> = fs::read_dir(dev.join("drm"))
        .ok()?
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n.starts_with("card"))
        .collect();
    cards.sort();
    cards.into_iter().next()
}

/// "coming" (initializing), "live", "going"; None when not loaded (or
/// built into the kernel).
fn module_state(sys: &Path, module: &str) -> Option<String> {
    if module.is_empty() {
        return None;
    }
    // Module names use "_" in /sys ("drm-foo" in aliases is drm_foo).
    let name = module.replace('-', "_");
    fs::read_to_string(sys.join("module").join(name).join("initstate"))
        .ok()
        .map(|s| s.trim().to_string())
}

fn read(path: &Path) -> String {
    fs::read_to_string(path)
        .map(|s| s.trim().to_string())
        .unwrap_or_default()
}

fn file_name(p: &Path) -> String {
    p.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    struct Sys(PathBuf);

    impl Sys {
        fn new(name: &str) -> Sys {
            let root =
                std::env::temp_dir().join(format!("xctl-graphics-{name}.{}", std::process::id()));
            let _ = fs::remove_dir_all(&root);
            fs::create_dir_all(root.join("bus/pci/devices")).unwrap();
            fs::create_dir_all(root.join("bus/pci/drivers")).unwrap();
            Sys(root)
        }

        fn device(&self, address: &str, class: &str, modalias: &str) -> PathBuf {
            let dev = self.0.join("bus/pci/devices").join(address);
            fs::create_dir_all(&dev).unwrap();
            fs::write(dev.join("class"), format!("{class}\n")).unwrap();
            fs::write(dev.join("modalias"), format!("{modalias}\n")).unwrap();
            dev
        }

        fn module(&self, name: &str, state: &str) {
            let m = self.0.join("module").join(name);
            fs::create_dir_all(&m).unwrap();
            fs::write(m.join("initstate"), format!("{state}\n")).unwrap();
        }

        fn bind(&self, dev: &Path, driver: &str, module: &str) {
            let d = self.0.join("bus/pci/drivers").join(driver);
            fs::create_dir_all(&d).unwrap();
            if !d.join("module").exists() {
                symlink(self.0.join("module").join(module), d.join("module")).unwrap();
            }
            symlink(&d, dev.join("driver")).unwrap();
        }

        fn screen(&self, dev: &Path, card: &str) {
            fs::create_dir_all(dev.join("drm").join(card)).unwrap();
            fs::create_dir_all(dev.join("drm/renderD128")).unwrap();
        }
    }

    impl Drop for Sys {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn amd(alias: &str) -> Vec<String> {
        match alias {
            "pci:amd-gpu" => vec!["amdgpu".into()],
            "pci:nvidia-new" => vec!["nouveau".into()],
            _ => vec![],
        }
    }

    #[test]
    fn a_card_whose_driver_is_loading_waits_then_is_ready() {
        let sys = Sys::new("loading");
        // A network card is not looked at.
        sys.device("0000:05:00.0", "0x020000", "pci:nic");
        let gpu = sys.device("0000:0c:00.0", "0x030000", "pci:amd-gpu");

        // udev runs modprobe amdgpu: the module is initializing.
        sys.module("amdgpu", "coming");
        let state = scan(&sys.0, &amd);
        assert_eq!(state.len(), 1);
        assert_eq!(state[0].address, "0000:0c:00.0");
        assert!(matches!(state[0].card, Card::Waiting(_)));

        // Its probe has started: the device is taken, no screen yet.
        sys.bind(&gpu, "amdgpu", "amdgpu");
        assert!(matches!(scan(&sys.0, &amd)[0].card, Card::Waiting(_)));

        // The screen is there.
        sys.screen(&gpu, "card1");
        sys.module("amdgpu", "live");
        assert_eq!(
            scan(&sys.0, &amd)[0].card,
            Card::Ready {
                driver: "amdgpu".into(),
                drm: "card1".into()
            }
        );
    }

    #[test]
    fn cards_without_a_driver_do_not_wait() {
        let sys = Sys::new("nodriver");
        // No module matches it.
        sys.device("0000:01:00.0", "0x030000", "pci:unknown");
        // nouveau is loaded and did not take it (too new a card).
        sys.device("0000:02:00.0", "0x030200", "pci:nvidia-new");
        sys.module("nouveau", "live");
        // amdgpu was never loaded (nomodeset, or blacklisted).
        sys.device("0000:03:00.0", "0x030000", "pci:amd-gpu");
        let state = scan(&sys.0, &amd);
        assert_eq!(state.len(), 3);
        assert!(state.iter().all(|c| c.card == Card::NoDriver));
    }

    #[test]
    fn a_driver_without_a_screen_does_not_wait() {
        let sys = Sys::new("vfio");
        let gpu = sys.device("0000:0c:00.0", "0x030000", "pci:amd-gpu");
        sys.module("vfio_pci", "live");
        sys.bind(&gpu, "vfio-pci", "vfio_pci");
        assert_eq!(scan(&sys.0, &amd)[0].card, Card::NoDriver);
    }

    #[test]
    fn no_cards() {
        let sys = Sys::new("none");
        assert!(scan(&sys.0, &amd).is_empty());
        assert!(scan(Path::new("/nonexistent"), &amd).is_empty());
    }
}
