// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! A pointer on one exact monitor, for desktops whose portal shares the screen
//! but lets nothing control the PC: Hyprland, Sway and niri. Plain Wayland has
//! no way to put the pointer at a point; these three have
//! `zwlr_virtual_pointer_v1`, where the app's pointer can belong to a monitor.
//!
//! Only these three: what "belongs to" comes to is up to each desktop, and one
//! that ignored it would click on another monitor. And only for a device that
//! may control this PC, which the callers see to, as for every other input.
//!
//! The portal hands over a picture without saying surely whose it is, so
//! [`find`] works that out, and says nothing where two monitors could be meant.

use std::{
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};

use wayland_client::{
    Connection, Dispatch, Proxy, QueueHandle,
    globals::{GlobalListContents, registry_queue_init},
    protocol::{
        wl_output::{self, WlOutput},
        wl_pointer::{Axis, ButtonState},
        wl_registry::{self, WlRegistry},
        wl_seat::WlSeat,
    },
};
use wayland_protocols::xdg::xdg_output::zv1::client::{
    zxdg_output_manager_v1::ZxdgOutputManagerV1,
    zxdg_output_v1::{self, ZxdgOutputV1},
};

use super::{screen_pointer::ScreenPointer, *};
use protocol::{
    zwlr_virtual_pointer_manager_v1::ZwlrVirtualPointerManagerV1,
    zwlr_virtual_pointer_v1::ZwlrVirtualPointerV1,
};

/// Made from the protocol's file, as `wayland-protocols` makes its own.
mod protocol {
    #![allow(dead_code, non_camel_case_types, unused_unsafe, unused_variables)]
    #![allow(non_upper_case_globals, non_snake_case, unused_imports, missing_docs, clippy::all)]
    use wayland_client;
    use wayland_client::protocol::*;

    pub mod __interfaces {
        // The generated code names the crate behind it, which has all it needs here too.
        use wayland_client::{backend as wayland_backend, protocol::__interfaces::*};
        wayland_scanner::generate_interfaces!("cpp/protocols/wlr-virtual-pointer-unstable-v1.xml");
    }
    use self::__interfaces::*;

    wayland_scanner::generate_client_code!("cpp/protocols/wlr-virtual-pointer-unstable-v1.xml");
}

/// A screen's side in the steps the pointer goes by: finer than any pixel.
const SIDE: u32 = 1 << 16;
/// What a window gets to take in that there's a pointer at all, before the first press. On a
/// PC without a mouse the desktop says so only once this one is there, and a press that
/// comes sooner is lost.
const NOTICED: Duration = Duration::from_millis(150);
/// What one notch of a wheel scrolls, as the desktops have it for a real one.
const NOTCH: f64 = 15.0;

/// A monitor, as the desktop describes it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Output {
    /// What the desktop calls it while it's there.
    pub(crate) global: u32,
    /// Its connector's, such as `DP-1`.
    pub(crate) name: Option<String>,
    /// Where it is on the desktop, and how large, in the desktop's own pixels.
    pub(crate) place: Option<(i32, i32)>,
    pub(crate) logical: Option<(u32, u32)>,
    /// Its resolution, before it's turned.
    pub(crate) pixels: Option<(u32, u32)>,
}

/// What the portal says of a screen that it shares.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Shown {
    pub(crate) name: Option<String>,
    pub(crate) place: Option<(i32, i32)>,
    pub(crate) size: Option<(u32, u32)>,
}

/// The one of `outputs` that `shown` surely is. `None` in any doubt: a tap would land on
/// another monitor.
///
/// Hyprland's portal names it from 1.4.0 on. Before that only its size helps: the place it
/// says is always 0, 0. What others call a name is a code of their own.
pub(crate) fn find(shown: &Shown, outputs: &[Output], hyprland: bool) -> Option<u32> {
    fn only(outputs: &[Output], fits: impl Fn(&Output) -> bool) -> Option<u32> {
        let mut found = outputs.iter().filter(|output| fits(output));
        let first = found.next()?;
        found.next().is_none().then_some(first.global)
    }
    if hyprland && let Some(name) = &shown.name {
        return only(outputs, |output| output.name.as_ref() == Some(name));
    }
    if let [output] = outputs {
        return Some(output.global);
    }
    let (width, height) = shown.size?;
    if hyprland {
        // Upright, it's the resolution either way round.
        return only(outputs, |output| {
            output.pixels.is_some_and(|size| size == (width, height) || size == (height, width))
        });
    }
    let place = shown.place?;
    only(outputs, |output| output.place == Some(place) && output.logical == Some((width, height)))
}

/// Whether this desktop is one whose pointers were looked at, and stay on their monitor.
pub(crate) fn here() -> bool {
    let set = |name| std::env::var_os(name).is_some_and(|value| !value.is_empty());
    has_wayland_display() && (crate::platform::hyprland::session() || set("SWAYSOCK") || set("NIRI_SOCKET"))
}

/// The monitors there are now; none where the pointer can't be put on one. Waits for the
/// desktop's answer the first time.
pub(crate) fn outputs() -> Vec<Output> {
    desk().map_or_else(Vec::new, |desk| desk.seen().iter().map(|seen| seen.output.clone()).collect())
}

struct Seen {
    output: Output,
    proxy: WlOutput,
}

/// The app's connection to the desktop for this, for as long as the app runs.
struct Desk {
    conn: Connection,
    queue: QueueHandle<Listener>,
    pointers: ZwlrVirtualPointerManagerV1,
    places: ZxdgOutputManagerV1,
    seat: WlSeat,
    seen: Mutex<Vec<Seen>>,
    started: Instant,
    /// The desktop went away.
    ended: AtomicBool,
}

impl Desk {
    fn seen(&self) -> std::sync::MutexGuard<'_, Vec<Seen>> {
        self.seen.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// A monitor came, which the desktop calls `global`.
    fn came(&self, registry: &WlRegistry, global: u32, version: u32) {
        let proxy: WlOutput = registry.bind(global, version.min(4), &self.queue, global);
        self.places.get_xdg_output(&proxy, &self.queue, global);
        self.seen().push(Seen { output: Output { global, ..Output::default() }, proxy });
    }

    fn change(&self, global: u32, f: impl FnOnce(&mut Output)) {
        if let Some(seen) = self.seen().iter_mut().find(|seen| seen.output.global == global) {
            f(&mut seen.output);
        }
    }

    /// Milliseconds since the connection began, and never 0: Hyprland up to 0.52 drops a
    /// wheel's turn with that time.
    fn now(&self) -> u32 {
        (self.started.elapsed().as_millis() as u32).max(1)
    }
}

struct Listener(Arc<Desk>);

impl Dispatch<WlRegistry, GlobalListContents> for Listener {
    fn event(
        state: &mut Self,
        registry: &WlRegistry,
        event: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            wl_registry::Event::Global { name, interface, version }
                if interface == WlOutput::interface().name =>
            {
                state.0.came(registry, name, version);
            }
            wl_registry::Event::GlobalRemove { name } => {
                state.0.seen().retain(|seen| seen.output.global != name);
            }
            _ => {}
        }
    }
}

impl Dispatch<WlOutput, u32> for Listener {
    fn event(
        state: &mut Self,
        _: &WlOutput,
        event: wl_output::Event,
        global: &u32,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            wl_output::Event::Name { name } => state.0.change(*global, |output| output.name = Some(name)),
            wl_output::Event::Mode { flags, width, height, .. }
                if flags.into_result().is_ok_and(|flags| flags.contains(wl_output::Mode::Current)) =>
            {
                state.0.change(*global, |output| output.pixels = size(width, height));
            }
            _ => {}
        }
    }
}

impl Dispatch<ZxdgOutputV1, u32> for Listener {
    fn event(
        state: &mut Self,
        _: &ZxdgOutputV1,
        event: zxdg_output_v1::Event,
        global: &u32,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            zxdg_output_v1::Event::LogicalPosition { x, y } => {
                state.0.change(*global, |output| output.place = Some((x, y)));
            }
            zxdg_output_v1::Event::LogicalSize { width, height } => {
                state.0.change(*global, |output| output.logical = size(width, height));
            }
            _ => {}
        }
    }
}

fn size(width: i32, height: i32) -> Option<(u32, u32)> {
    Some((u32::try_from(width).ok()?, u32::try_from(height).ok()?)).filter(|&(w, h)| w > 0 && h > 0)
}

/// Objects whose events don't matter here.
macro_rules! ignore_events {
    ($($object:ty;)*) => {$(
        impl Dispatch<$object, ()> for Listener {
            fn event(
                _: &mut Self,
                _: &$object,
                _: <$object as Proxy>::Event,
                _: &(),
                _: &Connection,
                _: &QueueHandle<Self>,
            ) {
            }
        }
    )*};
}
ignore_events! {
    WlSeat;
    ZxdgOutputManagerV1;
    ZwlrVirtualPointerManagerV1;
    ZwlrVirtualPointerV1;
}

fn desk() -> Option<Arc<Desk>> {
    static DESK: OnceLock<Option<Arc<Desk>>> = OnceLock::new();
    DESK.get_or_init(|| {
        if !here() {
            return None;
        }
        let desk = connect();
        if desk.is_none() {
            tracing::info!("this desktop has no pointer for one monitor");
        }
        desk
    })
    .clone()
    .filter(|desk| !desk.ended.load(Ordering::Acquire))
}

fn connect() -> Option<Arc<Desk>> {
    let conn = Connection::connect_to_env().ok()?;
    let (globals, mut queue) = registry_queue_init::<Listener>(&conn).ok()?;
    let handle = queue.handle();
    // Before version 2 a pointer belongs to no monitor.
    let pointers: ZwlrVirtualPointerManagerV1 = globals.bind(&handle, 2..=2, ()).ok()?;
    let places: ZxdgOutputManagerV1 = globals.bind(&handle, 1..=3, ()).ok()?;
    let seat: WlSeat = globals.bind(&handle, 1..=1, ()).ok()?;
    let desk = Arc::new(Desk {
        conn,
        queue: handle,
        pointers,
        places,
        seat,
        seen: Mutex::default(),
        started: Instant::now(),
        ended: AtomicBool::new(false),
    });
    for global in globals.contents().clone_list() {
        if global.interface == WlOutput::interface().name {
            desk.came(globals.registry(), global.name, global.version);
        }
    }
    let mut listener = Listener(Arc::clone(&desk));
    // Once for what was asked for above, and once for what came of that.
    for _ in 0..2 {
        queue.roundtrip(&mut listener).ok()?;
    }
    std::thread::Builder::new()
        .name("output-pointer".into())
        .spawn(move || {
            while queue.blocking_dispatch(&mut listener).is_ok() {}
            listener.0.ended.store(true, Ordering::Release);
        })
        .ok()?;
    Some(desk)
}

/// The pointer for one monitor.
pub(crate) struct OutputPointer {
    desk: Arc<Desk>,
    global: u32,
    pointer: Mutex<Option<ZwlrVirtualPointerV1>>,
    /// `None` once it's done: a tap that comes late goes nowhere.
    state: Mutex<Option<InputState>>,
}

impl OutputPointer {
    /// For the monitor that the desktop calls `global`.
    pub(crate) fn on(global: u32) -> Option<Arc<OutputPointer>> {
        Some(Arc::new(OutputPointer {
            desk: desk()?,
            global,
            pointer: Mutex::new(None),
            state: Mutex::new(Some(InputState::default())),
        }))
    }

    /// Has the desktop know of the pointer before it's used: as the picture starts, so nothing
    /// waits at the first tap. It doesn't move yet. Only for a device that may control this PC;
    /// for one that's allowed later it's made at its first tap, which waits for that.
    pub(crate) fn get_ready(&self) {
        let _ = self.made();
        let _ = self.desk.conn.flush();
    }

    /// A finger or a scroll there, if that's still `allowed`.
    pub(crate) fn finger(&self, input: MirrorInput, allowed: impl FnOnce() -> bool) {
        self.with_state(|state| {
            if allowed() {
                state.follow_finger(self, input);
            }
        });
    }

    /// Another PC's mouse there, if that's still `allowed`.
    pub(crate) fn mouse(&self, mouse: nectarlink_core::MirrorMouse, allowed: impl FnOnce() -> bool) {
        self.with_state(|state| {
            if allowed() {
                state.follow_mouse(self, mouse);
            }
        });
    }

    /// Lets go of what's down.
    pub(crate) fn let_go(&self) {
        self.with_state(|state| {
            state.let_go(self);
            *state = InputState::default();
        });
    }

    /// The same for good.
    pub(crate) fn retire(&self) {
        self.let_go();
        *self.state.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }

    fn with_state(&self, f: impl FnOnce(&mut InputState)) {
        if let Some(state) = self.state.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
            f(state);
        }
    }

    /// The pointer, and whether it was made only now. None when its monitor is gone: then it
    /// would go by another one.
    fn made(&self) -> Option<(ZwlrVirtualPointerV1, bool)> {
        if self.desk.ended.load(Ordering::Acquire) {
            return None;
        }
        let output = self.desk.seen().iter().find(|seen| seen.output.global == self.global)?.proxy.clone();
        let mut pointer = self.pointer.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(pointer) = pointer.as_ref() {
            return Some((pointer.clone(), false));
        }
        let (seat, queue) = (Some(&self.desk.seat), &self.desk.queue);
        let made = self.desk.pointers.create_virtual_pointer_with_output(seat, Some(&output), queue, ());
        Some((pointer.insert(made).clone(), true))
    }

    /// Sends what `f` asks of the pointer. Whether it was sent.
    fn send(&self, f: impl FnOnce(&ZwlrVirtualPointerV1, u32)) -> bool {
        let Some((pointer, new)) = self.made() else { return false };
        if new {
            let _ = self.desk.conn.flush();
            std::thread::sleep(NOTICED);
        }
        f(&pointer, self.desk.now());
        pointer.frame();
        self.desk.conn.flush().is_ok()
    }
}

impl ScreenPointer for OutputPointer {
    const HOVERS: bool = true;

    fn put(&self, x: f32, y: f32) -> bool {
        if !x.is_finite() || !y.is_finite() {
            return false;
        }
        let (x, y) = (step(x), step(y));
        self.send(|pointer, now| pointer.motion_absolute(now, x, y, SIDE, SIDE))
    }

    fn press(&self, button: u16, down: bool) -> bool {
        let state = if down { ButtonState::Pressed } else { ButtonState::Released };
        self.send(|pointer, now| pointer.button(now, u32::from(button), state))
    }

    fn wheel(&self, nx: i32, ny: i32) -> bool {
        self.send(|pointer, now| {
            for (axis, notches) in [(Axis::VerticalScroll, ny), (Axis::HorizontalScroll, nx)] {
                if notches != 0 {
                    pointer.axis_discrete(now, axis, f64::from(notches) * NOTCH, notches);
                }
            }
        })
    }
}

/// How far along a side that is. Never all the way: the end is the next monitor's first pixel.
fn step(along: f32) -> u32 {
    ((f64::from(along.clamp(0.0, 1.0)) * f64::from(SIDE)) as u32).min(SIDE - 1)
}

impl Drop for OutputPointer {
    fn drop(&mut self) {
        self.retire();
        if let Some(pointer) = self.pointer.lock().unwrap_or_else(|e| e.into_inner()).take() {
            pointer.destroy();
            let _ = self.desk.conn.flush();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn output(global: u32, name: &str, place: (i32, i32), pixels: (u32, u32)) -> Output {
        Output {
            global,
            name: Some(name.into()),
            place: Some(place),
            logical: Some(pixels),
            pixels: Some(pixels),
        }
    }

    #[test]
    fn a_named_monitor_on_hyprland_is_that_one_or_none() {
        let outputs = [output(1, "DP-1", (0, 0), (1920, 1080)), output(2, "DP-2", (1920, 0), (1920, 1080))];
        let shown =
            |name: &str| Shown { name: Some(name.into()), place: Some((0, 0)), size: Some((1920, 1080)) };
        assert_eq!(find(&shown("DP-2"), &outputs, true), Some(2));
        assert_eq!(find(&shown("HDMI-A-1"), &outputs, true), None, "gone meanwhile");
        // Another portal's name is a code.
        assert_eq!(find(&shown("DP-2"), &outputs, false), Some(1), "by its place");
    }

    #[test]
    fn an_older_hyprland_portal_tells_monitors_apart_by_size_only() {
        let twins = [output(1, "DP-1", (0, 0), (1920, 1080)), output(2, "DP-2", (1920, 0), (1920, 1080))];
        // It says 0, 0 of every one.
        let shown = |size| Shown { name: None, place: Some((0, 0)), size: Some(size) };
        assert_eq!(find(&shown((1920, 1080)), &twins, true), None, "either could be meant");
        let mixed = [output(1, "DP-1", (0, 0), (1920, 1080)), output(2, "DP-2", (1920, 0), (2560, 1440))];
        assert_eq!(find(&shown((2560, 1440)), &mixed, true), Some(2));
        assert_eq!(find(&shown((1440, 2560)), &mixed, true), Some(2), "upright");
        assert_eq!(find(&shown((1280, 720)), &mixed, true), None);
    }

    #[test]
    fn sway_and_niri_say_where_the_monitor_is() {
        let outputs = [output(1, "DP-1", (0, 0), (1920, 1080)), output(2, "DP-2", (1920, 0), (1920, 1080))];
        let shown = |place, size| Shown { name: None, place, size };
        assert_eq!(find(&shown(Some((1920, 0)), Some((1920, 1080))), &outputs, false), Some(2));
        assert_eq!(find(&shown(Some((1920, 0)), Some((800, 600))), &outputs, false), None);
        assert_eq!(find(&shown(None, Some((1920, 1080))), &outputs, false), None);
        assert_eq!(find(&Shown::default(), &outputs, false), None);
        // With one monitor there's nothing to mix up.
        assert_eq!(find(&Shown::default(), &outputs[..1], false), Some(1));
        assert_eq!(find(&Shown::default(), &[], false), None);
    }

    #[test]
    fn the_far_edge_is_still_on_the_monitor() {
        assert_eq!(step(0.0), 0);
        assert_eq!(step(0.5), SIDE / 2);
        for along in [1.0, 2.0, f32::INFINITY] {
            assert_eq!(step(along), SIDE - 1);
        }
        assert_eq!(step(-1.0), 0);
    }

    /// Writes down what it's asked for.
    #[derive(Default)]
    struct Told {
        log: Mutex<Vec<String>>,
        gone: bool,
    }

    impl Told {
        fn say(&self, what: String) -> bool {
            if !self.gone {
                self.log.lock().unwrap().push(what);
            }
            !self.gone
        }
    }

    impl ScreenPointer for Told {
        const HOVERS: bool = true;
        fn put(&self, x: f32, y: f32) -> bool {
            self.say(format!("to {x} {y}"))
        }
        fn press(&self, button: u16, down: bool) -> bool {
            self.say(format!("{button:#x} {down}"))
        }
        fn wheel(&self, nx: i32, ny: i32) -> bool {
            self.say(format!("wheel {nx} {ny}"))
        }
    }

    #[test]
    fn a_finger_taps_drags_points_and_scrolls() {
        let touch = |action, x| MirrorInput::Touch { action, x, y: 0.5, pointer: 0 };
        let (told, mut state) = (Told::default(), InputState::default());
        // Mouse mode on the phone moves the pointer with nothing down.
        state.follow_finger(&told, touch(TouchAction::Move, 0.1));
        state.follow_finger(&told, touch(TouchAction::Down, 0.2));
        state.follow_finger(&told, touch(TouchAction::Move, 0.3));
        state.follow_finger(&told, touch(TouchAction::Up, 0.4));
        state.follow_finger(&told, touch(TouchAction::Up, 0.4));
        state.follow_finger(&told, MirrorInput::Scroll { x: 0.5, y: 0.5, dx: 0.0, dy: 1.0, page: false });
        assert_eq!(
            *told.log.lock().unwrap(),
            [
                "to 0.1 0.5",
                "to 0.2 0.5",
                "0x110 true",
                "to 0.3 0.5",
                "to 0.4 0.5",
                "0x110 false",
                "to 0.5 0.5",
                "wheel 0 1",
            ]
        );
        // Its monitor went: nothing is pressed where the pointer isn't.
        let (gone, mut state) = (Told { gone: true, ..Told::default() }, InputState::default());
        state.follow_finger(&gone, touch(TouchAction::Down, 0.2));
        assert_eq!(state, InputState::default());
    }
}
