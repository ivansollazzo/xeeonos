//! Recovery: the same actions as `xctl recovery`, in a window. Each one is
//! xctl's: `xctl recovery <action> --yes` (the questions are asked here),
//! `xctl snapshots restore`, `xctl encryption ... --password-stdin`.

use std::rc::Rc;

use adw::prelude::*;
use gettextrs::gettext as tr;
use gtk::glib;
use serde_json::Value;

use crate::net;
use crate::ui::{self, Rcx, XCTL};

const STATUS: &str = "/run/xeeonos-assistant/recovery-status";

// The administrator who unlocked Recovery: not asked again when the main
// page comes back (after an action, a change of the disk password).
thread_local! {
    static UNLOCKED: std::cell::RefCell<Option<String>> = const { std::cell::RefCell::new(None) };
}

pub fn start(ctx: &Rcx) {
    let _ = std::fs::create_dir_all("/run/xeeonos-assistant");
    ctx.replace(&ui::busy_page(ctx, "loading", &tr("Starting...")));
    let ctx = ctx.clone();
    glib::spawn_future_local(async move {
        let info = ui::xctl_json(&["recovery", "--info"])
            .await
            .unwrap_or(Value::Null);
        let accounts: Vec<String> = info["unlock"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|a| a.as_str().map(String::from))
            .collect();
        // Like on a Mac: an administrator's password first. Nobody to ask
        // (before the first-boot setup): Recovery is open.
        let unlocked = UNLOCKED.with(|u| u.borrow().clone());
        if let Some(user) = unlocked.filter(|u| accounts.contains(u)) {
            ctx.replace(&main_page(&ctx, &info, Some(user)).await);
        } else if accounts.is_empty() {
            ctx.replace(&main_page(&ctx, &info, None).await);
            if ctx.tour {
                tour(&ctx, &info);
            }
        } else {
            ctx.replace(&unlock_page(&ctx, info, accounts));
        }
    });
}

/// The password of an administrator (or of root, when it has one), checked
/// by `xctl recovery --unlock`; then the actions.
fn unlock_page(ctx: &Rcx, info: Value, accounts: Vec<String>) -> adw::NavigationPage {
    let refs: Vec<&str> = accounts.iter().map(String::as_str).collect();
    let who = adw::ComboRow::builder()
        .title(tr("Administrator"))
        .model(&gtk::StringList::new(&refs))
        .build();
    let password = adw::PasswordEntryRow::builder()
        .title(tr("Password"))
        .build();
    let list = ui::boxed_list();
    if accounts.len() > 1 {
        list.append(&who);
    }
    list.append(&password);
    let wrong = ui::note(&tr("Wrong password. Try again."));
    wrong.add_css_class("error");
    wrong.set_visible(false);
    let body = gtk::Box::new(gtk::Orientation::Vertical, 12);
    body.append(&list);
    body.append(&wrong);
    let button = ui::next_button(&tr("Unlock"));
    button.set_sensitive(false);
    let b = button.clone();
    password.connect_changed(move |e| b.set_sensitive(!e.text().is_empty()));
    let subtitle = if accounts.len() > 1 {
        tr("Recovery needs the password of an administrator of this computer.")
    } else {
        tr("Recovery needs the password of {user}, an administrator of this computer.")
            .replace("{user}", &accounts[0])
    };
    let page = ui::page(
        ctx,
        "unlock",
        None,
        "Recovery",
        &subtitle,
        &body,
        Some(&button),
    );
    let go = {
        let (ctx, button, password, wrong) =
            (ctx.clone(), button.clone(), password.clone(), wrong.clone());
        Rc::new(move || {
            if !button.is_sensitive() {
                return;
            }
            let user = accounts[who.selected() as usize % accounts.len()].clone();
            let typed = format!("{}\n", password.text());
            let (ctx, button, password, wrong, info) = (
                ctx.clone(),
                button.clone(),
                password.clone(),
                wrong.clone(),
                info.clone(),
            );
            button.set_sensitive(false);
            glib::spawn_future_local(async move {
                let (ok, _, _) =
                    ui::run_stdin(&[XCTL.as_str(), "recovery", "--unlock", &user], &typed).await;
                if ok {
                    UNLOCKED.with(|u| *u.borrow_mut() = Some(user.clone()));
                    ctx.replace(&main_page(&ctx, &info, Some(user)).await);
                } else {
                    wrong.set_visible(true);
                    password.set_text("");
                    password.grab_focus();
                }
            });
        })
    };
    let g = go.clone();
    button.connect_clicked(move |_| g());
    password.connect_entry_activated(move |_| go());
    page
}

async fn main_page(ctx: &Rcx, info: &Value, unlocked: Option<String>) -> adw::NavigationPage {
    let version = ui::version_name(info["version"].as_str().unwrap_or(""));
    let previous = info["previous"].as_str().map(ui::version_label);
    let online = net::online().await;
    let enc = &info["encryption"];

    let body = gtk::Box::new(gtk::Orientation::Vertical, 18);
    let system = ui::boxed_list();
    let data = ui::boxed_list();
    let danger = ui::boxed_list();

    let reinstall = ui::nav_row(
        "view-refresh-symbolic",
        &tr("Reinstall XeeonOS"),
        &tr("Download the newest version of the channel. Users, files and settings stay."),
    );
    let rollback = ui::nav_row(
        "edit-undo-symbolic",
        &tr("Go Back to the Previous Version"),
        &previous
            .clone()
            .unwrap_or_else(|| tr("There is no previous version on this disk")),
    );
    rollback.set_sensitive(previous.is_some());
    let restore = ui::nav_row(
        "document-open-recent-symbolic",
        &tr("Restore Data from a Snapshot"),
        &tr("Settings and files as they were before an update"),
    );
    let network = ui::nav_row(
        "network-wireless-symbolic",
        &tr("Network"),
        &if online {
            tr("Connected")
        } else {
            tr("Not connected")
        },
    );
    let password_text = match (enc["password"].as_bool(), enc["tpm"].as_bool()) {
        (Some(true), Some(true)) => tr("On · unlocked by the TPM"),
        (Some(true), _) => tr("On"),
        (Some(false), _) => tr("Off"),
        _ => String::new(),
    };
    let password = ui::nav_row(
        "channel-secure-symbolic",
        &tr("Disk Password"),
        &password_text,
    );
    let terminal = ui::nav_row(
        "utilities-terminal-symbolic",
        &tr("Terminal"),
        &tr("Needs the password of an administrator"),
    );
    let install = ui::nav_row(
        "drive-harddisk-symbolic",
        &tr("Install XeeonOS on Another Disk"),
        &tr("As from the installation medium"),
    );
    let erase = ui::nav_row(
        "user-trash-symbolic",
        &tr("Erase Everything and Start Again"),
        &tr("Users, files and settings are erased; the first-boot setup starts again"),
    );
    erase.add_css_class("error");
    for r in [&reinstall, &rollback, &restore] {
        r.set_subtitle_lines(0);
        system.append(r);
    }
    for r in [&network, &password, &terminal, &install] {
        data.append(r);
    }
    danger.append(&erase);
    body.append(&system);
    body.append(&data);
    body.append(&danger);

    let c = ctx.clone();
    reinstall.connect_activated(move |_| reinstall_action(&c));
    let c = ctx.clone();
    let prev = previous.clone().unwrap_or_default();
    rollback.connect_activated(move |_| rollback_action(&c, &prev));
    let c = ctx.clone();
    let snaps = info["snapshots"].clone();
    restore.connect_activated(move |_| c.push(&restore_page(&c, &snaps)));
    let c = ctx.clone();
    network.connect_activated(move |_| {
        let back = c.clone();
        c.push(&net::page(
            &c,
            "network",
            None,
            false,
            Rc::new(move || {
                back.nav.pop();
            }),
        ));
    });
    let c = ctx.clone();
    let e = enc.clone();
    password.connect_activated(move |_| c.push(&encryption_page(&c, &e)));
    let c = ctx.clone();
    let admins = info["administrators"].clone();
    terminal.connect_activated(move |_| terminal_action(&c, &admins, unlocked.as_deref()));
    // The network can connect after the page appears (Wi-Fi takes a few
    // seconds), or be changed: its state is read again every 3 seconds.
    let weak = network.downgrade();
    glib::timeout_add_seconds_local(3, move || {
        let Some(row) = weak.upgrade() else {
            return glib::ControlFlow::Break;
        };
        glib::spawn_future_local(async move {
            row.set_subtitle(&if net::online().await {
                tr("Connected")
            } else {
                tr("Not connected")
            });
        });
        glib::ControlFlow::Continue
    });
    let c = ctx.clone();
    install.connect_activated(move |_| crate::install::start(&c));
    let c = ctx.clone();
    erase.connect_activated(move |_| c.push(&erase_page(&c)));

    ui::page(
        ctx,
        "recovery",
        None,
        "Recovery",
        &tr("XeeonOS {version} · What do you want to do?").replace("{version}", &version),
        &body,
        None,
    )
}

/// A page that follows xctl at work, then says how it went.
fn work_page(
    ctx: &Rcx,
    tag: &str,
    heading: &str,
    args: Vec<String>,
    done_text: String,
    restart: bool,
) {
    let bar = gtk::ProgressBar::builder().show_text(true).build();
    let detail = ui::note("");
    detail.set_xalign(0.5);
    let body = gtk::Box::new(gtk::Orientation::Vertical, 12);
    body.append(&bar);
    body.append(&detail);
    ctx.replace(&ui::page(
        ctx,
        tag,
        None,
        heading,
        &tr("Do not turn off the computer."),
        &body,
        None,
    ));
    let ctx = ctx.clone();
    let heading = heading.to_string();
    let tag = tag.to_string();
    ctx.set_busy(true);
    glib::spawn_future_local(async move {
        let (b, d) = (bar.clone(), detail.clone());
        let pulse = glib::timeout_add_local(std::time::Duration::from_millis(200), move || {
            if b.fraction() == 0.0 {
                b.pulse();
            }
            glib::ControlFlow::Continue
        });
        let b = bar.clone();
        let (ok, errors) = ui::run_following(&args, STATUS, move |s| {
            let p = if s.overall > 0 { s.overall } else { s.percent };
            if p > 0 {
                b.set_fraction(f64::from(p.min(100)) / 100.0);
                b.set_text(Some(&format!("{}%", p.min(100))));
            }
            d.set_text(&s.detail);
        })
        .await;
        pulse.remove();
        ctx.set_busy(false);
        if ok {
            ctx.closing.set(ui::Closing::Finished);
        }
        let status = adw::StatusPage::builder()
            .icon_name(if ok {
                "object-select-symbolic"
            } else {
                "dialog-error-symbolic"
            })
            .title(if ok {
                tr("Done")
            } else {
                tr("It did not work")
            })
            .description(
                glib::markup_escape_text(&if ok {
                    done_text
                } else {
                    ui::xctl_error(&errors)
                })
                .as_str(),
            )
            .build();
        let buttons = gtk::Box::new(gtk::Orientation::Vertical, 12);
        buttons.set_halign(gtk::Align::Center);
        if ok && restart {
            let r = ui::next_button(&tr("Restart"));
            r.add_css_class("pill");
            r.connect_clicked(|_| ui::power("reboot"));
            buttons.append(&r);
        }
        let back = gtk::Button::builder()
            .label(tr("Back to Recovery"))
            .css_classes(["pill"])
            .build();
        let c = ctx.clone();
        back.connect_clicked(move |_| start(&c));
        buttons.append(&back);
        status.set_child(Some(&buttons));
        let view = adw::ToolbarView::new();
        view.add_top_bar(&ctx.header(None));
        view.set_content(Some(&status));
        ctx.replace(
            &adw::NavigationPage::builder()
                .title(&heading)
                .tag(format!("{tag}-done"))
                .child(&view)
                .build(),
        );
    });
}

fn xctl(args: &[&str]) -> Vec<String> {
    let mut v = vec![
        "env".to_string(),
        format!("XCTL_STATUS={STATUS}"),
        XCTL.clone(),
    ];
    v.extend(args.iter().map(|s| s.to_string()));
    v
}

fn reinstall_action(ctx: &Rcx) {
    let ctx = ctx.clone();
    glib::spawn_future_local(async move {
        if !net::online().await {
            ui::message(
                &ctx,
                &tr("No network"),
                &tr("Reinstalling downloads XeeonOS: connect to the Internet first (Network)."),
            );
            return;
        }
        if ui::confirm(
            &ctx,
            &tr("Reinstall XeeonOS?"),
            &tr("The newest version of XeeonOS is downloaded and installed next to this one. Users, files and settings stay."),
            &tr("Reinstall"),
            false,
        )
        .await
        {
            work_page(
                &ctx,
                "reinstall",
                &tr("Reinstalling XeeonOS"),
                xctl(&["recovery", "reinstall", "--yes"]),
                tr("Restart to start the new version."),
                true,
            );
        }
    });
}

fn rollback_action(ctx: &Rcx, previous: &str) {
    let ctx = ctx.clone();
    let previous = previous.to_string();
    glib::spawn_future_local(async move {
        if ui::confirm(
            &ctx,
            &tr("Go back to XeeonOS {version}?").replace("{version}", &previous),
            &tr("The computer starts the previous version from now on. Your data is not changed."),
            &tr("Go Back"),
            false,
        )
        .await
        {
            work_page(
                &ctx,
                "rollback",
                &tr("Going Back"),
                xctl(&["recovery", "rollback", "--yes"]),
                tr("Restart to start the previous version."),
                true,
            );
        }
    });
}

/// "2026-12-04_011200-update" -> ("2026-12-04 01:12", "update")
fn snapshot_text(name: &str) -> (String, String) {
    let (date, rest) = name.split_once('_').unwrap_or((name, ""));
    let (time, why) = rest.split_once('-').unwrap_or((rest, ""));
    let time = if time.len() >= 4 && time.chars().all(|c| c.is_ascii_digit()) {
        format!("{}:{}", &time[..2], &time[2..4])
    } else {
        time.to_string()
    };
    (
        format!("{date} {time}").trim().to_string(),
        why.replace('-', " "),
    )
}

fn restore_page(ctx: &Rcx, snapshots: &Value) -> adw::NavigationPage {
    let list = ui::boxed_list();
    let mut group: Option<gtk::CheckButton> = None;
    let chosen = Rc::new(std::cell::RefCell::new(String::new()));
    let button = ui::next_button(&tr("Restore and Restart"));
    button.set_sensitive(false);
    let names: Vec<String> = snapshots
        .as_array()
        .into_iter()
        .flatten()
        .rev()
        .filter_map(|s| s.as_str().map(String::from))
        .collect();
    for name in &names {
        let (when, why) = snapshot_text(name);
        let row = adw::ActionRow::builder()
            .title(&when)
            .subtitle(&why)
            .build();
        let check = gtk::CheckButton::new();
        check.set_group(group.as_ref());
        if group.is_none() {
            group = Some(check.clone());
        }
        row.add_suffix(&check);
        row.set_activatable_widget(Some(&check));
        let (chosen, b, n) = (chosen.clone(), button.clone(), name.clone());
        check.connect_toggled(move |c| {
            if c.is_active() {
                *chosen.borrow_mut() = n.clone();
                b.set_sensitive(true);
            }
        });
        list.append(&row);
    }
    if names.is_empty() {
        list.append(
            &adw::ActionRow::builder()
                .title(tr("No snapshots yet: one is taken before every update."))
                .build(),
        );
    }
    let body = gtk::Box::new(gtk::Orientation::Vertical, 12);
    body.append(&list);
    body.append(&ui::note(&tr(
        "The data as it is now is saved as a snapshot before restoring: you can go back.",
    )));
    let page = ui::page(
        ctx,
        "restore",
        None,
        &tr("Restore Data"),
        &tr(
            "Choose a snapshot. Settings and files go back to that moment; the system (/usr) does not change.",
        ),
        &body,
        Some(&button),
    );
    let c = ctx.clone();
    button.connect_clicked(move |_| {
        let name = chosen.borrow().clone();
        work_page(
            &c,
            "restoring",
            &tr("Restoring Data"),
            xctl(&["snapshots", "restore", &name, "--yes"]),
            tr("Restart to use the restored data."),
            true,
        );
    });
    page
}

/// The recovery key in xctl's message (eight groups of letters).
fn find_key(text: &str) -> Option<String> {
    text.lines()
        .map(str::trim)
        .find(|l| {
            l.len() >= 40
                && l.contains('-')
                && l.chars().all(|c| c.is_ascii_lowercase() || c == '-')
        })
        .map(String::from)
}

fn encryption_page(ctx: &Rcx, enc: &Value) -> adw::NavigationPage {
    let on = enc["password"].as_bool().unwrap_or(false);
    let tpm_on = enc["tpm"].as_bool().unwrap_or(false);
    let list = ui::boxed_list();
    let password = adw::SwitchRow::builder()
        .title(tr("Ask for a password at startup"))
        .active(on)
        .build();
    let tpm = adw::SwitchRow::builder()
        .title(tr("Unlock with the security chip (TPM)"))
        .subtitle(tr(
            "Only with Secure Boot on: the password is needed only if something changes.",
        ))
        .active(tpm_on)
        .sensitive(on && (tpm_on || enc["tpm_possible"].as_bool().unwrap_or(false)))
        .build();
    list.append(&password);
    list.append(&tpm);
    let page = ui::page(
        ctx,
        "encryption",
        None,
        &tr("Disk Password"),
        &tr("The data on the disk is always encrypted."),
        &list,
        None,
    );
    let c = ctx.clone();
    password.connect_active_notify(move |row| {
        let want = row.is_active();
        if want == on {
            return;
        }
        let c = c.clone();
        let row = row.clone();
        glib::spawn_future_local(async move {
            let (title, args): (String, &[&str]) = if want {
                (tr("The new disk password:"), &["encryption", "on", "--password-stdin"])
            } else {
                (tr("The current disk password (or the recovery key):"), &["encryption", "off", "--password-stdin"])
            };
            let Some(pw) = ask_password(&c, &tr("Disk Password"), &title, want).await else {
                row.set_active(on);
                return;
            };
            let mut all = vec![XCTL.as_str()];
            all.extend_from_slice(args);
            row.set_sensitive(false);
            c.set_busy(true);
            let (ok, out, errors) = ui::run_stdin(&all, &pw).await;
            row.set_sensitive(true);
            c.set_busy(false);
            if !ok {
                row.set_active(on);
                ui::message(&c, &tr("It did not work"), &ui::xctl_error(&errors));
                return;
            }
            match find_key(&out) {
                Some(key) => ui::message(
                    &c,
                    &tr("Recovery Key"),
                    &format!("{}\n\n{key}\n\n{}", tr("If you forget the disk password, this key is the only way to read your data."), tr("It is shown only now.")),
                ),
                None => c.toast(&tr("Done")),
            }
            start(&c);
        });
    });
    let c = ctx.clone();
    // The state now (it changes while the page is open).
    let tpm_now = Rc::new(std::cell::Cell::new(tpm_on));
    tpm.connect_active_notify(move |row| {
        let want = row.is_active();
        let tpm_on = tpm_now.get();
        if want == tpm_on {
            return;
        }
        let tpm_now = tpm_now.clone();
        let c = c.clone();
        let row = row.clone();
        glib::spawn_future_local(async move {
            let (ok, errors) = if want {
                let Some(pw) = ask_password(
                    &c,
                    &tr("TPM"),
                    &tr("The current disk password (or the recovery key):"),
                    false,
                )
                .await
                else {
                    row.set_active(tpm_on);
                    return;
                };
                row.set_sensitive(false);
                c.set_busy(true);
                let (ok, _, e) = ui::run_stdin(
                    &[XCTL.as_str(), "encryption", "tpm", "on", "--password-stdin"],
                    &pw,
                )
                .await;
                (ok, e)
            } else {
                row.set_sensitive(false);
                c.set_busy(true);
                let (ok, _, e) = ui::run(&[XCTL.as_str(), "encryption", "tpm", "off"]).await;
                (ok, e)
            };
            row.set_sensitive(true);
            c.set_busy(false);
            if !ok {
                row.set_active(tpm_on);
                ui::message(&c, &tr("It did not work"), &ui::xctl_error(&errors));
            } else {
                tpm_now.set(want);
                c.toast(&tr("Done"));
            }
        });
    });
    page
}

/// A password in a dialog (`twice`: typed again, for a new one).
async fn ask_password(ctx: &Rcx, heading: &str, text: &str, twice: bool) -> Option<String> {
    let list = ui::boxed_list();
    let pw1 = adw::PasswordEntryRow::builder()
        .title(tr("Password"))
        .build();
    let pw2 = adw::PasswordEntryRow::builder()
        .title(tr("Repeat the password"))
        .build();
    list.append(&pw1);
    if twice {
        list.append(&pw2);
    }
    let d = adw::AlertDialog::new(Some(heading), Some(text));
    d.set_extra_child(Some(&list));
    d.add_response("cancel", &tr("Cancel"));
    d.add_response("ok", &tr("OK"));
    d.set_response_appearance("ok", adw::ResponseAppearance::Suggested);
    d.set_close_response("cancel");
    d.set_response_enabled("ok", false);
    let check = {
        let (d, pw1, pw2) = (d.clone(), pw1.clone(), pw2.clone());
        move || {
            let ok = !pw1.text().is_empty() && (!twice || pw1.text() == pw2.text());
            d.set_response_enabled("ok", ok);
        }
    };
    let c1 = check.clone();
    pw1.connect_changed(move |_| c1());
    pw2.connect_changed(move |_| check());
    if d.choose_future(Some(&ctx.window)).await == "ok" {
        Some(pw1.text().to_string())
    } else {
        None
    }
}

/// A terminal (Ptyxis; a command after `--` runs in a new instance of its
/// own, so this waits until it is closed) with `su` for an administrator: su itself
/// asks for the password, without root rights, so it cannot be skipped.
fn terminal_action(ctx: &Rcx, admins: &Value, unlocked: Option<&str>) {
    // Recovery was unlocked by an administrator: their terminal, with no
    // password again.
    if let Some(user) = unlocked {
        let ctx = ctx.clone();
        let user = user.to_string();
        glib::spawn_future_local(async move {
            let (ok, _, errors) = run_terminal(&["su", "--login", &user]).await;
            if !ok && !errors.trim().is_empty() {
                ui::message(&ctx, &tr("Terminal"), errors.trim());
            }
        });
        return;
    }
    let names: Vec<String> = admins
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|a| a.as_str().map(String::from))
        .collect();
    if names.is_empty() {
        ui::message(
            ctx,
            &tr("Terminal"),
            &tr("There is no administrator on this computer."),
        );
        return;
    }
    let refs: Vec<&str> = names.iter().map(String::as_str).collect();
    let row = adw::ComboRow::builder()
        .title(tr("Administrator"))
        .model(&gtk::StringList::new(&refs))
        .build();
    let list = ui::boxed_list();
    list.append(&row);
    let d = adw::AlertDialog::new(
        Some(&tr("Terminal")),
        Some(&tr(
            "The terminal asks for the password of the administrator. In it, sudo -i gives root rights.",
        )),
    );
    d.set_extra_child(Some(&list));
    d.add_response("cancel", &tr("Cancel"));
    d.add_response("open", &tr("Open the Terminal"));
    d.set_response_appearance("open", adw::ResponseAppearance::Suggested);
    d.set_close_response("cancel");
    let ctx = ctx.clone();
    glib::spawn_future_local(async move {
        if d.choose_future(Some(&ctx.window)).await != "open" {
            return;
        }
        let user = names[row.selected() as usize % names.len()].clone();
        let (ok, _, errors) = run_terminal(&[
            "setpriv",
            "--reuid=nobody",
            "--regid=nobody",
            "--clear-groups",
            "su",
            "--login",
            &user,
        ])
        .await;
        if !ok && !errors.trim().is_empty() {
            ui::message(&ctx, &tr("Terminal"), errors.trim());
        }
    });
}

/// The XeeonOS palette of Ptyxis (copied into each user's data folder at
/// login by xeeonos-desktop-files.service, which does not run here).
const PALETTE: &str = "/usr/share/xeeonos/ptyxis/xeeonos.palette";
/// A data folder for the terminal of Recovery, with that palette in it.
const TERMINAL_DATA: &str = "/run/xeeonos-assistant/terminal-data";

/// Ptyxis running `command`, until it is closed. It runs as root, whose
/// data folder has no XeeonOS palette: the profile's palette is then
/// missing and the text is drawn almost white on white. So it gets a data
/// folder of its own with the palette.
async fn run_terminal(command: &[&str]) -> (bool, String, String) {
    let palettes = format!("{TERMINAL_DATA}/org.gnome.Ptyxis/palettes");
    let _ = std::fs::create_dir_all(&palettes);
    let _ = std::fs::copy(PALETTE, format!("{palettes}/xeeonos.palette"));
    let data = format!("XDG_DATA_HOME={TERMINAL_DATA}");
    let mut argv = vec!["env", data.as_str(), "ptyxis", "--"];
    argv.extend_from_slice(command);
    ui::run(&argv).await
}

fn erase_page(ctx: &Rcx) -> adw::NavigationPage {
    // Translators: the word typed to confirm erasing everything.
    let word = tr("ERASE");
    let warn = adw::ActionRow::builder()
        .title(tr("Users, files, settings and applications are erased."))
        .subtitle(tr("At the restart the computer is as just installed and the first-boot setup starts. The XeeonOS system stays."))
        .subtitle_lines(0)
        .build();
    warn.add_prefix(&gtk::Image::from_icon_name("dialog-warning-symbolic"));
    let list = ui::boxed_list();
    list.append(&warn);
    let entry = adw::EntryRow::builder()
        .title(tr("To confirm, type {word}").replace("{word}", &word))
        .build();
    let entry_list = ui::boxed_list();
    entry_list.append(&entry);
    let body = gtk::Box::new(gtk::Orientation::Vertical, 12);
    body.append(&list);
    body.append(&entry_list);
    let button = gtk::Button::builder()
        .label(tr("Erase and Restart"))
        .css_classes(["destructive-action"])
        .sensitive(false)
        .build();
    let b = button.clone();
    let w = word.clone();
    entry.connect_changed(move |e| b.set_sensitive(e.text().trim() == w));
    let page = ui::page(
        ctx,
        "erase",
        None,
        &tr("Erase Everything and Start Again"),
        "",
        &body,
        Some(&button),
    );
    let c = ctx.clone();
    button.connect_clicked(move |_| {
        if c.tour {
            return;
        }
        // Erasing ends with a restart: until then, a page that says so
        // (and no second press).
        let c = c.clone();
        c.push(&ui::busy_page(
            &c,
            "erasing",
            &tr("Erasing and restarting..."),
        ));
        c.set_busy(true);
        glib::spawn_future_local(async move {
            let (ok, _, errors) = ui::run(&[XCTL.as_str(), "recovery", "erase", "--yes"]).await;
            if !ok {
                c.set_busy(false);
                c.nav.pop();
                ui::message(&c, &tr("It did not work"), &ui::xctl_error(&errors));
            }
        });
    });
    page
}

/// The tour presses the rows of the main page as a person would (the same
/// handlers run), so a row that does nothing fails the test.
fn tour(ctx: &Rcx, _info: &Value) {
    let rows = [
        tr("Restore Data from a Snapshot"),
        tr("Erase Everything and Start Again"),
        tr("Disk Password"),
    ];
    let steps: Vec<Box<dyn Fn()>> = rows
        .into_iter()
        .map(|title| {
            let c = ctx.clone();
            Box::new(move || {
                if let Some(main) = c.nav.find_page("recovery") {
                    c.nav.pop_to_page(&main);
                }
                if !ui::press_row(&c, "recovery", &title) {
                    ui::say(&format!("ASSISTANT-TOUR-ERROR no row {title}"));
                }
            }) as Box<dyn Fn()>
        })
        .collect();
    ui::tour(steps);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snapshots() {
        assert_eq!(
            snapshot_text("2026-12-04_011200-update"),
            ("2026-12-04 01:12".to_string(), "update".to_string())
        );
        assert_eq!(snapshot_text("odd").0, "odd");
    }

    #[test]
    fn key() {
        let out = "Encryption is on.\n\nRecovery key (if the password is forgotten):\n\n    hbkrdcfe-gtnvlkrc-ubjnfjtj-ivheuchg-hbkrdcfe-gtnvlkrc-ubjnfjtj-ivheuchg\n\nWrite it down";
        assert!(find_key(out).unwrap().starts_with("hbkrdcfe-"));
        assert_eq!(find_key("nothing here"), None);
    }
}
