//! The first-boot setup: (language and keyboard only if the installer did
//! not pass them), time zone, network, applications, the account, the disk
//! password (if chosen in the installer), then `xctl setup --answers`, and
//! the recovery key (Next only after "I saved the key").

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use adw::prelude::*;
use gettextrs::gettext as tr;
use gtk::glib;
use serde_json::Value;

use crate::net;
use crate::ui::{self, Rcx, XCTL};

const DIR: &str = "/run/xeeonos-assistant";
const ANSWERS: &str = "/run/xeeonos-assistant/setup-answers";
const KEY: &str = "/run/xeeonos-assistant/recovery-key";

#[derive(Clone, Copy, Debug, PartialEq)]
enum Step {
    Language,
    Keyboard,
    Timezone,
    Network,
    Apps,
    Account,
    DiskPassword,
}

struct Setup {
    ctx: Rcx,
    info: Value,
    steps: Vec<Step>,
    language: RefCell<String>,
    keyboard: RefCell<String>,
    timezone: RefCell<String>,
    apps: Cell<bool>,
    fullname: RefCell<String>,
    user: RefCell<String>,
    hostname: RefCell<String>,
    password: RefCell<String>,
    admin: Cell<bool>,
    same_disk_password: Cell<bool>,
    disk_password: RefCell<String>,
    tpm: Cell<bool>,
}

type RSetup = Rc<Setup>;

pub fn start(ctx: &Rcx) {
    let _ = std::fs::create_dir_all(DIR);
    ctx.replace(&ui::busy_page(ctx, "loading", &tr("Starting...")));
    let ctx = ctx.clone();
    glib::spawn_future_local(async move {
        let info = ui::xctl_json(&["setup", "--info"])
            .await
            .unwrap_or(Value::Null);
        let mut steps = Vec::new();
        if info["language"].is_null() {
            steps.push(Step::Language);
        }
        if info["keyboard"].is_null() {
            steps.push(Step::Keyboard);
        }
        steps.push(Step::Timezone);
        steps.push(Step::Network);
        if info["apps"].as_bool().unwrap_or(false) {
            steps.push(Step::Apps);
        }
        steps.push(Step::Account);
        if info["encrypt"].as_bool().unwrap_or(false) {
            steps.push(Step::DiskPassword);
        }
        let language = info["language"]
            .as_str()
            .unwrap_or("en_US.UTF-8")
            .to_string();
        if !info["language"].is_null() {
            crate::set_language(&language);
        }
        let (keyboard, timezone) = defaults_for(&info, &language);
        let s = Rc::new(Setup {
            keyboard: RefCell::new(
                info["keyboard"]
                    .as_str()
                    .map(String::from)
                    .unwrap_or(keyboard),
            ),
            timezone: RefCell::new(timezone),
            language: RefCell::new(language),
            ctx: ctx.clone(),
            info,
            steps,
            // (Driven in CI: never the downloads from Flathub.)
            apps: Cell::new(!ctx.drive),
            fullname: RefCell::new(String::new()),
            user: RefCell::new(String::new()),
            hostname: RefCell::new("xeeonos".into()),
            password: RefCell::new(String::new()),
            admin: Cell::new(true),
            same_disk_password: Cell::new(true),
            disk_password: RefCell::new(String::new()),
            tpm: Cell::new(false),
        });
        ctx.keep(s.clone());
        let first = page_for(&s, 0);
        ctx.replace(&first);
        if ctx.tour {
            tour(&s);
        }
    });
}

fn defaults_for(info: &Value, language: &str) -> (String, String) {
    info["languages"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|l| l["locale"] == language)
        .map(|l| {
            (
                l["keyboard"].as_str().unwrap_or("us").to_string(),
                l["timezone"].as_str().unwrap_or("UTC").to_string(),
            )
        })
        .unwrap_or_else(|| ("us".into(), "UTC".into()))
}

/// The page of step `n` (0-based).
fn page_for(s: &RSetup, n: usize) -> adw::NavigationPage {
    let step = Some((n as u32 + 1, s.steps.len() as u32));
    let next: Rc<dyn Fn()> = {
        let weak = Rc::downgrade(s);
        Rc::new(move || {
            if let Some(s) = weak.upgrade() {
                go(&s, n + 1);
            }
        })
    };
    match s.steps.get(n).copied() {
        Some(Step::Language) => language_page(s, step, next),
        Some(Step::Keyboard) => keyboard_page(s, step, next),
        Some(Step::Timezone) => timezone_page(s, step, next),
        Some(Step::Network) => net::page(&s.ctx, "network", step, false, next),
        Some(Step::Apps) => apps_page(s, step, next),
        Some(Step::Account) => account_page(s, step, next),
        Some(Step::DiskPassword) => disk_password_page(s, step, next),
        None => ui::busy_page(&s.ctx, "applying", &tr("Setting up XeeonOS...")),
    }
}

fn go(s: &RSetup, n: usize) {
    if n < s.steps.len() {
        s.ctx.push(&page_for(s, n));
    } else if !s.ctx.tour {
        apply(s);
    }
}

/// A list where one row is chosen (a check mark on it).
fn choice_list(
    items: &[(String, String, String)],
    current: &str,
    on_pick: Rc<dyn Fn(&str)>,
) -> gtk::ListBox {
    let list = ui::boxed_list();
    let marks: Rc<RefCell<Vec<(String, gtk::Image)>>> = Rc::new(RefCell::new(Vec::new()));
    for (value, title, subtitle) in items {
        let row = adw::ActionRow::builder()
            .title(glib::markup_escape_text(title).as_str())
            .subtitle(glib::markup_escape_text(subtitle).as_str())
            .activatable(true)
            .build();
        let mark = gtk::Image::from_icon_name("object-select-symbolic");
        mark.set_visible(value == current);
        row.add_suffix(&mark);
        marks.borrow_mut().push((value.clone(), mark));
        let value = value.clone();
        let marks = marks.clone();
        let on_pick = on_pick.clone();
        row.connect_activated(move |_| {
            for (v, m) in marks.borrow().iter() {
                m.set_visible(*v == value);
            }
            on_pick(&value);
        });
        list.append(&row);
    }
    list
}

fn language_page(s: &RSetup, step: Option<(u32, u32)>, next: Rc<dyn Fn()>) -> adw::NavigationPage {
    let items: Vec<(String, String, String)> = s.info["languages"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|l| {
            (
                l["locale"].as_str().unwrap_or("").to_string(),
                l["name"].as_str().unwrap_or("").to_string(),
                String::new(),
            )
        })
        .collect();
    let weak = Rc::downgrade(s);
    let list = choice_list(
        &items,
        &s.language.borrow(),
        Rc::new(move |v| {
            if let Some(s) = weak.upgrade() {
                *s.language.borrow_mut() = v.to_string();
                let (k, z) = defaults_for(&s.info, v);
                *s.keyboard.borrow_mut() = k;
                *s.timezone.borrow_mut() = z;
                crate::set_language(v);
            }
        }),
    );
    let button = ui::next_button(&tr("Next"));
    let page = ui::page(
        &s.ctx,
        "language",
        step,
        &tr("Welcome to XeeonOS"),
        &tr("Choose your language"),
        &list,
        Some(&button),
    );
    button.connect_clicked(move |_| next());
    page
}

fn keyboard_page(s: &RSetup, step: Option<(u32, u32)>, next: Rc<dyn Fn()>) -> adw::NavigationPage {
    let items: Vec<(String, String, String)> = s.info["keyboards"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|k| {
            let name = k["name"].as_str().unwrap_or("").to_string();
            (
                name.clone(),
                k["title"].as_str().unwrap_or("").to_string(),
                name,
            )
        })
        .collect();
    let weak = Rc::downgrade(s);
    let list = choice_list(
        &items,
        &s.keyboard.borrow(),
        Rc::new(move |v| {
            if let Some(s) = weak.upgrade() {
                *s.keyboard.borrow_mut() = v.to_string();
            }
        }),
    );
    let button = ui::next_button(&tr("Next"));
    let page = ui::page(
        &s.ctx,
        "keyboard",
        step,
        &tr("Keyboard"),
        &tr("Choose the keyboard layout"),
        &list,
        Some(&button),
    );
    button.connect_clicked(move |_| next());
    page
}

fn timezone_page(s: &RSetup, step: Option<(u32, u32)>, next: Rc<dyn Fn()>) -> adw::NavigationPage {
    let zones: Vec<String> = s.info["timezones"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|z| z.as_str().map(String::from))
        .collect();
    let search = gtk::SearchEntry::builder()
        .placeholder_text(tr("Search for a city"))
        .build();
    let current = adw::ActionRow::builder()
        .title(tr("Time zone"))
        .subtitle(s.timezone.borrow().replace('_', " "))
        .css_classes(["property"])
        .build();
    let current_list = ui::boxed_list();
    current_list.append(&current);
    let results = ui::boxed_list();
    let body = gtk::Box::new(gtk::Orientation::Vertical, 12);
    body.append(&current_list);
    body.append(&search);
    body.append(&results);
    let weak = Rc::downgrade(s);
    let fill = move |text: &str| {
        results.remove_all();
        let t = text.to_lowercase().replace(' ', "_");
        if t.len() < 2 {
            results.set_visible(false);
            return;
        }
        let mut shown = 0;
        for z in zones.iter().filter(|z| z.to_lowercase().contains(&t)) {
            let (region, city) = z.rsplit_once('/').unwrap_or(("", z));
            let row = adw::ActionRow::builder()
                .title(city.replace('_', " "))
                .subtitle(region.replace('_', " "))
                .activatable(true)
                .build();
            let weak = weak.clone();
            let z = z.clone();
            let current = current.clone();
            row.connect_activated(move |_| {
                if let Some(s) = weak.upgrade() {
                    *s.timezone.borrow_mut() = z.clone();
                    current.set_subtitle(&z.replace('_', " "));
                }
            });
            results.append(&row);
            shown += 1;
            if shown >= 30 {
                break;
            }
        }
        results.set_visible(shown > 0);
    };
    fill("");
    search.connect_search_changed(move |e| fill(&e.text()));
    let button = ui::next_button(&tr("Next"));
    let page = ui::page(
        &s.ctx,
        "timezone",
        step,
        &tr("Time Zone"),
        &tr("The clock follows it"),
        &body,
        Some(&button),
    );
    button.connect_clicked(move |_| next());
    page
}

fn apps_page(s: &RSetup, step: Option<(u32, u32)>, next: Rc<dyn Fn()>) -> adw::NavigationPage {
    let list = ui::boxed_list();
    let row = adw::SwitchRow::builder()
        .title(tr("Install the default applications"))
        .subtitle(tr(
            "Any of them can be removed later, and others added, with Software.",
        ))
        .active(s.apps.get())
        .build();
    let weak = Rc::downgrade(s);
    row.connect_active_notify(move |r| {
        if let Some(s) = weak.upgrade() {
            s.apps.set(r.is_active());
        }
    });
    list.append(&row);
    let body = gtk::Box::new(gtk::Orientation::Vertical, 12);
    body.append(&list);
    body.append(&ui::note(&tr(
        "Web browser, mail, text editor, image and document viewers, calculator, videos, \
         camera, calendar, contacts and a few more, from Flathub. They are downloaded in \
         the background as soon as there is a network connection.",
    )));
    let button = ui::next_button(&tr("Next"));
    let page = ui::page(
        &s.ctx,
        "apps",
        step,
        &tr("Applications"),
        "",
        &body,
        Some(&button),
    );
    button.connect_clicked(move |_| next());
    page
}

/// "Ivan Sollazzo" -> "ivan"
fn user_from(fullname: &str) -> String {
    fullname
        .split_whitespace()
        .next()
        .unwrap_or("")
        .to_lowercase()
        .chars()
        .filter(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
        .collect()
}

fn valid_user(name: &str) -> bool {
    let mut chars = name.chars();
    name.len() <= 32
        && chars
            .next()
            .is_some_and(|c| c.is_ascii_lowercase() || c == '_')
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '-')
        && !matches!(name, "root" | "bin" | "daemon" | "nobody")
}

fn valid_hostname(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 63
        && !name.starts_with('-')
        && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
}

fn account_page(s: &RSetup, step: Option<(u32, u32)>, next: Rc<dyn Fn()>) -> adw::NavigationPage {
    let names = ui::boxed_list();
    let fullname = adw::EntryRow::builder()
        .title(tr("Full name"))
        .text(&*s.fullname.borrow())
        .build();
    let user = adw::EntryRow::builder()
        .title(tr("User name"))
        .text(&*s.user.borrow())
        .build();
    let host = adw::EntryRow::builder()
        .title(tr("Computer name"))
        .text(&*s.hostname.borrow())
        .build();
    names.append(&fullname);
    names.append(&user);
    names.append(&host);
    let pw_title = gtk::Label::builder()
        .label(tr("Password"))
        .xalign(0.0)
        .css_classes(["heading"])
        .build();
    let pws = ui::boxed_list();
    let pw1 = adw::PasswordEntryRow::builder()
        .title(tr("Password"))
        .build();
    let pw2 = adw::PasswordEntryRow::builder()
        .title(tr("Repeat the password"))
        .build();
    pws.append(&pw1);
    pws.append(&pw2);
    let admin_list = ui::boxed_list();
    let admin = adw::SwitchRow::builder()
        .title(tr("Administrator"))
        .subtitle(tr(
            "Can install updates and change the system settings (sudo).",
        ))
        .active(s.admin.get())
        .build();
    admin_list.append(&admin);
    let problem = ui::note("");
    problem.add_css_class("error");
    let body = gtk::Box::new(gtk::Orientation::Vertical, 12);
    body.append(&names);
    body.append(&pw_title);
    body.append(&pws);
    body.append(&admin_list);
    body.append(&problem);
    let button = ui::next_button(&tr("Next"));
    button.set_sensitive(false);
    let page = ui::page(
        &s.ctx,
        "account",
        step,
        &tr("Your Account"),
        &tr("With this account you log in to the computer."),
        &body,
        Some(&button),
    );

    // The user name follows the full name until it is typed in.
    let typed = Rc::new(Cell::new(!s.user.borrow().is_empty()));
    let check: Rc<dyn Fn()> = {
        let (user, host, pw1, pw2, button, problem) = (
            user.clone(),
            host.clone(),
            pw1.clone(),
            pw2.clone(),
            button.clone(),
            problem.clone(),
        );
        let fullname = fullname.clone();
        Rc::new(move || {
            let u = user.text().to_string();
            let why = if fullname.text().trim().is_empty() {
                Some(String::new())
            } else if !valid_user(&u) {
                Some(tr(
                    "A user name starts with a lowercase letter and has lowercase letters, digits, '-' and '_' only.",
                ))
            } else if !valid_hostname(&host.text()) {
                Some(tr("A computer name has letters, digits and '-' only."))
            } else if pw1.text().is_empty() {
                Some(String::new())
            } else if pw1.text() != pw2.text() {
                Some(if pw2.text().is_empty() {
                    String::new()
                } else {
                    tr("The passwords do not match.")
                })
            } else {
                None
            };
            problem.set_text(why.as_deref().unwrap_or(""));
            button.set_sensitive(why.is_none());
        })
    };
    {
        let (user, typed, check) = (user.clone(), typed.clone(), check.clone());
        fullname.connect_changed(move |e| {
            if !typed.get() {
                user.set_text(&user_from(&e.text()));
            }
            check();
        });
    }
    {
        let (typed, check) = (typed.clone(), check.clone());
        user.connect_changed(move |e| {
            if e.has_focus() || e.focus_child().is_some() {
                typed.set(true);
            }
            check();
        });
    }
    for e in [
        host.clone().upcast::<gtk::Editable>(),
        pw1.clone().upcast(),
        pw2.clone().upcast(),
    ] {
        let check = check.clone();
        e.connect_changed(move |_| check());
    }
    if s.ctx.prefill() {
        fullname.set_text("Ada Lovelace");
        pw1.set_text("xeeonos");
        pw2.set_text("xeeonos");
    }
    let weak = Rc::downgrade(s);
    button.connect_clicked(move |_| {
        let Some(s) = weak.upgrade() else { return };
        *s.fullname.borrow_mut() = fullname.text().trim().to_string();
        *s.user.borrow_mut() = user.text().to_string();
        *s.hostname.borrow_mut() = host.text().to_string();
        *s.password.borrow_mut() = pw1.text().to_string();
        s.admin.set(admin.is_active());
        next();
    });
    page
}

fn disk_password_page(
    s: &RSetup,
    step: Option<(u32, u32)>,
    next: Rc<dyn Fn()>,
) -> adw::NavigationPage {
    let list = ui::boxed_list();
    let same = gtk::CheckButton::new();
    let other = gtk::CheckButton::new();
    other.set_group(Some(&same));
    same.set_active(s.same_disk_password.get());
    other.set_active(!s.same_disk_password.get());
    let same_row = adw::ActionRow::builder()
        .title(tr("Use the account password"))
        .subtitle(tr("One password less to remember"))
        .activatable_widget(&same)
        .build();
    same_row.add_prefix(&same);
    let other_row = adw::ActionRow::builder()
        .title(tr("Use another password"))
        .activatable_widget(&other)
        .build();
    other_row.add_prefix(&other);
    list.append(&same_row);
    list.append(&other_row);
    let pws = ui::boxed_list();
    let pw1 = adw::PasswordEntryRow::builder()
        .title(tr("Disk password"))
        .build();
    let pw2 = adw::PasswordEntryRow::builder()
        .title(tr("Repeat the password"))
        .build();
    pws.append(&pw1);
    pws.append(&pw2);
    pws.set_visible(!s.same_disk_password.get());
    let tpm_list = ui::boxed_list();
    let tpm = adw::SwitchRow::builder()
        .title(tr("Unlock with the security chip (TPM)"))
        .subtitle(tr(
            "Only with Secure Boot on: the password is needed only if something changes.",
        ))
        .active(s.tpm.get())
        .build();
    tpm_list.append(&tpm);
    tpm_list.set_visible(s.info["tpm"].as_bool().unwrap_or(false));
    let body = gtk::Box::new(gtk::Orientation::Vertical, 12);
    body.append(&list);
    body.append(&pws);
    body.append(&tpm_list);
    body.append(&ui::note(&tr(
        "It is typed with the US keyboard layout at the start: letters and digits are in the same place as on most keyboards.",
    )));
    let button = ui::next_button(&tr("Next"));
    let page = ui::page(
        &s.ctx,
        "disk-password",
        step,
        &tr("Disk Password"),
        &tr("You chose to ask for a password at every start. Without it, the disk cannot be read."),
        &body,
        Some(&button),
    );
    let check: Rc<dyn Fn()> = {
        let (other, pw1, pw2, button, pws) = (
            other.clone(),
            pw1.clone(),
            pw2.clone(),
            button.clone(),
            pws.clone(),
        );
        Rc::new(move || {
            pws.set_visible(other.is_active());
            button.set_sensitive(
                !other.is_active() || (!pw1.text().is_empty() && pw1.text() == pw2.text()),
            );
        })
    };
    for c in [same.clone(), other.clone()] {
        let check = check.clone();
        c.connect_toggled(move |_| check());
    }
    for e in [pw1.clone(), pw2.clone()] {
        let check = check.clone();
        e.connect_changed(move |_| check());
    }
    check();
    let weak = Rc::downgrade(s);
    button.connect_clicked(move |_| {
        let Some(s) = weak.upgrade() else { return };
        s.same_disk_password.set(same.is_active());
        *s.disk_password.borrow_mut() = pw1.text().to_string();
        s.tpm.set(tpm.is_active() && tpm.is_visible());
        next();
    });
    page
}

/// The answers, as `xctl setup --answers` reads them.
fn answers(s: &RSetup) -> String {
    let mut a = vec![
        format!("language={}", s.language.borrow()),
        format!("keyboard={}", s.keyboard.borrow()),
        format!("timezone={}", s.timezone.borrow()),
        format!("hostname={}", s.hostname.borrow()),
        format!("user={}", s.user.borrow()),
        format!("fullname={}", s.fullname.borrow()),
        format!("password={}", s.password.borrow()),
        format!("admin={}", if s.admin.get() { "yes" } else { "no" }),
        format!("apps={}", if s.apps.get() { "yes" } else { "no" }),
    ];
    if s.info["encrypt"].as_bool().unwrap_or(false) {
        a.push("encrypt=yes".into());
        if !s.same_disk_password.get() {
            a.push(format!("disk_password={}", s.disk_password.borrow()));
        }
        if s.tpm.get() {
            a.push("tpm=yes".into());
        }
    }
    a.join("\n") + "\n"
}

fn write_private(path: &str, text: &str) -> std::io::Result<()> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    let mut f = std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(path)?;
    f.write_all(text.as_bytes())
}

fn apply(s: &RSetup) {
    s.ctx.push(&ui::busy_page(
        &s.ctx,
        "applying",
        &tr("Setting up XeeonOS..."),
    ));
    let s = s.clone();
    glib::spawn_future_local(async move {
        let _ = std::fs::remove_file(KEY);
        if let Err(e) = write_private(ANSWERS, &answers(&s)) {
            s.ctx.nav.pop();
            ui::message(&s.ctx, &tr("The setup did not succeed"), &e.to_string());
            return;
        }
        let (ok, _, errors) = ui::run(&[
            XCTL.as_str(),
            "setup",
            "--answers",
            ANSWERS,
            "--key-file",
            KEY,
        ])
        .await;
        let _ = std::fs::remove_file(ANSWERS);
        if !ok {
            s.ctx.nav.pop();
            ui::message(
                &s.ctx,
                &tr("The setup did not succeed"),
                &ui::xctl_error(&errors),
            );
            return;
        }
        match std::fs::read_to_string(KEY) {
            Ok(key) => s.ctx.replace(&key_page(&s, key.trim())),
            Err(_) => s.ctx.replace(&done_page(&s)),
        }
    });
}

fn key_page(s: &RSetup, key: &str) -> adw::NavigationPage {
    let label = gtk::Label::builder()
        .label(key)
        .selectable(true)
        .wrap(true)
        .css_classes(["recovery-key", "card"])
        .build();
    let saved = gtk::CheckButton::with_label(&tr("I saved the key in a safe place"));
    saved.set_halign(gtk::Align::Center);
    let body = gtk::Box::new(gtk::Orientation::Vertical, 18);
    body.append(&label);
    body.append(&ui::note(&tr("It is shown only now.")));
    body.append(&saved);
    let button = ui::next_button(&tr("Next"));
    button.set_sensitive(false);
    let b = button.clone();
    saved.connect_toggled(move |c| b.set_sensitive(c.is_active()));
    if s.ctx.drive {
        saved.set_active(true);
    }
    let page = ui::page(
        &s.ctx,
        "recovery-key",
        None,
        &tr("Recovery Key"),
        &tr(
            "If you forget the disk password, this key is the only way to read your data. Write it down or take a photo, and keep it somewhere safe.",
        ),
        &body,
        Some(&button),
    );
    let weak = Rc::downgrade(s);
    button.connect_clicked(move |_| {
        let _ = std::fs::remove_file(KEY);
        if let Some(s) = weak.upgrade() {
            s.ctx.replace(&done_page(&s));
        }
    });
    page
}

fn done_page(s: &RSetup) -> adw::NavigationPage {
    let button = ui::next_button(&tr("Start Using XeeonOS"));
    button.set_halign(gtk::Align::Center);
    button.add_css_class("pill");
    let status = adw::StatusPage::builder()
        .icon_name("emblem-ok-symbolic")
        .title(tr("All Done"))
        .description(if s.apps.get() {
            tr("XeeonOS is set up. The default applications are downloaded in the background.")
        } else {
            tr("XeeonOS is set up.")
        })
        .child(&button)
        .build();
    let view = adw::ToolbarView::new();
    view.add_top_bar(&s.ctx.header(None));
    view.set_content(Some(&status));
    let ctx = s.ctx.clone();
    button.connect_clicked(move |_| ctx.quit(ui::EXIT_DONE));
    adw::NavigationPage::builder()
        .title(tr("All Done"))
        .tag("done")
        .child(&view)
        .build()
}

fn tour(s: &RSetup) {
    let mut steps: Vec<Box<dyn Fn()>> = Vec::new();
    for n in 1..s.steps.len() {
        let s = s.clone();
        steps.push(Box::new(move || s.ctx.push(&page_for(&s, n))));
    }
    let s2 = s.clone();
    steps.push(Box::new(move || {
        s2.ctx
            .push(&key_page(&s2, "abcd-efgh-ijkl-mnop-qrst-uvwx-yzab-cdef"))
    }));
    let s3 = s.clone();
    steps.push(Box::new(move || s3.ctx.push(&done_page(&s3))));
    ui::tour(steps);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names() {
        assert_eq!(user_from("Ivan Sollazzo"), "ivan");
        assert_eq!(user_from("  José  "), "jos");
        assert!(valid_user("ivan"));
        assert!(!valid_user("Ivan"));
        assert!(!valid_user("root"));
        assert!(valid_hostname("pc-di-ivan"));
        assert!(!valid_hostname("pc di ivan"));
    }
}
