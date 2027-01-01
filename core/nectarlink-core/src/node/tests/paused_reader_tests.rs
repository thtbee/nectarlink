// SPDX-License-Identifier: MPL-2.0
//! A device that stops reading for a moment (a paused transfer, slow storage) keeps its
//! connection, however many packets wait for it. noq 1.4 closed it at 1,024 of them.

use std::{net::SocketAddr, time::Duration};

use iroh::endpoint::presets;

use super::{IDLE_TIMEOUT, KEEP_ALIVE_INTERVAL, transport_config};

const ALPN: &[u8] = b"nectarlink-test/paused-reader";
/// More than a stream takes before it's read (`TransportTuning::stream_window`).
const SIZE: usize = 20 << 20;

async fn endpoint() -> iroh::Endpoint {
    let transport = transport_config(&crate::TransportTuning::default(), KEEP_ALIVE_INTERVAL, IDLE_TIMEOUT);
    iroh::Endpoint::builder(presets::Minimal)
        .relay_mode(iroh::RelayMode::Disabled)
        .alpns(vec![ALPN.to_vec()])
        .transport_config(transport)
        .clear_ip_transports()
        .bind_addr(SocketAddr::from(([127, 0, 0, 1], 0)))
        .unwrap()
        .bind()
        .await
        .unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_reader_that_stops_for_a_moment_keeps_the_connection() {
    let (sender, reader) = (endpoint().await, endpoint().await);
    let to = iroh::EndpointAddr::new(reader.id()).with_ip_addr(reader.bound_sockets()[0]);
    let sent: Vec<u8> = (0..SIZE).map(|i| (i / 1000) as u8).collect();

    let sending = tokio::spawn({
        let (sender, sent) = (sender.clone(), sent.clone());
        async move {
            let conn = sender.connect(to, ALPN).await.unwrap();
            let mut send = conn.open_uni().await.unwrap();
            send.write_all(&sent).await.expect("the other side only waits");
            send.finish().unwrap();
            // Until the reader has it all and closes.
            conn.closed().await;
        }
    });

    let conn = reader.accept().await.unwrap().await.unwrap();
    let mut recv = conn.accept_uni().await.unwrap();
    // Nothing is read until the stream's window is full.
    let full = u64::from(crate::TransportTuning::default().stream_window);
    tokio::time::timeout(Duration::from_secs(60), async {
        while conn.stats().udp_rx.bytes < full {
            assert!(conn.close_reason().is_none(), "closed while the reader waits");
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("the window fills");
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert!(conn.close_reason().is_none(), "closed while the reader waits");

    let mut got = Vec::with_capacity(SIZE);
    let mut buffer = vec![0_u8; 1 << 20];
    while let Some(n) = recv.read(&mut buffer).await.expect("goes on reading") {
        got.extend_from_slice(&buffer[..n]);
    }
    assert!(got == sent, "all of it, in order");
    conn.close(0_u32.into(), b"done");
    sending.await.unwrap();
    sender.close().await;
    reader.close().await;
}
