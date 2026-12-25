// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

pub(super) struct EncodedAacTrack {
    pub(super) sample_rate: u32,
    pub(super) channels: u8,
    pub(super) frame_sizes: Vec<u32>,
    pub(super) payload: Vec<u8>,
}

#[cfg(linux_ffmpeg_video)]
unsafe extern "C" {
    fn nectarlink_video_aac_encoder_create(
        sample_rate: std::ffi::c_int,
        channels: std::ffi::c_int,
        error: *mut std::ffi::c_char,
        capacity: usize,
    ) -> *mut std::ffi::c_void;
    fn nectarlink_video_aac_encoder_destroy(encoder: *mut std::ffi::c_void);
    fn nectarlink_video_aac_encoder_send(
        encoder: *mut std::ffi::c_void,
        pcm: *const i16,
        frames: usize,
        error: *mut std::ffi::c_char,
        capacity: usize,
    ) -> std::ffi::c_int;
    fn nectarlink_video_aac_encoder_receive(
        encoder: *mut std::ffi::c_void,
        bytes: *mut *const u8,
        length: *mut usize,
        error: *mut std::ffi::c_char,
        capacity: usize,
    ) -> std::ffi::c_int;
}

/// Encodes 16-bit signed little-endian interleaved PCM (`pcm_s16le`) into raw AAC-LC packets
/// in-process using the FFmpeg ABI adapter (`linux_video_codec.cpp`). Reads it
/// a second or so at a time: an hour of it is 700 MB.
#[cfg(linux_ffmpeg_video)]
pub(super) fn encode_pcm_to_aac(
    rate: u32,
    channels: u8,
    mut pcm: impl std::io::Read,
) -> Option<EncodedAacTrack> {
    // Whole AAC frames, so the encoder keeps nothing over from one to the next.
    const FRAMES_AT_ONCE: usize = 48 * 1024;
    let ch = channels.clamp(1, 2) as usize;
    if rate == 0 {
        return None;
    }

    struct Encoder(*mut std::ffi::c_void);
    impl Drop for Encoder {
        fn drop(&mut self) {
            // SAFETY: made by `create` and destroyed once, here.
            unsafe { nectarlink_video_aac_encoder_destroy(self.0) };
        }
    }
    let mut error = [0 as std::ffi::c_char; 256];
    // SAFETY: plain values and a buffer of its stated length.
    let encoder = Encoder(unsafe {
        nectarlink_video_aac_encoder_create(rate as _, ch as _, error.as_mut_ptr(), error.len())
    });
    // Dropping it then is fine: `destroy` takes null.
    if encoder.0.is_null() {
        return None;
    }

    let (mut frame_sizes, mut payload) = (Vec::new(), Vec::new());
    let mut bytes = vec![0u8; FRAMES_AT_ONCE * ch * 2];
    loop {
        // A full block, or what's left at the end.
        let mut filled = 0;
        while filled < bytes.len() {
            match pcm.read(&mut bytes[filled..]) {
                Ok(0) => break,
                Ok(n) => filled += n,
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                Err(_) => return None,
            }
        }
        let samples: Vec<i16> =
            bytes[..filled].as_chunks::<2>().0.iter().copied().map(i16::from_le_bytes).collect();
        let frames = samples.len() / ch;
        // No frames: that was the end, and the encoder gives what it holds.
        let data = if frames == 0 { std::ptr::null() } else { samples.as_ptr() };
        // SAFETY: `data` holds `frames` frames of `ch` samples, or is null for none.
        if unsafe {
            nectarlink_video_aac_encoder_send(encoder.0, data, frames, error.as_mut_ptr(), error.len())
        } < 0
        {
            return None;
        }
        loop {
            let mut packet: *const u8 = std::ptr::null();
            let mut length = 0usize;
            // SAFETY: the encoder is alive and the out parameters are live locals.
            let status = unsafe {
                nectarlink_video_aac_encoder_receive(
                    encoder.0,
                    &mut packet,
                    &mut length,
                    error.as_mut_ptr(),
                    error.len(),
                )
            };
            if status < 0 {
                return None;
            }
            if status == 0 {
                break;
            }
            if !packet.is_null() && length > 0 {
                frame_sizes.push(length as u32);
                // SAFETY: the packet stays valid until the next call on the encoder.
                payload.extend_from_slice(unsafe { std::slice::from_raw_parts(packet, length) });
            }
        }
        if frames == 0 {
            break;
        }
    }
    (!payload.is_empty()).then_some(EncodedAacTrack {
        sample_rate: rate,
        channels: ch as u8,
        frame_sizes,
        payload,
    })
}

#[cfg(not(linux_ffmpeg_video))]
pub(super) fn encode_pcm_to_aac(
    _rate: u32,
    _channels: u8,
    _pcm: impl std::io::Read,
) -> Option<EncodedAacTrack> {
    None
}

pub(super) fn aac_lc_audio_specific_config(sample_rate: u32, channels: u8) -> [u8; 2] {
    let freq_idx: u8 = match sample_rate {
        96_000 => 0,
        88_200 => 1,
        64_000 => 2,
        48_000 => 3,
        44_100 => 4,
        32_000 => 5,
        24_000 => 6,
        22_050 => 7,
        16_000 => 8,
        12_000 => 9,
        11_025 => 10,
        8_000 => 11,
        7_350 => 12,
        _ => 3,
    };
    let ch = channels.clamp(1, 2);
    let b0 = (2u8 << 3) | ((freq_idx >> 1) & 0x07);
    let b1 = ((freq_idx & 0x01) << 7) | ((ch & 0x0F) << 3);
    [b0, b1]
}

/// Frames of silence to put before a sound packet stamped `time_us`, when the
/// sound so far (`frames_so_far` from `first_us`) ends more than a little
/// before it: the phone sends nothing while it's silent. Small jitter is left
/// alone, and one gap is never filled with more than an hour.
pub(super) fn silence_gap_frames(first_us: u64, frames_so_far: u64, time_us: u64, rate: u32) -> u64 {
    const SLACK_US: u64 = 30_000;
    const MAX_GAP_US: u64 = 3_600_000_000;
    let rate = u64::from(rate.max(1));
    let played_until = first_us.saturating_add(frames_so_far.saturating_mul(1_000_000) / rate);
    let gap_us = time_us.saturating_sub(played_until);
    if gap_us <= SLACK_US {
        return 0;
    }
    gap_us.min(MAX_GAP_US).saturating_mul(rate) / 1_000_000
}

/// The most sound frames the recording can hold `elapsed_us` after its
/// picture started, with a second to spare: a jump in the phone's clock is
/// never filled with more silence than really passed.
pub(super) fn silence_room_frames(elapsed_us: u64, rate: u32) -> u64 {
    const SPARE_US: u64 = 1_000_000;
    elapsed_us.saturating_add(SPARE_US).saturating_mul(u64::from(rate.max(1))) / 1_000_000
}
