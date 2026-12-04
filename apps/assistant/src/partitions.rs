//! The partition editor of the manual installation. It edits a plan (the
//! JSON of xctl's install/plan.rs) and shows the disk as xctl says it will
//! be after it (`xctl install-system --validate`): every check is xctl's.
//!
//! A partition can be left as it is, used as the EFI System Partition (if
//! it is one), given to XeeonOS (it is deleted, and its space becomes the
//! space for XeeonOS), shrunk (NTFS, ext4, Btrfs), deleted and restored. A
//! free area can be given to XeeonOS or get a new partition. A boot
//! partition is added by xctl when the EFI System Partition is too small.

use std::cell::RefCell;
use std::rc::Rc;

use adw::prelude::*;
use gettextrs::gettext as tr;
use gtk::glib;
use serde_json::{Value, json};

use crate::install::{RInst, validate_plan};
use crate::ui;

const MIB: u64 = 1024 * 1024;
const GIB: u64 = 1024 * MIB;

/// What is selected (for the buttons above the list).
#[derive(Clone, Debug, PartialEq)]
enum Sel {
    None,
    Part(String),
    Free(u64, u64),
    Created(u64),
    Xeeonos,
}

struct Editor {
    inst: RInst,
    disk: Value,
    plan: RefCell<Value>,
    history: RefCell<Vec<Value>>,
    layout: RefCell<Value>,
    sel: RefCell<Sel>,
    bar: gtk::Box,
    list: gtk::ListBox,
    hint: gtk::Label,
    next: gtk::Button,
    new_b: gtk::Button,
    resize_b: gtk::Button,
    delete_b: gtk::Button,
    undo_b: gtk::Button,
}

type REd = Rc<Editor>;

fn align_up(n: u64) -> u64 {
    n.div_ceil(MIB) * MIB
}

fn align_down(n: u64) -> u64 {
    n / MIB * MIB
}

/// The first plan: the disk's EFI System Partition (or a new one) and its
/// largest free area for XeeonOS.
fn suggest(disk: &Value) -> Value {
    let path = disk["path"].as_str().unwrap_or("");
    let esp = disk["partitions"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|p| p["esp"].as_bool().unwrap_or(false))
        .and_then(|p| p["node"].as_str())
        .map(String::from);
    let largest = disk["free"]
        .as_array()
        .into_iter()
        .flatten()
        .max_by_key(|f| f["size"].as_u64().unwrap_or(0));
    let xeeonos = largest.and_then(|f| {
        let start = align_up(f["start"].as_u64()?);
        let end = align_down(f["start"].as_u64()? + f["size"].as_u64()?);
        (end > start).then(|| json!({"start": start, "size": end - start}))
    });
    json!({
        "disk": path,
        "mode": "manual",
        "resize": [],
        "delete": [],
        "create": [],
        "efi": esp.map_or(json!("new"), Value::from),
        "xeeonos": xeeonos,
    })
}

pub fn page(inst: &RInst, disk: &Value, on_next: Rc<dyn Fn(Value)>) -> adw::NavigationPage {
    let bar = gtk::Box::new(gtk::Orientation::Horizontal, 4);
    bar.add_css_class("part-bar");
    bar.set_halign(gtk::Align::Center);
    let tools = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    let button = |icon: &str, label: &str| {
        let content = adw::ButtonContent::builder()
            .icon_name(icon)
            .label(label)
            .build();
        gtk::Button::builder().child(&content).build()
    };
    let new_b = button("list-add-symbolic", &tr("New"));
    let resize_b = button("object-flip-horizontal-symbolic", &tr("Resize"));
    let delete_b = button("user-trash-symbolic", &tr("Delete"));
    let undo_b = gtk::Button::with_label(&tr("Undo Changes"));
    undo_b.set_hexpand(true);
    undo_b.set_halign(gtk::Align::End);
    tools.append(&new_b);
    tools.append(&resize_b);
    tools.append(&delete_b);
    tools.append(&undo_b);
    let list = ui::boxed_list();
    let hint = gtk::Label::builder()
        .wrap(true)
        .xalign(0.0)
        .use_markup(true)
        .build();
    let hint_box = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    hint_box.add_css_class("card");
    hint_box.append(&gtk::Image::from_icon_name("dialog-information-symbolic"));
    hint_box.append(&hint);
    hint.set_margin_top(12);
    hint.set_margin_bottom(12);
    hint.set_margin_end(12);
    hint_box.set_margin_top(6);
    if let Some(icon) = hint_box.first_child() {
        icon.set_margin_start(12);
    }
    let body = gtk::Box::new(gtk::Orientation::Vertical, 12);
    body.append(&bar);
    body.append(&tools);
    body.append(&list);
    body.append(&hint_box);
    let next = ui::next_button(&tr("Next"));
    next.set_sensitive(false);
    let subtitle = format!(
        "{} · {} · {}",
        disk["model"].as_str().unwrap_or(""),
        disk["path"]
            .as_str()
            .unwrap_or("")
            .trim_start_matches("/dev/"),
        ui::human(disk["size"].as_u64().unwrap_or(0))
    );
    let page = ui::page(
        &inst.ctx,
        "partitions",
        Some((2, 4)),
        &tr("Partitions"),
        &subtitle,
        &body,
        Some(&next),
    );

    let plan =
        if inst.plan.borrow()["mode"] == "manual" && inst.plan.borrow()["disk"] == disk["path"] {
            inst.plan.borrow().clone()
        } else {
            suggest(disk)
        };
    let ed = Rc::new(Editor {
        inst: inst.clone(),
        disk: disk.clone(),
        plan: RefCell::new(plan),
        history: RefCell::new(Vec::new()),
        layout: RefCell::new(Value::Null),
        sel: RefCell::new(Sel::None),
        bar,
        list,
        hint,
        next: next.clone(),
        new_b: new_b.clone(),
        resize_b: resize_b.clone(),
        delete_b: delete_b.clone(),
        undo_b: undo_b.clone(),
    });
    let e = ed.clone();
    next.connect_clicked(move |_| on_next(e.plan.borrow().clone()));
    let e = Rc::downgrade(&ed);
    new_b.connect_clicked(move |_| {
        if let Some(e) = e.upgrade()
            && let Sel::Free(start, size) = e.sel.borrow().clone()
        {
            create_dialog(&e, start, size);
        }
    });
    let e = Rc::downgrade(&ed);
    resize_b.connect_clicked(move |_| {
        if let Some(e) = e.upgrade()
            && let Sel::Part(node) = e.sel.borrow().clone()
        {
            resize_dialog(&e, &node);
        }
    });
    let e = Rc::downgrade(&ed);
    delete_b.connect_clicked(move |_| {
        let Some(e) = e.upgrade() else { return };
        let sel = e.sel.borrow().clone();
        match sel {
            Sel::Part(node) => e.change(|p| delete(p, &node)),
            Sel::Created(start) => e.change(|p| remove_created(p, start)),
            Sel::Xeeonos => e.change(|p| p["xeeonos"] = Value::Null),
            _ => {}
        }
    });
    let e = Rc::downgrade(&ed);
    undo_b.connect_clicked(move |_| {
        if let Some(e) = e.upgrade() {
            let last = e.history.borrow_mut().pop();
            if let Some(p) = last {
                *e.plan.borrow_mut() = p;
                e.refresh();
            }
        }
    });
    ed.refresh();
    page
}

fn delete(p: &mut Value, node: &str) {
    if let Some(r) = p["resize"].as_array_mut() {
        r.retain(|r| r["partition"] != node);
    }
    if let Some(d) = p["delete"].as_array_mut()
        && !d.iter().any(|x| x == node)
    {
        d.push(json!(node));
    }
    if p["efi"] == node {
        p["efi"] = json!("new");
    }
}

fn restore(p: &mut Value, node: &str) {
    if let Some(d) = p["delete"].as_array_mut() {
        d.retain(|x| x != node);
    }
    if let Some(r) = p["resize"].as_array_mut() {
        r.retain(|r| r["partition"] != node);
    }
}

fn remove_created(p: &mut Value, start: u64) {
    if let Some(c) = p["create"].as_array_mut() {
        c.retain(|c| c["start"].as_u64() != Some(start));
    }
}

impl Editor {
    /// Change the plan (remembering the old one for Undo) and show it.
    fn change(self: &Rc<Self>, f: impl FnOnce(&mut Value)) {
        let old = self.plan.borrow().clone();
        f(&mut self.plan.borrow_mut());
        if *self.plan.borrow() != old {
            self.history.borrow_mut().push(old);
        }
        self.refresh();
    }

    fn refresh(self: &Rc<Self>) {
        let e = self.clone();
        glib::spawn_future_local(async move {
            let plan = e.plan.borrow().clone();
            match validate_plan(&plan).await {
                Ok(v) => *e.layout.borrow_mut() = v,
                Err(err) => {
                    *e.layout.borrow_mut() =
                        json!({"ok": false, "errors": [err], "items": [], "free": []})
                }
            }
            e.draw();
        });
    }

    fn part(&self, node: &str) -> Value {
        self.disk["partitions"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|p| p["node"] == node)
            .cloned()
            .unwrap_or(Value::Null)
    }

    /// The rows and blocks of the disk after the plan, in order: (what is
    /// selected by it, role, title, size, start).
    fn entries(&self) -> Vec<(Sel, String, String, u64, Value)> {
        let layout = self.layout.borrow();
        let mut out: Vec<(Sel, String, String, u64, Value)> = Vec::new();
        let mut xeeonos_at = None;
        for it in layout["items"].as_array().into_iter().flatten() {
            let role = it["role"].as_str().unwrap_or("keep").to_string();
            let size = it["size"].as_u64().unwrap_or(0);
            let title = crate::install::item_title(it["title"].as_str().unwrap_or(""));
            let sel = match role.as_str() {
                "xeeonos" | "xeeonos-data" => {
                    if let Some(n) = xeeonos_at {
                        let (_, _, _, s, _): &mut (Sel, String, String, u64, Value) = &mut out[n];
                        *s += size;
                        continue;
                    }
                    xeeonos_at = Some(out.len());
                    out.push((
                        Sel::Xeeonos,
                        "xeeonos".into(),
                        "XeeonOS".into(),
                        size,
                        it.clone(),
                    ));
                    continue;
                }
                "created" => Sel::Created(it["start"].as_u64().unwrap_or(0)),
                "new-esp" | "boot" => Sel::None,
                _ => Sel::Part(it["node"].as_str().unwrap_or("").to_string()),
            };
            out.push((sel, role, title, size, it.clone()));
        }
        for f in layout["free"].as_array().into_iter().flatten() {
            let start = f["start"].as_u64().unwrap_or(0);
            let size = f["size"].as_u64().unwrap_or(0);
            out.push((
                Sel::Free(start, size),
                "free".into(),
                tr("Free space"),
                size,
                f.clone(),
            ));
        }
        out.sort_by_key(|e| e.4["start"].as_u64().unwrap_or(0));
        out
    }

    fn draw(self: &Rc<Self>) {
        let entries = self.entries();
        let total: u64 = self.disk["size"].as_u64().unwrap_or(1).max(1);
        // The bar.
        while let Some(c) = self.bar.first_child() {
            self.bar.remove(&c);
        }
        let width = 680.0;
        for (sel, role, title, size, _) in &entries {
            let w = ((*size as f64 / total as f64) * width).max(56.0) as i32;
            let block = gtk::Box::new(gtk::Orientation::Vertical, 0);
            block.add_css_class("part");
            block.add_css_class(match role.as_str() {
                "efi" | "new-esp" => "efi",
                "boot" => "boot",
                "xeeonos" => "xeeonos",
                "created" => "created",
                "deleted" => "deleted",
                "free" => "free",
                "resized" | "keep" => "keep",
                _ => "other",
            });
            if *sel == *self.sel.borrow() && *sel != Sel::None {
                block.add_css_class("selected");
            }
            block.set_width_request(w);
            let t = gtk::Label::builder()
                .label(title)
                .ellipsize(gtk::pango::EllipsizeMode::End)
                .xalign(0.0)
                .css_classes(["caption-heading"])
                .build();
            let s = gtk::Label::builder()
                .label(if role == "deleted" {
                    tr("to delete")
                } else {
                    ui::human(*size)
                })
                .ellipsize(gtk::pango::EllipsizeMode::End)
                .xalign(0.0)
                .css_classes(["caption"])
                .build();
            block.append(&t);
            block.append(&s);
            let click = gtk::GestureClick::new();
            let e = Rc::downgrade(self);
            let sel2 = sel.clone();
            click.connect_released(move |_, _, _, _| {
                if let Some(e) = e.upgrade() {
                    *e.sel.borrow_mut() = sel2.clone();
                    e.draw();
                }
            });
            block.add_controller(click);
            self.bar.append(&block);
        }

        // The list.
        self.list.remove_all();
        for (sel, role, title, size, item) in &entries {
            self.list.append(&self.row(sel, role, title, *size, item));
        }

        // The buttons above the list.
        let sel = self.sel.borrow().clone();
        self.new_b
            .set_sensitive(matches!(sel, Sel::Free(_, s) if s >= 16 * MIB));
        let resizable = match &sel {
            Sel::Part(n) => {
                let p = self.part(n);
                p["no_shrink"].is_null()
                    && p["min_size"]
                        .as_u64()
                        .is_some_and(|m| m < p["size"].as_u64().unwrap_or(0))
                    && !self.plan.borrow()["delete"]
                        .as_array()
                        .is_some_and(|d| d.iter().any(|x| x == n.as_str()))
            }
            _ => false,
        };
        self.resize_b.set_sensitive(resizable);
        let deletable = match &sel {
            Sel::Part(n) => !self.plan.borrow()["delete"]
                .as_array()
                .is_some_and(|d| d.iter().any(|x| x == n.as_str())),
            Sel::Created(_) | Sel::Xeeonos => true,
            _ => false,
        };
        self.delete_b.set_sensitive(deletable);
        self.undo_b.set_sensitive(!self.history.borrow().is_empty());

        // What is still missing, or "ready".
        let layout = self.layout.borrow();
        let errors: Vec<&str> = layout["errors"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .collect();
        let ok = errors.is_empty() && layout["ok"].as_bool().unwrap_or(false);
        self.next.set_sensitive(ok);
        let mut text = if ok {
            format!(
                "<b>{}</b>: {}",
                tr("Ready"),
                glib::markup_escape_text(&tr("nothing is written before the summary."))
            )
        } else {
            format!(
                "<b>{}</b>: {}",
                tr("Almost ready"),
                glib::markup_escape_text(&translate_error(errors.first().copied().unwrap_or("")))
            )
        };
        if layout["boot"] == "xbootldr" {
            text.push('\n');
            text.push_str(&glib::markup_escape_text(&tr(
                "A boot partition (1 GiB) is added by itself: the EFI partition is too small for the kernels.",
            )));
        }
        self.hint.set_markup(&text);
    }

    fn row(
        self: &Rc<Self>,
        sel: &Sel,
        role: &str,
        title: &str,
        size: u64,
        item: &Value,
    ) -> adw::ActionRow {
        let node = item["node"].as_str().unwrap_or("");
        let short = node.trim_start_matches("/dev/");
        let fs = item["filesystem"].as_str().unwrap_or("").to_uppercase();
        let head = if short.is_empty() {
            match role {
                "free" => title.to_string(),
                _ => format!("{} · {title}", tr("New")),
            }
        } else {
            format!("{short} · {title}")
        };
        let mut sub = Vec::new();
        if !fs.is_empty() && role != "xeeonos" {
            sub.push(fs.clone());
        }
        match role {
            "resized" => sub.push(format!(
                "{} → {}",
                ui::human(item["from"].as_u64().unwrap_or(0)),
                ui::human(size)
            )),
            "xeeonos" => sub.push(format!(
                "{} · {}",
                ui::human(size),
                tr("system (two copies) + encrypted user data")
            )),
            "new-esp" => sub.push(format!(
                "{} · {}",
                ui::human(size),
                tr("from the space for XeeonOS")
            )),
            "boot" => sub.push(format!(
                "{} · {}",
                ui::human(size),
                tr("the EFI partition is too small for the kernels")
            )),
            _ => sub.push(ui::human(size)),
        }
        if let Some(u) = self.part(node)["used"].as_u64() {
            sub.push(tr("{size} used").replace("{size}", &ui::human(u)));
        }
        let row = adw::ActionRow::builder()
            .title(glib::markup_escape_text(&head).as_str())
            .subtitle(glib::markup_escape_text(&sub.join(" · ")).as_str())
            .activatable(true)
            .build();
        let e = Rc::downgrade(self);
        let sel2 = sel.clone();
        row.connect_activated(move |_| {
            if let Some(e) = e.upgrade() {
                *e.sel.borrow_mut() = sel2.clone();
                e.draw();
            }
        });
        let tag = |text: &str, class: &str| {
            let l = gtk::Label::new(Some(text));
            l.add_css_class(class);
            l
        };
        match role {
            "deleted" => {
                row.add_suffix(&tag(&tr("To delete"), "error"));
                let b = gtk::Button::builder()
                    .label(tr("Restore"))
                    .valign(gtk::Align::Center)
                    .build();
                let e = Rc::downgrade(self);
                let n = node.to_string();
                b.connect_clicked(move |_| {
                    if let Some(e) = e.upgrade() {
                        e.change(|p| restore(p, &n));
                    }
                });
                row.add_suffix(&b);
            }
            "created" => {
                row.add_suffix(&tag(&tr("New"), "accent"));
                let b = gtk::Button::builder()
                    .icon_name("user-trash-symbolic")
                    .valign(gtk::Align::Center)
                    .tooltip_text(tr("Remove"))
                    .build();
                let e = Rc::downgrade(self);
                let start = item["start"].as_u64().unwrap_or(0);
                b.connect_clicked(move |_| {
                    if let Some(e) = e.upgrade() {
                        e.change(|p| remove_created(p, start));
                    }
                });
                row.add_suffix(&b);
            }
            "new-esp" | "boot" => row.add_suffix(&tag(&tr("Automatic"), "dim-label")),
            "xeeonos" => {
                row.add_suffix(&tag(&tr("New"), "accent"));
                let b = gtk::Button::builder()
                    .label(tr("Size…"))
                    .valign(gtk::Align::Center)
                    .build();
                let e = Rc::downgrade(self);
                b.connect_clicked(move |_| {
                    if let Some(e) = e.upgrade() {
                        size_dialog(&e);
                    }
                });
                row.add_suffix(&b);
            }
            "free" => {
                let start = item["start"].as_u64().unwrap_or(0);
                let give = gtk::Button::builder()
                    .label(tr("Use for XeeonOS"))
                    .valign(gtk::Align::Center)
                    .build();
                let create = gtk::Button::builder()
                    .label(tr("Create…"))
                    .valign(gtk::Align::Center)
                    .build();
                let e = Rc::downgrade(self);
                give.connect_clicked(move |_| {
                    if let Some(e) = e.upgrade() {
                        e.change(|p| give_free(p, start, size));
                    }
                });
                let e = Rc::downgrade(self);
                create.connect_clicked(move |_| {
                    if let Some(e) = e.upgrade() {
                        create_dialog(&e, start, size);
                    }
                });
                row.add_suffix(&give);
                row.add_suffix(&create);
            }
            _ => {
                // An existing partition: what it is used for.
                if role == "resized" {
                    row.add_suffix(&tag(&tr("Resized"), "accent"));
                }
                let esp = self.part(node)["esp"].as_bool().unwrap_or(false);
                let choices: Vec<String> = if esp {
                    vec![tr("Leave as Is"), tr("EFI")]
                } else {
                    vec![tr("Leave as Is"), "XeeonOS".to_string()]
                };
                let names: Vec<&str> = choices.iter().map(String::as_str).collect();
                let drop = gtk::DropDown::from_strings(&names);
                drop.set_valign(gtk::Align::Center);
                drop.set_selected(if role == "efi" { 1 } else { 0 });
                let e = Rc::downgrade(self);
                let n = node.to_string();
                let start = item["start"].as_u64().unwrap_or(0);
                drop.connect_selected_notify(move |d| {
                    let Some(e) = e.upgrade() else { return };
                    let choice = d.selected();
                    if esp {
                        e.change(|p| p["efi"] = if choice == 1 { json!(n) } else { json!("new") });
                    } else if choice == 1 {
                        give_partition(&e, &n, start);
                    }
                });
                row.add_suffix(&drop);
            }
        }
        if *sel == *self.sel.borrow() && *sel != Sel::None {
            row.add_css_class("accent");
        }
        row
    }
}

/// xctl's most common problems with a plan, in the person's language
/// (others stay as xctl says them).
fn translate_error(e: &str) -> String {
    let words: Vec<&str> = e.split(' ').collect();
    if e == "choose the EFI System Partition (or create a new one)" {
        return tr("Choose the EFI partition (or create a new one).");
    }
    if e == "choose the space for XeeonOS" {
        return tr("Choose the space for XeeonOS: a free area, or a partition to give to XeeonOS.");
    }
    if let Some(rest) = e.strip_prefix("XeeonOS needs at least ")
        && let Some((min, chosen)) = rest.split_once("; the space chosen is ")
    {
        return tr("XeeonOS needs at least {min}; the space chosen is {size}.")
            .replace("{min}", min)
            .replace("{size}", chosen);
    }
    if e.contains(" would stay free: ")
        && let Some((head, _)) = e.split_once(" at ")
    {
        return tr("{size} would stay free: give it to XeeonOS or create a partition there (XeeonOS takes all the free space at its first start).")
            .replace("{size}", head);
    }
    if e.starts_with("the space for XeeonOS (") && e.ends_with("is not free space") {
        return tr("The space for XeeonOS is not free space.");
    }
    if e.ends_with("(its files need the space)")
        && let Some(min) = e.split(" cannot be smaller than ").nth(1)
    {
        return tr("{name} cannot be smaller than {min}: its files need the space.")
            .replace("{name}", words[0].trim_start_matches("/dev/"))
            .replace("{min}", min.trim_end_matches(" (its files need the space)"));
    }
    if e.contains(" partition of another system: delete it") {
        return tr("{name} belongs to another system of a kind XeeonOS uses for itself: delete it, or XeeonOS would take it for its own.")
            .replace("{name}", words[0].trim_start_matches("/dev/"));
    }
    if e.contains("has an old MBR partition table") {
        return tr(
            "The disk has an old MBR partition table: the partition editor works only on GPT disks.",
        );
    }
    e.to_string()
}

/// A free area for XeeonOS: next to the area it has, the two join;
/// otherwise it is the new area.
fn give_free(p: &mut Value, start: u64, size: u64) {
    let start_a = align_up(start);
    let end = align_down(start + size);
    if end <= start_a {
        return;
    }
    let mut area = (start_a, end - start_a);
    if let (Some(xs), Some(xz)) = (
        p["xeeonos"]["start"].as_u64(),
        p["xeeonos"]["size"].as_u64(),
    ) && (xs + xz == start_a || end == xs)
    {
        area = (xs.min(start_a), xz + (end - start_a));
    }
    p["xeeonos"] = json!({"start": area.0, "size": area.1});
}

/// A partition for XeeonOS: it is deleted, and the free area it leaves
/// (with its free neighbours) becomes the space for XeeonOS.
fn give_partition(e: &REd, node: &str, start: u64) {
    let e = e.clone();
    let node = node.to_string();
    glib::spawn_future_local(async move {
        let old = e.plan.borrow().clone();
        let mut plan = old.clone();
        delete(&mut plan, &node);
        plan["xeeonos"] = Value::Null;
        if let Ok(v) = validate_plan(&plan).await
            && let Some(f) = v["free"].as_array().into_iter().flatten().find(|f| {
                let s = f["start"].as_u64().unwrap_or(0);
                let z = f["size"].as_u64().unwrap_or(0);
                s <= start && start < s + z
            })
        {
            give_free(
                &mut plan,
                f["start"].as_u64().unwrap_or(0),
                f["size"].as_u64().unwrap_or(0),
            );
        }
        e.history.borrow_mut().push(old);
        *e.plan.borrow_mut() = plan;
        e.refresh();
    });
}

/// A size in GiB, with one decimal.
fn spin(min: u64, max: u64, value: u64) -> gtk::SpinButton {
    let to_gib = |b: u64| b as f64 / GIB as f64;
    let adj = gtk::Adjustment::new(to_gib(value), to_gib(min), to_gib(max), 0.1, 1.0, 0.0);
    gtk::SpinButton::builder()
        .adjustment(&adj)
        .digits(1)
        .numeric(true)
        .valign(gtk::Align::Center)
        .build()
}

fn spin_bytes(s: &gtk::SpinButton) -> u64 {
    (s.value() * GIB as f64) as u64
}

/// A dialog with rows; true for OK.
async fn dialog(e: &REd, heading: &str, body: &str, rows: &[gtk::Widget], ok: &str) -> bool {
    let list = ui::boxed_list();
    for r in rows {
        list.append(r);
    }
    let d = adw::AlertDialog::new(Some(heading), Some(body));
    d.set_extra_child(Some(&list));
    d.add_response("cancel", &tr("Cancel"));
    d.add_response("ok", ok);
    d.set_response_appearance("ok", adw::ResponseAppearance::Suggested);
    d.set_default_response(Some("ok"));
    d.set_close_response("cancel");
    d.choose_future(Some(&e.inst.ctx.window)).await == "ok"
}

fn spin_row(title: &str, s: &gtk::SpinButton) -> gtk::Widget {
    let row = adw::ActionRow::builder().title(title).build();
    row.add_suffix(s);
    row.add_suffix(&gtk::Label::new(Some("GiB")));
    row.upcast()
}

fn resize_dialog(e: &REd, node: &str) {
    let p = e.part(node);
    let size = p["size"].as_u64().unwrap_or(0);
    let min = p["min_size"].as_u64().unwrap_or(size);
    let now = e.plan.borrow()["resize"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|r| r["partition"] == node)
        .and_then(|r| r["size"].as_u64())
        .unwrap_or(size);
    let s = spin(min, size, now);
    let e = e.clone();
    let node = node.to_string();
    let title = p["title"].as_str().unwrap_or("").to_string();
    glib::spawn_future_local(async move {
        let body = tr("{name}: {size} now, at least {min} (its files need the space). The space freed comes after it.")
            .replace("{name}", &title)
            .replace("{size}", &ui::human(size))
            .replace("{min}", &ui::human(min));
        if !dialog(
            &e,
            &tr("Resize"),
            &body,
            &[spin_row(&tr("New size"), &s)],
            &tr("Resize"),
        )
        .await
        {
            return;
        }
        let new = align_up(spin_bytes(&s).max(min));
        e.change(|plan| {
            if let Some(r) = plan["resize"].as_array_mut() {
                r.retain(|r| r["partition"] != node.as_str());
                if new < size {
                    r.push(json!({"partition": node, "size": new}));
                }
            }
        });
    });
}

fn create_dialog(e: &REd, start: u64, size: u64) {
    let start_a = align_up(start);
    let room = align_down(start + size).saturating_sub(start_a);
    if room < 16 * MIB {
        return;
    }
    let s = spin(16 * MIB, room, room);
    let fs = ["ext4", "ntfs", "exfat", "vfat"];
    let fs_names = [
        tr("ext4 (Linux)"),
        tr("NTFS (Windows)"),
        tr("exFAT (every system)"),
        tr("FAT32 (every system)"),
    ];
    let names: Vec<&str> = fs_names.iter().map(String::as_str).collect();
    let fs_row = adw::ComboRow::builder()
        .title(tr("File system"))
        .model(&gtk::StringList::new(&names))
        .build();
    let label = adw::EntryRow::builder()
        .title(tr("Name"))
        .text("Data")
        .build();
    let e = e.clone();
    glib::spawn_future_local(async move {
        let rows = [
            spin_row(&tr("Size"), &s),
            fs_row.clone().upcast(),
            label.clone().upcast(),
        ];
        if !dialog(
            &e,
            &tr("New Partition"),
            &tr("In the free space."),
            &rows,
            &tr("Create"),
        )
        .await
        {
            return;
        }
        let new = align_down(spin_bytes(&s).min(room)).max(16 * MIB);
        let filesystem = fs[fs_row.selected() as usize % fs.len()];
        let name = label.text().trim().to_string();
        e.change(|plan| {
            if let Some(c) = plan["create"].as_array_mut() {
                c.push(
                    json!({"start": start_a, "size": new, "filesystem": filesystem, "label": name}),
                );
            }
        });
    });
}

fn size_dialog(e: &REd) {
    let plan = e.plan.borrow().clone();
    let (Some(xs), Some(xz)) = (
        plan["xeeonos"]["start"].as_u64(),
        plan["xeeonos"]["size"].as_u64(),
    ) else {
        return;
    };
    // The largest: the area and the free space right after it.
    let after = e.layout.borrow()["free"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|f| f["start"].as_u64() == Some(xs + xz))
        .and_then(|f| f["size"].as_u64())
        .unwrap_or(0);
    let max = align_down(xz + after);
    let min = e.inst.disks.borrow()["min_size"]
        .as_u64()
        .unwrap_or(24 * GIB)
        .min(max);
    let s = spin(min, max, xz);
    let e = e.clone();
    glib::spawn_future_local(async move {
        let body = tr("At least {min}. What stays free must then get a partition: XeeonOS takes all the free space at its first start.")
            .replace("{min}", &ui::human(min));
        if !dialog(
            &e,
            "XeeonOS",
            &body,
            &[spin_row(&tr("Size"), &s)],
            &tr("OK"),
        )
        .await
        {
            return;
        }
        let new = align_down(spin_bytes(&s).clamp(min, max));
        e.change(|p| p["xeeonos"] = json!({"start": xs, "size": new}));
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn first_plan() {
        let disk = json!({
            "path": "/dev/vda",
            "partitions": [
                {"node": "/dev/vda1", "esp": true},
                {"node": "/dev/vda2", "esp": false}
            ],
            "free": [
                {"start": 1048576u64 * 5000 + 17, "size": 30u64 << 30},
                {"start": 1048576u64, "size": 1u64 << 30}
            ]
        });
        let p = suggest(&disk);
        assert_eq!(p["efi"], "/dev/vda1");
        assert_eq!(p["xeeonos"]["start"], 1048576u64 * 5001);
        assert_eq!(p["mode"], "manual");
    }

    #[test]
    fn problems() {
        // Without translations the English texts come back, reworded.
        assert_eq!(
            translate_error("XeeonOS needs at least 24.0 GiB; the space chosen is 10.0 GiB"),
            "XeeonOS needs at least 24.0 GiB; the space chosen is 10.0 GiB."
        );
        assert!(
            translate_error("125.0 GiB at 300.1 GiB would stay free: give it")
                .starts_with("125.0 GiB would stay free")
        );
        assert_eq!(translate_error("something else"), "something else");
    }

    #[test]
    fn joining() {
        let mut p = json!({"xeeonos": {"start": 10 * GIB, "size": 30 * GIB}});
        give_free(&mut p, 40 * GIB, 5 * GIB);
        assert_eq!(p["xeeonos"], json!({"start": 10 * GIB, "size": 35 * GIB}));
        give_free(&mut p, 60 * GIB, 30 * GIB);
        assert_eq!(p["xeeonos"], json!({"start": 60 * GIB, "size": 30 * GIB}));
    }

    #[test]
    fn deleting_the_efi() {
        let mut p = json!({"resize": [{"partition": "/dev/vda1", "size": 1}], "delete": [], "efi": "/dev/vda1"});
        delete(&mut p, "/dev/vda1");
        assert_eq!(p["efi"], "new");
        assert_eq!(p["delete"], json!(["/dev/vda1"]));
        assert_eq!(p["resize"], json!([]));
        restore(&mut p, "/dev/vda1");
        assert_eq!(p["delete"], json!([]));
    }
}
