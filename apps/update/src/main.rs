//! Aggiornamento XeeonOS: the app that shows whether a new version of
//! XeeonOS is out and installs it, with a progress bar (docs/update-app.md).
//!
//! It never runs as root and does no update work itself; `xctl` does:
//! - looking for a new version: `xctl update --check` (no root needed);
//! - installing: the app asks systemd to start xeeonos-update.service
//!   (`xctl update`, as root). polkit lets an administrator do it without a
//!   password (50-xeeonos-update.rules); anyone else is asked for one.
//!   xctl writes what it is doing into /run/xeeonos-update/status, which the
//!   app reads twice a second for the progress bar. Closing the app does not
//!   stop the update; opening it again picks it up.
//! - `xeeonos-update --notify` (a user service, when the daily check of
//!   xeeonos-update-check.timer finds a new version): a notification
//!   "È disponibile XeeonOS <version>" that opens the app.

use std::cell::RefCell;
use std::fs;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::{Duration, SystemTime};

use adw::prelude::*;
use gtk::{gio, glib};

const APP_ID: &str = "io.github.ivansollazzo.XeeonosUpdate";
const SERVICE: &str = "xeeonos-update.service";
const STATUS: &str = "/run/xeeonos-update/status";
/// Written by the daily check (xctl update --check, as root).
const AVAILABLE: &str = "/var/lib/xeeonos/update-available";
const OS_RELEASE: &str = "/usr/lib/os-release";
const XCTL: &str = "/usr/bin/xctl";
const RELEASES: &str = "https://github.com/ivansollazzo/xeeonos/releases/tag/v";

/// What the window shows.
#[derive(Clone, Debug, PartialEq)]
enum State {
    Checking,
    UpToDate,
    Available(String),
    /// The update is running, started at that time (older status files are
    /// left over from a previous one).
    Installing(SystemTime),
    Done(String),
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

/// What `xctl update --check` printed, as a state.
fn parse_check(ok: bool, out: &str, errors: &str) -> State {
    if !ok {
        let msg = errors.trim().trim_start_matches("xctl: ");
        return State::Failed(if msg.is_empty() {
            "Impossibile cercare aggiornamenti.".into()
        } else {
            msg.to_string()
        });
    }
    for line in out.lines() {
        // "XeeonOS 26.12.2 is available (running: 26.12.1). ..."
        if let Some(rest) = line.strip_prefix("XeeonOS ")
            && let Some((version, _)) = rest.split_once(" is available")
        {
            return State::Available(version.to_string());
        }
    }
    State::UpToDate
}

/// "812 MB di 1674 MB · 9,8 MB/s · ancora 1:28" for a download.
fn download_text(s: &Status) -> Option<String> {
    const MB: f64 = 1_000_000.0;
    let bytes = s.bytes?;
    let mut text = match s.total {
        Some(total) => format!("{:.0} MB di {:.0} MB", bytes as f64 / MB, total as f64 / MB),
        None => format!("{:.0} MB", bytes as f64 / MB),
    };
    if let Some(rate) = s.rate.filter(|r| *r > 0) {
        text.push_str(&format!(" · {:.1} MB/s", rate as f64 / MB).replace('.', ","));
        if let Some(total) = s.total {
            let left = total.saturating_sub(bytes) / rate;
            text.push_str(&format!(" · ancora {}:{:02}", left / 60, left % 60));
        }
    }
    Some(text)
}

/// Release notes exist for stable versions (YY.MM.S) only.
fn notes_url(version: &str) -> Option<String> {
    (!version.contains('-')).then(|| format!("{RELEASES}{version}"))
}

struct Ui {
    window: adw::ApplicationWindow,
    page: adw::StatusPage,
    progress: gtk::ProgressBar,
    detail: gtk::Label,
    notes: gtk::LinkButton,
    main: gtk::Button,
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
        let notes = gtk::LinkButton::builder()
            .label("Novità di questa versione")
            .visible(false)
            .build();
        let main = gtk::Button::builder()
            .halign(gtk::Align::Center)
            .css_classes(["pill", "suggested-action"])
            .build();
        let column = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(18)
            .halign(gtk::Align::Center)
            .width_request(320)
            .build();
        column.append(&progress);
        column.append(&detail);
        column.append(&notes);
        column.append(&main);
        page.set_child(Some(&column));

        let view = adw::ToolbarView::new();
        view.add_top_bar(&adw::HeaderBar::new());
        view.set_content(Some(&page));
        let window = adw::ApplicationWindow::builder()
            .application(app)
            .title("Aggiornamento XeeonOS")
            .default_width(520)
            .default_height(480)
            .content(&view)
            .build();

        let ui = Rc::new(Ui {
            window,
            page,
            progress,
            detail,
            notes,
            main,
            state: RefCell::new(State::Checking),
        });
        let weak = Rc::downgrade(&ui);
        ui.main.connect_clicked(move |_| {
            if let Some(ui) = weak.upgrade() {
                ui.clicked();
            }
        });
        ui
    }

    /// Show `state`.
    fn show(&self, state: State) {
        let current = running_version();
        let (title, description, button): (String, String, Option<&str>) = match &state {
            State::Checking => (
                "Ricerca aggiornamenti…".into(),
                format!("XeeonOS {current}"),
                None,
            ),
            State::UpToDate => (
                "XeeonOS è aggiornato".into(),
                format!("Versione {current}"),
                Some("Cerca di nuovo"),
            ),
            State::Available(v) => (
                format!("È disponibile XeeonOS {v}"),
                format!(
                    "Versione attuale: {current}. L'aggiornamento si installa mentre \
                     usi il computer e diventa attivo al prossimo riavvio."
                ),
                Some("Installa"),
            ),
            State::Installing(_) => (
                "Aggiornamento in corso…".into(),
                "Puoi continuare a usare il computer, anche chiudendo questa finestra.".into(),
                None,
            ),
            State::Done(v) => (
                format!("XeeonOS {v} è pronto"),
                "Riavvia il computer per iniziare a usarlo.".into(),
                Some("Riavvia ora"),
            ),
            State::Waiting(v, ext) => (
                format!("XeeonOS {v} non può ancora essere installato"),
                format!(
                    "Le estensioni attive ({ext}) non sono ancora pronte per questa \
                     versione: di solito arrivano poco dopo. Riprova più tardi."
                ),
                Some("Riprova"),
            ),
            State::Failed(_) => (
                "Aggiornamento non riuscito".into(),
                "Il sistema non è stato modificato.".into(),
                Some("Riprova"),
            ),
        };
        self.page.set_title(&title);
        self.page.set_description(Some(&description));
        self.page.set_icon_name(Some(match &state {
            State::UpToDate => "emblem-ok-symbolic",
            State::Done(_) => "system-reboot-symbolic",
            State::Failed(_) => "dialog-warning-symbolic",
            _ => "software-update-available-symbolic",
        }));
        match button {
            Some(label) => {
                self.main.set_label(label);
                self.main.set_visible(true);
            }
            None => self.main.set_visible(false),
        }
        let busy = matches!(state, State::Checking | State::Installing(_));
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
            State::Available(v) | State::Done(v) => match notes_url(v) {
                Some(url) => {
                    self.notes.set_uri(&url);
                    self.notes.set_visible(true);
                }
                None => self.notes.set_visible(false),
            },
            _ => self.notes.set_visible(false),
        }
        *self.state.borrow_mut() = state;
    }

    fn clicked(self: &Rc<Self>) {
        let state = self.state.borrow().clone();
        match state {
            State::Available(_) => self.install(),
            State::Done(_) => {
                let _ = gio::Subprocess::newv(
                    &["systemctl".as_ref(), "reboot".as_ref()],
                    gio::SubprocessFlags::NONE,
                );
            }
            _ => self.check(),
        }
    }

    /// Look for a new version.
    fn check(self: &Rc<Self>) {
        self.show(State::Checking);
        self.pulse_while(|s| matches!(s, State::Checking));
        let ui = self.clone();
        glib::spawn_future_local(async move {
            let state = match gio::Subprocess::newv(
                &[XCTL.as_ref(), "update".as_ref(), "--check".as_ref()],
                gio::SubprocessFlags::STDOUT_PIPE | gio::SubprocessFlags::STDERR_PIPE,
            ) {
                Ok(p) => match p.communicate_utf8_future(None).await {
                    Ok((out, errors)) => parse_check(
                        p.is_successful(),
                        out.as_deref().unwrap_or(""),
                        errors.as_deref().unwrap_or(""),
                    ),
                    Err(e) => State::Failed(e.to_string()),
                },
                Err(e) => State::Failed(e.to_string()),
            };
            ui.show(state);
        });
    }

    /// Start xeeonos-update.service through systemd (polkit decides).
    fn install(self: &Rc<Self>) {
        let started = SystemTime::now();
        self.show(State::Installing(started));
        self.follow(started);
        let ui = self.clone();
        glib::spawn_future_local(async move {
            let result = async {
                let bus = gio::bus_get_future(gio::BusType::System).await?;
                bus.call_future(
                    Some("org.freedesktop.systemd1"),
                    "/org/freedesktop/systemd1",
                    "org.freedesktop.systemd1.Manager",
                    "StartUnit",
                    Some(&(SERVICE, "replace").to_variant()),
                    None,
                    gio::DBusCallFlags::ALLOW_INTERACTIVE_AUTHORIZATION,
                    -1,
                )
                .await
            }
            .await;
            if let Err(e) = result {
                let msg = if e.matches(gio::DBusError::AccessDenied)
                    || e.message().contains("Interactive authentication required")
                    || e.message().contains("not authorized")
                {
                    "Serve la password di un amministratore.".to_string()
                } else {
                    e.message().to_string()
                };
                ui.show(State::Failed(msg));
            }
        });
    }

    /// Follow the update: read the status file twice a second.
    fn follow(self: &Rc<Self>, since: SystemTime) {
        let weak = Rc::downgrade(self);
        let mut ticks = 0u32;
        glib::timeout_add_local(Duration::from_millis(500), move || {
            let Some(ui) = weak.upgrade() else {
                return glib::ControlFlow::Break;
            };
            if !matches!(*ui.state.borrow(), State::Installing(_)) {
                return glib::ControlFlow::Break;
            }
            ticks += 1;
            let status = read_status(Some(since));
            let next = status.as_ref().and_then(|s| match s.phase.as_str() {
                "done" => Some(State::Done(s.version.clone())),
                "up-to-date" => Some(State::UpToDate),
                "failed" => Some(State::Failed(s.detail.clone())),
                "waiting" => Some(State::Waiting(s.version.clone(), s.detail.clone())),
                _ => None,
            });
            if let Some(next) = next {
                ui.show(next);
                return glib::ControlFlow::Break;
            }
            ui.progress_from(status.as_ref());
            // The service ended without saying how (killed, crashed): every
            // 2 seconds, after the first 10.
            if ticks > 20 && ticks.is_multiple_of(4) && !service_running() {
                ui.show(State::Failed(
                    "L'aggiornamento si è interrotto (vedi journalctl -u xeeonos-update).".into(),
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
            self.progress.set_text(Some("Avvio…"));
            return;
        };
        let what = match s.phase.as_str() {
            "check" => "Controllo della versione…",
            "download" => "Download…",
            "verify" => "Verifica dei file…",
            "install" => "Installazione…",
            _ => "…",
        };
        match (s.phase.as_str(), s.percent) {
            ("download", Some(p)) => {
                self.progress.set_fraction(f64::from(p) / 100.0);
                self.progress.set_text(Some(&format!("{what} {p}%")));
            }
            _ => {
                self.progress.pulse();
                self.progress.set_text(Some(what));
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
}

/// Is xeeonos-update.service starting or running? (A oneshot service is
/// "activating" while it runs, which `is-active --quiet` counts as no.)
fn service_running() -> bool {
    std::process::Command::new("systemctl")
        .args(["is-active", SERVICE])
        .output()
        .is_ok_and(|o| {
            matches!(
                String::from_utf8_lossy(&o.stdout).trim(),
                "active" | "activating" | "reloading"
            )
        })
}

/// Where the app opens: an update running (opened again while it runs), one
/// installed and waiting for the restart, or a fresh check.
fn first_state() -> State {
    if service_running() {
        return State::Installing(SystemTime::UNIX_EPOCH);
    }
    if let Some(s) = read_status(None)
        && s.phase == "done"
        && s.version != running_version()
    {
        return State::Done(s.version);
    }
    State::Checking
}

/// `--notify`: a notification when the daily check found a version not
/// notified yet (each version once).
fn notify(app: &adw::Application) {
    let Some(version) = fs::read_to_string(AVAILABLE)
        .ok()
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
    else {
        return;
    };
    let seen = glib::user_data_dir().join("xeeonos/update-notified");
    if fs::read_to_string(&seen).is_ok_and(|v| v.trim() == version) {
        return;
    }
    if app.register(gio::Cancellable::NONE).is_err() {
        return;
    }
    let n = gio::Notification::new(&format!("È disponibile XeeonOS {version}"));
    n.set_body(Some("Apri Aggiornamento XeeonOS per installarlo."));
    n.set_default_action("app.activate");
    n.add_button("Apri", "app.activate");
    app.send_notification(Some("update-available"), &n);
    let _ = fs::create_dir_all(seen.parent().unwrap_or(&PathBuf::from("/")));
    let _ = fs::write(&seen, format!("{version}\n"));
}

fn main() -> glib::ExitCode {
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
        match first_state() {
            State::Installing(since) => {
                ui.show(State::Installing(since));
                ui.follow(since);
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
        let s = parse_status("phase=download\nversion=26.12.2\npercent=48\ndetail=a = b\n");
        assert_eq!(s.phase, "download");
        assert_eq!(s.version, "26.12.2");
        assert_eq!(s.percent, Some(48));
        assert_eq!(s.detail, "a = b");
        assert_eq!(parse_status("phase=install\n").percent, None);
    }

    #[test]
    fn check_output() {
        assert_eq!(
            parse_check(
                true,
                "Checking ghcr.io/ivansollazzo/xeeonos:26.12.1...\nXeeonOS 26.12.2 is \
                 available (running: 26.12.1). Install it with: sudo xctl update\n",
                ""
            ),
            State::Available("26.12.2".into())
        );
        assert_eq!(
            parse_check(true, "XeeonOS 26.12.1 is up to date.\n", ""),
            State::UpToDate
        );
        assert_eq!(
            parse_check(false, "", "xctl: curl failed: no network\n"),
            State::Failed("curl failed: no network".into())
        );
    }

    #[test]
    fn download_line() {
        let s = parse_status("phase=download\nbytes=812000000\ntotal=1674000000\nrate=9800000\n");
        assert_eq!(
            download_text(&s).as_deref(),
            Some("812 MB di 1674 MB · 9,8 MB/s · ancora 1:27")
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
