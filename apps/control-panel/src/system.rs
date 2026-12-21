//! Talking to the system: running xctl, starting units through systemd
//! (polkit decides, and may ask for a password), reading the status files.

use std::fs;
use std::time::{Duration, SystemTime};

use adw::prelude::*;
use gettextrs::gettext as tr;
use gtk::{gio, glib};

pub const XCTL: &str = "/usr/bin/xctl";
pub const OS_RELEASE: &str = "/usr/lib/os-release";

/// The status file written by xctl (`key=value` lines).
#[derive(Debug, Default, PartialEq)]
pub struct Status {
    pub phase: String,
    pub version: String,
    pub percent: Option<u32>,
    pub detail: String,
    /// Downloads: bytes done, of all, and bytes per second.
    pub bytes: Option<u64>,
    pub total: Option<u64>,
    pub rate: Option<u64>,
    /// One extension after another: "rocm 2/3".
    pub item: String,
}

pub fn parse_status(text: &str) -> Status {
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
            Some(("item", v)) => s.item = v.into(),
            _ => {}
        }
    }
    s
}

/// The status file `path`, if it was written after `since`.
pub fn read_status(path: &str, since: Option<SystemTime>) -> Option<Status> {
    let meta = fs::metadata(path).ok()?;
    if let (Some(since), Ok(modified)) = (since, meta.modified())
        && modified < since
    {
        return None;
    }
    Some(parse_status(&fs::read_to_string(path).ok()?))
}

/// The version that is running (IMAGE_VERSION in os-release).
pub fn running_version() -> String {
    fs::read_to_string(OS_RELEASE)
        .unwrap_or_default()
        .lines()
        .find_map(|l| l.strip_prefix("IMAGE_VERSION="))
        .map(|v| v.trim_matches('"').to_string())
        .unwrap_or_default()
}

/// "812 MB of 1674 MB · 9.8 MB/s · 1:27 left" for a download.
pub fn download_text(s: &Status) -> Option<String> {
    const MB: f64 = 1_000_000.0;
    let bytes = s.bytes?;
    let mut text = match s.total {
        Some(total) => tr("{done} MB of {total} MB")
            .replace("{done}", &format!("{:.0}", bytes as f64 / MB))
            .replace("{total}", &format!("{:.0}", total as f64 / MB)),
        None => format!("{:.0} MB", bytes as f64 / MB),
    };
    if let Some(rate) = s.rate.filter(|r| *r > 0) {
        text.push_str(&format!(" · {} MB/s", decimal(rate as f64 / MB)));
        if let Some(total) = s.total {
            let left = total.saturating_sub(bytes) / rate;
            let clock = format!("{}:{:02}", left / 60, left % 60);
            text.push_str(" · ");
            text.push_str(&tr("{time} left").replace("{time}", &clock));
        }
    }
    Some(text)
}

/// One decimal, with the decimal separator of the language.
fn decimal(x: f64) -> String {
    let s = format!("{x:.1}");
    // Translators: the decimal separator, "." in English.
    let sep = tr("decimal-separator");
    if sep == "decimal-separator" {
        s
    } else {
        s.replace('.', &sep)
    }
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

/// Is the service starting or running? (A oneshot service is "activating"
/// while it runs, which `is-active --quiet` counts as no.)
pub fn service_running(unit: &str) -> bool {
    std::process::Command::new("systemctl")
        .args(["is-active", unit])
        .output()
        .is_ok_and(|o| {
            matches!(
                String::from_utf8_lossy(&o.stdout).trim(),
                "active" | "activating" | "reloading"
            )
        })
}

/// Did the service end with an error?
pub fn service_failed(unit: &str) -> bool {
    std::process::Command::new("systemctl")
        .args(["is-failed", "--quiet", unit])
        .status()
        .is_ok_and(|s| s.success())
}

async fn manager_call(method: &str, unit: &str) -> Result<(), glib::Error> {
    let bus = gio::bus_get_future(gio::BusType::System).await?;
    bus.call_future(
        Some("org.freedesktop.systemd1"),
        "/org/freedesktop/systemd1",
        "org.freedesktop.systemd1.Manager",
        method,
        Some(&(unit, "replace").to_variant()),
        None,
        gio::DBusCallFlags::ALLOW_INTERACTIVE_AUTHORIZATION,
        -1,
    )
    .await
    .map(|_| ())
}

/// Ask systemd to start `unit` (polkit decides; it may ask for a password).
pub async fn start_unit(unit: &str) -> Result<(), String> {
    manager_call("StartUnit", unit).await.map_err(|e| {
        if e.matches(gio::DBusError::AccessDenied)
            || e.message().contains("Interactive authentication required")
            || e.message().contains("not authorized")
        {
            tr("The password of an administrator is needed.")
        } else {
            e.message().to_string()
        }
    })
}

/// Ask systemd to stop `unit` (polkit decides).
pub async fn stop_unit(unit: &str) -> Result<(), String> {
    manager_call("StopUnit", unit)
        .await
        .map_err(|e| e.message().to_string())
}

/// The id systemd gives each run of a unit (empty before the first).
fn invocation_id(unit: &str) -> String {
    std::process::Command::new("systemctl")
        .args(["show", "-P", "InvocationID", unit])
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_default()
}

/// Start `unit` and wait until this run of it has ended (up to `limit`),
/// calling `tick` twice a second meanwhile.
///
/// Right after StartUnit the job may still wait in systemd's queue and the
/// unit still look "inactive": the run counts as ended only once it was
/// seen running or got a new invocation id, or after 10 seconds of neither
/// (a condition that kept it from running).
pub async fn start_and_wait(
    unit: &str,
    limit: Duration,
    mut tick: impl FnMut(),
) -> Result<(), String> {
    let before = invocation_id(unit);
    start_unit(unit).await?;
    let mut seen = false;
    let mut waited = Duration::ZERO;
    let step = Duration::from_millis(500);
    while waited < limit {
        if service_running(unit) {
            seen = true;
        } else if seen || invocation_id(unit) != before || waited >= Duration::from_secs(10) {
            break;
        }
        tick();
        glib::timeout_future(step).await;
        waited += step;
    }
    Ok(())
}

/// Start a short service and wait for its end (up to 2 minutes): did it
/// work?
pub async fn run_unit(unit: &str) -> Result<(), String> {
    start_and_wait(unit, Duration::from_secs(120), || {}).await?;
    if service_failed(unit) {
        Err(tr("It did not work (see journalctl -u {unit}).").replace("{unit}", unit))
    } else {
        Ok(())
    }
}

pub fn reboot() {
    let _ = gio::Subprocess::newv(
        &["systemctl".as_ref(), "reboot".as_ref()],
        gio::SubprocessFlags::NONE,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_file() {
        let s = parse_status(
            "phase=download\nversion=26.12.2\npercent=48\ndetail=a = b\nitem=rocm 2/3\n",
        );
        assert_eq!(s.phase, "download");
        assert_eq!(s.version, "26.12.2");
        assert_eq!(s.percent, Some(48));
        assert_eq!(s.detail, "a = b");
        assert_eq!(parse_status("phase=install\n").percent, None);
    }

    #[test]
    fn download_line() {
        let s = parse_status("phase=download\nbytes=812000000\ntotal=1674000000\nrate=9800000\n");
        assert_eq!(
            download_text(&s).as_deref(),
            Some("812 MB of 1674 MB · 9.8 MB/s · 1:27 left")
        );
        assert_eq!(download_text(&parse_status("phase=install\n")), None);
    }
}
