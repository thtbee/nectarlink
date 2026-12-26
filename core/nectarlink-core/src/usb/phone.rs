// SPDX-License-Identifier: MPL-2.0
//! Which adb device is a paired phone, for what the user runs on that phone through this
//! PC's adb (#1733). The phone's app says so itself, asked through adb's shell as for a
//! tunnel ([`prove_tunnel`]): a serial, a model or an address never decides it.

use std::collections::HashSet;

use nectarlink_adb::AdbDevice;

use super::*;
use crate::adb_proof::likely_first;

/// How long looking for one phone may take, with everything it asks.
const FIND_LIMIT: Duration = Duration::from_secs(45);
/// How long a phone adb just connected to may take to come online in its list.
const ONLINE_LIMIT: Duration = Duration::from_secs(3);

/// An adb device that proved to be a paired phone.
#[derive(Clone, PartialEq, Eq)]
pub struct ProvedAdb {
    /// What adb calls it: `adb -s <serial>`.
    pub serial: String,
    /// The adb server it's on.
    pub server: SocketAddr,
    /// Over Wi-Fi rather than a cable.
    pub wireless: bool,
    /// adb's number for this one connection to it. It's never used again, so the same
    /// number is the same phone, where a serial that's an address could be another's.
    transport: Option<String>,
}

impl std::fmt::Debug for ProvedAdb {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Never the serial (see `shown_serial`).
        f.debug_struct("ProvedAdb").field("serial", &shown_serial(&self.serial)).finish_non_exhaustive()
    }
}

impl ProvedAdb {
    fn of(server: SocketAddr, device: &AdbDevice) -> Self {
        ProvedAdb {
            serial: device.serial.clone(),
            server,
            wireless: nectarlink_adb::is_network_serial(&device.serial),
            transport: device.transport_id.clone(),
        }
    }

    /// Whether `device` is still the connection this was proved over.
    fn is(&self, device: &AdbDevice) -> bool {
        device.is_online() && device.serial == self.serial && device.transport_id == self.transport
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
    /// A phone in adb has a NectarLink from before it could say.
    OlderApp,
    /// A phone in adb doesn't answer adb.
    Offline,
    /// Wireless debugging is on, but adb on this PC isn't paired with the phone.
    WirelessRefused,
    /// adb doesn't list it.
    NotThere,
}

/// Whose an adb forward is that another command would take away.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ForwardOwner {
    /// NectarLink's own tunnel over the cable.
    NectarLink,
    /// Another device's.
    OtherDevice,
}

/// Finds `phone` in this PC's adb and has it prove itself. With `proved`, the connection
/// it proved itself over before is enough while adb still has it. `may_connect`: also
/// has adb connect to the phone where adb found its Wireless debugging, at an address
/// that's known to be the phone's. Nothing is turned on, paired or asked on the phone.
pub(crate) async fn find_phone(
    shared: &Shared,
    phone: DeviceId,
    proved: Option<&ProvedAdb>,
    may_connect: bool,
) -> AdbPhone {
    let Some(server) = shared.adb_server else { return AdbPhone::Off };
    if !shared.store.is_paired(&phone).unwrap_or(false) {
        return AdbPhone::Off;
    }
    let find = async {
        let Ok(devices) = nectarlink_adb::list_devices(server).await else { return AdbPhone::NoServer };
        if let Some(proved) = proved
            && proved.server == server
            && devices.iter().any(|device| proved.is(device))
        {
            return AdbPhone::Ready(proved.clone());
        }
        let known = shared
            .usb_serials
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(&phone)
            .map(|(serial, _, _)| serial.clone());
        let mut addrs = shared.known_addrs(&phone);
        addrs.extend(shared.session(&phone).map(|s| s.remote_ip_addrs()).unwrap_or_default());
        let ips: Vec<IpAddr> = addrs.into_iter().map(|a| a.ip().to_canonical()).collect();

        let mut look = Look { shared, server, phone, asked: HashSet::new(), said: Vec::new() };
        if let Some(found) = look.among(&devices, known.as_deref(), &ips).await {
            return AdbPhone::Ready(found);
        }
        let mut refused = false;
        if may_connect {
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
        let states: Vec<&str> = devices.iter().map(|d| d.state.as_str()).collect();
        why_not(&states, &look.said, refused)
    };
    tokio::time::timeout(FIND_LIMIT, find).await.unwrap_or(AdbPhone::NoAnswer)
}

struct Look<'a> {
    shared: &'a Shared,
    server: SocketAddr,
    phone: DeviceId,
    /// The devices that were asked already.
    asked: HashSet<String>,
    said: Vec<TunnelProof>,
}

impl Look<'_> {
    /// Asks each online one of `devices` it hasn't asked yet, the likely ones first.
    async fn among(
        &mut self,
        devices: &[AdbDevice],
        known: Option<&str>,
        ips: &[IpAddr],
    ) -> Option<ProvedAdb> {
        let serials = devices
            .iter()
            .filter(|d| d.is_online() && nectarlink_adb::is_serial_allowed(&d.serial))
            .map(|d| d.serial.clone())
            .collect();
        for serial in likely_first(serials, known, ips) {
            if !self.asked.insert(serial.clone()) {
                continue;
            }
            let device = devices.iter().find(|d| d.serial == serial)?;
            let proof = prove_serial(self.server, &serial, &self.shared.id, &new_nonce(), self.phone).await;
            if proof != TunnelProof::Vouched {
                self.said.push(proof);
                continue;
            }
            // The same connection as when it was asked: another phone may have come to
            // this serial meanwhile, when it's an address.
            let found = ProvedAdb::of(self.server, device);
            let now = nectarlink_adb::list_devices(self.server).await.unwrap_or_default();
            if now.iter().any(|device| found.is(device)) {
                return Some(found);
            }
            self.said.push(TunnelProof::NoAnswer);
        }
        None
    }
}

/// Of the phones whose Wireless debugging adb `found`, those at an address known to be the
/// phone's and not in adb's list yet.
fn reachable(found: &[SocketAddr], ips: &[IpAddr], devices: &[AdbDevice]) -> Vec<SocketAddr> {
    found
        .iter()
        .copied()
        .filter(|addr| !addr.ip().is_loopback() && ips.contains(&addr.ip().to_canonical()))
        .filter(|addr| {
            let serial = addr.to_string();
            nectarlink_adb::is_serial_allowed(&serial)
                && !devices.iter().any(|d| d.is_online() && d.serial == serial)
        })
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
fn why_not(states: &[&str], said: &[TunnelProof], refused: bool) -> AdbPhone {
    let is = |state: &str| states.contains(&state);
    if is("unauthorized") {
        AdbPhone::Unauthorized
    } else if is("no permissions") {
        AdbPhone::NoPermissions
    } else if refused {
        AdbPhone::WirelessRefused
    } else if said.contains(&TunnelProof::NoAnswer) {
        AdbPhone::NoAnswer
    } else if said.contains(&TunnelProof::Unsupported) {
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
        let proved = ProvedAdb::of(server, &device("192.168.1.40:37123", "device", "4"));
        assert!(proved.wireless);
        assert!(proved.is(&device("192.168.1.40:37123", "device", "4")));
        // Another phone took the address, or the phone went away and came back.
        assert!(!proved.is(&device("192.168.1.40:37123", "device", "5")));
        assert!(!proved.is(&device("192.168.1.40:37123", "offline", "4")));
        assert!(!proved.is(&device("PIXEL9", "device", "4")));
        assert!(!format!("{proved:?}").contains("192.168"), "the address stays out of logs");
        assert!(!ProvedAdb::of(server, &device("PIXEL9", "device", "4")).wireless);
    }

    #[test]
    fn adb_connects_only_to_an_address_known_to_be_the_phones() {
        let found: Vec<SocketAddr> =
            ["192.168.1.40:37123", "192.168.1.99:40000"].iter().map(|a| a.parse().unwrap()).collect();
        let phone: IpAddr = "192.168.1.40".parse().unwrap();
        assert_eq!(reachable(&found, &[phone], &[]), found[..1]);
        assert!(reachable(&found, &[], &[]).is_empty(), "nothing known, nothing tried");
        assert!(reachable(&found, &[phone], &[device("192.168.1.40:37123", "device", "1")]).is_empty());
        let here: Vec<SocketAddr> = vec!["127.0.0.1:5555".parse().unwrap()];
        assert!(reachable(&here, &["127.0.0.1".parse().unwrap()], &[]).is_empty());
    }

    #[test]
    fn what_to_do_comes_from_what_adb_and_the_phones_said() {
        use TunnelProof::{NoAnswer, Refused, Unsupported};
        let check = |states: &[&str], said: &[TunnelProof], refused: bool, expected: AdbPhone| {
            assert_eq!(why_not(states, said, refused), expected, "{states:?} {said:?}");
        };
        check(&[], &[], false, AdbPhone::NotThere);
        check(&["device"], &[Refused], false, AdbPhone::NotThere);
        check(&["device"], &[NoAnswer], false, AdbPhone::NoAnswer);
        check(&["device"], &[Unsupported], false, AdbPhone::OlderApp);
        check(&["device", "unauthorized"], &[Refused], false, AdbPhone::Unauthorized);
        check(&["no permissions"], &[], false, AdbPhone::NoPermissions);
        check(&["offline"], &[], false, AdbPhone::Offline);
        check(&["device"], &[Refused], true, AdbPhone::WirelessRefused);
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
