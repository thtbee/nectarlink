// SPDX-License-Identifier: MPL-2.0
//! Length-prefixed framing: `unsigned LEB128 length || payload` (protocol §3).

use tokio::io::{AsyncBufRead, AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

use crate::ProtocolError;

/// Maximum payload length of a frame on control and RPC streams (1 MiB).
pub const MAX_FRAME_LEN: usize = 1 << 20;

/// The longest LEB128 prefix we accept: 4 bytes encodes up to 2^28 - 1.
pub const MAX_FRAME_PREFIX_LEN: usize = 4;

/// Initial cap when allocating a receive buffer for a large declared frame length,
/// so a truncated or malicious length prefix cannot force an upfront 1 MiB allocation.
const INITIAL_READ_CAP: usize = 64 * 1024;

/// Maximum total frame size coalesced on the stack in [`write_frame`] to avoid
/// two separate async writes for typical control messages.
const INLINE_WRITE_BUF: usize = 512;

/// Encodes `len` as unsigned LEB128 into `out` and returns the number of bytes written.
pub fn encode_frame_prefix(mut len: usize, out: &mut [u8; MAX_FRAME_PREFIX_LEN]) -> usize {
    let mut n = 0;
    loop {
        let byte = (len & 0x7f) as u8;
        len >>= 7;
        if len == 0 {
            out[n] = byte;
            return n + 1;
        }
        out[n] = byte | 0x80;
        n += 1;
    }
}

/// Encodes one frame into a new buffer.
pub fn encode_frame(payload: &[u8]) -> Result<Vec<u8>, ProtocolError> {
    if payload.len() > MAX_FRAME_LEN {
        return Err(ProtocolError::FrameTooLarge(payload.len()));
    }
    let mut prefix = [0u8; MAX_FRAME_PREFIX_LEN];
    let prefix_len = encode_frame_prefix(payload.len(), &mut prefix);
    let mut out = Vec::with_capacity(prefix_len + payload.len());
    out.extend_from_slice(&prefix[..prefix_len]);
    out.extend_from_slice(payload);
    Ok(out)
}

/// Decodes one frame from the start of `buf`.
///
/// Returns `Ok(None)` if `buf` doesn't yet contain a complete frame, or
/// `Ok(Some((payload, consumed)))` with the number of bytes consumed.
pub fn decode_frame(buf: &[u8]) -> Result<Option<(&[u8], usize)>, ProtocolError> {
    let mut len = 0usize;
    for (i, &byte) in buf.iter().enumerate().take(MAX_FRAME_PREFIX_LEN) {
        len |= ((byte & 0x7f) as usize) << (7 * i);
        if byte & 0x80 == 0 {
            if len > MAX_FRAME_LEN {
                return Err(ProtocolError::FrameTooLarge(len));
            }
            let start = i + 1;
            let end = start + len;
            return Ok((buf.len() >= end).then(|| (&buf[start..end], end)));
        }
    }
    if buf.len() >= MAX_FRAME_PREFIX_LEN { Err(ProtocolError::BadLength) } else { Ok(None) }
}

/// Writes one frame to an async writer.
pub async fn write_frame<W: AsyncWrite + Unpin>(writer: &mut W, payload: &[u8]) -> Result<(), ProtocolError> {
    if payload.len() > MAX_FRAME_LEN {
        return Err(ProtocolError::FrameTooLarge(payload.len()));
    }
    let mut prefix = [0u8; MAX_FRAME_PREFIX_LEN];
    let prefix_len = encode_frame_prefix(payload.len(), &mut prefix);
    if payload.len() <= INLINE_WRITE_BUF - MAX_FRAME_PREFIX_LEN {
        let mut combined = [0u8; INLINE_WRITE_BUF];
        let total = prefix_len + payload.len();
        combined[..prefix_len].copy_from_slice(&prefix[..prefix_len]);
        combined[prefix_len..total].copy_from_slice(payload);
        writer.write_all(&combined[..total]).await?;
        return Ok(());
    }
    writer.write_all(&prefix[..prefix_len]).await?;
    writer.write_all(payload).await?;
    Ok(())
}

/// Finishes reading `len` total payload bytes into `out` (which may already hold
/// a prefix of the payload), growing `out` in bounded steps instead of allocating
/// up to [`MAX_FRAME_LEN`] before bytes arrive.
async fn read_remaining_bounded<R: AsyncRead + Unpin>(
    reader: &mut R,
    len: usize,
    out: &mut Vec<u8>,
) -> Result<(), ProtocolError> {
    let mut read = out.len();
    while read < len {
        if read == out.len() {
            let next_len = if out.is_empty() {
                len.min(INITIAL_READ_CAP.max(out.capacity()))
            } else {
                len.min(out.len().saturating_mul(2).max(INITIAL_READ_CAP))
            };
            out.resize(next_len, 0);
        }
        let n = reader.read(&mut out[read..]).await?;
        if n == 0 {
            return Err(ProtocolError::Closed);
        }
        read += n;
    }
    out.truncate(len);
    Ok(())
}

/// Reads one frame from an async reader.
///
/// Returns `Ok(None)` on a clean end of stream before a new frame starts.
pub async fn read_frame<R: AsyncRead + Unpin>(reader: &mut R) -> Result<Option<Vec<u8>>, ProtocolError> {
    let mut len = 0usize;
    for i in 0..MAX_FRAME_PREFIX_LEN {
        let byte = match reader.read_u8().await {
            Ok(b) => b,
            Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => {
                return if i == 0 { Ok(None) } else { Err(ProtocolError::Closed) };
            }
            Err(e) => return Err(e.into()),
        };
        len |= ((byte & 0x7f) as usize) << (7 * i);
        if byte & 0x80 == 0 {
            if len > MAX_FRAME_LEN {
                return Err(ProtocolError::FrameTooLarge(len));
            }
            let mut payload = Vec::new();
            read_remaining_bounded(reader, len, &mut payload).await?;
            return Ok(Some(payload));
        }
    }
    Err(ProtocolError::BadLength)
}

/// Reads one frame from a buffered async reader into `out`, reusing its allocation.
///
/// Returns `Ok(false)` on a clean end of stream before a new frame starts, or
/// `Ok(true)` once `out` contains the frame's payload.
pub async fn read_frame_buf<R: AsyncBufRead + Unpin>(
    reader: &mut R,
    out: &mut Vec<u8>,
) -> Result<bool, ProtocolError> {
    let mut len = 0usize;
    let mut i = 0usize;
    loop {
        let avail = reader.fill_buf().await?;
        if avail.is_empty() {
            return if i == 0 { Ok(false) } else { Err(ProtocolError::Closed) };
        }
        let mut consumed = 0usize;
        let mut done = false;
        while consumed < avail.len() && i < MAX_FRAME_PREFIX_LEN {
            let byte = avail[consumed];
            consumed += 1;
            len |= ((byte & 0x7f) as usize) << (7 * i);
            i += 1;
            if byte & 0x80 == 0 {
                done = true;
                break;
            }
        }
        reader.consume(consumed);
        if done {
            if len > MAX_FRAME_LEN {
                return Err(ProtocolError::FrameTooLarge(len));
            }
            out.clear();
            if len == 0 {
                return Ok(true);
            }
            let rest = reader.fill_buf().await?;
            if rest.len() >= len {
                out.extend_from_slice(&rest[..len]);
                reader.consume(len);
                return Ok(true);
            }
            if !rest.is_empty() {
                let take = rest.len();
                out.extend_from_slice(rest);
                reader.consume(take);
            }
            read_remaining_bounded(reader, len, out).await?;
            return Ok(true);
        }
        if i >= MAX_FRAME_PREFIX_LEN {
            return Err(ProtocolError::BadLength);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn length_prefix_boundaries() {
        for (len, prefix) in [(0usize, 1usize), (127, 1), (128, 2), (16_383, 2), (16_384, 3)] {
            let frame = encode_frame(&vec![0xAB; len]).unwrap();
            assert_eq!(frame.len(), len + prefix, "len {len}");
            let (payload, used) = decode_frame(&frame).unwrap().unwrap();
            assert_eq!(payload.len(), len);
            assert_eq!(used, frame.len());
        }
    }

    #[test]
    fn rejects_oversized_frames() {
        assert!(matches!(encode_frame(&vec![0; MAX_FRAME_LEN + 1]), Err(ProtocolError::FrameTooLarge(_))));
        // Prefix announcing MAX_FRAME_LEN + 1 bytes.
        let mut prefix = [0u8; MAX_FRAME_PREFIX_LEN];
        let n = encode_frame_prefix(MAX_FRAME_LEN + 1, &mut prefix);
        assert!(matches!(decode_frame(&prefix[..n]), Err(ProtocolError::FrameTooLarge(_))));
    }

    #[test]
    fn partial_and_malformed_input() {
        let frame = encode_frame(b"hello").unwrap();
        assert!(decode_frame(&frame[..3]).unwrap().is_none());
        assert!(decode_frame(&[]).unwrap().is_none());
        assert!(matches!(decode_frame(&[0x80, 0x80, 0x80, 0x80]), Err(ProtocolError::BadLength)));
    }

    #[tokio::test]
    async fn async_round_trip() {
        let mut buf = Vec::new();
        write_frame(&mut buf, b"one").await.unwrap();
        write_frame(&mut buf, b"").await.unwrap();
        write_frame(&mut buf, &[9u8; 300]).await.unwrap();
        write_frame(&mut buf, &[5u8; 1024]).await.unwrap();

        let mut reader = buf.as_slice();
        assert_eq!(read_frame(&mut reader).await.unwrap().unwrap(), b"one");
        assert_eq!(read_frame(&mut reader).await.unwrap().unwrap(), b"");
        assert_eq!(read_frame(&mut reader).await.unwrap().unwrap(), vec![9u8; 300]);
        assert_eq!(read_frame(&mut reader).await.unwrap().unwrap(), vec![5u8; 1024]);
        assert!(read_frame(&mut reader).await.unwrap().is_none());
    }

    #[tokio::test]
    async fn buffered_read_frame_reuses_buffer_across_coalesced_and_chunked_frames() {
        let mut wire = Vec::new();
        let payloads: Vec<Vec<u8>> =
            vec![b"alpha".to_vec(), Vec::new(), vec![0x42; 300], vec![0x7f; 70_000]];
        for p in &payloads {
            write_frame(&mut wire, p).await.unwrap();
        }
        // Test with both a tiny BufReader (forces cross-refill varints & payloads)
        // and a large BufReader (exercises coalesced single-slice fast path).
        for cap in [3usize, 16, 64 * 1024] {
            let mut reader = tokio::io::BufReader::with_capacity(cap, wire.as_slice());
            let mut scratch = Vec::new();
            for expected in &payloads {
                assert!(read_frame_buf(&mut reader, &mut scratch).await.unwrap());
                assert_eq!(&scratch, expected);
            }
            assert!(!read_frame_buf(&mut reader, &mut scratch).await.unwrap());
        }
    }

    #[tokio::test]
    async fn truncated_large_frame_does_not_eagerly_allocate_full_length() {
        let mut prefix = [0u8; MAX_FRAME_PREFIX_LEN];
        let n = encode_frame_prefix(MAX_FRAME_LEN, &mut prefix);
        let mut wire = prefix[..n].to_vec();
        wire.extend_from_slice(b"short");

        let mut slice = wire.as_slice();
        assert!(matches!(read_frame(&mut slice).await, Err(ProtocolError::Closed)));

        let mut buffered = tokio::io::BufReader::new(wire.as_slice());
        let mut scratch = Vec::new();
        assert!(matches!(read_frame_buf(&mut buffered, &mut scratch).await, Err(ProtocolError::Closed)));
        assert!(
            scratch.capacity() <= INITIAL_READ_CAP * 2,
            "capacity grew too much on truncated 1 MiB header: {}",
            scratch.capacity()
        );
    }

    #[tokio::test]
    async fn truncated_stream_is_an_error() {
        let frame = encode_frame(b"truncated").unwrap();
        let mut reader = &frame[..5];
        assert!(matches!(read_frame(&mut reader).await, Err(ProtocolError::Closed)));
    }

    #[tokio::test]
    async fn fuzz_frame_decode_arbitrary_bytes_10k() {
        let mut seed = 0x517C_C1B7_2722_0A95u64;
        let mut next_u64 = || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed
        };

        let mut buf = Vec::with_capacity(512);
        for i in 0..10_000usize {
            let len = (next_u64() as usize) % 256;
            buf.clear();
            for _ in 0..len {
                buf.push((next_u64() & 0xFF) as u8);
            }
            // Exercise boundary LEB128 prefixes (0, 127, 128, 16383, MAX_FRAME_LEN, MAX_FRAME_LEN + 1, 5-byte varints)
            match i % 7 {
                0 if !buf.is_empty() => buf[0] = (buf.len().saturating_sub(1).min(127)) as u8,
                1 if buf.len() >= 4 => {
                    buf[0] = 0x80;
                    buf[1] = 0x80;
                    buf[2] = 0x80;
                    buf[3] = 0x80;
                }
                2 => {
                    buf.clear();
                    let mut p = [0u8; MAX_FRAME_PREFIX_LEN];
                    let n = encode_frame_prefix(MAX_FRAME_LEN + (i % 16), &mut p);
                    buf.extend_from_slice(&p[..n]);
                }
                _ => {}
            }

            if let Ok(Some((payload, consumed))) = decode_frame(&buf) {
                assert!(payload.len() <= MAX_FRAME_LEN);
                assert!(consumed <= buf.len());
                assert!(consumed > payload.len());
                let reencoded = encode_frame(payload).unwrap();
                let (decoded_again, re_consumed) = decode_frame(&reencoded).unwrap().unwrap();
                assert_eq!(decoded_again, payload);
                assert_eq!(re_consumed, reencoded.len());
            }

            // Also fuzz async read_frame and read_frame_buf on small prefixes / arbitrary slices
            // where declared length <= buf.len() so we don't allocate 1 MiB 10,000 times.
            if buf.first().is_none_or(|&b| b < 0x80) {
                let mut slice = buf.as_slice();
                let res_raw = read_frame(&mut slice).await;
                let mut buffered = tokio::io::BufReader::with_capacity(8, buf.as_slice());
                let mut scratch = Vec::new();
                let res_buf = read_frame_buf(&mut buffered, &mut scratch).await;
                match (res_raw, res_buf) {
                    (Ok(Some(async_payload)), Ok(true)) => {
                        assert!(async_payload.len() < 128);
                        assert_eq!(async_payload, scratch);
                    }
                    (Ok(None), Ok(false)) => {}
                    (Err(_), Err(_)) => {}
                    (a, b) => panic!("mismatch between read_frame ({a:?}) and read_frame_buf ({b:?})"),
                }
            }
        }
    }
}
