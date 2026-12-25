// SPDX-License-Identifier: MPL-2.0
//! The mDNS sockets' reading (third_party/swarm-discovery): a packet that can't be read,
//! and other errors, are passed over, and a socket that has nothing else ends it.

use std::{
    io,
    net::SocketAddr,
    sync::{
        Arc,
        atomic::{AtomicU32, Ordering},
    },
    task::{Context, Poll},
    time::Duration,
};

use swarm_discovery::reading::{Packets, read_packets};
use tokio::{io::ReadBuf, net::UdpSocket, sync::mpsc, time::Instant};

/// Larger than the 9,000 bytes there's room for, and small enough for macOS to send.
const TOO_LARGE: usize = 9_100;

/// Reads from `socket` on its own task, passing on what arrives.
fn reading(socket: Arc<UdpSocket>) -> (mpsc::UnboundedReceiver<Vec<u8>>, tokio::task::JoinHandle<io::Error>) {
    let (heard, packets) = mpsc::unbounded_channel();
    let task = tokio::spawn(async move {
        read_packets(&*socket, |packet, _| {
            let _ = heard.send(packet.to_vec());
        })
        .await
    });
    (packets, task)
}

/// Sends `packet` until it's heard: a full socket drops some, on loopback too.
async fn hears(
    packets: &mut mpsc::UnboundedReceiver<Vec<u8>>,
    from: &UdpSocket,
    to: SocketAddr,
    packet: &[u8],
) {
    tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            from.send_to(packet, to).await.unwrap();
            while let Ok(heard) = tokio::time::timeout(Duration::from_millis(50), packets.recv()).await {
                if heard.expect("still reading") == packet {
                    return;
                }
            }
        }
    })
    .await
    .expect("an ordinary packet is read");
}

async fn loopback() -> (Arc<UdpSocket>, SocketAddr) {
    let socket = UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let addr = socket.local_addr().unwrap();
    (Arc::new(socket), addr)
}

#[tokio::test]
async fn a_packet_too_large_to_read_is_passed_over() {
    let ((socket, to), (from, _)) = (loopback().await, loopback().await);
    let (mut packets, task) = reading(socket);
    hears(&mut packets, &from, to, b"before").await;
    from.send_to(&[7; TOO_LARGE], to).await.unwrap();
    hears(&mut packets, &from, to, b"after").await;

    // Many of them, more than the errors that end it, a few at a time so they all fit.
    for _ in 0..20 {
        for _ in 0..4 {
            from.send_to(&[7; TOO_LARGE], to).await.unwrap();
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    hears(&mut packets, &from, to, b"after many").await;
    assert!(!task.is_finished());
    task.abort();
}

#[tokio::test]
async fn a_packet_of_the_largest_size_is_read_whole() {
    let ((socket, to), (from, _)) = (loopback().await, loopback().await);
    let (mut packets, task) = reading(socket);
    hears(&mut packets, &from, to, &[7; 9_000]).await;
    hears(&mut packets, &from, to, &[7; 1_473]).await;
    task.abort();
}

/// Windows reports a packet nobody took as an error of the socket it was sent from.
#[tokio::test]
async fn a_packet_sent_to_nobody_is_passed_over() {
    let ((socket, to), (from, _)) = (loopback().await, loopback().await);
    let (closed, nobody) = loopback().await;
    drop(closed);
    let (mut packets, task) = reading(socket.clone());
    for _ in 0..60 {
        let _ = socket.send_to(b"anyone?", nobody).await;
    }
    hears(&mut packets, &from, to, b"after").await;
    assert!(!task.is_finished());
    task.abort();
}

/// A socket that answers what `answer` says to the read with that number.
struct Answers<F> {
    reads: AtomicU32,
    answer: F,
}

impl<F: Fn(u32) -> Option<io::Result<&'static [u8]>>> Answers<F> {
    fn new(answer: F) -> Self {
        Self { reads: AtomicU32::new(0), answer }
    }

    fn reads(&self) -> u32 {
        self.reads.load(Ordering::Relaxed)
    }
}

impl<F: Fn(u32) -> Option<io::Result<&'static [u8]>>> Packets for Answers<F> {
    fn poll_packet(&self, _: &mut Context<'_>, buf: &mut ReadBuf<'_>) -> Poll<io::Result<SocketAddr>> {
        let read = self.reads.fetch_add(1, Ordering::Relaxed);
        match (self.answer)(read) {
            Some(packet) => Poll::Ready(packet.map(|packet| {
                buf.put_slice(packet);
                ([127, 0, 0, 1], 5353).into()
            })),
            // Nothing more comes: the test's own time limit ends it.
            None => Poll::Pending,
        }
    }
}

fn no_socket() -> io::Error {
    io::Error::other("no socket")
}

#[tokio::test(start_paused = true)]
async fn a_dead_socket_ends_it_without_spinning() {
    let dead = Answers::new(|_| Some(Err(no_socket())));
    let start = Instant::now();
    let error = read_packets(&dead, |_, _| panic!("nothing arrives")).await;
    assert_eq!(error.to_string(), "no socket", "the reason is handed on");
    let took = start.elapsed();
    assert!((Duration::from_secs(3)..Duration::from_secs(10)).contains(&took), "{took:?}");
    assert_eq!(dead.reads(), 50, "a pause after each");
}

#[tokio::test(start_paused = true)]
async fn errors_between_packets_never_add_up() {
    // 49 errors, a packet, and so on.
    let shaky = Answers::new(|n| {
        (n < 5_000).then(|| if n % 50 == 49 { Ok(&b"packet"[..]) } else { Err(no_socket()) })
    });
    let mut packets = 0;
    let ended =
        tokio::time::timeout(Duration::from_secs(3_600), read_packets(&shaky, |_, _| packets += 1)).await;
    assert!(ended.is_err(), "still reading");
    assert_eq!(packets, 100);
}

#[tokio::test(start_paused = true)]
async fn a_socket_with_only_empty_packets_doesnt_spin() {
    let empty = Answers::new(|_| Some(Ok(&b""[..])));
    let ended =
        tokio::time::timeout(Duration::from_secs(10), read_packets(&empty, |_, _| panic!("nothing in them")))
            .await;
    assert!(ended.is_err(), "still reading");
    assert!(empty.reads() <= 2_100, "{} reads in ten seconds", empty.reads());
}
