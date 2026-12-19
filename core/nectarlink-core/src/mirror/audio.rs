// SPDX-License-Identifier: MPL-2.0

use super::*;

/// Turns a phone's sound into the PCM the app plays: as it came, or decoded
/// from Opus (#1043).
pub(super) enum SoundDecoder {
    Pcm,
    #[cfg(feature = "opus")]
    Opus(Box<OpusSound>),
    /// A decoder that panics, for the test that the sound then ends cleanly.
    #[cfg(test)]
    Panics,
}

/// What became of one frame packet.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Decoded {
    /// PCM bytes for the app.
    Play(Vec<u8>),
    /// An Opus packet that doesn't decode: skipped, the next one plays.
    Skip,
    /// The decoder panicked: the stream ends ([`ShowEnd::BadFormat`]).
    Broken,
}

#[cfg(feature = "opus")]
pub(super) struct OpusSound {
    decoder: opus::Decoder,
    channels: usize,
    /// One packet's sound, at most 120 ms (Opus' longest).
    out: Vec<i16>,
    /// Packets that wouldn't decode, so only the first is logged.
    failed: u64,
}

/// The most sample frames one Opus packet holds: 120 ms at 48 kHz.
#[cfg(feature = "opus")]
const OPUS_MAX_FRAMES: usize = 5760;

impl SoundDecoder {
    /// For a config packet: how to read the frames that follow, and the format
    /// the app gets (always PCM). `None` for a format this PC can't play;
    /// Opus only when this PC offers it (`offers_opus`).
    pub(super) fn for_config(
        config: &MirrorAudioConfig,
        offers_opus: bool,
    ) -> Option<(SoundDecoder, MirrorAudioConfig)> {
        if config.is_valid() {
            return Some((SoundDecoder::Pcm, config.clone()));
        }
        #[cfg(feature = "opus")]
        if offers_opus && config.is_opus() {
            let layout = match config.channels {
                1 => opus::Channels::Mono,
                2 => opus::Channels::Stereo,
                _ => return None,
            };
            let channels = usize::from(config.channels);
            let decoder = opus::Decoder::new(mirror::OPUS_RATE, layout).ok()?;
            let plays = MirrorAudioConfig {
                codec: mirror::PCM.into(),
                rate: mirror::OPUS_RATE,
                channels: config.channels,
            };
            let sound = OpusSound { decoder, channels, out: vec![0; OPUS_MAX_FRAMES * channels], failed: 0 };
            return Some((SoundDecoder::Opus(Box::new(sound)), plays));
        }
        #[cfg(not(feature = "opus"))]
        let _ = offers_opus;
        None
    }

    /// One frame packet as PCM bytes. A panic in the decoder is caught
    /// here, so it ends this stream (and the app hears the sound ended)
    /// instead of unwinding through the connection's task.
    pub(super) fn decode(&mut self, data: Vec<u8>) -> Decoded {
        let decoded = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| match self {
            SoundDecoder::Pcm => Some(data),
            #[cfg(feature = "opus")]
            SoundDecoder::Opus(sound) => sound.decode(&data),
            #[cfg(test)]
            SoundDecoder::Panics => panic!("a decoder bug"),
        }));
        match decoded {
            Ok(Some(pcm)) => Decoded::Play(pcm),
            Ok(None) => Decoded::Skip,
            Err(_) => Decoded::Broken,
        }
    }
}

#[cfg(feature = "opus")]
impl OpusSound {
    fn decode(&mut self, packet: &[u8]) -> Option<Vec<u8>> {
        // An empty packet would ask the decoder to make up a lost one.
        if packet.is_empty() {
            return None;
        }
        match self.decoder.decode(packet, &mut self.out, false) {
            Ok(frames) => {
                let samples = &self.out[..frames.min(OPUS_MAX_FRAMES) * self.channels];
                let mut pcm = Vec::with_capacity(samples.len() * 2);
                for &sample in samples {
                    pcm.extend_from_slice(&sample.to_le_bytes());
                }
                Some(pcm)
            }
            Err(e) => {
                if self.failed == 0 {
                    tracing::warn!(error = %e, "a phone's Opus sound packet didn't decode; skipping it");
                }
                self.failed += 1;
                None
            }
        }
    }
}
