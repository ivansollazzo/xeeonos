//! XeeonOS Control Panel ("Pannello di controllo XeeonOS"): the settings
//! of XeeonOS itself, in the style of GNOME Settings, one section per
//! subject (docs/control-panel.md):
//! - Updates (updates.rs): new versions of XeeonOS and new builds of the
//!   system extensions, with their preferences (channel, how often to look);
//! - Extensions (extensions.rs): the system extensions, turned on and off.
//!
//! The main menu restarts into Recovery and shows About.
//! `xeeonos-control-panel extensions` opens on a section (as does the app
//! action open-section, with its name).
//!
//! It never runs as root and changes nothing itself: `xctl` does, through
//! systemd units that polkit allows (50-xeeonos-update.rules).
//!
//! `xeeonos-control-panel --notify` (a user service, when the background
//! check of xeeonos-update-check.timer finds something, or a new version is
//! installed): a notification, once each.
//!
//! Texts are written in English and translated with gettext (po/).

mod extensions;
mod system;
mod updates;

use std::rc::Rc;

use adw::prelude::*;
use gettextrs::gettext as tr;
use gtk::{gio, glib};

use extensions::Extensions;
use system::{reboot, running_version, start_unit};
use updates::Updates;

const APP_ID: &str = "io.github.xeeonos.ControlPanel";
const DOMAIN: &str = "xeeonos-control-panel";
const LOCALE_DIR: &str = "/usr/share/locale";
/// Icons of the app itself (apps/build.sh installs data/icons/ there).
const ICONS: &str = "/usr/share/xeeonos-control-panel/icons";
/// Restarts into Recovery once (`xctl recovery --yes`).
const RECOVERY_SERVICE: &str = "xeeonos-restart-recovery.service";
const WEBSITE: &str = "https://xeeonos.github.io";
const ISSUES: &str = "https://github.com/xeeonos/core/issues";

/// The look of the few things GTK and libadwaita do not draw: the tags of
/// the extensions, the boxes of their icons, the dot in the sidebar.
const CSS: &str = "
.xcp-tag { padding: 1px 7px; border-radius: 99px;
  background: alpha(@card_fg_color, .1); color: alpha(@card_fg_color, .8); }
.xcp-tag.warning { background: alpha(@warning_bg_color, .25); color: @warning_color; }
.xcp-ext-icon { padding: 8px; border-radius: 8px; background: alpha(@card_fg_color, .08);
  -gtk-icon-size: 16px; }
.xcp-dot { min-width: 8px; min-height: 8px; border-radius: 99px; background: @accent_bg_color; }
";

/// The sections, in the order of the sidebar.
#[derive(Clone, Copy, PartialEq)]
enum Section {
    Updates,
    Extensions,
}

impl Section {
    const ALL: [Section; 2] = [Section::Updates, Section::Extensions];

    fn name(self) -> &'static str {
        match self {
            Section::Updates => "updates",
            Section::Extensions => "extensions",
        }
    }

    fn title(self) -> String {
        match self {
            Section::Updates => tr("Updates"),
            Section::Extensions => tr("Extensions"),
        }
    }

    fn icon(self) -> &'static str {
        match self {
            Section::Updates => "software-update-available-symbolic",
            Section::Extensions => "application-x-addon-symbolic",
        }
    }
}

struct Window {
    window: adw::ApplicationWindow,
    toasts: adw::ToastOverlay,
    split: adw::NavigationSplitView,
    sidebar: gtk::ListBox,
    updates: Rc<Updates>,
    extensions: Rc<Extensions>,
}

impl Window {
    fn new(app: &adw::Application) -> Rc<Window> {
        let toasts = adw::ToastOverlay::new();

        // Sidebar: one row per section; the dot on Updates when there is
        // something to install, running or waiting for a restart.
        let sidebar = gtk::ListBox::builder()
            .css_classes(["navigation-sidebar"])
            .build();
        let dot = gtk::Box::builder()
            .valign(gtk::Align::Center)
            .css_classes(["xcp-dot"])
            .visible(false)
            .build();
        for section in Section::ALL {
            let line = gtk::Box::builder()
                .spacing(12)
                .margin_top(6)
                .margin_bottom(6)
                .margin_start(6)
                .margin_end(6)
                .build();
            line.append(&gtk::Image::from_icon_name(section.icon()));
            line.append(
                &gtk::Label::builder()
                    .label(section.title())
                    .xalign(0.0)
                    .hexpand(true)
                    .build(),
            );
            if section == Section::Updates {
                line.append(&dot);
            }
            let row = gtk::ListBoxRow::builder().child(&line).build();
            row.set_widget_name(section.name());
            sidebar.append(&row);
        }
        let menu = gio::Menu::new();
        menu.append(Some(&tr("Restart into Recovery…")), Some("win.recovery"));
        menu.append(Some(&tr("About XeeonOS Control Panel")), Some("win.about"));
        let side_header = adw::HeaderBar::new();
        side_header.pack_end(
            &gtk::MenuButton::builder()
                .icon_name("open-menu-symbolic")
                .menu_model(&menu)
                .tooltip_text(tr("Main Menu"))
                .primary(true)
                .build(),
        );
        let side_view = adw::ToolbarView::new();
        side_view.add_top_bar(&side_header);
        side_view.set_content(Some(
            &gtk::ScrolledWindow::builder()
                .hscrollbar_policy(gtk::PolicyType::Never)
                .child(&sidebar)
                .build(),
        ));
        let side_page = adw::NavigationPage::builder()
            .title(tr("XeeonOS Control Panel"))
            .child(&side_view)
            .build();

        let updates = Updates::new(&toasts, move |on| dot.set_visible(on));
        let extensions = Extensions::new(&toasts);

        let split = adw::NavigationSplitView::builder()
            .sidebar(&side_page)
            .content(&updates.page)
            .min_sidebar_width(220.0)
            .max_sidebar_width(280.0)
            .build();
        toasts.set_child(Some(&split));
        let window = adw::ApplicationWindow::builder()
            .application(app)
            .title(tr("XeeonOS Control Panel"))
            .default_width(960)
            .default_height(680)
            .width_request(360)
            .height_request(294)
            .content(&toasts)
            .build();
        // Narrow: the sidebar and the section one after the other.
        let narrow = adw::Breakpoint::new(adw::BreakpointCondition::new_length(
            adw::BreakpointConditionLengthType::MaxWidth,
            600.0,
            adw::LengthUnit::Sp,
        ));
        narrow.add_setter(&split, "collapsed", Some(&true.to_value()));
        window.add_breakpoint(narrow);

        let win = Rc::new(Window {
            window,
            toasts,
            split,
            sidebar,
            updates,
            extensions,
        });
        win.actions();
        let weak = Rc::downgrade(&win);
        win.sidebar.connect_row_selected(move |_, row| {
            if let (Some(win), Some(row)) = (weak.upgrade(), row) {
                win.open(row.widget_name().as_str());
            }
        });
        // The window keeps the sections alive (their timers hold only weak
        // references).
        let keep = win.clone();
        win.window.connect_close_request(move |_| {
            let _ = &keep;
            glib::Propagation::Proceed
        });
        win
    }

    fn actions(self: &Rc<Self>) {
        let add = |name: &str, f: fn(&Rc<Window>)| {
            let action = gio::SimpleAction::new(name, None);
            let weak = Rc::downgrade(self);
            action.connect_activate(move |_, _| {
                if let Some(win) = weak.upgrade() {
                    f(&win);
                }
            });
            self.window.add_action(&action);
        };
        add("update-preferences", |win| win.updates.preferences());
        add("recovery", |win| win.restart_into_recovery());
        add("about", |win| win.about());
    }

    /// Show a section (by its name: "updates", "extensions").
    fn open(&self, name: &str) {
        let page = match name {
            "extensions" => {
                self.extensions.load();
                &self.extensions.page
            }
            _ => &self.updates.page,
        };
        if self.split.content().as_ref() != Some(page) {
            self.split.set_content(Some(page));
        }
        self.split.set_show_content(true);
        if let Some(row) = self.sidebar_row(name)
            && self.sidebar.selected_row().as_ref() != Some(&row)
        {
            self.sidebar.select_row(Some(&row));
        }
    }

    fn sidebar_row(&self, name: &str) -> Option<gtk::ListBoxRow> {
        let mut i = 0;
        while let Some(row) = self.sidebar.row_at_index(i) {
            if row.widget_name() == name {
                return Some(row);
            }
            i += 1;
        }
        None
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
        let toasts = self.toasts.clone();
        dialog.connect_response(None, move |_, response| {
            if response != "restart" {
                return;
            }
            let toasts = toasts.clone();
            glib::spawn_future_local(async move {
                if let Err(e) = start_unit(RECOVERY_SERVICE).await {
                    toasts.add_toast(adw::Toast::new(&e));
                }
            });
        });
        dialog.present(Some(&self.window));
    }

    fn about(&self) {
        let about = adw::AboutDialog::builder()
            .application_name(tr("XeeonOS Control Panel"))
            .application_icon("xeeonos")
            .developer_name("Ivan Sollazzo")
            .version(running_version())
            .comments(tr("Based on Arch Linux"))
            .website(WEBSITE)
            .issue_url(ISSUES)
            .build();
        about.present(Some(&self.window));
    }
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
    // From a notification: open, or restart now.
    let activate = gio::SimpleAction::new("activate", None);
    activate.connect_activate(glib::clone!(
        #[weak]
        app,
        move |_, _| app.activate()
    ));
    app.add_action(&activate);
    let restart = gio::SimpleAction::new("reboot", None);
    restart.connect_activate(|_, _| reboot());
    app.add_action(&restart);

    app.connect_startup(|_| {
        let provider = gtk::CssProvider::new();
        provider.load_from_string(CSS);
        if let Some(display) = gtk::gdk::Display::default() {
            gtk::style_context_add_provider_for_display(
                &display,
                &provider,
                gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
            );
            // The app's own icons (not in hicolor, whose icon cache is made
            // before the apps are installed and would hide them).
            gtk::IconTheme::for_display(&display).add_search_path(ICONS);
        }
    });
    let args: Vec<String> = std::env::args().collect();
    if args.iter().any(|a| a == "--notify") {
        updates::notify(&app);
        return glib::ExitCode::SUCCESS;
    }
    // A section to open: `xeeonos-control-panel extensions`.
    let first = args
        .get(1)
        .filter(|a| Section::ALL.iter().any(|s| s.name() == a.as_str()))
        .cloned();
    if let Some(name) = &first
        && app.register(gio::Cancellable::NONE).is_ok()
        && app.is_remote()
    {
        app.activate_action("open-section", Some(&name.to_variant()));
        // Sent before the end: the call only queues it on the bus.
        if let Some(bus) = app.dbus_connection() {
            let _ = bus.flush_sync(gio::Cancellable::NONE);
        }
        return glib::ExitCode::SUCCESS;
    }
    let open = gio::SimpleAction::new("open-section", Some(glib::VariantTy::STRING));
    open.connect_activate(glib::clone!(
        #[weak]
        app,
        move |_, name| {
            let name = name.and_then(|n| n.str()).unwrap_or("updates").to_string();
            show(&app, &name);
        }
    ));
    app.add_action(&open);

    let section = first.clone().unwrap_or_default();
    app.connect_activate(move |app| show(app, &section));
    // Without the section, read above (GApplication would take it for a
    // file to open).
    let rest: Vec<&String> = args
        .iter()
        .enumerate()
        .filter(|(i, _)| *i != 1 || first.is_none())
        .map(|(_, a)| a)
        .collect();
    app.run_with_args(&rest)
}

thread_local! {
    static WINDOW: std::cell::RefCell<std::rc::Weak<Window>> = Default::default();
}

/// Present the window (made the first time), on section `name` if given.
fn show(app: &adw::Application, name: &str) {
    if let Some(win) = WINDOW.with(|w| w.borrow().upgrade()) {
        if !name.is_empty() {
            win.open(name);
        }
        win.window.present();
        return;
    }
    let win = Window::new(app);
    WINDOW.with(|w| *w.borrow_mut() = Rc::downgrade(&win));
    win.open(if name.is_empty() { "updates" } else { name });
    win.updates.start();
    win.window.present();
}
