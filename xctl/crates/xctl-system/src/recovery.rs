//! `xctl recovery`: the Recovery menu.
//!
//! Every version in the boot menu has a second entry, "Recovery" (a UKI
//! profile, see mkosi.conf.d/system/recovery.profile). It starts the same
//! kernel and /usr, but instead of the normal system it opens this menu
//! (xeeonos-recovery.service, on the first console).
//!
//! On the normal, running system `xctl recovery` only offers to restart into
//! Recovery: repairing a system while it runs is not safe.
//!
//! The menu can also be driven without a keyboard, one action at a time:
//! `xctl recovery <action> [--yes]` (used by the tests and by the graphical
//! Recovery, which asks its questions itself). `xctl recovery --info`: what
//! the graphical Recovery shows, as JSON (versions, snapshots, encryption,
//! administrators).
//!
//! Like on a Mac, Recovery first asks for the password of an administrator
//! (a member of `wheel`, or root when it has a password): otherwise anyone
//! at the keyboard could erase everything. When there is none (right after
//! installing, before the first-boot setup), Recovery is open.
//! `xctl recovery --unlock <user>` checks a password given on standard
//! input (the graphical Recovery asks it itself).

use std::process::Command;
use xctl_core::i18n::tr;

use serde_json::{Value, json};

use crate::boot;
use crate::ui;
use crate::update;
use crate::util::{Result, err, need_root, output, run};

/// The menu: (action name, description).
const ACTIONS: &[(&str, &str)] = &[
    (
        "reinstall",
        "Reinstall XeeonOS (keeps users, files and settings)",
    ),
    ("rollback", "Go back to the previous version"),
    (
        "restore",
        "Restore data (settings and files) from a snapshot",
    ),
    ("network", "Network settings (Wi-Fi, wired, ...)"),
    ("encryption", "Disk password (turn on or off)"),
    ("shell", "Shell (needs an administrator's password)"),
    (
        "install",
        "Install XeeonOS on a disk (another disk, or this one again)",
    ),
    ("erase", "Erase everything and start again from the setup"),
    ("reboot", "Restart"),
];

/// The word to type to confirm "erase".
const ERASE_WORD: &str = "ERASE";

pub fn run_recovery(args: &[String]) -> Result<()> {
    let mut action = None;
    let mut yes = false;
    let mut args_iter = args.iter();
    while let Some(arg) = args_iter.next() {
        match arg.as_str() {
            "--yes" => yes = true,
            "--info" => {
                println!("{}", info());
                return Ok(());
            }
            "--unlock" => {
                need_root("recovery --unlock")?;
                let user = args_iter
                    .next()
                    .ok_or_else(|| err("--unlock needs the name of an administrator"))?;
                let mut password = String::new();
                std::io::stdin().read_line(&mut password)?;
                let password = password.trim_end_matches(['\n', '\r']);
                return if check_password(user, password) {
                    println!("Unlocked by {user}.");
                    Ok(())
                } else {
                    Err(err("wrong password, or not an administrator"))
                };
            }
            a if action.is_none() && ACTIONS.iter().any(|(name, _)| *name == a) => {
                action = Some(a.to_string())
            }
            other => return Err(err(format!("unknown option for recovery: {other}"))),
        }
    }
    need_root("recovery")?;

    if !boot::in_recovery() {
        if action.is_some() {
            return Err(err(
                "this works only in Recovery; run `sudo xctl recovery` to restart into it",
            ));
        }
        return restart_into_recovery(yes);
    }

    match action {
        Some(a) => perform(&a, yes, None),
        None => menu(),
    }
}

/// On the running system: offer to start Recovery at the next boot only.
fn restart_into_recovery(yes: bool) -> Result<()> {
    if !yes && !ui::interactive() {
        return Err(err(
            "no terminal to ask \"Restart into Recovery now?\" on (give --yes)",
        ));
    }
    if !yes
        && !ui::yes_no(
            &tr("Recovery"),
            &tr(
                "Restart into Recovery now?\n\nRecovery can reinstall XeeonOS, go back to the \
             previous version, change the network settings, open a shell or erase \
             everything.",
            ),
            true,
        )?
    {
        println!("Nothing changed.");
        return Ok(());
    }
    let list = output("bootctl", &["list", "--json=short"])?;
    let id = recovery_entry(&list, &loader_entries())?;
    // One-shot: only the next boot starts Recovery; the one after is normal.
    run("bootctl", &["set-oneshot", &id])?;
    println!("Restarting into Recovery ({id})...");
    reboot()
}

/// The boot menu entry of Recovery for the running version. The running
/// entry is "selected" in `bootctl list --json=short`; its Recovery entry is
/// the second profile of the same kernel image, which systemd-boot names
/// after the profile's ID: `<id>@recovery` (`ID=recovery` in
/// recovery.profile; `<id>@1` for a profile without an ID). systemd-boot's own list of entries (`loader`, from the
/// LoaderEntries EFI variable) is checked first: `bootctl set-oneshot` takes
/// systemd-boot's names.
fn recovery_entry(json: &str, loader: &[String]) -> Result<String> {
    let entries: Value =
        serde_json::from_str(json).map_err(|e| err(format!("cannot read the boot menu: {e}")))?;
    let entries = entries.as_array().cloned().unwrap_or_default();
    let selected = entries
        .iter()
        .find(|e| e["isSelected"].as_bool() == Some(true))
        .and_then(|e| e["id"].as_str())
        .ok_or_else(|| err("cannot find the running version in the boot menu"))?;
    let base = selected.split('@').next().unwrap_or(selected);
    let wanted = [format!("{base}@recovery"), format!("{base}@1")];
    let ids: Vec<String> = loader
        .iter()
        .cloned()
        .chain(
            entries
                .iter()
                .filter_map(|e| e["id"].as_str().map(str::to_string)),
        )
        .collect();
    ids.iter()
        .find(|id| wanted.contains(id))
        .cloned()
        .ok_or_else(|| {
            err(format!(
                "the boot menu has no Recovery entry for {base} (entries: {})",
                ids.join(", ")
            ))
        })
}

/// systemd-boot's names of the boot menu entries, from the LoaderEntries
/// EFI variable: 4 bytes of attributes, then UTF-16 names ending in NUL.
fn loader_entries() -> Vec<String> {
    let path = "/sys/firmware/efi/efivars/LoaderEntries-4a67b082-0a4c-41cf-b6c7-440b29bb8c4f";
    let Ok(data) = std::fs::read(path) else {
        return Vec::new();
    };
    parse_loader_entries(&data)
}

fn parse_loader_entries(data: &[u8]) -> Vec<String> {
    let units: Vec<u16> = data
        .get(4..)
        .unwrap_or_default()
        .as_chunks::<2>()
        .0
        .iter()
        .map(|c| u16::from_le_bytes(*c))
        .collect();
    units
        .split(|u| *u == 0)
        .filter(|s| !s.is_empty())
        .map(String::from_utf16_lossy)
        .collect()
}

/// The interactive menu, shown on the console in Recovery.
fn menu() -> Result<()> {
    let unlocked = unlock()?;
    let items: Vec<(String, String)> = ACTIONS
        .iter()
        .map(|(name, text)| (name.to_string(), text.to_string()))
        .collect();
    let mut last: Option<String> = None;
    loop {
        let chosen = ui::menu(
            &tr("Recovery"),
            &tr("What do you want to do?"),
            &items,
            last.as_deref(),
        )?;
        // "Back" has nowhere to go: the menu is the whole of Recovery.
        let Some(name) = chosen else { continue };
        if let Err(e) = perform(&name, false, unlocked.as_deref()) {
            ui::message(
                &tr("Recovery"),
                &tr("It did not work:\n\n{error}").replace("{error}", &e.to_string()),
            )?;
        }
        last = Some(name);
    }
}

/// Before the menu: the password of an administrator, asked until it is
/// right (or the computer restarts). Who unlocked it, or None when there is
/// no administrator (Recovery is open).
fn unlock() -> Result<Option<String>> {
    let accounts = unlock_accounts();
    if accounts.is_empty() {
        return Ok(None);
    }
    let mut items: Vec<(String, String)> =
        accounts.iter().map(|a| (a.clone(), a.clone())).collect();
    items.push(("-restart".into(), tr("Restart the computer")));
    let mut last: Option<String> = None;
    loop {
        let text = "Recovery needs the password of an administrator of this computer. \
                    Who are you?";
        let user = if accounts.len() == 1 {
            accounts[0].clone()
        } else {
            match ui::menu(&tr("Recovery"), text, &items, last.as_deref())? {
                Some(u) if u == "-restart" => {
                    reboot()?;
                    continue;
                }
                Some(u) => u,
                None => continue,
            }
        };
        last = Some(user.clone());
        let Some(password) = ui::password(
            &tr("Recovery"),
            &tr("The password of {user}, an administrator of this computer:")
                .replace("{user}", &user.to_string()),
        )?
        else {
            if accounts.len() == 1
                && ui::yes_no(&tr("Recovery"), &tr("Restart the computer?"), true)?
            {
                reboot()?;
            }
            continue;
        };
        if check_password(&user, &password) {
            return Ok(Some(user));
        }
        ui::message(&tr("Recovery"), &tr("Wrong password. Try again."))?;
    }
}

fn perform(action: &str, yes: bool, unlocked: Option<&str>) -> Result<()> {
    match action {
        "reinstall" => reinstall(yes),
        "rollback" => {
            // The menu already asked which action; --yes skips the question.
            let args = if yes {
                vec!["--yes".to_string()]
            } else {
                Vec::new()
            };
            boot::rollback(&args)?;
            offer_reboot(yes)
        }
        "restore" => crate::snapshots::screen(),
        "network" => crate::network::screen().map(|_| ()),
        "shell" => shell(unlocked),
        "encryption" => crate::encryption::screen(),
        "erase" => erase(yes),
        "install" => crate::install::run_install(&[]),
        "reboot" => reboot(),
        _ => Err(err(format!("unknown action: {action}"))),
    }
}

/// Download and install the newest version of the channel. /usr is sealed
/// (dm-verity), so a version that starts is known to be intact: reinstalling
/// means installing the newest one, next to the running one.
fn reinstall(yes: bool) -> Result<()> {
    if !yes
        && !ui::yes_no(
            &tr("Reinstall XeeonOS"),
            &tr(
                "The system files of this version are sealed and intact.\n\nDownload the \
             newest version of XeeonOS and install it? Users, files and settings stay. \
             This needs the network.",
            ),
            false,
        )?
    {
        return Ok(());
    }
    update::run(&[])?;
    offer_reboot(yes)
}

/// A shell, for an administrator: the one who unlocked Recovery (no
/// password again), or else the password of a user in the `wheel` group is
/// asked by `su` itself, run without root rights so that it cannot skip it.
fn shell(unlocked: Option<&str>) -> Result<()> {
    if let Some(user) = unlocked {
        let _ = Command::new("clear").status();
        println!("Type `sudo -i` for root rights, `exit` to go back to the menu.");
        return run("su", &["--login", user]);
    }
    let Some(user) = ui::input(
        &tr("Shell"),
        &tr("The name of an administrator (you will be asked for the password):"),
        "",
    )?
    else {
        return Ok(());
    };
    let groups = output("id", &["-nG", &user]).map_err(|_| err(format!("no user '{user}'")))?;
    if !groups.split_whitespace().any(|g| g == "wheel") {
        return Err(err(format!("{user} is not an administrator")));
    }
    let _ = Command::new("clear").status();
    println!("Type `sudo -i` for root rights, `exit` to go back to the menu.");
    run(
        "setpriv",
        &[
            "--reuid=nobody",
            "--regid=nobody",
            "--clear-groups",
            "su",
            "--login",
            &user,
        ],
    )
}

/// Erase the data partition (users, settings, files) at the next boot. The
/// request is an EFI variable read by systemd at boot; /usr is not touched.
fn erase(yes: bool) -> Result<()> {
    if !yes {
        let answer = ui::input(
            &tr("Erase everything"),
            &tr(
                "This erases all users, settings and files on this computer. The \
                 computer then starts again with the first-boot setup.\n\nType \
                 {word} to confirm:",
            )
            .replace("{word}", ERASE_WORD),
            "",
        )?;
        if answer.as_deref() != Some(ERASE_WORD) {
            ui::message(&tr("Erase everything"), &tr("Nothing changed."))?;
            return Ok(());
        }
    }
    run("/usr/lib/systemd/systemd-factory-reset", &["request"])?;
    ui::working(
        &tr("Erase everything"),
        &tr("All data will be erased at the restart."),
    );
    reboot()
}

/// What the graphical Recovery shows.
fn info() -> Value {
    let current = crate::version::running().unwrap_or_default();
    let entries = boot::entries(&boot::esp()).unwrap_or_default();
    let previous = boot::previous(&entries, &current)
        .filter(|e| boot::has_usr(&e.version))
        .map(|e| e.version.clone());
    let data = crate::encryption::data_partition().ok();
    let password = data
        .as_deref()
        .and_then(|d| crate::encryption::password_set(d).ok());
    let tpm = data
        .as_deref()
        .and_then(|d| crate::encryption::tpm_set(d).ok());
    json!({
        "recovery": boot::in_recovery(),
        "version": current,
        "previous": previous,
        "snapshots": crate::snapshots::list().unwrap_or_default(),
        "encryption": {"password": password, "tpm": tpm, "tpm_possible": crate::encryption::tpm_possible()},
        "administrators": administrators(),
        // Who can unlock Recovery: when nobody, it is open.
        "unlock": unlock_accounts(),
        "actions": ACTIONS.iter().map(|(name, text)| json!({"name": name, "text": text})).collect::<Vec<_>>(),
    })
}

/// The members of `wheel`: who may open the shell.
fn administrators() -> Vec<String> {
    let text = std::fs::read_to_string("/etc/group").unwrap_or_default();
    text.lines()
        .find(|l| l.starts_with("wheel:"))
        .and_then(|l| l.rsplit(':').next())
        .map(|m| {
            m.split(',')
                .filter(|u| !u.is_empty())
                .map(String::from)
                .collect()
        })
        .unwrap_or_default()
}

/// Who can unlock Recovery: the administrators (members of `wheel`) and
/// root, when they have a password that can be typed (not locked, not
/// empty).
fn unlock_accounts() -> Vec<String> {
    let shadow = std::fs::read_to_string("/etc/shadow").unwrap_or_default();
    let mut list: Vec<String> = administrators()
        .into_iter()
        .filter(|u| password_hash(&shadow, u).is_some())
        .collect();
    if password_hash(&shadow, "root").is_some() {
        list.push("root".into());
    }
    list
}

/// The password hash of `user` in /etc/shadow, if it has a usable one
/// ("!", "*" and empty mean locked or none).
fn password_hash(shadow: &str, user: &str) -> Option<String> {
    shadow
        .lines()
        .filter_map(|l| l.split_once(':'))
        .find(|(name, _)| *name == user)
        .and_then(|(_, rest)| rest.split(':').next())
        .filter(|h| h.starts_with('$'))
        .map(String::from)
}

#[link(name = "crypt")]
unsafe extern "C" {
    /// libxcrypt (part of the system, used by passwd and PAM): the hash of
    /// `phrase` with the method and salt of `setting`.
    fn crypt(
        phrase: *const std::ffi::c_char,
        setting: *const std::ffi::c_char,
    ) -> *mut std::ffi::c_char;
}

/// Is `password` the password of `user`, who may unlock Recovery? A wrong
/// one takes two seconds, so that guessing is slow.
fn check_password(user: &str, password: &str) -> bool {
    let ok = unlock_accounts().iter().any(|a| a == user)
        && std::fs::read_to_string("/etc/shadow")
            .ok()
            .and_then(|shadow| password_hash(&shadow, user))
            .is_some_and(|hash| hash_matches(password, &hash));
    if !ok {
        std::thread::sleep(std::time::Duration::from_secs(2));
    }
    ok
}

fn hash_matches(password: &str, hash: &str) -> bool {
    let (Ok(phrase), Ok(setting)) = (
        std::ffi::CString::new(password),
        std::ffi::CString::new(hash),
    ) else {
        return false;
    };
    // SAFETY: both are NUL-terminated strings that live across the call;
    // crypt returns NULL or a NUL-terminated string in its own static
    // buffer, read before any other call (xctl runs it from one thread).
    let out = unsafe { crypt(phrase.as_ptr(), setting.as_ptr()) };
    if out.is_null() {
        return false;
    }
    // SAFETY: see above.
    let out = unsafe { std::ffi::CStr::from_ptr(out) };
    out.to_bytes() == hash.as_bytes()
}

fn offer_reboot(yes: bool) -> Result<()> {
    if yes {
        return Ok(());
    }
    if ui::yes_no(
        &tr("Restart"),
        &tr("Done. Restart now to start the new version?"),
        false,
    )? {
        reboot()
    } else {
        Ok(())
    }
}

fn reboot() -> Result<()> {
    // `Command::status` waits; systemd stops this program while restarting.
    let _ = Command::new("systemctl").arg("reboot").status();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_recovery_entry() {
        let json = r#"[
            {"id":"xeeonos_1.0.1.efi","isSelected":false},
            {"id":"xeeonos_1.0.1.efi@recovery","isSelected":false},
            {"id":"xeeonos_1.0.2.efi","isSelected":true},
            {"id":"xeeonos_1.0.2.efi@recovery","isSelected":false}
        ]"#;
        assert_eq!(
            recovery_entry(json, &[]).unwrap(),
            "xeeonos_1.0.2.efi@recovery"
        );
        assert!(recovery_entry("[]", &[]).is_err());
        // Only systemd-boot knows the Recovery entry.
        let json = r#"[{"id":"xeeonos_1.0.2.efi","isSelected":true}]"#;
        let loader = vec![
            "xeeonos_1.0.2.efi".to_string(),
            "xeeonos_1.0.2.efi@recovery".to_string(),
        ];
        assert_eq!(
            recovery_entry(json, &loader).unwrap(),
            "xeeonos_1.0.2.efi@recovery"
        );
    }

    #[test]
    fn shadow_hashes() {
        let shadow =
            "root:!*:20000::::::\nada:$y$j9T$abc$def:20000:0:99999:7:::\nbob::20000::::::\n";
        assert_eq!(password_hash(shadow, "root"), None);
        assert_eq!(
            password_hash(shadow, "ada").as_deref(),
            Some("$y$j9T$abc$def")
        );
        assert_eq!(password_hash(shadow, "bob"), None);
        assert_eq!(password_hash(shadow, "carl"), None);
    }

    #[test]
    fn crypt_checks() {
        // SHA-512 crypt of "secret" with salt "saltsalt".
        let hash = "$6$saltsalt$TVLlQcbpFVof5W3Yz4DTP6gRstiNuHwwTt6GLc1E5n0U0aDehy0S5knV8wiOQSpT0Y77vwPZN.Pq.H91p5hVO1";
        assert!(hash_matches("secret", hash));
        assert!(!hash_matches("Secret", hash));
        assert!(!hash_matches("secret", "!"));
    }

    #[test]
    fn loader_variable() {
        let mut data = vec![7, 0, 0, 0];
        for name in ["a.efi", "a.efi@recovery"] {
            for u in name.encode_utf16().chain([0]) {
                data.extend(u.to_le_bytes());
            }
        }
        assert_eq!(parse_loader_entries(&data), vec!["a.efi", "a.efi@recovery"]);
    }
}
