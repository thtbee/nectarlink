// SPDX-License-Identifier: MPL-2.0
//! The bytes of a received clipboard image: how the buffer that holds them
//! starts and grows, and the read loop that fills it.
//!
//! Self-contained (std, tokio and the protocol crate only), so
//! `tests/perf_benches.rs` can include this same file and measure the real
//! growth, with chunk boundaries a live stream can't be made to produce.

use nectarlink_protocol::messages::clip;
use tokio::io::{AsyncRead, AsyncReadExt};

/// How much is read from the stream at a time, and the most the buffer
/// holds before any bytes arrive.
const CHUNK: usize = 64 * 1024;

/// Why an image's bytes were refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Refused {
    /// The declared size is zero, over the clipboard's image cap, or
    /// doesn't fit this platform's address space.
    Size,
    /// The stream ended, failed or was reset before the declared size arrived.
    EndedEarly,
}

/// The bytes received so far for an image of a declared size.
#[derive(Debug)]
pub(crate) struct Payload {
    bytes: Vec<u8>,
    size: usize,
}

impl Payload {
    /// An empty payload for an image declared as `size` bytes.
    pub(crate) fn new(size: u64) -> Result<Self, Refused> {
        if size == 0 || size > clip::MAX_IMAGE_BYTES {
            return Err(Refused::Size);
        }
        let size = usize::try_from(size).map_err(|_| Refused::Size)?;
        Ok(Self { bytes: Vec::with_capacity(size.min(CHUNK)), size })
    }

    /// Bytes still to come.
    fn remaining(&self) -> usize {
        self.size - self.bytes.len()
    }

    /// Appends `chunk`, which the caller has kept within [`Self::remaining`].
    pub(crate) fn push(&mut self, chunk: &[u8]) {
        self.bytes.extend_from_slice(chunk);
    }

    /// Bytes received so far.
    #[cfg(test)]
    pub(crate) fn received(&self) -> usize {
        self.bytes.len()
    }

    /// What the buffer has reserved, received or not.
    #[cfg(test)]
    pub(crate) fn capacity(&self) -> usize {
        self.bytes.capacity()
    }

    /// The finished image.
    pub(crate) fn into_bytes(self) -> Vec<u8> {
        self.bytes
    }
}

/// Reads exactly `size` bytes of an image from `recv`, and nothing past them.
pub(crate) async fn read<R: AsyncRead + Unpin>(recv: &mut R, size: u64) -> Result<Vec<u8>, Refused> {
    let mut payload = Payload::new(size)?;
    let mut buf = vec![0u8; CHUNK];
    while payload.remaining() > 0 {
        let want = payload.remaining().min(buf.len());
        match recv.read(&mut buf[..want]).await {
            Ok(n) if n > 0 => payload.push(&buf[..n]),
            _ => return Err(Refused::EndedEarly),
        }
    }
    Ok(payload.into_bytes())
}
