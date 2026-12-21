//! The Extensions section: the system extensions installed and those
//! published for the running version, each with a switch
//! (docs/control-panel.md).
//!
//! The list comes from `xctl extensions list --json` (no root needed). A
//! switch asks first what xctl would ask in a terminal (other extensions
//! needed, extensions in conflict, a special extension), then systemd
//! starts xeeonos-extension-enable@<name>.service or
//! xeeonos-extension-disable@<name>.service (`xctl extensions enable|disable
//! <name> --yes`, as root; polkit asks for an administrator's password).
//! xctl writes what it is doing into /run/xeeonos-extension/status.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::{Duration, SystemTime};

use adw::prelude::*;
use gettextrs::gettext as tr;
use gtk::glib;

use crate::system::{XCTL, read_status, run, service_failed, start_and_wait};

const STATUS: &str = "/run/xeeonos-extension/status";

/// One extension, as `xctl extensions list --json` describes it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Ext {
    pub name: String,
    pub title: String,
    pub icon: String,
    pub description: String,
    pub special: bool,
    pub requires: Vec<String>,
    pub conflicts: Vec<String>,
    /// Installed ones: turned on, laid over /usr now, part of the system
    /// image.
    pub installed: bool,
    pub on: bool,
    pub running: bool,
    pub included: bool,
}

impl Ext {
    /// Turned on or off, but that happens only at the next restart.
    fn restart_needed(&self) -> bool {
        self.installed && self.on != self.running
    }
}

/// The answer of `xctl extensions list --json`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Listing {
    pub version: String,
    pub installed: Vec<Ext>,
    pub available: Vec<Ext>,
    /// Why the available ones could not be listed.
    pub note: Option<String>,
}

impl Listing {
    fn find(&self, name: &str) -> Option<&Ext> {
        self.installed
            .iter()
            .chain(&self.available)
            .find(|e| e.name == name)
    }

    fn title_of(&self, name: &str) -> String {
        self.find(name)
            .map(|e| e.title.clone())
            .unwrap_or_else(|| name.to_string())
    }

    fn is_on(&self, name: &str) -> bool {
        self.installed.iter().any(|e| e.name == name && e.on)
    }

    /// The extensions `ext` needs that are off (each once, those they need
    /// too).
    fn needed_off(&self, ext: &Ext) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        let mut todo = ext.requires.clone();
        while let Some(n) = todo.pop() {
            if n == ext.name || out.contains(&n) || self.is_on(&n) {
                continue;
            }
            if let Some(e) = self.find(&n) {
                todo.extend(e.requires.iter().cloned());
            }
            out.push(n);
        }
        out
    }

    /// The extensions turned on that cannot be on with `ext` (its
    /// Conflicts=, or theirs naming it).
    fn in_conflict(&self, ext: &Ext) -> Vec<String> {
        self.installed
            .iter()
            .filter(|o| o.on && o.name != ext.name)
            .filter(|o| ext.conflicts.contains(&o.name) || o.conflicts.contains(&ext.name))
            .map(|o| o.name.clone())
            .collect()
    }

    /// The extensions turned on that need `name`.
    fn needing(&self, name: &str) -> Vec<String> {
        self.installed
            .iter()
            .filter(|o| o.on && o.requires.iter().any(|r| r == name))
            .map(|o| o.name.clone())
            .collect()
    }
}

fn strings(value: &serde_json::Value) -> Vec<String> {
    value
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|v| v.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

fn ext_from(value: &serde_json::Value, installed: bool) -> Option<Ext> {
    let text = |key: &str| value[key].as_str().unwrap_or_default().to_string();
    let flag = |key: &str| value[key].as_bool().unwrap_or(false);
    let name = text("name");
    if name.is_empty() {
        return None;
    }
    let title = Some(text("title"))
        .filter(|t| !t.is_empty())
        .unwrap_or_else(|| name.clone());
    let icon = Some(text("icon"))
        .filter(|t| !t.is_empty())
        .unwrap_or_else(|| "application-x-addon-symbolic".into());
    Some(Ext {
        name,
        title,
        icon,
        description: text("description"),
        special: flag("special"),
        requires: strings(&value["requires"]),
        conflicts: strings(&value["conflicts"]),
        installed,
        on: flag("on"),
        running: flag("running"),
        included: flag("included"),
    })
}

pub fn parse_listing(out: &str) -> Option<Listing> {
    // The JSON is one line; xctl may say before it what it downloads
    // ("Checking ...", "Signature: valid").
    let json = out.lines().rfind(|l| l.starts_with('{'))?;
    let value: serde_json::Value = serde_json::from_str(json).ok()?;
    let list = |key: &str, installed: bool| -> Vec<Ext> {
        value[key]
            .as_array()
            .map(|a| a.iter().filter_map(|e| ext_from(e, installed)).collect())
            .unwrap_or_default()
    };
    Some(Listing {
        version: value["version"].as_str().unwrap_or_default().to_string(),
        installed: list("installed", true),
        available: list("available", false),
        note: value["note"].as_str().map(str::to_string),
    })
}

/// The few words shown by a switch while it turns `on` or off.
fn progress_text(on: bool, phase: &str, percent: Option<u32>) -> String {
    match (phase, percent) {
        ("download", Some(p)) => tr("Downloading {percent}%").replace("{percent}", &p.to_string()),
        ("download", None) => tr("Downloading…"),
        _ if on => tr("Turning on…"),
        _ => tr("Turning off…"),
    }
}

/// An extension's row: its switch, and the spinner and words shown while it
/// changes.
struct Row {
    row: adw::ActionRow,
    switch: gtk::Switch,
    spinner: gtk::Spinner,
    progress: gtk::Label,
    ext: Ext,
}

pub struct Extensions {
    /// The section, for the content side of the window.
    pub page: adw::NavigationPage,
    toasts: adw::ToastOverlay,
    stack: gtk::Stack,
    error: adw::StatusPage,
    search: gtk::SearchEntry,
    installed: adw::PreferencesGroup,
    available: adw::PreferencesGroup,
    /// Turns by the title of the available ones while they are looked for.
    looking: gtk::Spinner,
    /// Counts the loads: the answer of an older one is dropped.
    generation: Cell<u64>,
    rows: RefCell<Vec<Row>>,
    listing: RefCell<Listing>,
    /// An extension is being turned on or off (one at a time).
    busy: RefCell<bool>,
}

impl Extensions {
    pub fn new(toasts: &adw::ToastOverlay) -> Rc<Extensions> {
        let search = gtk::SearchEntry::builder()
            .placeholder_text(tr("Search extensions"))
            .margin_bottom(6)
            .build();
        let installed = adw::PreferencesGroup::builder()
            .title(tr("Installed"))
            .description(tr(
                "Turned on for everyone on this computer. Changing them needs the password of an administrator.",
            ))
            .build();
        let looking = gtk::Spinner::builder()
            .valign(gtk::Align::Center)
            .visible(false)
            .build();
        let available = adw::PreferencesGroup::builder()
            .header_suffix(&looking)
            .build();
        let page_box = adw::PreferencesPage::new();
        let search_group = adw::PreferencesGroup::new();
        search_group.add(&search);
        page_box.add(&search_group);
        page_box.add(&installed);
        page_box.add(&available);

        let error = adw::StatusPage::builder()
            .icon_name("dialog-warning-symbolic")
            .title(tr("The extensions could not be listed"))
            .build();
        let again = gtk::Button::builder()
            .label(tr("Try Again"))
            .halign(gtk::Align::Center)
            .css_classes(["pill"])
            .build();
        error.set_child(Some(&again));
        let stack = gtk::Stack::new();
        stack.add_named(&error, Some("error"));
        stack.add_named(&page_box, Some("list"));

        let header = adw::HeaderBar::new();
        let view = adw::ToolbarView::new();
        view.add_top_bar(&header);
        view.set_content(Some(&stack));
        let page = adw::NavigationPage::builder()
            .title(tr("Extensions"))
            .tag("extensions")
            .child(&view)
            .build();

        let ui = Rc::new(Extensions {
            page,
            toasts: toasts.clone(),
            stack,
            error,
            search,
            installed,
            available,
            looking,
            generation: Cell::new(0),
            rows: RefCell::new(Vec::new()),
            listing: RefCell::new(Listing::default()),
            busy: RefCell::new(false),
        });
        let weak = Rc::downgrade(&ui);
        again.connect_clicked(move |_| {
            if let Some(ui) = weak.upgrade() {
                ui.load();
            }
        });
        let weak = Rc::downgrade(&ui);
        ui.search.connect_search_changed(move |_| {
            if let Some(ui) = weak.upgrade() {
                ui.filter();
            }
        });
        ui
    }

    /// Ask xctl for the list, and show it: the installed extensions at
    /// once (`--offline` reads only this computer), then those published
    /// for this version, looked for below them.
    pub fn load(self: &Rc<Self>) {
        // A switch is changing: the list is loaded again once it is done.
        if *self.busy.borrow() {
            return;
        }
        let generation = self.generation.get() + 1;
        self.generation.set(generation);
        self.stack.set_visible_child_name("list");
        let ui = self.clone();
        glib::spawn_future_local(async move {
            let current = |ui: &Extensions| ui.generation.get() == generation;
            let (ok, out, errors) = run(&[XCTL, "extensions", "list", "--json", "--offline"]).await;
            if !current(&ui) {
                return;
            }
            let Some(mut here) = parse_listing(&out).filter(|_| ok) else {
                ui.error
                    .set_description(xeeonos_apps_common::xctl_message(&errors).as_deref());
                ui.stack.set_visible_child_name("error");
                return;
            };
            // Keep the available ones of the last look while looking again.
            {
                let last = ui.listing.borrow();
                if last.version == here.version {
                    here.available = last
                        .available
                        .iter()
                        .filter(|e| !here.installed.iter().any(|i| i.name == e.name))
                        .cloned()
                        .collect();
                }
            }
            ui.fill(here, true);
            let (ok, out, _) = run(&[XCTL, "extensions", "list", "--json"]).await;
            if !current(&ui) || *ui.busy.borrow() {
                return;
            }
            match parse_listing(&out).filter(|_| ok) {
                Some(listing) => ui.fill(listing, false),
                None => {
                    ui.looking.set_spinning(false);
                    ui.looking.set_visible(false);
                    ui.available
                        .set_description(Some(&tr("They could not be checked now.")));
                }
            }
        });
    }

    /// Draw the list; `looking`: the available ones are still looked for.
    fn fill(self: &Rc<Self>, listing: Listing, looking: bool) {
        for row in self.rows.borrow_mut().drain(..) {
            if row.ext.installed {
                self.installed.remove(&row.row);
            } else {
                self.available.remove(&row.row);
            }
        }
        self.available.set_title(
            &tr("Available for XeeonOS {version}").replace("{version}", &listing.version),
        );
        self.looking.set_visible(looking);
        self.looking.set_spinning(looking);
        self.available.set_description(Some(&match &listing.note {
            _ if looking => tr("Looking for more extensions…"),
            Some(note) if note.contains("no network") => tr("Connect to the internet to see them."),
            Some(_) => tr("They could not be checked now."),
            None if listing.available.is_empty() => tr("None for now."),
            None => tr("Downloaded when you turn them on."),
        }));
        let mut rows = Vec::new();
        for ext in listing.installed.iter().chain(&listing.available) {
            let row = self.row_for(ext, &listing);
            if ext.installed {
                self.installed.add(&row.row);
            } else {
                self.available.add(&row.row);
            }
            rows.push(row);
        }
        self.installed.set_visible(!listing.installed.is_empty());
        *self.rows.borrow_mut() = rows;
        *self.listing.borrow_mut() = listing;
        self.filter();
    }

    fn row_for(self: &Rc<Self>, ext: &Ext, listing: &Listing) -> Row {
        // Title, tags (Included, Restart needed, Needs …) and description:
        // drawn here, as an AdwActionRow has no room for tags by the title.
        let row = adw::ActionRow::new();
        row.upcast_ref::<gtk::Widget>()
            .update_property(&[gtk::accessible::Property::Label(&ext.title)]);
        let icon = gtk::Image::builder()
            .icon_name(ext.icon.as_str())
            .valign(gtk::Align::Center)
            .css_classes(["xcp-ext-icon"])
            .build();
        let title_line = gtk::Box::builder().spacing(8).build();
        title_line.append(
            &gtk::Label::builder()
                .label(ext.title.as_str())
                .xalign(0.0)
                .ellipsize(gtk::pango::EllipsizeMode::End)
                .build(),
        );
        let mut tags = Vec::new();
        if ext.included {
            tags.push((tr("Included"), ""));
        }
        if ext.restart_needed() {
            tags.push((tr("Restart needed"), "warning"));
        }
        if !ext.on {
            for n in ext.requires.iter().filter(|n| !listing.is_on(n)) {
                tags.push((
                    tr("Needs {name}").replace("{name}", &listing.title_of(n)),
                    "",
                ));
            }
        }
        for (text, class) in tags {
            let tag = gtk::Label::builder()
                .label(text)
                .valign(gtk::Align::Center)
                .css_classes(["xcp-tag", "caption-heading"])
                .build();
            if !class.is_empty() {
                tag.add_css_class(class);
            }
            title_line.append(&tag);
        }
        let text = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(2)
            .hexpand(true)
            .valign(gtk::Align::Center)
            .margin_top(8)
            .margin_bottom(8)
            .build();
        text.append(&title_line);
        if !ext.description.is_empty() {
            text.append(
                &gtk::Label::builder()
                    .label(ext.description.as_str())
                    .xalign(0.0)
                    .wrap(true)
                    .css_classes(["dim-label"])
                    .build(),
            );
        }
        let prefix = gtk::Box::builder().spacing(12).hexpand(true).build();
        prefix.append(&icon);
        prefix.append(&text);
        row.add_prefix(&prefix);
        let spinner = gtk::Spinner::builder().visible(false).build();
        let progress = gtk::Label::builder()
            .css_classes(["dim-label", "caption"])
            .visible(false)
            .build();
        let switch = gtk::Switch::builder()
            .active(ext.on)
            .valign(gtk::Align::Center)
            .build();
        row.add_suffix(&spinner);
        row.add_suffix(&progress);
        row.add_suffix(&switch);
        // The switch only shows the state: a click on it (or on the row)
        // asks first, and the list is drawn again once it changed.
        switch.set_can_target(false);
        switch.set_can_focus(false);
        row.set_activatable(true);
        let weak = Rc::downgrade(self);
        let (name, on) = (ext.name.clone(), ext.on);
        row.connect_activated(move |_| {
            if let Some(ui) = weak.upgrade() {
                ui.switched(&name, !on);
            }
        });
        Row {
            row,
            switch,
            spinner,
            progress,
            ext: ext.clone(),
        }
    }

    /// Hide the rows the search does not match, and groups left empty.
    fn filter(&self) {
        let text = self.search.text().to_lowercase();
        let mut shown = (0, 0);
        for row in self.rows.borrow().iter() {
            let e = &row.ext;
            let visible = text.is_empty()
                || [&e.name, &e.title, &e.description]
                    .iter()
                    .any(|s| s.to_lowercase().contains(&text));
            row.row.set_visible(visible);
            if visible {
                if e.installed {
                    shown.0 += 1;
                } else {
                    shown.1 += 1;
                }
            }
        }
        let searching = !text.is_empty();
        self.installed.set_visible(shown.0 > 0);
        self.available.set_visible(!searching || shown.1 > 0);
    }

    /// A switch was flipped: say first what else changes, then do it.
    fn switched(self: &Rc<Self>, name: &str, on: bool) {
        if *self.busy.borrow() {
            return;
        }
        let listing = self.listing.borrow().clone();
        let Some(ext) = listing.find(name).cloned() else {
            return;
        };
        let names =
            |list: &[String]| -> Vec<String> { list.iter().map(|n| listing.title_of(n)).collect() };
        let mut body = Vec::new();
        let mut destructive = false;
        if on {
            let needed = listing.needed_off(&ext);
            if !needed.is_empty() {
                let mut text = tr("{name} needs other extensions, which will be turned on too:")
                    .replace("{name}", &ext.title);
                for n in &needed {
                    let description = listing
                        .find(n)
                        .map(|e| e.description.clone())
                        .unwrap_or_default();
                    text.push_str(&format!("\n• {} — {}", listing.title_of(n), description));
                }
                body.push(text);
            }
            let mut conflicting = listing.in_conflict(&ext);
            for n in &needed {
                if let Some(e) = listing.find(n) {
                    conflicting.extend(listing.in_conflict(e));
                }
            }
            if !conflicting.is_empty() {
                body.push(
                    tr("It cannot be on together with: {names}. They will be turned off.")
                        .replace("{names}", &names(&conflicting).join(", ")),
                );
                destructive = true;
            }
        } else {
            if ext.special {
                body.push(
                    tr("{name} is a special extension: {description}. Without it, what depends on it stops working for everyone on this computer. Nothing is deleted: turning it on again brings everything back.")
                        .replace("{name}", &ext.title)
                        .replace("{description}", &ext.description),
                );
                destructive = true;
            }
            let needing = listing.needing(&ext.name);
            if !needing.is_empty() {
                body.push(
                    tr("These extensions need it and will be turned off too: {names}.")
                        .replace("{names}", &names(&needing).join(", ")),
                );
                destructive = true;
            }
        }
        if body.is_empty() {
            self.apply(&ext, on);
            return;
        }
        let (heading, action) = if on {
            (tr("Turn On {name}?"), tr("Turn On"))
        } else {
            (tr("Turn Off {name}?"), tr("Turn Off"))
        };
        let dialog = adw::AlertDialog::new(
            Some(&heading.replace("{name}", &ext.title)),
            Some(&body.join("\n\n")),
        );
        dialog.add_response("cancel", &tr("Cancel"));
        dialog.add_response("go", &action);
        dialog.set_response_appearance(
            "go",
            if destructive {
                adw::ResponseAppearance::Destructive
            } else {
                adw::ResponseAppearance::Suggested
            },
        );
        dialog.set_default_response(Some("cancel"));
        dialog.set_close_response("cancel");
        let ui = self.clone();
        dialog.connect_response(None, move |_, response| {
            if response == "go" {
                ui.apply(&ext, on);
            }
        });
        dialog.present(Some(&self.page));
    }

    /// Turn `ext` on or off through its service, showing the progress on its
    /// row, then load the list again.
    fn apply(self: &Rc<Self>, ext: &Ext, on: bool) {
        let unit = format!(
            "xeeonos-extension-{}@{}.service",
            if on { "enable" } else { "disable" },
            ext.name
        );
        *self.busy.borrow_mut() = true;
        // An answer still on its way would draw the list as it was.
        self.generation.set(self.generation.get() + 1);
        self.looking.set_spinning(false);
        self.looking.set_visible(false);
        // The switch moves at once; the words say it is not done yet.
        if let Some(row) = self.rows.borrow().iter().find(|r| r.ext.name == ext.name) {
            row.switch.set_active(on);
            row.spinner.set_visible(true);
            row.spinner.set_spinning(true);
            row.progress.set_label(&progress_text(on, "", None));
            row.progress.set_visible(true);
        }
        let ui = self.clone();
        let ext = ext.clone();
        glib::spawn_future_local(async move {
            let started = SystemTime::now();
            let tick = || {
                if let Some(s) = read_status(STATUS, Some(started)) {
                    ui.progress(&ext.name, &progress_text(on, &s.phase, s.percent));
                }
            };
            // A download can take long (ROCm is gigabytes).
            let result = match start_and_wait(&unit, Duration::from_secs(6 * 3600), tick).await {
                Err(e) => Err(e),
                Ok(()) => {
                    let status = read_status(STATUS, Some(started));
                    match status {
                        Some(s) if s.phase == "failed" => Err(s.detail),
                        _ if service_failed(&unit) => {
                            Err(tr("It did not work (see journalctl -u {unit}).")
                                .replace("{unit}", &unit))
                        }
                        Some(s) if s.phase == "done" && !s.detail.is_empty() => Ok(true),
                        _ => Ok(false),
                    }
                }
            };
            let message = match result {
                Ok(true) => tr("Restart the computer to finish turning {name} on or off.")
                    .replace("{name}", &ext.title),
                Ok(false) if on => tr("{name} is on").replace("{name}", &ext.title),
                Ok(false) => tr("{name} is off").replace("{name}", &ext.title),
                Err(e) => e,
            };
            ui.toasts
                .add_toast(adw::Toast::builder().title(message).timeout(5).build());
            *ui.busy.borrow_mut() = false;
            ui.load();
        });
    }

    fn progress(&self, name: &str, text: &str) {
        if let Some(row) = self.rows.borrow().iter().find(|r| r.ext.name == name) {
            row.progress.set_label(text);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const JSON: &str = r#"{"version":"26.12.5","installed":[
        {"name":"flatpak","title":"Flatpak","icon":"package-x-generic-symbolic","description":"Apps","special":true,"live":true,"requires":[],"conflicts":[],"on":true,"running":true,"downloaded":true,"included":true,"local":false},
        {"name":"podman","title":"podman","icon":"","description":"Containers","special":false,"live":true,"requires":[],"conflicts":["docker"],"on":false,"running":false,"downloaded":true,"included":false,"local":false},
        {"name":"rocm","title":"ROCm","icon":"","description":"AMD","special":false,"live":false,"requires":[],"conflicts":[],"on":true,"running":false,"downloaded":true,"included":false,"local":false},
        {"name":"docker","title":"Docker","icon":"","description":"Engine","special":false,"live":true,"requires":[],"conflicts":[],"on":true,"running":true,"downloaded":true,"included":false,"local":false}],
        "available":[{"name":"distrobox","title":"Distrobox","icon":"","description":"Other distributions","special":false,"live":true,"requires":["podman"],"conflicts":[]}],
        "note":null}"#;

    #[test]
    fn listing() {
        let l = parse_listing(&JSON.replace('\n', "")).unwrap();
        assert_eq!(l.version, "26.12.5");
        assert_eq!(l.installed.len(), 4);
        assert_eq!(l.available.len(), 1);
        assert_eq!(l.installed[1].icon, "application-x-addon-symbolic");
        assert!(l.installed[0].included && l.installed[0].special);
        assert!(l.installed[2].restart_needed());
        assert!(!l.installed[3].restart_needed());
        let distrobox = l.find("distrobox").unwrap().clone();
        assert_eq!(l.needed_off(&distrobox), vec!["podman".to_string()]);
        let podman = l.find("podman").unwrap().clone();
        assert_eq!(l.in_conflict(&podman), vec!["docker".to_string()]);
        assert_eq!(l.needing("podman"), Vec::<String>::new());
        assert_eq!(l.title_of("rocm"), "ROCm");
        assert_eq!(l.title_of("unknown"), "unknown");
        assert_eq!(parse_listing("not json"), None);
        let one_line = JSON.replace('\n', "");
        let noisy = format!("Checking https://ghcr.io/...\nSignature: valid\n{one_line}\n");
        assert_eq!(parse_listing(&noisy), parse_listing(&one_line));
        assert!(parse_listing(&noisy).is_some());
    }
}
