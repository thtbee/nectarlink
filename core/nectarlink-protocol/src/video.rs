// SPDX-License-Identifier: MPL-2.0
//! Video packets on a mirroring stream (docs/protocol/mirror.md §3):
//! `u32 length (big-endian) || u8 kind || u64 time (µs, big-endian) || data`,
//! where `length` counts kind, time and data.

use tokio::io::{AsyncRead, AsyncReadExt};

use crate::ProtocolError;

/// The largest packet accepted (a keyframe at a high bitrate fits easily).
pub const MAX_VIDEO_PACKET: usize = 8 << 20;
const HEADER: usize = 1 + 8;

/// What a video packet holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum PacketKind {
    /// The stream's format (a CBOR `MirrorConfig`); comes first, and again
    /// whenever it changes (the phone turned).
    Config = 0,
    /// Encoded video that depends on earlier packets.
    Frame = 1,
    /// Encoded video that starts fresh (with its parameter sets).
    Keyframe = 2,
}

impl PacketKind {
    fn from_u8(kind: u8) -> Option<PacketKind> {
        match kind {
            0 => Some(PacketKind::Config),
            1 => Some(PacketKind::Frame),
            2 => Some(PacketKind::Keyframe),
            _ => None,
        }
    }
}

/// A packet read from a stream.
#[derive(Clone, PartialEq, Eq)]
pub struct VideoPacket {
    pub kind: PacketKind,
    /// Capture time on the sender, in microseconds (only differences mean
    /// anything).
    pub time_us: u64,
    pub data: Vec<u8>,
}

impl std::fmt::Debug for VideoPacket {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("VideoPacket")
            .field("kind", &self.kind)
            .field("time_us", &self.time_us)
            .field("bytes", &self.data.len())
            .finish()
    }
}

/// Encodes a packet's header; the data follows it on the stream.
pub fn video_packet_header(
    kind: PacketKind,
    time_us: u64,
    data_len: usize,
) -> Result<[u8; 4 + HEADER], ProtocolError> {
    let len = HEADER.saturating_add(data_len);
    if len > MAX_VIDEO_PACKET {
        return Err(ProtocolError::FrameTooLarge(len));
    }
    let mut header = [0u8; 4 + HEADER];
    header[..4].copy_from_slice(&(len as u32).to_be_bytes());
    header[4] = kind as u8;
    header[5..].copy_from_slice(&time_us.to_be_bytes());
    Ok(header)
}

/// Initial allocation cap for large video packets so a truncated/malicious
/// header claiming [`MAX_VIDEO_PACKET`] (8 MiB) does not eagerly allocate 8 MiB.
const INITIAL_VIDEO_ALLOC: usize = 64 * 1024;
const PREFIX_LEN: usize = 4 + HEADER;

/// Reads one packet; `None` only on a clean end of stream before a packet starts.
pub async fn read_video_packet<R: AsyncRead + Unpin>(
    reader: &mut R,
) -> Result<Option<VideoPacket>, ProtocolError> {
    let mut prefix = [0u8; PREFIX_LEN];
    let mut filled = 0usize;
    let mut packet_len: Option<usize> = None;
    while filled < PREFIX_LEN {
        let n = reader.read(&mut prefix[filled..]).await?;
        if n == 0 {
            return if filled == 0 {
                Ok(None)
            } else {
                Err(std::io::Error::from(std::io::ErrorKind::UnexpectedEof).into())
            };
        }
        filled += n;
        if packet_len.is_none() && filled >= 4 {
            let len = u32::from_be_bytes([prefix[0], prefix[1], prefix[2], prefix[3]]) as usize;
            if !(HEADER..=MAX_VIDEO_PACKET).contains(&len) {
                return Err(ProtocolError::FrameTooLarge(len));
            }
            packet_len = Some(len);
        }
    }
    let len = packet_len.expect("checked when filled >= 4");
    let kind = PacketKind::from_u8(prefix[4]).ok_or(ProtocolError::BadLength)?;
    let time_us = u64::from_be_bytes(prefix[5..PREFIX_LEN].try_into().expect("8 bytes"));
    let data_len = len - HEADER;
    let mut data = Vec::new();
    let mut read = 0usize;
    while read < data_len {
        if read == data.len() {
            let next_len = if data.is_empty() {
                data_len.min(INITIAL_VIDEO_ALLOC)
            } else {
                data_len.min(data.len().saturating_mul(2))
            };
            data.resize(next_len, 0);
        }
        let n = reader.read(&mut data[read..]).await?;
        if n == 0 {
            return Err(std::io::Error::from(std::io::ErrorKind::UnexpectedEof).into());
        }
        read += n;
    }
    Ok(Some(VideoPacket { kind, time_us, data }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn packets_round_trip() {
        let mut stream = Vec::new();
        for (kind, time, data) in
            [(PacketKind::Config, 0, b"cfg".to_vec()), (PacketKind::Keyframe, 16_667, vec![7; 70_000])]
        {
            stream.extend_from_slice(&video_packet_header(kind, time, data.len()).unwrap());
            stream.extend_from_slice(&data);
        }
        let mut reader = stream.as_slice();
        let first = read_video_packet(&mut reader).await.unwrap().unwrap();
        assert_eq!(
            (first.kind, first.time_us, first.data.as_slice()),
            (PacketKind::Config, 0, b"cfg".as_slice())
        );
        let second = read_video_packet(&mut reader).await.unwrap().unwrap();
        assert_eq!((second.kind, second.time_us, second.data.len()), (PacketKind::Keyframe, 16_667, 70_000));
        assert!(read_video_packet(&mut reader).await.unwrap().is_none());
    }

    #[tokio::test]
    async fn truncated_packets_are_rejected() {
        let mut bytes = video_packet_header(PacketKind::Frame, 0, 1).unwrap().to_vec();
        bytes.push(7);
        // Only an empty stream is a clean EOF. Every partial packet is an error.
        assert!(read_video_packet(&mut [].as_slice()).await.unwrap().is_none());
        for end in 1..bytes.len() {
            let mut reader = &bytes[..end];
            assert!(read_video_packet(&mut reader).await.is_err(), "truncated at {end}");
        }
    }

    #[test]
    fn packet_length_boundaries() {
        assert!(video_packet_header(PacketKind::Frame, 0, MAX_VIDEO_PACKET - HEADER).is_ok());
        assert!(matches!(
            video_packet_header(PacketKind::Frame, 0, MAX_VIDEO_PACKET - HEADER + 1),
            Err(ProtocolError::FrameTooLarge(_))
        ));
        assert!(matches!(
            video_packet_header(PacketKind::Frame, 0, usize::MAX),
            Err(ProtocolError::FrameTooLarge(_))
        ));
    }

    #[tokio::test]
    async fn bad_packets_are_rejected() {
        assert!(video_packet_header(PacketKind::Frame, 0, MAX_VIDEO_PACKET).is_err());
        // An unknown kind.
        let mut bytes = video_packet_header(PacketKind::Frame, 0, 1).unwrap().to_vec();
        bytes[4] = 9;
        bytes.push(0);
        assert!(read_video_packet(&mut bytes.as_slice()).await.is_err());
        // A length too short for the header.
        assert!(read_video_packet(&mut [0u8, 0, 0, 3, 1, 2, 3].as_slice()).await.is_err());
        // Truncated large packet (claims 8 MiB, sends 5 bytes) fails cleanly without full allocation.
        let mut huge = video_packet_header(PacketKind::Keyframe, 42, MAX_VIDEO_PACKET - HEADER).unwrap().to_vec();
        huge.extend_from_slice(&[1, 2, 3, 4, 5]);
        assert!(read_video_packet(&mut huge.as_slice()).await.is_err());
    }
}
