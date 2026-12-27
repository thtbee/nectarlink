// SPDX-License-Identifier: MPL-2.0
//! Which adb device is a paired phone, for what the user runs on that phone through this
//! PC's adb (#1733). The phone's app says so itself, asked through adb's shell as for a
//! tunnel ([`ask_app`]), and signs its answer with the phone's key ([`signature`]): a serial,
//! a model, an address or a name anything could print never decides it.

use std::collections::HashSet;

use nectarlink_adb::{AdbDevice, WirelessPhone};

use super::{signature::signed_by, *};
use crate::adb_proof::place;

/// How long looking for one phone may take, with everything it asks.
const FIND_LIMIT: Duration = Duration::from_secs(45);
/// How long a phone adb just connected to may take to come online in its list.
const ONLINE_LIMIT: Duration = Duration::from_secs(3);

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
        if devices.iter().any(|device| device.transport().is_none()) {
            return AdbPhone::OldAdb;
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

impl Look<'_> {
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
        online.sort_by_key(|(_, device)| place(&device.serial, known, ips));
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
