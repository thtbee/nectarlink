// SPDX-License-Identifier: MPL-2.0

use nectarlink_core as core;

use super::*;

#[uniffi::export]
impl MirrorStream {
    /// Hands over a packet without waiting (a config packet waits for room).
    pub fn send(&self, kind: VideoPacketKind, time_us: u64, data: Vec<u8>) -> MirrorSendResult {
        let kind = match kind {
            VideoPacketKind::Config => core::PacketKind::Config,
            VideoPacketKind::Frame => core::PacketKind::Frame,
            VideoPacketKind::Keyframe => core::PacketKind::Keyframe,
        };
        match self.0.send(kind, time_us, data) {
            core::MirrorSend::Queued => MirrorSendResult::Queued,
            core::MirrorSend::Dropped => MirrorSendResult::Dropped,
            core::MirrorSend::NeedKeyframe => MirrorSendResult::NeedKeyframe,
            core::MirrorSend::Closed => MirrorSendResult::Closed,
        }
    }

    /// Ends the stream (`close` frees the object, as for every object).
    pub fn end(&self) {
        self.0.close();
    }

    /// Ends the stream, saying why for the phone's log (#1113). The first
    /// reason given stays.
    pub fn end_because(&self, reason: MirrorEndReason) {
        self.0.close_because(reason.into());
    }
}

/// The bytes of a config packet for an H.264 stream of this size, for the
/// screen (session 0) or an app window.
#[uniffi::export]
pub fn mirror_config(width: u32, height: u32, session: u32) -> Vec<u8> {
    core::MirrorConfig { codec: "h264".into(), width, height, session, display: None }.to_cbor()
}

/// The bytes of a config packet for a stream of `codec` (`"h264"`, `"h265"`, or `"av1"`).
#[uniffi::export]
pub fn mirror_config_codec(codec: String, width: u32, height: u32, session: u32) -> Vec<u8> {
    core::MirrorConfig { codec, width, height, session, display: None }.to_cbor()
}

/// The bytes of a config packet for 16-bit PCM sound.
#[uniffi::export]
pub fn mirror_audio_config(rate: u32, channels: u8) -> Vec<u8> {
    core::MirrorAudioConfig { codec: core::MIRROR_PCM.into(), rate, channels }.to_cbor()
}

/// The bytes of a config packet for Opus sound at 48 kHz, for a PC that
/// offers `mirror.audio.opus` (#1043): each frame packet is then one Opus packet.
#[uniffi::export]
pub fn mirror_opus_config(channels: u8) -> Vec<u8> {
    core::MirrorAudioConfig { codec: core::MIRROR_OPUS.into(), rate: core::MIRROR_OPUS_RATE, channels }
        .to_cbor()
}

/// The bytes of a config packet for an H.264 webcam stream
/// (`docs/protocol/webcam.md`); `max_height` is 2160 when the camera in use
/// can stream 4K, else 1080.
#[uniffi::export]
pub fn webcam_config(width: u32, height: u32, camera: String, fps: u32, max_height: u32) -> Vec<u8> {
    core::WebcamConfig {
        codec: core::WEBCAM_H264.into(),
        width,
        height,
        camera,
        fps,
        max_height,
        picture: None,
    }
    .to_cbor()
}

/// A webcam config for a negotiated codec; retain webcam_config for older callers.
#[uniffi::export]
pub fn webcam_config_codec(
    codec: String,
    width: u32,
    height: u32,
    camera: String,
    fps: u32,
    max_height: u32,
) -> Vec<u8> {
    core::WebcamConfig { codec, width, height, camera, fps, max_height, picture: None }.to_cbor()
}

/// A webcam config that also says where the picture sits inside the frame
/// (`picture_*`, in pixels from the top left), for a picture the phone fits
/// inside the canvas with bars around it. Pass `0` for the size when it fills it.
#[uniffi::export]
#[allow(clippy::too_many_arguments)]
pub fn webcam_config_picture(
    codec: String,
    width: u32,
    height: u32,
    camera: String,
    fps: u32,
    max_height: u32,
    picture_x: u32,
    picture_y: u32,
    picture_width: u32,
    picture_height: u32,
) -> Vec<u8> {
    let picture = (picture_width > 0 && picture_height > 0).then_some(core::WebcamPicture {
        x: picture_x,
        y: picture_y,
        width: picture_width,
        height: picture_height,
    });
    core::WebcamConfig { codec, width, height, camera, fps, max_height, picture }.to_cbor()
}
