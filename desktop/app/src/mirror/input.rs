// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::*;

/// `perm.ask` target sent by "Notify phone" so Android posts a high-priority
/// notification that opens Settings > System & power (`PermissionAsks.kt`).
pub(super) const CONTROL_ASK_WHAT: &str = "power";
/// "Notify phone" also runs on every click and wheel tick over a picture the
/// phone won't let us control, so the phone is asked at most this often.
pub(super) const CONTROL_ASK_EVERY: Duration = Duration::from_secs(30);
/// When each phone was last asked to turn on control (#1312).
static LAST_CONTROL_ASK: Mutex<Option<HashMap<DeviceId, Instant>>> = Mutex::new(None);

/// Whether `device` may be asked again now, noting the ask if so.
pub(super) fn control_ask_due(device: DeviceId, now: Instant) -> bool {
    let mut last = LAST_CONTROL_ASK.lock().unwrap_or_else(|e| e.into_inner());
    let map = last.get_or_insert_with(HashMap::new);
    if map.get(&device).is_some_and(|at| now.duration_since(*at) < CONTROL_ASK_EVERY) {
        return false;
    }
    map.insert(device, now);
    true
}

/// Phone currently receiving PC keyboard input without screen mirroring.
pub fn keyboard_device() -> Option<DeviceId> {
    state(|s| s.keyboard_device)
}

/// Starts or stops remote keyboard typing on `device` without screen mirroring.
pub fn set_remote_keyboard(device: Option<DeviceId>) {
    let prev = state(|s| {
        let prev = s.keyboard_device;
        s.keyboard_device = device;
        prev
    });
    if prev == device {
        return;
    }
    if let Some(old) = prev {
        input(Window::screen(old), nectarlink_core::MirrorInput::Key { key: "keyboard_off".into() });
    }
    if let Some(new) = device {
        TAKES_KEYS.store(true, Ordering::Relaxed);
        input(Window::screen(new), nectarlink_core::MirrorInput::Key { key: "keyboard_on".into() });
    }
    core_host::host().hub.changed(Changes::MIRROR);
}

/// Whether the phone this PC types on took its keys when it last said what it can do.
static TAKES_KEYS: AtomicBool = AtomicBool::new(true);

/// Says again that this PC types on the phone, when `event` means the phone may
/// not know it any more ([`must_say_again`]).
pub(super) fn keyboard_again(event: &NodeEvent) {
    let news = |device: &DeviceId| core_host::link_is_news(device);
    if let Some(device) = keyboard_device()
        && must_say_again(device, &TAKES_KEYS, event, news)
    {
        input(Window::screen(device), nectarlink_core::MirrorInput::Key { key: "keyboard_on".into() });
    }
}

/// Whether the phone `typing` has to hear again that this PC types on it: it's
/// connected through a new session, as its app may have restarted and forgotten,
/// or only now takes keys, after such a restart, and dropped the first word of it.
pub(super) fn must_say_again(
    typing: DeviceId,
    took_keys: &AtomicBool,
    event: &NodeEvent,
    news: impl Fn(&DeviceId) -> bool,
) -> bool {
    match event {
        NodeEvent::LinkChanged { device, link: LinkState::Online { .. } } => {
            *device == typing && news(device)
        }
        NodeEvent::Capabilities(matrix) if matrix.device == typing => {
            let takes = matrix.state("mirroring.control") == Some(nectarlink_core::FeatureState::Available);
            !took_keys.swap(takes, Ordering::Relaxed) && takes
        }
        _ => false,
    }
}

/// Toggles remote keyboard typing on `device` without screen mirroring.
pub fn toggle_remote_keyboard(device: DeviceId) {
    if keyboard_device() == Some(device) {
        set_remote_keyboard(None);
    } else {
        set_remote_keyboard(Some(device));
    }
}

/// Sends a special key (`"enter"`, `"backspace"`, `"delete"`, `"left"`, `"right"`, `"up"`, `"down"`, `"tab"`, `"back"`, `"home"`)
/// to `device` while remote keyboard mode is active.
pub fn keyboard_press(device: DeviceId, key_name: String) {
    if keyboard_device() == Some(device) {
        input(Window::screen(device), nectarlink_core::MirrorInput::Key { key: key_name });
    }
}

/// Sends typed text to `device` while remote keyboard mode is active, splitting into protocol-sized chunks.
pub fn keyboard_text(device: DeviceId, text: String) {
    if keyboard_device() != Some(device) || text.is_empty() {
        return;
    }
    let window = Window::screen(device);
    let mut piece = String::new();
    for c in text.chars() {
        if piece.len() + c.len_utf8() > nectarlink_core::MIRROR_MAX_TEXT_BYTES {
            input(window, nectarlink_core::MirrorInput::Text { text: std::mem::take(&mut piece) });
        }
        piece.push(c);
    }
    if !piece.is_empty() {
        input(window, nectarlink_core::MirrorInput::Text { text: piece });
    }
}

/// Pastes the PC's current clipboard text onto `device` while remote keyboard mode is active.
pub fn keyboard_paste(device: DeviceId) {
    if keyboard_device() != Some(device) {
        return;
    }
    if let crate::platform::clipboard::Clip::Text { text, .. } = crate::platform::clipboard::read_for_paste()
    {
        keyboard_text(device, text);
    }
}

/// The PC's mouse, keyboard, and gamepad on a mirrored screen or app window,
/// sent in order: accented text waits a moment in the queue for what comes
/// with it ([`typed`]). A HarmonyOS phone set up for HDC gets it that way (#541).
pub fn input(window: Window, input: nectarlink_core::MirrorInput) {
    if crate::hdc::controls(&window) {
        crate::hdc::input(window, input);
        return;
    }
    static QUEUE: std::sync::OnceLock<
        tokio::sync::mpsc::UnboundedSender<(Window, nectarlink_core::MirrorInput)>,
    > = std::sync::OnceLock::new();
    let queue = QUEUE.get_or_init(|| {
        let (queue, mut inputs) =
            tokio::sync::mpsc::unbounded_channel::<(Window, nectarlink_core::MirrorInput)>();
        core_host::spawn(async move {
            let mut typed = typed::Typed::default();
            loop {
                let next = match typed.due() {
                    Some(due) => tokio::time::timeout_at(due.into(), inputs.recv()).await.ok(),
                    None => Some(inputs.recv().await),
                };
                let ready = match next {
                    Some(Some((window, input))) => typed.take(window, input, Instant::now()),
                    Some(None) => return,
                    None => typed.flush(Instant::now()).into_iter().collect(),
                };
                for (window, input) in ready {
                    if let Some(node) = core_host::node()
                        && let Err(e) = node.mirror_input(window.device, window.session, input).await
                    {
                        tracing::debug!(error = %e, "input didn't reach the phone");
                    }
                }
            }
        });
        queue
    });
    let _ = queue.send((window, input));
}

/// The mirror window in front of everything else, if one is: this PC's
/// controller is for that one, and for a game or another app otherwise.
static IN_FRONT: Mutex<Option<Window>> = Mutex::new(None);
/// The window in front changed, or a window shows a picture now.
static PAD_TARGET_CHANGED: tokio::sync::Notify = tokio::sync::Notify::const_new();

/// `window` came to the front, or isn't there any more.
pub fn set_in_front(window: Window, in_front: bool) {
    {
        let mut current = IN_FRONT.lock().unwrap_or_else(|e| e.into_inner());
        if in_front {
            *current = Some(window);
        } else if *current == Some(window) {
            *current = None;
        }
    }
    PAD_TARGET_CHANGED.notify_one();
}

/// The window the controller drives: the one in front, while it shows a picture.
fn pad_target() -> Option<Window> {
    let window = *IN_FRONT.lock().unwrap_or_else(|e| e.into_inner());
    window.filter(|w| matches!(phase(w), Some(Phase::Showing)))
}

pub(super) fn dropped_paths(urls: &QStringList) -> Vec<PathBuf> {
    QList::<QString>::from(urls)
        .iter()
        .filter_map(|url| QUrl::from(url).to_local_file())
        .map(|path| PathBuf::from(String::from(&path)))
        .filter(|path| path.is_absolute() && (path.is_file() || path.is_dir()))
        .collect()
}

/// The Android apps (.apk files) among dropped or picked files, which a
/// phone offers to install (#442, #762); anything else is left out.
pub fn apk_paths(urls: &QStringList) -> Vec<PathBuf> {
    dropped_paths(urls)
        .into_iter()
        .filter(|path| path.is_file() && path.extension().is_some_and(|e| e.eq_ignore_ascii_case("apk")))
        .collect()
}

/// Sends files to the phone shown in the window that received the drop.
pub fn drop_files(window: Window, urls: &QStringList) -> bool {
    let paths = dropped_paths(urls);
    if paths.is_empty() || !matches!(phase(&window), Some(Phase::Showing)) {
        return false;
    }
    let online = core_host::host()
        .hub
        .read(|s| s.device(&window.device).is_some_and(|d| matches!(d.link, LinkState::Online { .. })));
    if !online {
        return false;
    }
    let notice = if paths.len() == 1 {
        let name = paths[0].file_name().and_then(|n| n.to_str()).unwrap_or("file");
        tr!("Mirror", "Sending %1…", name)
    } else {
        tr!("Mirror", "Sending %1 files…", paths.len())
    };
    set_notice(window, notice);
    crate::transfers::send(window.device, paths);
    true
}

/// Whether the phone said its system won't take this PC's taps and keys
/// (`input.assist_blocked`, HarmonyOS 5 and later, #541), or is an iPhone,
/// which takes none, from the state of its `mirroring.control`. Its whole-screen window then shows it view-only,
/// says why, and never asks the phone to turn control on.
pub fn input_blocked(control: Option<nectarlink_core::FeatureState>) -> bool {
    matches!(
        control,
        Some(nectarlink_core::FeatureState::Unsupported {
            reason: nectarlink_core::features::UnsupportedReason::HarmonyOs
                | nectarlink_core::features::UnsupportedReason::NotOnIphone
        })
    )
}

/// [`input_blocked`] for a paired phone, as this PC last heard from it.
pub(crate) fn phone_input_blocked(device: &DeviceId) -> bool {
    core_host::host()
        .hub
        .read(|s| input_blocked(s.matrices.get(device).and_then(|m| m.state("mirroring.control"))))
}

/// Requests remote input control from the phone for `key` and shows a guidance banner.
pub fn request_control(key: &str) {
    let Some(window) = Window::parse(key) else { return };
    // The phone can't turn control on (#541): no notice that says it can, and
    // no touch to wake a prompt it never shows.
    if window.session == MIRROR_SCREEN && phone_input_blocked(&window.device) {
        return;
    }
    set_notice_for(
        window,
        tr!("Mirror", "On your phone, turn on Assist in NectarLink's settings"),
        CONTROL_NOTICE_DURATION,
    );
    // Ask through `perm.ask` so Android posts a high-priority notification
    // opening Settings > System & power (#1312); keep the wake touch below
    // for older Android builds and phones with notifications muted.
    if let Some(node) = core_host::node().filter(|_| control_ask_due(window.device, Instant::now())) {
        let device = window.device;
        core_host::spawn(async move {
            if let Err(e) = node.ask_peer(device, CONTROL_ASK_WHAT).await {
                tracing::debug!(peer = %device.short(), error = %e, "perm.ask for control skipped");
            }
        });
    }
    input(
        window,
        nectarlink_core::MirrorInput::Touch {
            action: nectarlink_core::TouchAction::Up,
            x: 0.5,
            y: 0.5,
            pointer: 0,
        },
    );
}

/// Notifies PC-to-phone cursor/keyboard Flow when the mouse enters `key`.
pub fn enter_window(key: &str) {
    if let Some(win) = Window::parse(key) {
        crate::input_share::enter_remote(win.device);
    }
}

/// Notifies PC-to-phone cursor/keyboard Flow when the mouse leaves a mirror window.
pub fn leave_window() {
    let _ = crate::input_share::leave_remote();
}

/// Records text that arrived from a remote device so focus/hover sync never echoes it back.
#[allow(dead_code)]
pub fn note_remote_clipboard(text: &str) {
    let normalized = text.replace("\r\n", "\n");
    state(|s| {
        s.last_focus_clip = Some(normalized);
    });
}

/// Synchronizes the clipboard from PC to `device` only if the clipboard contains new text.
pub fn sync_clipboard_for_device(device: DeviceId) {
    let Some(node) = core_host::node() else { return };
    let can_send = core_host::host().hub.read(|s| {
        s.matrices.get(&device).and_then(|m| m.state("clipboard.pc_to_phone"))
            == Some(nectarlink_core::FeatureState::Available)
    });
    if !can_send {
        return;
    }

    // A History only app's copy still goes, kept out of history (#1279).
    #[cfg(not(target_os = "macos"))]
    let (clip, no_history) = crate::platform::clipboard::read_for_sync();
    // Only text goes from here, and the Mac can read it without a picture.
    #[cfg(target_os = "macos")]
    let (clip, no_history) = (crate::platform::clipboard::read(), false);
    if let crate::platform::clipboard::Clip::Text { text, html, rtf } = clip
        && !text.is_empty()
    {
        let normalized = text.replace("\r\n", "\n");
        let changed = state(|s| {
            if s.last_focus_clip.as_deref() == Some(normalized.as_str()) {
                false
            } else {
                s.last_focus_clip = Some(normalized);
                true
            }
        });
        if changed {
            core_host::spawn(async move {
                let _ =
                    node.send_clipboard_rich_with_options(device, text, html, rtf, false, no_history).await;
            });
        }
    }
}

/// Sends the PC's clipboard to the phone when `window` gains focus, if
/// "Clipboard follows control" is on.
pub fn sync_clipboard_on_focus(window: Window) {
    if crate::settings::flow_follow_clipboard() {
        sync_clipboard_for_device(window.device);
    }
}

/// Standard XInput / Xbox left thumbstick deadzone.
#[allow(dead_code)]
pub const LEFT_THUMB_DEADZONE: i16 = 7849;
/// Standard XInput / Xbox right thumbstick deadzone.
#[allow(dead_code)]
pub const RIGHT_THUMB_DEADZONE: i16 = 8689;
/// Standard XInput / Xbox trigger threshold.
#[allow(dead_code)]
pub const TRIGGER_THRESHOLD: u8 = 30;

/// Normalized controller snapshot forwarded via [`nectarlink_core::MirrorInput::Gamepad`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct GamepadState {
    pub buttons: u16,
    pub lx: i16,
    pub ly: i16,
    pub rx: i16,
    pub ry: i16,
    pub lt: u8,
    pub rt: u8,
}

impl GamepadState {
    /// Converts this controller snapshot into a [`nectarlink_core::MirrorInput::Gamepad`] message.
    pub fn to_mirror_input(self) -> nectarlink_core::MirrorInput {
        nectarlink_core::MirrorInput::Gamepad {
            buttons: self.buttons,
            lx: self.lx,
            ly: self.ly,
            rx: self.rx,
            ry: self.ry,
            lt: self.lt,
            rt: self.rt,
        }
    }
}

#[allow(dead_code)]
fn deadzone_axis(val: i16, deadzone: i16) -> i16 {
    if val.saturating_abs() <= deadzone { 0 } else { val }
}

/// Applies stick deadzones and trigger thresholds so idle controller noise does
/// not generate redundant [`nectarlink_core::MirrorInput::Gamepad`] frames.
#[allow(dead_code)]
pub fn normalize_gamepad_state(raw: GamepadState) -> GamepadState {
    GamepadState {
        buttons: raw.buttons,
        lx: deadzone_axis(raw.lx, LEFT_THUMB_DEADZONE),
        ly: deadzone_axis(raw.ly, LEFT_THUMB_DEADZONE),
        rx: deadzone_axis(raw.rx, RIGHT_THUMB_DEADZONE),
        ry: deadzone_axis(raw.ry, RIGHT_THUMB_DEADZONE),
        lt: if raw.lt <= TRIGGER_THRESHOLD { 0 } else { raw.lt },
        rt: if raw.rt <= TRIGGER_THRESHOLD { 0 } else { raw.rt },
    }
}

#[cfg(windows)]
#[allow(unsafe_code)]
fn poll_xinput_gamepad() -> Option<GamepadState> {
    use windows::Win32::UI::Input::XboxController::{XINPUT_STATE, XInputGetState};
    // The slot the controller was in last: asking an empty one is slow.
    static SLOT: AtomicU32 = AtomicU32::new(0);
    let last = SLOT.load(Ordering::Relaxed);
    for user_index in (0..4u32).map(|n| (last + n) % 4) {
        let mut xstate = XINPUT_STATE::default();
        // SAFETY: xstate is a valid stack-allocated XINPUT_STATE for slot 0..3.
        if unsafe { XInputGetState(user_index, &mut xstate) } == 0 {
            SLOT.store(user_index, Ordering::Relaxed);
            let gp = xstate.Gamepad;
            return Some(normalize_gamepad_state(GamepadState {
                buttons: gp.wButtons.0,
                lx: gp.sThumbLX,
                ly: gp.sThumbLY,
                rx: gp.sThumbRX,
                ry: gp.sThumbRY,
                lt: gp.bLeftTrigger,
                rt: gp.bRightTrigger,
            }));
        }
    }
    None
}

#[cfg(windows)]
fn poll_winrt_gamepad() -> Option<GamepadState> {
    use windows::Gaming::Input::{Gamepad, GamepadButtons};
    let gamepads = Gamepad::Gamepads().ok()?;
    if gamepads.Size().ok()? == 0 {
        return None;
    }
    let pad = gamepads.GetAt(0).ok()?;
    let reading = pad.GetCurrentReading().ok()?;
    let b = reading.Buttons;
    let mut buttons = 0u16;
    if (b & GamepadButtons::DPadUp) != GamepadButtons::None {
        buttons |= 0x0001;
    }
    if (b & GamepadButtons::DPadDown) != GamepadButtons::None {
        buttons |= 0x0002;
    }
    if (b & GamepadButtons::DPadLeft) != GamepadButtons::None {
        buttons |= 0x0004;
    }
    if (b & GamepadButtons::DPadRight) != GamepadButtons::None {
        buttons |= 0x0008;
    }
    if (b & GamepadButtons::Menu) != GamepadButtons::None {
        buttons |= 0x0010;
    }
    if (b & GamepadButtons::View) != GamepadButtons::None {
        buttons |= 0x0020;
    }
    if (b & GamepadButtons::LeftThumbstick) != GamepadButtons::None {
        buttons |= 0x0040;
    }
    if (b & GamepadButtons::RightThumbstick) != GamepadButtons::None {
        buttons |= 0x0080;
    }
    if (b & GamepadButtons::LeftShoulder) != GamepadButtons::None {
        buttons |= 0x0100;
    }
    if (b & GamepadButtons::RightShoulder) != GamepadButtons::None {
        buttons |= 0x0200;
    }
    if (b & GamepadButtons::A) != GamepadButtons::None {
        buttons |= 0x1000;
    }
    if (b & GamepadButtons::B) != GamepadButtons::None {
        buttons |= 0x2000;
    }
    if (b & GamepadButtons::X) != GamepadButtons::None {
        buttons |= 0x4000;
    }
    if (b & GamepadButtons::Y) != GamepadButtons::None {
        buttons |= 0x8000;
    }
    let scale_axis = |v: f64| -> i16 { (v.clamp(-1.0, 1.0) * f64::from(i16::MAX)).round() as i16 };
    let scale_trigger = |v: f64| -> u8 { (v.clamp(0.0, 1.0) * 255.0).round() as u8 };
    Some(normalize_gamepad_state(GamepadState {
        buttons,
        lx: scale_axis(reading.LeftThumbstickX),
        ly: scale_axis(reading.LeftThumbstickY),
        rx: scale_axis(reading.RightThumbstickX),
        ry: scale_axis(reading.RightThumbstickY),
        lt: scale_trigger(reading.LeftTrigger),
        rt: scale_trigger(reading.RightTrigger),
    }))
}

#[cfg(windows)]
fn poll_gamepad() -> Option<GamepadState> {
    poll_xinput_gamepad().or_else(poll_winrt_gamepad)
}

#[cfg(target_os = "linux")]
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub(super) struct JsEvent {
    pub(super) time: u32,
    pub(super) value: i16,
    pub(super) type_: u8,
    pub(super) number: u8,
}

#[cfg(target_os = "linux")]
pub(super) fn apply_js_event(state: &mut GamepadState, ev: JsEvent) {
    let kind = ev.type_ & !0x80; // Mask out JS_EVENT_INIT (0x80).
    match kind {
        0x01 => {
            // JS_EVENT_BUTTON
            let mask: u16 = match ev.number {
                0 => 0x1000,  // A
                1 => 0x2000,  // B
                2 => 0x4000,  // X
                3 => 0x8000,  // Y
                4 => 0x0100,  // LB
                5 => 0x0200,  // RB
                6 => 0x0020,  // View / Back
                7 => 0x0010,  // Menu / Start
                9 => 0x0040,  // LThumb
                10 => 0x0080, // RThumb
                12 => 0x0001, // DPad Up
                13 => 0x0002, // DPad Down
                14 => 0x0004, // DPad Left
                15 => 0x0008, // DPad Right
                _ => 0,
            };
            if mask != 0 {
                if ev.value != 0 {
                    state.buttons |= mask;
                } else {
                    state.buttons &= !mask;
                }
            }
        }
        0x02 => {
            // JS_EVENT_AXIS
            match ev.number {
                0 => state.lx = ev.value,
                1 => state.ly = ev.value.saturating_neg(),
                2 => {
                    state.lt = ((i32::from(ev.value) + 32768) * 255 / 65535).clamp(0, 255) as u8;
                }
                3 => state.rx = ev.value,
                4 => state.ry = ev.value.saturating_neg(),
                5 => {
                    state.rt = ((i32::from(ev.value) + 32768) * 255 / 65535).clamp(0, 255) as u8;
                }
                6 => {
                    state.buttons &= !(0x0004 | 0x0008);
                    if ev.value < 0 {
                        state.buttons |= 0x0004; // DPad Left
                    } else if ev.value > 0 {
                        state.buttons |= 0x0008; // DPad Right
                    }
                }
                7 => {
                    state.buttons &= !(0x0001 | 0x0002);
                    if ev.value < 0 {
                        state.buttons |= 0x0001; // DPad Up
                    } else if ev.value > 0 {
                        state.buttons |= 0x0002; // DPad Down
                    }
                }
                _ => {}
            }
        }
        _ => {}
    }
}

/// Whether `/dev/input/js{n}` is a game controller: one with the gamepad
/// buttons (`BTN_GAMEPAD`), unlike a sensor or a flight stick.
#[cfg(target_os = "linux")]
fn is_gamepad(n: usize) -> bool {
    std::fs::read_to_string(format!("/sys/class/input/js{n}/device/capabilities/key"))
        .is_ok_and(|caps| has_key(&caps, BTN_GAMEPAD, usize::BITS))
}

/// The first gamepad button (`BTN_SOUTH`).
#[cfg(any(target_os = "linux", test))]
pub(super) const BTN_GAMEPAD: u32 = 0x130;

/// Whether a sysfs key bitmap (hex words, most significant first, each
/// `word_bits` wide) has `code` set.
#[cfg(any(target_os = "linux", test))]
pub(super) fn has_key(caps: &str, code: u32, word_bits: u32) -> bool {
    let words: Vec<&str> = caps.split_whitespace().collect();
    let index = (code / word_bits) as usize;
    let Some(word) = words.len().checked_sub(index + 1).and_then(|i| words.get(i)) else { return false };
    u64::from_str_radix(word, 16).is_ok_and(|w| w >> (code % word_bits) & 1 == 1)
}

#[cfg(target_os = "linux")]
pub(super) struct LinuxGamepadPoller {
    fd: std::ffi::c_int,
    pub(super) state: GamepadState,
}

#[cfg(target_os = "linux")]
impl Default for LinuxGamepadPoller {
    fn default() -> Self {
        Self { fd: -1, state: GamepadState::default() }
    }
}

#[cfg(target_os = "linux")]
#[allow(unsafe_code)]
fn poll_gamepad() -> Option<GamepadState> {
    static POLLER: Mutex<LinuxGamepadPoller> = Mutex::new(LinuxGamepadPoller {
        fd: -1,
        state: GamepadState { buttons: 0, lx: 0, ly: 0, rx: 0, ry: 0, lt: 0, rt: 0 },
    });
    let mut poller = POLLER.lock().unwrap_or_else(|e| e.into_inner());
    if poller.fd < 0 {
        let paths = [c"/dev/input/js0", c"/dev/input/js1", c"/dev/input/js2", c"/dev/input/js3"];
        for (n, path) in paths.into_iter().enumerate() {
            // Not every joystick device is a controller: a laptop's accelerometer
            // is one too, and its tilt read as a held stick scrolled the phone (#332).
            if !is_gamepad(n) {
                continue;
            }
            let fd = unsafe { libc::open(path.as_ptr(), libc::O_RDONLY | libc::O_NONBLOCK) };
            if fd >= 0 {
                poller.fd = fd;
                poller.state = GamepadState::default();
                break;
            }
        }
    }
    if poller.fd < 0 {
        return None;
    }

    loop {
        let mut ev = JsEvent { time: 0, value: 0, type_: 0, number: 0 };
        let n = unsafe {
            libc::read(poller.fd, (&mut ev as *mut JsEvent).cast(), std::mem::size_of::<JsEvent>())
        };
        if n == std::mem::size_of::<JsEvent>() as isize {
            apply_js_event(&mut poller.state, ev);
        } else if n < 0 {
            let err = std::io::Error::last_os_error().raw_os_error().unwrap_or(0);
            if err == libc::EAGAIN || err == libc::EWOULDBLOCK {
                break;
            }
            unsafe {
                libc::close(poller.fd);
            }
            poller.fd = -1;
            poller.state = GamepadState::default();
            return None;
        } else {
            unsafe {
                libc::close(poller.fd);
            }
            poller.fd = -1;
            poller.state = GamepadState::default();
            return None;
        }
    }

    Some(normalize_gamepad_state(poller.state))
}

#[cfg(not(any(windows, target_os = "linux")))]
fn poll_gamepad() -> Option<GamepadState> {
    None
}

/// Which window has the controller, and what it was last told.
#[derive(Debug, Default)]
pub(super) struct PadLine {
    window: Option<Window>,
    state: GamepadState,
}

impl PadLine {
    /// The controller is `state` now and `target` the window it's for: what
    /// to tell which window. One that loses the controller hears that
    /// everything was let go, or a held stick would go on there.
    pub(super) fn step(
        &mut self,
        target: Option<Window>,
        state: GamepadState,
    ) -> Vec<(Window, GamepadState)> {
        let mut tell = Vec::new();
        if target != self.window {
            if let Some(old) = self.window
                && self.state != GamepadState::default()
            {
                tell.push((old, GamepadState::default()));
            }
            *self = PadLine { window: target, state: GamepadState::default() };
        }
        if let Some(window) = target
            && state != self.state
        {
            self.state = state;
            tell.push((window, state));
        }
        tell
    }
}

/// How often a controller is looked for while there's none. Asking for one
/// that isn't there is slow, so not on the threads everything else shares.
const LOOK_FOR_PAD_EVERY: Duration = Duration::from_secs(3);

/// Sends this PC's controller to the mirror window in front from now on; asleep
/// while there's none. Called whenever a window starts showing its picture.
pub(super) fn ensure_gamepad_loop() {
    static RUNNING: AtomicBool = AtomicBool::new(false);
    PAD_TARGET_CHANGED.notify_one();
    if RUNNING.swap(true, Ordering::AcqRel) {
        return;
    }
    core_host::spawn(async move {
        let mut line = PadLine::default();
        let mut connected = false;
        loop {
            let target = pad_target();
            let current = if target.is_none() {
                None
            } else if connected {
                poll_gamepad()
            } else {
                tokio::task::spawn_blocking(poll_gamepad).await.ok().flatten()
            };
            connected = current.is_some();
            for (window, state) in line.step(target, current.unwrap_or_default()) {
                input(window, state.to_mirror_input());
            }
            match (target, connected) {
                (None, _) => PAD_TARGET_CHANGED.notified().await,
                (Some(_), true) => tokio::time::sleep(Duration::from_millis(16)).await,
                (Some(_), false) => {
                    let _ = tokio::time::timeout(LOOK_FOR_PAD_EVERY, PAD_TARGET_CHANGED.notified()).await;
                }
            }
        }
    });
}
