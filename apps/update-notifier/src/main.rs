//! `xeeonos-update-notifier`: the notifications of XeeonOS updates, shown
//! as coming from Settings (the "desktop-entry" hint names GNOME Settings,
//! so GNOME Shell shows its name and icon), for:
//! - a new version installed that waits for a restart (Restart Now);
//! - system extensions turned on, off or updated that wait for a restart
//!   (Restart Now);
//! - a new version found by the background check
//!   (xeeonos-update-check.timer), or new builds of system extensions (Open).
//!
//! Each one once (~/.local/share/xeeonos/update-notified). Clicking it opens
//! the Updates page of Settings (`gnome-control-center system
//! xeeonos-updates`, desktop/gnome-control-center/).
//!
//! A user service starts it at login and whenever xctl notes something
//! (xeeonos-update-notify.path). It stays while its notification is shown:
//! the notification follows the state (a newer one replaces it, it goes
//! away when nothing is left to say) and its buttons work. See
//! docs/settings.md.
//!
//! Texts are in English, translated with gettext in the domain of the
//! XeeonOS pages of Settings (desktop/gnome-control-center/po/).

use std::cell::RefCell;
use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::rc::Rc;

use gettextrs::gettext as tr;
use gtk::gio::prelude::*;
use gtk::{gio, glib};

const DOMAIN: &str = "xeeonos-settings";
const LOCALE_DIR: &str = "/usr/share/locale";

/// What xctl writes (xctl-update, xctl-extensions).
const AVAILABLE: &str = "/var/lib/xeeonos/update-available";
const EXT_AVAILABLE: &str = "/var/lib/xeeonos/extensions-update-available";
const INSTALLED: &str = "/var/lib/xeeonos/update-installed";
const EXT_RESTART: &str = "/run/xeeonos/extensions-restart";
const OS_RELEASE: &str = "/usr/lib/os-release";
/// The folders of those files: watched while a notification is shown.
const WATCHED: [&str; 2] = ["/var/lib/xeeonos", "/run/xeeonos"];

const BUS_NAME: &str = "org.freedesktop.Notifications";
const BUS_PATH: &str = "/org/freedesktop/Notifications";
/// Who the notifications come from, for GNOME Shell.
const SETTINGS_ENTRY: &str = "org.gnome.Settings";

/// A notification to show: `key` says which one it is (shown once).
#[derive(Debug, PartialEq)]
struct Note {
    key: String,
    title: String,
    body: String,
    restart: bool,
}

/// The version of the running system (IMAGE_VERSION).
fn running_version() -> String {
    fs::read_to_string(OS_RELEASE)
        .unwrap_or_default()
        .lines()
        .find_map(|l| l.strip_prefix("IMAGE_VERSION="))
        .map(|v| v.trim_matches('"').to_string())
        .unwrap_or_default()
}

/// The version installed that waits for a restart, if any.
fn installed_waiting() -> Option<String> {
    let v = fs::read_to_string(INSTALLED).ok()?;
    let v = first_line(&v);
    (!v.is_empty() && v != running_version()).then(|| v.to_string())
}

/// xctl's note files: the version on the first line, its build code on the
/// second.
fn first_line(text: &str) -> &str {
    text.lines().next().unwrap_or_default().trim()
}

/// The build code at the end of a technical name (`27.1-2T3` -> `2T3`).
fn code_of(version: &str) -> Option<&str> {
    let (_, code) = version.split_once('-')?;
    let cycle = code.find(|c: char| !c.is_ascii_digit())?;
    let rest = &code[cycle..];
    let mut chars = rest.chars();
    let letter = chars.next()?;
    let count = chars.as_str();
    (cycle > 0
        && letter.is_ascii_uppercase()
        && !count.is_empty()
        && count.chars().all(|c| c.is_ascii_digit()))
    .then_some(code)
}

/// The channel of a version, as xctl's version::channel_of.
fn channel_of(version: &str) -> Option<&'static str> {
    let (base, rest) = version.split_once('-').unwrap_or((version, ""));
    let dots = base.matches('.').count();
    if !base.chars().all(|c| c.is_ascii_digit() || c == '.') {
        return None;
    }
    match (code_of(version), dots) {
        (Some(c), 1) if c.contains('T') => Some("testing"),
        (Some(c), 2) if c.contains('S') => Some("stable"),
        (Some(_), _) => None,
        (None, 1) if rest.starts_with("testing.") => Some("testing"),
        (None, 2) if rest.is_empty() => Some("stable"),
        _ => None,
    }
}

/// The name people read, as xctl's version::display (only stable names are
/// shown here: testing builds are "a new testing build").
fn display(version: &str) -> String {
    let (base, _) = version.split_once('-').unwrap_or((version, ""));
    match channel_of(version) {
        Some("stable") => base.to_string(),
        _ => version.to_string(),
    }
}

/// The notification for these states, the most important first: a new
/// version installed, extensions waiting for a restart, a new version
/// available, new builds of extensions.
fn note_for(
    installed: Option<&str>,
    ext_restart: Option<&str>,
    available: Option<&str>,
    ext_note: Option<&str>,
    running: &str,
) -> Option<Note> {
    if let Some(v) = installed.map(first_line).filter(|v| !v.is_empty()) {
        // Testing builds of the same month have the same name: "the new
        // testing build" (Settings says the same).
        let title = if channel_of(v) == Some("testing") {
            tr("The new testing build is ready")
        } else {
            tr("XeeonOS {version} is ready").replace("{version}", &display(v))
        };
        return Some(Note {
            key: format!("installed {v}"),
            title,
            body: tr("Restart the computer to start using it."),
            restart: true,
        });
    }
    let restart: Vec<&str> = ext_restart.unwrap_or_default().split_whitespace().collect();
    if !restart.is_empty() {
        return Some(Note {
            key: format!("restart {}", restart.join(" ")),
            title: tr("System extensions are ready"),
            body: tr("Restart the computer to finish the changes to: {names}.")
                .replace("{names}", &restart.join(", ")),
            restart: true,
        });
    }
    if let Some(v) = available.map(first_line).filter(|v| !v.is_empty()) {
        let title = if channel_of(v) == Some("testing") {
            tr("A new testing build is available")
        } else {
            tr("XeeonOS {version} is available").replace("{version}", &display(v))
        };
        let body = match (channel_of(v), channel_of(running)) {
            (Some(new), Some(now)) if new != now => {
                let name = if new == "testing" {
                    tr("Testing")
                } else {
                    tr("Stable")
                };
                tr("Installing it moves this computer to the {channel} channel. Open Settings to install it.")
                    .replace("{channel}", &name)
            }
            _ => tr("Open Settings to install it."),
        };
        return Some(Note {
            key: format!("system {v}"),
            title,
            body,
            restart: false,
        });
    }
    let note = ext_note?;
    let names: Vec<&str> = note
        .lines()
        .filter_map(|l| l.split_whitespace().next())
        .collect();
    if names.is_empty() {
        return None;
    }
    Some(Note {
        key: format!("extensions {}", note.trim().replace('\n', ";")),
        title: tr("System extension updates available"),
        body: tr("New builds of: {names}.").replace("{names}", &names.join(", ")),
        restart: false,
    })
}

fn current_note() -> Option<Note> {
    note_for(
        installed_waiting().as_deref(),
        fs::read_to_string(EXT_RESTART).ok().as_deref(),
        fs::read_to_string(AVAILABLE).ok().as_deref(),
        fs::read_to_string(EXT_AVAILABLE).ok().as_deref(),
        &running_version(),
    )
}

fn seen_file() -> PathBuf {
    glib::user_data_dir().join("xeeonos/update-notified")
}

// The buttons ask other services over D-Bus and wait for the answer, and
// start no process of their own: clicking a button also closes the
// notification, and then this program quits and its service stops, which
// would kill a child process (systemctl reboot) before it got to restart.

/// Restart, as Settings does: logind, which asks for a password (the
/// polkit agent of GNOME Shell) only when it needs one.
fn reboot() {
    let Ok(bus) = gio::bus_get_sync(gio::BusType::System, gio::Cancellable::NONE) else {
        eprintln!("xeeonos-update-notifier: no system bus");
        return;
    };
    if let Err(e) = bus.call_sync(
        Some("org.freedesktop.login1"),
        "/org/freedesktop/login1",
        "org.freedesktop.login1.Manager",
        "Reboot",
        Some(&(true,).to_variant()),
        None,
        gio::DBusCallFlags::ALLOW_INTERACTIVE_AUTHORIZATION,
        i32::MAX,
        gio::Cancellable::NONE,
    ) {
        eprintln!("xeeonos-update-notifier: restart: {e}");
    }
}

/// Open the Updates page of Settings, like `gnome-control-center system
/// xeeonos-updates`, by D-Bus activation: Settings runs in its own unit.
fn open_updates(bus: &gio::DBusConnection) {
    let page = vec!["xeeonos-updates".to_variant()];
    let target = ("system".to_string(), page).to_variant();
    let args = (
        "launch-panel".to_string(),
        vec![target],
        HashMap::<String, glib::Variant>::new(),
    )
        .to_variant();
    if let Err(e) = bus.call_sync(
        Some(SETTINGS_ENTRY),
        "/org/gnome/Settings",
        "org.freedesktop.Application",
        "ActivateAction",
        Some(&args),
        None,
        gio::DBusCallFlags::NONE,
        -1,
        gio::Cancellable::NONE,
    ) {
        eprintln!("xeeonos-update-notifier: open Settings: {e}");
    }
}

struct Notifier {
    bus: gio::DBusConnection,
    main: glib::MainLoop,
    /// The id of our notification while it is shown, and its key.
    shown: Option<(u32, String)>,
}

impl Notifier {
    /// Show what there is to say now, once; close ours when nothing is
    /// left; quit when nothing is shown.
    fn refresh(&mut self) {
        let note = current_note();
        let seen = fs::read_to_string(seen_file()).unwrap_or_default();
        match note {
            Some(n) if seen.trim() != n.key => self.show(&n),
            Some(n) => {
                // Already notified (now or in an earlier session).
                if self.shown.as_ref().is_some_and(|(_, k)| *k != n.key) {
                    self.close();
                }
            }
            None => self.close(),
        }
        if self.shown.is_none() {
            self.main.quit();
        }
    }

    fn show(&mut self, n: &Note) {
        let replaces = self.shown.as_ref().map_or(0, |(id, _)| *id);
        let mut actions = vec!["default".to_string(), String::new()];
        if n.restart {
            actions.push("reboot".into());
            actions.push(tr("Restart Now"));
        } else {
            actions.push("open".into());
            actions.push(tr("Open"));
        }
        let mut hints: HashMap<String, glib::Variant> = HashMap::new();
        hints.insert("desktop-entry".into(), SETTINGS_ENTRY.to_variant());
        let args = (
            tr("Settings"),
            replaces,
            "org.gnome.Settings".to_string(),
            n.title.clone(),
            n.body.clone(),
            actions,
            hints,
            -1i32,
        )
            .to_variant();
        let reply = self.bus.call_sync(
            Some(BUS_NAME),
            BUS_PATH,
            BUS_NAME,
            "Notify",
            Some(&args),
            Some(glib::VariantTy::new("(u)").unwrap()),
            gio::DBusCallFlags::NONE,
            -1,
            gio::Cancellable::NONE,
        );
        match reply.ok().and_then(|r| r.get::<(u32,)>()) {
            Some((id,)) => {
                self.shown = Some((id, n.key.clone()));
                let file = seen_file();
                if let Some(dir) = file.parent() {
                    let _ = fs::create_dir_all(dir);
                }
                let _ = fs::write(&file, format!("{}\n", n.key));
            }
            None => eprintln!("xeeonos-update-notifier: no notification server"),
        }
    }

    fn close(&mut self) {
        if let Some((id, _)) = self.shown.take() {
            let _ = self.bus.call_sync(
                Some(BUS_NAME),
                BUS_PATH,
                BUS_NAME,
                "CloseNotification",
                Some(&(id,).to_variant()),
                None,
                gio::DBusCallFlags::NONE,
                -1,
                gio::Cancellable::NONE,
            );
        }
    }

    fn ours(&self, id: u32) -> bool {
        self.shown.as_ref().is_some_and(|(i, _)| *i == id)
    }
}

fn main() {
    // SAFETY: at the start, before any other thread exists.
    let _ = unsafe { gettextrs::setlocale(gettextrs::LocaleCategory::LcAll, "") };
    let _ = gettextrs::bindtextdomain(DOMAIN, LOCALE_DIR);
    let _ = gettextrs::bind_textdomain_codeset(DOMAIN, "UTF-8");
    let _ = gettextrs::textdomain(DOMAIN);

    let bus = match gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE) {
        Ok(bus) => bus,
        Err(e) => {
            eprintln!("xeeonos-update-notifier: {e}");
            return;
        }
    };
    let main = glib::MainLoop::new(None, false);
    let me = Rc::new(RefCell::new(Notifier {
        bus: bus.clone(),
        main: main.clone(),
        shown: None,
    }));

    let weak = Rc::downgrade(&me);
    let _invoked = bus.subscribe_to_signal(
        Some(BUS_NAME),
        Some(BUS_NAME),
        Some("ActionInvoked"),
        Some(BUS_PATH),
        None,
        gio::DBusSignalFlags::NONE,
        move |signal| {
            let params = signal.parameters;
            let Some(me) = weak.upgrade() else { return };
            let Some((id, action)) = params.get::<(u32, String)>() else {
                return;
            };
            if !me.borrow().ours(id) {
                return;
            }
            match action.as_str() {
                "reboot" => reboot(),
                _ => open_updates(&me.borrow().bus),
            }
        },
    );
    let weak = Rc::downgrade(&me);
    let _closed = bus.subscribe_to_signal(
        Some(BUS_NAME),
        Some(BUS_NAME),
        Some("NotificationClosed"),
        Some(BUS_PATH),
        None,
        gio::DBusSignalFlags::NONE,
        move |signal| {
            let params = signal.parameters;
            let Some(me) = weak.upgrade() else { return };
            let Some((id, _reason)) = params.get::<(u32, u32)>() else {
                return;
            };
            let mut me = me.borrow_mut();
            if me.ours(id) {
                me.shown = None;
                me.main.quit();
            }
        },
    );

    // Follow the state while ours is shown.
    let mut monitors = Vec::new();
    for dir in WATCHED {
        let Ok(monitor) = gio::File::for_path(dir)
            .monitor_directory(gio::FileMonitorFlags::NONE, gio::Cancellable::NONE)
        else {
            continue;
        };
        let weak = Rc::downgrade(&me);
        monitor.connect_changed(move |_, _, _, _| {
            if let Some(me) = weak.upgrade() {
                me.borrow_mut().refresh();
            }
        });
        monitors.push(monitor);
    }

    me.borrow_mut().refresh();
    if me.borrow().shown.is_some() {
        main.run();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notes() {
        let n = note_for(
            Some("26.12.3\n"),
            Some("rocm\n"),
            Some("26.12.2\n"),
            None,
            "26.12.1",
        )
        .unwrap();
        assert_eq!(n.key, "installed 26.12.3");
        assert_eq!(n.title, "XeeonOS 26.12.3 is ready");
        assert!(n.restart);
        let n = note_for(
            None,
            Some("rocm amdgpu\n"),
            Some("26.12.2\n"),
            None,
            "26.12.1",
        )
        .unwrap();
        assert_eq!(n.key, "restart rocm amdgpu");
        assert_eq!(
            n.body,
            "Restart the computer to finish the changes to: rocm, amdgpu."
        );
        let n = note_for(
            None,
            Some(""),
            Some("26.12.2\n"),
            Some("rocm newer build\n"),
            "26.12.1",
        )
        .unwrap();
        assert_eq!(n.key, "system 26.12.2");
        assert_eq!(n.title, "XeeonOS 26.12.2 is available");
        assert!(!n.restart);
        let n = note_for(
            None,
            None,
            None,
            Some("rocm newer build\ndocker not downloaded\n"),
            "26.12.1",
        )
        .unwrap();
        assert_eq!(n.key, "extensions rocm newer build;docker not downloaded");
        assert_eq!(n.body, "New builds of: rocm, docker.");
        assert_eq!(note_for(Some(""), Some(""), Some(""), Some(""), ""), None);
        assert_eq!(note_for(None, None, None, None, ""), None);
        // Testing builds: "a new testing build", stable without the code.
        let n = note_for(None, None, Some("27.1-2T4\n2T4\n"), None, "27.1-2T3").unwrap();
        assert_eq!(n.title, "A new testing build is available");
        assert_eq!(n.body, "Open Settings to install it.");
        let n = note_for(None, None, Some("27.1-2T3\n"), None, "27.1.1-1S25").unwrap();
        assert_eq!(
            n.body,
            "Installing it moves this computer to the Testing channel. Open Settings to install it."
        );
        let n = note_for(Some("27.1.2-1S26\n1S26\n"), None, None, None, "27.1.1-1S25").unwrap();
        assert_eq!(n.title, "XeeonOS 27.1.2 is ready");
        let n = note_for(Some("26.12-testing.500\n"), None, None, None, "26.12.7").unwrap();
        assert_eq!(n.title, "The new testing build is ready");
    }
}
