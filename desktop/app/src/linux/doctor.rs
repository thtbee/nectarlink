// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

#![allow(unsafe_code)]

use std::collections::HashMap;
use std::fs;
use std::io::Result;
use std::net::Ipv4Addr;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, SystemTime};

use nectarlink_core::DEFAULT_PORT;

pub const MDNS_PORT: u16 = 5353;
const LOCALSEND_PORT: u16 = 53317;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Firewall {
    pub on: bool,
    pub allowed: bool,
    pub blocked: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Network {
    pub name: String,
    pub trusted: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Adapters {
    pub local_address: bool,
    /// The name of a VPN interface that's up.
    pub vpn: Option<String>,
}

/// Whether an interface named `name` (lowercase) is a VPN's.
fn is_vpn(name: &str) -> bool {
    ["tun", "tap", "wg", "tailscale", "nordlynx", "ppp", "zt"].iter().any(|p| name.starts_with(p))
}

/// The ports phones reach this PC at, as the core remembers them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct NodePorts {
    main: u16,
    /// Another one for IPv6, once it was started with "Connect over mobile data" on.
    ipv6: Option<u16>,
}

impl NodePorts {
    /// Reads "<main> [<ipv6>]". Without it the app hasn't run yet.
    fn parse(text: &str) -> Self {
        let mut ports = text.split_whitespace().map(|port| port.parse::<u16>().ok().filter(|p| *p > 0));
        let main = ports.next().flatten().unwrap_or(DEFAULT_PORT);
        Self { main, ipv6: ports.next().flatten().filter(|ipv6| *ipv6 != main) }
    }

    fn in_use() -> Self {
        let port_file = crate::core_host::host().data_dir.join("port");
        Self::parse(&fs::read_to_string(port_file).unwrap_or_default())
    }
}

pub fn active_node_port() -> u16 {
    NodePorts::in_use().main
}

/// Where the ports this app (or install.sh) opened are noted, one a line: the
/// rules themselves mostly need root to read.
fn opened_file() -> std::path::PathBuf {
    crate::core_host::host().data_dir.join("firewall_verified")
}

/// The note for `ports`, which were opened now. Ones the note had before may be
/// open still: they get a line of their own, for the uninstaller to close.
fn opened_note(before: &str, ports: &[u16]) -> String {
    let mut text: String = ports.iter().map(|port| format!("{port}\n")).collect();
    let mut noted: Vec<u16> = Vec::new();
    for port in before.split(|c: char| !c.is_ascii_digit()).filter_map(|port| port.parse().ok()) {
        if !ports.contains(&port) && !noted.contains(&port) {
            noted.push(port);
            text.push_str(&format!("earlier {port}\n"));
        }
    }
    text
}

/// The note while rules for `ports` are being added: any of them may be open once that
/// began, and none counts as open before it's done.
fn opening_note(before: &str, ports: &[u16]) -> String {
    let all: String = ports.iter().map(|port| format!("{port}\n")).collect();
    opened_note(&format!("{all}{before}"), &[])
}

/// Notes `ports` in `file` before `open` runs, and as open once it did. Where nothing ran
/// (`None`), the note is as it was.
fn open_noted(file: &Path, ports: &[u16], open: impl FnOnce() -> Option<bool>) -> bool {
    let before = fs::read_to_string(file).ok();
    let written = fs::metadata(file).and_then(|meta| meta.modified()).ok();
    let had = before.as_deref().unwrap_or_default();
    if let Err(error) = fs::write(file, opening_note(had, ports)) {
        tracing::warn!(%error, "can't note the ports that are opened");
    }
    match open() {
        Some(true) => {
            let _ = fs::write(file, opened_note(had, ports));
            true
        }
        Some(false) => false,
        None => {
            match &before {
                Some(text) => {
                    let _ = fs::write(file, text);
                    // It tells whether the rules changed since.
                    if let Some(at) = written {
                        let _ = fs::File::options().write(true).open(file).and_then(|f| f.set_modified(at));
                    }
                }
                None => {
                    let _ = fs::remove_file(file);
                }
            }
            false
        }
    }
}

/// Whether `port` was opened, by the note in `opened`, and the firewall's
/// `rules` (a file only root can read, but anyone can see when it changed)
/// weren't changed since: a rule taken out again makes the note wrong.
fn was_opened(opened: &Path, rules: Option<&Path>, port: u16) -> bool {
    let noted = fs::read_to_string(opened)
        .is_ok_and(|text| text.lines().any(|line| line.trim().parse::<u16>().ok() == Some(port)));
    let changed = |path: &Path| fs::metadata(path).and_then(|meta| meta.modified()).ok();
    // The note is written right after the rules; a few seconds are no change.
    let since = |rules: SystemTime, note: SystemTime| {
        rules.duration_since(note).is_ok_and(|later| later > Duration::from_secs(10))
    };
    noted
        && match (rules.and_then(changed), changed(opened)) {
            (Some(rules), Some(note)) => !since(rules, note),
            _ => true,
        }
}

/// Whether files from LocalSend devices are wanted here (Settings, Files).
fn localsend_on() -> bool {
    crate::core_host::node().is_some_and(|node| node.localsend_enabled())
}

const UFW_RULES: &str = "/etc/ufw/user.rules";

/// Runs a firewall program for its answer, in English; `None` when it isn't
/// there or needs more rights.
fn ask(program: &str, args: &[&str]) -> Option<String> {
    let out = super::run_cmd_timeout(program, args, Duration::from_secs(5))?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

/// Whether `spec`, ports as firewalls write them (`7718`, `7718/udp`,
/// `1025-65535/tcp`, `80,7000:8000/udp`), has `port` for `protocol`.
fn covers(spec: &str, port: u16, protocol: &str) -> bool {
    let (ports, only) = spec.split_once('/').map_or((spec, None), |(ports, only)| (ports, Some(only)));
    only.is_none_or(|only| only.eq_ignore_ascii_case(protocol))
        && ports.split(',').any(|range| {
            let (first, last) = range.split_once(['-', ':']).unwrap_or((range, range));
            matches!((first.parse::<u16>(), last.parse::<u16>()), (Ok(first), Ok(last)) if (first..=last).contains(&port))
        })
}

/// What devices reach `port` with: LocalSend is HTTPS, NectarLink itself QUIC.
fn protocol_of(port: u16) -> &'static str {
    if port == LOCALSEND_PORT { "tcp" } else { "udp" }
}

/// Whether `network`, as a rule names it (`192.168.0.0/16`, `10.0.0.5`), has `address`.
/// `None` when it isn't an IPv4 one.
fn network_has(network: &str, address: Ipv4Addr) -> Option<bool> {
    let (first, bits) = network.split_once('/').unwrap_or((network, "32"));
    let first: Ipv4Addr = first.parse().ok()?;
    let bits: u32 = bits.parse().ok().filter(|bits| *bits <= 32)?;
    let mask = u32::MAX.checked_shl(32 - bits).unwrap_or(0);
    Some(u32::from(first) & mask == u32::from(address) & mask)
}

/// Whether a rule for devices from `source` counts on the network of `here`, one of this
/// PC's addresses. Without either it does: the rule is for anyone, or no network says no.
fn counts_for(source: Option<&str>, here: Option<Ipv4Addr>) -> bool {
    let (Some(source), Some(here)) = (source, here) else { return true };
    // IPv6 alone doesn't let a phone in on an IPv4 network.
    network_has(source, here).unwrap_or(false)
}

/// What a firewall whose first fitting rule decides does on the networks of `here`. Each
/// rule: whether it lets in, and from where. Allowed only where every network is.
fn first_rule_decides(rules: &[(bool, Option<&str>)], here: &[Ipv4Addr]) -> Firewall {
    let addresses: Vec<Option<Ipv4Addr>> =
        if here.is_empty() { vec![None] } else { here.iter().copied().map(Some).collect() };
    let decided: Vec<Option<bool>> = addresses
        .into_iter()
        .map(|here| rules.iter().find(|(_, source)| counts_for(*source, here)).map(|(allows, _)| *allows))
        .collect();
    Firewall {
        on: true,
        allowed: decided.iter().all(|d| *d == Some(true)),
        blocked: decided.contains(&Some(false)),
    }
}

/// Where the rule in a line of `ufw status` lets devices in from, `None` for anywhere.
fn ufw_source(line: &str) -> Option<&str> {
    let mut words =
        line.split_whitespace().skip_while(|w| !matches!(*w, "ALLOW" | "DENY" | "REJECT" | "LIMIT"));
    words.next();
    let source = words.find(|w| *w != "IN")?;
    let v6 = line.contains("(v6)");
    // Anything but an address isn't understood, and counts as before.
    (v6 || source.contains(':') || source.split('/').next()?.parse::<Ipv4Addr>().is_ok()).then_some(if v6 {
        "::/0"
    } else {
        source
    })
}

pub fn parse_ufw_status_for_port(output: &str, port: u16, here: &[Ipv4Addr]) -> Option<Firewall> {
    let lower = output.to_ascii_lowercase();
    if lower.contains("status: inactive") {
        return Some(Firewall { on: false, allowed: true, blocked: false });
    }
    if !lower.contains("status: active") {
        return None;
    }

    let protocol = protocol_of(port);
    let mut rules = Vec::new();

    for line in output.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty()
            || trimmed.starts_with("Status:")
            || trimmed.starts_with("To ")
            || trimmed.starts_with("--")
        {
            continue;
        }
        let tokens: Vec<&str> = trimmed.split_whitespace().collect();
        if tokens.len() < 2 {
            continue;
        }
        if !covers(tokens[0], port, protocol) {
            continue;
        }
        let upper_line = trimmed.to_ascii_uppercase();
        if upper_line.contains("DENY") || upper_line.contains("REJECT") {
            rules.push((false, ufw_source(trimmed)));
        } else if upper_line.contains("ALLOW") {
            rules.push((true, ufw_source(trimmed)));
        }
    }

    Some(first_rule_decides(&rules, here))
}

/// One of a firewalld rich rule's settings: `port="1025-65535"`.
fn rich_setting<'a>(rule: &'a str, name: &str) -> Option<&'a str> {
    let rest = &rule[rule.find(&format!(" {name}=\""))? + name.len() + 3..];
    rest.split('"').next()
}

pub fn parse_firewalld_output_for_port(
    state: &str,
    ports: &str,
    rich_rules: &str,
    port: u16,
    here: &[Ipv4Addr],
) -> Firewall {
    if !state.trim().eq_ignore_ascii_case("running") {
        return Firewall { on: false, allowed: true, blocked: false };
    }
    let protocol = protocol_of(port);
    let open = ports.split_whitespace().any(|spec| covers(spec, port, protocol));
    let (mut refusing, mut accepting) = (Vec::new(), Vec::new());
    for rule in rich_rules.lines() {
        // A forwarded or a source port says nothing about what comes in here.
        let named = rule.contains(" port port=")
            && rich_setting(rule, "port").is_some_and(|spec| covers(spec, port, protocol))
            && rich_setting(rule, "protocol").is_none_or(|p| p.eq_ignore_ascii_case(protocol));
        if named {
            let source = rich_setting(rule, "address").filter(|_| !rule.contains(" source NOT "));
            if rule.contains(" reject") || rule.contains(" drop") {
                refusing.push(source);
            } else if rule.contains(" accept") {
                accepting.push(source);
            }
        }
    }
    let addresses: Vec<Option<Ipv4Addr>> =
        if here.is_empty() { vec![None] } else { here.iter().copied().map(Some).collect() };
    let any = |sources: &[Option<&str>], here| sources.iter().any(|source| counts_for(*source, here));
    // A rule that refuses goes before one that accepts.
    let blocked = addresses.iter().any(|here| any(&refusing, *here));
    let allowed = open || addresses.iter().all(|here| any(&accepting, *here));
    Firewall { on: true, allowed: allowed && !blocked, blocked }
}

/// What a zone (`firewall-cmd --zone=... --list-all`) does with `port`.
fn parse_firewalld_zone(listed: &str, port: u16, here: &[Ipv4Addr]) -> Firewall {
    let setting =
        |name: &str| listed.lines().find_map(|line| line.trim().strip_prefix(name)).unwrap_or_default();
    let rich = listed.split_once("rich rules:").map_or("", |(_, rules)| rules);
    let mut found = parse_firewalld_output_for_port("running", setting("ports:"), rich, port, here);
    // The "trusted" zone lets everything in.
    found.allowed |= setting("target:").trim() == "ACCEPT" && !found.blocked;
    found
}

/// The zones `interfaces` are in: the ones `firewall-cmd --get-active-zones`
/// (`active`) names for them, and the default one for the rest. No interface
/// means no network, and the default zone is the one that will count.
fn zones_of(active: &str, default: &str, interfaces: &[String]) -> Vec<String> {
    let mut zone_of: HashMap<&str, &str> = HashMap::new();
    let mut zone = "";
    for line in active.lines() {
        if !line.starts_with(char::is_whitespace) {
            // Newer versions add "(default)".
            zone = line.split_whitespace().next().unwrap_or_default();
        } else if let Some(names) = line.trim().strip_prefix("interfaces:") {
            zone_of.extend(names.split_whitespace().map(|name| (name, zone)));
        }
    }
    let default = default.trim();
    let mut zones: Vec<String> = Vec::new();
    let used = interfaces.iter().map(|name| *zone_of.get(name.as_str()).unwrap_or(&default));
    for zone in used.chain(interfaces.is_empty().then_some(default)) {
        // It becomes part of a command root runs.
        let named =
            !zone.is_empty() && zone.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-'));
        if named && !zones.iter().any(|z| z == zone) {
            zones.push(zone.to_owned());
        }
    }
    zones
}

/// The firewalld zones phones come in through.
fn firewalld_zones() -> Vec<String> {
    let active = ask("firewall-cmd", &["--get-active-zones"]).unwrap_or_default();
    let default = ask("firewall-cmd", &["--get-default-zone"]).unwrap_or_default();
    zones_of(&active, &default, &interfaces_with_ipv4().0)
}

fn check_ufw_config_fallback(port: u16, here: &[Ipv4Addr]) -> Option<Firewall> {
    let conf = fs::read_to_string("/etc/ufw/ufw.conf").ok()?;
    let enabled = conf.lines().any(|l| {
        let t = l.trim();
        t.eq_ignore_ascii_case("ENABLED=yes") || t.eq_ignore_ascii_case("ENABLED=\"yes\"")
    });
    if !enabled {
        return Some(Firewall { on: false, allowed: true, blocked: false });
    }
    let port_str = port.to_string();
    for rules_path in [UFW_RULES, "/lib/ufw/user.rules"] {
        if let Ok(rules) = fs::read_to_string(rules_path) {
            let touches = |l: &str| l.contains(&port_str);
            let found: Vec<(bool, Option<&str>)> = rules
                .lines()
                .filter(|l| touches(l))
                .filter_map(|l| {
                    let refuses = l.contains("-j DROP") || l.contains("-j REJECT");
                    let source = l.split_whitespace().skip_while(|w| *w != "-s").nth(1);
                    (refuses || l.contains("-j ACCEPT")).then_some((!refuses, source))
                })
                .collect();
            return Some(first_rule_decides(&found, here));
        }
    }
    // Non-root users cannot read `/etc/ufw/user.rules` (0640 root:root): go by our note.
    let opened = was_opened(&opened_file(), Some(Path::new(UFW_RULES)), port) && here.iter().all(is_home);
    Some(Firewall { on: true, allowed: opened, blocked: false })
}

fn is_service_active(service: &str) -> bool {
    any_service_active(&[service])
}

fn any_service_active(services: &[&str]) -> bool {
    Command::new("systemctl")
        .args(["is-active", "--quiet"])
        .args(services)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

/// What this distribution calls GStreamer's PipeWire plugin, and the package with
/// `gst-launch-1.0`: Debian's names where there's another package manager.
fn screen_packages(has: impl Fn(&str) -> bool) -> (&'static str, &'static str) {
    if has("pacman") {
        ("gst-plugin-pipewire", "gstreamer")
    } else if has("dnf") {
        ("pipewire-gstreamer", "gstreamer1")
    } else if has("zypper") {
        ("gstreamer-plugin-pipewire", "gstreamer-utils")
    } else {
        ("gstreamer1.0-pipewire", "gstreamer1.0-tools")
    }
}

fn has_command(cmd: &str) -> bool {
    if cmd.is_empty() || cmd.contains('/') || cmd.contains('\0') {
        return false;
    }
    #[cfg(unix)]
    use std::os::unix::fs::MetadataExt;
    let path_var = std::env::var_os("PATH").unwrap_or_default();
    let extra = [Path::new("/usr/sbin"), Path::new("/sbin"), Path::new("/usr/bin"), Path::new("/bin")];
    std::env::split_paths(&path_var).chain(extra.into_iter().map(Path::to_path_buf)).any(|dir| {
        let candidate = dir.join(cmd);
        fs::metadata(&candidate).is_ok_and(|m| {
            if !m.is_file() {
                return false;
            }
            #[cfg(unix)]
            {
                m.mode() & 0o111 != 0
            }
            #[cfg(not(unix))]
            {
                true
            }
        })
    })
}

/// The firewall programs the app can read and change.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Ufw,
    Firewalld,
}

/// What ufw says about `port`, if it's on: installed and off, another firewall
/// may be the one that counts.
fn ufw(port: u16, here: &[Ipv4Addr]) -> Option<Firewall> {
    ask("ufw", &["status"])
        .and_then(|status| parse_ufw_status_for_port(&status, port, here))
        .or_else(|| if is_service_active("ufw") { check_ufw_config_fallback(port, here) } else { None })
        .filter(|ufw| ufw.on)
}

/// What firewalld says about `port`, if it's running: allowed only where every
/// network this PC is on lets it in.
fn firewalld(port: u16, here: &[Ipv4Addr]) -> Option<Firewall> {
    ask("firewall-cmd", &["--state"]).filter(|state| state.trim().eq_ignore_ascii_case("running"))?;
    // The note only counts while the rules themselves can't be read.
    let noted = || {
        let allowed = was_opened(&opened_file(), None, port) && here.iter().all(is_home);
        Firewall { on: true, allowed, blocked: false }
    };
    let zones = firewalld_zones().into_iter().map(|zone| {
        let listed = ask("firewall-cmd", &[&format!("--zone={zone}"), "--list-all"]);
        listed.map_or_else(noted, |listed| parse_firewalld_zone(&listed, port, here))
    });
    let all = zones.reduce(|a, b| Firewall {
        on: true,
        allowed: a.allowed && b.allowed,
        blocked: a.blocked || b.blocked,
    });
    Some(all.unwrap_or_else(noted))
}

/// The firewall that's on, and what it does with `port` on the networks of `here`, this
/// PC's addresses. NectarLink's own rules are for home networks only.
fn active_firewall(port: u16, here: &[Ipv4Addr]) -> Option<(Kind, Firewall)> {
    ufw(port, here).map(|f| (Kind::Ufw, f)).or_else(|| firewalld(port, here).map(|f| (Kind::Firewalld, f)))
}

/// Whether `address` is in one of [`PRIVATE_NETWORKS`], the ones our rules open.
fn is_home(address: &Ipv4Addr) -> bool {
    PRIVATE_NETWORKS.iter().any(|network| network_has(network, *address) == Some(true))
}

/// This PC's address on a network that the firewall keeps closed although NectarLink was
/// allowed, or would be no use: its rules aren't for that one. With the port to open there.
pub fn closed_elsewhere() -> Option<(Ipv4Addr, u16)> {
    let port = active_node_port();
    Some((closed_elsewhere_for(port)?, port))
}

fn closed_elsewhere_for(port: u16) -> Option<Ipv4Addr> {
    let (home, other): (Vec<Ipv4Addr>, Vec<Ipv4Addr>) = local_addresses().into_iter().partition(is_home);
    let first = *other.first()?;
    let closed =
        |here: &[Ipv4Addr]| active_firewall(port, here).is_some_and(|(_, f)| !f.allowed && !f.blocked);
    // While home networks are closed too, allowing NectarLink comes first.
    (closed(&other) && (home.is_empty() || !closed(&home))).then_some(first)
}

/// What nftables rules of the user's own do with `port`; `None` when they
/// refuse something and don't name it, so nobody can tell from here.
fn parse_nftables(ruleset: &str, port: u16) -> Option<Firewall> {
    let refuses =
        |line: &str| line.split(|c: char| !c.is_ascii_alphanumeric()).any(|w| w == "drop" || w == "reject");
    let names_port = |line: &str| {
        let Some((before, after)) = line.split_once("dport ") else { return false };
        // "th" is either protocol.
        let protocol = before.split_whitespace().next_back().unwrap_or_default();
        let ports = match after.trim_start().strip_prefix('{') {
            Some(set) => set.split('}').next().unwrap_or_default(),
            None => after.split_whitespace().next().unwrap_or_default(),
        };
        (protocol == "th" || protocol == protocol_of(port))
            && ports.split(',').any(|spec| covers(spec.trim(), port, protocol_of(port)))
    };
    let rules: Vec<&str> = ruleset.lines().map(|line| line.split('#').next().unwrap_or_default()).collect();
    if !rules.iter().any(|line| refuses(line)) {
        return Some(Firewall { on: false, allowed: true, blocked: false });
    }
    // The first rule that fits decides.
    let named = rules.iter().find(|line| names_port(line) && (refuses(line) || line.contains("accept")));
    match named {
        Some(rule) => Some(Firewall { on: true, allowed: !refuses(rule), blocked: refuses(rule) }),
        None if ruleset.contains("policy drop") => {
            Some(Firewall { on: true, allowed: false, blocked: false })
        }
        None => None,
    }
}

/// Firewalls the app can't read. While one runs, nothing here says what it does.
const OTHER_FIREWALLS: [&str; 7] =
    ["iptables", "ip6tables", "netfilter-persistent", "ferm", "shorewall", "firehol", "firewalld"];

/// An error means that it can't be told, not that there is none.
pub fn firewall(_exe: &Path) -> Result<Firewall> {
    let port = active_node_port();
    if let Some((_, found)) = active_firewall(port, &local_addresses()) {
        return Ok(found);
    }
    let unknown = || std::io::Error::other("a firewall is there that can't be read");
    // nftables on its own.
    if is_service_active("nftables") {
        return ask("nft", &["list", "ruleset"])
            .or_else(|| fs::read_to_string("/etc/nftables.conf").ok())
            .and_then(|ruleset| parse_nftables(&ruleset, port))
            .ok_or_else(unknown);
    }
    // Without systemd, which ones run isn't known either.
    if !has_command("systemctl") || any_service_active(&OTHER_FIREWALLS) {
        return Err(unknown());
    }
    Ok(Firewall { on: false, allowed: true, blocked: false })
}

/// Parses `nmcli -t -f GENERAL.CONNECTION,GENERAL.ZONE device show` output into a
/// map from connection name to firewall zone.
pub fn parse_nmcli_device_zones(stdout: &str) -> HashMap<String, String> {
    let mut zones = HashMap::new();
    let mut current_conn: Option<String> = None;
    for line in stdout.lines() {
        let trimmed = line.trim();
        if let Some(conn) = trimmed.strip_prefix("GENERAL.CONNECTION:") {
            let name = super::wifi::unescape_nmcli(conn.trim());
            if !name.is_empty() && name != "--" {
                current_conn = Some(name);
            } else {
                current_conn = None;
            }
        } else if let Some(zone) = trimmed.strip_prefix("GENERAL.ZONE:") {
            let zone_trimmed = zone.trim();
            if let Some(conn) = current_conn.take()
                && !zone_trimmed.is_empty()
                && zone_trimmed != "--"
            {
                zones.insert(conn, zone_trimmed.to_ascii_lowercase());
            }
        }
    }
    zones
}

/// Parses `nmcli -t -f DEVICE,NAME,TYPE,STATE connection show --active` output and combines it
/// with firewall zones from `device show`, marking `public` firewall zones as `trusted: false`.
pub fn parse_nmcli_active_networks(active_stdout: &str, zones: &HashMap<String, String>) -> Vec<Network> {
    let mut list = Vec::new();
    for line in active_stdout.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        // Split from the right: `...:TYPE:STATE`, and from the left: `DEVICE:NAME`.
        let Some((rest, state)) = trimmed.rsplit_once(':') else {
            continue;
        };
        let Some((dev_and_name, kind)) = rest.rsplit_once(':') else {
            continue;
        };
        let Some((device, raw_name)) = dev_and_name.split_once(':') else {
            continue;
        };
        if state != "activated" {
            continue;
        }
        if device == "lo"
            || kind == "loopback"
            || kind == "bridge"
            || kind == "tun"
            || kind == "wireguard"
            || super::wol::is_virtual_interface_name(device)
        {
            continue;
        }
        let name = super::wifi::unescape_nmcli(raw_name.trim());
        if name.is_empty() {
            continue;
        }
        let trusted =
            !zones.get(&name).is_some_and(|z| z.eq_ignore_ascii_case("public") || z.starts_with("public"));
        if !list.iter().any(|n: &Network| n.name == name) {
            list.push(Network { name, trusted });
        }
    }
    list
}

/// The interfaces with an IPv4 address, and the name of a VPN's.
fn interfaces_with_ipv4() -> (Vec<String>, Option<String>) {
    let (addresses, vpn) = ipv4_addresses();
    let mut names: Vec<String> = Vec::new();
    for (name, _) in addresses {
        if !names.contains(&name) {
            names.push(name);
        }
    }
    (names, vpn)
}

/// This PC's IPv4 addresses on its networks.
fn local_addresses() -> Vec<Ipv4Addr> {
    ipv4_addresses().0.into_iter().map(|(_, address)| address).collect()
}

/// Each IPv4 address on a network, with its interface, and the name of a VPN's.
fn ipv4_addresses() -> (Vec<(String, Ipv4Addr)>, Option<String>) {
    let mut found = Vec::new();
    let mut vpn = None;
    let mut ifap: *mut libc::ifaddrs = std::ptr::null_mut();

    // SAFETY: `getifaddrs` allocates and populates a linked list freed by `freeifaddrs`.
    if unsafe { libc::getifaddrs(&mut ifap) } == 0 && !ifap.is_null() {
        let mut cur = ifap;
        // SAFETY: iterating valid `ifaddrs` nodes before `freeifaddrs`.
        unsafe {
            while let Some(ifa) = cur.as_ref() {
                cur = ifa.ifa_next;
                if ifa.ifa_name.is_null() {
                    continue;
                }
                let flags = ifa.ifa_flags as i32;
                if (flags & libc::IFF_UP) == 0 || (flags & libc::IFF_LOOPBACK) != 0 {
                    continue;
                }
                let Ok(name) = std::ffi::CStr::from_ptr(ifa.ifa_name).to_str() else {
                    continue;
                };
                let lower = name.to_ascii_lowercase();
                if is_vpn(&lower) {
                    vpn.get_or_insert_with(|| name.to_string());
                    continue;
                }
                // A container's or a virtual machine's network is there without any other.
                if super::wol::is_virtual_interface_name(name) {
                    continue;
                }
                if !ifa.ifa_addr.is_null() && i32::from((*ifa.ifa_addr).sa_family) == libc::AF_INET {
                    let sin_addr = (*ifa.ifa_addr.cast::<libc::sockaddr_in>()).sin_addr.s_addr;
                    let ip = Ipv4Addr::from(u32::from_be(sin_addr));
                    if !ip.is_loopback() && !ip.is_link_local() && !ip.is_unspecified() {
                        found.push((name.to_string(), ip));
                    }
                }
            }
            libc::freeifaddrs(ifap);
        }
    }

    (found, vpn)
}

pub fn networks() -> Result<Vec<Network>> {
    let nmcli = |args: &[&str]| super::wifi::nmcli(args, std::time::Duration::from_secs(5));
    let active = nmcli(&["-t", "-f", "DEVICE,NAME,TYPE,STATE", "connection", "show", "--active"]);
    if let Some(active_str) = active {
        let zones = nmcli(&["-t", "-f", "GENERAL.CONNECTION,GENERAL.ZONE", "device", "show"])
            .map(|out| parse_nmcli_device_zones(&out))
            .unwrap_or_default();
        let parsed = parse_nmcli_active_networks(&active_str, &zones);
        if !parsed.is_empty() {
            return Ok(parsed);
        }
    }

    let (ipv4_ifaces, _) = interfaces_with_ipv4();
    let list = ipv4_ifaces.into_iter().map(|name| Network { name, trusted: true }).collect();
    Ok(list)
}

pub fn adapters() -> Adapters {
    let (ipv4_ifaces, mut vpn) = interfaces_with_ipv4();
    let local_address = !ipv4_ifaces.is_empty();

    if vpn.is_none()
        && let Ok(entries) = fs::read_dir("/sys/class/net")
    {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            let state = fs::read_to_string(entry.path().join("operstate"))
                .unwrap_or_default()
                .trim()
                .to_ascii_lowercase();
            if (state == "up" || state == "unknown") && is_vpn(&name.to_ascii_lowercase()) {
                vpn = Some(name);
                break;
            }
        }
    }

    Adapters { local_address, vpn }
}

/// Returns the names of optional session-relevant helper commands that are not
/// currently installed on `PATH` (`wl-copy`/`wl-paste` on Wayland, `xclip` on
/// X11, and `xdg-open`).
pub fn missing_tools() -> Vec<&'static str> {
    let mut missing = Vec::new();
    if std::env::var_os("WAYLAND_DISPLAY").is_some_and(|v| !v.is_empty()) {
        for tool in ["wl-copy", "wl-paste"] {
            if !has_command(tool) {
                missing.push(tool);
            }
        }
    }
    if std::env::var_os("DISPLAY").is_some_and(|v| !v.is_empty()) && !has_command("xclip") {
        missing.push("xclip");
    }
    if !has_command("xdg-open") {
        missing.push("xdg-open");
    }
    missing
}

fn session_dbus_has_owner(bus_name: &str) -> bool {
    super::non_tokio(|| {
        let Ok(conn) = super::session_bus() else {
            return false;
        };
        super::dbus_name_has_owner(&conn, bus_name)
    })
}

/// What to do about [`linux_checks`]' `linux-fuse`.
pub fn fuse_hint() -> String {
    crate::i18n::tr!("Doctor", "Install fuse3 to browse your phone's files in your file manager.")
}

/// Linux-specific checks for features that need something installed or
/// allowed first: `(id, title, ok, detail, fix)`. These don't stop the phone
/// from connecting; the Doctor lists them after the connection checks. Each asks
/// what the feature itself asks: a program that's installed isn't one that works.
pub fn linux_checks() -> Vec<(String, String, bool, String, Option<&'static str>)> {
    use crate::i18n::tr;
    let mut out = Vec::new();
    let mut check =
        |id: &str, ok: bool, ready: String, needs: String, how: String, fix: Option<&'static str>| {
            out.push((
                id.to_owned(),
                if ok { ready } else { needs },
                ok,
                if ok { String::new() } else { how },
                fix.filter(|_| !ok),
            ));
        };

    // Phones reach the PC, but LocalSend has a port of its own.
    if localsend_on()
        && let Some((_, found)) = active_firewall(LOCALSEND_PORT, &local_addresses())
    {
        let elsewhere = if found.allowed { None } else { closed_elsewhere_for(LOCALSEND_PORT) };
        check(
            "linux-localsend-firewall",
            found.allowed,
            tr!("Doctor", "The firewall lets LocalSend devices send to this PC"),
            tr!("Doctor", "The firewall blocks files from LocalSend devices"),
            match elsewhere {
                Some(address) => crate::doctor::closed_network(&address.to_string(), "TCP", LOCALSEND_PORT),
                None => tr!("Doctor", "Allow NectarLink here again: it opens LocalSend's port (53317) too."),
            },
            Some(if elsewhere.is_some() { "firewall-settings" } else { "firewall" }),
        );
    }

    // GNOME hides tray icons unless the AppIndicator extension is on.
    let desktop = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default();
    if desktop.to_ascii_uppercase().contains("GNOME") && !crate::settings::hide_tray_icon() {
        check(
            "linux-appindicator",
            session_dbus_has_owner("org.kde.StatusNotifierWatcher"),
            tr!("Doctor", "NectarLink is in the top bar"),
            tr!("Doctor", "NectarLink can't show its icon in the top bar"),
            tr!(
                "Doctor",
                "Install the AppIndicator extension (gnome-shell-extension-appindicator), then turn it on in Extensions."
            ),
            None,
        );
    }

    check(
        "linux-remote-input",
        super::input::controls_everything(),
        tr!("Doctor", "Your phone can control this PC"),
        tr!("Doctor", "Your phone can't control this PC yet"),
        tr!("Doctor", "Needs the desktop portal (xdg-desktop-portal) or access to /dev/uinput."),
        None,
    );
    check(
        "linux-gamepad",
        crate::gamepad::is_supported() && super::pen::is_available(),
        tr!("Doctor", "Your phone's gamepad and pen work here"),
        tr!("Doctor", "Your phone's gamepad and pen don't work here yet"),
        tr!(
            "Doctor",
            "They need access to /dev/uinput, which the .deb, the .rpm and the one-command install set up. Restart your PC after installing one."
        ),
        None,
    );

    let fuse = Path::new("/dev/fuse").exists() && (has_command("fusermount3") || has_command("fusermount"));
    check(
        "linux-fuse",
        fuse && !super::storage::refused_to_mount(),
        tr!("Doctor", "Phone storage can open in your file manager"),
        tr!("Doctor", "Phone storage needs one more step"),
        if fuse {
            tr!(
                "Doctor",
                "fuse3 is installed, but Linux didn't let it open your phone's folder. That's usual in a container."
            )
        } else {
            fuse_hint()
        },
        None,
    );

    // What plays sound here (the phone's, calls, alerts), and what records
    // this PC's sound for Phone as speaker: the volume tools (pactl, wpctl)
    // do neither, so they alone don't make it ready (#1263).
    check(
        "linux-audio",
        super::audio_out::BACKENDS.into_iter().any(has_command),
        tr!("Doctor", "Sound is ready"),
        tr!("Doctor", "Calls and alerts can't play sound yet"),
        tr!("Doctor", "Install pipewire-pulse (or pulseaudio-utils) for call audio and Find my PC."),
        None,
    );
    check(
        "linux-pc-sound",
        has_command("parec") || has_command("pw-record"),
        tr!("Doctor", "Your phone can play this PC's sound"),
        tr!("Doctor", "Your phone can't play this PC's sound yet"),
        tr!("Doctor", "Install pulseaudio-utils or pipewire-bin."),
        None,
    );

    // Sharing this PC's screen on Wayland goes through the ScreenCast portal
    // and GStreamer's PipeWire source; on X11 it reads the screen directly.
    if std::env::var_os("WAYLAND_DISPLAY").is_some_and(|v| !v.is_empty()) {
        let (pipewire_plugin, gstreamer_tools) = screen_packages(has_command);
        check(
            "linux-screencast",
            super::input::portal_offers("org.freedesktop.portal.ScreenCast", "AvailableSourceTypes")
                && crate::pc_mirror::pipewire_capture_installed(),
            tr!("Doctor", "Your phone can show this PC's screen"),
            tr!("Doctor", "Showing this PC's screen needs one more step"),
            tr!(
                "Doctor",
                "Install gstreamer1.0-pipewire and gstreamer1.0-tools, and the desktop portal (xdg-desktop-portal) if it's missing."
            )
            .replace("gstreamer1.0-pipewire", pipewire_plugin)
            .replace("gstreamer1.0-tools", gstreamer_tools),
            None,
        );
    }

    check(
        "linux-v4l2loopback",
        super::vcam::is_registered(),
        tr!("Doctor", "Phone as webcam is ready"),
        tr!("Doctor", "Phone as webcam needs one more step"),
        tr!(
            "Doctor",
            "Install v4l2loopback-dkms, then set up the virtual camera add-on in Settings › Camera."
        ),
        None,
    );

    out
}

const PRIVATE_NETWORKS: [&str; 3] = ["192.168.0.0/16", "10.0.0.0/8", "172.16.0.0/12"];
const LINK_LOCAL: &str = "fe80::/10";

/// The ports to open: the one in use, and LocalSend's while it's on.
fn ports_to_open(node: NodePorts, localsend: bool) -> Vec<u16> {
    let mut ports = vec![node.main];
    if localsend {
        ports.push(LOCALSEND_PORT);
    }
    ports
}

/// Each rule to add: a network, a port and its protocol. `ipv6` is a port only
/// used over IPv6.
fn rules_to_add(ports: &[u16], ipv6: Option<u16>) -> Vec<(&'static str, u16, &'static str)> {
    let mut rules = Vec::new();
    for network in PRIVATE_NETWORKS.into_iter().chain([LINK_LOCAL]) {
        for port in ports.iter().copied().chain(ipv6.filter(|_| network == LINK_LOCAL)) {
            rules.push((network, port, "tcp"));
            rules.push((network, port, "udp"));
        }
        rules.push((network, MDNS_PORT, "udp"));
    }
    rules
}

/// Put before the rules that are there, since the first that fits decides and
/// that may be one that denies. The IPv6 ones fail where ufw has IPv6 turned
/// off, and then nothing comes in that way anyway.
pub fn build_ufw_fix_script(ports: &[u16], ipv6: Option<u16>) -> String {
    rules_to_add(ports, ipv6)
        .into_iter()
        .map(|(network, port, protocol)| {
            let may_fail = if network == LINK_LOCAL { " || true" } else { "" };
            format!("ufw prepend allow from {network} to any port {port} proto {protocol}{may_fail}\n")
        })
        .collect()
}

/// Added for good and to the running firewall, instead of reloading it, which
/// would drop what other programs (Docker, say) added while it runs. In each of
/// `zones`, or the default one without any.
pub fn build_firewalld_fix_script(ports: &[u16], ipv6: Option<u16>, zones: &[String]) -> String {
    let zones: Vec<String> = match zones {
        [] => vec![String::new()],
        zones => zones.iter().map(|zone| format!("--zone={zone} ")).collect(),
    };
    zones
        .iter()
        .flat_map(|zone| rules_to_add(ports, ipv6).into_iter().map(move |rule| (zone, rule)))
        .map(|(zone, (network, port, protocol))| {
            let family = if network == LINK_LOCAL { "ipv6" } else { "ipv4" };
            let rule = format!(
                "--add-rich-rule='rule family=\"{family}\" source address=\"{network}\" port port=\"{port}\" protocol=\"{protocol}\" accept'"
            );
            // Refused where IPv6 is off, and then nothing comes in that way anyway.
            let may_fail = if network == LINK_LOCAL { " || true" } else { "" };
            format!("firewall-cmd --permanent {zone}{rule}{may_fail}\nfirewall-cmd {zone}{rule}{may_fail}\n")
        })
        .collect()
}

pub fn fix_firewall(_exe: &Path) -> Result<bool> {
    let node = NodePorts::in_use();
    let mut ports = ports_to_open(node, localsend_on());
    let script = match active_firewall(node.main, &[]) {
        Some((Kind::Ufw, _)) => build_ufw_fix_script(&ports, node.ipv6),
        Some((Kind::Firewalld, _)) => build_firewalld_fix_script(&ports, node.ipv6, &firewalld_zones()),
        None => return Ok(false),
    };
    ports.extend(node.ipv6);
    Ok(open_noted(&opened_file(), &ports, || match super::elevated::run_script(&script, &[]) {
        Ok(0) => Some(true),
        result => {
            tracing::warn!(?result, "the firewall rules weren't added");
            // An error means that nothing ran: the question was turned down, say.
            result.is_ok().then_some(false)
        }
    }))
}

pub fn open_firewall_settings() -> bool {
    super::shell::open_first(&[
        ("gufw", &[]),
        ("firewall-config", &[]),
        ("plasma-firewall", &[]),
        ("systemsettings", &["kcm_firewall"]),
        ("gnome-control-center", &["network"]),
    ])
}

pub fn open_network_settings() -> bool {
    super::shell::open_first(&[
        ("nm-connection-editor", &[]),
        ("gnome-control-center", &["network"]),
        ("systemsettings", &["kcm_networkmanagement"]),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_missing_package_has_the_name_it_has_here() {
        assert_eq!(screen_packages(|cmd| cmd == "pacman").0, "gst-plugin-pipewire");
        assert_eq!(screen_packages(|cmd| cmd == "dnf").0, "pipewire-gstreamer");
        assert_eq!(screen_packages(|cmd| cmd == "apt-get").0, "gstreamer1.0-pipewire");
        // The text these names are put into still has Debian's in English.
        let source = include_str!("doctor.rs");
        assert!(source.contains("Install gstreamer1.0-pipewire and gstreamer1.0-tools, and"));
    }

    #[test]
    fn vpn_interfaces_by_name() {
        for name in ["tun0", "wg0", "tailscale0", "nordlynx", "ppp0", "ztabcdef", "tap1"] {
            assert!(is_vpn(name), "{name}");
        }
        for name in ["wlan0", "eth0", "enp3s0", "docker0", "virbr0"] {
            assert!(!is_vpn(name), "{name}");
        }
    }

    #[test]
    fn parses_ufw_inactive_active_allowed_and_blocked() {
        assert_eq!(
            parse_ufw_status("Status: inactive\n"),
            Some(Firewall { on: false, allowed: true, blocked: false })
        );

        let allowed_output = "\
Status: active

To                         Action      From
--                         ------      ----
22/tcp                     ALLOW       Anywhere
7718/tcp                   ALLOW       Anywhere
7718/udp                   ALLOW       Anywhere
";
        assert_eq!(
            parse_ufw_status(allowed_output),
            Some(Firewall { on: true, allowed: true, blocked: false })
        );

        let combined_allowed_output = "\
Status: active

To                         Action      From
--                         ------      ----
7718                       ALLOW       Anywhere
";
        assert_eq!(
            parse_ufw_status(combined_allowed_output),
            Some(Firewall { on: true, allowed: true, blocked: false })
        );

        let subnet_scoped_allowed_output = "\
Status: active

To                         Action      From
--                         ------      ----
7718/tcp                   ALLOW       192.168.0.0/16
7718/udp                   ALLOW       192.168.0.0/16
5353/udp                   ALLOW       192.168.0.0/16
";
        assert_eq!(
            parse_ufw_status(subnet_scoped_allowed_output),
            Some(Firewall { on: true, allowed: true, blocked: false })
        );

        let blocked_output = "\
Status: active

To                         Action      From
--                         ------      ----
7718/udp                   DENY        Anywhere
";
        assert_eq!(
            parse_ufw_status(blocked_output),
            Some(Firewall { on: true, allowed: false, blocked: true })
        );

        let unconfigured_active = "\
Status: active

To                         Action      From
--                         ------      ----
22/tcp                     ALLOW       Anywhere
";
        assert_eq!(
            parse_ufw_status(unconfigured_active),
            Some(Firewall { on: true, allowed: false, blocked: false })
        );

        assert_eq!(parse_ufw_status("ufw: command not found"), None);
    }

    #[test]
    fn parses_firewalld_running_ports_and_scoped_rich_rules() {
        assert_eq!(
            parse_firewalld_output("not running\n", ""),
            Firewall { on: false, allowed: true, blocked: false }
        );
        assert_eq!(
            parse_firewalld_output("running\n", "80/tcp 443/tcp\n"),
            Firewall { on: true, allowed: false, blocked: false }
        );
        assert_eq!(
            parse_firewalld_output("running\n", "5353/udp 7718/tcp 7718/udp\n"),
            Firewall { on: true, allowed: true, blocked: false }
        );

        let rich = "rule family=\"ipv4\" source address=\"192.168.0.0/16\" port port=\"49152\" protocol=\"udp\" accept\n";
        assert_eq!(
            parse_firewalld_output_for_port("running\n", "", rich, 49152, &[]),
            Firewall { on: true, allowed: true, blocked: false }
        );
    }

    #[test]
    fn builds_scoped_ufw_and_firewalld_scripts_with_dynamic_port() {
        let node = NodePorts::parse("45678 45679");
        let ports = ports_to_open(node, true);
        assert_eq!(ports, [45678, 53317], "only what's used");

        let ufw = build_ufw_fix_script(&ports, node.ipv6);
        assert!(ufw.contains("from fe80::/10 to any port 45679 proto udp"));
        assert!(!ufw.contains("from 10.0.0.0/8 to any port 45679"));
        for port in ports {
            assert!(
                ufw.contains(&format!("ufw prepend allow from 10.0.0.0/8 to any port {port} proto tcp\n"))
            );
        }
        assert!(ufw.contains("port 5353 proto udp\n"));
        // Only the IPv6 rules may fail.
        assert!(ufw.lines().all(|l| l.contains("fe80::/10") == l.ends_with("|| true")), "{ufw}");

        let firewalld = build_firewalld_fix_script(&[7718, 45678], None, &[]);
        let rule = "--add-rich-rule='rule family=\"ipv4\" source address=\"192.168.0.0/16\" port port=\"7718\" protocol=\"tcp\" accept'";
        assert!(firewalld.contains(&format!("firewall-cmd --permanent {rule}\nfirewall-cmd {rule}\n")));
        assert!(firewalld.contains("port=\"45678\""));
        assert!(firewalld.contains("family=\"ipv6\" source address=\"fe80::/10\""));
        assert!(!firewalld.contains("--reload"));
        assert!(firewalld.lines().all(|l| l.contains("fe80::/10") == l.ends_with("|| true")), "{firewalld}");
        let zones = ["home".to_owned(), "work".to_owned()];
        let firewalld = build_firewalld_fix_script(&[7718], None, &zones);
        assert!(firewalld.contains(&format!("firewall-cmd --permanent --zone=work {rule}\n")));
        assert!(firewalld.contains(&format!("firewall-cmd --zone=home {rule}\n")));
    }

    #[test]
    fn port_ranges_and_lists_count() {
        assert!(covers("1025-65535/udp", 7718, "udp") && !covers("1025-65535/udp", 7718, "tcp"));
        assert!(covers("80,7000:8000/tcp", 7718, "tcp"));
        assert!(covers("7718", 7718, "udp"));
        for other in ["7719-8000", "77180", "Anywhere", "", "7718-", "8000-7000/udp"] {
            assert!(!covers(other, 7718, "udp"), "{other}");
        }
        let ufw = "Status: active\n7000:8000/tcp ALLOW Anywhere\n7000:8000/udp ALLOW Anywhere\n";
        assert!(parse_ufw_status_for_port(ufw, 7718, &[]).unwrap().allowed);
    }

    #[test]
    fn nftables_says_yes_or_no_only_when_its_rules_do() {
        let read = |rules: &str| {
            parse_nftables(&format!("table inet filter {{\n chain input {{\n{rules}\n }}\n}}\n"), 7718)
        };
        let is = |on, allowed, blocked| Some(Firewall { on, allowed, blocked });
        assert_eq!(read("type filter hook input priority 0; policy accept;"), is(false, true, false));
        let drops = "type filter hook input priority 0; policy drop;";
        assert_eq!(read(drops), is(true, false, false));
        for open in ["udp dport 7718 accept", "udp dport { 53, 7000-8000 } accept", "th dport 7718 accept"] {
            assert_eq!(read(&format!("{drops}\n{open}")), is(true, true, false), "{open}");
        }
        for not in ["tcp dport 7718 accept", "udp dport 77180 accept", "# udp dport 7718 accept"] {
            assert_eq!(read(&format!("{drops}\n{not}")), is(true, false, false), "{not}");
        }
        assert_eq!(read("udp dport 7718 drop\nudp dport 7718 accept"), is(true, false, true));
        assert_eq!(read("ip saddr 192.168.0.0/16 accept\nmeta l4proto udp reject"), None, "can't tell");
    }

    #[test]
    fn a_firewalld_zone_is_read_whole() {
        // Fedora Workstation's own, which lets every phone in.
        let workstation = "\
FedoraWorkstation (default, active)
  target: default
  interfaces: wlp2s0
  services: dhcpv6-client samba-client ssh
  ports: 1025-65535/udp 1025-65535/tcp
  forward-ports: 
  source-ports: 
  rich rules: 
";
        let open = Firewall { on: true, allowed: true, blocked: false };
        let closed = Firewall { on: true, allowed: false, blocked: false };
        assert_eq!(parse_firewalld_zone(workstation, 7718, &[]), open);
        assert_eq!(parse_firewalld_zone(workstation, LOCALSEND_PORT, &[]), open);
        let public = "public\n  target: default\n  ports: \n  source-ports: 7718/udp\n  rich rules: \n";
        assert_eq!(parse_firewalld_zone(public, 7718, &[]), closed);
        let ours = "\trule family=\"ipv4\" source address=\"10.0.0.0/8\" port port=\"7718\" protocol=\"udp\" accept\n";
        assert_eq!(parse_firewalld_zone(&format!("{public}{ours}"), 7718, &[]), open);
        // NectarLink doesn't come in over TCP.
        assert_eq!(
            parse_firewalld_zone(&format!("{public}{}", ours.replace("udp", "tcp")), 7718, &[]),
            closed
        );
        let refused = format!("{workstation}{}", ours.replace("accept", "reject"));
        assert_eq!(
            parse_firewalld_zone(&refused, 7718, &[]),
            Firewall { on: true, allowed: false, blocked: true }
        );
        assert_eq!(parse_firewalld_zone("trusted\n  target: ACCEPT\n  ports: \n", 7718, &[]), open);
    }

    #[test]
    fn the_zones_that_count_are_the_ones_of_the_networks_in_use() {
        let active = "docker\n  interfaces: docker0\nhome\n  interfaces: wlp2s0 enp3s0\npublic (default)\n  interfaces: eth1\n";
        let zones = |interfaces: &[&str]| {
            let interfaces: Vec<String> = interfaces.iter().map(|name| (*name).to_owned()).collect();
            zones_of(active, "public\n", &interfaces)
        };
        assert_eq!(zones(&["wlp2s0", "enp3s0"]), ["home"]);
        assert_eq!(zones(&["wlp2s0", "usb0"]), ["home", "public"]);
        assert_eq!(zones(&[]), ["public"]);
        assert!(zones_of("a;b\n  interfaces: x\n", "", &["x".to_owned()]).is_empty());
    }

    #[test]
    fn reads_the_ports_the_core_remembers() {
        let ports = |main, ipv6| NodePorts { main, ipv6 };
        assert_eq!(NodePorts::parse("51234"), ports(51234, None));
        // Two with "Connect over mobile data" on.
        assert_eq!(NodePorts::parse("51234 51235\n"), ports(51234, Some(51235)));
        assert_eq!(NodePorts::parse("7718 7718"), ports(7718, None));
        assert_eq!(NodePorts::parse(""), ports(DEFAULT_PORT, None));
        assert_eq!(NodePorts::parse("0 x"), ports(DEFAULT_PORT, None));
    }

    #[test]
    fn ports_opened_before_stay_noted_for_the_uninstaller() {
        let dir = tempfile::tempdir().unwrap();
        let note = dir.path().join("note");
        fs::write(&note, opened_note("7718\n53317\n", &[51234])).unwrap();
        assert_eq!(fs::read_to_string(&note).unwrap(), "51234\nearlier 7718\nearlier 53317\n");
        assert!(was_opened(&note, None, 51234));
        assert!(!was_opened(&note, None, 7718), "nobody looked whether it still is");
        let again = opened_note(&fs::read_to_string(&note).unwrap(), &[7718]);
        assert_eq!(again, "7718\nearlier 51234\nearlier 53317\n");
    }

    #[test]
    fn ports_are_noted_before_they_are_opened_and_counted_only_after() {
        let dir = tempfile::tempdir().unwrap();
        let note = dir.path().join("note");
        fs::write(&note, "7718\n").unwrap();
        let read = || fs::read_to_string(&note).unwrap();

        let opened = open_noted(&note, &[51234, 53317], || {
            assert_eq!(read(), "earlier 51234\nearlier 53317\nearlier 7718\n");
            assert!(!was_opened(&note, None, 51234));
            Some(true)
        });
        assert!(opened && was_opened(&note, None, 51234));
        assert_eq!(read(), "51234\n53317\nearlier 7718\n");

        // Stopped half way: the uninstaller has them all to close.
        assert!(!open_noted(&note, &[40000], || Some(false)));
        assert_eq!(read(), "earlier 40000\nearlier 51234\nearlier 53317\nearlier 7718\n");
    }

    #[test]
    fn a_question_turned_down_leaves_the_note_as_it_was() {
        let dir = tempfile::tempdir().unwrap();
        let note = dir.path().join("note");
        assert!(!open_noted(&note, &[7718], || None));
        assert!(!note.exists(), "nothing was opened");
        fs::write(&note, "7718\n").unwrap();
        let then = SystemTime::now() - Duration::from_secs(3600);
        fs::File::options().write(true).open(&note).unwrap().set_modified(then).unwrap();
        assert!(!open_noted(&note, &[51234], || None));
        assert_eq!(fs::read_to_string(&note).unwrap(), "7718\n");
        let age = fs::metadata(&note).unwrap().modified().unwrap().elapsed().unwrap();
        assert!(age > Duration::from_secs(3000), "and as old: {age:?}");
    }

    #[test]
    fn a_rule_counts_only_on_the_networks_its_for() {
        let at = |address: &str| -> Vec<Ipv4Addr> { vec![address.parse().unwrap()] };
        let (home, campus) = (at("192.168.1.20"), at("134.100.4.7"));
        let both = [home.clone(), campus.clone()].concat();
        let rules: String = PRIVATE_NETWORKS.map(|net| format!("7718/udp ALLOW {net}\n")).concat();
        let ufw = |more: &str, here: &[Ipv4Addr]| {
            parse_ufw_status_for_port(&format!("Status: active\n{more}{rules}"), 7718, here).unwrap()
        };
        assert!(ufw("", &home).allowed && ufw("", &at("10.1.2.3")).allowed && ufw("", &[]).allowed);
        for here in [&campus, &both, &at("100.64.3.2"), &at("172.32.0.1")] {
            let found = ufw("", here);
            assert!(!found.allowed && !found.blocked, "{here:?}");
        }
        assert!(ufw("7718/udp ALLOW Anywhere\n", &both).allowed);
        assert!(ufw("7718/udp ALLOW IN 134.100.0.0/16\n", &both).allowed);
        assert!(!ufw("7718/udp (v6) ALLOW Anywhere (v6)\n", &campus).allowed, "another kind of network");
        assert!(!ufw("7718/udp DENY 134.100.0.0/16\n", &home).blocked);
        assert!(ufw("7718/udp DENY 134.100.0.0/16\n", &both).blocked);

        let rich = |net: &str, what: &str| {
            format!(
                "\trule family=\"ipv4\" source address=\"{net}\" port port=\"7718\" protocol=\"udp\" {what}\n"
            )
        };
        let ours: String = PRIVATE_NETWORKS.map(|net| rich(net, "accept")).concat();
        let zone = |ports: &str, rules: &str, here: &[Ipv4Addr]| {
            parse_firewalld_zone(&format!("public\n  ports: {ports}\n  rich rules: \n{rules}"), 7718, here)
        };
        assert!(zone("", &ours, &home).allowed);
        assert!(!zone("", &ours, &campus).allowed && !zone("", &ours, &both).allowed);
        assert!(zone("7718/udp", &ours, &campus).allowed);
        let refused = format!("{ours}{}", rich("134.100.0.0/16", "reject"));
        assert!(zone("7718/udp", &refused, &both).blocked && !zone("", &refused, &home).blocked);
    }

    #[test]
    fn home_networks_are_the_ones_the_rules_open() {
        let home = |address: &str| is_home(&address.parse().unwrap());
        assert!(["192.168.0.1", "10.255.0.1", "172.16.0.1", "172.31.9.9"].into_iter().all(home));
        assert!(!["172.32.0.1", "100.64.0.1", "8.8.8.8", "192.169.0.1"].into_iter().any(home));
        assert_eq!(network_has("0.0.0.0/0", "8.8.8.8".parse().unwrap()), Some(true));
        assert_eq!(network_has("fe80::/10", "8.8.8.8".parse().unwrap()), None);
    }

    #[test]
    fn a_note_of_opened_ports_is_for_those_ports_and_until_the_rules_change() {
        let dir = tempfile::tempdir().unwrap();
        let (note, rules) = (dir.path().join("note"), dir.path().join("user.rules"));
        assert!(!was_opened(&note, Some(&rules), 7718));
        fs::write(&rules, "").unwrap();
        fs::write(&note, "7718\n53317\n").unwrap();
        assert!(was_opened(&note, Some(&rules), 7718));
        assert!(!was_opened(&note, Some(&rules), 45678), "another port");

        let later = SystemTime::now() + Duration::from_secs(60);
        fs::File::options().write(true).open(&rules).unwrap().set_modified(later).unwrap();
        assert!(!was_opened(&note, Some(&rules), 7718));
        assert!(was_opened(&note, None, 7718));
    }

    #[test]
    fn a_rule_that_denies_after_ours_blocks_nothing() {
        let ours = "7718/tcp ALLOW 10.0.0.0/8\n7718/udp ALLOW 10.0.0.0/8\n";
        let deny = "7718 DENY Anywhere\n";
        let after = parse_ufw_status_for_port(&format!("Status: active\n{ours}{deny}"), 7718, &[]).unwrap();
        assert!(after.allowed && !after.blocked);
        let before = parse_ufw_status_for_port(&format!("Status: active\n{deny}{ours}"), 7718, &[]).unwrap();
        assert!(before.blocked && !before.allowed);
    }

    #[test]
    fn a_rule_for_another_port_doesnt_count() {
        let ufw = "Status: active\n\n7718/tcp ALLOW Anywhere\n7718/udp ALLOW Anywhere\n";
        assert!(parse_ufw_status_for_port(ufw, 7718, &[]).unwrap().allowed);
        assert!(!parse_ufw_status_for_port(ufw, 45678, &[]).unwrap().allowed);
        assert!(!parse_firewalld_output_for_port("running", "7718/tcp", "", 45678, &[]).allowed);
    }

    #[test]
    fn parses_nmcli_networks_and_marks_public_zone_untrusted() {
        let dev_show = "\
GENERAL.CONNECTION:Cafe\\:Free
GENERAL.ZONE:public

GENERAL.CONNECTION:Home WiFi
GENERAL.ZONE:home
";
        let zones = parse_nmcli_device_zones(dev_show);
        let active = "\
wlan0:Cafe\\:Free:802-11-wireless:activated
eth0:Home WiFi:802-3-ethernet:activated
lo:lo:loopback:activated
tun0:wg0:tun:activated
";
        let nets = parse_nmcli_active_networks(active, &zones);
        assert_eq!(
            nets,
            vec![
                Network { name: "Cafe:Free".into(), trusted: false },
                Network { name: "Home WiFi".into(), trusted: true },
            ]
        );
    }

    fn parse_ufw_status(output: &str) -> Option<Firewall> {
        parse_ufw_status_for_port(output, DEFAULT_PORT, &[])
    }

    fn parse_firewalld_output(state: &str, ports: &str) -> Firewall {
        parse_firewalld_output_for_port(state, ports, "", DEFAULT_PORT, &[])
    }
}
