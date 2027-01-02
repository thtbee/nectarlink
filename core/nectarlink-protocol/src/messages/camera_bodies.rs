// SPDX-License-Identifier: MPL-2.0

use serde::{Deserialize, Serialize};

pub mod mic {
    /// Offered by phones that stream their microphone.
    pub const STREAM: &str = "mic.stream";
    /// Offered by PCs that take a phone's microphone.
    pub const LISTEN: &str = "mic.listen";
    pub const SERVICE: &str = "mic";
    pub const OP_PCM: &str = "pcm";
    pub const VERSION: u32 = 1;
    /// Stream reset code: the microphone stopped.
    pub const STOPPED: u32 = 13;
}

pub mod webcam {
    /// Offered by phones that stream their camera as a webcam.
    pub const STREAM: &str = "camera.stream";
    /// Offered by PCs that can feed a phone's screen mirroring stream into
    /// their virtual webcam (#1351). Phones don't offer it: the PC asks any
    /// phone that offers `mirror.capture` for its screen as usual.
    pub const SCREEN: &str = "camera.screen";
    /// Offered by phones that take focus, exposure and white balance
    /// controls (`webcam.control`) for the camera they stream.
    pub const CONTROLS: &str = "camera.controls";
    /// Offered by PCs that receive and decode a phone's webcam stream.
    pub const VIRTUAL: &str = "camera.virtual";
    /// Receiver can decode HEVC webcam streams. Absence means H.264 only.
    pub const HEVC: &str = "camera.virtual.hevc";
    /// Offered by PCs where the Windows virtual camera COM add-on is registered.
    pub const ADDON_VCAM: &str = "addon.vcam";
    pub const SERVICE: &str = "webcam";
    pub const OP_VIDEO: &str = "video";
    pub const VERSION: u32 = 1;
    /// Stream reset code: webcam stopped.
    pub const STOPPED: u32 = 12;
    pub const H264: &str = "h264";
    pub const H265: &str = "h265";
    pub const CAMERA_BACK: &str = "back";
    pub const CAMERA_FRONT: &str = "front";

    /// Focus modes (`WebcamFocus::mode`): the camera's own autofocus.
    pub const FOCUS_CONTINUOUS: &str = "continuous";
    /// Focus once at a point (and meter there), then hold it or fall back to `continuous`.
    pub const FOCUS_POINT: &str = "point";
    /// Stay where the focus is now.
    pub const FOCUS_LOCKED: &str = "locked";
    /// Focus at a set distance.
    pub const FOCUS_MANUAL: &str = "manual";

    /// White balance modes (`WebcamWhiteBalance::mode`): the camera's own.
    pub const WB_AUTO: &str = "auto";
    /// Stay at the balance it has now.
    pub const WB_LOCKED: &str = "locked";
    pub const WB_INCANDESCENT: &str = "incandescent";
    pub const WB_FLUORESCENT: &str = "fluorescent";
    pub const WB_DAYLIGHT: &str = "daylight";
    pub const WB_CLOUDY: &str = "cloudy";
    /// A colour temperature, in `WebcamWhiteBalance::kelvin`.
    pub const WB_KELVIN: &str = "kelvin";

    /// A point or distance is in thousandths: `0..=POINT_MAX`.
    pub const POINT_MAX: u32 = 1000;
    /// Exposure compensation, in hundredths of a stop: `-EXPOSURE_MAX..=EXPOSURE_MAX`.
    pub const EXPOSURE_MAX: i32 = 600;
    /// The colour temperatures a `kelvin` white balance may ask for.
    pub const KELVIN_MIN: u32 = 1500;
    pub const KELVIN_MAX: u32 = 12_000;
}

fn default_webcam_camera() -> String {
    webcam::CAMERA_BACK.to_owned()
}

fn default_webcam_fps() -> u32 {
    30
}

fn default_webcam_bitrate() -> u32 {
    6_000_000
}

/// Body of `webcam.start`: ask a paired phone to stream its camera (or update
/// camera/resolution while already streaming).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WebcamStart {
    /// `"back"` or `"front"`.
    #[serde(default = "default_webcam_camera")]
    pub camera: String,
    /// Requested frame width in pixels (e.g. 1280, 1920, 3840).
    pub width: u32,
    /// Requested frame height in pixels (e.g. 720, 1080, 2160).
    pub height: u32,
    /// Target frames per second (`1..=60`).
    #[serde(default = "default_webcam_fps")]
    pub fps: u32,
    /// Target bitrate in bits per second (`100_000..=50_000_000`).
    #[serde(default = "default_webcam_bitrate")]
    pub bitrate: u32,
}

impl Default for WebcamStart {
    fn default() -> Self {
        Self {
            camera: default_webcam_camera(),
            width: 1280,
            height: 720,
            fps: default_webcam_fps(),
            bitrate: default_webcam_bitrate(),
        }
    }
}

impl WebcamStart {
    pub fn is_valid(&self) -> bool {
        (self.camera == webcam::CAMERA_BACK || self.camera == webcam::CAMERA_FRONT)
            && (320..=3840).contains(&self.width)
            && (240..=2160).contains(&self.height)
            && (1..=60).contains(&self.fps)
            && (100_000..=50_000_000).contains(&self.bitrate)
    }
}

/// The format of a webcam stream (a `PacketKind::Config` packet's payload, in CBOR).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WebcamConfig {
    /// `"h264"` or `"h265"` (only when the receiver advertises webcam::HEVC).
    pub codec: String,
    pub width: u32,
    pub height: u32,
    /// `"back"` or `"front"`.
    #[serde(default = "default_webcam_camera")]
    pub camera: String,
    /// Frames per second.
    #[serde(default = "default_webcam_fps")]
    pub fps: u32,
    /// The highest resolution the camera in use can stream, by its short
    /// side: 2160 when it can do 4K, else 1080. Phones before 0.1.5 don't
    /// say, and fall back to 1080p themselves when asked for 4K it can't do.
    #[serde(default = "default_webcam_max_height")]
    pub max_height: u32,
    /// Where the picture sits inside the frame, when the phone fits it inside
    /// the canvas with bars around it (a portrait picture in a landscape
    /// frame). Absent when the picture fills the frame, and from phones that
    /// don't say.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub picture: Option<WebcamPicture>,
}

/// The part of a webcam frame that holds the camera's picture, in pixels from
/// the frame's top left; the rest of the frame is letterbox bars.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct WebcamPicture {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

impl WebcamPicture {
    /// Whether the rectangle is non-empty and inside a `width` x `height` frame.
    pub fn fits(&self, width: u32, height: u32) -> bool {
        self.width > 0
            && self.height > 0
            && self.x.checked_add(self.width).is_some_and(|right| right <= width)
            && self.y.checked_add(self.height).is_some_and(|bottom| bottom <= height)
    }
}

fn default_webcam_max_height() -> u32 {
    2160
}

impl WebcamConfig {
    pub fn to_cbor(&self) -> Vec<u8> {
        let mut out = Vec::new();
        let _ = ciborium::into_writer(self, &mut out);
        out
    }

    pub fn from_cbor(bytes: &[u8]) -> Result<WebcamConfig, crate::ProtocolError> {
        ciborium::from_reader(bytes)
            .map_err(|e| crate::ProtocolError::BadMessage(crate::error::decoding_error(&e)))
    }

    pub fn is_valid(&self) -> bool {
        matches!(self.codec.as_str(), webcam::H264 | webcam::H265)
            && (1..=8192).contains(&self.width)
            && (1..=8192).contains(&self.height)
            && (self.camera == webcam::CAMERA_BACK || self.camera == webcam::CAMERA_FRONT)
            && (1..=120).contains(&self.fps)
            && self.picture.is_none_or(|p| p.fits(self.width, self.height))
    }
}

// ---- Camera controls (docs/protocol/webcam.md §5) ----

/// Where on the picture, in thousandths of its width and height from its top
/// left (`0..=1000` each): `{ x: 500, y: 500 }` is the middle.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct WebcamPoint {
    pub x: u32,
    pub y: u32,
}

impl WebcamPoint {
    pub fn is_valid(&self) -> bool {
        self.x <= webcam::POINT_MAX && self.y <= webcam::POINT_MAX
    }
}

/// How the camera focuses.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WebcamFocus {
    /// `"continuous"`, `"point"`, `"locked"` or `"manual"`.
    pub mode: String,
    /// With `"point"`, and only then: where to focus and meter.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub point: Option<WebcamPoint>,
    /// With `"point"`, and only then: keep the focus there (`"locked"` after
    /// it) instead of going back to `"continuous"` when the phone's timeout runs out.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub hold: bool,
    /// With `"manual"`, and only then: the distance, `0` the nearest the
    /// camera focuses and `1000` the farthest (infinity).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub distance: Option<u32>,
}

impl WebcamFocus {
    pub fn is_valid(&self) -> bool {
        match self.mode.as_str() {
            webcam::FOCUS_POINT => self.point.is_some_and(|p| p.is_valid()) && self.distance.is_none(),
            webcam::FOCUS_MANUAL => {
                self.distance.is_some_and(|d| d <= webcam::POINT_MAX) && self.point.is_none() && !self.hold
            }
            webcam::FOCUS_CONTINUOUS | webcam::FOCUS_LOCKED => {
                self.point.is_none() && self.distance.is_none() && !self.hold
            }
            _ => false,
        }
    }
}

/// How the camera exposes. Only the fields present change.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct WebcamExposure {
    /// Brighter or darker than the camera's own exposure, in hundredths of a
    /// stop (`-600..=600`); the phone rounds it to the step its camera has.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub compensation: Option<i32>,
    /// Hold the exposure as it is (`true`), or let the camera adjust (`false`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lock: Option<bool>,
}

impl WebcamExposure {
    pub fn is_valid(&self) -> bool {
        (self.compensation.is_some() || self.lock.is_some())
            && self.compensation.is_none_or(|c| c.abs() <= webcam::EXPOSURE_MAX)
    }
}

/// How the camera balances white.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WebcamWhiteBalance {
    /// `"auto"`, `"locked"`, `"incandescent"`, `"fluorescent"`, `"daylight"`,
    /// `"cloudy"` or `"kelvin"`.
    pub mode: String,
    /// With `"kelvin"`, and only then: the colour temperature, `1500..=12000`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kelvin: Option<u32>,
}

impl WebcamWhiteBalance {
    pub fn is_valid(&self) -> bool {
        match self.mode.as_str() {
            webcam::WB_KELVIN => {
                self.kelvin.is_some_and(|k| (webcam::KELVIN_MIN..=webcam::KELVIN_MAX).contains(&k))
            }
            webcam::WB_AUTO
            | webcam::WB_LOCKED
            | webcam::WB_INCANDESCENT
            | webcam::WB_FLUORESCENT
            | webcam::WB_DAYLIGHT
            | webcam::WB_CLOUDY => self.kelvin.is_none(),
            _ => false,
        }
    }
}

/// Body of `webcam.control`: change how the phone's camera focuses, exposes
/// and balances white while it streams. Only the parts present change, and
/// all or nothing: a request the camera can't do in part changes nothing.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct WebcamControl {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub focus: Option<WebcamFocus>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exposure: Option<WebcamExposure>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub white_balance: Option<WebcamWhiteBalance>,
}

impl WebcamControl {
    /// At least one part, and every part well formed.
    pub fn is_valid(&self) -> bool {
        (self.focus.is_some() || self.exposure.is_some() || self.white_balance.is_some())
            && self.focus.as_ref().is_none_or(WebcamFocus::is_valid)
            && self.exposure.as_ref().is_none_or(WebcamExposure::is_valid)
            && self.white_balance.as_ref().is_none_or(WebcamWhiteBalance::is_valid)
    }
}

/// What the camera in use can do about focus. Absent from [`WebcamControls`]
/// when its focus is fixed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WebcamFocusCaps {
    /// The focus modes it takes. A receiver ignores modes it doesn't know.
    pub modes: Vec<String>,
}

/// What the camera in use can do about exposure.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WebcamExposureCaps {
    /// The darkest and brightest compensation, in hundredths of a stop.
    pub min: i32,
    pub max: i32,
    /// The smallest step between two, in hundredths of a stop (at least 1).
    pub step: u32,
    /// Whether it can hold the exposure.
    #[serde(default)]
    pub lock: bool,
}

/// What the camera in use can do about white balance.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WebcamWhiteBalanceCaps {
    /// The modes it takes. A receiver ignores modes it doesn't know.
    pub modes: Vec<String>,
    /// The coolest and warmest it takes with `"kelvin"`, when it does.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kelvin: Option<(u32, u32)>,
}

/// Where the camera's controls are now.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WebcamControlState {
    /// `"continuous"`, `"locked"` or `"manual"` (`"point"` is an action: the
    /// focus it sets shows as `"locked"` while held, else `"continuous"`).
    pub focus: String,
    /// With `"manual"`: the distance, `0..=1000`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub focus_distance: Option<u32>,
    /// In hundredths of a stop.
    #[serde(default)]
    pub exposure_compensation: i32,
    #[serde(default)]
    pub exposure_locked: bool,
    /// `"auto"`, `"locked"` or one of the presets, `"kelvin"` with `kelvin`.
    pub white_balance: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kelvin: Option<u32>,
}

/// Body of `webcam.controls`: what the phone's camera can do and where it is.
/// Sent to answer `webcam.control`, and on its own when the stream starts,
/// when the camera changes (front or back) and when the phone's user changes
/// a control there. Not for the camera's own autofocus settling.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WebcamControls {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub focus: Option<WebcamFocusCaps>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exposure: Option<WebcamExposureCaps>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub white_balance: Option<WebcamWhiteBalanceCaps>,
    pub state: WebcamControlState,
}

impl WebcamControls {
    pub fn is_valid(&self) -> bool {
        self.exposure.as_ref().is_none_or(|e| e.min <= e.max && e.step >= 1)
            && self.white_balance.as_ref().and_then(|w| w.kelvin).is_none_or(|(low, high)| low <= high)
            && self.state.focus_distance.is_none_or(|d| d <= webcam::POINT_MAX)
    }
}

// ---- Continuity Camera (docs/protocol/v0.md §Continuity Camera) ----

pub mod continuity_camera {
    /// Offered by phones that can capture a still photo or scan a document on request.
    pub const CAPTURE: &str = "camera.capture";
    /// Offered by PCs that can request and receive Continuity Camera captures.
    pub const RECEIVE: &str = "camera.continuity";

    /// The `stream` header's `svc` for a Continuity Camera result upload.
    pub const SERVICE: &str = "camera";
    /// The `stream` header's `op` for sending a captured photo or scanned document.
    pub const OP_RESULT: &str = "result";
    pub const VERSION: u32 = 1;

    /// Stream frame type sent before the raw image bytes on a `camera` / `result` stream.
    pub const RESULT_META: &str = "camera.capture.meta";

    /// Capture mode string values.
    pub const MODE_PHOTO: &str = "photo";
    pub const MODE_SCAN: &str = "scan";

    /// Maximum image payload size for a Continuity Camera capture (32 MiB).
    pub const MAX_IMAGE_BYTES: u64 = 32 * 1024 * 1024;
    /// Maximum length of a request ID in bytes.
    pub const MAX_ID_BYTES: usize = 64;
    /// Maximum length of a file name in bytes.
    pub const MAX_NAME_BYTES: usize = 255;
}

/// Mode requested for a Continuity Camera capture.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CameraCaptureMode {
    /// Capture a single high-resolution photo.
    Photo,
    /// Capture and perspective-crop / contrast-enhance a document scan.
    Scan,
}

impl CameraCaptureMode {
    /// Wire/display string (`"photo"` or `"scan"`).
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Photo => continuity_camera::MODE_PHOTO,
            Self::Scan => continuity_camera::MODE_SCAN,
        }
    }

    /// Parses `"photo"` or `"scan"` (case-insensitive).
    #[must_use]
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            continuity_camera::MODE_PHOTO => Some(Self::Photo),
            continuity_camera::MODE_SCAN => Some(Self::Scan),
            _ => None,
        }
    }
}

/// `camera.capture.request`: PC asks a paired phone to open its camera UI and capture a photo or scan.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CameraCaptureRequest {
    pub request_id: String,
    pub mode: CameraCaptureMode,
}

/// `camera.capture.ok`: Phone acknowledges that the capture UI was launched.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CameraCaptureOk {
    pub request_id: String,
}

/// `camera.capture.cancel`: Either side cancels an in-flight capture request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CameraCaptureCancel {
    pub request_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

/// `camera.capture.meta`: Header frame sent on a `camera` / `result` stream before the raw image bytes.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CameraCaptureResultMeta {
    pub request_id: String,
    pub mode: CameraCaptureMode,
    pub file_name: String,
    /// `"image/jpeg"` or `"image/png"`.
    pub mime: String,
    pub size: u64,
    #[serde(default)]
    pub width: u32,
    #[serde(default)]
    pub height: u32,
}

/// Never prints the file name (protocol v0 §11).
impl std::fmt::Debug for CameraCaptureResultMeta {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CameraCaptureResultMeta")
            .field("request_id", &self.request_id)
            .field("mode", &self.mode)
            .field("mime", &self.mime)
            .field("size", &self.size)
            .field("width", &self.width)
            .field("height", &self.height)
            .finish_non_exhaustive()
    }
}
