// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;

mod mac_ffi {
    use std::ffi::{c_char, c_void};

    pub type MacAudioCallback = unsafe extern "C" fn(
        ctx: *mut c_void,
        samples: *const f32,
        frame_count: usize,
        sample_rate: u32,
        channels: u32,
    );
    pub type MacAudioStopCallback = unsafe extern "C" fn(ctx: *mut c_void, code: i32, msg: *const c_char);

    unsafe extern "C" {
        pub fn mac_audio_loopback_has_permission() -> bool;
        pub fn mac_audio_loopback_start(
            on_audio: MacAudioCallback,
            on_stop: MacAudioStopCallback,
            audio_ctx: *mut c_void,
            stop_ctx: *mut c_void,
            out_err_code: *mut i32,
            err_buf: *mut c_char,
            err_buf_len: usize,
        ) -> *mut c_void;
        pub fn mac_audio_loopback_stop(handle: *mut c_void);
    }
}

enum MacLoopbackError {
    PermissionDenied(String),
    Other(String),
}

/// `SCStreamErrorUserDeclined` (-3801) from ScreenCaptureKit.
#[cfg(target_os = "macos")]
const SC_STREAM_ERROR_USER_DECLINED: i32 = -3801;

#[cfg(target_os = "macos")]
struct MacAudioState {
    tx: tokio::sync::mpsc::Sender<(u32, u8, Vec<u8>)>,
    pub(super) enhancer: SpeakerEnhancer,
    enhancer_rate: u32,
    silence_tail_packets: u32,
    pub(super) stopped: std::sync::Arc<AtomicBool>,
}

#[cfg(target_os = "macos")]
pub(super) struct MacStopCtxGuard(*const AtomicBool);

#[cfg(target_os = "macos")]
impl Drop for MacStopCtxGuard {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: `self.0` was created via `Arc::into_raw` for `mac_on_stop` and is
            // dropped after `MacStreamGuard` has stopped `SCStream` and cleared callbacks.
            unsafe { drop(std::sync::Arc::from_raw(self.0)) };
        }
    }
}

#[cfg(target_os = "macos")]
struct MacStreamGuard(*mut std::ffi::c_void);

#[cfg(target_os = "macos")]
impl Drop for MacStreamGuard {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: `self.0` was returned by `mac_audio_loopback_start` and has not been stopped yet.
            unsafe { mac_ffi::mac_audio_loopback_stop(self.0) };
        }
    }
}

#[cfg(target_os = "macos")]
unsafe extern "C" fn mac_on_audio(
    ctx: *mut std::ffi::c_void,
    samples_ptr: *const f32,
    frame_count: usize,
    sample_rate: u32,
    channels: u32,
) {
    if ctx.is_null() || samples_ptr.is_null() || frame_count == 0 || channels == 0 {
        return;
    }
    // SAFETY: `ctx` points to a live `MacAudioState` exclusively accessed on the serial audio queue
    // until `mac_audio_loopback_stop` drains it, and `samples_ptr` points to `frame_count * channels` floats.
    let ctx = unsafe { &mut *ctx.cast::<MacAudioState>() };
    if ctx.stopped.load(Ordering::Acquire) {
        return;
    }
    let Some(total_samples) = frame_count.checked_mul(channels as usize) else {
        return;
    };
    // SAFETY: Checked non-null and bounded by `frame_count * channels`.
    let samples = unsafe { std::slice::from_raw_parts(samples_ptr, total_samples) };

    let rate = sample_rate.clamp(8_000, 96_000);
    if ctx.enhancer_rate != rate {
        ctx.enhancer = SpeakerEnhancer::new(rate);
        ctx.enhancer_rate = rate;
    }

    let has_signal = samples.iter().any(|&s| s.is_finite() && s.abs() > 1e-5);
    let pcm_bytes = if has_signal {
        ctx.silence_tail_packets = 50;
        ctx.enhancer.encode_stereo_f32(samples, channels as usize)
    } else if ctx.silence_tail_packets > 0 {
        ctx.silence_tail_packets -= 1;
        vec![0u8; frame_count * 4]
    } else {
        Vec::new()
    };

    if !pcm_bytes.is_empty()
        && matches!(
            ctx.tx.try_send((rate, 2, pcm_bytes)),
            Err(tokio::sync::mpsc::error::TrySendError::Closed(_))
        )
    {
        ctx.stopped.store(true, Ordering::Release);
    }
}

#[cfg(target_os = "macos")]
unsafe extern "C" fn mac_on_stop(ctx: *mut std::ffi::c_void, code: i32, msg: *const std::ffi::c_char) {
    if ctx.is_null() {
        return;
    }
    // SAFETY: `ctx` points to a shared `Arc<AtomicBool>` kept alive by `MacStopCtxGuard` until after `mac_audio_loopback_stop`.
    let stopped = unsafe { &*ctx.cast::<AtomicBool>() };
    stopped.store(true, Ordering::Release);
    let reason = if msg.is_null() {
        std::borrow::Cow::Borrowed("stream stopped")
    } else {
        // SAFETY: `msg` is a valid NUL-terminated C string for this callback.
        unsafe { std::ffi::CStr::from_ptr(msg) }.to_string_lossy()
    };
    tracing::debug!(code, reason = %reason, "macOS ScreenCaptureKit audio stream stopped");
}

#[cfg(target_os = "macos")]
pub(super) fn run_loopback_worker() {
    let mut permission_warned = false;
    while is_enabled() {
        match capture_and_stream_once(permission_warned) {
            Ok(()) => {
                permission_warned = false;
            }
            Err(MacLoopbackError::PermissionDenied(msg)) => {
                if !permission_warned {
                    tracing::warn!(
                        error = %msg,
                        "macOS screen recording permission required for PC audio loopback"
                    );
                    permission_warned = true;
                }
                for _ in 0..50 {
                    if !is_enabled() {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(100));
                }
            }
            Err(MacLoopbackError::Other(msg)) => {
                tracing::debug!(error = %msg, "PC audio loopback stream cycle ended");
                for _ in 0..30 {
                    if !is_enabled() {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(100));
                }
            }
        }
    }
}

#[cfg(target_os = "macos")]
fn capture_and_stream_once(permission_warned: bool) -> Result<(), MacLoopbackError> {
    let node =
        core_host::node().ok_or_else(|| MacLoopbackError::Other("core node not running".into()))?;
    let peers = online_peers(&node);
    let wanted = target();
    let Some(peer) = super::pick_target(wanted, &peers) else {
        std::thread::sleep(Duration::from_millis(500));
        return Ok(());
    };
    let mut target_watch = TargetWatch::new(wanted);

    // Avoid repeatedly invoking ScreenCaptureKit while Screen Recording permission is still missing.
    // SAFETY: `CGPreflightScreenCaptureAccess` is thread-safe and takes no arguments.
    if permission_warned && !unsafe { mac_ffi::mac_audio_loopback_has_permission() } {
        return Err(MacLoopbackError::PermissionDenied("screen recording permission not granted".into()));
    }

    let rate: u32 = 48_000;
    let (tx, mut rx) = tokio::sync::mpsc::channel::<(u32, u8, Vec<u8>)>(64);
    let send_node = node.clone();
    core_host::spawn(async move {
        while let Some((r, ch, pcm)) = rx.recv().await {
            // Slice into 960-byte (5 ms at 48 kHz stereo) sub-MTU chunks so each
            // chunk travels in a single QUIC datagram without HOL blocking.
            for chunk in pcm.chunks(960) {
                if send_node.send_pc_audio_pcm(&peer, r, ch, chunk.to_vec()).await.is_err() {
                    return;
                }
            }
        }
    });

    let stopped = std::sync::Arc::new(AtomicBool::new(false));
    let mut audio_ctx = Box::new(MacAudioState {
        tx,
        enhancer: SpeakerEnhancer::new(rate),
        enhancer_rate: rate,
        silence_tail_packets: 0,
        stopped: std::sync::Arc::clone(&stopped),
    });
    let stop_ctx_guard = MacStopCtxGuard(std::sync::Arc::into_raw(std::sync::Arc::clone(&stopped)));
    let mut err_code: i32 = 0;
    let mut err_buf = [0 as std::ffi::c_char; 512];
    // SAFETY: `audio_ctx` and `stop_ctx_guard` outlive `_guard` (dropped in reverse declaration order).
    let handle = unsafe {
        mac_ffi::mac_audio_loopback_start(
            mac_on_audio,
            mac_on_stop,
            std::ptr::from_mut(audio_ctx.as_mut()).cast(),
            stop_ctx_guard.0.cast_mut().cast(),
            &raw mut err_code,
            err_buf.as_mut_ptr(),
            err_buf.len(),
        )
    };
    if handle.is_null() {
        // SAFETY: `err_buf` was NUL-terminated by `mac_audio_loopback_start` (or initialized to 0).
        let msg = unsafe { std::ffi::CStr::from_ptr(err_buf.as_ptr()) }.to_string_lossy().into_owned();
        let has_perm = unsafe { mac_ffi::mac_audio_loopback_has_permission() };
        if err_code == SC_STREAM_ERROR_USER_DECLINED || !has_perm {
            return Err(MacLoopbackError::PermissionDenied(if msg.is_empty() {
                "screen recording permission denied".into()
            } else {
                msg
            }));
        }
        return Err(MacLoopbackError::Other(if msg.is_empty() {
            "failed to start ScreenCaptureKit audio stream".into()
        } else {
            msg
        }));
    }
    let _guard = MacStreamGuard(handle);

    while is_enabled() && !stopped.load(Ordering::Acquire) {
        if target_watch.should_switch(&node) {
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }

    // `_guard` drops first, stopping the SCStream and draining `audioQueue`, before `ctx` drops.
    Ok(())
}
