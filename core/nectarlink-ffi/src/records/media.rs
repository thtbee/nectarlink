// SPDX-License-Identifier: MPL-2.0

use nectarlink_core as core;

/// Why a phone lit its own screen, turned off while mirroring, on the phone
/// (#1424): what the PC showing it is told (`mirror.notice`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum ScreenLit {
    /// Someone touched the phone or pressed a volume key, or it went to
    /// sleep while dark (its power button, say).
    PickedUp,
    /// A call rang or an alarm went off.
    Alert,
}

/// Why another phone's screen isn't shown (docs/protocol/mirror.md §10), or
/// this one isn't shown there any more. As `core::PhoneScreenEnd`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum PhoneScreenEnd {
    Refused,
    NoAnswer,
    Locked,
    Stopped,
    TimeUp,
    Left,
    NotLocal,
    Failed,
    Lost,
    Paused,
    Busy,
    SeesYours,
    CantAsk,
    Off,
    TooOld,
}

impl From<core::PhoneScreenEnd> for PhoneScreenEnd {
    fn from(why: core::PhoneScreenEnd) -> Self {
        use core::PhoneScreenEnd as End;
        match why {
            End::Refused => Self::Refused,
            End::NoAnswer => Self::NoAnswer,
            End::Locked => Self::Locked,
            End::Stopped => Self::Stopped,
            End::TimeUp => Self::TimeUp,
            End::Left => Self::Left,
            End::NotLocal => Self::NotLocal,
            End::Failed => Self::Failed,
            End::Lost => Self::Lost,
            End::Paused => Self::Paused,
            End::Busy => Self::Busy,
            End::SeesYours => Self::SeesYours,
            End::CantAsk => Self::CantAsk,
            End::Off => Self::Off,
            End::TooOld => Self::TooOld,
        }
    }
}

/// Why this phone ends showing its screen itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum PhoneScreenStop {
    /// Its user stopped it, or said no to Android's question.
    Refused,
    Stopped,
    /// It's being locked.
    Locked,
    /// Android's capture failed.
    Failed,
}

impl From<PhoneScreenStop> for core::PhoneScreenEnd {
    fn from(why: PhoneScreenStop) -> Self {
        match why {
            PhoneScreenStop::Refused => Self::Refused,
            PhoneScreenStop::Stopped => Self::Stopped,
            PhoneScreenStop::Locked => Self::Locked,
            PhoneScreenStop::Failed => Self::Failed,
        }
    }
}

/// Another phone or tablet asks for this one's screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Record)]
pub struct PhoneScreenQuestion {
    /// The question's number, which its answer names.
    pub ask: u64,
    /// The picture's longer side, at most.
    pub max_size: u32,
    pub fps: u32,
    pub bitrate: u32,
}

/// How this phone is right now, for showing its screen to another one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum PhoneScreenLook {
    Ready,
    /// Locked, its screen off, or another of its users in front.
    Locked,
    /// Its sign that says who looks is turned off or silent.
    NoSign,
    /// Only the viewer touched it for as long as its screen stays on.
    Untouched,
}

/// What became of a [`PhoneScreenQuestion`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum PhoneScreenAsk {
    Asking,
    /// The screen is shared with a PC already.
    Busy,
    /// Nothing can be shown now.
    CantAsk,
}

/// A button on a notification.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct NotificationAction {
    pub id: String,
    pub title: String,
    /// Takes text (an inline reply).
    pub reply: bool,
}

/// One segment in an Android 16 `Notification.ProgressStyle` progress bar.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct LiveSegment {
    pub length: u32,
    #[uniffi(default = None)]
    pub color: Option<u32>,
}

/// One milestone point on an Android 16 `Notification.ProgressStyle` progress bar.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct LivePoint {
    pub position: u32,
    #[uniffi(default = None)]
    pub color: Option<u32>,
}

/// Live Update and ongoing progress/timer metadata attached to a [`Notification`].
#[derive(Clone, PartialEq, Eq, uniffi::Record)]
pub struct NotificationLive {
    #[uniffi(default = 1)]
    pub v: u32,
    #[uniffi(default = None)]
    pub progress: Option<u32>,
    #[uniffi(default = None)]
    pub max: Option<u32>,
    #[uniffi(default = false)]
    pub indeterminate: bool,
    #[uniffi(default = None)]
    pub chip: Option<String>,
    #[uniffi(default = [])]
    pub segments: Vec<LiveSegment>,
    #[uniffi(default = [])]
    pub points: Vec<LivePoint>,
    #[uniffi(default = false)]
    pub chronometer: bool,
    #[uniffi(default = false)]
    pub countdown: bool,
}

impl std::fmt::Debug for NotificationLive {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NotificationLive")
            .field("v", &self.v)
            .field("progress", &self.progress)
            .field("max", &self.max)
            .field("indeterminate", &self.indeterminate)
            .field("chronometer", &self.chronometer)
            .field("countdown", &self.countdown)
            .finish_non_exhaustive()
    }
}

/// Ongoing or completed task notification sent by a paired PC (`task.notify`).
#[derive(Clone, PartialEq, Eq, uniffi::Record)]
pub struct TaskNotify {
    pub id: String,
    pub title: String,
    pub active: bool,
    pub elapsed_ms: u64,
    #[uniffi(default = None)]
    pub exit_code: Option<i32>,
}

impl std::fmt::Debug for TaskNotify {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TaskNotify")
            .field("id", &self.id)
            .field("active", &self.active)
            .field("elapsed_ms", &self.elapsed_ms)
            .field("exit_code", &self.exit_code)
            .finish_non_exhaustive()
    }
}

/// One chat message inside a `MessagingStyle` notification conversation.
#[derive(Clone, PartialEq, Eq, uniffi::Record)]
pub struct NotificationChatMessage {
    /// Sender display name (`None` for the user's own messages or 1:1 chats
    /// where the conversation title is the sender).
    #[uniffi(default = None)]
    pub sender: Option<String>,
    pub text: String,
    /// Unix milliseconds.
    pub time: i64,
    /// True when sent by the phone user.
    #[uniffi(default = false)]
    pub self_sent: bool,
    /// Optional sender avatar (JPEG/PNG, at most 16 KiB).
    #[uniffi(default = None)]
    pub avatar: Option<Vec<u8>>,
}

/// Never prints message text or sender names (protocol v0 §11).
impl std::fmt::Debug for NotificationChatMessage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NotificationChatMessage")
            .field("time", &self.time)
            .field("self_sent", &self.self_sent)
            .finish_non_exhaustive()
    }
}

/// Structured `MessagingStyle` conversation metadata carried on a notification.
#[derive(Clone, PartialEq, Eq, uniffi::Record)]
pub struct NotificationConversation {
    /// Schema version (`1`).
    #[uniffi(default = 1)]
    pub v: u32,
    /// Conversation or sender display title.
    pub title: String,
    /// True for group conversations (`MessagingStyle.isGroupConversation`).
    #[uniffi(default = false)]
    pub group: bool,
    /// Optional conversation/sender avatar (JPEG/PNG, at most 16 KiB).
    #[uniffi(default = None)]
    pub avatar: Option<Vec<u8>>,
    /// Chronological messages in the notification (oldest first).
    pub messages: Vec<NotificationChatMessage>,
    /// The conversation's lasting ID on this device, its Android user included.
    #[uniffi(default = None)]
    pub id: Option<String>,
    /// A group without a name of its own: `title` is only its latest sender.
    #[uniffi(default = false)]
    pub unnamed: bool,
}

/// Never prints conversation title or messages (protocol v0 §11).
impl std::fmt::Debug for NotificationConversation {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NotificationConversation")
            .field("v", &self.v)
            .field("group", &self.group)
            .field("messages_len", &self.messages.len())
            .finish_non_exhaustive()
    }
}

/// What this device's lock screen shows of a notification.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum LockScreen {
    Shown,
    /// That there is one and whose, without its title and text.
    Private,
    Secret,
}

impl From<LockScreen> for core::LockScreen {
    fn from(l: LockScreen) -> Self {
        match l {
            LockScreen::Shown => core::LockScreen::Shown,
            LockScreen::Private => core::LockScreen::Private,
            LockScreen::Secret => core::LockScreen::Secret,
        }
    }
}

impl From<core::LockScreen> for LockScreen {
    fn from(l: core::LockScreen) -> Self {
        match l {
            core::LockScreen::Shown => LockScreen::Shown,
            core::LockScreen::Private => LockScreen::Private,
            core::LockScreen::Secret => LockScreen::Secret,
        }
    }
}

/// A notification, as mirrored between devices
/// (docs/protocol/notifications.md).
#[derive(Clone, PartialEq, Eq, uniffi::Record)]
pub struct Notification {
    /// This device's ID for it (Android: the StatusBarNotification key).
    pub key: String,
    /// Package name.
    pub app: String,
    pub app_name: String,
    pub title: Option<String>,
    pub text: Option<String>,
    pub sub: Option<String>,
    /// Unix milliseconds.
    pub when: i64,
    pub actions: Vec<NotificationAction>,
    /// Arrived without sound or pop-up.
    pub silent: bool,
    /// The app icon as PNG; pass it every time, the core sends it once per
    /// device and connection.
    pub icon: Option<Vec<u8>>,
    /// A picture it shows (a photo in a message, a big picture): JPEG, at
    /// most 160 KiB.
    pub image: Option<Vec<u8>>,
    /// Live Update / ongoing progress or timer metadata, when present.
    #[uniffi(default = None)]
    pub live: Option<NotificationLive>,
    /// Structured `MessagingStyle` conversation metadata, when present.
    #[uniffi(default = None)]
    pub conversation: Option<NotificationConversation>,
    /// Can't be dismissed (ongoing or no-clear), so a PC's Clear all leaves
    /// it. Defaults to false for existing positional callers.
    #[uniffi(default = false)]
    pub ongoing: bool,
    /// This post was accompanied by a notification sound on the sender.
    #[uniffi(default = false)]
    pub sounded: bool,
    /// What the lock screen shows of it; `None` counts as all of it.
    #[uniffi(default = None)]
    pub lock_screen: Option<LockScreen>,
}

/// Something playing (or paused) on a device (docs/protocol/media.md).
#[derive(Clone, PartialEq, Eq, uniffi::Record)]
pub struct MediaPlayer {
    /// Stable while the player exists (Android: the app's package name).
    pub id: String,
    /// User-visible app name.
    pub app: String,
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub playing: bool,
    /// Milliseconds.
    pub duration: Option<u64>,
    /// Milliseconds, now; it moves on in real time while `playing`.
    pub position: Option<u64>,
    pub actions: Vec<MediaAction>,
    /// Identifies the artwork: the same key, the same picture.
    pub art_key: Option<String>,
    /// JPEG or PNG. Pass it every time; the core sends it once per device
    /// and connection. Arrives the same way: keep it by `art_key`.
    pub art: Option<Vec<u8>>,
}

/// Never prints what's playing (protocol v0 §11).
impl std::fmt::Debug for MediaPlayer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MediaPlayer").field("id", &self.id).finish_non_exhaustive()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum MediaAction {
    Play,
    Pause,
    Next,
    Previous,
    Seek,
}

impl From<MediaAction> for core::MediaAction {
    fn from(a: MediaAction) -> Self {
        match a {
            MediaAction::Play => core::MediaAction::Play,
            MediaAction::Pause => core::MediaAction::Pause,
            MediaAction::Next => core::MediaAction::Next,
            MediaAction::Previous => core::MediaAction::Previous,
            MediaAction::Seek => core::MediaAction::Seek,
        }
    }
}

impl From<core::MediaAction> for MediaAction {
    fn from(a: core::MediaAction) -> Self {
        match a {
            core::MediaAction::Play => MediaAction::Play,
            core::MediaAction::Pause => MediaAction::Pause,
            core::MediaAction::Next => MediaAction::Next,
            core::MediaAction::Previous => MediaAction::Previous,
            core::MediaAction::Seek => MediaAction::Seek,
        }
    }
}

impl From<MediaPlayer> for core::MediaPlayer {
    fn from(p: MediaPlayer) -> Self {
        core::MediaPlayer {
            id: p.id,
            app: p.app,
            title: p.title,
            artist: p.artist,
            album: p.album,
            playing: p.playing,
            duration: p.duration,
            position: p.position,
            actions: p.actions.into_iter().map(|a| core::MediaAction::from(a).as_str().to_owned()).collect(),
            art_key: p.art_key,
            art: p.art,
        }
    }
}

impl From<core::MediaPlayer> for MediaPlayer {
    fn from(p: core::MediaPlayer) -> Self {
        MediaPlayer {
            id: p.id,
            app: p.app,
            title: p.title,
            artist: p.artist,
            album: p.album,
            playing: p.playing,
            duration: p.duration,
            position: p.position,
            actions: p.actions.iter().filter_map(|a| core::MediaAction::parse(a)).map(Into::into).collect(),
            art_key: p.art_key,
            art: p.art,
        }
    }
}

/// Never prints content (protocol v0 §11).
impl std::fmt::Debug for Notification {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Notification").field("app", &self.app).finish_non_exhaustive()
    }
}

/// An active audio output device on a paired PC (`docs/protocol/deck.md`).
#[derive(Clone, PartialEq, Eq, uniffi::Record)]
pub struct AudioOutputDevice {
    pub id: String,
    pub name: String,
    pub is_default: bool,
}

impl std::fmt::Debug for AudioOutputDevice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AudioOutputDevice").field("is_default", &self.is_default).finish_non_exhaustive()
    }
}

impl From<core::AudioOutputDevice> for AudioOutputDevice {
    fn from(d: core::AudioOutputDevice) -> Self {
        AudioOutputDevice { id: d.id, name: d.name, is_default: d.is_default }
    }
}

/// One of a paired PC's audio outputs with its own volume (`docs/protocol/deck.md`).
#[derive(Clone, PartialEq, Eq, uniffi::Record)]
pub struct PcOutput {
    /// Only means something to the PC it came from.
    pub id: String,
    pub name: String,
    pub is_default: bool,
    /// `0..=100`; `None` when its volume can't be set.
    pub volume: Option<u8>,
    /// `None` when it can't be muted.
    pub muted: Option<bool>,
}

impl std::fmt::Debug for PcOutput {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PcOutput")
            .field("is_default", &self.is_default)
            .field("volume", &self.volume)
            .field("muted", &self.muted)
            .finish_non_exhaustive()
    }
}

impl From<core::PcOutput> for PcOutput {
    fn from(o: core::PcOutput) -> Self {
        PcOutput { id: o.id, name: o.name, is_default: o.is_default, volume: o.volume, muted: o.muted }
    }
}

/// One of a paired PC's screens with its brightness.
#[derive(Clone, PartialEq, Eq, uniffi::Record)]
pub struct PcBacklight {
    pub id: String,
    /// Empty when the PC doesn't know it.
    pub name: String,
    /// A laptop's own screen.
    pub built_in: bool,
    /// `0..=100`.
    pub brightness: u8,
}

/// Never prints the screen's name or system ID (protocol v0 §11).
impl std::fmt::Debug for PcBacklight {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PcBacklight")
            .field("built_in", &self.built_in)
            .field("brightness", &self.brightness)
            .finish_non_exhaustive()
    }
}

impl From<core::PcBacklight> for PcBacklight {
    fn from(d: core::PcBacklight) -> Self {
        PcBacklight { id: d.id, name: d.name, built_in: d.built_in, brightness: d.brightness }
    }
}

/// What a mirroring video packet holds (docs/protocol/mirror.md).
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum VideoPacketKind {
    /// The stream's format, from `mirror_config`.
    Config,
    Frame,
    Keyframe,
}

/// The PC's mouse, keyboard, or gamepad on the mirrored screen. Positions are
/// fractions of the screen (0 to 1).
#[derive(Clone, PartialEq, uniffi::Enum)]
pub enum MirrorInputEvent {
    Touch {
        action: TouchPhase,
        x: f32,
        y: f32,
        /// Which finger (#739): 0 unless several are down at once, which only
        /// a phone offering `mirror.touch.multi` is sent.
        #[uniffi(default = 0)]
        pointer: u8,
    },
    /// The mouse wheel, in notches (positive: down / right). `page`: a whole
    /// page, up or down by the sign of `dy` (#1633).
    Scroll {
        x: f32,
        y: f32,
        dx: f32,
        dy: f32,
        #[uniffi(default = false)]
        page: bool,
    },
    /// "back", "home", "recents", "enter", "backspace", "delete", "left",
    /// "right", "up", "down", "tab" or "notifications".
    Key {
        key: String,
    },
    Text {
        text: String,
    },
    /// Gamepad controller state (XInput-style buttons bitmask, stick axes, and triggers).
    Gamepad {
        buttons: u16,
        lx: i16,
        ly: i16,
        rx: i16,
        ry: i16,
        lt: u8,
        rt: u8,
    },
    /// The PC's mouse as a mouse (#1856): where it is, the buttons held (1
    /// left, 2 right, 4 middle), the notches its wheel turned (positive: right
    /// / down) and whether it left the picture. Only a phone offering
    /// `mirror.input.mouse` is sent it.
    Mouse {
        x: f32,
        y: f32,
        buttons: u8,
        dx: f32,
        dy: f32,
        away: bool,
    },
}

pub type MirrorInput = MirrorInputEvent;

/// Never prints typed text (protocol v0 §11).
impl std::fmt::Debug for MirrorInputEvent {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            MirrorInputEvent::Text { text } => write!(f, "Text({} bytes)", text.len()),
            MirrorInputEvent::Touch { action, .. } => write!(f, "Touch({action:?})"),
            MirrorInputEvent::Scroll { .. } => f.write_str("Scroll"),
            MirrorInputEvent::Key { key } => write!(f, "Key({key})"),
            MirrorInputEvent::Gamepad { buttons, .. } => write!(f, "Gamepad({buttons:#06x})"),
            MirrorInputEvent::Mouse { buttons, .. } => write!(f, "Mouse({buttons:#04x})"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum TouchPhase {
    Down,
    Move,
    Up,
}

impl From<core::MirrorInput> for MirrorInputEvent {
    fn from(input: core::MirrorInput) -> Self {
        match input {
            core::MirrorInput::Touch { action, x, y, pointer } => MirrorInputEvent::Touch {
                action: match action {
                    core::TouchAction::Down => TouchPhase::Down,
                    core::TouchAction::Move => TouchPhase::Move,
                    core::TouchAction::Up => TouchPhase::Up,
                },
                x,
                y,
                pointer,
            },
            core::MirrorInput::Scroll { x, y, dx, dy, page } => {
                MirrorInputEvent::Scroll { x, y, dx, dy, page }
            }
            core::MirrorInput::Key { key } => MirrorInputEvent::Key { key },
            core::MirrorInput::Text { text } => MirrorInputEvent::Text { text },
            core::MirrorInput::Gamepad { buttons, lx, ly, rx, ry, lt, rt } => {
                MirrorInputEvent::Gamepad { buttons, lx, ly, rx, ry, lt, rt }
            }
            core::MirrorInput::Mouse { x, y, buttons, dx, dy, away } => {
                MirrorInputEvent::Mouse { x, y, buttons, dx, dy, away }
            }
        }
    }
}

/// Where a pen is (docs/protocol/mirror.md §4.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum PenContact {
    /// Out of the screen's range.
    Away,
    /// Over the screen, not touching it.
    Hover,
    /// The tip is on the screen.
    Touch,
}

/// Which end of the pen is at the screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum PenTool {
    Pen,
    Eraser,
}

/// A stylus at one moment, for a PC that takes it as its pen tablet
/// (`mirror.pen`, docs/protocol/mirror.md §4.2).
#[derive(Debug, Clone, Copy, PartialEq, uniffi::Record)]
pub struct PenSample {
    /// Where the tip is, as fractions of the PC's screen shown (0 to 1).
    pub x: f32,
    pub y: f32,
    pub contact: PenContact,
    pub tool: PenTool,
    /// How hard the tip presses, 0 to 1; 0 unless it touches.
    pub pressure: f32,
    /// How far the pen leans, in degrees from upright (-90 to 90): positive
    /// when its top leans to the right, and towards the user.
    pub tilt_x: f32,
    pub tilt_y: f32,
    /// Side buttons held: 1 the one nearest the tip, 2 the other.
    pub buttons: u8,
    /// When the phone measured it, in microseconds of a steady clock (on
    /// Android, `MotionEvent`'s event time): the PC plays strokes back at
    /// this pace, whatever the network does to it.
    pub time_us: u64,
}

impl From<PenSample> for core::PenSample {
    fn from(sample: PenSample) -> Self {
        core::PenSample {
            x: sample.x,
            y: sample.y,
            contact: match sample.contact {
                PenContact::Away => core::PenContact::Away,
                PenContact::Hover => core::PenContact::Hover,
                PenContact::Touch => core::PenContact::Touch,
            },
            tool: match sample.tool {
                PenTool::Pen => core::PenTool::Pen,
                PenTool::Eraser => core::PenTool::Eraser,
            },
            pressure: sample.pressure,
            tilt_x: sample.tilt_x,
            tilt_y: sample.tilt_y,
            time_us: sample.time_us,
            buttons: sample.buttons,
        }
    }
}

impl From<MirrorInputEvent> for core::MirrorInput {
    fn from(input: MirrorInputEvent) -> Self {
        match input {
            MirrorInputEvent::Touch { action, x, y, pointer } => core::MirrorInput::Touch {
                action: match action {
                    TouchPhase::Down => core::TouchAction::Down,
                    TouchPhase::Move => core::TouchAction::Move,
                    TouchPhase::Up => core::TouchAction::Up,
                },
                x,
                y,
                pointer,
            },
            MirrorInputEvent::Scroll { x, y, dx, dy, page } => {
                core::MirrorInput::Scroll { x, y, dx, dy, page }
            }
            MirrorInputEvent::Key { key } => core::MirrorInput::Key { key },
            MirrorInputEvent::Text { text } => core::MirrorInput::Text { text },
            MirrorInputEvent::Gamepad { buttons, lx, ly, rx, ry, lt, rt } => {
                core::MirrorInput::Gamepad { buttons, lx, ly, rx, ry, lt, rt }
            }
            MirrorInputEvent::Mouse { x, y, buttons, dx, dy, away } => {
                core::MirrorInput::Mouse { x, y, buttons, dx, dy, away }
            }
        }
    }
}

/// What became of a video (or sound) packet.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum MirrorSendResult {
    Queued,
    /// Sound dropped: the network is behind (the next packet may go).
    Dropped,
    /// The network is behind: request a keyframe from the encoder (frames
    /// are dropped until one comes).
    NeedKeyframe,
    /// The PC stopped watching: stop sharing the screen.
    Closed,
}

/// Why the phone ended a stream ([`MirrorStream::end_because`]), for the log.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum MirrorEndReason {
    /// Nothing more is known.
    Stopped,
    /// The phone's user stopped it.
    StoppedHere,
    /// The PC asked to stop.
    StoppedByViewer,
    /// Paused for a banking app.
    BankingPause,
    /// The screen capture or the Elevated helper ended by itself.
    CaptureEnded,
    /// The screen capture or the Elevated helper failed.
    CaptureFailed,
    /// The Elevated helper sent something that can't be right.
    BadPacket,
    /// A new session for the same PC took its place.
    Replaced,
}

impl From<MirrorEndReason> for core::MirrorEndReason {
    fn from(reason: MirrorEndReason) -> Self {
        match reason {
            MirrorEndReason::Stopped => core::MirrorEndReason::Stopped,
            MirrorEndReason::StoppedHere => core::MirrorEndReason::StoppedHere,
            MirrorEndReason::StoppedByViewer => core::MirrorEndReason::StoppedByViewer,
            MirrorEndReason::BankingPause => core::MirrorEndReason::BankingPause,
            MirrorEndReason::CaptureEnded => core::MirrorEndReason::CaptureEnded,
            MirrorEndReason::CaptureFailed => core::MirrorEndReason::CaptureFailed,
            MirrorEndReason::BadPacket => core::MirrorEndReason::BadPacket,
            MirrorEndReason::Replaced => core::MirrorEndReason::Replaced,
        }
    }
}

/// What a PC asked to mirror, and how (docs/protocol/mirror.md).
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct MirrorOptions {
    /// The longer side, in pixels, at most.
    pub max_size: u32,
    pub fps: u32,
    pub bitrate: u32,
    /// The sound too (the screen only).
    pub audio: bool,
    /// 0 for the screen; another for an app window.
    pub session: u32,
    /// The app (package name) to show in a window of its own.
    pub app: Option<String>,
    /// Keep the phone awake while mirroring (`session == 0`).
    pub stay_awake: bool,
    /// Turn the phone's physical screen off while mirroring (`session == 0`, Elevated).
    pub screen_off: bool,
    /// Only the sound, no picture: the PC plays it without a window.
    pub sound_only: bool,
    /// Secondary Android user profile that runs `app` (`None` for the main user `0`).
    pub app_user: Option<u32>,
    /// With `sound_only`: go without the sound rather than show Android's
    /// screen-capture prompt for it (the PC's app windows, #1061).
    pub no_prompt: bool,
    /// The notification (its `StatusBarNotification.key`) whose click on the
    /// PC opened `app`: its screen opens in the window once the app is there.
    pub notification_key: Option<String>,
    /// Go on with what `app` has open on the phone, and give it back when the window closes.
    pub continue_open: bool,
    /// Which mirroring of this PC it is, by its number, where both go by numbers: for
    /// `mirror_open_run` and `mirror_end_run`. It allows nothing.
    #[uniffi(default = None)]
    pub run: Option<u64>,
}

/// What a PC asked the phone's camera to stream (`docs/protocol/webcam.md`).
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct WebcamOptions {
    /// `"back"` or `"front"`.
    pub camera: String,
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub bitrate: u32,
}

// ---- Camera controls (docs/protocol/webcam.md §5) ----
//
// As the wire types in `nectarlink_protocol::messages`, which say what every
// field means.

/// Where on the camera's picture, in thousandths from its top left.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Record)]
pub struct WebcamPoint {
    pub x: u32,
    pub y: u32,
}

/// How a PC asked the camera to focus.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct WebcamFocus {
    /// `"continuous"`, `"point"`, `"locked"` or `"manual"`.
    pub mode: String,
    pub point: Option<WebcamPoint>,
    pub hold: bool,
    pub distance: Option<u32>,
}

/// How a PC asked the camera to expose; only what is present changes.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct WebcamExposure {
    /// Hundredths of a stop.
    pub compensation: Option<i32>,
    pub lock: Option<bool>,
}

/// How a PC asked the camera to balance white.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct WebcamWhiteBalance {
    pub mode: String,
    pub kelvin: Option<u32>,
}

/// What a PC asked of the camera's controls (`webcam.control`); only the
/// parts present change, all or none of it.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct WebcamControlRequest {
    pub focus: Option<WebcamFocus>,
    pub exposure: Option<WebcamExposure>,
    pub white_balance: Option<WebcamWhiteBalance>,
}

/// What the camera in use can do about focus.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct WebcamFocusCaps {
    pub modes: Vec<String>,
}

/// What the camera in use can do about exposure, in hundredths of a stop.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct WebcamExposureCaps {
    pub min: i32,
    pub max: i32,
    pub step: u32,
    pub lock: bool,
}

/// What the camera in use can do about white balance.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct WebcamWhiteBalanceCaps {
    pub modes: Vec<String>,
    /// The coolest and warmest with `"kelvin"`, both or neither.
    pub kelvin_min: Option<u32>,
    pub kelvin_max: Option<u32>,
}

/// Where the camera's controls are now.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct WebcamControlState {
    /// `"continuous"`, `"locked"` or `"manual"`.
    pub focus: String,
    pub focus_distance: Option<u32>,
    pub exposure_compensation: i32,
    pub exposure_locked: bool,
    pub white_balance: String,
    pub kelvin: Option<u32>,
}

/// What the camera in use can do and where its controls are
/// (`webcam.controls`); a part it can't control is `None`.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct WebcamControlsInfo {
    pub focus: Option<WebcamFocusCaps>,
    pub exposure: Option<WebcamExposureCaps>,
    pub white_balance: Option<WebcamWhiteBalanceCaps>,
    pub state: WebcamControlState,
}

impl From<&core::WebcamControl> for WebcamControlRequest {
    fn from(c: &core::WebcamControl) -> Self {
        WebcamControlRequest {
            focus: c.focus.as_ref().map(|f| WebcamFocus {
                mode: f.mode.clone(),
                point: f.point.map(|p| WebcamPoint { x: p.x, y: p.y }),
                hold: f.hold,
                distance: f.distance,
            }),
            exposure: c
                .exposure
                .as_ref()
                .map(|e| WebcamExposure { compensation: e.compensation, lock: e.lock }),
            white_balance: c
                .white_balance
                .as_ref()
                .map(|w| WebcamWhiteBalance { mode: w.mode.clone(), kelvin: w.kelvin }),
        }
    }
}

impl From<WebcamControlsInfo> for core::WebcamControls {
    fn from(i: WebcamControlsInfo) -> Self {
        use nectarlink_core as wire;
        wire::WebcamControls {
            focus: i.focus.map(|f| wire::WebcamFocusCaps { modes: f.modes }),
            exposure: i.exposure.map(|e| wire::WebcamExposureCaps {
                min: e.min,
                max: e.max,
                step: e.step,
                lock: e.lock,
            }),
            white_balance: i.white_balance.map(|w| wire::WebcamWhiteBalanceCaps {
                modes: w.modes,
                kelvin: w.kelvin_min.zip(w.kelvin_max),
            }),
            state: wire::WebcamControlState {
                focus: i.state.focus,
                focus_distance: i.state.focus_distance,
                exposure_compensation: i.state.exposure_compensation,
                exposure_locked: i.state.exposure_locked,
                white_balance: i.state.white_balance,
                kelvin: i.state.kelvin,
            },
        }
    }
}

/// This phone's home-screen wallpaper for a PC's Home
/// (docs/protocol/wallpaper.md): a small JPEG, or none and why.
#[derive(Clone, PartialEq, Eq, uniffi::Record)]
pub struct PhoneWallpaper {
    /// At the screen's shape, within 360 by 780 pixels, and 80 KiB at most
    /// (a bigger one isn't sent).
    pub jpeg: Option<Vec<u8>>,
    /// Without a picture: `"live"` (a live wallpaper), `"access"` (needs All
    /// files access, or the photos permission before Android 13), `"store"`
    /// (this build can't read it) or `"none"`. Empty with a picture.
    pub why: String,
}

// The picture's bytes stay out of logs: only whether there is one and its size.
impl std::fmt::Debug for PhoneWallpaper {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PhoneWallpaper")
            .field("jpeg_len", &self.jpeg.as_ref().map(Vec::len))
            .field("why", &self.why)
            .finish()
    }
}

/// A photo or screenshot that just appeared on this phone
/// (docs/protocol/photos.md).
#[derive(Clone, PartialEq, Eq, uniffi::Record)]
pub struct Photo {
    /// This app's ID for it (a PC asks for it by this ID).
    pub id: String,
    pub name: String,
    pub size: u64,
    /// When it was taken, in Unix seconds.
    pub taken: i64,
    pub screenshot: bool,
    /// A JPEG preview of at most 96 KB, at most 512 pixels a side.
    pub thumb: Vec<u8>,
}

/// Never prints the name or picture (protocol v0 §11).
impl std::fmt::Debug for Photo {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Photo").field("id", &self.id).finish_non_exhaustive()
    }
}

/// An album (folder) in this phone's gallery (docs/protocol/photos.md).
#[derive(Clone, PartialEq, Eq, uniffi::Record)]
pub struct PhotoAlbum {
    pub id: String,
    pub name: String,
    pub count: u32,
    /// Newest item's ID in the album, for its cover thumbnail.
    pub cover: Option<String>,
}

/// A photo or video in this phone's gallery (docs/protocol/photos.md).
#[derive(Clone, PartialEq, Eq, uniffi::Record)]
pub struct PhotoItem {
    pub id: String,
    pub name: String,
    /// Unix milliseconds.
    pub date: i64,
    pub size: u64,
    pub width: u32,
    pub height: u32,
    /// Video duration in milliseconds; `None` for still photos.
    pub duration: Option<u32>,
    pub album: Option<String>,
    /// Unix milliseconds; for a phone that can't always tell the size, so that
    /// an edited photo is backed up again.
    #[uniffi(default = None)]
    pub edited: Option<i64>,
    /// A Live Photo, whose video `open_live_video` gives.
    #[uniffi(default = false)]
    pub live: bool,
}

/// What a PC's backup of this phone's photos is doing (docs/protocol/photos.md).
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum PhotoBackupStep {
    /// Turned off on the PC.
    Off,
    /// It starts, or goes on, as soon as it can.
    Waiting,
    /// Held back until this phone is near: the PC syncs on Wi-Fi only.
    Wifi,
    Looking,
    Copying,
    /// Everything it can copy now is copied.
    Done,
    /// This phone doesn't let the PC have its photos.
    Denied,
    /// The drive of the backup's folder is full.
    Full,
    /// The backup's folder can't be written.
    Folder,
    /// It stopped for another reason, and tries again by itself.
    Failed,
    /// Something a newer PC says.
    Unknown,
}

/// How a PC's backup of this phone's photos is going.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct PhotoBackup {
    pub step: PhotoBackupStep,
    /// Whether videos are backed up too.
    pub videos: bool,
    /// While copying: items still to copy, the one under way among them.
    pub left: u32,
    /// Items backed up so far.
    pub copied: u32,
    /// Items that couldn't be copied and are tried again later.
    pub held: u32,
    /// When everything there was had last been copied, Unix seconds.
    pub finished: Option<i64>,
}

/// A JPEG thumbnail for a gallery item (docs/protocol/photos.md).
#[derive(Clone, PartialEq, Eq, uniffi::Record)]
pub struct PhotoThumb {
    pub id: String,
    /// JPEG of at most 32 KiB, ~256 px on the longer side.
    pub data: Vec<u8>,
}
