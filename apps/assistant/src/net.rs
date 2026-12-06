//! The network page: wired connections work by themselves; Wi-Fi networks
//! are listed and joined here, through NetworkManager (nmcli).

use std::rc::Rc;

use adw::prelude::*;
use gettextrs::gettext as tr;
use gtk::glib;

use crate::ui::{self, Rcx};

/// Is there a connection to the Internet? NetworkManager's own check says
/// so ("full"; "limited" behind a captive portal); when it cannot tell
/// ("unknown": no check configured, or not run yet), a connected state with
/// a route out ("connected", "connected (site only)") counts.
pub async fn online() -> bool {
    let (_, out, _) = ui::run(&["nmcli", "-t", "-f", "STATE,CONNECTIVITY", "general"]).await;
    is_online(out.trim())
}

fn is_online(line: &str) -> bool {
    let (state, connectivity) = line.rsplit_once(':').unwrap_or((line, ""));
    match connectivity {
        "full" | "limited" => true,
        "none" | "portal" => false,
        _ => matches!(state, "connected" | "connected (site only)"),
    }
}

#[derive(Clone, Debug)]
struct Wifi {
    ssid: String,
    signal: u32,
    secure: bool,
    in_use: bool,
}

/// `nmcli -t -f IN-USE,SSID,SIGNAL,SECURITY device wifi list` (":" between
/// fields, "\:" inside them).
fn parse_wifi(text: &str) -> Vec<Wifi> {
    let mut list: Vec<Wifi> = Vec::new();
    for line in text.lines() {
        let mut fields = Vec::new();
        let mut cur = String::new();
        let mut escaped = false;
        for c in line.chars() {
            match (escaped, c) {
                (true, c) => {
                    cur.push(c);
                    escaped = false;
                }
                (false, '\\') => escaped = true,
                (false, ':') => fields.push(std::mem::take(&mut cur)),
                (false, c) => cur.push(c),
            }
        }
        fields.push(cur);
        if fields.len() < 4 || fields[1].is_empty() {
            continue;
        }
        let w = Wifi {
            in_use: fields[0] == "*",
            ssid: fields[1].clone(),
            signal: fields[2].parse().unwrap_or(0),
            secure: !fields[3].is_empty() && fields[3] != "--",
        };
        // One row per name: the strongest.
        match list.iter_mut().find(|x| x.ssid == w.ssid) {
            Some(x) if x.signal < w.signal => *x = w,
            Some(_) => {}
            None => list.push(w),
        }
    }
    list.sort_by(|a, b| b.in_use.cmp(&a.in_use).then(b.signal.cmp(&a.signal)));
    list
}

fn signal_icon(signal: u32) -> &'static str {
    match signal {
        0..=24 => "network-wireless-signal-weak-symbolic",
        25..=49 => "network-wireless-signal-ok-symbolic",
        50..=74 => "network-wireless-signal-good-symbolic",
        _ => "network-wireless-signal-excellent-symbolic",
    }
}

/// The network page. `required`: the next step needs the Internet (the
/// network ISO downloads the system); otherwise it can be skipped.
pub fn page(
    ctx: &Rcx,
    tag: &str,
    step: Option<(u32, u32)>,
    required: bool,
    on_next: Rc<dyn Fn()>,
) -> adw::NavigationPage {
    let status = adw::ActionRow::builder().title(tr("Looking...")).build();
    let icon = gtk::Image::from_icon_name("network-offline-symbolic");
    icon.set_widget_name("status-icon");
    status.add_prefix(&icon);
    let status_group = ui::boxed_list();
    status_group.append(&status);
    let list = ui::boxed_list();
    let body = gtk::Box::new(gtk::Orientation::Vertical, 18);
    body.append(&status_group);
    body.append(&list);
    let next = ui::next_button(&tr("Next"));
    let subtitle = if required {
        tr(
            "XeeonOS is downloaded from the Internet (about 2 GB). A cable works by itself; or choose a Wi-Fi network.",
        )
    } else {
        tr("A cable works by itself; or choose a Wi-Fi network. You can also do it later.")
    };
    let page = ui::page(
        ctx,
        tag,
        step,
        &tr("Network"),
        &subtitle,
        &body,
        Some(&next),
    );
    next.connect_clicked(move |_| on_next());

    let refresh: Rc<dyn Fn()> = {
        let ctx = ctx.clone();
        let list = list.clone();
        let status = status.clone();
        let next = next.clone();
        Rc::new(move || {
            let ctx = ctx.clone();
            let list = list.clone();
            let status = status.clone();
            let next = next.clone();
            glib::spawn_future_local(async move {
                fill(&ctx, &list, &status, &next, required).await;
            });
        })
    };
    refresh();
    // Every few seconds while the page is shown: a cable may be plugged in.
    let weak = page.downgrade();
    let again = refresh.clone();
    glib::timeout_add_seconds_local(8, move || match weak.upgrade() {
        Some(p) if p.is_mapped() => {
            again();
            glib::ControlFlow::Continue
        }
        Some(_) => glib::ControlFlow::Continue,
        None => glib::ControlFlow::Break,
    });
    page
}

async fn fill(
    ctx: &Rcx,
    list: &gtk::ListBox,
    status: &adw::ActionRow,
    next: &gtk::Button,
    required: bool,
) {
    let connected = online().await;
    status.set_title(&if connected {
        tr("Connected to the Internet")
    } else {
        tr("Not connected")
    });
    let icon = if connected {
        "network-transmit-receive-symbolic"
    } else {
        "network-offline-symbolic"
    };
    if let Some(image) = status_icon(status) {
        image.set_icon_name(Some(icon));
    }
    next.set_sensitive(connected || !required);
    next.set_label(&if connected || required {
        tr("Next")
    } else {
        tr("Skip")
    });

    let (_, out, _) = ui::run(&[
        "nmcli",
        "-t",
        "-f",
        "IN-USE,SSID,SIGNAL,SECURITY",
        "device",
        "wifi",
        "list",
        "--rescan",
        "auto",
    ])
    .await;
    list.remove_all();
    let networks = parse_wifi(&out);
    list.set_visible(!networks.is_empty());
    for w in networks {
        let row = adw::ActionRow::builder()
            .title(glib::markup_escape_text(&w.ssid).as_str())
            .activatable(!w.in_use)
            .build();
        row.add_prefix(&gtk::Image::from_icon_name(signal_icon(w.signal)));
        if w.in_use {
            row.add_suffix(&gtk::Image::from_icon_name("object-select-symbolic"));
        } else if w.secure {
            row.add_suffix(&gtk::Image::from_icon_name("channel-secure-symbolic"));
        }
        let ctx = ctx.clone();
        let status = status.clone();
        row.connect_activated(move |_| {
            let ctx = ctx.clone();
            let w = w.clone();
            let status = status.clone();
            glib::spawn_future_local(async move { join(&ctx, &w, &status).await });
        });
        list.append(&row);
    }
}

/// The icon at the start of the status row.
fn status_icon(row: &adw::ActionRow) -> Option<gtk::Image> {
    fn find(w: &gtk::Widget) -> Option<gtk::Image> {
        if w.widget_name() == "status-icon" {
            return w.clone().downcast().ok();
        }
        let mut child = w.first_child();
        while let Some(c) = child {
            if let Some(found) = find(&c) {
                return Some(found);
            }
            child = c.next_sibling();
        }
        None
    }
    find(row.upcast_ref())
}

async fn join(ctx: &Rcx, w: &Wifi, status: &adw::ActionRow) {
    let mut args = vec![
        "nmcli".to_string(),
        "device".into(),
        "wifi".into(),
        "connect".into(),
        w.ssid.clone(),
    ];
    if w.secure {
        let entry = adw::PasswordEntryRow::builder()
            .title(tr("Password"))
            .activates_default(true)
            .build();
        let group = ui::boxed_list();
        group.append(&entry);
        let dialog = adw::AlertDialog::new(
            Some(&w.ssid),
            Some(&tr("The password of the Wi-Fi network:")),
        );
        dialog.set_extra_child(Some(&group));
        dialog.add_response("cancel", &tr("Cancel"));
        dialog.add_response("join", &tr("Connect"));
        dialog.set_response_appearance("join", adw::ResponseAppearance::Suggested);
        dialog.set_default_response(Some("join"));
        dialog.set_close_response("cancel");
        if dialog.choose_future(Some(&ctx.window)).await != "join" {
            return;
        }
        args.push("password".into());
        args.push(entry.text().to_string());
    }
    status.set_title(&tr("Connecting to {name}...").replace("{name}", &w.ssid));
    let argv: Vec<&str> = args.iter().map(String::as_str).collect();
    let (ok, _, errors) = ui::run(&argv).await;
    if !ok {
        ui::message(ctx, &tr("Could not connect"), errors.trim());
    }
    status.set_title(&if online().await {
        tr("Connected to the Internet")
    } else {
        tr("Not connected")
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn online_states() {
        assert!(is_online("connected:full"));
        assert!(is_online("connected:unknown"));
        assert!(is_online("connected (site only):unknown"));
        assert!(!is_online("connected (local only):unknown"));
        assert!(!is_online("connected:none"));
        assert!(!is_online("disconnected:unknown"));
        assert!(!is_online("connecting:unknown"));
    }

    #[test]
    fn wifi_list() {
        let text =
            "*:Casa:80:WPA2\n :Casa:40:WPA2\n :Bar\\:Free:30:\n :::\n :Ufficio:65:WPA1 WPA2\n";
        let l = parse_wifi(text);
        assert_eq!(l.len(), 3);
        assert_eq!(l[0].ssid, "Casa");
        assert!(l[0].in_use);
        assert_eq!(l[1].ssid, "Ufficio");
        assert_eq!(l[2].ssid, "Bar:Free");
        assert!(!l[2].secure);
    }
}
