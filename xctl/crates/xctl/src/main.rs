//! xctl - the XeeonOS system tool.
//!
//! Commands: `status`, `update`, `rollback`, `channel`, `packages`, `setup`,
//! `extensions`, `boot-menu`, `power`, `install-system`, `recovery`, `network`, `encryption`, `firewall`, `snapshots`,
//! `report`. The commands live in the crates of the workspace (crates/):
//! xctl-core (shared pieces), xctl-fetch (downloads, signed manifests, the
//! registry), xctl-extensions, xctl-update (updates, channels) and
//! xctl-system (everything else). This file only picks the command.

use xctl_core::{boot, snapshots, ui, util};
use xctl_extensions::ext;
use xctl_system::{
    bootmenu, encryption, firewall, graphics, health, install, network, packages, power, recovery,
    report, setup, ssh, status,
};
use xctl_update::{channel, update};

const USAGE: &str = "\
Usage: xctl <command> [options]

Commands:
  status [--check|--json]
                         Show the version, the channel and the state of the
                         sealed system. With --check, exit with an error if
                         the system is not sealed. With --json, what GNOME
                         Settings shows (version, updates, encryption,
                         firewall, SSH server, boot menu, hibernation, disk
                         health, snapshots), in JSON.
  update [options]       Download, verify and install the newest version of
                         the channel into the free /usr slot. The running
                         system is untouched; the new version starts at the
                         next restart.
      --from <source>    Install from <source> instead of the channel:
                         a directory (e.g. a USB stick), an http(s) URL of a
                         directory, or oci://<registry>/<name>:<tag>.
      --keyring <file>   Also accept updates signed by the keys in <file>.
      --set-check-interval 6h|1d|7d|off
                         How often a new version (and new builds of the
                         extensions turned on) is looked for in the
                         background (default 1d; off: only by hand).
      --check            Only say whether a newer version is available
                         (downloads only the small signed manifest; no root).
      --extensions       Only the extensions turned on, for this version:
                         download again those with a newer build (or not
                         downloaded yet); the system is not touched. With
                         --check, only say which ones.
                         Large downloads show a progress line on a terminal.
  rollback [--yes]       Go back to the previous version at the next restart
                         (asks first; the version left is turned off until
                         the next `xctl update`).
                         The running version is marked as bad and will not
                         be started (or installed) again.
  channel                Show the update channel.
  channel list           List the channels (needs the network): stable
                         (fixed versions YY.MM.S), testing (what comes
                         next).
  channel set <name>     Switch to the channel <name> (only one that exists).
  channel reset          Go back to the channel this version was built for.
  extensions [list]      List the system extensions (software added on top
                         of the sealed system, see docs/extensions.md): the
                         installed ones, and those available for this
                         version (needs the network).
      --installed        Only the installed ones.
      --available        Only those available for download.
      --offline          Do not look for those available.
  extensions search <text>
                         The installed and available extensions whose name
                         or description contains <text>.
  extensions enable <name>...
                         Turn one or more extensions on (an optional one is
                         downloaded first), at once (one with kernel
                         modules: from the next restart). Offers to turn on
                         the extensions they need, and to turn off those
                         they cannot be on with. One that cannot be turned
                         on is left out, the others go on.
      --from <source>    Download it from <source> instead of the registry
                         (a directory, an http(s) URL, or oci://...).
      --keyring <file>   Also accept the keys in <file>.
      --yes              Do not ask (turn on what it needs, off what it
                         cannot be on with).
      --no-apply         Only from the next restart.
  extensions disable <name>... [--yes] [--no-apply]
                         Turn one or more extensions off, at once (with --no-apply, or
                         one with kernel modules: from the next restart). A
                         special one asks first; so does one that others
                         need (they are turned off too).
  extensions install <file> [--yes] [--no-apply]
                         Install an extension image from a file (not signed,
                         not verified: asks first) and turn it on.
  extensions remove <name> [--yes]
                         Turn an optional extension off and delete it (and
                         turn off those that need it, after asking).
  ssh-server [on|off]    Show, or turn on or off, the SSH server (and open or
                         close its port, 22/tcp, in the firewall).
  boot-menu [--set-timeout <seconds>]
                         Show, or change, how long the boot menu is shown
                         at power on (1 to 30 seconds), or hide it with 0
                         (the default, or 5 seconds next to another
                         system; a key held at power on shows it).
  power [--set-hibernate-delay <hours>]
                         Show, or change, what Suspend does: suspend, then
                         hibernate after <hours> asleep (default 3; 1 to
                         48), or only suspend (0).
  packages [<name>]      List the packages of this version (and their
                         versions); with <name>, only those containing it.
  setup                  First-boot setup: language, keyboard, time zone,
                         computer name, first user. It runs by itself at the
                         first boot (and after erasing everything), and
                         never again on a system already set up.
  install-system [options]
                         Install XeeonOS onto a disk, from the live ISO or
                         from Recovery: on a whole disk (erased), or next
                         to another system in its free space (asked in
                         dialog windows if --disk is not given).
      --disk <device>    The disk, e.g. /dev/sda.
      --free-space       Use the free space of the disk; keep the other
                         partitions.
      --separate-boot    With --free-space: put the kernels in a new boot
                         partition, even if the EFI partition has room.
      --encrypt          Ask for a disk password at the first start.
      --from <source>    Install from <source> instead of the installation
                         medium: a directory, a web directory
                         (http[s]://...) or a registry (oci://...). The
                         network ISO, which carries no system, downloads
                         it from its channel (needs the network).
      --keyring <file>   Also accept downloads signed by the keys in <file>.
      --yes              Do not ask for confirmation (for automated tests).
  network [<what>]       Network settings: without <what>, a screen to
                         choose a Wi-Fi network or set up a wired one.
      status             Show the network devices and their addresses.
      ethernet [--device <dev>] (--dhcp | --address <ip>/<prefix>
               --gateway <ip> [--dns <ip>,...])
      wifi <name> [--password <p>] [--dhcp | --address ... ]
  encryption [status|on|off]
                         The disk password of the data partition (always
                         encrypted). on: a password at every start and a
                         recovery key, shown once. off: no password.
      --reencrypt        With on: also re-encrypt everything (slow).
      --password-stdin   Read the password from standard input.
  encryption change --password-stdin
                         Change the disk password (current, then new
                         password, one line each on standard input); a new
                         recovery key is shown, the old one stops working.
  encryption tpm on|off  With the password on: let this computer's TPM open
                         the disk by itself while Secure Boot is unchanged
                         (the password and recovery key still work).
  recovery               Restart into Recovery (asks first). In Recovery,
                         show the Recovery menu: reinstall, previous version,
                         restore data, network, shell, erase everything,
                         restart.
  firewall [status]      Show the firewall (closed to incoming connections).
  firewall allow|deny <port>/<tcp|udp>
                         Open or close a port for incoming connections.
  snapshots [list]       Show the copies of the data (settings and users'
                         files) taken before every update.
  snapshots create       Take one now.
  snapshots restore <name> [--yes]
                         In Recovery: bring back settings and files as they
                         were in that snapshot (the current state is saved
                         first).
  health                 Is the disk in good shape? (Btrfs errors, SMART;
                         checked daily.)
  report                 Write a report for a bug (versions, disks, logs)
                         to /var/tmp, to attach to it.
  graphics-wait [--timeout <seconds>]
                         Wait until the graphics cards have their drivers
                         (at start, before anything graphical; default 30
                         seconds at most).
  help                   Show this help.";

/// A reader that stops early (`xctl status | head -3`) closes the pipe, and
/// printing then panics with "failed printing to stdout: Broken pipe".
/// Leave quietly instead, with the status of a program stopped by SIGPIPE
/// (141), as other command-line tools do. Only xctl's own output: SIGPIPE
/// itself stays ignored, so a program that xctl feeds and that stops early
/// is still an error that xctl handles (an update is never cut short).
fn quiet_broken_pipe() {
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let payload = info.payload();
        let message = payload
            .downcast_ref::<String>()
            .map(String::as_str)
            .or_else(|| payload.downcast_ref::<&str>().copied())
            .unwrap_or("");
        if message.starts_with("failed printing to std") && message.ends_with("(os error 32)") {
            std::process::exit(141);
        }
        default_hook(info);
    }));
}

fn main() {
    quiet_broken_pipe();
    // All arguments except the program name.
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (command, rest) = match args.split_first() {
        Some((c, rest)) => (c.as_str(), rest),
        None => ("help", &[][..]),
    };

    let result = match command {
        "status" => status::run(rest),
        "update" => update::run(rest),
        "rollback" => boot::rollback(rest),
        "install-system" => install::run_install(rest),
        "packages" => packages::run(rest),
        "recovery" => recovery::run_recovery(rest),
        "setup" => setup::run_setup(rest),
        "channel" => channel::run(rest),
        "extensions" => ext::run(rest),
        "network" => network::run_network(rest),
        "firewall" => firewall::run_firewall(rest),
        "ssh-server" => ssh::run_ssh_server(rest),
        "boot-menu" => bootmenu::run_boot_menu(rest),
        "power" => power::run_power(rest),
        "snapshots" => snapshots::run_snapshots(rest),
        "health" => health::run_health(rest),
        "report" => report::run_report(rest),
        "graphics-wait" => graphics::run_graphics_wait(rest),
        "encryption" => match rest.is_empty() {
            true if ui::interactive() => {
                util::need_root("encryption").and_then(|_| encryption::screen())
            }
            _ => encryption::run_encryption(rest),
        },
        "help" | "-h" | "--help" => {
            println!("{USAGE}");
            Ok(())
        }
        other => {
            eprintln!("xctl: unknown command '{other}'\n\n{USAGE}");
            std::process::exit(2);
        }
    };

    if let Err(e) = result {
        eprintln!("xctl: {e}");
        std::process::exit(1);
    }
}
