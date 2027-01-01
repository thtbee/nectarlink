// SPDX-License-Identifier: MPL-2.0
//! Which adb device is a paired phone, for what the user runs on that phone through this
//! PC's adb (#1733). The phone's app says so itself, asked through adb's shell as for a
//! tunnel ([`ask_app`]), and signs its answer with the phone's key ([`signature`]): a serial,
//! a model, an address or a name anything could print never decides it.

use std::collections::HashSet;

use nectarlink_adb::{AdbDevice, AdbError, WirelessPhone};

use super::{signature::signed_by, *};
use crate::adb_proof::place;

/// How long looking for one phone may take, with everything it asks.
const FIND_LIMIT: Duration = Duration::from_secs(45);
/// Where adb listens on a phone that has it on for the network the old way: `adb tcpip 5555`,
/// or "ADB over network" in some systems' Developer options. Nothing announces it.
const USUAL_PORT: u16 = 5555;
/// The most addresses tried in one go: one that never answers takes seconds.
const MAX_TRIED: usize = 3;
/// How long a phone adb just connected to may take to come online in its list.
const ONLINE_LIMIT: Duration = Duration::from_secs(3);
/// How long one address may take when adb connects again by itself ([`connect_again`]).
const AGAIN_LIMIT: Duration = Duration::from_secs(12);

/// An adb device that proved to be a paired phone.
#[derive(Clone, PartialEq, Eq)]
pub struct ProvedAdb {
    /// What adb calls it. Two devices can have the same: it's never what picks one.
    pub serial: String,
    /// The adb server it's on.
    pub server: SocketAddr,
    /// Over Wi-Fi rather than a cable.
    pub wireless: bool,
    /// adb's number for this one connection to it: `adb -t <transport>`. The server never
    /// uses it again, so the same number is the same phone, where a serial that's an address
    /// could be another's.
    pub transport: u64,
}

impl std::fmt::Debug for ProvedAdb {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Never the serial (see `shown_serial`).
        f.debug_struct("ProvedAdb").field("serial", &shown_serial(&self.serial)).finish_non_exhaustive()
    }
}

impl ProvedAdb {
    fn of(server: SocketAddr, device: &AdbDevice, transport: u64) -> Self {
        ProvedAdb {
            serial: device.serial.clone(),
            server,
            wireless: nectarlink_adb::is_network_serial(&device.serial),
            transport,
        }
    }

    /// Whether `device` is still the connection this was proved over.
    fn is(&self, device: &AdbDevice) -> bool {
        device.is_online() && device.serial == self.serial && device.transport() == Some(self.transport)
    }
}

/// What this PC's adb knows of a paired phone.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AdbPhone {
    /// adb reaches it, and it proved to be that phone.
    Ready(ProvedAdb),
    /// This PC doesn't use adb, or isn't paired with that phone.
    Off,
    /// No adb server answers.
    NoServer,
    /// A phone in adb hasn't allowed this PC yet.
    Unauthorized,
    /// This PC's user may not open the phone's USB device (Linux, without udev rules).
    NoPermissions,
    /// A phone in adb didn't say which one it is: locked since it started, or no NectarLink.
    NoAnswer,
    /// The phone's NectarLink is from before it could sign its answer, or a phone in adb has
    /// one from before it could answer at all.
    OlderApp,
    /// The adb server is from before it numbered its connections, so a command couldn't be
    /// kept to the phone that proved itself.
    OldAdb,
    /// A phone in adb doesn't answer adb.
    Offline,
    /// Wireless debugging is on, but adb on this PC isn't paired with the phone.
    WirelessRefused,
    /// adb doesn't list it.
    NotThere,
}

/// How to look for a phone in this PC's adb ([`crate::Node::adb_phone_by`]).
#[derive(Debug, Clone, Default)]
pub struct AdbLook {
    /// What an earlier look gave: enough while adb still has that same connection.
    pub proved: Option<ProvedAdb>,
    /// Have adb connect to the phone where it found its Wireless debugging, at an address
    /// that's known to be the phone's.
    pub may_connect: bool,
    /// Have it connect here too: where the phone proved itself before, or what the user typed.
    pub addrs: Vec<SocketAddr>,
    /// And to port 5555 of the phone's addresses on this network. The user asked to connect.
    pub usual_port: bool,
    /// With both there, Wi-Fi rather than the cable, or the other way round.
    pub wireless: Option<bool>,
}

/// How pairing this PC's adb with a phone went ([`crate::Node::adb_pair`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AdbPairing {
    Paired,
    /// Another code, or nobody shows one there.
    Refused,
    /// The phone's pairing screen isn't found on this network: its address is needed.
    NotFound,
    /// No adb server answers, or one that can't pair.
    NoServer,
}

/// Whose an adb forward is that another command would take away.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ForwardOwner {
    /// NectarLink's own tunnel over the cable.
    NectarLink,
    /// Another device's.
    OtherDevice,
}

/// Finds `phone` in this PC's adb and has it prove itself, by `how`. Nothing is turned on or
/// paired on the phone; at port 5555 it can ask whether this PC may use its debugging.
pub(crate) async fn find_phone(shared: &Shared, phone: DeviceId, how: &AdbLook) -> AdbPhone {
    let Some(server) = shared.adb_server else { return AdbPhone::Off };
    if !shared.store.is_paired(&phone).unwrap_or(false) {
        return AdbPhone::Off;
    }
    let find = async {
        let Ok(devices) = nectarlink_adb::list_devices(server).await else { return AdbPhone::NoServer };
        if let Some(proved) = &how.proved
            && proved.server == server
            && devices.iter().any(|device| proved.is(device))
        {
            return AdbPhone::Ready(proved.clone());
        }
        if devices.iter().any(|device| device.transport().is_none()) {
            return AdbPhone::OldAdb;
        }
        let known = known_serial(shared, &phone);
        let ips = known_ips(shared, &phone);

        let mut look = Look::new(shared, server, phone, how.wireless);
        if let Some(found) = look.among(&devices, known.as_deref(), &ips).await {
            return AdbPhone::Ready(found);
        }
        let usual: Vec<IpAddr> =
            ips.iter().copied().filter(|ip| how.usual_port && shared.is_lan_peer_ip(&phone, *ip)).collect();
        let tries = to_try(&how.addrs, &usual, &devices);
        let tried = !tries.is_empty();
        for addr in tries {
            if let Some(found) = look.at(addr, &devices, &ips).await {
                return AdbPhone::Ready(found);
            }
        }
        let mut refused = false;
        if how.may_connect {
            for addr in reachable(&nectarlink_adb::wireless_debugging(server).await, &ips, &devices) {
                if !nectarlink_adb::connect(server, addr).await {
                    refused = true;
                    continue;
                }
                let serial = addr.to_string();
                let Some(devices) = online(server, &serial).await else { continue };
                if let Some(found) = look.among(&devices, Some(&serial), &ips).await {
                    return AdbPhone::Ready(found);
                }
            }
        }
        // One that was tried can wait for an answer on the phone now.
        let devices =
            if tried { nectarlink_adb::list_devices(server).await.unwrap_or(devices) } else { devices };
        let states: Vec<&str> = devices.iter().map(|d| d.state.as_str()).collect();
        why_not(&states, &look.said, refused)
    };
    let found = tokio::time::timeout(FIND_LIMIT, find).await.unwrap_or(AdbPhone::NoAnswer);
    if matches!(found, AdbPhone::Ready(_)) {
        let _ = shared.store.note_adb_reached(&phone);
    }
    found
}

/// Has adb connect again to `phone`, whose Wireless debugging is on but which adb doesn't
/// list: it connects by itself only to what it hears announced, and announcements often don't
/// get from Wi-Fi to a PC on a network cable. At `port` of the phone's addresses on this
/// network, when the phone said where its debugging listens, or where adb found it.
///
/// Nobody at this PC asked for it, so: only a phone this PC's adb has reached before, only
/// where NectarLink may use the network for it, and only a connection on which the phone
/// proves itself is kept. adb never pairs here, and the phone asks nothing.
pub(crate) async fn connect_again(
    shared: &Shared,
    server: SocketAddr,
    phone: DeviceId,
    port: Option<u16>,
) -> Option<ProvedAdb> {
    if shared.usb_only()
        || !shared.bluetooth_only.allows_network(&phone)
        || !shared.store.adb_reached(&phone).unwrap_or(false)
    {
        return None;
    }
    let devices = nectarlink_adb::list_devices(server).await.ok()?;
    if devices.iter().any(|device| device.transport().is_none()) {
        return None;
    }
    let in_use: Vec<IpAddr> = shared
        .session(&phone)
        .map(|s| s.remote_ip_addrs().into_iter().map(|a| a.ip().to_canonical()).collect())
        .unwrap_or_default();
    let mut ips = known_ips(shared, &phone);
    ips.retain(|ip| !ip.is_loopback() && shared.is_lan_peer_ip(&phone, *ip));
    ips.sort_by_key(|ip| (!in_use.contains(ip), ip.is_ipv6()));
    let found = nectarlink_adb::wireless_debugging(server).await;
    let mut look = Look::new(shared, server, phone, None);
    for addr in where_again(&found, port, &ips, &devices) {
        let proved = tokio::time::timeout(AGAIN_LIMIT, look.at(addr, &devices, &ips)).await;
        if let Ok(Some(proved)) = proved {
            tracing::info!(peer = %phone.short(), "adb is connected to a phone's wireless debugging again");
            return Some(proved);
        }
        let _ = nectarlink_adb::disconnect(server, addr).await;
    }
    None
}

/// Where adb is to connect again: first where the phone says its debugging listens, which is
/// newer than what was announced. Not where adb is connected already, by address or by name.
fn where_again(
    found: &[WirelessPhone],
    port: Option<u16>,
    ips: &[IpAddr],
    devices: &[AdbDevice],
) -> Vec<SocketAddr> {
    let listed = |addr: &SocketAddr| {
        let mut named = found.iter().filter(|phone| phone.addr == *addr);
        named.any(|p| devices.iter().any(|d| d.is_online() && d.serial.trim_end_matches('.') == p.serial))
    };
    let port = port.filter(|port| *port >= 1024);
    let mut said: Vec<SocketAddr> =
        ips.iter().filter_map(|ip| Some(SocketAddr::new(*ip, port?))).filter(|addr| !listed(addr)).collect();
    let mut addrs: Vec<SocketAddr> = said.drain(..said.len().min(1)).collect();
    addrs.extend(reachable(found, ips, devices));
    addrs.extend(said);
    to_try(&addrs, &[], devices)
}

/// The serial `phone` has on its cable now, if it's on one.
fn known_serial(shared: &Shared, phone: &DeviceId) -> Option<String> {
    let serials = shared.usb_serials.lock().unwrap_or_else(|e| e.into_inner());
    serials.get(phone).map(|(serial, _, _)| serial.clone())
}

/// The addresses `phone` is known to have, each once.
fn known_ips(shared: &Shared, phone: &DeviceId) -> Vec<IpAddr> {
    let mut addrs = shared.known_addrs(phone);
    addrs.extend(shared.session(phone).map(|s| s.remote_ip_addrs()).unwrap_or_default());
    let mut ips: Vec<IpAddr> = Vec::new();
    for ip in addrs.into_iter().map(|a| a.ip().to_canonical()) {
        if !ips.contains(&ip) {
            ips.push(ip);
        }
    }
    ips
}

/// The other way adb reaches `proved`'s phone, if there's one: Wi-Fi when that is a cable,
/// and a cable when it's Wi-Fi. That connection has to prove itself just the same.
pub(crate) async fn other_way(shared: &Shared, phone: DeviceId, proved: &ProvedAdb) -> Option<ProvedAdb> {
    let find = async {
        let mut devices = nectarlink_adb::list_devices(proved.server).await.ok()?;
        devices.retain(|device| nectarlink_adb::is_network_serial(&device.serial) != proved.wireless);
        let (known, ips) = (known_serial(shared, &phone), known_ips(shared, &phone));
        Look::new(shared, proved.server, phone, None).among(&devices, known.as_deref(), &ips).await
    };
    tokio::time::timeout(FIND_LIMIT, find).await.ok().flatten()
}

/// Pairs this PC's adb with `phone`, which shows `code` for it: at `addr`, or where adb finds
/// a pairing screen at an address that's known to be the phone's.
pub(crate) async fn pair_phone(
    shared: &Shared,
    phone: DeviceId,
    code: &str,
    addr: Option<SocketAddr>,
) -> AdbPairing {
    let Some(server) = shared.adb_server else { return AdbPairing::NoServer };
    if !shared.store.is_paired(&phone).unwrap_or(false) {
        return AdbPairing::NotFound;
    }
    let addr = match addr {
        Some(addr) => addr,
        None => {
            let ips = known_ips(shared, &phone);
            let shown = nectarlink_adb::showing_pairing_code(server).await;
            match shown.into_iter().find(|addr| ips.contains(&addr.ip().to_canonical())) {
                Some(addr) => addr,
                None if nectarlink_adb::list_devices(server).await.is_err() => return AdbPairing::NoServer,
                None => return AdbPairing::NotFound,
            }
        }
    };
    match nectarlink_adb::pair(server, addr, code).await {
        Ok(true) => AdbPairing::Paired,
        // It took the question, and then said nothing.
        Ok(false) => AdbPairing::Refused,
        Err(AdbError::Io(e)) if e.kind() == std::io::ErrorKind::TimedOut => AdbPairing::Refused,
        Err(_) => AdbPairing::NoServer,
    }
}

/// Where adb is to connect: `addrs`, then the usual port of `ips`. Not where it's connected
/// already, nor where the phone has yet to allow this PC, nor to this computer.
fn to_try(addrs: &[SocketAddr], ips: &[IpAddr], devices: &[AdbDevice]) -> Vec<SocketAddr> {
    let mut tries: Vec<SocketAddr> = Vec::new();
    let usual = ips.iter().filter(|ip| !ip.is_loopback()).map(|ip| SocketAddr::new(*ip, USUAL_PORT));
    for addr in addrs.iter().copied().chain(usual) {
        let serial = addr.to_string();
        let there =
            devices.iter().any(|d| d.serial == serial && (d.is_online() || d.state == "unauthorized"));
        if !there && !tries.contains(&addr) && nectarlink_adb::is_serial_allowed(&serial) {
            tries.push(addr);
        }
    }
    tries.truncate(MAX_TRIED);
    tries
}

struct Look<'a> {
    shared: &'a Shared,
    server: SocketAddr,
    phone: DeviceId,
    /// Which kind of connection is asked first.
    wireless: Option<bool>,
    /// The connections that were asked already, by adb's numbers.
    asked: HashSet<u64>,
    said: Vec<Said>,
}

/// What a device in adb said when it was asked to prove it's a phone, the least telling first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Said {
    /// Nothing that says which device it is.
    Nothing,
    /// Its app is from before the question.
    OlderApp,
    /// It's another device, or signed as one.
    Another,
    /// It's the phone, it says, without a signature: an app from before those, or a lie.
    Unsigned,
    /// It's the phone: its key signed the answer.
    Proved,
}

/// Asks the device behind the connection `transport` for `phone`'s signature on a new code,
/// used for this one question.
async fn prove_phone(server: SocketAddr, transport: u64, pc: &DeviceId, phone: &DeviceId) -> Said {
    let shell = |command: String| async move {
        let output = nectarlink_adb::shell_output_over(server, transport, &command, PROBE_OUTPUT_LIMIT);
        tokio::time::timeout(PROBE_COMMAND_LIMIT, output).await.ok()?.ok()
    };
    let nonce = new_nonce();
    tokio::time::timeout(PROBE_LIMIT, signed_answer(shell, pc, &nonce, phone)).await.unwrap_or(Said::Nothing)
}

async fn signed_answer<F, Fut>(shell: F, pc: &DeviceId, nonce: &str, phone: &DeviceId) -> Said
where
    F: FnMut(String) -> Fut,
    Fut: std::future::Future<Output = Option<String>>,
{
    let mut said = Said::Nothing;
    let owner = ask_app(shell, pc, nonce, |output| {
        // One Android user's app can be the phone, and another's not.
        said = said.max(match (probe_answer(output), probe_signature(output)) {
            (None, _) => Said::Nothing,
            (Some(id), _) if id != *phone => Said::Another,
            (Some(_), None) => Said::Unsigned,
            (Some(_), Some(signature)) if signed_by(phone, signature, pc, nonce) => Said::Proved,
            (Some(_), Some(_)) => Said::Another,
        });
        said == Said::Proved
    })
    .await;
    match owner {
        ProbeOwner::App => said,
        ProbeOwner::OlderApp => Said::OlderApp,
        ProbeOwner::Unknown => Said::Nothing,
    }
}

impl<'a> Look<'a> {
    fn new(shared: &'a Shared, server: SocketAddr, phone: DeviceId, wireless: Option<bool>) -> Self {
        Look { shared, server, phone, wireless, asked: HashSet::new(), said: Vec::new() }
    }

    /// Has adb connect to `addr`, and asks who is there. `devices` is what adb listed before.
    async fn at(&mut self, addr: SocketAddr, devices: &[AdbDevice], ips: &[IpAddr]) -> Option<ProvedAdb> {
        let serial = addr.to_string();
        // A dead one, which adb would take for a connection.
        if devices.iter().any(|device| device.serial == serial) {
            let _ = nectarlink_adb::disconnect(self.server, addr).await;
        }
        if !nectarlink_adb::connect(self.server, addr).await {
            return None;
        }
        let mut now = online(self.server, &serial).await?;
        now.retain(|device| device.serial == serial);
        let before = self.said.len();
        let found = self.among(&now, Some(&serial), ips).await;
        // Another device has that address now: it isn't left in everybody's list.
        if found.is_none() && self.said[before..].contains(&Said::Another) {
            let _ = nectarlink_adb::disconnect(self.server, addr).await;
        }
        found
    }

    /// Asks each online one of `devices` it hasn't asked yet, the likely ones first.
    async fn among(
        &mut self,
        devices: &[AdbDevice],
        known: Option<&str>,
        ips: &[IpAddr],
    ) -> Option<ProvedAdb> {
        let mut online: Vec<(u64, &AdbDevice)> = devices
            .iter()
            .filter(|d| d.is_online() && nectarlink_adb::is_serial_allowed(&d.serial))
            .filter_map(|d| Some((d.transport()?, d)))
            .collect();
        let other_kind = |serial: &str| {
            self.wireless.is_some_and(|wireless| nectarlink_adb::is_network_serial(serial) != wireless)
        };
        online.sort_by_key(|(_, device)| (other_kind(&device.serial), place(&device.serial, known, ips)));
        for (transport, device) in online {
            if !self.asked.insert(transport) {
                continue;
            }
            let said = prove_phone(self.server, transport, &self.shared.id, &self.phone).await;
            if said != Said::Proved {
                self.said.push(said);
                continue;
            }
            // Still the connection it was asked over: a server that started again meanwhile
            // counts from the beginning.
            let found = ProvedAdb::of(self.server, device, transport);
            let now = nectarlink_adb::list_devices(self.server).await.unwrap_or_default();
            if now.iter().any(|device| found.is(device)) {
                return Some(found);
            }
            self.said.push(Said::Nothing);
        }
        None
    }
}

/// Of the phones whose Wireless debugging adb `found`, the addresses of those that are known
/// to be the phone's and that adb isn't connected to yet, by address or by itself. Connecting
/// to one it is connected to would only list the phone twice.
fn reachable(found: &[WirelessPhone], ips: &[IpAddr], devices: &[AdbDevice]) -> Vec<SocketAddr> {
    found
        .iter()
        .filter(|phone| !phone.addr.ip().is_loopback() && ips.contains(&phone.addr.ip().to_canonical()))
        .filter(|phone| {
            let serial = phone.addr.to_string();
            let listed = |d: &AdbDevice| {
                d.is_online() && (d.serial == serial || d.serial.trim_end_matches('.') == phone.serial)
            };
            nectarlink_adb::is_serial_allowed(&serial) && !devices.iter().any(listed)
        })
        .map(|phone| phone.addr)
        .collect()
}

/// adb's list once `serial` is online in it.
async fn online(server: SocketAddr, serial: &str) -> Option<Vec<AdbDevice>> {
    let deadline = Instant::now() + ONLINE_LIMIT;
    loop {
        let devices = nectarlink_adb::list_devices(server).await.ok()?;
        if devices.iter().any(|d| d.is_online() && d.serial == serial) {
            return Some(devices);
        }
        if Instant::now() >= deadline {
            return None;
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
}

/// Why no device in adb proved to be the phone, by what the user can do about it: `states`
/// are adb's words for its devices, `said` what the online ones answered, and `refused`
/// whether the phone was found over Wi-Fi but adb couldn't connect to it.
fn why_not(states: &[&str], said: &[Said], refused: bool) -> AdbPhone {
    let is = |state: &str| states.contains(&state);
    if said.contains(&Said::Unsigned) {
        AdbPhone::OlderApp
    } else if is("unauthorized") {
        AdbPhone::Unauthorized
    } else if is("no permissions") {
        AdbPhone::NoPermissions
    } else if refused {
        AdbPhone::WirelessRefused
    } else if said.contains(&Said::Nothing) {
        AdbPhone::NoAnswer
    } else if said.contains(&Said::OlderApp) {
        AdbPhone::OlderApp
    } else if states.iter().any(|s| *s != "device") {
        AdbPhone::Offline
    } else {
        AdbPhone::NotThere
    }
}

/// Whose forward `adb forward` on `local` (`tcp:5000`) would replace or remove, when it
/// isn't `phone`'s own: the server keeps one list for all its devices.
pub(crate) async fn forward_owner(
    shared: &Shared,
    phone: &ProvedAdb,
    local: &str,
) -> Result<Option<ForwardOwner>> {
    let open: Vec<u16> = shared
        .usb_forwards
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .iter()
        .map(|(_, _, port)| *port)
        .collect();
    let listed =
        nectarlink_adb::list_forwards(phone.server).await.map_err(|e| Error::Network(e.to_string()))?;
    Ok(owner_among(&listed, &open, &phone.serial, local))
}

fn owner_among(
    listed: &[(String, String, String)],
    open: &[u16],
    serial: &str,
    local: &str,
) -> Option<ForwardOwner> {
    let port = tcp_port(local);
    if port.is_some_and(|port| open.contains(&port)) {
        return Some(ForwardOwner::NectarLink);
    }
    let same = |other: &str| other == local || (port.is_some() && tcp_port(other) == port);
    let (owner, _, remote) = listed.iter().find(|(_, other, _)| same(other))?;
    // One a tunnel worker made a moment ago isn't among `open` yet.
    if tcp_port(remote).is_some_and(is_tunnel_port) {
        return Some(ForwardOwner::NectarLink);
    }
    (owner != serial).then_some(ForwardOwner::OtherDevice)
}

/// The port of `tcp:5000` or `tcp:localhost:5000`.
fn tcp_port(spec: &str) -> Option<u16> {
    spec.strip_prefix("tcp:")?.rsplit(':').next()?.trim().parse().ok()
}

fn is_tunnel_port(port: u16) -> bool {
    (DEFAULT_USB_PORT..DEFAULT_USB_PORT + USB_PORT_COUNT).contains(&port)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn device(serial: &str, state: &str, transport: &str) -> AdbDevice {
        AdbDevice {
            serial: serial.into(),
            state: state.into(),
            model: None,
            product: None,
            transport_id: Some(transport.into()),
        }
    }

    #[test]
    fn a_proof_is_for_one_connection_only() {
        let server = DEFAULT_ADB_ADDR;
        let proved = ProvedAdb::of(server, &device("192.168.1.40:37123", "device", "4"), 4);
        assert!(proved.wireless);
        assert!(proved.is(&device("192.168.1.40:37123", "device", "4")));
        // Another phone took the address, or the phone went away and came back.
        assert!(!proved.is(&device("192.168.1.40:37123", "device", "5")));
        assert!(!proved.is(&device("192.168.1.40:37123", "offline", "4")));
        assert!(!proved.is(&device("PIXEL9", "device", "4")));
        let unnumbered = AdbDevice { transport_id: None, ..device("192.168.1.40:37123", "device", "4") };
        assert!(!proved.is(&unnumbered), "an adb that doesn't number them");
        assert!(!format!("{proved:?}").contains("192.168"), "the address stays out of logs");
        assert!(!ProvedAdb::of(server, &device("PIXEL9", "device", "4"), 4).wireless);
    }

    #[test]
    fn adb_connects_only_to_an_address_known_to_be_the_phones() {
        let wireless = |name: &str, addr: &str| WirelessPhone {
            serial: format!("{name}._adb-tls-connect._tcp"),
            addr: addr.parse().unwrap(),
        };
        let found =
            [wireless("adb-PIXEL9-abc", "192.168.1.40:37123"), wireless("adb-X-y", "192.168.1.99:40000")];
        let phone: IpAddr = "192.168.1.40".parse().unwrap();
        assert_eq!(reachable(&found, &[phone], &[]), [found[0].addr]);
        assert!(reachable(&found, &[], &[]).is_empty(), "nothing known, nothing tried");
        assert!(reachable(&found, &[phone], &[device("192.168.1.40:37123", "device", "1")]).is_empty());
        // adb connected to it by itself: the name is the serial then.
        for by_itself in ["adb-PIXEL9-abc._adb-tls-connect._tcp", "adb-PIXEL9-abc._adb-tls-connect._tcp."] {
            assert!(reachable(&found, &[phone], &[device(by_itself, "device", "1")]).is_empty());
            assert_eq!(reachable(&found, &[phone], &[device(by_itself, "offline", "1")]), [found[0].addr]);
        }
        let here = [wireless("adb-HERE", "127.0.0.1:5555")];
        assert!(reachable(&here, &["127.0.0.1".parse().unwrap()], &[]).is_empty());
    }

    #[test]
    fn where_adb_is_to_connect_when_the_user_asks() {
        let addr = |text: &str| text.parse::<SocketAddr>().unwrap();
        let ips = ["192.168.1.40", "127.0.0.1"].map(|ip| ip.parse::<IpAddr>().unwrap());
        let before = addr("192.168.1.40:37123");
        assert_eq!(to_try(&[before], &ips, &[]), [before, addr("192.168.1.40:5555")]);
        assert_eq!(to_try(&[addr("192.168.1.40:5555")], &ips, &[]), [addr("192.168.1.40:5555")], "once");
        for (state, tried) in [("device", 0), ("unauthorized", 0), ("offline", 1)] {
            let listed = [device("192.168.1.40:5555", state, "1")];
            assert_eq!(to_try(&[], &ips, &listed).len(), tried, "{state}");
        }
        assert!(to_try(&[], &[], &[]).is_empty());
        let many: Vec<SocketAddr> = (1..9).map(|n| SocketAddr::from(([10, 0, 0, n], 5555))).collect();
        assert_eq!(to_try(&many, &[], &[]).len(), MAX_TRIED);
    }

    #[test]
    fn adb_connects_again_where_the_phone_says_first() {
        let addr = |text: &str| text.parse::<SocketAddr>().unwrap();
        let ips = ["192.168.1.40", "10.0.0.7"].map(|ip| ip.parse::<IpAddr>().unwrap());
        let announced = WirelessPhone {
            serial: "adb-PIXEL9-abc (2)._adb-tls-connect._tcp".into(),
            addr: addr("192.168.1.40:37123"),
        };
        let found = std::slice::from_ref(&announced);
        // The one announced can be from before its debugging was turned off and on.
        assert_eq!(
            where_again(found, Some(41009), &ips, &[]),
            [addr("192.168.1.40:41009"), announced.addr, addr("10.0.0.7:41009")]
        );
        assert_eq!(where_again(found, None, &ips, &[]), [announced.addr]);
        assert_eq!(where_again(&[], Some(41009), &ips[..1], &[]), [addr("192.168.1.40:41009")]);
        assert!(where_again(&[], Some(80), &ips, &[]).is_empty(), "never adb's port");
        assert!(where_again(found, Some(41009), &[], &[]).is_empty(), "no address known to be the phone's");
        // Connected already, under its name or its address.
        for serial in [announced.serial.as_str(), "192.168.1.40:37123"] {
            let there = [device(serial, "device", "4")];
            assert!(where_again(found, Some(37123), &ips[..1], &there).is_empty(), "{serial}");
        }
    }

    #[test]
    fn what_to_do_comes_from_what_adb_and_the_phones_said() {
        let check = |states: &[&str], said: &[Said], refused: bool, expected: AdbPhone| {
            assert_eq!(why_not(states, said, refused), expected, "{states:?} {said:?}");
        };
        check(&[], &[], false, AdbPhone::NotThere);
        check(&["device"], &[Said::Another], false, AdbPhone::NotThere);
        check(&["device"], &[Said::Nothing], false, AdbPhone::NoAnswer);
        check(&["device"], &[Said::OlderApp], false, AdbPhone::OlderApp);
        // The phone itself, whatever the others say: an emulator without NectarLink, say.
        check(&["device", "device"], &[Said::Nothing, Said::Unsigned], false, AdbPhone::OlderApp);
        check(&["device", "unauthorized"], &[Said::Unsigned], true, AdbPhone::OlderApp);
        check(&["device", "unauthorized"], &[Said::Another], false, AdbPhone::Unauthorized);
        check(&["no permissions"], &[], false, AdbPhone::NoPermissions);
        check(&["offline"], &[], false, AdbPhone::Offline);
        check(&["device"], &[Said::Another], true, AdbPhone::WirelessRefused);
    }

    #[test]
    fn a_forward_that_isnt_the_phones_own_is_told_whose_it_is() {
        let listed = [
            ("PIXEL9".to_owned(), "tcp:5000".to_owned(), "tcp:53320".to_owned()),
            ("PIXEL9".to_owned(), "tcp:6000".to_owned(), "tcp:8080".to_owned()),
            ("OTHER".to_owned(), "tcp:7000".to_owned(), "tcp:8080".to_owned()),
            ("OTHER".to_owned(), "localfilesystem:/tmp/x".to_owned(), "tcp:1".to_owned()),
        ];
        let owner = |local: &str| owner_among(&listed, &[5555], "PIXEL9", local);
        assert_eq!(owner("tcp:5555"), Some(ForwardOwner::NectarLink));
        assert_eq!(owner("tcp:localhost:05555"), Some(ForwardOwner::NectarLink));
        assert_eq!(owner("tcp:5000"), Some(ForwardOwner::NectarLink), "a tunnel by where it goes");
        assert_eq!(owner("tcp:6000"), None, "this phone's own, made by the user");
        assert_eq!(owner("tcp:7000"), Some(ForwardOwner::OtherDevice));
        assert_eq!(owner("localfilesystem:/tmp/x"), Some(ForwardOwner::OtherDevice));
        assert_eq!(owner("tcp:9000"), None);
        assert_eq!(owner("tcp:0"), None);
    }
}
