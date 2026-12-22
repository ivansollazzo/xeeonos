//! `xctl setup`: the first-boot setup. Runs once, before the login prompt
//! (xeeonos-setup.service), and again after a factory reset.
//!
//! It asks for the language, keyboard, time zone and computer name, creates
//! the first user, and keeps the root account locked (as on macOS: an
//! administrator uses sudo). Everything it writes lives in /etc and /home on
//! the data partition: the sealed /usr is never touched.
//!
//! If the disk password was chosen in the installer, the setup asks for it
//! at the end (the account password is offered) and shows the recovery key.
//!
//! The language and keyboard chosen in the installer (written next to the
//! kernels, install::LOCALE_FILE) are used without asking; they are asked
//! only when the installer did not pass them (the disk image, a scripted
//! installation).
//!
//! Unattended setup: the answers can be given as a file of `key=value` lines
//! (keys: language, keyboard, timezone, hostname, user, fullname, password,
//! admin, encrypt, disk_password, tpm, apps), passed as the system credential
//! `xeeonos.setup`, or with `--answers <file>` (the graphical setup, which
//! asks the questions itself). `--key-file <file>`: the recovery key is
//! written there instead of shown (the graphical setup shows it).
//! `--info`: what the setup would ask, as JSON, for the graphical setup.

use std::collections::HashMap;
use std::fs;
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};
use xctl_core::i18n::tr;

use serde_json::json;

use crate::ui;
use crate::util::{Result, err, need_root, run};

/// Marks the setup as done; the service does not start again while it exists.
const DONE: &str = "/var/lib/xeeonos/setup-done";
/// Written by the installer when the disk password was chosen there, in the
/// boot partition (the data partition does not exist yet at that time).
pub const ENCRYPT_FLAG: &str = "EFI/xeeonos/encrypt";

/// Languages offered in the menu: (locale, name, keyboard, time zone).
/// Any other language can be typed as a locale name (e.g. nl_NL.UTF-8):
/// all of them are in the image.
const LANGUAGES: &[(&str, &str, &str, &str)] = &[
    ("it_IT.UTF-8", "Italiano", "it", "Europe/Rome"),
    ("en_US.UTF-8", "English (US)", "us", "America/New_York"),
    ("en_GB.UTF-8", "English (UK)", "uk", "Europe/London"),
    ("de_DE.UTF-8", "Deutsch", "de", "Europe/Berlin"),
    ("fr_FR.UTF-8", "Français", "fr", "Europe/Paris"),
    ("es_ES.UTF-8", "Español", "es", "Europe/Madrid"),
    (
        "pt_BR.UTF-8",
        "Português (Brasil)",
        "br-abnt2",
        "America/Sao_Paulo",
    ),
];

/// The answers to the setup questions.
#[derive(Debug)]
struct Answers {
    language: String,
    keyboard: String,
    timezone: String,
    hostname: String,
    user: String,
    fullname: String,
    password: String,
    admin: bool,
    /// Turn the disk password on, with this password.
    disk_password: Option<String>,
    /// Let the TPM open the disk too (with Secure Boot on).
    tpm: bool,
    /// Install the desktop's default applications from Flathub.
    apps: bool,
}

pub fn run_setup(args: &[String]) -> Result<()> {
    let mut answers_file = None;
    let mut key_file = None;
    let mut it = args.iter();
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "--answers" => answers_file = it.next().cloned(),
            "--key-file" => key_file = it.next().cloned(),
            "--info" => {
                println!("{}", info());
                return Ok(());
            }
            other => return Err(err(format!("unknown option for setup: {other}"))),
        }
    }
    // Only once: at the first boot (and again after a factory reset, which
    // erases /var and with it the marker). Never on a system already set up.
    if Path::new(DONE).exists() {
        return Err(err(
            "this computer is already set up; the setup only runs at the first start \
             (or after erasing everything from Recovery)",
        ));
    }
    need_root("setup")?;

    // systemd puts imported credentials in $CREDENTIALS_DIRECTORY.
    let credential = std::env::var("CREDENTIALS_DIRECTORY")
        .ok()
        .map(|dir| Path::new(&dir).join("xeeonos.setup"))
        .filter(|f| f.exists());
    let answers = match answers_file.map(std::path::PathBuf::from).or(credential) {
        Some(file) => {
            println!("XeeonOS setup: using the answers in {}", file.display());
            from_credential(&fs::read_to_string(file)?)?
        }
        None => ask_all()?,
    };
    apply(&answers)?;
    if let Some(pw) = &answers.disk_password {
        let key = crate::encryption::turn_on(pw, false)?;
        match &key_file {
            Some(f) => write_secret(Path::new(f), &key)?,
            None => crate::encryption::show_recovery_key(&key)?,
        }
        if answers.tpm {
            // Not a reason to stop: the password works, the TPM can be
            // turned on later (xctl encryption tpm on).
            if let Err(e) = crate::encryption::tpm_on(pw) {
                eprintln!("XeeonOS setup: the TPM was not turned on: {e}");
            }
        }
    }
    let _ = fs::remove_file(crate::boot::esp().join(ENCRYPT_FLAG));

    fs::create_dir_all(Path::new(DONE).parent().unwrap_or(Path::new("/")))?;
    fs::write(DONE, "")?;
    println!("XeeonOS setup: done. Welcome, {}!", answers.user);
    Ok(())
}

/// Parse `key=value` lines into answers, checking every value.
fn from_credential(text: &str) -> Result<Answers> {
    let map: HashMap<&str, &str> = text
        .lines()
        .filter_map(|l| l.split_once('='))
        .map(|(k, v)| (k.trim(), v.trim()))
        .collect();
    let get = |key: &str| -> Result<String> {
        map.get(key)
            .map(|v| v.to_string())
            .ok_or_else(|| err(format!("xeeonos.setup: missing {key}=")))
    };
    let (from_installer, keyboard_from_installer) = installer_locale();
    let language = match map.get("language") {
        Some(l) => l.to_string(),
        None => from_installer.ok_or_else(|| err("xeeonos.setup: missing language="))?,
    };
    let defaults = defaults_for(&language);
    let keyboard = keyboard_from_installer.unwrap_or(defaults.0);
    let answers = Answers {
        keyboard: map.get("keyboard").map_or(keyboard, |v| v.to_string()),
        timezone: map.get("timezone").map_or(defaults.1, |v| v.to_string()),
        hostname: map
            .get("hostname")
            .map_or("xeeonos".into(), |v| v.to_string()),
        user: get("user")?,
        fullname: map.get("fullname").map_or(String::new(), |v| v.to_string()),
        password: get("password")?,
        admin: map.get("admin").is_none_or(|v| *v == "yes"),
        disk_password: match map.get("encrypt") {
            Some(&"yes") => Some(
                map.get("disk_password")
                    .map_or_else(|| get("password"), |v| Ok(v.to_string()))?,
            ),
            _ => None,
        },
        tpm: map.get("tpm").is_some_and(|v| *v == "yes"),
        apps: map.get("apps").is_none_or(|v| *v == "yes"),
        language,
    };
    check_language(&answers.language)?;
    check_keyboard(&answers.keyboard)?;
    check_timezone(&answers.timezone)?;
    check_hostname(&answers.hostname)?;
    check_user(&answers.user)?;
    Ok(answers)
}

/// Keyboard layouts offered in the menu (console keymap names); any other
/// can be typed.
const KEYBOARDS: &[(&str, &str)] = &[
    ("it", "Italiano"),
    ("us", "English (US)"),
    ("uk", "English (UK)"),
    ("de", "Deutsch"),
    ("de_CH-latin1", "Deutsch (Schweiz)"),
    ("fr", "Français"),
    ("fr_CH", "Français (Suisse)"),
    ("es", "Español"),
    ("br-abnt2", "Português (Brasil)"),
    ("pt-latin1", "Português"),
];

/// The setup as dialog windows, one step at a time; "Back" goes to the
/// previous step. Language, keyboard and time zone take effect as soon as
/// they are chosen (the keyboard can be used right away with the new
/// layout); the account is created only at the end.
/// The installer's first windows: the language and the keyboard (applied at
/// once), written for the installed system so that its setup does not ask
/// them again. `None`: the person went back from the first window.
pub fn ask_installer_locale() -> Result<Option<(String, String)>> {
    let mut a = Answers {
        language: "en_US.UTF-8".into(),
        keyboard: "us".into(),
        timezone: "UTC".into(),
        hostname: String::new(),
        user: String::new(),
        fullname: String::new(),
        password: String::new(),
        admin: true,
        disk_password: None,
        tpm: false,
        apps: false,
    };
    loop {
        if !ask_language(&mut a)? {
            return Ok(None);
        }
        if ask_keyboard(&mut a)? {
            return Ok(Some((a.language, a.keyboard)));
        }
    }
}

fn ask_all() -> Result<Answers> {
    let mut a = Answers {
        language: "en_US.UTF-8".into(),
        keyboard: "us".into(),
        timezone: "UTC".into(),
        hostname: "xeeonos".into(),
        user: String::new(),
        fullname: String::new(),
        password: String::new(),
        admin: true,
        disk_password: None,
        tpm: false,
        apps: true,
    };
    // Chosen in the installer: not asked again (they can be changed in the
    // settings later).
    let (language, keyboard) = installer_locale();
    let from_installer = language.is_some();
    if let Some(l) = language {
        let (k, z) = defaults_for(&l);
        a.keyboard = k;
        a.timezone = z;
        a.language = l;
        apply_language(&a.language)?;
    }
    if let Some(k) = keyboard {
        a.keyboard = k;
    }
    if from_installer {
        apply_keyboard(&a.keyboard)?;
    }
    let encrypt = crate::boot::esp().join(ENCRYPT_FLAG).exists();
    let apps = !crate::apps::defaults().is_empty();
    let mut step: usize = 0;
    // Going back: a step that is skipped passes the user on backwards too.
    let mut back = false;
    loop {
        let forward = match step {
            // (Back from the first real step: on to it again.)
            0 | 1 if from_installer => !back || step == 0,
            0 => ask_language(&mut a)?,
            1 => ask_keyboard(&mut a)?,
            2 => ask_timezone(&mut a)?,
            3 => crate::network::screen()?,
            4 if apps => ask_apps(&mut a)?,
            4 => !back,
            5 => ask_hostname(&mut a)?,
            6 => ask_account(&mut a)?,
            7 if encrypt => ask_disk_password(&mut a)?,
            _ => return Ok(a),
        };
        back = !forward;
        if forward {
            step += 1;
        } else {
            step = step.saturating_sub(1);
        }
    }
}

fn ask_language(a: &mut Answers) -> Result<bool> {
    let mut items: Vec<(String, String)> = LANGUAGES
        .iter()
        .map(|l| (l.0.to_string(), l.1.to_string()))
        .collect();
    items.push(("other".into(), tr("Other...")));
    let Some(mut choice) = ui::menu(
        &tr("Welcome to XeeonOS"),
        &tr("Choose your language:"),
        &items,
        Some(&a.language),
    )?
    else {
        // The first step: there is nothing to go back to.
        return Ok(false);
    };
    if choice == "other" {
        let Some(typed) = ui::input(&tr("Language"), &tr("A language, e.g. nl_NL.UTF-8:"), "")?
        else {
            return Ok(false);
        };
        choice = typed;
    }
    if let Err(e) = check_language(&choice) {
        ui::message(&tr("Language"), &e.to_string())?;
        return Ok(false);
    }
    if choice != a.language {
        let (keyboard, timezone) = defaults_for(&choice);
        a.keyboard = keyboard;
        a.timezone = timezone;
    }
    a.language = choice;
    apply_language(&a.language)?;
    Ok(true)
}

fn ask_keyboard(a: &mut Answers) -> Result<bool> {
    let mut items: Vec<(String, String)> = KEYBOARDS
        .iter()
        .map(|k| (k.0.to_string(), format!("{} ({})", k.1, k.0)))
        .collect();
    if !KEYBOARDS.iter().any(|k| k.0 == a.keyboard) {
        items.insert(0, (a.keyboard.clone(), a.keyboard.clone()));
    }
    items.push(("other".into(), tr("Other...")));
    let Some(mut choice) = ui::menu(
        &tr("Keyboard"),
        &tr("Choose the keyboard layout. It works as soon as you choose it."),
        &items,
        Some(&a.keyboard),
    )?
    else {
        return Ok(false);
    };
    if choice == "other" {
        let Some(typed) = ui::input(
            &tr("Keyboard"),
            &tr("A keyboard layout, e.g. sv-latin1:"),
            "",
        )?
        else {
            return ask_keyboard(a);
        };
        choice = typed;
    }
    if let Err(e) = check_keyboard(&choice) {
        ui::message(&tr("Keyboard"), &e.to_string())?;
        // Ask again: stay on this step.
        return ask_keyboard(a);
    }
    a.keyboard = choice;
    apply_keyboard(&a.keyboard)?;
    Ok(true)
}

fn ask_timezone(a: &mut Answers) -> Result<bool> {
    let zones = timezones();
    loop {
        let current_region = a.timezone.split('/').next().unwrap_or("").to_string();
        let mut regions: Vec<String> = zones
            .iter()
            .map(|z| z.split('/').next().unwrap_or(z).to_string())
            .collect();
        regions.dedup();
        regions.push("UTC".into());
        let items: Vec<(String, String)> = regions.iter().map(|r| (r.clone(), r.clone())).collect();
        let Some(region) = ui::menu(
            &tr("Time zone"),
            &tr("Now: {timezone}. Choose the region:")
                .replace("{timezone}", &a.timezone.to_string()),
            &items,
            Some(&current_region),
        )?
        else {
            return Ok(false);
        };
        let chosen = if region == "UTC" {
            "UTC".to_string()
        } else {
            let items: Vec<(String, String)> = zones
                .iter()
                .filter(|z| z.starts_with(&format!("{region}/")))
                .map(|z| (z.clone(), z[region.len() + 1..].replace('_', " ")))
                .collect();
            match ui::menu(
                &tr("Time zone"),
                &tr("Choose the city:"),
                &items,
                Some(&a.timezone),
            )? {
                Some(z) => z,
                // Back to the list of regions.
                None => continue,
            }
        };
        check_timezone(&chosen)?;
        a.timezone = chosen;
        apply_timezone(&a.timezone)?;
        return Ok(true);
    }
}

/// The desktop's default applications, from Flathub (crate::apps).
fn ask_apps(a: &mut Answers) -> Result<bool> {
    a.apps = ui::yes_no(
        &tr("Applications"),
        &tr("Install the default applications from Flathub?\n\n\
         Web browser, mail, text editor, image and document viewers, \
         calculator, videos, camera, calendar, contacts and a few more.\n\n\
         They are downloaded in the background as soon as there is a network \
         connection. Any of them can be removed later, and others added, \
         with Software."),
        false,
    )?;
    Ok(true)
}

fn ask_hostname(a: &mut Answers) -> Result<bool> {
    loop {
        let Some(name) = ui::input(
            &tr("Computer name"),
            &tr("The name of this computer on the network:"),
            &a.hostname,
        )?
        else {
            return Ok(false);
        };
        match check_hostname(&name) {
            Ok(()) => {
                a.hostname = name;
                return Ok(true);
            }
            Err(e) => ui::message(&tr("Computer name"), &e.to_string())?,
        }
    }
}

fn ask_account(a: &mut Answers) -> Result<bool> {
    let Some(fullname) = ui::input(&tr("Your account"), &tr("Your full name:"), &a.fullname)?
    else {
        return Ok(false);
    };
    a.fullname = fullname;
    let suggested = if a.user.is_empty() {
        a.fullname
            .split_whitespace()
            .next()
            .unwrap_or("")
            .to_lowercase()
    } else {
        a.user.clone()
    };
    loop {
        let Some(user) = ui::input(
            &tr("Your account"),
            &tr("Your user name (lowercase letters and digits):"),
            &suggested,
        )?
        else {
            return ask_account(a);
        };
        match check_user(&user) {
            Ok(()) => {
                a.user = user;
                break;
            }
            Err(e) => ui::message(&tr("Your account"), &e.to_string())?,
        }
    }
    loop {
        let Some(first) = ui::password(
            &tr("Your account"),
            &tr("Password for {user}:").replace("{user}", &a.user.to_string()),
        )?
        else {
            return ask_account(a);
        };
        if first.is_empty() {
            ui::message(&tr("Your account"), &tr("The password cannot be empty."))?;
            continue;
        }
        let Some(again) = ui::password(&tr("Your account"), &tr("The same password again:"))?
        else {
            continue;
        };
        if again == first {
            a.password = first;
            break;
        }
        ui::message(
            &tr("Your account"),
            &tr("The passwords do not match, try again."),
        )?;
    }
    a.admin = ui::yes_no(
        &tr("Your account"),
        &tr(
            "Make {user} an administrator?\n\nAn administrator can change the system \
             settings and use sudo. The first account is usually an administrator.",
        )
        .replace("{user}", &a.user.to_string()),
        false,
    )?;
    Ok(true)
}

/// The disk password, chosen in the installer: the account password, or
/// another one.
fn ask_disk_password(a: &mut Answers) -> Result<bool> {
    let same = ui::yes_no(
        &tr("Disk password"),
        &tr(
            "You chose to protect this disk with a password, asked at every start \
         before anything else.\n\nUse your account password for the disk too?\n\n\
         (It is typed with the keyboard layout of the system.)",
        ),
        false,
    )?;
    if same {
        a.disk_password = Some(a.password.clone());
    } else {
        match crate::encryption::ask_new_password("Disk password")? {
            Some(pw) => a.disk_password = Some(pw),
            None => return Ok(false),
        }
    }
    if crate::encryption::tpm_possible() {
        a.tpm = ui::yes_no(
            &tr("Disk password"),
            &tr(
                "This computer has a TPM chip and Secure Boot is on: the TPM can open \
             the disk by itself when this system starts unchanged, so the password \
             is needed only if something changed (another system, the firmware \
             settings).\n\nUse the TPM?",
            ),
            false,
        )?;
    }
    Ok(true)
}

/// The language and keyboard chosen in the installer, if it passed them
/// (and they are known here).
fn installer_locale() -> (Option<String>, Option<String>) {
    let text = fs::read_to_string(crate::boot::esp().join(crate::install::LOCALE_FILE))
        .unwrap_or_default();
    parse_locale(&text)
}

fn parse_locale(text: &str) -> (Option<String>, Option<String>) {
    let value = |key: &str| {
        text.lines()
            .filter_map(|l| l.split_once('='))
            .find(|(k, _)| k.trim() == key)
            .map(|(_, v)| v.trim().to_string())
            .filter(|v| !v.is_empty())
    };
    let language = value("language").filter(|l| check_language(l).is_ok());
    let keyboard = value("keyboard").filter(|k| check_keyboard(k).is_ok());
    (language, keyboard)
}

/// A secret into a file only root can read.
fn write_secret(file: &Path, text: &str) -> Result<()> {
    use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
    let mut f = fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(file)?;
    // .mode() only applies to a new file.
    f.set_permissions(fs::Permissions::from_mode(0o600))?;
    writeln!(f, "{text}")?;
    Ok(())
}

/// What the setup asks, for the graphical setup.
fn info() -> serde_json::Value {
    let (language, keyboard) = installer_locale();
    json!({
        "done": Path::new(DONE).exists(),
        "language": language,
        "keyboard": keyboard,
        "encrypt": crate::boot::esp().join(ENCRYPT_FLAG).exists(),
        "tpm": crate::encryption::tpm_possible(),
        "apps": !crate::apps::defaults().is_empty(),
        "languages": LANGUAGES.iter().map(|l| json!({"locale": l.0, "name": l.1, "keyboard": l.2, "timezone": l.3})).collect::<Vec<_>>(),
        "keyboards": KEYBOARDS.iter().map(|k| json!({"name": k.0, "title": k.1})).collect::<Vec<_>>(),
        "timezones": timezones(),
    })
}

/// The time zones of the world, from tzdata's zone1970.tab (one per region
/// of the world, the same list `timedatectl list-timezones` uses), sorted.
fn timezones() -> Vec<String> {
    let text = fs::read_to_string("/usr/share/zoneinfo/zone1970.tab").unwrap_or_default();
    let mut zones: Vec<String> = text
        .lines()
        .filter(|l| !l.starts_with('#'))
        .filter_map(|l| l.split('\t').nth(2))
        .map(str::to_string)
        .collect();
    zones.sort();
    zones.dedup();
    zones
}

/// The language: written to /etc/locale.conf, and used from now on by the
/// windows of the setup.
fn apply_language(locale: &str) -> Result<()> {
    run(
        "systemd-firstboot",
        &["--force", &format!("--locale={locale}")],
    )?;
    // SAFETY: xctl has one thread; nothing reads the environment meanwhile.
    unsafe { std::env::set_var("LANG", locale) };
    Ok(())
}

/// The keyboard: written to /etc/vconsole.conf and loaded on the console at
/// once, so the next answer is typed with the new layout.
fn apply_keyboard(keymap: &str) -> Result<()> {
    run(
        "systemd-firstboot",
        &["--force", &format!("--keymap={keymap}")],
    )?;
    let _ = Command::new("loadkeys")
        .arg("-q")
        .arg(keymap)
        .stdout(Stdio::null())
        .status();
    Ok(())
}

/// The time zone: /etc/localtime, at once.
fn apply_timezone(zone: &str) -> Result<()> {
    run(
        "systemd-firstboot",
        &["--force", &format!("--timezone={zone}")],
    )?;
    // SAFETY: as above.
    unsafe { std::env::set_var("TZ", format!(":{zone}")) };
    Ok(())
}

/// Write the configuration and create the user.
fn apply(a: &Answers) -> Result<()> {
    // systemd-firstboot writes /etc/locale.conf, vconsole.conf, localtime and
    // hostname, without needing any running service.
    run(
        "systemd-firstboot",
        &[
            "--force",
            &format!("--locale={}", a.language),
            &format!("--keymap={}", a.keyboard),
            &format!("--timezone={}", a.timezone),
            &format!("--hostname={}", a.hostname),
        ],
    )?;

    // Lock root: administrators use sudo.
    run("usermod", &["--password", "!*", "root"])?;

    let mut args = vec!["--create-home", "--shell", "/bin/bash"];
    if !a.fullname.is_empty() {
        args.extend(["--comment", &a.fullname]);
    }
    if a.admin {
        args.extend(["--groups", "wheel"]);
    }
    args.push(&a.user);
    run("useradd", &args)?;

    // chpasswd reads "user:password" on its standard input, so the password
    // never appears in the list of processes.
    let mut child = Command::new("chpasswd")
        .stdin(Stdio::piped())
        .spawn()
        .map_err(|e| err(format!("cannot run chpasswd: {e}")))?;
    if let Some(stdin) = child.stdin.as_mut() {
        writeln!(stdin, "{}:{}", a.user, a.password)?;
    }
    if !child.wait()?.success() {
        return Err(err("setting the password failed"));
    }
    // The same keyboard layout for the graphical desktop, if there is one.
    apply_graphical_keyboard(&a.keyboard)?;
    if !a.apps {
        crate::apps::turn_off()?;
    }

    println!(
        "XeeonOS setup: created user {}{}",
        a.user,
        if a.admin { " (administrator)" } else { "" }
    );
    Ok(())
}

/// The keyboard of the graphical login screen and desktop: the X11 layout
/// that matches the console keymap, from systemd's own table (what
/// `localectl set-keymap` does, without needing systemd-localed running).
/// Written to /etc/X11/xorg.conf.d/00-keyboard.conf, read by
/// systemd-localed: the login screen uses it, and GNOME makes it the first
/// user's input source at their first login.
fn apply_graphical_keyboard(keymap: &str) -> Result<()> {
    if !Path::new(DESKTOP).exists() {
        return Ok(());
    }
    let table = fs::read_to_string(KBD_MODEL_MAP).unwrap_or_default();
    let Some((layout, variant)) = x11_layout(&table, keymap) else {
        return Ok(()); // no X11 equivalent: the desktop keeps its default (us)
    };
    fs::create_dir_all("/etc/X11/xorg.conf.d")?;
    let mut conf = format!(
        "# Written by xctl setup (keyboard: {keymap}).\n\
         Section \"InputClass\"\n        Identifier \"system-keyboard\"\n        \
         MatchIsKeyboard \"on\"\n        Option \"XkbLayout\" \"{layout}\"\n"
    );
    if !variant.is_empty() {
        conf.push_str(&format!("        Option \"XkbVariant\" \"{variant}\"\n"));
    }
    conf.push_str("EndSection\n");
    fs::write("/etc/X11/xorg.conf.d/00-keyboard.conf", conf)?;
    Ok(())
}

/// Present when the image has a desktop (Wayland sessions to log in to).
const DESKTOP: &str = "/usr/share/wayland-sessions";
/// systemd's table of console keymaps and their X11 equivalents.
const KBD_MODEL_MAP: &str = "/usr/share/systemd/kbd-model-map";

/// The X11 layout and variant for a console keymap, from kbd-model-map
/// (lines: keymap, layout, model, variant, options; `-` for none).
fn x11_layout(table: &str, keymap: &str) -> Option<(String, String)> {
    table
        .lines()
        .filter(|l| !l.starts_with('#'))
        .map(|l| l.split_whitespace().collect::<Vec<_>>())
        .find(|f| f.len() >= 4 && f[0] == keymap)
        .map(|f| {
            let variant = if f[3] == "-" { "" } else { f[3] };
            (f[1].to_string(), variant.to_string())
        })
}

/// Default keyboard and time zone for a language.
fn defaults_for(language: &str) -> (String, String) {
    LANGUAGES
        .iter()
        .find(|l| l.0 == language)
        .map_or(("us".into(), "UTC".into()), |l| (l.2.into(), l.3.into()))
}

fn check_language(locale: &str) -> Result<()> {
    // glibc lists every locale it knows in SUPPORTED, e.g. "it_IT.UTF-8 UTF-8".
    let supported = fs::read_to_string("/usr/share/i18n/SUPPORTED").unwrap_or_default();
    if supported
        .lines()
        .any(|l| l.split_whitespace().next() == Some(locale))
        && locale.ends_with(".UTF-8")
    {
        Ok(())
    } else {
        Err(err(format!("unknown language: {locale}")))
    }
}

fn check_keyboard(name: &str) -> Result<()> {
    if is_simple_name(name)
        && find_file(
            Path::new("/usr/share/kbd/keymaps"),
            &format!("{name}.map.gz"),
        )
    {
        Ok(())
    } else {
        Err(err(format!("unknown keyboard layout: {name}")))
    }
}

fn check_timezone(name: &str) -> Result<()> {
    let ok = !name.is_empty()
        && !name.contains("..")
        && !name.starts_with('/')
        && Path::new("/usr/share/zoneinfo").join(name).is_file();
    if ok {
        Ok(())
    } else {
        Err(err(format!("unknown time zone: {name} (e.g. Europe/Rome)")))
    }
}

fn check_hostname(name: &str) -> Result<()> {
    let ok = !name.is_empty()
        && name.len() <= 63
        && !name.starts_with('-')
        && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-');
    if ok {
        Ok(())
    } else {
        Err(err("a computer name has letters, digits and '-' only"))
    }
}

fn check_user(name: &str) -> Result<()> {
    let mut chars = name.chars();
    let ok = name.len() <= 32
        && chars
            .next()
            .is_some_and(|c| c.is_ascii_lowercase() || c == '_')
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '-')
        && !matches!(name, "root" | "bin" | "daemon" | "nobody");
    if ok {
        Ok(())
    } else {
        Err(err(
            "a user name starts with a lowercase letter and has lowercase letters, digits, '-' and '_' only",
        ))
    }
}

fn is_simple_name(name: &str) -> bool {
    !name.is_empty()
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

/// Is there a file called `name` somewhere below `dir`?
fn find_file(dir: &Path, name: &str) -> bool {
    let Ok(entries) = fs::read_dir(dir) else {
        return false;
    };
    entries.flatten().any(|e| {
        let path = e.path();
        if path.is_dir() {
            find_file(&path, name)
        } else {
            e.file_name() == name
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names() {
        assert!(check_user("ivan").is_ok());
        assert!(check_user("Ivan").is_err());
        assert!(check_user("root").is_err());
        assert!(check_user("").is_err());
        assert!(check_hostname("my-pc").is_ok());
        assert!(check_hostname("my pc").is_err());
        assert!(check_timezone("../etc/passwd").is_err());
    }

    #[test]
    fn x11_layouts() {
        let table = "# keymap layout model variant options\n\
                     it\t\t\tit\tpc105\t\t-\t\tterminate:ctrl_alt_bksp\n\
                     de-latin1-nodeadkeys\tde\tpc105\t\tnodeadkeys\tterminate:ctrl_alt_bksp\n";
        assert_eq!(x11_layout(table, "it"), Some(("it".into(), "".into())));
        assert_eq!(
            x11_layout(table, "de-latin1-nodeadkeys"),
            Some(("de".into(), "nodeadkeys".into()))
        );
        assert_eq!(x11_layout(table, "xx"), None);
    }

    #[test]
    fn locale_file() {
        assert_eq!(parse_locale(""), (None, None));
        assert_eq!(parse_locale("language=xx_YY.UTF-8\n"), (None, None));
    }

    #[test]
    fn defaults() {
        assert_eq!(
            defaults_for("it_IT.UTF-8"),
            ("it".to_string(), "Europe/Rome".to_string())
        );
        assert_eq!(
            defaults_for("nl_NL.UTF-8"),
            ("us".to_string(), "UTC".into())
        );
    }
}
