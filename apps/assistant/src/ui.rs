//! What the three assistants share: the window, the pages, the header
//! (close and accessibility), running xctl, sizes for people.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use adw::prelude::*;
use gettextrs::gettext as tr;
use gtk::{gio, glib};

/// Which assistant runs.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Mode {
    Install,
    Setup,
    Recovery,
}

/// Exit codes, read by the launcher (/usr/lib/xeeonos/assistant).
pub const EXIT_DONE: i32 = 0;
pub const EXIT_CLOSED: i32 = 1;
/// "Use the text version": the launcher starts the xctl windows instead.
pub const EXIT_TEXT: i32 = 3;

/// The background behind the installer and Recovery windows (the same as
/// the login screen's; desktop/build.sh, live/mkosi.build.chroot).
const BACKDROP: &str = "/usr/share/backgrounds/xeeonos/xeeonos-login.png";

/// xctl; XEEONOS_XCTL replaces it in tests (a script with canned answers).
pub static XCTL: std::sync::LazyLock<String> = std::sync::LazyLock::new(|| {
    std::env::var("XEEONOS_XCTL").unwrap_or_else(|_| "/usr/bin/xctl".into())
});

pub struct Ctx {
    pub app: adw::Application,
    pub window: adw::ApplicationWindow,
    /// The wallpaper under the window (installer, Recovery).
    backdrop: Option<gtk::Window>,
    pub nav: adw::NavigationView,
    pub toasts: adw::ToastOverlay,
    pub mode: Mode,
    /// Step through the pages by themselves (CI screenshots); nothing is
    /// changed on the computer.
    pub tour: bool,
    /// Press the main button of every page by itself (CI): the real flow.
    pub drive: bool,
    pub exit: Cell<i32>,
    /// Work that must not be interrupted is running (the disk is being
    /// written): the close button is greyed out.
    busy: Cell<bool>,
    /// What closing says (see `close_text`).
    pub closing: Cell<Closing>,
    /// The close buttons of the pages' headers (greyed out while busy).
    closers: RefCell<Vec<glib::WeakRef<gtk::WindowControls>>>,
    large_text: Cell<bool>,
    contrast: RefCell<Option<gtk::CssProvider>>,
    /// The state of the running assistant (installer, setup), kept here
    /// for as long as the app runs: the pages hold only weak references.
    state: RefCell<Option<Rc<dyn std::any::Any>>>,
}

pub type Rcx = Rc<Ctx>;

/// Where the installer is, for the question of the close button.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Closing {
    /// Nothing written yet: the disks are as they were.
    Untouched,
    /// Installed (or a Recovery action done).
    Finished,
    /// The installation stopped half way.
    Broken,
}

impl Ctx {
    pub fn new(app: &adw::Application, mode: Mode, tour: bool, drive: bool) -> Rcx {
        let nav = adw::NavigationView::new();
        let toasts = adw::ToastOverlay::new();
        toasts.set_child(Some(&nav));
        let window = adw::ApplicationWindow::builder()
            .application(app)
            .title(title_of(mode))
            .content(&toasts)
            .build();
        if mode == Mode::Setup {
            // Maximized: alone in mutter, the window fills the screen.
            window.set_default_size(1280, 800);
            window.maximize();
        } else {
            // A window over the wallpaper, like an app.
            window.set_default_size(860, 680);
            window.set_size_request(640, 560);
        }
        let backdrop = (mode != Mode::Setup).then(|| backdrop(app)).flatten();
        // Over the wallpaper, centred on it (a modal window of it, for
        // mutter) and always in front.
        if let Some(b) = &backdrop {
            window.set_transient_for(Some(b));
            window.set_modal(true);
        }
        Rc::new(Ctx {
            app: app.clone(),
            window,
            backdrop,
            nav,
            toasts,
            mode,
            tour,
            drive,
            exit: Cell::new(EXIT_CLOSED),
            busy: Cell::new(false),
            closing: Cell::new(Closing::Untouched),
            closers: RefCell::new(Vec::new()),
            large_text: Cell::new(false),
            contrast: RefCell::new(None),
            state: RefCell::new(None),
        })
    }

    /// Show the window: on the wallpaper once it fills the screen (mutter
    /// centres the window on it then).
    pub fn present(&self) {
        let Some(b) = &self.backdrop else {
            self.window.present();
            return;
        };
        let window = self.window.clone();
        let shown = Rc::new(Cell::new(false));
        let show = move |b: &gtk::Window| {
            if b.is_fullscreen() && !shown.replace(true) {
                window.present();
            }
        };
        b.connect_fullscreened_notify(show.clone());
        b.fullscreen();
        b.present();
        show(b);
        // A compositor that does not do full screen: the window anyway.
        let (b2, window) = (b.clone(), self.window.clone());
        glib::timeout_add_local_once(Duration::from_secs(2), move || {
            if !b2.is_fullscreen() {
                window.present();
            }
        });
    }

    /// Keep the assistant's state alive (see `state`).
    pub fn keep(&self, state: Rc<dyn std::any::Any>) {
        *self.state.borrow_mut() = Some(state);
    }

    pub fn toast(&self, text: &str) {
        self.toasts.add_toast(adw::Toast::new(text));
    }

    /// End the assistant with `code`.
    pub fn quit(&self, code: i32) {
        self.exit.set(code);
        self.app.quit();
    }

    /// The page, pushed onto the navigation; in a tour its name goes to the
    /// console (the CI test takes a screenshot of it).
    pub fn push(&self, page: &adw::NavigationPage) {
        self.nav.push(page);
        self.announce(page);
    }

    /// The page, in place of every page so far (no way back).
    pub fn replace(&self, page: &adw::NavigationPage) {
        self.nav.replace(std::slice::from_ref(page));
        self.announce(page);
    }

    fn announce(&self, page: &adw::NavigationPage) {
        if let Some(tag) = page.tag() {
            say(&format!("ASSISTANT-PAGE {tag}"));
            if self.drive {
                drive(self, page, &tag);
            }
        }
    }

    /// Test answers on the pages: in a tour and when driven.
    pub fn prefill(&self) -> bool {
        self.tour || self.drive
    }

    /// Work that must not be interrupted starts (`true`) or ends: the close
    /// button is greyed out meanwhile.
    pub fn set_busy(&self, busy: bool) {
        self.busy.set(busy);
        // Nor the text version: it would stop the work.
        if let Some(a) = self.app.lookup_action("text")
            && let Ok(a) = a.downcast::<gio::SimpleAction>()
        {
            a.set_enabled(!busy);
        }
        self.closers.borrow_mut().retain(|w| match w.upgrade() {
            Some(c) => {
                c.set_sensitive(!busy);
                true
            }
            None => false,
        });
    }

    pub fn is_busy(&self) -> bool {
        self.busy.get()
    }

    /// The header of every page: its title, the step, and on the right
    /// accessibility and (installer, Recovery) the close button.
    pub fn header(self: &Rc<Self>, step: Option<(u32, u32)>) -> adw::HeaderBar {
        let header = adw::HeaderBar::new();
        // Nothing to minimize or maximize; the setup cannot be closed. The
        // close button is our own copy of the standard one, so that it can
        // be greyed out while the disk is written.
        header.set_show_start_title_buttons(false);
        header.set_show_end_title_buttons(false);
        let subtitle = step
            .map(|(i, n)| {
                tr("Step {i} of {n}")
                    .replace("{i}", &i.to_string())
                    .replace("{n}", &n.to_string())
            })
            .unwrap_or_default();
        header.set_title_widget(Some(&adw::WindowTitle::new(
            &title_of(self.mode),
            &subtitle,
        )));
        if self.mode != Mode::Setup {
            let close = gtk::WindowControls::builder()
                .side(gtk::PackType::End)
                .decoration_layout(":close")
                .sensitive(!self.busy.get())
                .build();
            self.closers.borrow_mut().push(close.downgrade());
            header.pack_end(&close);
        }
        header.pack_end(&self.accessibility_button());
        header
    }

    fn accessibility_button(self: &Rc<Self>) -> gtk::MenuButton {
        let group = adw::PreferencesGroup::builder()
            .title(tr("Accessibility"))
            .build();
        let large = adw::SwitchRow::builder()
            .title(tr("Large Text"))
            .active(self.large_text.get())
            .build();
        let contrast = adw::SwitchRow::builder()
            .title(tr("High Contrast"))
            .active(self.contrast.borrow().is_some())
            .build();
        let me = Rc::downgrade(self);
        large.connect_active_notify(move |row| {
            if let Some(me) = me.upgrade() {
                me.set_large_text(row.is_active());
            }
        });
        let me = Rc::downgrade(self);
        contrast.connect_active_notify(move |row| {
            if let Some(me) = me.upgrade() {
                me.set_contrast(row.is_active());
            }
        });
        group.add(&large);
        group.add(&contrast);
        let content = gtk::Box::new(gtk::Orientation::Vertical, 12);
        content.append(&group);
        if self.mode != Mode::Setup {
            // For a screen reader user or a screen GTK draws badly: the
            // same questions in text windows (xctl).
            let text = gtk::Button::builder()
                .label(tr("Use the Text Version"))
                .action_name("app.text")
                .css_classes(["pill"])
                .build();
            content.append(&text);
        }
        content.set_margin_top(6);
        content.set_margin_bottom(6);
        content.set_margin_start(6);
        content.set_margin_end(6);
        content.set_width_request(300);
        let popover = gtk::Popover::builder().child(&content).build();
        gtk::MenuButton::builder()
            .icon_name("preferences-desktop-accessibility-symbolic")
            .popover(&popover)
            .tooltip_text(tr("Accessibility"))
            .build()
    }

    fn set_large_text(&self, on: bool) {
        self.large_text.set(on);
        if let Some(settings) = gtk::Settings::default() {
            // Text size: the font resolution (96 dpi, in 1/1024).
            let dpi = if on { 96 * 1024 * 5 / 4 } else { 96 * 1024 };
            settings.set_gtk_xft_dpi(dpi);
        }
    }

    fn set_contrast(&self, on: bool) {
        let Some(display) = gtk::gdk::Display::default() else {
            return;
        };
        if let Some(old) = self.contrast.borrow_mut().take() {
            gtk::style_context_remove_provider_for_display(&display, &old);
        }
        if on {
            let css = gtk::CssProvider::new();
            css.load_from_string(HIGH_CONTRAST);
            gtk::style_context_add_provider_for_display(
                &display,
                &css,
                gtk::STYLE_PROVIDER_PRIORITY_APPLICATION + 1,
            );
            *self.contrast.borrow_mut() = Some(css);
        }
    }
}

/// A full-screen window with the wallpaper, under the installer and
/// Recovery windows: mutter alone draws only a plain color. None if the
/// picture is missing (then the plain color stays).
fn backdrop(app: &adw::Application) -> Option<gtk::Window> {
    if !std::path::Path::new(BACKDROP).exists() {
        return None;
    }
    let picture = gtk::Picture::for_filename(BACKDROP);
    picture.set_content_fit(gtk::ContentFit::Cover);
    picture.set_can_shrink(true);
    let window = gtk::Window::builder()
        .application(app)
        .decorated(false)
        .child(&picture)
        .css_classes(["xeeonos-backdrop"])
        .build();
    // Not a window of its own for people: it cannot be closed (Alt+F4).
    window.connect_close_request(|_| glib::Propagation::Stop);
    Some(window)
}

/// Stronger colors and borders: black on white, outlines everywhere.
const HIGH_CONTRAST: &str = "
window, .background { background-color: #ffffff; color: #000000; }
.dim-label, .subtitle, .caption { opacity: 1; color: #000000; }
.boxed-list, row, button, entry { border: 2px solid #000000; }
button.suggested-action { background-color: #003a8c; color: #ffffff; }
button.destructive-action { background-color: #8c0000; color: #ffffff; }
";

/// Our own styles: the partition bar and the big recovery key.
pub const CSS: &str = "
.xeeonos-backdrop { background: black; }
.part-bar { border-radius: 8px; }
.part { border-radius: 6px; padding: 6px 8px; color: white; min-height: 40px; }
.part label { color: white; }
.part.efi { background-color: #8e44ad; }
.part.keep { background-color: #3584e4; }
.part.resized { background-color: #3584e4; }
.part.boot { background-color: #2ec27e; }
.part.xeeonos { background-color: #26a269; }
.part.created { background-color: #e66100; }
.part.free { background-color: alpha(currentColor, 0.15); }
.part.free label { color: inherit; }
.part.deleted { background-color: #f6d0d0; border: 2px dashed #c01c28; }
.part.deleted label { color: #c01c28; }
.part.other { background-color: #77767b; }
.part.selected { outline: 3px solid @accent_color; outline-offset: 1px; }
.recovery-key { font-family: monospace; font-size: 20pt; font-weight: bold; padding: 18px; }
";

pub fn title_of(mode: Mode) -> String {
    match mode {
        Mode::Install => tr("Install XeeonOS"),
        Mode::Setup => tr("Setup"),
        Mode::Recovery => tr("XeeonOS Recovery"),
    }
}

/// A page: header, a big heading with a line under it, the body, and at the
/// bottom right the button that goes on (if any).
pub fn page(
    ctx: &Rcx,
    tag: &str,
    step: Option<(u32, u32)>,
    heading: &str,
    subtitle: &str,
    body: &impl IsA<gtk::Widget>,
    button: Option<&gtk::Button>,
) -> adw::NavigationPage {
    let column = gtk::Box::new(gtk::Orientation::Vertical, 12);
    column.set_valign(gtk::Align::Center);
    column.set_margin_top(24);
    column.set_margin_bottom(24);
    if !heading.is_empty() {
        let h = gtk::Label::builder()
            .label(heading)
            .wrap(true)
            .justify(gtk::Justification::Center)
            .css_classes(["title-1"])
            .build();
        column.append(&h);
    }
    if !subtitle.is_empty() {
        let s = gtk::Label::builder()
            .label(subtitle)
            .wrap(true)
            .justify(gtk::Justification::Center)
            .css_classes(["dim-label"])
            .margin_bottom(12)
            .build();
        column.append(&s);
    }
    column.append(body);
    let clamp = adw::Clamp::builder()
        .maximum_size(720)
        .child(&column)
        .margin_start(18)
        .margin_end(18)
        .build();
    let scroller = gtk::ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::Never)
        .vexpand(true)
        .child(&clamp)
        .build();
    let view = adw::ToolbarView::new();
    view.add_top_bar(&ctx.header(step));
    view.set_content(Some(&scroller));
    if let Some(b) = button {
        let bar = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        bar.set_halign(gtk::Align::End);
        bar.set_margin_end(18);
        bar.set_margin_bottom(18);
        bar.set_margin_top(6);
        b.add_css_class("pill");
        bar.append(b);
        view.add_bottom_bar(&bar);
    }
    adw::NavigationPage::builder()
        .title(if heading.is_empty() {
            title_of(ctx.mode)
        } else {
            heading.to_string()
        })
        .tag(tag)
        .child(&view)
        .build()
}

/// The blue button that goes on.
pub fn next_button(label: &str) -> gtk::Button {
    gtk::Button::builder()
        .label(label)
        .css_classes(["suggested-action"])
        .build()
}

/// A boxed list (rows with a border, like the settings).
pub fn boxed_list() -> gtk::ListBox {
    gtk::ListBox::builder()
        .selection_mode(gtk::SelectionMode::None)
        .css_classes(["boxed-list"])
        .build()
}

/// A row that goes somewhere: icon, title, subtitle, arrow.
pub fn nav_row(icon: &str, title: &str, subtitle: &str) -> adw::ActionRow {
    let row = adw::ActionRow::builder()
        .title(title)
        .subtitle(subtitle)
        .activatable(true)
        .build();
    if !icon.is_empty() {
        row.add_prefix(&gtk::Image::from_icon_name(icon));
    }
    row.add_suffix(&gtk::Image::from_icon_name("go-next-symbolic"));
    row
}

/// A label that wraps, for explanations under a list.
pub fn note(text: &str) -> gtk::Label {
    gtk::Label::builder()
        .label(text)
        .wrap(true)
        .xalign(0.0)
        .css_classes(["dim-label"])
        .build()
}

/// Run a program: did it succeed, its standard output and error.
pub async fn run(args: &[&str]) -> (bool, String, String) {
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

/// Run a program with `input` on its standard input (a password).
pub async fn run_stdin(args: &[&str], input: &str) -> (bool, String, String) {
    let argv: Vec<&std::ffi::OsStr> = args.iter().map(|a| a.as_ref()).collect();
    match gio::Subprocess::newv(
        &argv,
        gio::SubprocessFlags::STDIN_PIPE
            | gio::SubprocessFlags::STDOUT_PIPE
            | gio::SubprocessFlags::STDERR_PIPE,
    ) {
        Ok(p) => match p.communicate_utf8_future(Some(format!("{input}\n"))).await {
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

/// xctl's JSON answer to `args`.
pub async fn xctl_json(args: &[&str]) -> Result<serde_json::Value, String> {
    let mut all = vec![XCTL.as_str()];
    all.extend_from_slice(args);
    let (ok, out, errors) = run(&all).await;
    if !ok {
        return Err(xctl_error(&errors));
    }
    serde_json::from_str(&out).map_err(|e| e.to_string())
}

/// An error of xctl, without its name in front.
pub fn xctl_error(errors: &str) -> String {
    xeeonos_apps_common::xctl_message(errors).unwrap_or_else(|| tr("Something went wrong."))
}

/// The status file xctl writes while it works (`key=value` lines).
#[derive(Debug, Default, Clone, PartialEq)]
pub struct Status {
    pub phase: String,
    pub step: u32,
    pub steps: u32,
    pub percent: u32,
    pub overall: u32,
    pub detail: String,
    pub bytes: Option<u64>,
    pub total: Option<u64>,
}

pub fn parse_status(text: &str) -> Status {
    let mut s = Status::default();
    for line in text.lines() {
        match line.split_once('=') {
            Some(("phase", v)) => s.phase = v.into(),
            Some(("step", v)) => s.step = v.parse().unwrap_or(0),
            Some(("steps", v)) => s.steps = v.parse().unwrap_or(0),
            Some(("percent", v)) => s.percent = v.parse().unwrap_or(0),
            Some(("overall", v)) => s.overall = v.parse().unwrap_or(0),
            Some(("detail", v)) => s.detail = v.into(),
            Some(("bytes", v)) => s.bytes = v.parse().ok(),
            Some(("total", v)) => s.total = v.parse().ok().filter(|t| *t > 0),
            _ => {}
        }
    }
    s
}

/// Run xctl with a status file; `on_status` is called with each change
/// while it runs. Returns success and its error output.
pub async fn run_following(
    args: &[String],
    status_file: &str,
    on_status: impl Fn(&Status) + 'static,
) -> (bool, String) {
    let _ = std::fs::remove_file(status_file);
    let argv: Vec<&std::ffi::OsStr> = args.iter().map(|a| a.as_ref()).collect();
    let process = match gio::Subprocess::newv(
        &argv,
        gio::SubprocessFlags::STDOUT_PIPE | gio::SubprocessFlags::STDERR_PIPE,
    ) {
        Ok(p) => p,
        Err(e) => return (false, e.to_string()),
    };
    let file = status_file.to_string();
    let last = RefCell::new(Status::default());
    let timer = glib::timeout_add_local(Duration::from_millis(300), move || {
        if let Ok(text) = std::fs::read_to_string(&file) {
            let s = parse_status(&text);
            if *last.borrow() != s {
                on_status(&s);
                *last.borrow_mut() = s;
            }
        }
        glib::ControlFlow::Continue
    });
    let result = process.communicate_utf8_future(None).await;
    timer.remove();
    match result {
        Ok((out, errors)) => {
            let out = out.map(|s| s.to_string()).unwrap_or_default();
            let errors = errors.map(|s| s.to_string()).unwrap_or_default();
            log_output(&out, &errors);
            (process.is_successful(), errors)
        }
        Err(e) => (false, e.to_string()),
    }
}

// What the last command said, kept for "Save the log".
thread_local! {
    pub static LOG: RefCell<String> = const { RefCell::new(String::new()) };
}

fn log_output(out: &str, errors: &str) {
    LOG.with(|l| {
        let mut l = l.borrow_mut();
        l.push_str(out);
        l.push_str(errors);
    });
}

/// 25769803776 -> "24.0 GiB" (with the local decimal separator).
pub fn human(bytes: u64) -> String {
    const MIB: f64 = 1024.0 * 1024.0;
    const GIB: f64 = 1024.0 * MIB;
    let b = bytes as f64;
    if b < GIB {
        format!("{:.0} MiB", b / MIB)
    } else {
        format!("{} GiB", decimal(b / GIB))
    }
}

/// One decimal, with the decimal separator of the language.
pub fn decimal(x: f64) -> String {
    let s = format!("{x:.1}");
    // Translators: the decimal separator, "." in English.
    let sep = tr("decimal-separator");
    if sep == "decimal-separator" {
        s
    } else {
        s.replace('.', &sep)
    }
}

/// Ask a question in a dialog; true for `yes`.
pub async fn confirm(ctx: &Rcx, heading: &str, body: &str, yes: &str, destructive: bool) -> bool {
    let dialog = adw::AlertDialog::new(Some(heading), Some(body));
    dialog.add_response("cancel", &tr("Cancel"));
    dialog.add_response("yes", yes);
    dialog.set_response_appearance(
        "yes",
        if destructive {
            adw::ResponseAppearance::Destructive
        } else {
            adw::ResponseAppearance::Suggested
        },
    );
    dialog.set_default_response(Some("cancel"));
    dialog.set_close_response("cancel");
    dialog.choose_future(Some(&ctx.window)).await == "yes"
}

/// The close button: restart (or power off) the computer, after a question
/// that says honestly what happens to the disks. Nothing while busy.
pub fn close(ctx: &Rcx) {
    if ctx.is_busy() {
        return;
    }
    let ctx = ctx.clone();
    glib::spawn_future_local(async move {
        let body = match (ctx.mode, ctx.closing.get()) {
            (Mode::Install, Closing::Untouched) => {
                tr("XeeonOS is not installed: nothing changes on the disks.")
            }
            (_, Closing::Broken) => tr(
                "The installation is not finished: XeeonOS will not start from this disk until you install it again.",
            ),
            (Mode::Recovery, Closing::Untouched) => tr("The computer starts XeeonOS again."),
            _ => String::new(),
        };
        let dialog = adw::AlertDialog::new(Some(&tr("Restart the computer?")), Some(&body));
        dialog.add_response("cancel", &tr("Cancel"));
        dialog.add_response("poweroff", &tr("Power Off"));
        dialog.add_response("reboot", &tr("Restart"));
        dialog.set_response_appearance("reboot", adw::ResponseAppearance::Suggested);
        dialog.set_default_response(Some("reboot"));
        dialog.set_close_response("cancel");
        let answer = dialog.choose_future(Some(&ctx.window)).await;
        if answer != "cancel" && !ctx.tour && !ctx.is_busy() {
            power(&answer);
        }
    });
}

/// A message in a dialog.
pub fn message(ctx: &Rcx, heading: &str, body: &str) {
    let dialog = adw::AlertDialog::new(Some(heading), Some(body));
    dialog.add_response("ok", &tr("OK"));
    dialog.present(Some(&ctx.window));
}

/// A spinner page while something is being looked at.
pub fn busy_page(ctx: &Rcx, tag: &str, text: &str) -> adw::NavigationPage {
    let spinner = gtk::Spinner::builder()
        .spinning(true)
        .width_request(48)
        .height_request(48)
        .build();
    let body = gtk::Box::new(gtk::Orientation::Vertical, 12);
    body.append(&spinner);
    body.append(&gtk::Label::new(Some(text)));
    page(ctx, tag, None, "", "", &body, None)
}

/// Restart or power off the computer.
pub fn power(action: &str) {
    let _ = gio::Subprocess::newv(
        &["systemctl".as_ref(), action.as_ref()],
        gio::SubprocessFlags::NONE,
    );
}

/// Driven (CI): a few seconds after a page appears, press its main button
/// (suggested or destructive), or else activate its first row (a choice
/// such as "Erase a disk"). The last page ends the app; an error page too.
fn drive(ctx: &Ctx, page: &adw::NavigationPage, tag: &str) {
    let app = ctx.app.clone();
    let install = ctx.mode == Mode::Install;
    let page = page.downgrade();
    let tag = tag.to_string();
    // The last page stays a while on the screen first: the test takes its
    // picture (it looks every 5 seconds).
    let wait = if tag == "done" { 12 } else { 4 };
    glib::timeout_add_local_once(Duration::from_secs(wait), move || {
        let Some(page) = page.upgrade() else { return };
        match tag.as_str() {
            // Installed: not "Restart" (the test starts the disk itself).
            "done" if install => {
                say("ASSISTANT-DRIVE-DONE");
                app.quit();
                return;
            }
            "done" => say("ASSISTANT-DRIVE-DONE"),
            "error" => {
                say("ASSISTANT-DRIVE-ERROR");
                app.quit();
                return;
            }
            _ => {}
        }
        if !page.is_mapped() {
            return;
        }
        let widget = page.upcast::<gtk::Widget>();
        if let Some(b) = find(&widget, &|w| {
            w.is::<gtk::Button>()
                && (w.has_css_class("suggested-action") || w.has_css_class("destructive-action"))
                && w.is_sensitive()
                && w.is_mapped()
        }) {
            say(&format!("ASSISTANT-DRIVE-PRESS {tag}"));
            b.downcast::<gtk::Button>().unwrap().emit_clicked();
        } else if let Some(r) = find(&widget, &|w| {
            w.downcast_ref::<adw::ActionRow>()
                .is_some_and(|r| r.is_activatable() && r.is_sensitive() && r.is_mapped())
        }) {
            say(&format!("ASSISTANT-DRIVE-ROW {tag}"));
            adw::prelude::ActionRowExt::activate(&r.downcast::<adw::ActionRow>().unwrap());
        } else {
            say(&format!("ASSISTANT-DRIVE-WAIT {tag}"));
        }
    });
}

/// The first widget under `w` (depth first) that `ok` accepts.
/// Activate the row titled `title` on the page tagged `tag`, as a click
/// would. False if there is no such row.
pub fn press_row(ctx: &Ctx, tag: &str, title: &str) -> bool {
    let Some(page) = ctx.nav.find_page(tag) else {
        return false;
    };
    let found = find(page.upcast_ref(), &|w| {
        w.downcast_ref::<adw::ActionRow>()
            .is_some_and(|r| r.title() == title && r.is_activatable() && r.is_sensitive())
    });
    match found {
        Some(r) => {
            say(&format!("ASSISTANT-TOUR-ROW {title}"));
            adw::prelude::ActionRowExt::activate(&r.downcast::<adw::ActionRow>().unwrap());
            true
        }
        None => false,
    }
}

fn find(w: &gtk::Widget, ok: &dyn Fn(&gtk::Widget) -> bool) -> Option<gtk::Widget> {
    let mut child = w.first_child();
    while let Some(c) = child {
        if ok(&c) {
            return Some(c);
        }
        if let Some(f) = find(&c, ok) {
            return Some(f);
        }
        child = c.next_sibling();
    }
    None
}

/// A line on standard output for the CI test, never failing: println!
/// stops the program when the output is gone (a console hung up).
pub fn say(line: &str) {
    use std::io::Write;
    let mut out = std::io::stdout().lock();
    let _ = writeln!(out, "{line}");
    let _ = out.flush();
}

/// In a tour: run the steps one after the other, ten seconds apart (the CI
/// test looks at the console every five seconds, then takes a screenshot),
/// then close.
pub fn tour(steps: Vec<Box<dyn Fn()>>) {
    let steps = Rc::new(steps);
    let i = Rc::new(Cell::new(0usize));
    glib::timeout_add_local(Duration::from_secs(10), move || {
        let n = i.get();
        if n >= steps.len() {
            say("ASSISTANT-TOUR-DONE");
            if let Some(app) = gio::Application::default() {
                app.quit();
            }
            return glib::ControlFlow::Break;
        }
        steps[n]();
        i.set(n + 1);
        glib::ControlFlow::Continue
    });
}

/// `version_name` with the build number for a testing or development build
/// (`27.1-2T3` -> "27.1 (testing build), build number 2T3"), the same rule
/// as xctl's version::labeled: two builds of one month would otherwise read
/// the same. A stable version or a name without a code: `version_name`.
pub fn version_label(version: &str) -> String {
    use xeeonos_apps_common::Readable;
    let name = version_name(version);
    match xeeonos_apps_common::readable(version) {
        Readable::Testing(_) | Readable::Development(_) => {
            let code = version.split_once('-').map_or("", |(_, code)| code);
            tr("{version}, build number {code}")
                .replace("{version}", &name)
                .replace("{code}", code)
        }
        _ => name,
    }
}

/// The name people read for a version (`27.1-2T3` -> "27.1 (testing build)",
/// `27.1.1-1S25` -> "27.1.1"), the same rule as xctl's version::display.
pub fn version_name(version: &str) -> String {
    use xeeonos_apps_common::Readable;
    match xeeonos_apps_common::readable(version) {
        Readable::Testing(base) => tr("{version} (testing build)").replace("{version}", base),
        Readable::Stable(base) => base.to_string(),
        Readable::Development(base) => {
            tr("{version} (development build)").replace("{version}", base)
        }
        Readable::Other(name) => name.to_string(),
    }
}
