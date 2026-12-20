// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;

// ---- Wayland `org.freedesktop.portal.RemoteDesktop` backend ----
pub(crate) struct RemoteDesktopPortal {
    conn: zbus::blocking::Connection,
    session_path: zbus::zvariant::OwnedObjectPath,
    stream: Option<(u32, i32, i32)>,
    // Independent of the standalone pointer; None also prevents late input after a switch.
    screencast_pointer: Mutex<Option<InputState>>,
}

impl RemoteDesktopPortal {
    pub(crate) fn for_screencast(
        conn: zbus::blocking::Connection,
        session_path: zbus::zvariant::OwnedObjectPath,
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
        let conn = zbus::blocking::connection::Builder::session()
            .ok()?
            .method_timeout(std::time::Duration::from_secs(5))
            .build()
            .ok()?;
        if !super::dbus_name_has_owner(&conn, "org.freedesktop.portal.Desktop") {
            return None;
        }
        let mut iter = super::portal_responses(&conn)?;

        let pid = std::process::id();
        let session_token = format!("nectarlink_rd_sess_{pid}");
        let create_token = format!("nectarlink_rd_create_{pid}");

        let mut create_opts: HashMap<&str, zbus::zvariant::Value<'_>> = HashMap::new();
        create_opts.insert("handle_token", zbus::zvariant::Value::from(create_token));
        create_opts.insert("session_handle_token", zbus::zvariant::Value::from(session_token));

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
        let session_path = zbus::zvariant::OwnedObjectPath::try_from(session_str).ok()?;

        // SelectDevices: types = 3 (1 = KEYBOARD | 2 = POINTER).
        let select_token = format!("nectarlink_rd_select_{pid}");
        let mut select_opts: HashMap<&str, zbus::zvariant::Value<'_>> = HashMap::new();
        select_opts.insert("handle_token", zbus::zvariant::Value::from(select_token));
        select_opts.insert("types", zbus::zvariant::Value::U32(3));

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
        let mut start_opts: HashMap<&str, zbus::zvariant::Value<'_>> = HashMap::new();
        start_opts.insert("handle_token", zbus::zvariant::Value::from(start_token));

        let start_reply = conn
            .call_method(
                Some("org.freedesktop.portal.Desktop"),
                "/org/freedesktop/portal/desktop",
                Some("org.freedesktop.portal.RemoteDesktop"),
                "Start",
                &(&session_path, "", &start_opts),
            )
            .ok()?;
        response(&start_reply)?;

        Some(Self { conn, session_path, stream: None, screencast_pointer: Mutex::new(None) })
    }

    pub(super) fn move_relative(&self, dx: f64, dy: f64) -> bool {
        let opts: HashMap<&str, zbus::zvariant::Value<'_>> = HashMap::new();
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

    pub(super) fn move_absolute(&self, x: f32, y: f32, width: i32, height: i32) -> bool {
        let (stream, width, height) = self.stream.unwrap_or((0, width, height));
        let (x, y) = normalized_to_pixels(x, y, width, height);
        let opts: HashMap<&str, zbus::zvariant::Value<'_>> = HashMap::new();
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
            let (Some(state), Some((_, width, height))) = (pointer.as_mut(), self.stream) else { return };
            if !allowed() {
                return;
            }
            let left = i32::from(BTN_LEFT);
            match input {
                // One pointer, as everywhere on this PC (`mirror.touch.multi` isn't offered).
                MirrorInput::Touch { action, x, y, pointer: 0 } => match action {
                    TouchAction::Down if !state.held_left && self.move_absolute(x, y, width, height) => {
                        // A failed reply can still mean the down event was sent.
                        state.held_left = true;
                        self.button(left, true);
                    }
                    TouchAction::Move if state.held_left => {
                        self.move_absolute(x, y, width, height);
                    }
                    TouchAction::Up if state.held_left => {
                        self.move_absolute(x, y, width, height);
                        state.held_left = !self.button(left, false);
                    }
                    _ => {}
                },
                MirrorInput::Scroll { x, y, dx, dy } => {
                    let (nx, ny) = state.accumulate_scroll(dx, dy);
                    if (nx != 0 || ny != 0) && self.move_absolute(x, y, width, height) {
                        self.scroll(nx, ny);
                    }
                }
                _ => {}
            }
        });
    }

    /// Releases an in-progress touch. Retiring a capture also disables its pointer binding.
    pub(crate) fn reset_screencast_pointer(&self, retire: bool) -> bool {
        super::non_tokio(|| {
            let mut pointer = self.screencast_pointer.lock().unwrap_or_else(|e| e.into_inner());
            let Some(state) = pointer.as_mut() else { return true };
            let released = !state.held_left || self.button(i32::from(BTN_LEFT), false);
            if retire {
                *pointer = None;
            } else if released {
                *state = InputState::default();
            }
            released
        })
    }

    pub(super) fn button(&self, evdev_btn: i32, down: bool) -> bool {
        let opts: HashMap<&str, zbus::zvariant::Value<'_>> = HashMap::new();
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
        let opts: HashMap<&str, zbus::zvariant::Value<'_>> = HashMap::new();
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
        let opts: HashMap<&str, zbus::zvariant::Value<'_>> = HashMap::new();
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
        let opts: HashMap<&str, zbus::zvariant::Value<'_>> = HashMap::new();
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
        InputPortal::Standalone => super::non_tokio(|| standalone_portal().is_some_and(f)),
    }
}

pub(super) static PORTAL: OnceLock<RemoteDesktopPortal> = OnceLock::new();

fn standalone_portal() -> Option<&'static RemoteDesktopPortal> {
    use std::time::{Duration, Instant};
    static RETRY: Mutex<Option<Instant>> = Mutex::new(None);
    if let Some(portal) = PORTAL.get() {
        return Some(portal);
    }
    // Don't queue gestures behind a consent prompt or prompt again on every move.
    let mut retry = RETRY.try_lock().ok()?;
    if retry.is_some_and(|at| at > Instant::now()) {
        return None;
    }
    if PORTAL.get().is_none() {
        let mut declined = false;
        if let Some(portal) = RemoteDesktopPortal::connect(&mut declined) {
            let _ = PORTAL.set(portal);
        } else {
            let delay = if declined { 30 * 60 } else { 60 };
            *retry = Some(Instant::now() + Duration::from_secs(delay));
        }
    }
    PORTAL.get()
}

pub(super) fn has_remote_desktop_portal() -> bool {
    super::non_tokio(|| {
        let Ok(conn) = zbus::blocking::Connection::session() else {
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
            &("org.freedesktop.portal.RemoteDesktop", "AvailableDeviceTypes"),
        ) else {
            return false;
        };
        if let Ok(val) = msg.body().deserialize::<zbus::zvariant::OwnedValue>()
            && let Ok(types) = u32::try_from(val)
        {
            return types != 0;
        }
        true
    })
}
