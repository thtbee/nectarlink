// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
use std::{
    fs::File,
    io::{self, BufRead, BufReader, Read},
    os::{
        fd::AsFd,
        unix::{
            fs::{FileTypeExt, MetadataExt},
            net::UnixStream,
        },
    },
    path::Path,
    time::{Duration, Instant},
};

use nectarlink_protocol::{DeviceId, LinuxUnlockChallenge};
use ring::signature::{ECDSA_P256_SHA256_ASN1, UnparsedPublicKey};
use rustix::{
    fs::{Mode, OFlags, openat},
    io::Errno,
    net::{
        AddressFamily, SendFlags, SocketAddrUnix, SocketFlags, SocketType, connect, send, socket_with,
        sockopt,
    },
};
use serde::{Deserialize, Serialize};

use crate::store::{descriptor_path, open_trusted_directory};

const SOCKET_NAME: &str = "nectarlink-phone-unlock.sock";
const VERSION: u32 = 2;
const MAX_REPLY: usize = 1024;

#[derive(Serialize)]
struct Request<'a> {
    version: u32,
    operation: &'static str,
    challenge: &'a LinuxUnlockChallenge,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    wait_asleep: bool,
}

#[derive(Serialize)]
struct Wait<'a> {
    version: u32,
    operation: &'static str,
    phone: &'a DeviceId,
}

/// How long the relay has to say that it holds a [`WaitingLine`].
const WAITING_WITHIN: Duration = Duration::from_secs(2);

/// What the relay says on a [`WaitingLine`].
#[derive(Deserialize)]
struct Event {
    version: u32,
    event: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Response {
    version: u32,
    signature: Vec<u8>,
}

pub(crate) fn request_signature(
    runtime_dir: &Path,
    challenge: &LinuxUnlockChallenge,
    wait_asleep: bool,
    deadline: Instant,
) -> io::Result<Vec<u8>> {
    let mut stream = connect_relay(runtime_dir, challenge.uid)?;
    send_request(
        &stream,
        &Request { version: VERSION, operation: "sign", challenge, wait_asleep },
        deadline,
    )?;
    read_signature(&mut stream, deadline)
}

/// The line a lock screen holds to the relay until its phone starts an attempt. It
/// carries no secret, and nothing that comes over it is an answer: a tap only makes
/// the module begin an attempt of its own.
pub(crate) struct WaitingLine {
    events: BufReader<UnixStream>,
}

impl WaitingLine {
    pub(crate) fn open(
        runtime_dir: &Path,
        uid: u32,
        phone: &DeviceId,
        deadline: Instant,
    ) -> io::Result<Self> {
        let stream = connect_relay(runtime_dir, uid)?;
        send_request(&stream, &Wait { version: VERSION, operation: "wait", phone }, deadline)?;
        Ok(Self::over(stream))
    }

    pub(crate) fn over(stream: UnixStream) -> Self {
        Self { events: BufReader::with_capacity(MAX_REPLY, stream) }
    }

    /// Waits for the relay to say that it holds the line, which it does at once. The system
    /// takes a connection and a request for an app that hangs, too, and nobody would ever
    /// answer then.
    pub(crate) fn is_held(&mut self) -> io::Result<()> {
        let deadline = Instant::now() + WAITING_WITHIN;
        let event = self.next_event(Some(deadline))?;
        // From here on it takes as long as the screen is locked.
        self.events.get_ref().set_read_timeout(None)?;
        if event != "waiting" {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "the relay holds no line"));
        }
        Ok(())
    }

    /// The next event, by `deadline` if there's one.
    fn next_event(&mut self, deadline: Option<Instant>) -> io::Result<String> {
        let mut line = Vec::new();
        loop {
            if let Some(deadline) = deadline {
                self.events.get_ref().set_read_timeout(Some(remaining(deadline)?))?;
            }
            let read = match self.events.fill_buf() {
                Ok([]) => return Err(io::ErrorKind::UnexpectedEof.into()),
                Ok(read) => read,
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                Err(error) => return Err(error),
            };
            let end = read.iter().position(|byte| *byte == b'\n');
            line.extend_from_slice(&read[..end.unwrap_or(read.len())]);
            let taken = end.map_or(read.len(), |end| end + 1);
            self.events.consume(taken);
            if line.len() >= MAX_REPLY {
                return Err(io::Error::new(io::ErrorKind::InvalidData, "relay event too large"));
            }
            if end.is_some() {
                break;
            }
        }
        let event: Event = serde_json::from_slice(&line)?;
        if event.version != VERSION {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "unsupported relay version"));
        }
        Ok(event.event)
    }

    /// Blocks until the phone starts an attempt, for as long as the screen is
    /// locked. An error means that it can't any more.
    pub(crate) fn next_start(&mut self) -> io::Result<()> {
        loop {
            match self.next_event(None)?.as_str() {
                "start" => return Ok(()),
                "replaced" => return Err(io::ErrorKind::ConnectionAborted.into()),
                _ => {}
            }
        }
    }
}

fn send_request(stream: &UnixStream, request: &impl Serialize, deadline: Instant) -> io::Result<()> {
    let request = serde_json::to_vec(request)?;
    let length = u32::try_from(request.len()).map_err(io::Error::other)?;
    stream.set_write_timeout(Some(remaining(deadline)?))?;
    send_all(stream, &length.to_be_bytes())?;
    stream.set_write_timeout(Some(remaining(deadline)?))?;
    send_all(stream, &request)
}

/// Connects to the relay of `uid`'s session, and to nothing else.
fn connect_relay(runtime_dir: &Path, uid: u32) -> io::Result<UnixStream> {
    let directory = open_trusted_directory(runtime_dir, uid, 0o7077)?;
    let socket_path = File::from(openat(
        &directory,
        SOCKET_NAME,
        OFlags::PATH | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::empty(),
    )?);
    let metadata = socket_path.metadata()?;
    if !metadata.file_type().is_socket() || metadata.uid() != uid || metadata.mode() & 0o7777 != 0o600 {
        return Err(io::Error::new(io::ErrorKind::PermissionDenied, "untrusted relay socket"));
    }
    let socket = socket_with(
        AddressFamily::UNIX,
        SocketType::STREAM,
        SocketFlags::NONBLOCK | SocketFlags::CLOEXEC,
        None,
    )?;
    // Pin the checked inode through connect even if the user removes or replaces its path.
    connect(&socket, &SocketAddrUnix::new(descriptor_path(&socket_path))?)?;
    if sockopt::socket_peercred(&socket)?.uid.as_raw() != uid {
        return Err(io::Error::new(io::ErrorKind::PermissionDenied, "wrong relay peer UID"));
    }
    let stream = UnixStream::from(socket);
    stream.set_nonblocking(false)?;
    Ok(stream)
}

/// Writes all of `bytes` without raising SIGPIPE: this code runs inside the screen locker's
/// process, and a relay that closes its end early must not take the locker down with it.
pub(crate) fn send_all(socket: impl AsFd, mut bytes: &[u8]) -> io::Result<()> {
    while !bytes.is_empty() {
        match send(&socket, bytes, SendFlags::NOSIGNAL) {
            Ok(0) => return Err(io::ErrorKind::WriteZero.into()),
            Ok(sent) => bytes = &bytes[sent..],
            Err(Errno::INTR) => continue,
            // SO_SNDTIMEO expired.
            Err(Errno::AGAIN) => {
                return Err(io::Error::new(io::ErrorKind::TimedOut, "phone unlock relay stopped reading"));
            }
            Err(error) => return Err(error.into()),
        }
    }
    Ok(())
}

pub(crate) fn read_signature(stream: &mut UnixStream, deadline: Instant) -> io::Result<Vec<u8>> {
    let mut bytes = [0; MAX_REPLY + 1];
    let mut length = 0;
    loop {
        stream.set_read_timeout(Some(remaining(deadline)?))?;
        match stream.read(&mut bytes[length..]) {
            Ok(0) => break,
            Ok(read) => length += read,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) => return Err(error),
        }
        if length > MAX_REPLY {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "relay response too large"));
        }
    }
    remaining(deadline)?;
    let response: Response = serde_json::from_slice(&bytes[..length])?;
    if response.version != VERSION || response.signature.is_empty() || response.signature.len() > 72 {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "invalid relay response"));
    }
    Ok(response.signature)
}

pub(crate) fn verify_signature(
    public_key: &[u8],
    challenge: &LinuxUnlockChallenge,
    signature: &[u8],
) -> bool {
    UnparsedPublicKey::new(&ECDSA_P256_SHA256_ASN1, public_key)
        .verify(&challenge.signing_bytes(), signature)
        .is_ok()
}

fn remaining(deadline: Instant) -> io::Result<Duration> {
    deadline
        .checked_duration_since(Instant::now())
        .filter(|remaining| !remaining.is_zero())
        .ok_or_else(|| io::Error::new(io::ErrorKind::TimedOut, "phone unlock deadline elapsed"))
}
