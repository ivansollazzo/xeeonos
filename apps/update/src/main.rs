//! XeeonOS Updates ("Aggiornamenti XeeonOS"): the app that shows whether a
//! new version of XeeonOS, or new builds of the system extensions turned
//! on, are out, and installs them with a progress bar (docs/update-app.md).
//!
//! It never runs as root and does no update work itself; `xctl` does:
//! - looking: `xctl update --check`, then (if the system is up to date)
//!   `xctl update --extensions --check` (no root needed);
//! - installing: the app asks systemd to start xeeonos-update.service
//!   (`xctl update`: system and extensions) or
//!   xeeonos-update-extensions.service (`xctl update --extensions`), as
//!   root. polkit lets an administrator do it without a password
//!   (50-xeeonos-update.rules); anyone else is asked for one. xctl writes
//!   what it is doing into /run/xeeonos-update/status, which the app reads
//!   twice a second for the progress bar. Closing the app does not stop the
//!   update; opening it again picks it up.
//! - preferences: the channel (xeeonos-update-channel@<name>.service) and
//!   how often to look (xeeonos-update-check-interval@<6h|1d|7d|off>.service),
//!   through polkit as well.
//! - `xeeonos-update --notify` (a user service, when the background check
//!   of xeeonos-update-check.timer finds something): a notification for a
//!   new version, or else for new builds of system extensions.
//!
//! Texts are written in English and translated with gettext (po/).

use std::cell::RefCell;
use std::fs;
use std::rc::Rc;
use std::time::{Duration, SystemTime};

use adw::prelude::*;
use gettextrs::gettext as tr;
use gtk::{gio, glib};

const APP_ID: &str = "io.github.ivansollazzo.XeeonosUpdate";
const DOMAIN: &str = "xeeonos-update";
const LOCALE_DIR: &str = "/usr/share/locale";
const SERVICE: &str = "xeeonos-update.service";
const EXT_SERVICE: &str = "xeeonos-update-extensions.service";
const STATUS: &str = "/run/xeeonos-update/status";
/// Written by the background check (as root).
const AVAILABLE: &str = "/var/lib/xeeonos/update-available";
const EXT_AVAILABLE: &str = "/var/lib/xeeonos/extensions-update-available";
const TIMER: &str = "xeeonos-update-check.timer";
const INTERVAL_DROP_IN: &str =
    "/etc/systemd/system/xeeonos-update-check.timer.d/xeeonos-interval.conf";
const OS_RELEASE: &str = "/usr/lib/os-release";
const XCTL: &str = "/usr/bin/xctl";
/// Restarts into Recovery once (`xctl recovery --yes`).
const RECOVERY_SERVICE: &str = "xeeonos-restart-recovery.service";
const RELEASES: &str = "https://github.com/ivansollazzo/xeeonos/releases/tag/v";
const CHANNELS: [&str; 2] = ["stable", "testing"];
const INTERVALS: [&str; 4] = ["6h", "1d", "7d", "off"];

/// What is installed: a new version (with its extensions), or only new
/// builds of the extensions.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    System,
    Extensions,
}

/// A system extension with a newer build: its name and why.
type Stale = (String, String);

/// What the window shows.
#[derive(Clone, Debug, PartialEq)]
enum State {
    Checking,
    UpToDate,
    System(String),
    Extensions(Vec<Stale>),
    /// Running, started at that time (older status files are left over
    /// from a previous one).
    Installing(SystemTime, Kind),
    DoneSystem(String),
    /// The extensions that need a restart to be used (none: in use now).
    DoneExtensions(Vec<String>),
    Waiting(String, String),
    Failed(String),
}

/// The status file written by xctl (`key=value` lines).
#[derive(Debug, Default, PartialEq)]
struct Status {
    phase: String,
    version: String,
    percent: Option<u32>,
    detail: String,
    /// Downloads: bytes done, of all, and bytes per second.
    bytes: Option<u64>,
    total: Option<u64>,
    rate: Option<u64>,
    /// One extension after another: "rocm 2/3".
    item: String,
}

fn parse_status(text: &str) -> Status {
    let mut s = Status::default();
    for line in text.lines() {
        match line.split_once('=') {
            Some(("phase", v)) => s.phase = v.into(),
            Some(("version", v)) => s.version = v.into(),
            Some(("percent", v)) => s.percent = v.parse().ok(),
            Some(("detail", v)) => s.detail = v.into(),
            Some(("bytes", v)) => s.bytes = v.parse().ok(),
            Some(("total", v)) => s.total = v.parse().ok().filter(|t| *t > 0),
            Some(("rate", v)) => s.rate = v.parse().ok(),
            Some(("item", v)) => s.item = v.into(),
            _ => {}
        }
    }
    s
}

/// The status file, if it was written after `since`.
fn read_status(since: Option<SystemTime>) -> Option<Status> {
    let meta = fs::metadata(STATUS).ok()?;
    if let (Some(since), Ok(modified)) = (since, meta.modified())
        && modified < since
    {
        return None;
    }
    Some(parse_status(&fs::read_to_string(STATUS).ok()?))
}

/// The version that is running (IMAGE_VERSION in os-release).
fn running_version() -> String {
    fs::read_to_string(OS_RELEASE)
        .unwrap_or_default()
        .lines()
        .find_map(|l| l.strip_prefix("IMAGE_VERSION="))
        .map(|v| v.trim_matches('"').to_string())
        .unwrap_or_default()
}

/// The version `xctl update --check` found, if newer.
fn parse_check(out: &str) -> Option<String> {
    // "XeeonOS 26.12.2 is available (running: 26.12.1). ..."
    out.lines().find_map(|line| {
        let rest = line.strip_prefix("XeeonOS ")?;
        let (version, _) = rest.split_once(" is available")?;
        Some(version.to_string())
    })
}

/// The extensions `xctl update --extensions --check` found.
fn parse_ext_check(out: &str) -> Vec<Stale> {
    // "Extension rocm: can be updated (newer build)"
    out.lines()
        .filter_map(|line| {
            let rest = line.strip_prefix("Extension ")?;
            let (name, rest) = rest.split_once(": can be updated (")?;
            Some((name.to_string(), rest.trim_end_matches(')').to_string()))
        })
        .collect()
}

/// The note of the background check: "<name> <reason>" lines.
fn parse_ext_note(text: &str) -> Vec<Stale> {
    text.lines()
        .filter_map(|l| {
            let (name, why) = l.split_once(' ').unwrap_or((l, ""));
            (!name.is_empty()).then(|| (name.to_string(), why.to_string()))
        })
        .collect()
}

/// xctl's reason, for people.
fn reason(why: &str) -> String {
    match why {
        "newer build" => tr("A newer build is available"),
        "not downloaded" => tr("Not downloaded yet"),
        other => other.to_string(),
    }
}

/// Release notes exist for stable versions (YY.MM.S) only.
fn notes_url(version: &str) -> Option<String> {
    (!version.contains('-')).then(|| format!("{RELEASES}{version}"))
}

/// "812 MB of 1674 MB · 9.8 MB/s · 1:27 left" for a download.
fn download_text(s: &Status) -> Option<String> {
    const MB: f64 = 1_000_000.0;
    let bytes = s.bytes?;
    let mut text = match s.total {
        Some(total) => tr("{done} MB of {total} MB")
            .replace("{done}", &format!("{:.0}", bytes as f64 / MB))
            .replace("{total}", &format!("{:.0}", total as f64 / MB)),
        None => format!("{:.0} MB", bytes as f64 / MB),
    };
    if let Some(rate) = s.rate.filter(|r| *r > 0) {
        text.push_str(&format!(" · {} MB/s", decimal(rate as f64 / MB)));
        if let Some(total) = s.total {
            let left = total.saturating_sub(bytes) / rate;
            let clock = format!("{}:{:02}", left / 60, left % 60);
            text.push_str(" · ");
            text.push_str(&tr("{time} left").replace("{time}", &clock));
        }
    }
    Some(text)
}

/// One decimal, with the decimal separator of the language.
fn decimal(x: f64) -> String {
    let s = format!("{x:.1}");
    // Translators: the decimal separator, "." in English.
    let sep = tr("decimal-separator");
    if sep == "decimal-separator" {
        s
    } else {
        s.replace('.', &sep)
    }
}

/// "rocm 2/3" -> "rocm (2 of 3)".
fn item_text(item: &str) -> Option<String> {
    let (name, n) = item.rsplit_once(' ')?;
    let (i, of) = n.split_once('/')?;
    Some(
        tr("{name} ({i} of {n})")
            .replace("{name}", name)
            .replace("{i}", i)
            .replace("{n}", of),
    )
}

/// Run a program: did it succeed, its standard output and error.
async fn run(args: &[&str]) -> (bool, String, String) {
    let argv: Vec<&std::ffi::OsStr> = args.iter().map(|a| a.as_ref()).collect();
    match gio::Subprocess::newv(
        &argv,
        gio::SubprocessFlags::STDOUT_PIPE | gio::SubprocessFlags::STDERR_PIPE,
    ) {
        Ok(p) => match p.communicate_utf8_future(None).await {
            Ok((out, errors)) => (
                p.is_successful(),
                out.map(|s| s.to_string()).unwrap_or_default(),
                errors.map(|s| s.to_string()).unwrap_or_default(),
            ),
            Err(e) => (false, String::new(), e.to_string()),
        },
        Err(e) => (false, String::new(), e.to_string()),
    }
}

/// An error of xctl, without its name in front.
fn xctl_error(errors: &str) -> String {
    let msg = errors.trim().trim_start_matches("xctl: ").to_string();
    if msg.is_empty() {
        tr("Could not look for updates.")
    } else {
        msg
    }
}

/// Is the service starting or running? (A oneshot service is "activating"
/// while it runs, which `is-active --quiet` counts as no.)
fn service_running(unit: &str) -> bool {
    std::process::Command::new("systemctl")
        .args(["is-active", unit])
        .output()
        .is_ok_and(|o| {
            matches!(
                String::from_utf8_lossy(&o.stdout).trim(),
                "active" | "activating" | "reloading"
            )
        })
}

/// Ask systemd to start `unit` (polkit decides; it may ask for a password).
async fn start_unit(unit: &str) -> Result<(), String> {
    let result = async {
        let bus = gio::bus_get_future(gio::BusType::System).await?;
        bus.call_future(
            Some("org.freedesktop.systemd1"),
            "/org/freedesktop/systemd1",
            "org.freedesktop.systemd1.Manager",
            "StartUnit",
            Some(&(unit, "replace").to_variant()),
            None,
            gio::DBusCallFlags::ALLOW_INTERACTIVE_AUTHORIZATION,
            -1,
        )
        .await
    }
    .await;
    result.map(|_| ()).map_err(|e| {
        if e.matches(gio::DBusError::AccessDenied)
            || e.message().contains("Interactive authentication required")
            || e.message().contains("not authorized")
        {
            tr("The password of an administrator is needed.")
        } else {
            e.message().to_string()
        }
    })
}

/// Ask systemd to stop `unit` (cancel an update; polkit decides).
async fn stop_unit(unit: &str) -> Result<(), String> {
    let bus = gio::bus_get_future(gio::BusType::System)
        .await
        .map_err(|e| e.message().to_string())?;
    bus.call_future(
        Some("org.freedesktop.systemd1"),
        "/org/freedesktop/systemd1",
        "org.freedesktop.systemd1.Manager",
        "StopUnit",
        Some(&(unit, "replace").to_variant()),
        None,
        gio::DBusCallFlags::ALLOW_INTERACTIVE_AUTHORIZATION,
        -1,
    )
    .await
    .map(|_| ())
    .map_err(|e| e.message().to_string())
}

/// Can the update still be cancelled? Until it starts writing (the new
/// /usr, or an extension): stopping it then would leave that half written.
fn cancellable(status: Option<&Status>) -> bool {
    !matches!(
        status.map(|s| s.phase.as_str()),
        Some("install" | "done" | "failed" | "up-to-date" | "waiting")
    )
}

/// Start a short service and wait for its end (up to 2 minutes): did it
/// work?
async fn run_unit(unit: &str) -> Result<(), String> {
    start_unit(unit).await?;
    for _ in 0..240 {
        if !service_running(unit) {
            break;
        }
        glib::timeout_future(Duration::from_millis(500)).await;
    }
    let failed = std::process::Command::new("systemctl")
        .args(["is-failed", "--quiet", unit])
        .status()
        .is_ok_and(|s| s.success());
    if failed {
        Err(tr("It did not work (see journalctl -u {unit}).").replace("{unit}", unit))
    } else {
        Ok(())
    }
}

/// The channel followed now (`xctl channel`: "testing (...)").
async fn current_channel() -> String {
    let (_, out, _) = run(&[XCTL, "channel"]).await;
    out.split_whitespace()
        .next()
        .unwrap_or_default()
        .to_string()
}

/// How often the background check runs: "off" with the timer off, else the
/// drop-in written by `xctl update --set-check-interval` (or 1d).
fn current_interval() -> String {
    let enabled = std::process::Command::new("systemctl")
        .args(["is-enabled", TIMER])
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim() == "enabled")
        .unwrap_or(true);
    if !enabled {
        return "off".into();
    }
    fs::read_to_string(INTERVAL_DROP_IN)
        .ok()
        .and_then(|s| {
            s.lines()
                .filter_map(|l| l.strip_prefix("OnUnitActiveSec="))
                .rfind(|v| !v.is_empty())
                .map(str::to_string)
        })
        .unwrap_or_else(|| "1d".into())
}

struct Ui {
    window: adw::ApplicationWindow,
    page: adw::StatusPage,
    progress: gtk::ProgressBar,
    detail: gtk::Label,
    list: gtk::ListBox,
    notes: gtk::LinkButton,
    main: gtk::Button,
    cancel: gtk::Button,
    state: RefCell<State>,
}

impl Ui {
    fn new(app: &adw::Application) -> Rc<Ui> {
        let page = adw::StatusPage::builder()
            .icon_name("software-update-available-symbolic")
            .vexpand(true)
            .build();
        let progress = gtk::ProgressBar::builder()
            .show_text(true)
            .visible(false)
            .build();
        let detail = gtk::Label::builder()
            .wrap(true)
            .justify(gtk::Justification::Center)
            .selectable(true)
            .css_classes(["dim-label", "caption"])
            .visible(false)
            .build();
        let list = gtk::ListBox::builder()
            .selection_mode(gtk::SelectionMode::None)
            .css_classes(["boxed-list"])
            .visible(false)
            .build();
        let notes = gtk::LinkButton::builder()
            .label(tr("What is new in this version"))
            .visible(false)
            .build();
        let main = gtk::Button::builder()
            .halign(gtk::Align::Center)
            .css_classes(["pill", "suggested-action"])
            .build();
        let cancel = gtk::Button::builder()
            .label(tr("Cancel"))
            .halign(gtk::Align::Center)
            .css_classes(["pill"])
            .visible(false)
            .build();
        let column = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(18)
            .halign(gtk::Align::Center)
            .width_request(360)
            .build();
        column.append(&list);
        column.append(&progress);
        column.append(&detail);
        column.append(&notes);
        column.append(&main);
        column.append(&cancel);
        page.set_child(Some(&column));

        let menu = gio::Menu::new();
        menu.append(Some(&tr("Preferences")), Some("app.preferences"));
        menu.append(Some(&tr("Restart into Recovery…")), Some("app.recovery"));
        let header = adw::HeaderBar::new();
        header.pack_end(
            &gtk::MenuButton::builder()
                .icon_name("open-menu-symbolic")
                .menu_model(&menu)
                .tooltip_text(tr("Main Menu"))
                .build(),
        );
        let view = adw::ToolbarView::new();
        view.add_top_bar(&header);
        let scroller = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .child(&page)
            .build();
        view.set_content(Some(&scroller));
        let toasts = adw::ToastOverlay::new();
        toasts.set_child(Some(&view));
        let window = adw::ApplicationWindow::builder()
            .application(app)
            .title(tr("XeeonOS Updates"))
            .default_width(560)
            .default_height(600)
            .content(&toasts)
            .build();

        let ui = Rc::new(Ui {
            window,
            page,
            progress,
            detail,
            list,
            notes,
            main,
            cancel,
            state: RefCell::new(State::Checking),
        });
        let weak = Rc::downgrade(&ui);
        ui.main.connect_clicked(move |_| {
            if let Some(ui) = weak.upgrade() {
                ui.clicked();
            }
        });
        let weak = Rc::downgrade(&ui);
        ui.cancel.connect_clicked(move |_| {
            if let Some(ui) = weak.upgrade() {
                ui.cancel_update();
            }
        });
        ui
    }

    /// Show `state`.
    fn show(&self, state: State) {
        let current = running_version();
        let version_line = tr("Version {version}").replace("{version}", &current);
        let (title, description, button): (String, String, Option<String>) = match &state {
            State::Checking => (tr("Looking for updates…"), version_line, None),
            State::UpToDate => (
                tr("XeeonOS is up to date"),
                version_line,
                Some(tr("Check Again")),
            ),
            State::System(v) => (
                tr("XeeonOS {version} is available").replace("{version}", v),
                tr("Installed now: {current}. The update installs while you use the computer and starts with the next restart, together with the system extensions turned on.")
                    .replace("{current}", &current),
                Some(tr("Install")),
            ),
            State::Extensions(list) => (
                tr("System extension updates available"),
                tr("New builds for XeeonOS {version}: {count}")
                    .replace("{version}", &current)
                    .replace("{count}", &list.len().to_string()),
                Some(tr("Update System Extensions")),
            ),
            State::Installing(_, Kind::System) => (
                tr("Updating XeeonOS…"),
                tr("You can keep using the computer, and close this window too."),
                None,
            ),
            State::Installing(_, Kind::Extensions) => (
                tr("Updating system extensions…"),
                tr("You can keep using the computer, and close this window too."),
                None,
            ),
            State::DoneSystem(v) => (
                tr("XeeonOS {version} is ready").replace("{version}", v),
                tr("Restart the computer to start using it."),
                Some(tr("Restart Now")),
            ),
            State::DoneExtensions(later) if later.is_empty() => (
                tr("System extensions updated"),
                tr("They are already in use."),
                Some(tr("Check Again")),
            ),
            State::DoneExtensions(later) => (
                tr("System extensions updated"),
                tr("Restart the computer to use the new build of: {names}.")
                    .replace("{names}", &later.join(", ")),
                Some(tr("Restart Now")),
            ),
            State::Waiting(v, ext) => (
                tr("XeeonOS {version} cannot be installed yet").replace("{version}", v),
                tr("The system extensions turned on ({names}) are not ready for this version yet: they usually follow shortly. Try again later.")
                    .replace("{names}", ext),
                Some(tr("Try Again")),
            ),
            State::Failed(_) => (
                tr("The update did not work"),
                tr("Nothing was changed on the system."),
                Some(tr("Try Again")),
            ),
        };
        self.page.set_title(&title);
        self.page.set_description(Some(&description));
        self.page.set_icon_name(Some(match &state {
            State::UpToDate => "emblem-ok-symbolic",
            State::DoneSystem(_) => "system-reboot-symbolic",
            State::DoneExtensions(l) if !l.is_empty() => "system-reboot-symbolic",
            State::DoneExtensions(_) => "emblem-ok-symbolic",
            State::Failed(_) => "dialog-warning-symbolic",
            State::Extensions(_) | State::Installing(_, Kind::Extensions) => {
                "application-x-addon-symbolic"
            }
            _ => "software-update-available-symbolic",
        }));
        match button {
            Some(label) => {
                self.main.set_label(&label);
                self.main.set_visible(true);
            }
            None => self.main.set_visible(false),
        }
        let busy = matches!(state, State::Checking | State::Installing(..));
        self.cancel
            .set_visible(matches!(state, State::Installing(..)));
        self.cancel.set_sensitive(true);
        self.progress.set_visible(busy);
        if busy {
            self.progress.set_fraction(0.0);
            self.progress.set_text(Some(""));
        }
        match &state {
            State::Failed(e) => {
                self.detail.set_label(e);
                self.detail.set_visible(true);
            }
            _ => self.detail.set_visible(false),
        }
        match &state {
            State::System(v) | State::DoneSystem(v) => match notes_url(v) {
                Some(url) => {
                    self.notes.set_uri(&url);
                    self.notes.set_visible(true);
                }
                None => self.notes.set_visible(false),
            },
            _ => self.notes.set_visible(false),
        }
        self.list.remove_all();
        if let State::Extensions(list) = &state {
            for (name, why) in list {
                let row = adw::ActionRow::builder()
                    .title(name.as_str())
                    .subtitle(reason(why))
                    .build();
                row.add_prefix(&gtk::Image::from_icon_name("application-x-addon-symbolic"));
                self.list.append(&row);
            }
        }
        self.list
            .set_visible(matches!(&state, State::Extensions(l) if !l.is_empty()));
        *self.state.borrow_mut() = state;
    }

    fn clicked(self: &Rc<Self>) {
        let state = self.state.borrow().clone();
        match state {
            State::System(_) => self.install(Kind::System),
            State::Extensions(_) => self.install(Kind::Extensions),
            State::DoneSystem(_) => reboot(),
            State::DoneExtensions(later) if !later.is_empty() => reboot(),
            _ => self.check(),
        }
    }

    /// Look for a new version, then for new builds of the extensions.
    fn check(self: &Rc<Self>) {
        self.show(State::Checking);
        self.pulse_while(|s| matches!(s, State::Checking));
        let ui = self.clone();
        glib::spawn_future_local(async move {
            let (ok, out, errors) = run(&[XCTL, "update", "--check"]).await;
            let state = if !ok {
                State::Failed(xctl_error(&errors))
            } else if let Some(v) = parse_check(&out) {
                State::System(v)
            } else {
                // Errors here (e.g. a development build) count as nothing to do.
                let (_, out, _) = run(&[XCTL, "update", "--extensions", "--check"]).await;
                match parse_ext_check(&out) {
                    list if list.is_empty() => State::UpToDate,
                    list => State::Extensions(list),
                }
            };
            ui.show(state);
        });
    }

    /// Start the update service through systemd (polkit decides).
    fn install(self: &Rc<Self>, kind: Kind) {
        let started = SystemTime::now();
        self.show(State::Installing(started, kind));
        self.follow(started, kind);
        let ui = self.clone();
        glib::spawn_future_local(async move {
            if let Err(e) = start_unit(unit_of(kind)).await {
                ui.show(State::Failed(e));
            }
        });
    }

    /// Stop the update (only before it writes anything), then look again:
    /// the update is offered as before.
    fn cancel_update(self: &Rc<Self>) {
        let State::Installing(_, kind) = *self.state.borrow() else {
            return;
        };
        self.cancel.set_sensitive(false);
        let ui = self.clone();
        glib::spawn_future_local(async move {
            // Once it writes, it is too late (the button is hidden then too).
            if !cancellable(read_status(None).as_ref()) {
                return;
            }
            match stop_unit(unit_of(kind)).await {
                Ok(()) => ui.check(),
                Err(e) => {
                    ui.cancel.set_sensitive(true);
                    let toast = adw::Toast::new(&e);
                    if let Some(overlay) = ui.toasts() {
                        overlay.add_toast(toast);
                    }
                }
            }
        });
    }

    /// "Restart into Recovery…" in the menu: asks first, then restarts into
    /// Recovery once (xeeonos-restart-recovery.service, `xctl recovery
    /// --yes`; polkit asks for an administrator's password).
    fn restart_into_recovery(self: &Rc<Self>) {
        let dialog = adw::AlertDialog::new(
            Some(&tr("Restart into Recovery?")),
            Some(&tr(
                "Recovery can reinstall XeeonOS, go back to the previous version, restore your \
                 data from a snapshot or erase everything. The computer restarts now: save \
                 your work first.",
            )),
        );
        dialog.add_response("cancel", &tr("Cancel"));
        dialog.add_response("restart", &tr("Restart"));
        dialog.set_response_appearance("restart", adw::ResponseAppearance::Destructive);
        dialog.set_default_response(Some("cancel"));
        dialog.set_close_response("cancel");
        let ui = self.clone();
        dialog.connect_response(None, move |_, response| {
            if response != "restart" {
                return;
            }
            let ui = ui.clone();
            glib::spawn_future_local(async move {
                if let Err(e) = start_unit(RECOVERY_SERVICE).await
                    && let Some(overlay) = ui.toasts()
                {
                    overlay.add_toast(adw::Toast::new(&e));
                }
            });
        });
        dialog.present(Some(&self.window));
    }

    fn toasts(&self) -> Option<adw::ToastOverlay> {
        self.window.content()?.downcast::<adw::ToastOverlay>().ok()
    }

    /// Follow the update: read the status file twice a second.
    fn follow(self: &Rc<Self>, since: SystemTime, kind: Kind) {
        let weak = Rc::downgrade(self);
        let mut ticks = 0u32;
        glib::timeout_add_local(Duration::from_millis(500), move || {
            let Some(ui) = weak.upgrade() else {
                return glib::ControlFlow::Break;
            };
            if !matches!(*ui.state.borrow(), State::Installing(..)) {
                return glib::ControlFlow::Break;
            }
            ticks += 1;
            let status = read_status(Some(since));
            let next = status.as_ref().and_then(|s| finished(s, kind));
            if let Some(next) = next {
                ui.show(next);
                return glib::ControlFlow::Break;
            }
            ui.progress_from(status.as_ref());
            ui.cancel.set_visible(cancellable(status.as_ref()));
            // The service ended without saying how (killed, crashed): every
            // 2 seconds, after the first 10.
            let unit = unit_of(kind);
            if ticks > 20 && ticks.is_multiple_of(4) && !service_running(unit) {
                ui.show(State::Failed(
                    tr("The update stopped (see journalctl -u {unit}).").replace("{unit}", unit),
                ));
                return glib::ControlFlow::Break;
            }
            glib::ControlFlow::Continue
        });
    }

    /// The progress bar for a status.
    fn progress_from(&self, status: Option<&Status>) {
        let Some(s) = status else {
            self.progress.pulse();
            self.progress.set_text(Some(&tr("Starting…")));
            return;
        };
        let what = phase_text(s);
        match (s.phase.as_str(), s.percent) {
            ("download", Some(p)) => {
                self.progress.set_fraction(f64::from(p) / 100.0);
                self.progress.set_text(Some(&format!("{what} {p}%")));
            }
            _ => {
                self.progress.pulse();
                self.progress.set_text(Some(&what));
            }
        }
        match download_text(s).filter(|_| s.phase == "download") {
            Some(text) => {
                self.detail.set_label(&text);
                self.detail.set_visible(true);
            }
            None => self.detail.set_visible(false),
        }
    }

    /// Move the progress bar while `busy` says so (no percentage known).
    fn pulse_while(self: &Rc<Self>, busy: fn(&State) -> bool) {
        let weak = Rc::downgrade(self);
        glib::timeout_add_local(Duration::from_millis(150), move || {
            let Some(ui) = weak.upgrade() else {
                return glib::ControlFlow::Break;
            };
            if !busy(&ui.state.borrow()) {
                return glib::ControlFlow::Break;
            }
            ui.progress.pulse();
            glib::ControlFlow::Continue
        });
    }

    /// The preferences: channel and how often to look for updates.
    fn preferences(self: &Rc<Self>) {
        let ui = self.clone();
        glib::spawn_future_local(async move {
            let channel = current_channel().await;
            let interval = current_interval();
            let dialog = adw::PreferencesDialog::new();
            dialog.set_title(&tr("Preferences"));
            let page = adw::PreferencesPage::new();
            let group = adw::PreferencesGroup::builder()
                .title(tr("Updates"))
                .description(tr(
                    "Changing these settings asks for the password of an administrator.",
                ))
                .build();

            let channels = gtk::StringList::new(&[&tr("Stable"), &tr("Testing")]);
            let channel_row = adw::ComboRow::builder()
                .title(tr("Channel"))
                .subtitle(tr("Stable: fixed versions. Testing: what comes next."))
                .model(&channels)
                .build();
            if let Some(i) = CHANNELS.iter().position(|c| *c == channel) {
                channel_row.set_selected(i as u32);
            }
            let intervals = gtk::StringList::new(&[
                &tr("Every 6 hours"),
                &tr("Every day"),
                &tr("Every week"),
                &tr("Never (only by hand)"),
            ]);
            let interval_row = adw::ComboRow::builder()
                .title(tr("Look for updates"))
                .model(&intervals)
                .build();
            if let Some(i) = INTERVALS.iter().position(|v| *v == interval) {
                interval_row.set_selected(i as u32);
            }
            group.add(&channel_row);
            group.add(&interval_row);
            page.add(&group);
            dialog.add(&page);

            let ui_for_channel = ui.clone();
            apply_on_change(&dialog, &channel_row, move |i| {
                let ui = ui_for_channel.clone();
                CHANNELS.get(i as usize).map(|name| {
                    (
                        format!("xeeonos-update-channel@{name}.service"),
                        Box::new(move || {
                            // What the new channel offers.
                            if !matches!(*ui.state.borrow(), State::Installing(..)) {
                                ui.check();
                            }
                        }) as Box<dyn Fn()>,
                    )
                })
            });
            apply_on_change(&dialog, &interval_row, |i| {
                INTERVALS.get(i as usize).map(|v| {
                    (
                        format!("xeeonos-update-check-interval@{v}.service"),
                        Box::new(|| {}) as Box<dyn Fn()>,
                    )
                })
            });
            dialog.present(Some(&ui.window));
        });
    }
}

/// When `row` changes: start the unit `unit_for` names for the new choice;
/// if it fails, go back to the previous choice and say why; else run the
/// returned action.
fn apply_on_change(
    dialog: &adw::PreferencesDialog,
    row: &adw::ComboRow,
    unit_for: impl Fn(u32) -> Option<(String, Box<dyn Fn()>)> + 'static,
) {
    let applied = Rc::new(RefCell::new(row.selected()));
    let unit_for = Rc::new(unit_for);
    row.connect_selected_notify(glib::clone!(
        #[weak]
        dialog,
        move |row| {
            let i = row.selected();
            if i == *applied.borrow() {
                return;
            }
            let Some((unit, then)) = unit_for(i) else {
                return;
            };
            let row = row.clone();
            let applied = applied.clone();
            glib::spawn_future_local(async move {
                row.set_sensitive(false);
                match run_unit(&unit).await {
                    Ok(()) => {
                        *applied.borrow_mut() = i;
                        dialog.add_toast(adw::Toast::new(&tr("Saved")));
                        then();
                    }
                    Err(e) => {
                        let old = *applied.borrow();
                        row.set_selected(old);
                        dialog.add_toast(adw::Toast::new(&e));
                    }
                }
                row.set_sensitive(true);
            });
        }
    ));
}

fn unit_of(kind: Kind) -> &'static str {
    match kind {
        Kind::System => SERVICE,
        Kind::Extensions => EXT_SERVICE,
    }
}

/// The state an update ends in, from its status (None: still running).
fn finished(s: &Status, kind: Kind) -> Option<State> {
    match s.phase.as_str() {
        "done" if kind == Kind::System => Some(State::DoneSystem(s.version.clone())),
        "done" => Some(State::DoneExtensions(
            s.detail.split_whitespace().map(str::to_string).collect(),
        )),
        "up-to-date" => Some(State::UpToDate),
        "failed" => Some(State::Failed(s.detail.clone())),
        "waiting" => Some(State::Waiting(s.version.clone(), s.detail.clone())),
        _ => None,
    }
}

/// What the progress bar says for a phase.
fn phase_text(s: &Status) -> String {
    match (s.phase.as_str(), item_text(&s.item)) {
        ("check", _) => tr("Checking the version…"),
        // A delta update: which parts of the new version are already here.
        ("prepare", _) => tr("Comparing with the installed version…"),
        ("download", Some(item)) => tr("Downloading {item}…").replace("{item}", &item),
        ("download", None) => tr("Downloading…"),
        ("verify", _) => tr("Checking the files…"),
        ("install", _) => tr("Installing…"),
        _ => "…".into(),
    }
}

fn reboot() {
    let _ = gio::Subprocess::newv(
        &["systemctl".as_ref(), "reboot".as_ref()],
        gio::SubprocessFlags::NONE,
    );
}

/// Where the app opens: an update running (opened again while it runs), a
/// new version installed and waiting for the restart, or a fresh check.
fn first_state() -> State {
    if service_running(SERVICE) {
        return State::Installing(SystemTime::UNIX_EPOCH, Kind::System);
    }
    if service_running(EXT_SERVICE) {
        return State::Installing(SystemTime::UNIX_EPOCH, Kind::Extensions);
    }
    if let Some(s) = read_status(None)
        && s.phase == "done"
        && !s.version.is_empty()
        && s.version != running_version()
    {
        return State::DoneSystem(s.version);
    }
    State::Checking
}

/// What the notification says (key, title, body): a new version first;
/// else new builds of system extensions. The key keeps each one from being
/// shown twice.
fn notification_for(
    available: Option<&str>,
    ext_note: Option<&str>,
) -> Option<(String, String, String)> {
    if let Some(v) = available.map(str::trim).filter(|v| !v.is_empty()) {
        return Some((
            format!("system {v}"),
            tr("XeeonOS {version} is available").replace("{version}", v),
            tr("Open XeeonOS Updates to install it."),
        ));
    }
    let note = ext_note?;
    let list = parse_ext_note(note);
    if list.is_empty() {
        return None;
    }
    let names: Vec<&str> = list.iter().map(|(n, _)| n.as_str()).collect();
    Some((
        format!("extensions {}", note.trim().replace('\n', ";")),
        tr("System extension updates available"),
        tr("New builds of: {names}.").replace("{names}", &names.join(", ")),
    ))
}

/// `--notify`: a notification for what the background check found, once.
fn notify(app: &adw::Application) {
    let available = fs::read_to_string(AVAILABLE).ok();
    let ext_note = fs::read_to_string(EXT_AVAILABLE).ok();
    let Some((key, title, body)) = notification_for(available.as_deref(), ext_note.as_deref())
    else {
        return;
    };
    let seen = glib::user_data_dir().join("xeeonos/update-notified");
    if fs::read_to_string(&seen).is_ok_and(|v| v.trim() == key) {
        return;
    }
    if app.register(gio::Cancellable::NONE).is_err() {
        return;
    }
    let n = gio::Notification::new(&title);
    n.set_body(Some(&body));
    n.set_default_action("app.activate");
    n.add_button(&tr("Open"), "app.activate");
    app.send_notification(Some("update-available"), &n);
    if let Some(dir) = seen.parent() {
        let _ = fs::create_dir_all(dir);
    }
    let _ = fs::write(&seen, format!("{key}\n"));
}

fn main() -> glib::ExitCode {
    // SAFETY: at the very start, before any other thread exists.
    unsafe {
        gettextrs::setlocale(gettextrs::LocaleCategory::LcAll, "");
    }
    let _ = gettextrs::bindtextdomain(DOMAIN, LOCALE_DIR);
    let _ = gettextrs::bind_textdomain_codeset(DOMAIN, "UTF-8");
    let _ = gettextrs::textdomain(DOMAIN);

    let app = adw::Application::builder().application_id(APP_ID).build();
    if std::env::args().any(|a| a == "--notify") {
        notify(&app);
        return glib::ExitCode::SUCCESS;
    }

    let activate = gio::SimpleAction::new("activate", None);
    activate.connect_activate(glib::clone!(
        #[weak]
        app,
        move |_, _| app.activate()
    ));
    app.add_action(&activate);

    app.connect_activate(|app| {
        if let Some(window) = app.active_window() {
            window.present();
            return;
        }
        let ui = Ui::new(app);
        // The window keeps the Ui alive (its timers hold only weak references).
        let keep = ui.clone();
        ui.window.connect_close_request(move |_| {
            let _ = &keep;
            glib::Propagation::Proceed
        });
        let preferences = gio::SimpleAction::new("preferences", None);
        let weak = Rc::downgrade(&ui);
        preferences.connect_activate(move |_, _| {
            if let Some(ui) = weak.upgrade() {
                ui.preferences();
            }
        });
        app.add_action(&preferences);
        let recovery = gio::SimpleAction::new("recovery", None);
        let weak = Rc::downgrade(&ui);
        recovery.connect_activate(move |_, _| {
            if let Some(ui) = weak.upgrade() {
                ui.restart_into_recovery();
            }
        });
        app.add_action(&recovery);
        match first_state() {
            State::Installing(since, kind) => {
                ui.show(State::Installing(since, kind));
                ui.follow(since, kind);
            }
            State::Checking => ui.check(),
            other => ui.show(other),
        }
        ui.window.present();
    });
    app.run()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_file() {
        let s = parse_status(
            "phase=download\nversion=26.12.2\npercent=48\ndetail=a = b\nitem=rocm 2/3\n",
        );
        assert_eq!(s.phase, "download");
        assert_eq!(s.version, "26.12.2");
        assert_eq!(s.percent, Some(48));
        assert_eq!(s.detail, "a = b");
        assert_eq!(item_text(&s.item).as_deref(), Some("rocm (2 of 3)"));
        assert_eq!(phase_text(&s), "Downloading rocm (2 of 3)…");
        assert_eq!(parse_status("phase=install\n").percent, None);
        assert!(cancellable(None));
        assert!(cancellable(Some(&s)));
        assert!(!cancellable(Some(&parse_status("phase=install\n"))));
        assert_eq!(
            finished(
                &parse_status("phase=done\ndetail=rocm amdgpu\n"),
                Kind::Extensions
            ),
            Some(State::DoneExtensions(vec!["rocm".into(), "amdgpu".into()]))
        );
        assert_eq!(
            finished(&parse_status("phase=done\ndetail=\n"), Kind::Extensions),
            Some(State::DoneExtensions(vec![]))
        );
    }

    #[test]
    fn check_output() {
        assert_eq!(
            parse_check(
                "Checking ghcr.io/ivansollazzo/xeeonos:26.12.1...\nXeeonOS 26.12.2 is \
                 available (running: 26.12.1). Install it with: sudo xctl update\n"
            )
            .as_deref(),
            Some("26.12.2")
        );
        assert_eq!(parse_check("XeeonOS 26.12.1 is up to date.\n"), None);
        assert_eq!(
            parse_ext_check(
                "Checking x...\nExtension rocm: can be updated (newer build)\n\
                 Extension docker: can be updated (not downloaded)\n\
                 Update them with: sudo xctl update --extensions\n"
            ),
            vec![
                ("rocm".to_string(), "newer build".to_string()),
                ("docker".to_string(), "not downloaded".to_string())
            ]
        );
        assert_eq!(
            xctl_error("xctl: curl failed: no network\n"),
            "curl failed: no network"
        );
    }

    #[test]
    fn notifications() {
        let (key, title, _) =
            notification_for(Some("26.12.2\n"), Some("rocm newer build\n")).unwrap();
        assert_eq!(key, "system 26.12.2");
        assert_eq!(title, "XeeonOS 26.12.2 is available");
        let (key, title, body) =
            notification_for(None, Some("rocm newer build\ndocker not downloaded\n")).unwrap();
        assert_eq!(key, "extensions rocm newer build;docker not downloaded");
        assert_eq!(title, "System extension updates available");
        assert_eq!(body, "New builds of: rocm, docker.");
        assert_eq!(notification_for(Some(""), Some("")), None);
        assert_eq!(notification_for(None, None), None);
    }

    #[test]
    fn download_line() {
        let s = parse_status("phase=download\nbytes=812000000\ntotal=1674000000\nrate=9800000\n");
        assert_eq!(
            download_text(&s).as_deref(),
            Some("812 MB of 1674 MB · 9.8 MB/s · 1:27 left")
        );
        assert_eq!(download_text(&parse_status("phase=install\n")), None);
    }

    #[test]
    fn notes() {
        assert_eq!(
            notes_url("26.12.2").as_deref(),
            Some("https://github.com/ivansollazzo/xeeonos/releases/tag/v26.12.2")
        );
        assert_eq!(notes_url("26.12-testing.215"), None);
    }
}
