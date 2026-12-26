// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! How long ago someone last used this PC's keyboard or mouse, from whatever
//! the session offers: the compositor on Wayland (`ext-idle-notify`: KDE
//! Plasma, Hyprland, Sway and others), Mutter on GNOME, and the X server's
//! screen saver extension on X11. Sessions with none of them can't tell.

use std::sync::atomic::{AtomicBool, Ordering};

use wayland_client::{
    Connection, Dispatch, Proxy, QueueHandle,
    globals::{GlobalListContents, registry_queue_init},
    protocol::{wl_registry::WlRegistry, wl_seat::WlSeat},
};
use wayland_protocols::ext::idle_notify::v1::client::{
    ext_idle_notification_v1::{self, ExtIdleNotificationV1},
    ext_idle_notifier_v1::ExtIdleNotifierV1,
};

use super::*;

/// The spans asked about (milliseconds, ascending): the lock rules' guard, a
/// PC in use for its phones, and a PC quiet enough to update. The compositor
/// is told them ahead, one notification each.
const SPANS: [u32; 3] = [10_000, 30_000, 600_000];

/// Whether the session can say at all; true until it was found that it can't.
static CAN_TELL: AtomicBool = AtomicBool::new(true);

/// Whether someone used this PC within the last `max_idle_ms`, or `None` when
/// this session can't tell.
pub fn user_active_within_ms(max_idle_ms: u32) -> Option<bool> {
    let within = |idle: u64| idle <= u64::from(max_idle_ms);
    let active = if has_wayland_display() {
        from_compositor(max_idle_ms).or_else(|| mutter_idle_ms().map(within))
    } else if has_x11_display() {
        x11_idle_ms().or_else(mutter_idle_ms).map(within)
    } else {
        None
    };
    if CAN_TELL.swap(active.is_some(), Ordering::Relaxed) && active.is_none() {
        tracing::info!("this session doesn't say whether someone is using the PC");
    }
    active
}

/// Whether this session can tell, as last found.
pub fn can_tell_if_used() -> bool {
    CAN_TELL.load(Ordering::Relaxed)
}

/// Which of [`SPANS`] the compositor said has passed without input.
#[derive(Debug, Default)]
struct Idle {
    passed: [AtomicBool; SPANS.len()],
    /// The compositor went away: nothing here is true any more.
    ended: AtomicBool,
}

impl Idle {
    /// Whether someone was active within `max_idle_ms`, by the first span that
    /// covers it.
    fn active_within(&self, max_idle_ms: u32) -> Option<bool> {
        if self.ended.load(Ordering::Acquire) {
            return None;
        }
        let span = SPANS.iter().position(|span| *span >= max_idle_ms)?;
        Some(!self.passed[span].load(Ordering::Acquire))
    }
}

struct Listener(Arc<Idle>);

impl Dispatch<ExtIdleNotificationV1, usize> for Listener {
    fn event(
        state: &mut Self,
        _: &ExtIdleNotificationV1,
        event: ext_idle_notification_v1::Event,
        span: &usize,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            ext_idle_notification_v1::Event::Idled => state.0.passed[*span].store(true, Ordering::Release),
            ext_idle_notification_v1::Event::Resumed => state.0.passed[*span].store(false, Ordering::Release),
            _ => {}
        }
    }
}

/// Objects whose events don't matter here.
macro_rules! ignore_events {
    ($($object:ty, $data:ty;)*) => {$(
        impl Dispatch<$object, $data> for Listener {
            fn event(
                _: &mut Self,
                _: &$object,
                _: <$object as Proxy>::Event,
                _: &$data,
                _: &Connection,
                _: &QueueHandle<Self>,
            ) {
            }
        }
    )*};
}
ignore_events! {
    WlRegistry, GlobalListContents;
    WlSeat, ();
    ExtIdleNotifierV1, ();
}

/// The compositor's word, listened for from the first question on: it only
/// says when a span passes, so there's no asking after the fact. Until one
/// has, someone counts as active.
fn from_compositor(max_idle_ms: u32) -> Option<bool> {
    static IDLE: OnceLock<Option<Arc<Idle>>> = OnceLock::new();
    IDLE.get_or_init(listen).as_ref()?.active_within(max_idle_ms)
}

fn listen() -> Option<Arc<Idle>> {
    let conn = Connection::connect_to_env().ok()?;
    let (globals, mut queue) = registry_queue_init::<Listener>(&conn).ok()?;
    let handle = queue.handle();
    let notifier: ExtIdleNotifierV1 = globals.bind(&handle, 1..=2, ()).ok()?;
    let seat: WlSeat = globals.bind(&handle, 1..=1, ()).ok()?;
    for (index, span) in SPANS.into_iter().enumerate() {
        if notifier.version() >= 2 {
            // Input alone: a video that keeps the screen on isn't someone there.
            notifier.get_input_idle_notification(span, &seat, &handle, index);
        } else {
            notifier.get_idle_notification(span, &seat, &handle, index);
        }
    }
    let idle = Arc::new(Idle::default());
    let mut listener = Listener(idle.clone());
    std::thread::Builder::new()
        .name("idle-listener".into())
        .spawn(move || {
            while queue.blocking_dispatch(&mut listener).is_ok() {}
            listener.0.ended.store(true, Ordering::Release);
        })
        .ok()?;
    Some(idle)
}

/// GNOME's idle time.
fn mutter_idle_ms() -> Option<u64> {
    const MONITOR: &str = "org.gnome.Mutter.IdleMonitor";
    super::non_tokio(|| {
        let conn = crate::platform::session_bus().ok()?;
        if !super::dbus_name_has_owner(&conn, MONITOR) {
            return None;
        }
        let path = "/org/gnome/Mutter/IdleMonitor/Core";
        conn.call_method(Some(MONITOR), path, Some(MONITOR), "GetIdletime", &())
            .ok()?
            .body()
            .deserialize::<u64>()
            .ok()
    })
}

/// `XScreenSaverInfo` (X11/extensions/scrnsaver.h).
#[repr(C)]
#[derive(Default)]
struct ScreenSaverInfo {
    window: c_ulong,
    state: c_int,
    kind: c_int,
    til_or_since: c_ulong,
    idle: c_ulong,
    event_mask: c_ulong,
}

struct ScreenSaverApi {
    open_display: unsafe extern "C" fn(*const c_char) -> *mut c_void,
    root_window: unsafe extern "C" fn(*mut c_void) -> c_ulong,
    query_extension: unsafe extern "C" fn(*mut c_void, *mut c_int, *mut c_int) -> c_int,
    query_info: unsafe extern "C" fn(*mut c_void, c_ulong, *mut ScreenSaverInfo) -> c_int,
}

fn screen_saver_api() -> Option<ScreenSaverApi> {
    // SAFETY: loads two system libraries and looks up functions with the
    // signatures their headers give; the libraries are never closed.
    unsafe {
        let x11 = libc::dlopen(c"libX11.so.6".as_ptr(), libc::RTLD_LAZY | libc::RTLD_LOCAL);
        let xss = libc::dlopen(c"libXss.so.1".as_ptr(), libc::RTLD_LAZY | libc::RTLD_LOCAL);
        if x11.is_null() || xss.is_null() {
            return None;
        }
        Some(ScreenSaverApi {
            open_display: load_sym(x11, c"XOpenDisplay")?,
            root_window: load_sym(x11, c"XDefaultRootWindow")?,
            query_extension: load_sym(xss, c"XScreenSaverQueryExtension")?,
            query_info: load_sym(xss, c"XScreenSaverQueryInfo")?,
        })
    }
}

/// The X server's idle time, on a connection of its own.
fn x11_idle_ms() -> Option<u64> {
    static SERVER: OnceLock<Option<(ScreenSaverApi, Mutex<X11Display>)>> = OnceLock::new();
    let (api, display) = SERVER
        .get_or_init(|| {
            let api = screen_saver_api()?;
            // SAFETY: XOpenDisplay(NULL) connects to $DISPLAY.
            let display = unsafe { (api.open_display)(std::ptr::null()) };
            if display.is_null() {
                return None;
            }
            let (mut event, mut error) = (0, 0);
            // SAFETY: `display` was opened above; it stays open for good.
            let has = unsafe { (api.query_extension)(display, &mut event, &mut error) } != 0;
            super::super::survive_x11_loss(display);
            has.then(|| (api, Mutex::new(X11Display(display))))
        })
        .as_ref()?;
    if super::super::x11_lost() {
        return None;
    }
    let display = display.lock().unwrap_or_else(|e| e.into_inner());
    let mut info = ScreenSaverInfo::default();
    // SAFETY: the display is open and used under its lock; `info` has the
    // layout the call fills.
    let ok = unsafe { (api.query_info)(display.0, (api.root_window)(display.0), &mut info) } != 0;
    // `c_ulong` is 64 bits on every platform the app is built for.
    ok.then_some(info.idle)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_question_is_answered_by_the_span_that_covers_it() {
        let idle = Idle::default();
        assert_eq!(idle.active_within(10_000), Some(true), "nothing passed yet");
        idle.passed[0].store(true, Ordering::Release);
        assert_eq!(idle.active_within(10_000), Some(false));
        assert_eq!(idle.active_within(5_000), Some(false));
        assert_eq!(idle.active_within(30_000), Some(true), "used half a minute ago, for all it knows");
        assert_eq!(idle.active_within(3_600_000), None, "never asked about");
        idle.ended.store(true, Ordering::Release);
        assert_eq!(idle.active_within(10_000), None);
    }

    #[test]
    fn the_spans_are_the_ones_the_app_asks_about() {
        assert!(SPANS.is_sorted());
        assert!(SPANS.contains(&nectarlink_core::proximity::tuning::LOCK_INPUT_GUARD_MS));
    }
}
