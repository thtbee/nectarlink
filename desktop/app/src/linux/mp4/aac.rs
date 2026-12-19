// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;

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
/// in-process using the FFmpeg ABI adapter (`linux_video_codec.cpp`).
#[cfg(linux_ffmpeg_video)]
pub(super) fn encode_pcm_to_aac(rate: u32, channels: u8, pcm_s16le: &[u8]) -> Option<EncodedAacTrack> {
    let ch = channels.clamp(1, 2) as usize;
    let total_pcm_frames = pcm_s16le.len() / (ch * 2);
    if total_pcm_frames == 0 || rate == 0 {
        return None;
    }
    let samples: Vec<i16> = pcm_s16le
        .as_chunks::<2>()
        .0
        .iter()
        .copied()
        .take(total_pcm_frames * ch)
        .map(i16::from_le_bytes)
        .collect();

    unsafe {
        let mut error = [0 as std::ffi::c_char; 256];
        let enc = nectarlink_video_aac_encoder_create(
            rate as std::ffi::c_int,
            ch as std::ffi::c_int,
            error.as_mut_ptr(),
            error.len(),
        );
        if enc.is_null() {
            return None;
        }
        struct Guard(*mut std::ffi::c_void);
        impl Drop for Guard {
            fn drop(&mut self) {
                unsafe { nectarlink_video_aac_encoder_destroy(self.0) };
            }
        }
        let guard = Guard(enc);
        if nectarlink_video_aac_encoder_send(
            guard.0,
            samples.as_ptr(),
            total_pcm_frames,
            error.as_mut_ptr(),
            error.len(),
        ) < 0
            || nectarlink_video_aac_encoder_send(
                guard.0,
                std::ptr::null(),
                0,
                error.as_mut_ptr(),
                error.len(),
            ) < 0
        {
            return None;
        }

        let mut frame_sizes = Vec::new();
        let mut payload = Vec::new();
        loop {
            let mut ptr: *const u8 = std::ptr::null();
            let mut len = 0usize;
            let status = nectarlink_video_aac_encoder_receive(
                guard.0,
                &mut ptr,
                &mut len,
                error.as_mut_ptr(),
                error.len(),
            );
            if status < 0 {
                return None;
            }
            if status == 0 {
                break;
            }
            if !ptr.is_null() && len > 0 {
                frame_sizes.push(len as u32);
                payload.extend_from_slice(std::slice::from_raw_parts(ptr, len));
            }
        }
        if frame_sizes.is_empty() || payload.is_empty() {
            return None;
        }
        Some(EncodedAacTrack { sample_rate: rate, channels: ch as u8, frame_sizes, payload })
    }
}

#[cfg(not(linux_ffmpeg_video))]
pub(super) fn encode_pcm_to_aac(_rate: u32, _channels: u8, _pcm_s16le: &[u8]) -> Option<EncodedAacTrack> {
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
