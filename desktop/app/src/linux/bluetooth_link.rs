// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Reaching a paired phone over Bluetooth when nothing else does (#313).
//!
//! While the setting is on and a paired phone is offline, this asks BlueZ to
//! connect NectarLink's RFCOMM service on phones the PC is paired with
//! (`org.bluez.Device1.ConnectProfile`). BlueZ looks the service up on the
//! phone and hands the connected socket to the profile registered here
//! (`org.bluez.Profile1.NewConnection`), which exposes it to the core on a
//! loopback port, like an adb forward. The core checks it's really that phone
//! and runs the usual encrypted session over it (light messages only).
//! When to look and what Settings shows is [`crate::bluetooth_link`]'s.

use std::{
    collections::HashMap,
    io::{Read, Write},
    net::{Shutdown, TcpListener, TcpStream},
    os::unix::net::UnixStream,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use nectarlink_core::{DeviceId, Node};
use zbus::{OwnedObjectPath, OwnedVariant};

use crate::bluetooth_link::{self as pace, Facts, LinkStatus, Pacer};

const PROFILE_PATH: &str = "/app/nectarlink/BluetoothLink";
/// How long the forwarding listener waits for the core's loopback TCP
/// connection before giving up (covers runtime scheduling and slow startup).
const ACCEPT_TIMEOUT: Duration = Duration::from_secs(15);

/// Signals a pending [`accept_pending`] to stop when connection startup fails
/// or is dropped before the core connects. Has no effect once the pipe has
/// already accepted the TCP stream.
struct AcceptCancel {
    cancelled: Arc<AtomicBool>,
    wake: Option<std::io::PipeWriter>,
}

impl AcceptCancel {
    fn new(cancelled: Arc<AtomicBool>, wake: std::io::PipeWriter) -> Self {
        Self { cancelled, wake: Some(wake) }
    }
}

impl Drop for AcceptCancel {
    fn drop(&mut self) {
        self.cancelled.store(true, Ordering::Release);
        self.wake.take();
    }
}

/// Waits for the core's loopback connection on `listener` until it arrives,
/// `cancelled` fires (waking `wake_rx`), or `timeout` elapses.
#[allow(unsafe_code)]
fn accept_pending(
    listener: &TcpListener,
    wake_rx: &std::io::PipeReader,
    cancelled: &AtomicBool,
    timeout: Duration,
) -> Option<TcpStream> {
    use std::os::fd::AsRawFd;

    listener.set_nonblocking(true).ok()?;
    let deadline = Instant::now() + timeout;
    loop {
        if cancelled.load(Ordering::Acquire) {
            return None;
        }
        match listener.accept() {
            Ok((core, _)) => {
                let _ = core.set_nonblocking(false);
                return Some(core);
            }
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {}
            Err(_) => return None,
        }
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return None;
        }
        let mut fds = [
            libc::pollfd { fd: listener.as_raw_fd(), events: libc::POLLIN, revents: 0 },
            libc::pollfd { fd: wake_rx.as_raw_fd(), events: libc::POLLIN, revents: 0 },
        ];
        let wait_ms = left.as_millis().clamp(1, i32::MAX as u128) as libc::c_int;
        // SAFETY: `fds` points to two valid `pollfd` entries whose descriptors stay open for this call.
        let ready = unsafe { libc::poll(fds.as_mut_ptr(), fds.len() as libc::nfds_t, wait_ms) };
        if ready < 0 {
            if std::io::Error::last_os_error().kind() == std::io::ErrorKind::Interrupted {
                continue;
            }
            return None;
        }
        if ready == 0 {
            return None;
        }
        if (fds[1].revents & (libc::POLLIN | libc::POLLHUP | libc::POLLERR | libc::POLLNVAL)) != 0 {
            return None;
        }
        if (fds[0].revents & (libc::POLLERR | libc::POLLNVAL)) != 0 {
            return None;
        }
    }
}

/// How long BlueZ may take to reach a phone; it gives up by itself before that.
const CONNECT_WITHIN: Duration = Duration::from_secs(40);

static ENABLED: AtomicBool = AtomicBool::new(false);
static STARTED: AtomicBool = AtomicBool::new(false);

type ManagedObjects = HashMap<OwnedObjectPath, HashMap<String, HashMap<String, OwnedVariant>>>;

/// Turns looking for phones over Bluetooth on or off.
pub fn set_enabled(on: bool) {
    if ENABLED.swap(on, Ordering::Relaxed) != on {
        pace::poke();
    }
}

/// Starts the loop (once); it only acts while [`set_enabled`] is on.
pub fn start(node: Node) {
    if STARTED.swap(true, Ordering::Relaxed) {
        return;
    }
    let spawned = std::thread::Builder::new().name("bt-link".into()).spawn(move || run(node));
    if let Err(e) = spawned {
        tracing::warn!(error = %e, "can't start looking for phones over Bluetooth");
    }
}

type Registered = Arc<Mutex<Option<String>>>;

/// The profile BlueZ hands connected RFCOMM sockets to.
struct Profile {
    node: Node,
    /// The BlueZ that has this profile, by its bus name; `None` once it let
    /// go of it (it stops, or restarts).
    registered: Registered,
    /// Whether the link it handed over was taken by the core.
    connected: Arc<AtomicBool>,
}

#[zbus::interface(name = "org.bluez.Profile1")]
impl Profile {
    fn release(&self) {
        *self.registered.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }

    fn new_connection(
        &self,
        _device: OwnedObjectPath,
        fd: zbus::OwnedFd,
        _properties: HashMap<String, OwnedVariant>,
    ) {
        let socket = UnixStream::from(std::os::fd::OwnedFd::from(fd));
        let Ok(listener) = TcpListener::bind(("127.0.0.1", 0)) else { return };
        let Ok(forward) = listener.local_addr() else { return };
        let Ok((wake_rx, wake_tx)) = std::io::pipe() else { return };
        let cancelled = Arc::new(AtomicBool::new(false));
        let accept_cancel = AcceptCancel::new(cancelled.clone(), wake_tx);
        let worker_cancelled = cancelled.clone();
        let piped = std::thread::Builder::new().name("bt-link-pipe".into()).spawn(move || {
            if let Some(core) = accept_pending(&listener, &wake_rx, &worker_cancelled, ACCEPT_TIMEOUT) {
                drop(listener);
                drop(wake_rx);
                let _ = core.set_nodelay(true);
                pipe(socket, core);
            }
        });
        if piped.is_err() {
            return;
        }
        let node = self.node.clone();
        let connected = self.connected.clone();
        crate::core_host::spawn(async move {
            let _accept_cancel = accept_cancel;
            match node.connect_bluetooth(forward).await {
                Ok(phone) => {
                    connected.store(true, Ordering::SeqCst);
                    tracing::info!(phone = %phone.short(), "connected over Bluetooth");
                }
                Err(e) => tracing::debug!(error = %e, "a Bluetooth link wasn't used"),
            }
        });
    }

    fn request_disconnection(&self, _device: OwnedObjectPath) {}
}

fn run(node: Node) {
    let registered = Registered::default();
    let connected = Arc::new(AtomicBool::new(false));
    let profile =
        Profile { node: node.clone(), registered: registered.clone(), connected: connected.clone() };
    let builder = zbus::connection::Builder::system().method_timeout(CONNECT_WITHIN);
    let conn = match super::dbus::Connection::open(builder.serve_at(PROFILE_PATH, profile)) {
        Ok(conn) => conn,
        Err(e) => {
            tracing::info!(error = %e, "no D-Bus system bus: no Bluetooth links");
            no_bus_loop();
            return;
        }
    };
    // Which BlueZ device turned out to be which phone.
    let mut known: HashMap<DeviceId, OwnedObjectPath> = HashMap::new();
    let mut pacer = Pacer::default();
    let mut told = false;
    let mut phones: Vec<(OwnedObjectPath, String)> = Vec::new();
    loop {
        let poked = pace::sleep(pace::LOOK_EVERY);
        // A phone that's only reached this way needs the link whatever the setting says.
        if !ENABLED.load(Ordering::Relaxed) && !node.any_bluetooth_only() {
            pacer.off();
            pace::report(LinkStatus::Off);
            pace::tell_core(&node, LinkStatus::Off, &mut told);
            continue;
        }
        let wanted = node.bluetooth_wanted();
        if pacer.should_look(Instant::now(), poked, !wanted.is_empty()) {
            pacer.looked(Instant::now(), crate::platform::radios::read().1);
            phones = paired_phones(&conn);
        }
        let status = pace::status_of(&Facts {
            enabled: true,
            radio_on: pacer.radio(),
            paired_phones: phones.len(),
            connected: pace::connected(),
            phone_offline: !wanted.is_empty(),
        });
        pace::report(status);
        pace::tell_core(&node, status, &mut told);
        if !pacer.should_try(Instant::now(), status, poked) {
            continue;
        }
        if !ensure_registered(&conn, &registered) {
            pacer.tried(Instant::now(), false);
            continue;
        }
        let mut linked = false;
        for path in likeliest_first(&phones, &wanted, &known) {
            connected.store(false, Ordering::SeqCst);
            if connect_profile(&conn, &path).is_err() {
                continue;
            }
            // The core takes the link a moment after BlueZ hands it over.
            for _ in 0..50 {
                if connected.load(Ordering::SeqCst) {
                    break;
                }
                std::thread::sleep(Duration::from_millis(100));
            }
            if connected.load(Ordering::SeqCst) {
                let still = node.bluetooth_wanted();
                if let Some((id, _)) = wanted.iter().find(|(id, _)| !still.iter().any(|(s, _)| s == id)) {
                    known.insert(*id, path);
                }
                linked = true;
                break;
            }
        }
        if let Some(wait) = pacer.tried(Instant::now(), linked) {
            tracing::info!(retry_in = wait.as_secs(), "no phone answered over Bluetooth");
        }
    }
}

/// Without the system bus there's no BlueZ: Settings says so while the switch is on.
fn no_bus_loop() {
    loop {
        let on = ENABLED.load(Ordering::Relaxed);
        pace::report(if on { LinkStatus::NoAdapter } else { LinkStatus::Off });
        pace::sleep(pace::RECHECK_EVERY);
    }
}

/// Registers the profile unless the BlueZ that runs now has it: one that was
/// restarted, or crashed without a word, knows nothing of it.
fn ensure_registered(conn: &super::dbus::Connection, registered: &Registered) -> bool {
    let Some(bluez) = super::dbus_name_owner(conn, "org.bluez") else { return false };
    if registered.lock().unwrap_or_else(|e| e.into_inner()).as_deref() == Some(bluez.as_str()) {
        return true;
    }
    let done = register(conn);
    *registered.lock().unwrap_or_else(|e| e.into_inner()) = done.then_some(bluez);
    done
}

fn register(conn: &super::dbus::Connection) -> bool {
    let path = zbus::ObjectPath::try_from(PROFILE_PATH).expect("a valid object path");
    let options: HashMap<&str, zbus::Variant<'_>> =
        HashMap::from([("Name", zbus::Variant::from("NectarLink")), ("Role", zbus::Variant::from("client"))]);
    let result = conn.call_method(
        Some("org.bluez"),
        "/org/bluez",
        Some("org.bluez.ProfileManager1"),
        "RegisterProfile",
        &(path, nectarlink_core::bluetooth::SERVICE_UUID, options),
    );
    if let Err(e) = &result {
        tracing::info!(error = %e, "BlueZ didn't take the Bluetooth link profile");
    }
    result.is_ok()
}

fn connect_profile(conn: &super::dbus::Connection, device: &OwnedObjectPath) -> zbus::Result<()> {
    conn.call_method(
        Some("org.bluez"),
        device.as_str(),
        Some("org.bluez.Device1"),
        "ConnectProfile",
        &(nectarlink_core::bluetooth::SERVICE_UUID,),
    )
    .map(drop)
}

/// Paired phones BlueZ knows: `(object path, name)`.
fn paired_phones(conn: &super::dbus::Connection) -> Vec<(OwnedObjectPath, String)> {
    // A call would start BlueZ, which never comes up without an adapter.
    if !super::dbus_name_has_owner(conn, "org.bluez") {
        return Vec::new();
    }
    let Ok(reply) = conn.call_method(
        Some("org.bluez"),
        "/",
        Some("org.freedesktop.DBus.ObjectManager"),
        "GetManagedObjects",
        &(),
    ) else {
        return Vec::new();
    };
    let Ok(objects) = reply.body().deserialize::<ManagedObjects>() else { return Vec::new() };
    phones_in(&objects)
}

fn phones_in(objects: &ManagedObjects) -> Vec<(OwnedObjectPath, String)> {
    let text = |props: &HashMap<String, OwnedVariant>, key: &str| {
        props.get(key).and_then(|v| String::try_from(v.clone()).ok()).unwrap_or_default()
    };
    objects
        .iter()
        .filter_map(|(path, interfaces)| {
            let device = interfaces.get("org.bluez.Device1")?;
            let paired = device.get("Paired").and_then(|v| bool::try_from(v.clone()).ok()).unwrap_or(false);
            let icon = text(device, "Icon");
            // One with a bridge of its own is an iPhone: it takes no such link.
            let bridged = nectarlink_iphone_bt::radio::parse_address(&text(device, "Address"))
                .is_some_and(crate::iphone_bridge::has_address);
            (paired && !bridged && (icon.is_empty() || icon.starts_with("phone")))
                .then(|| (path.clone(), text(device, "Alias")))
        })
        .collect()
}

/// Devices to try: one known to be a wanted phone, then ones named like a
/// wanted phone, then the other phones.
fn likeliest_first(
    phones: &[(OwnedObjectPath, String)],
    wanted: &[(DeviceId, String)],
    known: &HashMap<DeviceId, OwnedObjectPath>,
) -> Vec<OwnedObjectPath> {
    let rank = |(path, name): &(OwnedObjectPath, String)| {
        if wanted.iter().any(|(id, _)| known.get(id) == Some(path)) {
            0
        } else if wanted.iter().any(|(_, n)| n.trim().eq_ignore_ascii_case(name.trim())) {
            1
        } else {
            2
        }
    };
    let mut ranked: Vec<(u8, OwnedObjectPath)> = phones.iter().map(|p| (rank(p), p.0.clone())).collect();
    ranked.sort_by_key(|(r, _)| *r);
    ranked.into_iter().map(|(_, p)| p).collect()
}

/// Copies both ways between the RFCOMM socket and the core until either ends.
fn pipe(link: UnixStream, core: TcpStream) {
    let (Ok(mut link_read), Ok(mut core_read)) = (link.try_clone(), core.try_clone()) else { return };
    let (mut link_write, mut core_write) = (link, core);
    let up = std::thread::spawn(move || {
        copy(&mut link_read, &mut core_write);
        let _ = core_write.shutdown(Shutdown::Both);
        let _ = link_read.shutdown(Shutdown::Both);
    });
    copy(&mut core_read, &mut link_write);
    let _ = link_write.shutdown(Shutdown::Both);
    let _ = core_read.shutdown(Shutdown::Both);
    let _ = up.join();
}

fn copy(from: &mut impl Read, to: &mut impl Write) {
    let mut buf = vec![0u8; 16 * 1024];
    while let Ok(n) = from.read(&mut buf) {
        if n == 0 || to.write_all(&buf[..n]).is_err() {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn device(paired: bool, icon: &str, alias: &str) -> HashMap<String, HashMap<String, OwnedVariant>> {
        let value = |v: zbus::Variant<'_>| OwnedVariant::try_from(v).unwrap();
        HashMap::from([(
            "org.bluez.Device1".to_owned(),
            HashMap::from([
                ("Paired".to_owned(), value(paired.into())),
                ("Icon".to_owned(), value(icon.into())),
                ("Alias".to_owned(), value(alias.into())),
            ]),
        )])
    }

    /// Counts how often it was given a profile.
    struct FakeBluez(Arc<std::sync::atomic::AtomicU32>);

    #[zbus::interface(name = "org.bluez.ProfileManager1")]
    impl FakeBluez {
        fn register_profile(
            &self,
            _path: OwnedObjectPath,
            _uuid: String,
            _options: HashMap<String, OwnedVariant>,
        ) {
            self.0.fetch_add(1, Ordering::SeqCst);
        }
    }

    #[test]
    fn the_profile_is_registered_again_with_a_restarted_bluez() {
        let Some(bus) = crate::platform::test_bus::TestBus::start() else { return };
        let conn = bus.open(|b| b);
        let registered = Registered::default();
        assert!(!ensure_registered(&conn, &registered), "no BlueZ");

        let count = Arc::new(std::sync::atomic::AtomicU32::new(0));
        let start = || {
            let manager = FakeBluez(count.clone());
            bus.open(|b| b.name("org.bluez").serve_at("/org/bluez", manager))
        };
        let bluez = start();
        assert!(ensure_registered(&conn, &registered));
        assert!(ensure_registered(&conn, &registered));
        assert_eq!(count.load(Ordering::SeqCst), 1);

        // It crashed: another one has the name now.
        bluez.close().unwrap();
        let _bluez = start();
        assert!(ensure_registered(&conn, &registered));
        assert_eq!(count.load(Ordering::SeqCst), 2);

        // It said goodbye.
        registered.lock().unwrap().take();
        assert!(ensure_registered(&conn, &registered));
        assert_eq!(count.load(Ordering::SeqCst), 3);
    }

    #[test]
    fn only_paired_phones_are_tried() {
        let path = |p: &str| OwnedObjectPath::try_from(p).unwrap();
        let objects: ManagedObjects = HashMap::from([
            (path("/org/bluez/hci0/dev_1"), device(true, "phone", "Pixel 9")),
            (path("/org/bluez/hci0/dev_2"), device(true, "audio-headset", "Buds")),
            (path("/org/bluez/hci0/dev_3"), device(false, "phone", "Someone else's")),
        ]);
        assert_eq!(phones_in(&objects), vec![(path("/org/bluez/hci0/dev_1"), "Pixel 9".to_owned())]);
    }

    #[test]
    fn known_and_named_phones_come_first() {
        let path = |p: &str| OwnedObjectPath::try_from(p).unwrap();
        let pixel = DeviceId([1; 32]);
        let phones = vec![(path("/a"), "Old".to_owned()), (path("/b"), "Pixel 9".to_owned())];
        let wanted = vec![(pixel, "pixel 9".to_owned())];
        assert_eq!(likeliest_first(&phones, &wanted, &HashMap::new()), vec![path("/b"), path("/a")]);
        let known = HashMap::from([(pixel, path("/a"))]);
        assert_eq!(likeliest_first(&phones, &wanted, &known), vec![path("/a"), path("/b")]);
    }

    #[test]
    fn accept_pending_cancels_when_startup_drops_before_connect() {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let (wake_rx, wake_tx) = std::io::pipe().unwrap();
        let cancelled = Arc::new(AtomicBool::new(false));
        let cancel = AcceptCancel::new(cancelled.clone(), wake_tx);

        let started = Instant::now();
        let worker = std::thread::spawn(move || {
            accept_pending(&listener, &wake_rx, &cancelled, Duration::from_secs(10)).is_some()
        });
        std::thread::sleep(Duration::from_millis(30));
        drop(cancel);

        assert!(!worker.join().unwrap());
        assert!(started.elapsed() < Duration::from_secs(2));
    }

    #[test]
    fn accept_pending_times_out_without_connection() {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let (wake_rx, wake_tx) = std::io::pipe().unwrap();
        let cancelled = Arc::new(AtomicBool::new(false));
        let _cancel = AcceptCancel::new(cancelled.clone(), wake_tx);

        assert!(accept_pending(&listener, &wake_rx, &cancelled, Duration::from_millis(40)).is_none());
    }

    #[test]
    fn accept_pending_accepts_stream_and_survives_later_cancel() {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let addr = listener.local_addr().unwrap();
        let (wake_rx, wake_tx) = std::io::pipe().unwrap();
        let cancelled = Arc::new(AtomicBool::new(false));
        let cancel = AcceptCancel::new(cancelled.clone(), wake_tx);

        let worker = std::thread::spawn(move || {
            accept_pending(&listener, &wake_rx, &cancelled, Duration::from_secs(5))
        });
        let mut client = TcpStream::connect(addr).unwrap();
        let mut server = worker.join().unwrap().expect("accepted core stream");
        // Dropping startup cancel after accept must not disrupt the connected stream.
        drop(cancel);

        client.write_all(b"ping").unwrap();
        let mut buf = [0u8; 4];
        server.read_exact(&mut buf).unwrap();
        assert_eq!(&buf, b"ping");
    }
}
