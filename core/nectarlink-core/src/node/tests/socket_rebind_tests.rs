// SPDX-License-Identifier: MPL-2.0
//! The endpoint's UDP sockets (third_party/netwatch) after a network change: one that can't
//! be bound again at once is tried until it can (#1715).

use std::{sync::Arc, time::Duration};

use netwatch::{IpFamily, UdpSocket};

/// Sends to `socket` from another one until it answers with what it got.
async fn arrives(socket: &UdpSocket, wait: Duration) -> bool {
    let to = socket.local_addr().unwrap();
    let from = UdpSocket::bind_local(IpFamily::V4, 0).unwrap();
    let mut buffer = [0_u8; 16];
    let receive = tokio::time::timeout(wait, socket.recv_from(&mut buffer));
    let (sent, received) = tokio::join!(from.send_to(b"hello", to), receive);
    sent.unwrap();
    matches!(received, Ok(Ok((5, _))))
}

#[tokio::test]
async fn a_socket_that_cant_be_bound_again_at_once_comes_back() {
    let socket = Arc::new(UdpSocket::bind_local(IpFamily::V4, 0).unwrap());
    let addr = socket.local_addr().unwrap();

    // The task that reads, as the endpoint's does: nothing else asks for the socket.
    let reading = tokio::spawn({
        let socket = socket.clone();
        async move {
            let mut buffer = [0_u8; 16];
            socket.recv_from(&mut buffer).await.map(|(len, _)| buffer[..len].to_vec())
        }
    });
    tokio::time::sleep(Duration::from_millis(50)).await;

    // The system hasn't let the old socket go when it's bound again.
    let old = socket.second_handle().unwrap();
    socket.rebind().expect_err("the address is still taken");
    assert!(socket.is_closed());
    tokio::time::sleep(Duration::from_millis(400)).await;
    assert!(socket.is_closed(), "the address is still taken");
    assert!(!reading.is_finished(), "reading waits meanwhile");

    drop(old);
    tokio::time::timeout(Duration::from_secs(5), async {
        while socket.is_closed() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("bound again without anyone asking");
    assert_eq!(socket.local_addr().unwrap(), addr, "the same address");
    assert!(!socket.is_broken());

    let from = UdpSocket::bind_local(IpFamily::V4, 0).unwrap();
    from.send_to(b"hello", addr).await.unwrap();
    let read = tokio::time::timeout(Duration::from_secs(5), reading).await.expect("reads again");
    assert_eq!(read.unwrap().unwrap(), b"hello");
}

#[tokio::test(start_paused = true)]
async fn a_socket_waiting_to_be_bound_again_doesnt_take_every_send_as_a_try() {
    let socket = UdpSocket::bind_local(IpFamily::V4, 0).unwrap();
    let addr = socket.local_addr().unwrap();
    let old = socket.second_handle().unwrap();
    socket.rebind().expect_err("the address is still taken");
    drop(old);
    // The first wait isn't over, so this one neither binds nor hangs.
    let error = socket.send_to(b"x", addr).await.unwrap_err();
    assert_eq!(error.kind(), std::io::ErrorKind::BrokenPipe);
    assert!(socket.is_closed());
    // Sending alone brings it back too.
    tokio::time::advance(Duration::from_millis(60)).await;
    socket.send_to(b"x", addr).await.unwrap();
    assert!(!socket.is_closed());
}

#[tokio::test]
async fn a_socket_closed_while_it_waits_stays_closed() {
    let socket = UdpSocket::bind_local(IpFamily::V4, 0).unwrap();
    let addr = socket.local_addr().unwrap();
    let old = socket.second_handle().unwrap();
    socket.rebind().expect_err("the address is still taken");
    drop(old);
    socket.close().await;
    tokio::time::sleep(Duration::from_millis(150)).await;
    socket.send_to(b"x", addr).await.expect_err("closed");
    assert!(socket.is_closed());
}

#[tokio::test]
async fn an_ordinary_rebind_keeps_the_address_and_reads_on() {
    let socket = UdpSocket::bind_local(IpFamily::V4, 0).unwrap();
    let addr = socket.local_addr().unwrap();
    // A free port can be slow to come back here as well: then it's tried again.
    let _ = socket.rebind();
    let mut buffer = [0_u8; 1];
    let _ = tokio::time::timeout(Duration::from_secs(1), socket.recv_from(&mut buffer)).await;
    assert_eq!(socket.local_addr().unwrap(), addr);
    assert!(arrives(&socket, Duration::from_secs(5)).await);
}
