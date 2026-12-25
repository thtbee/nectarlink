// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Texts and the phone book on Windows. Links go through Winsock, which looks
//! the service up on the iPhone by itself. What the iPhone connects to is a
//! service of `Windows.Devices.Bluetooth.Rfcomm`.

use std::io::{self, Read, Write};

use nectarlink_iphone_bt::radio::parse_address;
use nectarlink_iphone_texts::{ANSWER_WITHIN, Door, NEWS_UUID16, Reach, ReachError, Stream};
use windows::{
    Devices::Bluetooth::Rfcomm::{RfcommServiceId, RfcommServiceProvider},
    Foundation::TypedEventHandler,
    Networking::Sockets::{
        SocketProtectionLevel, StreamSocket, StreamSocketListener,
        StreamSocketListenerConnectionReceivedEventArgs,
    },
    Storage::Streams::{Buffer, IInputStream, IOutputStream, InputStreamOptions},
    Win32::Networking::WinSock::{
        INVALID_SOCKET, SEND_RECV_FLAGS, SO_RCVTIMEO, SO_SNDTIMEO, SOCK_STREAM, SOCKADDR, SOCKET, SOL_SOCKET,
        closesocket, connect, recv, send, setsockopt, socket,
    },
    core::{GUID, HSTRING, Ref, Result as WinResult},
};

use super::{buffer, bytes, keep_mta};
use crate::texts::{News, listen_to, uuid};

const AF_BTH: u16 = 32;
const BTHPROTO_RFCOMM: i32 = 3;
/// `SOL_RFCOMM` and `SO_BTH_ENCRYPT` (ws2bth.h): the link has to be encrypted.
const SOL_RFCOMM: i32 = 3;
const SO_BTH_ENCRYPT: i32 = 2;

/// Winsock's words for why nothing connected.
const ACCESS: i32 = 10_013;
const REFUSED: i32 = 10_061;
const NO_ADDRESS: i32 = 10_049;
const NO_SERVICE: i32 = 10_108;

#[repr(C, packed(1))]
struct SockaddrBth {
    address_family: u16,
    bt_addr: u64,
    service_class_id: GUID,
    port: u32,
}

/// The way to iPhones, and the service they bring news to.
pub struct Doors {
    service: Option<Service>,
}

impl std::fmt::Debug for Doors {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Doors").field("hears", &self.service.is_some()).finish()
    }
}

impl Doors {
    /// Without the service, new texts are found by their notifications.
    pub fn open(news: News) -> Result<Doors, String> {
        keep_mta();
        // Starts Winsock, which std does on first use.
        drop(std::net::TcpListener::bind(("127.0.0.1", 0)));
        let service = Service::start(news);
        if let Err(e) = &service {
            tracing::info!(error = %e, "Windows has no place for iPhones to say that a text came");
        }
        Ok(Doors { service: service.ok() })
    }

    pub fn reach(&self) -> Box<dyn Reach> {
        Box::new(Sockets)
    }
}

struct Sockets;

impl Reach for Sockets {
    fn open(&mut self, address: &str, door: Door) -> Result<Box<dyn Stream>, ReachError> {
        let bt_addr = parse_address(address).ok_or(ReachError::NotPaired)?;
        let known = super::paired_phones().iter().any(|p| parse_address(&p.address) == Some(bt_addr));
        if !known {
            return Err(ReachError::NotPaired);
        }
        let socket = Socket::open(bt_addr, door).map_err(|e| why(&e))?;
        Ok(Box::new(socket))
    }
}

fn why(error: &io::Error) -> ReachError {
    match error.raw_os_error() {
        // The iPhone is there, and has no such service for this PC.
        Some(ACCESS | REFUSED | NO_ADDRESS | NO_SERVICE) => ReachError::NotAllowed,
        Some(_) => ReachError::Away,
        None => ReachError::Failed(error.to_string()),
    }
}

struct Socket(SOCKET);

// SAFETY: a socket handle may be used from any thread; this one has one owner.
unsafe impl Send for Socket {}

impl Socket {
    fn open(bt_addr: u64, door: Door) -> io::Result<Socket> {
        // SAFETY: plain Winsock calls on a socket this function owns, with
        // values that outlive them.
        unsafe {
            let s = socket(i32::from(AF_BTH), SOCK_STREAM, BTHPROTO_RFCOMM)?;
            if s == INVALID_SOCKET {
                return Err(io::Error::last_os_error());
            }
            let this = Socket(s);
            let millis = u32::try_from(ANSWER_WITHIN.as_millis()).unwrap_or(20_000).to_ne_bytes();
            for (level, option, value) in [
                (SOL_SOCKET, SO_RCVTIMEO, millis),
                (SOL_SOCKET, SO_SNDTIMEO, millis),
                (SOL_RFCOMM, SO_BTH_ENCRYPT, 1_u32.to_ne_bytes()),
            ] {
                if setsockopt(s, level, option, Some(&value)) != 0 {
                    return Err(io::Error::last_os_error());
                }
            }
            let service_class_id = GUID::from_u128(uuid(door.uuid16()));
            let addr = SockaddrBth { address_family: AF_BTH, bt_addr, service_class_id, port: 0 };
            let length = std::mem::size_of::<SockaddrBth>() as i32;
            if connect(s, std::ptr::from_ref(&addr).cast::<SOCKADDR>(), length) != 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(this)
        }
    }
}

impl Read for Socket {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        // SAFETY: receives into a slice this call borrows.
        let count = unsafe { recv(self.0, out, SEND_RECV_FLAGS(0)) };
        usize::try_from(count).map_err(|_| io::Error::last_os_error())
    }
}

impl Write for Socket {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        // SAFETY: sends from a slice this call borrows.
        let count = unsafe { send(self.0, bytes, SEND_RECV_FLAGS(0)) };
        usize::try_from(count).map_err(|_| io::Error::last_os_error())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Drop for Socket {
    fn drop(&mut self) {
        // SAFETY: the socket this owns, closed once.
        unsafe { closesocket(self.0) };
    }
}

// ---- What the iPhone connects to ----

/// The Message Notification Server.
struct Service {
    provider: RfcommServiceProvider,
    listener: StreamSocketListener,
    token: i64,
}

/// What Windows adds to the service's record, each as the Bluetooth
/// specification writes it: that it's version 1.2 of the Message Access
/// Profile, its name, and that it takes news.
const RECORD: [(u32, &[u8]); 3] = [
    // ProfileDescriptorList: [[0x1134, 0x0102]]
    (0x0009, &[0x35, 0x08, 0x35, 0x06, 0x19, 0x11, 0x34, 0x09, 0x01, 0x02]),
    // ServiceName
    (0x0100, b"\x25\x0ANectarLink"),
    // MapSupportedFeatures: notification registration and notification
    (0x0317, &[0x0A, 0x00, 0x00, 0x00, 0x03]),
];

impl Service {
    fn start(news: News) -> WinResult<Service> {
        let id = RfcommServiceId::FromShortId(u32::from(NEWS_UUID16))?;
        let provider = RfcommServiceProvider::CreateAsync(&id)?.join()?;
        let record = provider.SdpRawAttributes()?;
        for (attribute, value) in RECORD {
            record.Insert(attribute, &buffer(value)?)?;
        }
        let listener = StreamSocketListener::new()?;
        let token = listener.ConnectionReceived(&TypedEventHandler::new(
            move |_, args: Ref<'_, StreamSocketListenerConnectionReceivedEventArgs>| {
                if let Some(args) = args.as_ref() {
                    let socket = args.Socket()?;
                    let from = socket.Information()?.RemoteHostName()?.RawName()?.to_string_lossy();
                    // "(A4:83:E7:12:34:56)"
                    let address = from.trim_matches(['(', ')']).to_uppercase();
                    listen_to(Box::new(Incoming::new(socket)?), Some(address), news.clone());
                }
                Ok(())
            },
        ))?;
        let service = Service { provider, listener, token };
        let name: HSTRING = service.provider.ServiceId()?.AsString()?;
        let level = SocketProtectionLevel::BluetoothEncryptionAllowNullAuthentication;
        service.listener.BindServiceNameWithProtectionLevelAsync(&name, level)?.join()?;
        service.provider.StartAdvertising(&service.listener)?;
        Ok(service)
    }
}

impl Drop for Service {
    fn drop(&mut self) {
        let _ = self.provider.StopAdvertising();
        let _ = self.listener.RemoveConnectionReceived(self.token);
        let _ = self.listener.Close();
    }
}

/// A link the iPhone opened. It stays open and silent between news.
struct Incoming {
    socket: StreamSocket,
    input: IInputStream,
    output: IOutputStream,
}

// SAFETY: a socket of Windows' own and its two streams are agile objects, which
// any thread may use; the types of the streams just don't say so. One thread
// has them at a time.
unsafe impl Send for Incoming {}

impl Incoming {
    fn new(socket: StreamSocket) -> WinResult<Incoming> {
        Ok(Incoming { input: socket.InputStream()?, output: socket.OutputStream()?, socket })
    }
}

impl Read for Incoming {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        let count = u32::try_from(out.len()).unwrap_or(u32::MAX);
        let read = || {
            let into = Buffer::Create(count)?;
            let got = self.input.ReadAsync(&into, count, InputStreamOptions::Partial)?.join()?;
            bytes(&got)
        };
        let got = read().map_err(|e| io::Error::from_raw_os_error(e.code().0))?;
        out[..got.len()].copy_from_slice(&got);
        Ok(got.len())
    }
}

impl Write for Incoming {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        let count = buffer(bytes).and_then(|b| self.output.WriteAsync(&b)?.join());
        count.map(|c| c as usize).map_err(|e| io::Error::from_raw_os_error(e.code().0))
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Drop for Incoming {
    fn drop(&mut self) {
        let _ = self.socket.Close();
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;

    #[test]
    fn what_windows_says_becomes_a_reason() {
        let says = |code| why(&io::Error::from_raw_os_error(code));
        assert_eq!(says(10_061), ReachError::NotAllowed);
        assert_eq!(says(10_108), ReachError::NotAllowed);
        // Its host is down, and nothing answered.
        assert_eq!(says(10_064), ReachError::Away);
        assert_eq!(says(10_060), ReachError::Away);
        assert_eq!(std::mem::size_of::<SockaddrBth>(), 30, "as Windows expects it");
    }

    /// Each value says how long it is.
    #[test]
    fn the_services_record_is_well_formed() {
        for (_, value) in RECORD {
            let length = match value[0] {
                0x35 | 0x25 => usize::from(value[1]) + 2,
                0x0A => 5,
                other => panic!("0x{other:02x}"),
            };
            assert_eq!(value.len(), length);
        }
    }

    /// Asks this PC for real: with or without Bluetooth nothing fails, and
    /// nobody it isn't paired with is called.
    #[test]
    fn a_stranger_isnt_called() {
        let doors = Doors::open(Arc::new(|_| {})).unwrap();
        eprintln!("{doors:?}");
        let nobody = doors.reach().open("02:00:00:00:00:01", Door::Messages);
        assert!(matches!(nobody, Err(ReachError::NotPaired)));
    }
}
