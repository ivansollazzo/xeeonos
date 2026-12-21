//! The Updates section: whether a new version of XeeonOS, or new builds of
//! the system extensions turned on, are out, and installing them with a
//! progress bar (docs/control-panel.md).
//!
//! It does no update work itself; `xctl` does:
//! - looking: `xctl update --check`, then (if the system is up to date)
//!   `xctl update --extensions --check` (no root needed);
//! - installing: systemd starts xeeonos-update.service (`xctl update`:
//!   system and extensions) or xeeonos-update-extensions.service (`xctl
//!   update --extensions`), as root. polkit lets an administrator do it
//!   without a password (50-xeeonos-update.rules); anyone else is asked for
//!   one. xctl writes what it is doing into /run/xeeonos-update/status, read
//!   twice a second for the progress bar. Closing the window does not stop
//!   the update; opening it again picks it up.
//! - preferences: the channel (xeeonos-update-channel@<name>.service) and
//!   how often to look (xeeonos-update-check-interval@<6h|1d|7d|off>.service),
//!   through polkit as well.

use std::cell::RefCell;
use std::fs;
use std::rc::Rc;
use std::time::{Duration, SystemTime};

use adw::prelude::*;
use gettextrs::gettext as tr;
use gtk::{gio, glib};

use crate::system::{
    Status, XCTL, download_text, read_status, reboot, run, run_unit, running_version,
    service_running, start_unit, stop_unit,
};

pub const SERVICE: &str = "xeeonos-update.service";
pub const EXT_SERVICE: &str = "xeeonos-update-extensions.service";
pub const STATUS: &str = "/run/xeeonos-update/status";
/// Written by the background check (as root).
pub const AVAILABLE: &str = "/var/lib/xeeonos/update-available";
pub const EXT_AVAILABLE: &str = "/var/lib/xeeonos/extensions-update-available";
/// Written by `xctl update` (as root): the version installed that waits for
/// a restart.
pub const INSTALLED: &str = "/var/lib/xeeonos/update-installed";
/// Written by xctl (as root): the extensions whose change (turned on, off
/// or updated) waits for a restart. Gone with the restart.
pub const EXT_RESTART: &str = "/run/xeeonos/extensions-restart";
const TIMER: &str = "xeeonos-update-check.timer";
const INTERVAL_DROP_IN: &str =
    "/etc/systemd/system/xeeonos-update-check.timer.d/xeeonos-interval.conf";
const RELEASES: &str = "https://github.com/xeeonos/core/releases/tag/v";
const CHANNELS: [&str; 2] = ["stable", "testing"];
const INTERVALS: [&str; 4] = ["6h", "1d", "7d", "off"];

/// What is installed: a new version (with its extensions), or only new
/// builds of the extensions.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    System,
    Extensions,
}

/// A system extension with a newer build: its name and why.
type Stale = (String, String);

/// What the section shows.
#[derive(Clone, Debug, PartialEq)]
pub enum State {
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

impl State {
    /// Something for the person to do or watch: the dot in the sidebar.
    fn wants_attention(&self) -> bool {
        match self {
            State::System(_)
            | State::Extensions(_)
            | State::Installing(..)
            | State::DoneSystem(_) => true,
            State::DoneExtensions(later) => !later.is_empty(),
            _ => false,
        }
    }
}

/// The version `xctl update --check` found, if newer.
pub fn parse_check(out: &str) -> Option<String> {
    // "XeeonOS 26.12.2 is available (running: 26.12.1). ..."
    out.lines().find_map(|line| {
        let rest = line.strip_prefix("XeeonOS ")?;
        let (version, _) = rest.split_once(" is available")?;
        Some(version.to_string())
    })
}

/// The version `xctl update --check` found installed, waiting for a restart.
pub fn parse_installed(out: &str) -> Option<String> {
    // "XeeonOS 26.12.2 is installed. Restart to start using it."
    out.lines().find_map(|line| {
        let rest = line.strip_prefix("XeeonOS ")?;
        let (version, _) = rest.split_once(" is installed")?;
        Some(version.to_string())
    })
}

/// The extensions `xctl update --extensions --check` found.
pub fn parse_ext_check(out: &str) -> Vec<Stale> {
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
pub fn parse_ext_note(text: &str) -> Vec<Stale> {
    text.lines()
        .filter_map(|l| {
            let (name, why) = l.split_once(' ').unwrap_or((l, ""));
            (!name.is_empty()).then(|| (name.to_string(), why.to_string()))
        })
        .collect()
}

/// The version installed that waits for a restart, if any.
pub fn installed_waiting() -> Option<String> {
    let v = fs::read_to_string(INSTALLED).ok()?;
    let v = v.trim();
    (!v.is_empty() && v != running_version()).then(|| v.to_string())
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
pub fn notes_url(version: &str) -> Option<String> {
    (!version.contains('-')).then(|| format!("{RELEASES}{version}"))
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

/// An error of xctl, without its name in front.
fn xctl_error(errors: &str) -> String {
    xeeonos_apps_common::xctl_message(errors).unwrap_or_else(|| tr("Could not look for updates."))
}

/// Can the update still be cancelled? Until it starts writing (the new
/// /usr, or an extension): stopping it then would leave that half written.
fn cancellable(status: Option<&Status>) -> bool {
    !matches!(
        status.map(|s| s.phase.as_str()),
        Some("install" | "done" | "failed" | "up-to-date" | "waiting")
    )
}

/// The channel followed now (`xctl channel`: "testing (...)").
async fn current_channel() -> String {
    let (_, out, _) = run(&[XCTL, "channel"]).await;
    out.split_whitespace()
        .next()
        .unwrap_or_default()
        .to_string()
}

/// The channel, for people.
fn channel_name(channel: &str) -> String {
    match channel {
        "stable" => tr("Stable"),
        "testing" => tr("Testing"),
        other => other.to_string(),
    }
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

/// A check mark in a circle (shipped with the app: Adwaita has none).
const UP_TO_DATE_ICON: &str = "xeeonos-up-to-date-symbolic";

pub struct Updates {
    /// The section, for the content side of the window.
    pub page: adw::NavigationPage,
    toasts: adw::ToastOverlay,
    status: adw::StatusPage,
    /// Turns while the system is checked or an update starts; a real
    /// download shows the progress bar instead.
    spinner: gtk::Spinner,
    /// What is being done, under the spinner or the bar.
    phase: gtk::Label,
    progress: gtk::ProgressBar,
    detail: gtk::Label,
    list: gtk::ListBox,
    notes: gtk::LinkButton,
    main: gtk::Button,
    cancel: gtk::Button,
    state: RefCell<State>,
    channel: RefCell<String>,
    checked: RefCell<Option<glib::DateTime>>,
    /// Shows or hides the dot next to Updates in the sidebar.
    attention: Box<dyn Fn(bool)>,
}

impl Updates {
    pub fn new(toasts: &adw::ToastOverlay, attention: impl Fn(bool) + 'static) -> Rc<Updates> {
        let status = adw::StatusPage::builder()
            .icon_name("software-update-available-symbolic")
            .vexpand(true)
            .build();
        let spinner = gtk::Spinner::builder()
            .width_request(32)
            .height_request(32)
            .halign(gtk::Align::Center)
            .visible(false)
            .build();
        let phase = gtk::Label::builder()
            .wrap(true)
            .justify(gtk::Justification::Center)
            .css_classes(["dim-label"])
            .visible(false)
            .build();
        let progress = gtk::ProgressBar::builder().visible(false).build();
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
        column.append(&spinner);
        column.append(&progress);
        column.append(&phase);
        column.append(&detail);
        column.append(&notes);
        column.append(&main);
        column.append(&cancel);
        status.set_child(Some(&column));

        let header = adw::HeaderBar::new();
        header.pack_end(
            &gtk::Button::builder()
                .icon_name("emblem-system-symbolic")
                .action_name("win.update-preferences")
                .tooltip_text(tr("Update Preferences"))
                .build(),
        );
        let view = adw::ToolbarView::new();
        view.add_top_bar(&header);
        view.set_content(Some(
            &gtk::ScrolledWindow::builder()
                .hscrollbar_policy(gtk::PolicyType::Never)
                .child(&status)
                .build(),
        ));
        let page = adw::NavigationPage::builder()
            .title(tr("Updates"))
            .tag("updates")
            .child(&view)
            .build();

        let ui = Rc::new(Updates {
            page,
            toasts: toasts.clone(),
            status,
            spinner,
            phase,
            progress,
            detail,
            list,
            notes,
            main,
            cancel,
            state: RefCell::new(State::Checking),
            channel: RefCell::new(String::new()),
            checked: RefCell::new(None),
            attention: Box::new(attention),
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
        let weak = Rc::downgrade(&ui);
        glib::spawn_future_local(async move {
            let channel = current_channel().await;
            if let Some(ui) = weak.upgrade() {
                *ui.channel.borrow_mut() = channel;
                let state = ui.state.borrow().clone();
                ui.show(state);
            }
        });
        ui
    }

    /// Where the section opens: an update running (opened again while it
    /// runs), a new version installed and waiting for the restart, or a
    /// fresh check.
    pub fn start(self: &Rc<Self>) {
        let state = if service_running(SERVICE) {
            State::Installing(SystemTime::UNIX_EPOCH, Kind::System)
        } else if service_running(EXT_SERVICE) {
            State::Installing(SystemTime::UNIX_EPOCH, Kind::Extensions)
        } else if let Some(v) = installed_waiting() {
            State::DoneSystem(v)
        } else if let Some(s) = read_status(STATUS, None)
            && s.phase == "done"
            && !s.version.is_empty()
            && s.version != running_version()
        {
            State::DoneSystem(s.version)
        } else {
            State::Checking
        };
        match state {
            State::Installing(since, kind) => {
                self.show(State::Installing(since, kind));
                self.follow(since, kind);
            }
            State::Checking => self.check(),
            other => self.show(other),
        }
    }

    /// "Version 26.12.5 · Stable channel".
    fn version_line(&self) -> String {
        let current = running_version();
        let channel = self.channel.borrow();
        if channel.is_empty() {
            tr("Version {version}").replace("{version}", &current)
        } else {
            tr("Version {version} · {channel} channel")
                .replace("{version}", &current)
                .replace("{channel}", &channel_name(&channel))
        }
    }

    /// Show `state`.
    fn show(&self, state: State) {
        let current = running_version();
        let version_line = self.version_line();
        let (title, description, button): (String, String, Option<String>) = match &state {
            State::Checking => (tr("Looking for updates…"), version_line, None),
            State::UpToDate => {
                let mut text = version_line;
                if let Some(when) = self.checked.borrow().as_ref()
                    && let Ok(clock) = when.format("%H:%M")
                {
                    text.push('\n');
                    text.push_str(&tr("Last checked at {time}").replace("{time}", &clock));
                }
                (tr("XeeonOS is up to date"), text, Some(tr("Check Again")))
            }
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
        self.status.set_title(&title);
        self.status.set_description(Some(&description));
        self.status.set_icon_name(Some(match &state {
            State::UpToDate => UP_TO_DATE_ICON,
            State::DoneSystem(_) => "system-reboot-symbolic",
            State::DoneExtensions(l) if !l.is_empty() => "system-reboot-symbolic",
            State::DoneExtensions(_) => UP_TO_DATE_ICON,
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
        // Busy: the spinner turns until a download says how far it is.
        self.spinner.set_visible(busy);
        self.spinner.set_spinning(busy);
        self.progress.set_visible(false);
        self.progress.set_fraction(0.0);
        self.phase
            .set_visible(matches!(state, State::Installing(..)));
        self.phase.set_label(&tr("Starting…"));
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
        (self.attention)(state.wants_attention());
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
    pub fn check(self: &Rc<Self>) {
        if matches!(*self.state.borrow(), State::Installing(..)) {
            return;
        }
        if let Some(v) = installed_waiting() {
            self.show(State::DoneSystem(v));
            return;
        }
        self.show(State::Checking);
        let ui = self.clone();
        glib::spawn_future_local(async move {
            let (ok, out, errors) = run(&[XCTL, "update", "--check"]).await;
            let state = if !ok {
                State::Failed(xctl_error(&errors))
            } else if let Some(v) = parse_installed(&out) {
                State::DoneSystem(v)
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
            *ui.checked.borrow_mut() = glib::DateTime::now_local().ok();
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
            if !cancellable(read_status(STATUS, None).as_ref()) {
                return;
            }
            match stop_unit(unit_of(kind)).await {
                Ok(()) => {
                    *ui.state.borrow_mut() = State::Checking;
                    ui.check();
                }
                Err(e) => {
                    ui.cancel.set_sensitive(true);
                    ui.toasts.add_toast(adw::Toast::new(&e));
                }
            }
        });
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
            let status = read_status(STATUS, Some(since));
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

    /// The spinner or the progress bar for a status: the bar only once a
    /// download says how far it is.
    fn progress_from(&self, status: Option<&Status>) {
        let Some(s) = status else {
            self.phase.set_label(&tr("Starting…"));
            return;
        };
        let what = phase_text(s);
        let percent = s.percent.filter(|_| s.phase == "download");
        self.spinner.set_visible(percent.is_none());
        self.spinner.set_spinning(percent.is_none());
        self.progress.set_visible(percent.is_some());
        match percent {
            Some(p) => {
                self.progress.set_fraction(f64::from(p) / 100.0);
                self.phase.set_label(&format!("{what} {p}%"));
            }
            None => self.phase.set_label(&what),
        }
        match download_text(s).filter(|_| s.phase == "download") {
            Some(text) => {
                self.detail.set_label(&text);
                self.detail.set_visible(true);
            }
            None => self.detail.set_visible(false),
        }
    }

    /// The update preferences: channel and how often to look for updates.
    pub fn preferences(self: &Rc<Self>) {
        let ui = self.clone();
        glib::spawn_future_local(async move {
            let channel = current_channel().await;
            let interval = current_interval();
            let dialog = adw::PreferencesDialog::new();
            dialog.set_title(&tr("Update Preferences"));
            dialog.set_content_height(320);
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
                            *ui.channel.borrow_mut() = name.to_string();
                            ui.check();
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
            dialog.present(Some(&ui.page));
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
pub fn phase_text(s: &Status) -> String {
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

/// What the notification says (key, title, body): a new version installed
/// and waiting for a restart first, then extensions waiting for a restart,
/// then a new version to install; else new builds of system extensions. The
/// key keeps each one from being shown twice.
pub fn notification_for(
    installed: Option<&str>,
    ext_restart: Option<&str>,
    available: Option<&str>,
    ext_note: Option<&str>,
) -> Option<(String, String, String)> {
    if let Some(v) = installed.map(str::trim).filter(|v| !v.is_empty()) {
        return Some((
            format!("installed {v}"),
            tr("XeeonOS {version} is ready").replace("{version}", v),
            tr("Restart the computer to start using it."),
        ));
    }
    let restart: Vec<&str> = ext_restart.unwrap_or_default().split_whitespace().collect();
    if !restart.is_empty() {
        return Some((
            format!("restart {}", restart.join(" ")),
            tr("System extensions are ready"),
            tr("Restart the computer to finish the changes to: {names}.")
                .replace("{names}", &restart.join(", ")),
        ));
    }
    if let Some(v) = available.map(str::trim).filter(|v| !v.is_empty()) {
        return Some((
            format!("system {v}"),
            tr("XeeonOS {version} is available").replace("{version}", v),
            tr("Open XeeonOS Control Panel to install it."),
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

/// `--notify`: a notification for what the background check found, or for
/// a new version installed and waiting for a restart, once each.
pub fn notify(app: &adw::Application) {
    let installed = installed_waiting();
    let ext_restart = fs::read_to_string(EXT_RESTART).ok();
    let available = fs::read_to_string(AVAILABLE).ok();
    let ext_note = fs::read_to_string(EXT_AVAILABLE).ok();
    let Some((key, title, body)) = notification_for(
        installed.as_deref(),
        ext_restart.as_deref(),
        available.as_deref(),
        ext_note.as_deref(),
    ) else {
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
    if key.starts_with("installed ") || key.starts_with("restart ") {
        n.add_button(&tr("Restart Now"), "app.reboot");
    } else {
        n.add_button(&tr("Open"), "app.activate");
    }
    app.send_notification(Some("update-available"), &n);
    if let Some(dir) = seen.parent() {
        let _ = fs::create_dir_all(dir);
    }
    let _ = fs::write(&seen, format!("{key}\n"));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::system::parse_status;

    #[test]
    fn status_file() {
        let s = parse_status("phase=download\nversion=26.12.2\npercent=48\nitem=rocm 2/3\n");
        assert_eq!(item_text(&s.item).as_deref(), Some("rocm (2 of 3)"));
        assert_eq!(phase_text(&s), "Downloading rocm (2 of 3)…");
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
                "Checking ghcr.io/xeeonos/core:26.12.1...\nXeeonOS 26.12.2 is \
                 available (running: 26.12.1). Install it with: sudo xctl update\n"
            )
            .as_deref(),
            Some("26.12.2")
        );
        assert_eq!(parse_check("XeeonOS 26.12.1 is up to date.\n"), None);
        assert_eq!(
            parse_installed("XeeonOS 26.12.2 is installed. Restart to start using it.\n")
                .as_deref(),
            Some("26.12.2")
        );
        assert_eq!(parse_installed("XeeonOS 26.12.1 is up to date.\n"), None);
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
            notification_for(Some("26.12.3\n"), Some("rocm\n"), Some("26.12.2\n"), None).unwrap();
        assert_eq!(key, "installed 26.12.3");
        assert_eq!(title, "XeeonOS 26.12.3 is ready");
        let (key, title, body) =
            notification_for(None, Some("rocm amdgpu\n"), Some("26.12.2\n"), None).unwrap();
        assert_eq!(key, "restart rocm amdgpu");
        assert_eq!(title, "System extensions are ready");
        assert_eq!(
            body,
            "Restart the computer to finish the changes to: rocm, amdgpu."
        );
        let (key, title, _) = notification_for(
            None,
            Some(""),
            Some("26.12.2\n"),
            Some("rocm newer build\n"),
        )
        .unwrap();
        assert_eq!(key, "system 26.12.2");
        assert_eq!(title, "XeeonOS 26.12.2 is available");
        let (key, title, body) = notification_for(
            None,
            None,
            None,
            Some("rocm newer build\ndocker not downloaded\n"),
        )
        .unwrap();
        assert_eq!(key, "extensions rocm newer build;docker not downloaded");
        assert_eq!(title, "System extension updates available");
        assert_eq!(body, "New builds of: rocm, docker.");
        assert_eq!(
            notification_for(Some(""), Some(""), Some(""), Some("")),
            None
        );
        assert_eq!(notification_for(None, None, None, None), None);
    }

    #[test]
    fn notes() {
        assert_eq!(
            notes_url("26.12.2").as_deref(),
            Some("https://github.com/xeeonos/core/releases/tag/v26.12.2")
        );
        assert_eq!(notes_url("26.12-testing.215"), None);
    }
}
