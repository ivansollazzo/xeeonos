//! `xctl firewall`: the firewall (nftables).
//!
//! Closed to incoming connections by default: only answers to connections
//! this computer opened, the computer talking to itself (loopback), ping and
//! the network's automatic configuration (DHCP) come in. Going out is free.
//!
//! Ports can be opened one by one (`xctl firewall allow 22/tcp`); the list is
//! /etc/xeeonos/firewall-allow, one "port/protocol" per line. Extensions open
//! what they need with a file in /usr/lib/xeeonos/firewall.d/<name>.conf:
//! the file is in /usr only while the extension is on, so its ports open and
//! close with it (`xctl extensions` reloads the firewall). At boot
//! xeeonos-firewall.service loads the rules (`xctl firewall load`).

use std::fs;
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

use crate::util::{Result, err, need_root, output};

/// The ports opened by the administrator.
const ALLOW_FILE: &str = "/etc/xeeonos/firewall-allow";

/// What the extensions open, one file each (docs/firewall.md).
const OPENINGS_DIR: &str = "/usr/lib/xeeonos/firewall.d";

/// What one extension opens (a file of OPENINGS_DIR):
///
///     Ports="5353/udp"       connections coming in to these ports
///     FromPorts="3702/udp"   packets coming in from these ports: the
///                            answers to a question sent to a multicast
///                            address, which connection tracking does not
///                            pair with the question
///     Local=yes              only from the local network
#[derive(Debug, Clone, PartialEq)]
pub struct Opening {
    pub name: String,
    pub ports: Vec<String>,
    pub from_ports: Vec<String>,
    pub local: bool,
}

/// The local network: private and link-local addresses.
const LOCAL4: &str = "10.0.0.0/8, 172.16.0.0/12, 192.168.0.0/16, 169.254.0.0/16";
const LOCAL6: &str = "fc00::/7, fe80::/10";

pub fn run_firewall(args: &[String]) -> Result<()> {
    let words: Vec<&str> = args.iter().map(String::as_str).collect();
    match words.as_slice() {
        [] | ["status"] => status(),
        ["load"] => {
            need_root("firewall")?;
            load()
        }
        ["allow", port] => {
            need_root("firewall")?;
            let port = parse_port(port)?;
            let mut list = allowed()?;
            if !list.contains(&port) {
                list.push(port.clone());
            }
            save(&list)?;
            load()?;
            println!("Open for incoming connections: {port}");
            Ok(())
        }
        ["deny", port] => {
            need_root("firewall")?;
            let port = parse_port(port)?;
            let list: Vec<String> = allowed()?.into_iter().filter(|p| *p != port).collect();
            save(&list)?;
            load()?;
            println!("Closed: {port}");
            Ok(())
        }
        _ => Err(err(
            "usage: xctl firewall [status | allow <port>/<tcp|udp> | deny <port>/<tcp|udp>]",
        )),
    }
}

/// Are the firewall rules loaded?
pub fn active() -> bool {
    output("systemctl", &["is-active", "xeeonos-firewall.service"])
        .map(|s| s.trim() == "active")
        .unwrap_or(false)
}

fn status() -> Result<()> {
    let list = allowed()?;
    let active = active();
    println!(
        "Firewall:    {}",
        if active {
            "on (incoming connections closed)"
        } else {
            "off"
        }
    );
    if list.is_empty() {
        println!("Open ports:  none");
    } else {
        println!("Open ports:  {}", list.join(" "));
    }
    for o in openings() {
        let mut what: Vec<String> = o.ports.clone();
        what.extend(o.from_ports.iter().map(|p| format!("from {p}")));
        println!(
            "Extension {}: {}{}",
            o.name,
            what.join(" "),
            if o.local { " (local network only)" } else { "" }
        );
    }
    Ok(())
}

/// "22/tcp" -> "22/tcp"; checks the number and the protocol.
fn parse_port(text: &str) -> Result<String> {
    let (number, proto) = text.split_once('/').ok_or_else(|| {
        err(format!(
            "write the port as <number>/tcp or <number>/udp, not {text}"
        ))
    })?;
    let n: u16 = number
        .parse()
        .map_err(|_| err(format!("not a port number: {number}")))?;
    if n == 0 || !matches!(proto, "tcp" | "udp") {
        return Err(err(format!("not a valid port: {text}")));
    }
    Ok(format!("{n}/{proto}"))
}

pub fn allowed() -> Result<Vec<String>> {
    let text = fs::read_to_string(ALLOW_FILE).unwrap_or_default();
    text.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(parse_port)
        .collect()
}

/// What the extensions that are on open, by name. A file that cannot be
/// read is left out (and said), never the whole firewall.
pub fn openings() -> Vec<Opening> {
    let Ok(dir) = fs::read_dir(OPENINGS_DIR) else {
        return Vec::new();
    };
    let mut files: Vec<_> = dir
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "conf"))
        .collect();
    files.sort();
    let mut list = Vec::new();
    for path in files {
        let name = path
            .file_stem()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let text = fs::read_to_string(&path).unwrap_or_default();
        match parse_opening(&name, &text) {
            Ok(o) => list.push(o),
            Err(e) => eprintln!("firewall: {} left out: {e}", path.display()),
        }
    }
    list
}

fn parse_opening(name: &str, text: &str) -> Result<Opening> {
    let mut o = Opening {
        name: name.to_string(),
        ports: Vec::new(),
        from_ports: Vec::new(),
        local: false,
    };
    for line in text.lines().map(str::trim) {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            return Err(err(format!("not key=value: {line}")));
        };
        let value = value.trim().trim_matches('"');
        let ports =
            || -> Result<Vec<String>> { value.split_whitespace().map(parse_port).collect() };
        match key.trim() {
            "Ports" => o.ports = ports()?,
            "FromPorts" => o.from_ports = ports()?,
            "Local" => o.local = value == "yes",
            _ => {}
        }
    }
    Ok(o)
}

pub fn save(list: &[String]) -> Result<()> {
    if let Some(dir) = Path::new(ALLOW_FILE).parent() {
        fs::create_dir_all(dir)?;
    }
    let mut text = String::from("# Ports open for incoming connections (xctl firewall).\n");
    for p in list {
        text.push_str(p);
        text.push('\n');
    }
    fs::write(ALLOW_FILE, text)?;
    Ok(())
}

/// One accept line per protocol and source: "<source>tcp dport { 22, 8080 } accept".
fn port_rules(ports: &[String], word: &str, sources: &[&str], comment: &str) -> String {
    let mut out = String::new();
    for proto in ["tcp", "udp"] {
        let list: Vec<&str> = ports
            .iter()
            .filter_map(|p| p.strip_suffix(&format!("/{proto}")))
            .collect();
        if list.is_empty() {
            continue;
        }
        for source in sources {
            out.push_str(&format!(
                "        {source}{proto} {word} {{ {} }} accept{comment}\n",
                list.join(", ")
            ));
        }
    }
    out
}

/// The nftables rules for the given open ports and extensions.
fn ruleset(allowed: &[String], openings: &[Opening]) -> String {
    let mut open = port_rules(allowed, "dport", &[""], "");
    for o in openings {
        let sources: &[&str] = if o.local {
            &["ip saddr @local4 ", "ip6 saddr @local6 "]
        } else {
            &[""]
        };
        let comment = format!(" comment \"{}\"", o.name);
        open.push_str(&port_rules(&o.ports, "dport", sources, &comment));
        open.push_str(&port_rules(&o.from_ports, "sport", sources, &comment));
    }
    format!(
        "destroy table inet xeeonos\n\
         table inet xeeonos {{\n\
         \x20   set local4 {{ type ipv4_addr; flags interval; elements = {{ {LOCAL4} }}; }}\n\
         \x20   set local6 {{ type ipv6_addr; flags interval; elements = {{ {LOCAL6} }}; }}\n\
         \x20   chain input {{\n\
         \x20       type filter hook input priority filter; policy drop;\n\
         \x20       ct state established,related accept\n\
         \x20       ct state invalid drop\n\
         \x20       iif lo accept\n\
         \x20       meta l4proto {{ icmp, ipv6-icmp }} accept\n\
         \x20       udp dport 68 accept comment \"DHCP\"\n\
         \x20       udp sport 547 udp dport 546 accept comment \"DHCPv6\"\n\
         {open}\
         \x20   }}\n\
         }}\n"
    )
}

/// Replace the rules in the kernel with the current ones.
pub fn load() -> Result<()> {
    let rules = ruleset(&allowed()?, &openings());
    let mut child = Command::new("nft")
        .args(["-f", "-"])
        .stdin(Stdio::piped())
        .spawn()
        .map_err(|e| err(format!("cannot run nft: {e}")))?;
    child
        .stdin
        .take()
        .ok_or_else(|| err("nft: no input"))?
        .write_all(rules.as_bytes())?;
    if !child.wait()?.success() {
        return Err(err("nft refused the firewall rules"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ports() {
        assert_eq!(parse_port("22/tcp").unwrap(), "22/tcp");
        assert!(parse_port("22").is_err());
        assert!(parse_port("0/tcp").is_err());
        assert!(parse_port("70000/udp").is_err());
        assert!(parse_port("22/icmp").is_err());
    }

    #[test]
    fn rules() {
        let r = ruleset(
            &["22/tcp".into(), "8080/tcp".into(), "5353/udp".into()],
            &[],
        );
        assert!(r.contains("policy drop;"));
        assert!(r.contains("        tcp dport { 22, 8080 } accept\n"));
        assert!(r.contains("        udp dport { 5353 } accept\n"));
        assert!(!ruleset(&[], &[]).contains("dport {"));
    }

    #[test]
    fn extension_openings() {
        let scanner = parse_opening(
            "scanner",
            "# WSD\nPorts=\"5353/udp 3702/udp\"\nFromPorts=\"3702/udp\"\nLocal=yes\n",
        )
        .unwrap();
        assert_eq!(scanner.ports, ["5353/udp", "3702/udp"]);
        assert_eq!(scanner.from_ports, ["3702/udp"]);
        assert!(scanner.local);
        assert!(parse_opening("bad", "Ports=\"22\"\n").is_err());

        let r = ruleset(&[], &[scanner]);
        assert!(r.contains("ip saddr @local4 udp dport { 5353, 3702 } accept comment \"scanner\""));
        assert!(
            r.contains("ip6 saddr @local6 udp dport { 5353, 3702 } accept comment \"scanner\"")
        );
        assert!(r.contains("ip saddr @local4 udp sport { 3702 } accept comment \"scanner\""));
        assert!(
            r.contains("set local4 { type ipv4_addr; flags interval; elements = { 10.0.0.0/8,")
        );

        let open = parse_opening("x", "Ports=\"8000/tcp\"\n").unwrap();
        assert!(
            ruleset(&[], &[open]).contains("        tcp dport { 8000 } accept comment \"x\"\n")
        );
    }
}
