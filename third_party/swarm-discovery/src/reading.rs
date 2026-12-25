// NectarLink patch: this file is new. Upstream read in `receiver.rs`, and the first
// error it got there ended it.
use std::{
    future::poll_fn,
    io,
    net::SocketAddr,
    task::{Context, Poll},
    time::Duration,
};
use tokio::{io::ReadBuf, net::UdpSocket};

/// The largest packet mDNS allows, with its IP and UDP headers (RFC 6762 §17).
const LARGEST_PACKET: usize = 9000;
/// How long to wait after an error before reading again.
const PAUSE: Duration = Duration::from_millis(100);
/// So many errors in a row, about five seconds of them, and the socket is given up.
const GIVE_UP_AFTER: u32 = 50;
/// So many reads in a row that brought nothing, and each further one waits too.
const PACE_AFTER: u32 = 1000;

/// Where packets come from: a UDP socket, or what stands in for one in a test.
pub trait Packets {
    fn poll_packet(
        &self,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<SocketAddr>>;
}

impl Packets for UdpSocket {
    fn poll_packet(
        &self,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<SocketAddr>> {
        self.poll_recv_from(cx, buf)
    }
}

/// Hands every packet that arrives on `socket` to `packet`. Returns only when the socket
/// has given nothing but errors for a while, with the last of them.
pub async fn read_packets(
    socket: &impl Packets,
    mut packet: impl FnMut(&[u8], SocketAddr),
) -> io::Error {
    let mut buf = vec![0; LARGEST_PACKET];
    let mut errors = 0;
    let mut nothing = 0;
    loop {
        let mut read = ReadBuf::new(&mut buf);
        match poll_fn(|cx| socket.poll_packet(cx, &mut read)).await {
            Ok(from) if !read.filled().is_empty() => {
                errors = 0;
                nothing = 0;
                packet(read.filled(), from);
                continue;
            }
            Ok(_) => {}
            Err(error) if is_about_one_packet(&error) => {
                tracing::debug!("a packet couldn't be read: {}", error);
            }
            Err(error) => {
                tracing::debug!("error reading from the socket: {}", error);
                errors += 1;
                if errors >= GIVE_UP_AFTER {
                    return error;
                }
                tokio::time::sleep(PAUSE).await;
                continue;
            }
        }
        // That took a packet off the socket, so it works, and the next one is read at once.
        // Should a socket ever answer like this without one, it doesn't spin.
        errors = 0;
        nothing += 1;
        if nothing >= PACE_AFTER {
            tokio::time::sleep(PAUSE / 10).await;
        }
    }
}

/// Whether `error` tells of a single packet, and the socket is as good as before. Windows
/// has such errors: a packet larger than the room for it (WSAEMSGSIZE; other systems hand
/// over its start), and one sent from this socket that couldn't be delivered
/// (WSAECONNRESET, WSAENETRESET).
fn is_about_one_packet(error: &io::Error) -> bool {
    cfg!(windows) && matches!(error.raw_os_error(), Some(10040 | 10052 | 10054))
}
