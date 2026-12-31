// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::*;

// ---- Wayland `org.freedesktop.portal.RemoteDesktop` backend ----
pub(crate) struct RemoteDesktopPortal {
    conn: crate::platform::dbus::Connection,
    session_path: zbus::OwnedObjectPath,
    stream: Option<(u32, i32, i32)>,
    // Independent of the standalone pointer; None also prevents late input after a switch.
    screencast_pointer: Mutex<Option<InputState>>,
}

impl RemoteDesktopPortal {
    pub(crate) fn for_screencast(
        conn: crate::platform::dbus::Connection,
        session_path: zbus::OwnedObjectPath,
        stream: Option<(u32, (u32, u32))>,
    ) -> Self {
        // ScreenCast dimensions come from positive i32 values.
        let stream = stream.map(|(node_id, (width, height))| (node_id, width as i32, height as i32));
        Self {
            conn,
            session_path,
            stream,
            screencast_pointer: Mutex::new(stream.map(|_| InputState::default())),
        }
    }

    fn connect(declined: &mut bool) -> Option<Self> {
        let conn = crate::platform::session_bus_within(std::time::Duration::from_secs(5)).ok()?;
        if !super::dbus_name_has_owner(&conn, "org.freedesktop.portal.Desktop") {
            return None;
        }
        let mut iter = super::portal_responses(&conn)?;

        let pid = std::process::id();
        let session_token = format!("nectarlink_rd_sess_{pid}");
        let create_token = format!("nectarlink_rd_create_{pid}");

        let mut create_opts: HashMap<&str, zbus::Variant<'_>> = HashMap::new();
        create_opts.insert("handle_token", zbus::Variant::from(create_token));
        create_opts.insert("session_handle_token", zbus::Variant::from(session_token));

        let create_reply = conn
            .call_method(
                Some("org.freedesktop.portal.Desktop"),
                "/org/freedesktop/portal/desktop",
                Some("org.freedesktop.portal.RemoteDesktop"),
                "CreateSession",
                &(&create_opts,),
            )
            .ok()?;
        let mut response = |reply: &zbus::Message| {
            let (code, results) = super::portal_response(&conn, &mut iter, reply)?;
            *declined = code == 1;
            (code == 0).then_some(results)
        };
        let create_results = response(&create_reply)?;
        let session_str =
            create_results.get("session_handle").and_then(|v| <&str>::try_from(v).ok())?.to_owned();
        let session_path = zbus::OwnedObjectPath::try_from(session_str).ok()?;

        // SelectDevices: types = 3 (1 = KEYBOARD | 2 = POINTER).
        let select_token = format!("nectarlink_rd_select_{pid}");
        let mut select_opts: HashMap<&str, zbus::Variant<'_>> = HashMap::new();
        select_opts.insert("handle_token", zbus::Variant::from(select_token));
        select_opts.insert("types", zbus::Variant::U32(3));
        // Keep the user's answer until it's taken back: not asked at every start.
        select_opts.insert("persist_mode", zbus::Variant::U32(2));
        let token_file = crate::core_host::try_data_dir().map(|dir| dir.join("remote-input-token"));
        let token = token_file.as_deref().and_then(super::screen_portal::read_restore_token);
        if let Some(token) = &token {
            select_opts.insert("restore_token", zbus::Variant::from(token.as_str()));
        }

        let select_reply = conn
            .call_method(
                Some("org.freedesktop.portal.Desktop"),
                "/org/freedesktop/portal/desktop",
                Some("org.freedesktop.portal.RemoteDesktop"),
                "SelectDevices",
                &(&session_path, &select_opts),
            )
            .ok()?;
        response(&select_reply)?;

        // Start session.
        let start_token = format!("nectarlink_rd_start_{pid}");
        let mut start_opts: HashMap<&str, zbus::Variant<'_>> = HashMap::new();
        start_opts.insert("handle_token", zbus::Variant::from(start_token));

        let start_reply = conn
            .call_method(
                Some("org.freedesktop.portal.Desktop"),
                "/org/freedesktop/portal/desktop",
                Some("org.freedesktop.portal.RemoteDesktop"),
                "Start",
                &(&session_path, "", &start_opts),
            )
            .ok()?;
        let started = response(&start_reply)?;
        if let (Some(file), Some(Ok(token))) =
            (&token_file, started.get("restore_token").map(<&str>::try_from))
            && let Err(error) = super::screen_portal::save_restore_token(file, token)
        {
            tracing::debug!(%error, "couldn't keep the answer to controlling this PC");
        }

        Some(Self { conn, session_path, stream: None, screencast_pointer: Mutex::new(None) })
    }

    pub(super) fn move_relative(&self, dx: f64, dy: f64) -> bool {
        let opts: HashMap<&str, zbus::Variant<'_>> = HashMap::new();
        self.conn
            .call_method(
                Some("org.freedesktop.portal.Desktop"),
                "/org/freedesktop/portal/desktop",
                Some("org.freedesktop.portal.RemoteDesktop"),
                "NotifyPointerMotion",
                &(&self.session_path, &opts, dx, dy),
            )
            .is_ok()
    }

    /// Puts the pointer on the shared screen. A session without one has nowhere
    /// to put it: the portal takes a point on one of its streams only.
    pub(super) fn move_absolute(&self, x: f32, y: f32) -> bool {
        let Some((stream, width, height)) = self.stream else { return false };
        let (x, y) = normalized_to_pixels(x, y, width, height);
        let opts: HashMap<&str, zbus::Variant<'_>> = HashMap::new();
        self.conn
            .call_method(
                Some("org.freedesktop.portal.Desktop"),
                "/org/freedesktop/portal/desktop",
                Some("org.freedesktop.portal.RemoteDesktop"),
                "NotifyPointerMotionAbsolute",
                &(&self.session_path, &opts, stream, f64::from(x), f64::from(y)),
            )
            .is_ok()
    }

    /// Keeps motion and the following action on the same portal, without global fallbacks.
    pub(crate) fn screencast_pointer(&self, input: MirrorInput, allowed: impl FnOnce() -> bool + Send) {
        super::non_tokio(|| {
            let mut pointer = self.screencast_pointer.lock().unwrap_or_else(|e| e.into_inner());
            let Some(state) = pointer.as_mut() else { return };
            if !allowed() {
                return;
            }
            let left = i32::from(BTN_LEFT);
            match input {
                // One pointer, as everywhere on this PC (`mirror.touch.multi` isn't offered).
                MirrorInput::Touch { action, x, y, pointer: 0 } => match action {
                    TouchAction::Down if !state.held_left && self.move_absolute(x, y) => {
                        // A failed reply can still mean the down event was sent.
                        state.held_left = true;
                        self.button(left, true);
                    }
                    TouchAction::Move if state.held_left => {
                        self.move_absolute(x, y);
                    }
                    TouchAction::Up if state.held_left => {
                        self.move_absolute(x, y);
                        state.held_left = !self.button(left, false);
                    }
                    _ => {}
                },
                MirrorInput::Scroll { x, y, dx, dy, .. } => {
                    let (nx, ny) = state.accumulate_scroll(dx, dy);
                    if (nx != 0 || ny != 0) && self.move_absolute(x, y) {
                        self.scroll(nx, ny);
                    }
                }
                _ => {}
            }
        });
    }

    /// Another PC's mouse on the shared monitor: the pointer goes there, then
    /// the buttons that changed, then the wheel.
    pub(crate) fn screencast_mouse(
        &self,
        mouse: nectarlink_core::MirrorMouse,
        allowed: impl FnOnce() -> bool + Send,
    ) {
        use nectarlink_core::MirrorMouse;
        super::non_tokio(|| {
            let mut pointer = self.screencast_pointer.lock().unwrap_or_else(|e| e.into_inner());
            let Some(state) = pointer.as_mut() else { return };
            if !allowed() {
                return;
            }
            let placed = self.move_absolute(mouse.x, mouse.y);
            for (held, bit, code) in [
                (&mut state.held_left, MirrorMouse::LEFT, BTN_LEFT),
                (&mut state.held_right, MirrorMouse::RIGHT, BTN_RIGHT),
                (&mut state.held_middle, MirrorMouse::MIDDLE, BTN_MIDDLE),
            ] {
                let down = mouse.buttons & bit != 0;
                if down && !*held && placed {
                    // A failed reply can still mean the down event was sent.
                    *held = true;
                    self.button(i32::from(code), true);
                } else if !down && *held {
                    *held = !self.button(i32::from(code), false);
                }
            }
            let (nx, ny) = state.accumulate_scroll(mouse.dx, mouse.dy);
            if (nx != 0 || ny != 0) && placed {
                self.scroll(nx, ny);
            }
        });
    }

    /// Releases an in-progress touch and any button another PC's mouse holds.
    /// Retiring a capture also disables its pointer binding.
    pub(crate) fn reset_screencast_pointer(&self, retire: bool) -> bool {
        super::non_tokio(|| {
            let mut pointer = self.screencast_pointer.lock().unwrap_or_else(|e| e.into_inner());
            let Some(state) = pointer.as_mut() else { return true };
            let mut released = true;
            for (held, code) in
                [(state.held_left, BTN_LEFT), (state.held_right, BTN_RIGHT), (state.held_middle, BTN_MIDDLE)]
            {
                released &= !held || self.button(i32::from(code), false);
            }
            if retire {
                *pointer = None;
            } else if released {
                *state = InputState::default();
            }
            released
        })
    }

    pub(super) fn button(&self, evdev_btn: i32, down: bool) -> bool {
        let opts: HashMap<&str, zbus::Variant<'_>> = HashMap::new();
        let state: u32 = u32::from(down);
        self.conn
            .call_method(
                Some("org.freedesktop.portal.Desktop"),
                "/org/freedesktop/portal/desktop",
                Some("org.freedesktop.portal.RemoteDesktop"),
                "NotifyPointerButton",
                &(&self.session_path, &opts, evdev_btn, state),
            )
            .is_ok()
    }

    pub(super) fn scroll(&self, nx: i32, ny: i32) -> bool {
        let opts: HashMap<&str, zbus::Variant<'_>> = HashMap::new();
        let mut ok = true;
        if ny != 0 {
            ok &= self
                .conn
                .call_method(
                    Some("org.freedesktop.portal.Desktop"),
                    "/org/freedesktop/portal/desktop",
                    Some("org.freedesktop.portal.RemoteDesktop"),
                    "NotifyPointerAxisDiscrete",
                    &(&self.session_path, &opts, 0u32, ny),
                )
                .is_ok();
        }
        if nx != 0 {
            ok &= self
                .conn
                .call_method(
                    Some("org.freedesktop.portal.Desktop"),
                    "/org/freedesktop/portal/desktop",
                    Some("org.freedesktop.portal.RemoteDesktop"),
                    "NotifyPointerAxisDiscrete",
                    &(&self.session_path, &opts, 1u32, nx),
                )
                .is_ok();
        }
        ok
    }

    pub(super) fn keycode(&self, evdev_key: i32, down: bool) -> bool {
        let opts: HashMap<&str, zbus::Variant<'_>> = HashMap::new();
        let state: u32 = u32::from(down);
        self.conn
            .call_method(
                Some("org.freedesktop.portal.Desktop"),
                "/org/freedesktop/portal/desktop",
                Some("org.freedesktop.portal.RemoteDesktop"),
                "NotifyKeyboardKeycode",
                &(&self.session_path, &opts, evdev_key, state),
            )
            .is_ok()
    }

    pub(super) fn keysym(&self, keysym: i32, down: bool) -> bool {
        let opts: HashMap<&str, zbus::Variant<'_>> = HashMap::new();
        let state: u32 = u32::from(down);
        self.conn
            .call_method(
                Some("org.freedesktop.portal.Desktop"),
                "/org/freedesktop/portal/desktop",
                Some("org.freedesktop.portal.RemoteDesktop"),
                "NotifyKeyboardKeysym",
                &(&self.session_path, &opts, keysym, state),
            )
            .is_ok()
    }
}

#[derive(Clone)]
enum InputPortal {
    Standalone,
    Screencast(Option<Arc<RemoteDesktopPortal>>),
}

thread_local! {
    static INPUT_PORTAL: RefCell<InputPortal> = const { RefCell::new(InputPortal::Standalone) };
}

/// Uses the screen sharing grant for this event without opening a second
/// portal dialog or moving the standalone remote's pointer to another screen.
pub(crate) fn with_screencast_input(portal: Option<Arc<RemoteDesktopPortal>>, f: impl FnOnce()) {
    struct Restore(InputPortal);

    impl Drop for Restore {
        fn drop(&mut self) {
            INPUT_PORTAL.replace(std::mem::replace(&mut self.0, InputPortal::Standalone));
        }
    }

    let _restore = Restore(INPUT_PORTAL.replace(InputPortal::Screencast(portal)));
    f();
}

pub(super) fn with_wayland_portal<F: FnOnce(&RemoteDesktopPortal) -> bool + Send>(f: F) -> bool {
    if !has_wayland_display() {
        return false;
    }
    match INPUT_PORTAL.with(|portal| portal.borrow().clone()) {
        InputPortal::Screencast(portal) => portal.as_deref().is_some_and(|p| super::non_tokio(|| f(p))),
        InputPortal::Standalone => super::non_tokio(|| {
            let portal = match standalone_portal() {
                Standalone::Open(portal) => portal,
                // Its place is in the desktop, which asks the user first: any other way
                // would ask a second time, or reach X11 programs only.
                Standalone::Asking => return true,
                Standalone::Unavailable => return false,
            };
            let done = f(&portal);
            if !done {
                // Its session is gone: another one next time.
                retire(&portal, std::time::Duration::from_secs(5));
            }
            done
        }),
    }
}

/// Puts the pointer on the screen being shared, when its session may control it.
/// The session for a touchpad and keyboard shares no screen, so it isn't asked for.
pub(super) fn place_on_shared_screen(x: f32, y: f32) -> bool {
    match INPUT_PORTAL.with(|portal| portal.borrow().clone()) {
        InputPortal::Screencast(Some(portal)) => super::non_tokio(|| portal.move_absolute(x, y)),
        InputPortal::Screencast(None) | InputPortal::Standalone => false,
    }
}

/// The session for a phone's touchpad and keyboard, while there is one.
static PORTAL: Mutex<Option<Arc<RemoteDesktopPortal>>> = Mutex::new(None);
/// When another session may be asked for.
static RETRY: Mutex<Option<std::time::Instant>> = Mutex::new(None);
/// After the user said no, or stopped it.
const DECLINED_FOR: std::time::Duration = std::time::Duration::from_secs(30 * 60);

/// The session there is now; none is asked for.
pub(super) fn open_portal() -> Option<Arc<RemoteDesktopPortal>> {
    PORTAL.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

/// Lets go of `portal`, if it's still the one in use; no other is asked for
/// before `wait` is over.
fn retire(portal: &Arc<RemoteDesktopPortal>, wait: std::time::Duration) {
    {
        let mut current = PORTAL.lock().unwrap_or_else(|e| e.into_inner());
        if !current.as_ref().is_some_and(|now| Arc::ptr_eq(now, portal)) {
            return;
        }
        *current = None;
    }
    *RETRY.lock().unwrap_or_else(|e| e.into_inner()) = Some(std::time::Instant::now() + wait);
    // Ends the thread that listens for its end, too.
    let _ = portal.conn.clone().close();
}

/// Ends `portal`, which didn't take something: the desktop lets go of what it had down.
pub(super) fn end_session(portal: &Arc<RemoteDesktopPortal>) {
    retire(portal, std::time::Duration::from_secs(5));
}

/// Lets go of `portal` when the desktop closes its session: the user pressed
/// Stop there, or the screen was locked (GNOME), which is no refusal.
fn follow_end(portal: Arc<RemoteDesktopPortal>) {
    let _ = std::thread::Builder::new().name("remote-session".into()).spawn(move || {
        let rule = zbus::MatchRule::builder()
            .msg_type(zbus::message::Type::Signal)
            .interface("org.freedesktop.portal.Session")
            .member("Closed")
            .path(portal.session_path.as_str())
            .build();
        let Ok(ends) = rule.and_then(|rule| portal.conn.matching(rule)) else { return };
        let mut sender = super::super::DbusNameOwner::new("org.freedesktop.portal.Desktop");
        for message in ends {
            let Ok(message) = message else { break };
            if sender.sent(&portal.conn, &message) {
                std::thread::sleep(std::time::Duration::from_secs(1));
                let locked = super::super::session_locked();
                let wait = if locked { std::time::Duration::ZERO } else { DECLINED_FOR };
                tracing::info!(locked, "the desktop ended the phone's input session");
                retire(&portal, wait);
                break;
            }
        }
    });
}

/// The session for a phone's touchpad and keyboard, as an event finds it.
pub(super) enum Standalone {
    Open(Arc<RemoteDesktopPortal>),
    /// The desktop asks the user now. What comes meanwhile is dropped.
    Asking,
    Unavailable,
}

/// How long an event waits for a session. A desktop that kept the user's answer
/// gives one sooner. A question can stay open for a minute, and what the other
/// device sends next would wait behind the event.
const SESSION_WAIT: std::time::Duration = std::time::Duration::from_secs(2);

/// A session is being asked for.
static ASKING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Held by whoever asks for a session.
struct Asker;

impl Asker {
    fn new() -> Option<Self> {
        // Made only by the one who asks: any other would end the asking as it's dropped.
        if ASKING.swap(true, std::sync::atomic::Ordering::AcqRel) { None } else { Some(Self) }
    }
}

impl Drop for Asker {
    fn drop(&mut self) {
        ASKING.store(false, std::sync::atomic::Ordering::Release);
    }
}

pub(super) fn standalone_portal() -> Standalone {
    use std::time::{Duration, Instant};
    if let Some(portal) = open_portal() {
        return Standalone::Open(portal);
    }
    // One question at a time.
    let Some(asker) = Asker::new() else { return Standalone::Asking };
    if RETRY.lock().unwrap_or_else(|e| e.into_inner()).is_some_and(|at| at > Instant::now()) {
        return Standalone::Unavailable;
    }
    // Another event may have opened it since the look above.
    if let Some(portal) = open_portal() {
        return Standalone::Open(portal);
    }
    let (tell, told) = std::sync::mpsc::channel();
    let ask = move || {
        let mut declined = false;
        let portal = RemoteDesktopPortal::connect(&mut declined).map(Arc::new);
        if let Some(portal) = &portal {
            *PORTAL.lock().unwrap_or_else(|e| e.into_inner()) = Some(portal.clone());
            follow_end(portal.clone());
        } else {
            let delay = if declined { DECLINED_FOR } else { Duration::from_secs(60) };
            *RETRY.lock().unwrap_or_else(|e| e.into_inner()) = Some(Instant::now() + delay);
        }
        drop(asker);
        // Nobody listens once the event has gone on without it.
        let _ = tell.send(portal);
    };
    if std::thread::Builder::new().name("remote-ask".into()).spawn(ask).is_err() {
        return Standalone::Unavailable;
    }
    match told.recv_timeout(SESSION_WAIT) {
        Ok(Some(portal)) => Standalone::Open(portal),
        Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
            tracing::info!("the desktop asks whether this PC may be controlled: input waits for the answer");
            Standalone::Asking
        }
        Ok(None) | Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => Standalone::Unavailable,
    }
}

pub(super) fn has_remote_desktop_portal() -> bool {
    portal_offers("org.freedesktop.portal.RemoteDesktop", "AvailableDeviceTypes")
}

/// Whether the desktop's portal has `interface` with anything in `available`, the
/// property that says what it offers. A portal can run without either: on Sway
/// and Hyprland it usually shares the screen but takes no input.
pub(crate) fn portal_offers(interface: &str, available: &str) -> bool {
    super::non_tokio(|| {
        let Ok(conn) = crate::platform::session_bus() else {
            return false;
        };
        if !super::dbus_name_has_owner(&conn, "org.freedesktop.portal.Desktop") {
            return false;
        }
        let Ok(msg) = conn.call_method(
            Some("org.freedesktop.portal.Desktop"),
            "/org/freedesktop/portal/desktop",
            Some("org.freedesktop.DBus.Properties"),
            "Get",
            &(interface, available),
        ) else {
            return false;
        };
        if let Ok(val) = msg.body().deserialize::<zbus::OwnedVariant>()
            && let Ok(types) = u32::try_from(val)
        {
            return types != 0;
        }
        true
    })
}
