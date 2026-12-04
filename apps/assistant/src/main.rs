//! XeeonOS Assistant: the graphical side of three xctl commands, one app.
//!
//! - `xeeonos-assistant --install`: the installer of the live ISO
//!   (`xctl install-system`);
//! - `xeeonos-assistant --setup`: the first-boot setup (`xctl setup`);
//! - `xeeonos-assistant --recovery`: the Recovery menu (`xctl recovery`).
//!
//! It runs alone on the screen in mutter (GNOME's compositor, without the
//! rest of GNOME), started through /usr/lib/xeeonos/assistant,
//! which falls back to the text windows of xctl if the graphics do not
//! start. The app asks the questions; all the work is done by xctl, the
//! same code as the text version: disks and plans
//! (`install-system --list-disks/--validate/--plan`), the setup
//! (`setup --info/--answers`), Recovery (`recovery --info/<action>`). It
//! follows long work through xctl's status file.
//!
//! `--tour`: step through the pages by themselves without changing
//! anything (the CI takes screenshots); each page prints
//! `ASSISTANT-PAGE <name>` on its standard output.
//!
//! Texts are written in English and translated with gettext (po/).

mod install;
mod net;
mod partitions;
mod recovery;
mod setup;
mod ui;

use adw::prelude::*;
use gettextrs::gettext as tr;
use gtk::{gio, glib};

use ui::{Ctx, EXIT_TEXT, Mode};

const APP_ID: &str = "io.github.ivansollazzo.XeeonosAssistant";
const DOMAIN: &str = "xeeonos-assistant";
const LOCALE_DIR: &str = "/usr/share/locale";
/// Written once the window is up: the launcher knows the graphics work.
const STARTED: &str = "/run/xeeonos-assistant/started";
/// The exit code, for the launcher (mutter does not pass it on).
const EXIT: &str = "/run/xeeonos-assistant/exit";

/// Switch the language of the app (the installer's welcome page): the
/// texts drawn from now on are in `locale`.
pub fn set_language(locale: &str) {
    // SAFETY: GTK's main thread; no other thread reads the environment.
    unsafe {
        std::env::set_var("LANG", locale);
        std::env::set_var("LANGUAGE", locale.split('.').next().unwrap_or(locale));
        std::env::remove_var("LC_ALL");
        std::env::remove_var("LC_MESSAGES");
    }
    // SAFETY: as above.
    let _ = unsafe { gettextrs::setlocale(gettextrs::LocaleCategory::LcAll, "") };
    // Setting the domain again makes gettext read the translations anew.
    let _ = gettextrs::textdomain(DOMAIN);
}

fn main() {
    // SAFETY: at the very start, before any other thread exists.
    unsafe {
        gettextrs::setlocale(gettextrs::LocaleCategory::LcAll, "");
    }
    let _ = gettextrs::bindtextdomain(DOMAIN, LOCALE_DIR);
    let _ = gettextrs::bind_textdomain_codeset(DOMAIN, "UTF-8");
    let _ = gettextrs::textdomain(DOMAIN);

    let args: Vec<String> = std::env::args().skip(1).collect();
    let mode = if args.iter().any(|a| a == "--setup") {
        Mode::Setup
    } else if args.iter().any(|a| a == "--recovery") {
        Mode::Recovery
    } else if args.iter().any(|a| a == "--install") {
        Mode::Install
    } else {
        eprintln!("usage: xeeonos-assistant --install|--setup|--recovery [--tour]");
        std::process::exit(2);
    };
    let tour =
        args.iter().any(|a| a == "--tour") || std::env::var_os("XEEONOS_ASSISTANT_TOUR").is_some();
    // --drive: press the main button of every page by itself, with test
    // answers (CI: a whole installation and setup through the windows).
    let drive = args.iter().any(|a| a == "--drive");
    eprintln!(
        "XeeonOS Assistant: starting ({mode:?}{}{})",
        if tour { ", tour" } else { "" },
        if drive { ", drive" } else { "" }
    );

    let app = adw::Application::builder()
        .application_id(APP_ID)
        .flags(gio::ApplicationFlags::NON_UNIQUE)
        .build();
    let exit = std::rc::Rc::new(std::cell::Cell::new(ui::EXIT_CLOSED));
    let exit_in = exit.clone();
    app.connect_activate(move |app| {
        let css = gtk::CssProvider::new();
        css.load_from_string(ui::CSS);
        if let Some(display) = gtk::gdk::Display::default() {
            gtk::style_context_add_provider_for_display(
                &display,
                &css,
                gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
            );
        }
        let ctx = Ctx::new(app, mode, tour, drive);
        add_actions(&ctx);
        match mode {
            Mode::Install => install::start(&ctx),
            Mode::Setup => setup::start(&ctx),
            Mode::Recovery => recovery::start(&ctx),
        }
        // Closing the window is not offered (no close button);
        // elsewhere it ends the assistant without changes.
        let exit = exit_in.clone();
        let ctx_close = ctx.clone();
        ctx.window.connect_close_request(move |_| {
            exit.set(ctx_close.exit.get());
            glib::Propagation::Proceed
        });
        let exit = exit_in.clone();
        let weak = std::rc::Rc::downgrade(&ctx);
        app.connect_shutdown(move |_| {
            if let Some(ctx) = weak.upgrade() {
                exit.set(ctx.exit.get());
            }
        });
        ctx.window.present();
        if let Some(dir) = std::path::Path::new(STARTED).parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = std::fs::write(STARTED, "");
        ui::say("ASSISTANT-STARTED");
    });
    app.run_with_args::<&str>(&[]);
    let _ = std::fs::write(EXIT, exit.get().to_string());
    std::process::exit(exit.get());
}

fn add_actions(ctx: &ui::Rcx) {
    for (name, what) in [("reboot", "reboot"), ("poweroff", "poweroff")] {
        let action = gio::SimpleAction::new(name, None);
        let weak = std::rc::Rc::downgrade(ctx);
        action.connect_activate(move |_, _| {
            let Some(ctx) = weak.upgrade() else { return };
            glib::spawn_future_local(async move {
                let (heading, yes) = if what == "reboot" {
                    (tr("Restart the computer?"), tr("Restart"))
                } else {
                    (tr("Power off the computer?"), tr("Power Off"))
                };
                if ui::confirm(&ctx, &heading, "", &yes, false).await {
                    ui::power(what);
                }
            });
        });
        ctx.app.add_action(&action);
    }
    let text = gio::SimpleAction::new("text", None);
    let weak = std::rc::Rc::downgrade(ctx);
    text.connect_activate(move |_, _| {
        if let Some(ctx) = weak.upgrade() {
            ctx.quit(EXIT_TEXT);
        }
    });
    ctx.app.add_action(&text);
}
