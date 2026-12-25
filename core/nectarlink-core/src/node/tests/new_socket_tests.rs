// SPDX-License-Identifier: MPL-2.0
//! The patched netwatch (third_party/netwatch): a new socket on request.

use std::{net::SocketAddr, time::Duration};

use netwatch::{UdpSocket, handles_of};

async fn arrives(socket: &UdpSocket, at: SocketAddr) -> bool {
    let sender = UdpSocket::bind_local_v4(0).unwrap();
    sender.send_to(b"hello", at).await.unwrap();
    let mut buffer = [0u8; 16];
    tokio::time::timeout(Duration::from_secs(5), socket.recv_from(&mut buffer))
        .await
        .is_ok_and(|got| got.is_ok_and(|(len, _)| &buffer[..len] == b"hello"))
}

#[tokio::test]
async fn a_socket_taken_away_works_again_once_replaced() {
    let socket = UdpSocket::bind_local_v4(0).unwrap();
    let addr = socket.local_addr().unwrap();
    let handles = handles_of(&[addr]);
    assert_eq!(handles.len(), 1);
    assert!(arrives(&socket, addr).await);

    handles[0].take_away();
    assert_eq!(handles[0].local_addr(), None);
    assert!(socket.send_to(b"x", addr).await.is_err());

    handles[0].replace().unwrap();
    assert_eq!(handles[0].local_addr(), Some(addr), "the same port");
    assert!(arrives(&socket, addr).await);
}

#[tokio::test]
async fn another_port_is_taken_when_its_own_is_gone() {
    let socket = UdpSocket::bind_local_v4(0).unwrap();
    let addr = socket.local_addr().unwrap();
    let handle = handles_of(&[addr]).pop().unwrap();
    handle.take_away();
    let _thief = std::net::UdpSocket::bind(addr).unwrap();
    handle.replace().unwrap();
    let now = handle.local_addr().unwrap();
    assert_ne!(now, addr);
    assert!(arrives(&socket, now).await);
}

/// The system let go of the old port only after another one was taken: nothing goes back to it.
#[tokio::test]
async fn a_replaced_socket_isnt_bound_to_its_old_port_later() {
    let socket = UdpSocket::bind_local_v4(0).unwrap();
    let addr = socket.local_addr().unwrap();
    let handle = handles_of(&[addr]).pop().unwrap();
    let old = socket.second_handle().unwrap();
    socket.rebind().expect_err("the address is still taken");
    handle.replace().unwrap();
    let now = handle.local_addr().unwrap();
    assert_ne!(now, addr);
    drop(old);
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(arrives(&socket, now).await);
    assert_eq!(handle.local_addr(), Some(now));
}

#[tokio::test]
async fn a_closed_socket_stays_closed_and_a_dropped_one_is_forgotten() {
    let socket = UdpSocket::bind_local_v4(0).unwrap();
    let addr = socket.local_addr().unwrap();
    let handle = handles_of(&[addr]).pop().unwrap();
    socket.close().await;
    handle.replace().unwrap();
    assert!(socket.is_closed());
    drop(socket);
    assert_eq!(handle.local_addr(), None);
    assert!(handles_of(&[addr]).is_empty());
}
