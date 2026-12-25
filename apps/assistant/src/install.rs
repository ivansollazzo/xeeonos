//! The installer: language, checks, network, how, which disk (or the
//! partition editor), disk password, summary, then `xctl install-system
//! --plan` with its progress. The plan is the JSON of xctl's install/plan.rs;
//! xctl checks it (`--validate`) and carries it out.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use adw::prelude::*;
use gettextrs::gettext as tr;
use gtk::glib;
use serde_json::{Value, json};

use crate::ui::{self, Rcx, XCTL};
use crate::{net, partitions};

const DIR: &str = "/run/xeeonos-assistant";
pub const DISK_INFO: &str = "/run/xeeonos-assistant/disks.json";
pub const PLAN: &str = "/run/xeeonos-assistant/plan.json";
const STATUS: &str = "/run/xeeonos-assistant/install-status";
/// The steps in the header: how, disk, password, summary.
const STEPS: u32 = 4;

pub struct Inst {
    pub ctx: Rcx,
    /// `xctl install-system --list-disks` (disks, sizes, download, version).
    pub disks: RefCell<Value>,
    /// `xctl install-system --check`.
    checks: RefCell<Value>,
    /// `xctl setup --info` (languages, keyboards).
    locales: RefCell<Value>,
    loaded: Cell<bool>,
    language: RefCell<String>,
    keyboard: RefCell<String>,
    how: RefCell<String>,
    disk: RefCell<String>,
    pub plan: RefCell<Value>,
    encrypt: Cell<bool>,
}

pub type RInst = Rc<Inst>;

pub fn start(ctx: &Rcx) {
    let _ = std::fs::create_dir_all(DIR);
    let inst = Rc::new(Inst {
        ctx: ctx.clone(),
        disks: RefCell::new(Value::Null),
        checks: RefCell::new(Value::Null),
        locales: RefCell::new(Value::Null),
        loaded: Cell::new(false),
        language: RefCell::new(current_language()),
        keyboard: RefCell::new(String::new()),
        how: RefCell::new(String::new()),
        disk: RefCell::new(String::new()),
        plan: RefCell::new(Value::Null),
        encrypt: Cell::new(false),
    });
    ctx.keep(inst.clone());
    ctx.replace(&ui::busy_page(
        ctx,
        "loading",
        &tr("Looking at the computer..."),
    ));
    let i = inst.clone();
    glib::spawn_future_local(async move {
        if let Ok(v) = ui::xctl_json(&["setup", "--info"]).await {
            *i.locales.borrow_mut() = v;
        }
        if i.keyboard.borrow().is_empty() {
            let k = default_keyboard(&i, &i.language.borrow());
            *i.keyboard.borrow_mut() = k;
        }
        i.ctx.replace(&welcome(&i));
        if i.ctx.tour {
            tour(&i);
        }
        load(&i).await;
    });
}

/// The disks and the checks (slow: it looks inside the file systems).
async fn load(i: &RInst) {
    let checks = ui::xctl_json(&["install-system", "--check"]).await;
    let disks = ui::xctl_json(&["install-system", "--list-disks"]).await;
    match disks {
        Ok(d) => {
            let _ = std::fs::write(DISK_INFO, d.to_string());
            *i.disks.borrow_mut() = d;
        }
        Err(e) => {
            *i.disks.borrow_mut() = json!({"disks": [], "error": e});
        }
    }
    *i.checks.borrow_mut() = checks.unwrap_or(Value::Null);
    i.loaded.set(true);
}

fn current_language() -> String {
    std::env::var("LANG")
        .ok()
        .filter(|l| l.contains('_'))
        .unwrap_or_else(|| "en_US.UTF-8".into())
}

fn default_keyboard(i: &RInst, language: &str) -> String {
    i.locales.borrow()["languages"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|l| l["locale"] == language)
        .and_then(|l| l["keyboard"].as_str())
        .unwrap_or("us")
        .to_string()
}

fn welcome(i: &RInst) -> adw::NavigationPage {
    let ctx = &i.ctx;
    let body = gtk::Box::new(gtk::Orientation::Vertical, 18);
    let group = ui::boxed_list();
    let locales = i.locales.borrow().clone();
    let langs: Vec<(String, String)> = locales["languages"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|l| {
            (
                l["locale"].as_str().unwrap_or("").to_string(),
                l["name"].as_str().unwrap_or("").to_string(),
            )
        })
        .collect();
    let keys: Vec<(String, String)> = locales["keyboards"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|k| {
            (
                k["name"].as_str().unwrap_or("").to_string(),
                k["title"].as_str().unwrap_or("").to_string(),
            )
        })
        .collect();
    let lang_names: Vec<&str> = langs.iter().map(|l| l.1.as_str()).collect();
    let key_names: Vec<&str> = keys.iter().map(|k| k.1.as_str()).collect();
    let lang_row = adw::ComboRow::builder()
        .title(tr("Language"))
        .model(&gtk::StringList::new(&lang_names))
        .build();
    let key_row = adw::ComboRow::builder()
        .title(tr("Keyboard"))
        .model(&gtk::StringList::new(&key_names))
        .build();
    if let Some(n) = langs.iter().position(|l| *l.0 == *i.language.borrow()) {
        lang_row.set_selected(n as u32);
    }
    if let Some(n) = keys.iter().position(|k| *k.0 == *i.keyboard.borrow()) {
        key_row.set_selected(n as u32);
    }
    group.append(&lang_row);
    group.append(&key_row);
    group.set_visible(!langs.is_empty());
    body.append(&group);
    let button = ui::next_button(&tr("Install XeeonOS"));
    button.set_halign(gtk::Align::Center);
    button.add_css_class("pill");
    body.append(&button);

    let version = i.disks.borrow()["version"].as_str().map(ui::version_name);
    let subtitle = match version {
        Some(v) => tr("This program installs XeeonOS {version} on the computer. Choose the language and press Install.")
            .replace("{version}", &v),
        None => tr("This program installs XeeonOS on the computer. Choose the language and press Install."),
    };
    // The logo first, then the welcome.
    let heading = gtk::Box::new(gtk::Orientation::Vertical, 6);
    heading.set_margin_bottom(6);
    heading.append(&logo());
    heading.append(
        &gtk::Label::builder()
            .label(tr("Welcome"))
            .css_classes(["title-1"])
            .margin_top(18)
            .build(),
    );
    heading.append(
        &gtk::Label::builder()
            .label(&subtitle)
            .wrap(true)
            .justify(gtk::Justification::Center)
            .css_classes(["dim-label"])
            .build(),
    );
    body.prepend(&heading);
    let page = ui::page(ctx, "welcome", None, "", "", &body, None);

    let weak = Rc::downgrade(i);
    let langs2 = langs.clone();
    lang_row.connect_selected_notify(move |row| {
        let Some(i) = weak.upgrade() else { return };
        let Some((locale, _)) = langs2.get(row.selected() as usize) else {
            return;
        };
        if *locale == *i.language.borrow() {
            return;
        }
        *i.language.borrow_mut() = locale.clone();
        *i.keyboard.borrow_mut() = default_keyboard(&i, locale);
        crate::set_language(locale);
        // The texts again, in the new language.
        i.ctx.replace(&welcome(&i));
    });
    let weak = Rc::downgrade(i);
    key_row.connect_selected_notify(move |row| {
        let Some(i) = weak.upgrade() else { return };
        if let Some((k, _)) = keys.get(row.selected() as usize) {
            *i.keyboard.borrow_mut() = k.clone();
        }
    });
    let weak = Rc::downgrade(i);
    button.connect_clicked(move |_| {
        if let Some(i) = weak.upgrade() {
            after_welcome(&i);
        }
    });
    page
}

/// The wordmark, dark or light as the style is.
pub fn logo() -> gtk::Widget {
    let dark = adw::StyleManager::default().is_dark();
    let file = format!(
        "/usr/share/icons/hicolor/scalable/apps/{}.svg",
        if dark {
            "xeeonos-text-dark"
        } else {
            "xeeonos-text"
        }
    );
    if std::path::Path::new(&file).exists() {
        let p = gtk::Picture::for_filename(&file);
        p.set_can_shrink(true);
        p.set_content_fit(gtk::ContentFit::Contain);
        // The picture's own size is huge (an SVG): at most 280 pixels
        // wide, its height follows.
        adw::Clamp::builder()
            .maximum_size(280)
            .tightening_threshold(280)
            .child(&p)
            .build()
            .upcast()
    } else {
        gtk::Label::builder()
            .label("XeeonOS")
            .css_classes(["title-1"])
            .build()
            .upcast()
    }
}

/// After the welcome page: wait for the disks, then the checks (only if
/// something is wrong), the network (only if needed), how.
fn after_welcome(i: &RInst) {
    if !i.loaded.get() {
        i.ctx.push(&ui::busy_page(
            &i.ctx,
            "loading-disks",
            &tr("Looking at the disks..."),
        ));
        let weak = Rc::downgrade(i);
        glib::timeout_add_local(std::time::Duration::from_millis(300), move || {
            let Some(i) = weak.upgrade() else {
                return glib::ControlFlow::Break;
            };
            if !i.loaded.get() {
                return glib::ControlFlow::Continue;
            }
            // Only if the person is still waiting there (not gone back).
            let waiting = i
                .ctx
                .nav
                .visible_page()
                .and_then(|p| p.tag())
                .is_some_and(|t| t == "loading-disks");
            if waiting {
                i.ctx.nav.pop();
                after_welcome(&i);
            }
            glib::ControlFlow::Break
        });
        return;
    }
    let checks = i.checks.borrow().clone();
    let problems = checks
        .as_array()
        .into_iter()
        .flatten()
        .any(|c| c["level"] != "ok");
    if problems || i.ctx.tour {
        i.ctx.push(&checks_page(i, &checks));
    } else {
        after_checks(i);
    }
}

fn checks_page(i: &RInst, checks: &Value) -> adw::NavigationPage {
    let list = ui::boxed_list();
    let mut error = false;
    for c in checks.as_array().into_iter().flatten() {
        let level = c["level"].as_str().unwrap_or("ok");
        error |= level == "error";
        let row = adw::ActionRow::builder()
            .title(check_title(c))
            .subtitle(glib::markup_escape_text(&check_text(c)).as_str())
            .subtitle_lines(0)
            .build();
        let icon = match level {
            "ok" => "object-select-symbolic",
            "warning" => "dialog-warning-symbolic",
            _ => "dialog-error-symbolic",
        };
        let image = gtk::Image::from_icon_name(icon);
        image.add_css_class(match level {
            "ok" => "success",
            "warning" => "warning",
            _ => "error",
        });
        row.add_prefix(&image);
        list.append(&row);
    }
    let (heading, subtitle, label) = if error {
        (
            tr("XeeonOS cannot be installed here"),
            tr("The problem below must be fixed first."),
            None,
        )
    } else {
        (
            tr("Before installing"),
            tr("XeeonOS can be installed, but read this first."),
            Some(tr("Install Anyway")),
        )
    };
    let button = label.map(|l| ui::next_button(&l));
    let page = ui::page(
        &i.ctx,
        "checks",
        None,
        &heading,
        &subtitle,
        &list,
        button.as_ref(),
    );
    if let Some(b) = button {
        let weak = Rc::downgrade(i);
        b.connect_clicked(move |_| {
            if let Some(i) = weak.upgrade() {
                after_checks(&i);
            }
        });
    }
    page
}

fn check_title(c: &Value) -> String {
    match c["id"].as_str().unwrap_or("") {
        "uefi" => "UEFI".into(),
        "secureboot" => "Secure Boot".into(),
        "memory" => tr("Memory"),
        "disks" => tr("Disk health"),
        "power" => tr("Power supply"),
        _ => c["title"].as_str().unwrap_or("").to_string(),
    }
}

/// The text of a check in the person's language (xctl's, in English, if
/// it is a text this app does not know).
fn check_text(c: &Value) -> String {
    let v = &c["values"];
    let val = |k: &str| match &v[k] {
        Value::String(s) => s.clone(),
        other => other.to_string(),
    };
    let text = match c["key"].as_str().unwrap_or("") {
        "uefi-ok" => tr("The computer started in UEFI mode."),
        "uefi-error" => tr(
            "The computer started in legacy BIOS mode: XeeonOS needs UEFI. Turn on UEFI in the firmware settings (and turn off CSM or Legacy), then start the installation medium again.",
        ),
        "secureboot-on" => tr("On."),
        "secureboot-setup" => tr(
            "In setup mode: the keys of XeeonOS are enrolled at the first start, and Secure Boot turns on.",
        ),
        "secureboot-off" => tr("Off. XeeonOS works without it; it can be turned on later."),
        "memory-error" => tr("{gb} GB: XeeonOS needs at least 2 GB of memory."),
        "memory-warning" => tr("{gb} GB: XeeonOS works, but 4 GB or more are recommended."),
        "memory-ok" => tr("{gb} GB."),
        "disks-ok" => tr("Disks found: {n}; none reports problems."),
        "disks-warning" => tr(
            "{disks}: reports that it is failing (SMART). Better not to install on it, and to copy its files somewhere safe.",
        ),
        "power-mains" => tr("Charger connected (battery {level}%)."),
        "power-ok" => tr("Battery {level}%."),
        "power-warning" => tr("Battery {level}%: connect the charger before installing."),
        _ => return c["text"].as_str().unwrap_or("").to_string(),
    };
    ["gb", "n", "disks", "level"]
        .iter()
        .fold(text, |t, k| t.replace(&format!("{{{k}}}"), &val(k)))
}

/// A partition's name from xctl, in the person's language when it is one
/// of xctl's own.
pub fn item_title(title: &str) -> String {
    match title {
        "EFI System Partition" => tr("EFI partition"),
        "Boot (kernels)" => tr("Boot (kernels)"),
        "New partition" => tr("New partition"),
        "Partition" => tr("Partition"),
        other => other.to_string(),
    }
}

/// What the plan does, for people: (line, whether data is lost).
fn operations(v: &Value, how: &str, disk_name: &str) -> Vec<(String, bool)> {
    let size = |i: &Value, k: &str| ui::human(i[k].as_u64().unwrap_or(0));
    match how {
        "whole" => vec![(
            tr("Erase the whole disk {disk} and install XeeonOS").replace("{disk}", disk_name),
            true,
        )],
        "free" => vec![
            (
                tr("Install XeeonOS in the free space of {disk}").replace("{disk}", disk_name),
                false,
            ),
            (
                match v["boot"].as_str().unwrap_or("") {
                    "esp" => tr("Create a new EFI partition (1 GiB)"),
                    "xbootldr" => tr("Create a boot partition (1 GiB) for the kernels"),
                    _ => tr("Use the existing EFI partition"),
                },
                false,
            ),
        ],
        _ => {
            let mut ops = Vec::new();
            let mut xeeonos = 0;
            for i in v["items"].as_array().into_iter().flatten() {
                let name = format!(
                    "{} ({})",
                    item_title(i["title"].as_str().unwrap_or("")),
                    i["node"].as_str().unwrap_or("").trim_start_matches("/dev/")
                );
                match i["role"].as_str().unwrap_or("") {
                    "resized" => ops.push((
                        tr("Resize {name}: {from} → {to}")
                            .replace("{name}", &name)
                            .replace("{from}", &size(i, "from"))
                            .replace("{to}", &size(i, "size")),
                        false,
                    )),
                    "deleted" => ops.push((
                        tr("Delete {name}, {size}")
                            .replace("{name}", &name)
                            .replace("{size}", &size(i, "size")),
                        true,
                    )),
                    "created" => ops.push((
                        tr("Create the partition {name}: {fs}, {size}")
                            .replace("{name}", i["title"].as_str().unwrap_or(""))
                            .replace(
                                "{fs}",
                                &i["filesystem"].as_str().unwrap_or("").to_uppercase(),
                            )
                            .replace("{size}", &size(i, "size")),
                        false,
                    )),
                    "new-esp" => ops.push((
                        tr("Create a new EFI partition ({size})")
                            .replace("{size}", &size(i, "size")),
                        false,
                    )),
                    "boot" => ops.push((
                        tr("Create a boot partition ({size}) for the kernels")
                            .replace("{size}", &size(i, "size")),
                        false,
                    )),
                    "efi" => ops.push((
                        tr("Use {name} as the EFI partition").replace("{name}", &name),
                        false,
                    )),
                    "xeeonos" | "xeeonos-data" => xeeonos += i["size"].as_u64().unwrap_or(0),
                    _ => {}
                }
            }
            if xeeonos > 0 {
                ops.push((
                    tr("Create XeeonOS ({size})").replace("{size}", &ui::human(xeeonos)),
                    false,
                ));
            }
            ops
        }
    }
}

fn after_checks(i: &RInst) {
    let download = i.disks.borrow()["download"].as_bool().unwrap_or(false);
    if !download || i.ctx.tour {
        i.ctx.push(&how_page(i));
        return;
    }
    let i = i.clone();
    glib::spawn_future_local(async move {
        if net::online().await {
            i.ctx.push(&how_page(&i));
        } else {
            let weak = Rc::downgrade(&i);
            let page = net::page(
                &i.ctx,
                "network",
                None,
                true,
                Rc::new(move || {
                    if let Some(i) = weak.upgrade() {
                        i.ctx.push(&how_page(&i));
                    }
                }),
            );
            i.ctx.push(&page);
        }
    });
}

fn how_page(i: &RInst) -> adw::NavigationPage {
    let list = ui::boxed_list();
    let choices = [
        (
            "whole",
            "drive-harddisk-symbolic",
            tr("Erase a disk and install XeeonOS"),
            tr("Everything on the chosen disk is erased."),
        ),
        (
            "free",
            "view-dual-symbolic",
            tr("Install next to another system"),
            tr(
                "In the free space of a disk with Windows or another Linux. The other partitions are not touched.",
            ),
        ),
        (
            "manual",
            "applications-engineering-symbolic",
            tr("Manual"),
            tr(
                "Resize, delete and create partitions; choose the EFI partition and the space for XeeonOS.",
            ),
        ),
    ];
    for (how, icon, title, subtitle) in choices {
        let row = ui::nav_row(icon, &title, &subtitle);
        row.set_subtitle_lines(0);
        let weak = Rc::downgrade(i);
        row.connect_activated(move |_| {
            if let Some(i) = weak.upgrade() {
                *i.how.borrow_mut() = how.to_string();
                i.ctx.push(&disk_page(&i));
            }
        });
        list.append(&row);
    }
    ui::page(
        &i.ctx,
        "how",
        Some((1, STEPS)),
        &tr("How do you want to install XeeonOS?"),
        "",
        &list,
        None,
    )
}

/// Why a disk does not fit the chosen way (None: it fits).
fn unfit(i: &RInst, d: &Value) -> Option<String> {
    let info = i.disks.borrow();
    let min = info["min_size"].as_u64().unwrap_or(24 << 30);
    let size = d["size"].as_u64().unwrap_or(0);
    let largest = d["free"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|f| f["size"].as_u64())
        .max()
        .unwrap_or(0);
    match i.how.borrow().as_str() {
        "whole" if size < min => {
            Some(tr("too small: XeeonOS needs at least {size}").replace("{size}", &ui::human(min)))
        }
        "free" if !d["gpt"].as_bool().unwrap_or(false) => Some(tr("no GPT partition table")),
        "free" if largest < min => Some(
            tr("{free} free: XeeonOS needs {size}")
                .replace("{free}", &ui::human(largest))
                .replace("{size}", &ui::human(min)),
        ),
        _ => None,
    }
}

/// "nvme0n1 · 476.9 GiB · 3 partitions (Windows 11)"
fn disk_subtitle(d: &Value) -> String {
    let path = d["path"].as_str().unwrap_or("").trim_start_matches("/dev/");
    let mut parts = vec![path.to_string(), ui::human(d["size"].as_u64().unwrap_or(0))];
    let n = d["partitions"].as_array().map_or(0, Vec::len);
    let systems: Vec<&str> = d["systems"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect();
    parts.push(match n {
        0 => tr("empty"),
        1 => tr("1 partition"),
        n => tr("{n} partitions").replace("{n}", &n.to_string()),
    });
    let mut text = parts.join(" · ");
    if !systems.is_empty() {
        text.push_str(&format!(" ({})", systems.join(", ")));
    }
    text
}

fn disk_page(i: &RInst) -> adw::NavigationPage {
    let list = ui::boxed_list();
    let next = ui::next_button(&tr("Next"));
    next.set_sensitive(false);
    let disks = i.disks.borrow().clone();
    let mut group: Option<gtk::CheckButton> = None;
    let mut first: Option<gtk::CheckButton> = None;
    for d in disks["disks"].as_array().into_iter().flatten() {
        let path = d["path"].as_str().unwrap_or("").to_string();
        let model = d["model"]
            .as_str()
            .filter(|m| !m.is_empty())
            .unwrap_or(&path)
            .to_string();
        let mut subtitle = disk_subtitle(d);
        let why = unfit(i, d);
        if let Some(w) = &why {
            subtitle = format!("{subtitle} · {w}");
        }
        if d["failing"].as_bool().unwrap_or(false) {
            subtitle = format!("{subtitle} · {}", tr("reports that it is failing"));
        }
        let row = adw::ActionRow::builder()
            .title(glib::markup_escape_text(&model).as_str())
            .subtitle(glib::markup_escape_text(&subtitle).as_str())
            .subtitle_lines(0)
            .build();
        let icon = match d["transport"].as_str().unwrap_or("") {
            "usb" => "drive-removable-media-symbolic",
            _ => "drive-harddisk-symbolic",
        };
        row.add_prefix(&gtk::Image::from_icon_name(icon));
        let check = gtk::CheckButton::new();
        check.set_group(group.as_ref());
        if group.is_none() {
            group = Some(check.clone());
        }
        check.set_valign(gtk::Align::Center);
        row.add_suffix(&check);
        row.set_activatable_widget(Some(&check));
        if why.is_some() {
            row.set_sensitive(false);
        } else if first.is_none() {
            first = Some(check.clone());
        }
        if *i.disk.borrow() == path {
            check.set_active(true);
            next.set_sensitive(true);
        }
        let weak = Rc::downgrade(i);
        let next2 = next.clone();
        check.connect_toggled(move |c| {
            if c.is_active()
                && let Some(i) = weak.upgrade()
            {
                *i.disk.borrow_mut() = path.clone();
                next2.set_sensitive(true);
            }
        });
        list.append(&row);
    }
    if disks["disks"].as_array().is_none_or(Vec::is_empty) {
        let row = adw::ActionRow::builder()
            .title(tr("No disk found"))
            .subtitle(disks["error"].as_str().unwrap_or(""))
            .build();
        list.append(&row);
    }
    if i.ctx.prefill()
        && let Some(f) = &first
    {
        f.set_active(true);
    }
    let subtitle = match i.how.borrow().as_str() {
        "whole" => tr("Erase a disk and install XeeonOS"),
        "free" => tr("XeeonOS goes into the free space of the disk"),
        _ => tr("Then you choose what to do with its partitions"),
    };
    let page = ui::page(
        &i.ctx,
        "disk",
        Some((2, STEPS)),
        &tr("Choose the Disk"),
        &subtitle,
        &list,
        Some(&next),
    );
    let weak = Rc::downgrade(i);
    next.connect_clicked(move |_| {
        let Some(i) = weak.upgrade() else { return };
        let disk = i.disk.borrow().clone();
        let how = i.how.borrow().clone();
        if how == "manual" {
            let d = i.disks.borrow()["disks"]
                .as_array()
                .into_iter()
                .flatten()
                .find(|d| d["path"] == disk.as_str())
                .cloned()
                .unwrap_or(Value::Null);
            let i2 = i.clone();
            let page = partitions::page(
                &i,
                &d,
                Rc::new(move |plan| {
                    *i2.plan.borrow_mut() = plan;
                    i2.ctx.push(&encrypt_page(&i2));
                }),
            );
            i.ctx.push(&page);
        } else {
            *i.plan.borrow_mut() = json!({"disk": disk, "mode": how});
            i.ctx.push(&encrypt_page(&i));
        }
    });
    page
}

fn encrypt_page(i: &RInst) -> adw::NavigationPage {
    let list = ui::boxed_list();
    let row = adw::SwitchRow::builder()
        .title(tr("Ask for a password at startup"))
        .subtitle(tr("A stolen disk cannot be read without the password."))
        .active(i.encrypt.get())
        .build();
    list.append(&row);
    let body = gtk::Box::new(gtk::Orientation::Vertical, 12);
    body.append(&list);
    body.append(&ui::note(&tr(
        "You choose the password at the first start, and get a recovery key to keep. \
         Without a password the computer starts without asking for it.\n\n\
         You can change it at any time, in the settings or in Recovery.",
    )));
    let next = ui::next_button(&tr("Next"));
    let page = ui::page(
        &i.ctx,
        "password",
        Some((3, STEPS)),
        &tr("Disk Password"),
        &tr("The data on the disk is always encrypted."),
        &body,
        Some(&next),
    );
    let weak = Rc::downgrade(i);
    row.connect_active_notify(move |r| {
        if let Some(i) = weak.upgrade() {
            i.encrypt.set(r.is_active());
        }
    });
    let weak = Rc::downgrade(i);
    next.connect_clicked(move |_| {
        let Some(i) = weak.upgrade() else { return };
        i.ctx.push(&ui::busy_page(
            &i.ctx,
            "checking",
            &tr("Checking the plan..."),
        ));
        glib::spawn_future_local(async move {
            let result = validate(&i).await;
            i.ctx.nav.pop();
            match result {
                Ok(v) => i.ctx.push(&summary_page(&i, &v)),
                Err(e) => ui::message(&i.ctx, &tr("The plan does not work"), &e),
            }
        });
    });
    page
}

/// The plan with the answers so far, written for xctl.
fn plan_json(i: &RInst) -> Value {
    let mut plan = i.plan.borrow().clone();
    plan["encrypt"] = json!(i.encrypt.get());
    plan["language"] = json!(*i.language.borrow());
    plan["keyboard"] = json!(*i.keyboard.borrow());
    plan
}

/// xctl's verdict on the plan: layout, operations, errors.
pub async fn validate_plan(plan: &Value) -> Result<Value, String> {
    std::fs::write(PLAN, plan.to_string()).map_err(|e| e.to_string())?;
    ui::xctl_json(&[
        "install-system",
        "--validate",
        "--plan",
        PLAN,
        "--disk-info",
        DISK_INFO,
    ])
    .await
}

async fn validate(i: &RInst) -> Result<Value, String> {
    let v = validate_plan(&plan_json(i)).await?;
    let errors: Vec<&str> = v["errors"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect();
    if errors.is_empty() {
        Ok(v)
    } else {
        Err(errors.join("\n\n"))
    }
}

fn summary_page(i: &RInst, v: &Value) -> adw::NavigationPage {
    let plan = plan_json(i);
    let disks = i.disks.borrow().clone();
    let disk_path = plan["disk"].as_str().unwrap_or("").to_string();
    let disk = disks["disks"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|d| d["path"] == disk_path.as_str())
        .cloned()
        .unwrap_or(Value::Null);
    let how = plan["mode"].as_str().unwrap_or("").to_string();
    let losing = how == "whole" || plan["delete"].as_array().is_some_and(|d| !d.is_empty());
    let name = disk_path.trim_start_matches("/dev/").to_string();

    let body = gtk::Box::new(gtk::Orientation::Vertical, 18);
    let facts = adw::PreferencesGroup::new();
    let fact = |title: &str, value: &str| {
        let row = adw::ActionRow::builder()
            .title(title)
            .subtitle(glib::markup_escape_text(value).as_str())
            .css_classes(["property"])
            .build();
        facts.add(&row);
    };
    if let Some(v) = disks["version"].as_str() {
        fact("XeeonOS", &ui::version_name(v));
    }
    let model = disk["model"].as_str().unwrap_or("");
    fact(
        &tr("Disk"),
        &format!(
            "{model} · {name} · {}",
            ui::human(disk["size"].as_u64().unwrap_or(0))
        ),
    );
    fact(
        &tr("Mode"),
        &match how.as_str() {
            "whole" => tr("Erase the disk"),
            "free" => tr("Next to another system"),
            _ => tr("Manual"),
        },
    );
    fact(
        &tr("Password at startup"),
        &if i.encrypt.get() { tr("Yes") } else { tr("No") },
    );
    body.append(&facts);

    let ops = adw::PreferencesGroup::builder()
        .title(tr("What will be done"))
        .build();
    for (text, losing) in operations(v, &how, &name) {
        let row = adw::ActionRow::builder()
            .title(glib::markup_escape_text(&text).as_str())
            .build();
        if losing {
            row.add_css_class("error");
            row.add_prefix(&gtk::Image::from_icon_name("user-trash-symbolic"));
        }
        ops.add(&row);
    }
    body.append(&ops);

    let button = gtk::Button::builder()
        .label(if losing {
            tr("Erase and Install")
        } else {
            tr("Install")
        })
        .css_classes([if losing {
            "destructive-action"
        } else {
            "suggested-action"
        }])
        .build();
    if losing {
        let warn = adw::ActionRow::builder()
            .title(if how == "whole" {
                tr("Everything on {disk} will be erased.").replace("{disk}", &name)
            } else {
                tr("The partitions to delete will be erased with everything on them.")
            })
            .subtitle(tr("It cannot be undone."))
            .build();
        warn.add_prefix(&gtk::Image::from_icon_name("dialog-warning-symbolic"));
        let warn_list = ui::boxed_list();
        warn_list.append(&warn);
        body.append(&warn_list);
        let entry = adw::EntryRow::builder()
            .title(tr("To confirm, type {disk}").replace("{disk}", &name))
            .build();
        let entry_list = ui::boxed_list();
        entry_list.append(&entry);
        body.append(&entry_list);
        button.set_sensitive(false);
        let b = button.clone();
        let want = name.clone();
        entry.connect_changed(move |e| b.set_sensitive(e.text().trim() == want));
        if i.ctx.prefill() {
            entry.set_text(&name);
        }
    }
    let page = ui::page(
        &i.ctx,
        "summary",
        Some((4, STEPS)),
        &tr("Ready to Install"),
        "",
        &body,
        Some(&button),
    );
    let weak = Rc::downgrade(i);
    button.connect_clicked(move |_| {
        let Some(i) = weak.upgrade() else { return };
        if i.ctx.tour {
            return;
        }
        let plan = plan_json(&i);
        installing(&i, plan);
    });
    page
}

/// The phases of xctl install-system, for people.
fn phase_title(phase: &str) -> String {
    match phase {
        "download" => tr("Downloading the system"),
        "verify" => tr("Checking the signature and the files"),
        "partitions" => tr("Creating the partitions"),
        "write" => tr("Writing the system"),
        "boot" => tr("Installing the boot loader"),
        other => other.to_string(),
    }
}

fn installing(i: &RInst, plan: Value) {
    let download = i.disks.borrow()["download"].as_bool().unwrap_or(false);
    let mut phases = vec!["verify", "partitions", "write", "boot"];
    if download {
        phases.insert(0, "download");
    }
    let list = ui::boxed_list();
    let mut rows = Vec::new();
    for p in &phases {
        let row = adw::ActionRow::builder().title(phase_title(p)).build();
        let icon = gtk::Image::from_icon_name("content-loading-symbolic");
        icon.add_css_class("dim-label");
        row.add_prefix(&icon);
        let percent = gtk::Label::new(None);
        row.add_suffix(&percent);
        list.append(&row);
        rows.push((p.to_string(), icon, percent));
    }
    let bar = gtk::ProgressBar::builder()
        .show_text(true)
        .margin_top(12)
        .build();
    let detail = ui::note("");
    detail.set_xalign(0.5);
    let body = gtk::Box::new(gtk::Orientation::Vertical, 12);
    body.append(&list);
    body.append(&bar);
    body.append(&detail);
    let page = ui::page(
        &i.ctx,
        "installing",
        None,
        &tr("Installing XeeonOS"),
        &tr("Do not turn off the computer."),
        &body,
        None,
    );
    i.ctx.replace(&page);

    let _ = std::fs::write(PLAN, plan.to_string());
    // No sleep, no lid action while installing.
    let args: Vec<String> = [
        "systemd-inhibit",
        "--what=sleep:idle:shutdown:handle-lid-switch:handle-power-key",
        "--who=XeeonOS",
        "--why=Installing XeeonOS",
        XCTL.as_str(),
        "install-system",
        "--plan",
        PLAN,
        "--status-file",
        STATUS,
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    let i = i.clone();
    i.ctx.set_busy(true);
    glib::spawn_future_local(async move {
        let rows2 = rows.clone();
        let bar2 = bar.clone();
        let detail2 = detail.clone();
        // Once the partitions are being written, the disk is changed.
        let touched = Rc::new(Cell::new(false));
        let t = touched.clone();
        let (ok, errors) = ui::run_following(&args, STATUS, move |s| {
            if !matches!(s.phase.as_str(), "" | "download" | "verify") {
                t.set(true);
            }
            let current = rows2.iter().position(|r| r.0 == s.phase);
            for (n, (_, icon, percent)) in rows2.iter().enumerate() {
                match current {
                    Some(c) if n < c => {
                        icon.set_icon_name(Some("object-select-symbolic"));
                        icon.remove_css_class("dim-label");
                        percent.set_text("");
                    }
                    Some(c) if n == c => {
                        icon.set_icon_name(Some("media-playback-start-symbolic"));
                        icon.remove_css_class("dim-label");
                        percent.set_text(&format!("{}%", s.percent));
                    }
                    _ => {}
                }
            }
            bar2.set_fraction(f64::from(s.overall.min(100)) / 100.0);
            bar2.set_text(Some(&format!("{}%", s.overall.min(100))));
            detail2.set_text(&s.detail);
        })
        .await;
        i.ctx.set_busy(false);
        if ok {
            i.ctx.closing.set(ui::Closing::Finished);
            i.ctx.replace(&done_page(&i));
        } else {
            if touched.get() {
                i.ctx.closing.set(ui::Closing::Broken);
            }
            i.ctx.replace(&error_page(&i, &ui::xctl_error(&errors)));
        }
    });
}

fn done_page(i: &RInst) -> adw::NavigationPage {
    let restart = ui::next_button(&tr("Restart"));
    restart.set_halign(gtk::Align::Center);
    let status = adw::StatusPage::builder()
        .icon_name("object-select-symbolic")
        .title(tr("XeeonOS is installed"))
        .description(tr(
            "Remove the installation medium and restart the computer.",
        ))
        .child(&restart)
        .build();
    restart.connect_clicked(|_| ui::power("reboot"));
    let ctx = i.ctx.clone();
    let view = adw::ToolbarView::new();
    view.add_top_bar(&ctx.header(None));
    view.set_content(Some(&status));
    i.ctx.exit.set(ui::EXIT_DONE);
    adw::NavigationPage::builder()
        .title(tr("XeeonOS is installed"))
        .tag("done")
        .child(&view)
        .build()
}

pub fn error_page(i: &RInst, error: &str) -> adw::NavigationPage {
    let buttons = gtk::Box::new(gtk::Orientation::Vertical, 12);
    buttons.set_halign(gtk::Align::Center);
    let retry = ui::next_button(&tr("Try Again"));
    retry.add_css_class("pill");
    let save = gtk::Button::builder()
        .label(tr("Save the Log to a USB Stick"))
        .css_classes(["pill"])
        .build();
    let details = gtk::Expander::new(Some(&tr("Show the Details")));
    let log = crate::ui::LOG.with(|l| l.borrow().clone());
    let text = gtk::Label::builder()
        .label(&log)
        .wrap(true)
        .selectable(true)
        .xalign(0.0)
        .css_classes(["monospace", "caption"])
        .build();
    details.set_child(Some(&text));
    buttons.append(&retry);
    buttons.append(&save);
    buttons.append(&details);
    let status = adw::StatusPage::builder()
        .icon_name("dialog-error-symbolic")
        .title(tr("The installation did not succeed"))
        .description(glib::markup_escape_text(error).as_str())
        .child(&buttons)
        .build();
    let view = adw::ToolbarView::new();
    view.add_top_bar(&i.ctx.header(None));
    view.set_content(Some(&status));
    let weak = Rc::downgrade(i);
    retry.connect_clicked(move |_| {
        let Some(i) = weak.upgrade() else { return };
        // Start again from the disks as they are now, with a new log.
        crate::ui::LOG.with(|l| l.borrow_mut().clear());
        i.loaded.set(false);
        i.ctx.replace(&welcome(&i));
        let i2 = i.clone();
        glib::spawn_future_local(async move { load(&i2).await });
    });
    let ctx = i.ctx.clone();
    save.connect_clicked(move |_| {
        let ctx = ctx.clone();
        glib::spawn_future_local(async move {
            match save_log().await {
                Ok(where_) => ctx.toast(&tr("Saved: {file}").replace("{file}", &where_)),
                Err(e) => ui::message(&ctx, &tr("The log was not saved"), &e),
            }
        });
    });
    adw::NavigationPage::builder()
        .title(tr("The installation did not succeed"))
        .tag("error")
        .child(&view)
        .build()
}

/// Write what xctl said and the system journal to a USB stick (FAT,
/// exFAT or NTFS; not the installation medium, which is read-only).
pub async fn save_log() -> Result<String, String> {
    let (_, out, _) = ui::run(&[
        "lsblk",
        "--json",
        "--output",
        "PATH,RM,TYPE,FSTYPE,LABEL,MOUNTPOINTS",
    ])
    .await;
    let v: Value = serde_json::from_str(&out).map_err(|e| e.to_string())?;
    let target = find_stick(&v)
        .ok_or_else(|| tr("Plug in a USB stick (FAT, exFAT or NTFS) and try again."))?;
    let dir = format!("{DIR}/usb");
    let _ = std::fs::create_dir_all(&dir);
    let (ok, _, e) = ui::run(&["mount", &target.0, &dir]).await;
    if !ok {
        return Err(e);
    }
    let (_, journal, _) = ui::run(&["journalctl", "-b", "--no-pager", "-n", "5000"]).await;
    let (_, stamp, _) = ui::run(&["date", "+%Y-%m-%d-%H%M"]).await;
    let name = format!("xeeonos-install-{}.log", stamp.trim());
    let log = crate::ui::LOG.with(|l| l.borrow().clone());
    let result = std::fs::write(
        format!("{dir}/{name}"),
        format!("{log}\n\n--- journal ---\n{journal}"),
    );
    let _ = ui::run(&["sync"]).await;
    let _ = ui::run(&["umount", &dir]).await;
    result.map_err(|e| e.to_string())?;
    Ok(format!("{}/{name}", target.1))
}

/// A removable partition with a file system the log can go on: its path
/// and a name for people.
fn find_stick(v: &Value) -> Option<(String, String)> {
    fn walk(d: &Value, removable: bool, out: &mut Vec<(String, String)>) {
        let rm = removable || d["rm"].as_bool().unwrap_or(d["rm"] == "1");
        let fs = d["fstype"].as_str().unwrap_or("");
        let label = d["label"].as_str().unwrap_or("");
        let mounted = d["mountpoints"]
            .as_array()
            .is_some_and(|m| m.iter().any(|p| p.as_str().is_some_and(|p| !p.is_empty())));
        if rm
            && matches!(fs, "vfat" | "exfat" | "ntfs")
            && !label.starts_with("XEEONOS")
            && !mounted
        {
            let path = d["path"].as_str().unwrap_or("").to_string();
            let name = if label.is_empty() {
                path.trim_start_matches("/dev/").to_string()
            } else {
                label.to_string()
            };
            out.push((path, name));
        }
        for c in d["children"].as_array().into_iter().flatten() {
            walk(c, rm, out);
        }
    }
    let mut out = Vec::new();
    for d in v["blockdevices"].as_array().into_iter().flatten() {
        walk(d, false, &mut out);
    }
    out.into_iter().next()
}

/// The tour: every page once (nothing is installed).
fn tour(i: &RInst) {
    let steps: Vec<Box<dyn Fn()>> = vec![
        {
            let i = i.clone();
            Box::new(move || after_welcome(&i))
        },
        {
            let i = i.clone();
            Box::new(move || i.ctx.push(&how_page(&i)))
        },
        {
            let i = i.clone();
            Box::new(move || {
                *i.how.borrow_mut() = "manual".into();
                i.ctx.push(&disk_page(&i));
            })
        },
        {
            let i = i.clone();
            Box::new(move || {
                let disk = i.disk.borrow().clone();
                let d = i.disks.borrow()["disks"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .find(|d| d["path"] == disk.as_str())
                    .cloned();
                if let Some(d) = d {
                    let page = partitions::page(&i, &d, Rc::new(|_| {}));
                    i.ctx.push(&page);
                }
            })
        },
        {
            let i = i.clone();
            Box::new(move || {
                let disk = i.disk.borrow().clone();
                *i.plan.borrow_mut() = json!({"disk": disk, "mode": "whole"});
                i.ctx.push(&encrypt_page(&i));
            })
        },
        {
            let i = i.clone();
            Box::new(move || {
                let i = i.clone();
                glib::spawn_future_local(async move {
                    match validate(&i).await {
                        Ok(v) => i.ctx.push(&summary_page(&i, &v)),
                        Err(e) => ui::say(&format!("ASSISTANT-TOUR-ERROR {e}")),
                    }
                });
            })
        },
    ];
    ui::tour(steps);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stick() {
        let v: Value = serde_json::from_str(
            r#"{"blockdevices":[
            {"path":"/dev/sda","rm":true,"type":"disk","fstype":"iso9660","label":"XEEONOS","mountpoints":[null],"children":[
              {"path":"/dev/sda2","rm":true,"type":"part","fstype":"vfat","label":"XEEONOS_EFI","mountpoints":[null]}]},
            {"path":"/dev/sdb","rm":true,"type":"disk","fstype":null,"label":null,"mountpoints":[null],"children":[
              {"path":"/dev/sdb1","rm":true,"type":"part","fstype":"exfat","label":"LOGS","mountpoints":[null]}]},
            {"path":"/dev/vda","rm":false,"type":"disk","children":[
              {"path":"/dev/vda1","rm":false,"type":"part","fstype":"vfat","label":"ESP","mountpoints":[null]}]}]}"#,
        )
        .unwrap();
        assert_eq!(find_stick(&v), Some(("/dev/sdb1".into(), "LOGS".into())));
    }
}
