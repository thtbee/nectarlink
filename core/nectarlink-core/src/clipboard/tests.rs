// SPDX-License-Identifier: MPL-2.0
//! The received image's bounds (refactor plan §8.1.8, receive side): what
//! size is taken, what is refused, and how much a slow or stalled sender can
//! make the receiver set aside.

use std::{
    io,
    pin::Pin,
    task::{Context, Poll},
};

use nectarlink_protocol::messages::{ClipImage, clip};
use tokio::io::{AsyncRead, ReadBuf};

use super::payload::{self, Payload, Refused};

const KIB: usize = 1024;
const MAX: usize = clip::MAX_IMAGE_BYTES as usize;

/// The byte at `i` of every test stream.
fn byte_at(i: usize) -> u8 {
    (i % 251) as u8
}

/// A sender: `len` bytes of the test pattern, at most `chunk` per read, then
/// either the end of the stream or, with `fail_at`, a reset at that offset.
struct Sender {
    len: usize,
    pos: usize,
    chunk: usize,
    fail_at: Option<usize>,
}

impl Sender {
    fn new(len: usize, chunk: usize) -> Self {
        Self { len, pos: 0, chunk, fail_at: None }
    }
}

impl AsyncRead for Sender {
    fn poll_read(
        mut self: Pin<&mut Self>,
        _cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        if self.fail_at == Some(self.pos) {
            return Poll::Ready(Err(io::ErrorKind::ConnectionReset.into()));
        }
        let end = self.fail_at.unwrap_or(self.len).min(self.len);
        let n = self.chunk.min(end - self.pos).min(buf.remaining());
        let start = self.pos;
        for (i, b) in buf.initialize_unfilled_to(n).iter_mut().enumerate() {
            *b = byte_at(start + i);
        }
        buf.advance(n);
        self.pos += n;
        Poll::Ready(Ok(()))
    }
}

fn assert_pattern(bytes: &[u8], len: usize) {
    assert_eq!(bytes.len(), len);
    if let Some(i) = bytes.iter().enumerate().position(|(i, b)| *b != byte_at(i)) {
        panic!("byte {i} of {len} differs");
    }
}

fn header(size: u64) -> ClipImage {
    ClipImage { mime: "image/png".into(), size, no_history: false }
}

#[tokio::test]
async fn an_image_of_exactly_the_cap_is_taken() {
    assert!(header(clip::MAX_IMAGE_BYTES).is_valid());
    let mut sender = Sender::new(MAX, 64 * KIB);
    let bytes = payload::read(&mut sender, clip::MAX_IMAGE_BYTES).await.expect("taken");
    assert_pattern(&bytes, MAX);
    assert_eq!(sender.pos, MAX);
}

#[tokio::test]
async fn one_byte_over_the_cap_is_refused_before_anything_is_read() {
    assert!(!header(clip::MAX_IMAGE_BYTES + 1).is_valid());
    let mut sender = Sender::new(MAX + 1, 64 * KIB);
    assert_eq!(payload::read(&mut sender, clip::MAX_IMAGE_BYTES + 1).await, Err(Refused::Size));
    assert_eq!(sender.pos, 0);
    assert_eq!(payload::read(&mut sender, u64::MAX).await, Err(Refused::Size));
    assert_eq!(sender.pos, 0);
}

#[tokio::test]
async fn an_empty_image_is_refused() {
    assert!(!header(0).is_valid());
    let mut sender = Sender::new(10, 64 * KIB);
    assert_eq!(payload::read(&mut sender, 0).await, Err(Refused::Size));
    assert_eq!(sender.pos, 0);
}

#[tokio::test]
async fn a_stream_that_ends_early_is_refused() {
    for size in [1, 64 * KIB - 1, 64 * KIB, 64 * KIB + 1, 1_000_003, MAX] {
        for short in [0, size - 1, size / 2] {
            let mut sender = Sender::new(short, 64 * KIB);
            assert_eq!(
                payload::read(&mut sender, size as u64).await,
                Err(Refused::EndedEarly),
                "{short} of {size} bytes"
            );
        }
    }
}

#[tokio::test]
async fn a_stream_reset_partway_is_refused() {
    for fail_at in [0, 1, 64 * KIB, 300_000] {
        let mut sender = Sender::new(1_000_003, 16 * KIB);
        sender.fail_at = Some(fail_at);
        assert_eq!(
            payload::read(&mut sender, 1_000_003).await,
            Err(Refused::EndedEarly),
            "reset at {fail_at}"
        );
    }
}

#[tokio::test]
async fn any_read_sizes_give_the_same_bytes() {
    for (size, chunk) in [
        (70_000, 1),
        (1_000_003, 1_200),
        (1_000_003, 16 * KIB),
        (1_000_003, 64 * KIB - 1),
        (1_000_003, 64 * KIB),
        (1_000_003, 100_000),
        (64 * KIB, 64 * KIB),
        (1, 1),
    ] {
        let mut sender = Sender::new(size, chunk);
        let bytes = payload::read(&mut sender, size as u64).await.expect("taken");
        assert_pattern(&bytes, size);
    }
}

#[tokio::test]
async fn nothing_past_the_declared_size_is_read() {
    for chunk in [1_200, 64 * KIB, 100_000] {
        let mut sender = Sender::new(200_000 + 5_000, chunk);
        let bytes = payload::read(&mut sender, 200_000).await.expect("taken");
        assert_pattern(&bytes, 200_000);
        assert_eq!(sender.pos, 200_000, "reads of {chunk}");
    }
}

/// Pushes `size` bytes in `chunk`-byte pieces, checking after every one that
/// what is set aside stays within `max(64 KiB, 4 x received)` (§7.3 H7), so a
/// sender that declares 32 MiB and stalls holds at most a few times what it sent.
fn push_checked(size: usize, chunk: usize) -> Payload {
    let mut payload = Payload::new(size as u64).expect("valid size");
    assert!(payload.capacity() <= size.min(64 * KIB), "{} up front", payload.capacity());
    let piece = vec![7u8; chunk];
    let mut sent = 0;
    while sent < size {
        let n = chunk.min(size - sent);
        payload.push(&piece[..n]);
        sent += n;
        assert_eq!(payload.received(), sent);
        assert!(
            payload.capacity() <= (64 * KIB).max(4 * sent),
            "{} set aside after {sent} of {size} bytes in {chunk}-byte reads",
            payload.capacity()
        );
    }
    payload
}

#[test]
fn a_stalled_sender_cannot_make_the_receiver_set_aside_much() {
    for (size, chunk) in [
        (MAX, 64 * KIB),
        (MAX, 1_200),
        (MAX, 64 * KIB - 1),
        (20 * KIB * KIB + 3, 64 * KIB),
        (100_000, 64 * KIB),
        (1, 1),
    ] {
        assert_eq!(push_checked(size, chunk).into_bytes().len(), size);
    }
}
