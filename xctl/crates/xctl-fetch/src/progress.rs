//! A progress line for large downloads, when someone is watching:
//!
//!   xeeonos_26.11.3.usr-x86-64….raw.zst   812.4 / 1674.0 MB  48%  9.8 MB/s  1:28 left
//!
//! curl downloads into the file as usual; meanwhile xctl looks at how big
//! the file has grown, a few times per second. Without a terminal (services,
//! logs) nothing changes: no progress line, only the usual messages.
//!
//! The app "Aggiornamento XeeonOS" follows an update through a status file
//! instead: when $XCTL_STATUS names one (xeeonos-update.service sets it),
//! `xctl update` writes there what it is doing (`status`), and the downloads
//! their progress, as a percentage of all the files of the update.

use std::fs;
use std::io::{IsTerminal, Read, Write};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use xctl_core::util::{Result, err};

const MB: f64 = 1024.0 * 1024.0;

/// Is someone watching (standard error is a terminal, or the app follows
/// the update through the status file)?
pub fn watching() -> bool {
    std::io::stderr().is_terminal() || status_file().is_some()
}

/// The status file, if the app follows this update.
fn status_file() -> Option<std::path::PathBuf> {
    std::env::var_os("XCTL_STATUS")
        .filter(|p| !p.is_empty())
        .map(Into::into)
}

/// What the status file says: the version being installed and the bytes of
/// the downloads (all of them, and those finished).
struct Batch {
    version: String,
    /// What is being downloaded, when there are several things (one
    /// extension after another: "rocm 2/3").
    item: String,
    total: u64,
    done: u64,
}

static BATCH: Mutex<Batch> = Mutex::new(Batch {
    version: String::new(),
    item: String::new(),
    total: 0,
    done: 0,
});

/// Say what the next downloads are for (`None`: nothing in particular).
pub fn item(what: Option<&str>) {
    let mut batch = BATCH.lock().unwrap_or_else(|e| e.into_inner());
    batch.item = what.unwrap_or_default().to_string();
}

/// The text of the status file, read by the app (one `key=value` per line).
pub fn status_text(phase: &str, version: &str, percent: Option<u32>, detail: &str) -> String {
    let mut text = format!("phase={phase}\nversion={version}\n");
    if let Some(p) = percent {
        text.push_str(&format!("percent={}\n", p.min(100)));
    }
    // One line: the app shows it as it is.
    text.push_str(&format!("detail={}\n", detail.replace('\n', " ")));
    text
}

/// Tell the app what the update is doing. `phase`: check, download, verify,
/// install, done, up-to-date, waiting (extensions not published yet) or
/// failed. Nothing happens when no app follows.
pub fn status(phase: &str, version: Option<&str>, detail: &str) {
    let Some(file) = status_file() else { return };
    let mut batch = BATCH.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(v) = version {
        batch.version = v.to_string();
    }
    let mut text = status_text(phase, &batch.version, None, detail);
    if !batch.item.is_empty() {
        text.push_str(&format!("item={}\n", batch.item));
    }
    write_status(&file, &text);
}

/// The installer's progress (xctl install-system), for the graphical
/// installer: the phase (download, verify, partitions, write, boot, done,
/// failed), the step out of all of them, the percentage of the step and of
/// the whole installation, and what is happening.
pub fn install_status(
    phase: &str,
    step: u32,
    steps: u32,
    percent: u32,
    overall: u32,
    detail: &str,
) {
    let Some(file) = status_file() else { return };
    let text = format!(
        "phase={phase}\nstep={step}\nsteps={steps}\npercent={}\noverall={}\ndetail={}\n",
        percent.min(100),
        overall.min(100),
        detail.replace('\n', " ")
    );
    write_status(&file, &text);
}

/// The downloads that follow make `total` bytes (for the percentage).
pub fn downloads_begin(total: u64) {
    let mut batch = BATCH.lock().unwrap_or_else(|e| e.into_inner());
    batch.total = total;
    batch.done = 0;
}

/// A download in progress: `done` bytes of the current file.
fn status_download(label: &str, done: u64, elapsed: Duration) {
    let Some(file) = status_file() else { return };
    let batch = BATCH.lock().unwrap_or_else(|e| e.into_inner());
    let all = batch.done + done;
    let percent = (batch.total > 0).then(|| (all.min(batch.total) * 100 / batch.total) as u32);
    let total = (batch.total > 0).then_some(batch.total);
    let detail = line(label, all, total, elapsed);
    let mut text = status_text("download", &batch.version, percent, detail.trim());
    // The numbers, for the app to show in its own words.
    let rate = done as f64 / elapsed.as_secs_f64().max(0.001);
    text.push_str(&format!(
        "bytes={all}\ntotal={}\nrate={}\n",
        batch.total, rate as u64
    ));
    if !batch.item.is_empty() {
        text.push_str(&format!("item={}\n", batch.item));
    }
    write_status(&file, &text);
}

/// A file finished: its bytes count as done.
fn status_file_done(size: u64) {
    let mut batch = BATCH.lock().unwrap_or_else(|e| e.into_inner());
    batch.done += size;
}

/// Replace the status file (never half-written: the app may read it at any
/// time).
fn write_status(file: &Path, text: &str) {
    let tmp = file.with_extension("new");
    if fs::write(&tmp, text).is_ok() {
        let _ = fs::rename(&tmp, file);
    }
}

/// Download `url` into `to` with curl (`args`: its options, without the
/// output and the URL), drawing a progress line for `label`; `total` is the
/// size, if known.
pub fn curl_with_progress(
    args: &[&str],
    url: &str,
    to: &Path,
    label: &str,
    total: Option<u64>,
) -> Result<()> {
    let to_s = to.to_str().ok_or_else(|| err("non-UTF-8 path"))?;
    let mut cmd = Command::new("curl");
    cmd.args(args).args(["--output", to_s, url]);
    watch(
        cmd,
        || fs::metadata(to).map(|m| m.len()).unwrap_or(0),
        label,
        total,
    )
}

/// Run `cmd` (curl, downloading), drawing a progress line for `label`
/// while it runs: `measure` says how many bytes arrived so far, `total` is
/// how many are expected, if known.
pub fn watch(
    mut cmd: Command,
    measure: impl Fn() -> u64,
    label: &str,
    total: Option<u64>,
) -> Result<()> {
    let program = cmd.get_program().to_string_lossy().into_owned();
    let mut child = cmd
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| err(format!("cannot run {program}: {e}")))?;
    let start = Instant::now();
    let terminal = std::io::stderr().is_terminal();
    let mut ticks = 0u32;
    let status = loop {
        if let Some(status) = child
            .try_wait()
            .map_err(|e| err(format!("{program}: {e}")))?
        {
            break status;
        }
        let done = measure();
        if terminal {
            draw(label, done, total, start.elapsed());
        }
        // The status file: once a second is enough.
        if ticks.is_multiple_of(4) {
            status_download(label, done, start.elapsed());
        }
        ticks += 1;
        std::thread::sleep(Duration::from_millis(250));
    };
    let done = measure();
    if status.success() {
        status_file_done(done);
        status_download(label, 0, start.elapsed());
        if terminal {
            finish(label, done, start.elapsed());
        }
        Ok(())
    } else {
        if terminal {
            clear();
        }
        let mut stderr = String::new();
        if let Some(mut pipe) = child.stderr.take() {
            let _ = pipe.read_to_string(&mut stderr);
        }
        Err(err(format!("{program} failed: {}", stderr.trim())))
    }
}

/// One progress line, drawn over the previous one.
fn draw(label: &str, done: u64, total: Option<u64>, elapsed: Duration) {
    eprint!("\r\x1b[2K{}", line(label, done, total, elapsed));
    let _ = std::io::stderr().flush();
}

/// The last line: how much, in how long.
fn finish(label: &str, done: u64, elapsed: Duration) {
    eprintln!(
        "\r\x1b[2K  {:<44}  {:>7.1} MB  done in {}",
        short(label),
        done as f64 / MB,
        clock(elapsed.as_secs())
    );
}

fn clear() {
    eprint!("\r\x1b[2K");
}

/// The text of a progress line (without the terminal codes).
pub fn line(label: &str, done: u64, total: Option<u64>, elapsed: Duration) -> String {
    let secs = elapsed.as_secs_f64().max(0.001);
    let speed = done as f64 / secs; // bytes per second
    let mut text = format!("  {:<44}  {:>7.1}", short(label), done as f64 / MB);
    match total {
        Some(total) if total > 0 => {
            let pct = (done.min(total) * 100 / total) as u32;
            text.push_str(&format!(" / {:.1} MB  {pct:>3}%", total as f64 / MB));
            text.push_str(&format!("  {:>5.1} MB/s", speed / MB));
            if speed > 0.0 && done > 0 {
                let left = (total.saturating_sub(done)) as f64 / speed;
                text.push_str(&format!("  {} left", clock(left as u64)));
            }
        }
        _ => text.push_str(&format!(" MB  {:>5.1} MB/s", speed / MB)),
    }
    text
}

/// A file name that fits the line: long ones keep their start and end.
fn short(label: &str) -> String {
    let chars: Vec<char> = label.chars().collect();
    if chars.len() <= 44 {
        return label.to_string();
    }
    let head: String = chars[..30].iter().collect();
    let tail: String = chars[chars.len() - 13..].iter().collect();
    format!("{head}…{tail}")
}

/// Seconds as m:ss (or h:mm:ss).
fn clock(secs: u64) -> String {
    if secs >= 3600 {
        format!("{}:{:02}:{:02}", secs / 3600, secs / 60 % 60, secs % 60)
    } else {
        format!("{}:{:02}", secs / 60, secs % 60)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines() {
        let mb = 1024 * 1024;
        let l = line(
            "xeeonos_26.11.3.efi",
            50 * mb,
            Some(100 * mb),
            Duration::from_secs(10),
        );
        assert!(l.contains("50.0 / 100.0 MB"), "{l}");
        assert!(l.contains(" 50%"), "{l}");
        assert!(l.contains("5.0 MB/s"), "{l}");
        assert!(l.contains("0:10 left"), "{l}");
        // Size not known: no percentage.
        let l = line("SHA256SUMS", 2 * mb, None, Duration::from_secs(1));
        assert!(l.contains("2.0 MB") && !l.contains('%'), "{l}");
        assert_eq!(clock(3725), "1:02:05");
        assert_eq!(clock(65), "1:05");
        let long = "xeeonos_26.11-testing.200.usr-x86-64.0123456789abcdef0123456789abcdef.raw.zst";
        let s = short(long);
        assert_eq!(s.chars().count(), 44);
        assert!(s.starts_with("xeeonos_26.11-testing.200.usr") && s.ends_with("bcdef.raw.zst"));
    }

    #[test]
    fn status_lines() {
        assert_eq!(
            status_text("download", "26.12.2", Some(48), "a\nb"),
            "phase=download\nversion=26.12.2\npercent=48\ndetail=a b\n"
        );
        assert_eq!(
            status_text("install", "26.12.2", None, ""),
            "phase=install\nversion=26.12.2\ndetail=\n"
        );
    }
}
