// SPDX-License-Identifier: MPL-2.0
//! Video packets on a mirroring stream (docs/protocol/mirror.md §3):
//! `u32 length (big-endian) || u8 kind || u64 time (µs, big-endian) || data`,
//! where `length` counts kind, time and data.

use tokio::io::{AsyncRead, AsyncReadExt};

use crate::{ProtocolError, frame::read_growing};

/// The largest packet accepted (a keyframe at a high bitrate fits easily).
pub const MAX_VIDEO_PACKET: usize = 8 << 20;
/// The largest packet of sound accepted: a third of a second at 48 kHz stereo,
/// where devices send 5 to 20 ms at a time. Packets wait in queues on their
/// way to the speaker, so this is what bounds those.
pub const MAX_SOUND_PACKET: usize = 64 * 1024;
const HEADER: usize = 1 + 8;
/// The length field and the header, read together.
const PREFIX: usize = 4 + HEADER;
/// Room set aside for a packet's data before any of it has arrived. The rest
/// is reserved once this much is in, so a length field with nothing behind it
/// can't make us set aside 8 MiB, and a keyframe still gets one allocation
/// after its first 64 KiB rather than a doubling for every step.
const INITIAL_DATA_ALLOC: usize = 64 * 1024;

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

/// Reads one packet; `None` only on a clean end of stream before a packet starts.
pub async fn read_video_packet<R: AsyncRead + Unpin>(
    reader: &mut R,
) -> Result<Option<VideoPacket>, ProtocolError> {
    read_packet(reader, MAX_VIDEO_PACKET).await
}

/// [`read_video_packet`] for a stream of sound, which has the same framing:
/// nothing over [`MAX_SOUND_PACKET`].
pub async fn read_sound_packet<R: AsyncRead + Unpin>(
    reader: &mut R,
) -> Result<Option<VideoPacket>, ProtocolError> {
    read_packet(reader, MAX_SOUND_PACKET).await
}

async fn read_packet<R: AsyncRead + Unpin>(
    reader: &mut R,
    max: usize,
) -> Result<Option<VideoPacket>, ProtocolError> {
    let mut prefix = [0u8; PREFIX];
    let mut filled = 0usize;
    while filled < PREFIX {
        let n = match reader.read(&mut prefix[filled..]).await {
            Ok(n) => n,
            Err(e) if filled == 0 && e.kind() == std::io::ErrorKind::UnexpectedEof => return Ok(None),
            Err(e) => return Err(e.into()),
        };
        if n == 0 {
            return if filled == 0 {
                Ok(None)
            } else {
                Err(std::io::Error::from(std::io::ErrorKind::UnexpectedEof).into())
            };
        }
        let checked = filled >= 4;
        filled += n;
        // The length is checked as soon as its four bytes are in.
        if !checked && filled >= 4 {
            let len = u32::from_be_bytes([prefix[0], prefix[1], prefix[2], prefix[3]]) as usize;
            if len < HEADER {
                return Err(ProtocolError::BadLength);
            }
            if len > max {
                return Err(ProtocolError::FrameTooLarge(len));
            }
        }
    }
    let len = u32::from_be_bytes([prefix[0], prefix[1], prefix[2], prefix[3]]) as usize;
    let kind = PacketKind::from_u8(prefix[4]).ok_or(ProtocolError::BadLength)?;
    let time_us = u64::from_be_bytes([
        prefix[5], prefix[6], prefix[7], prefix[8], prefix[9], prefix[10], prefix[11], prefix[12],
    ]);
    let mut data = Vec::new();
    read_growing(reader, len - HEADER, INITIAL_DATA_ALLOC, &mut data).await?;
    Ok(Some(VideoPacket { kind, time_us, data }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn sound_packets_are_small() {
        let packet = |len: usize| {
            let mut bytes = video_packet_header(PacketKind::Frame, 7, len).unwrap().to_vec();
            bytes.resize(bytes.len() + len, 1);
            bytes
        };
        let most = MAX_SOUND_PACKET - HEADER;
        let read = read_sound_packet(&mut packet(most).as_slice()).await.unwrap().unwrap();
        assert_eq!((read.kind, read.time_us, read.data.len()), (PacketKind::Frame, 7, most));
        // Refused by its length alone, before any of it is read.
        let over = packet(most + 1);
        assert!(matches!(read_sound_packet(&mut &over[..4]).await, Err(ProtocolError::FrameTooLarge(_))));
        assert!(read_video_packet(&mut over.as_slice()).await.unwrap().is_some());
    }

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
        // A length too short for the header is malformed, not too large.
        assert!(matches!(
            read_video_packet(&mut [0u8, 0, 0, 3, 1, 2, 3].as_slice()).await,
            Err(ProtocolError::BadLength)
        ));
        assert!(matches!(read_video_packet(&mut [0u8; 4].as_slice()).await, Err(ProtocolError::BadLength)));
        // A packet that claims 8 MiB and sends 5 bytes fails without setting the 8 MiB aside.
        let mut huge =
            video_packet_header(PacketKind::Keyframe, 42, MAX_VIDEO_PACKET - HEADER).unwrap().to_vec();
        huge.extend_from_slice(&[1, 2, 3, 4, 5]);
        assert!(read_video_packet(&mut huge.as_slice()).await.is_err());
    }

    #[tokio::test]
    async fn packets_read_the_same_through_a_buffer() {
        let mut stream = Vec::new();
        let packets = [
            (PacketKind::Config, 1, vec![9u8; 3]),
            (PacketKind::Keyframe, 2, vec![7u8; INITIAL_DATA_ALLOC + 1]),
            (PacketKind::Frame, 3, Vec::new()),
            (PacketKind::Frame, 4, vec![1u8; 300]),
        ];
        for (kind, time, data) in &packets {
            stream.extend_from_slice(&video_packet_header(*kind, *time, data.len()).unwrap());
            stream.extend_from_slice(data);
        }
        for cap in [1usize, 5, 13, 16 * 1024, 64 * 1024] {
            let mut reader = tokio::io::BufReader::with_capacity(cap, stream.as_slice());
            for (kind, time, data) in &packets {
                let packet = read_video_packet(&mut reader).await.unwrap().unwrap();
                assert_eq!((packet.kind, packet.time_us), (*kind, *time), "cap {cap}");
                assert!(packet.data == *data, "cap {cap}");
            }
            assert!(read_video_packet(&mut reader).await.unwrap().is_none(), "cap {cap}");
        }
    }
}
