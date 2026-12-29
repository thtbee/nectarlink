// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Where the pointer is in a Gamescope session.
//!
//! Gamescope runs more than one Xwayland: Steam's own windows are on the first,
//! games and other apps started from Steam on the next. The pointer moves only
//! on the one whose window has it, and stands still on the others, so asking
//! `$DISPLAY` isn't enough. The first server's root window names that one in
//! `GAMESCOPE_MOUSE_FOCUS_DISPLAY`.

#![allow(unsafe_code)]

use std::{
    collections::HashMap,
    ffi::{CStr, CString, c_char, c_int, c_long, c_uchar, c_uint, c_ulong, c_void},
    os::unix::fs::MetadataExt,
    sync::{Mutex, OnceLock},
    time::{Duration, Instant},
};

/// Where the pointer is, and the size of the screen it is on.
pub(crate) type PointerAt = ((i32, i32), (u32, u32));

type GetProperty = unsafe extern "C" fn(
    *mut c_void,
    c_ulong,
    c_ulong,
    c_long,
    c_long,
    c_int,
    c_ulong,
    *mut c_ulong,
    *mut c_int,
    *mut c_ulong,
    *mut c_ulong,
    *mut *mut c_uchar,
) -> c_int;
type QueryPointer = unsafe extern "C" fn(
    *mut c_void,
    c_ulong,
    *mut c_ulong,
    *mut c_ulong,
    *mut c_int,
    *mut c_int,
    *mut c_int,
    *mut c_int,
    *mut c_uint,
) -> c_int;
type GetGeometry = unsafe extern "C" fn(
    *mut c_void,
    c_ulong,
    *mut c_ulong,
    *mut c_int,
    *mut c_int,
    *mut c_uint,
    *mut c_uint,
    *mut c_uint,
    *mut c_uint,
) -> c_int;

struct Api {
    open_display: unsafe extern "C" fn(*const c_char) -> *mut c_void,
    root: unsafe extern "C" fn(*mut c_void) -> c_ulong,
    intern_atom: unsafe extern "C" fn(*mut c_void, *const c_char, c_int) -> c_ulong,
    get_property: GetProperty,
    query_pointer: QueryPointer,
    get_geometry: GetGeometry,
    free: unsafe extern "C" fn(*mut c_void) -> c_int,
}

fn api() -> Option<&'static Api> {
    static API: OnceLock<Option<Api>> = OnceLock::new();
    // SAFETY: libX11 stays loaded, and each function has the type Xlib.h gives it.
    API.get_or_init(|| unsafe {
        unsafe fn sym<T>(lib: *mut c_void, name: &CStr) -> Option<T> {
            // SAFETY: `lib` is an open library; the caller names the function's own type.
            unsafe {
                let raw = libc::dlsym(lib, name.as_ptr());
                (!raw.is_null()).then(|| std::mem::transmute_copy(&raw))
            }
        }
        let lib = libc::dlopen(c"libX11.so.6".as_ptr(), libc::RTLD_LAZY | libc::RTLD_LOCAL);
        if lib.is_null() {
            return None;
        }
        Some(Api {
            open_display: sym(lib, c"XOpenDisplay")?,
            root: sym(lib, c"XDefaultRootWindow")?,
            intern_atom: sym(lib, c"XInternAtom")?,
            get_property: sym(lib, c"XGetWindowProperty")?,
            query_pointer: sym(lib, c"XQueryPointer")?,
            get_geometry: sym(lib, c"XGetGeometry")?,
            free: sym(lib, c"XFree")?,
        })
    })
    .as_ref()
}

/// An open connection to an X server, kept for as long as the app runs.
#[derive(Clone, Copy)]
struct Display(*mut c_void);

// SAFETY: only used with `SERVERS` locked.
unsafe impl Send for Display {}

impl Display {
    fn open(api: &Api, name: &str) -> Option<Self> {
        let name = CString::new(name).ok()?;
        // SAFETY: `name` is a valid C string.
        let display = unsafe { (api.open_display)(name.as_ptr()) };
        if display.is_null() {
            return None;
        }
        super::survive_x11_loss(display);
        Some(Self(display))
    }

    /// The numbers in a property of the root window; empty when it isn't there.
    fn cards(self, api: &Api, name: &CStr) -> Vec<c_ulong> {
        // SAFETY: `self.0` is an open display. Xlib gives a 32-bit property as
        // `count` longs, freed here.
        unsafe {
            let atom = (api.intern_atom)(self.0, name.as_ptr(), 1);
            if atom == 0 {
                return Vec::new();
            }
            let (mut kind, mut format, mut count, mut left) = (0, 0, 0, 0);
            let mut data: *mut c_uchar = std::ptr::null_mut();
            let status = (api.get_property)(
                self.0,
                (api.root)(self.0),
                atom,
                0,
                16,
                0,
                0,
                &mut kind,
                &mut format,
                &mut count,
                &mut left,
                &mut data,
            );
            if data.is_null() {
                return Vec::new();
            }
            let cards = if status == 0 && format == 32 {
                std::slice::from_raw_parts(data.cast::<c_ulong>(), count as usize).to_vec()
            } else {
                Vec::new()
            };
            let _ = (api.free)(data.cast());
            cards
        }
    }

    fn pointer(self, api: &Api) -> Option<PointerAt> {
        // SAFETY: `self.0` is an open display and every pointer is to a local.
        unsafe {
            let root = (api.root)(self.0);
            let (mut of, mut child) = (0, 0);
            let (mut x, mut y, mut win_x, mut win_y) = (0, 0, 0, 0);
            let (mut width, mut height, mut border, mut depth, mut mask) = (0, 0, 0, 0, 0);
            let sized = (api.get_geometry)(
                self.0,
                root,
                &mut of,
                &mut win_x,
                &mut win_y,
                &mut width,
                &mut height,
                &mut border,
                &mut depth,
            ) != 0;
            let here = (api.query_pointer)(
                self.0, root, &mut of, &mut child, &mut x, &mut y, &mut win_x, &mut win_y, &mut mask,
            ) != 0;
            (sized && here && width > 0 && height > 0 && x >= 0 && y >= 0)
                .then_some(((x, y), (width, height)))
        }
    }
}

/// The display named in `GAMESCOPE_MOUSE_FOCUS_DISPLAY`: Gamescope puts the
/// name's bytes in the property, and only the first four arrive whole. `None`
/// for a window that isn't on an X server.
fn display_name(cards: &[c_ulong]) -> Option<String> {
    let bytes = (*cards.first()? as u32).to_ne_bytes();
    let name = bytes.split(|&b| b == 0).next()?;
    let number = name.strip_prefix(b":")?;
    (!number.is_empty() && number.iter().all(u8::is_ascii_digit))
        .then(|| String::from_utf8_lossy(name).into_owned())
}

/// The X servers this user runs, by their sockets, `own` first.
fn servers(own: Option<String>) -> Vec<String> {
    // SAFETY: always succeeds.
    let user = unsafe { libc::geteuid() };
    let mut numbers: Vec<u32> = std::fs::read_dir("/tmp/.X11-unix")
        .into_iter()
        .flatten()
        .flatten()
        .filter(|socket| socket.metadata().is_ok_and(|m| m.uid() == user))
        .filter_map(|socket| socket.file_name().to_str()?.strip_prefix('X')?.parse().ok())
        .collect();
    numbers.sort_unstable();
    let mut names: Vec<String> = own.into_iter().collect();
    for name in numbers.into_iter().map(|n| format!(":{n}")) {
        if !names.contains(&name) {
            names.push(name);
        }
    }
    names
}

#[derive(Default)]
struct Servers {
    open: HashMap<String, Display>,
    /// Gamescope's first Xwayland, which says where the pointer is.
    first: Option<Display>,
    looked: Option<Instant>,
}

impl Servers {
    /// How long before the first server is looked for again.
    const LOOK_EVERY: Duration = Duration::from_secs(10);

    fn display(&mut self, api: &Api, name: &str) -> Option<Display> {
        if let Some(&display) = self.open.get(name) {
            return Some(display);
        }
        let display = Display::open(api, name)?;
        self.open.insert(name.to_owned(), display);
        Some(display)
    }

    fn find_first(&mut self, api: &Api, own: Option<&str>) {
        if self.first.is_some() || self.looked.is_some_and(|at| at.elapsed() < Self::LOOK_EVERY) {
            return;
        }
        self.looked = Some(Instant::now());
        self.first = servers(own.map(str::to_owned)).into_iter().find_map(|name| {
            let display = self.display(api, &name)?;
            (display.cards(api, c"GAMESCOPE_XWAYLAND_SERVER_ID").first() == Some(&0)).then_some(display)
        });
    }
}

/// Where Gamescope's pointer is on the X server that has it, and that server's
/// size, which is what Gamescope counts its moves in. Without the first
/// server (a sandbox shows only one), what `$DISPLAY` says.
///
/// While the pointer is hidden, Gamescope tells Steam it's in the bottom right
/// corner ([`parked`]).
pub(crate) fn pointer() -> Option<PointerAt> {
    static SERVERS: Mutex<Option<Servers>> = Mutex::new(None);
    if super::x11_lost() {
        return None;
    }
    let api = api()?;
    let mut servers = SERVERS.lock().unwrap_or_else(|e| e.into_inner());
    let servers = servers.get_or_insert_default();
    let own = std::env::var("DISPLAY").ok().filter(|name| !name.is_empty());
    servers.find_first(api, own.as_deref());
    let name = match servers.first {
        Some(first) => display_name(&first.cards(api, c"GAMESCOPE_MOUSE_FOCUS_DISPLAY"))?,
        None => own?,
    };
    servers.display(api, &name)?.pointer(api)
}

/// Whether Gamescope has put the pointer away: X has it in the last pixel then,
/// and Gamescope itself still has it where it was.
pub(crate) fn parked(((x, y), (width, height)): PointerAt) -> bool {
    x + 1 >= width as i32 && y + 1 >= height as i32
}

#[cfg(test)]
mod tests {
    use super::*;

    fn card(bytes: [u8; 4]) -> c_ulong {
        c_ulong::from(u32::from_ne_bytes(bytes))
    }

    #[test]
    fn reads_the_display_the_pointer_is_on() {
        assert_eq!(display_name(&[card(*b":0\0\0"), 7]).as_deref(), Some(":0"));
        assert_eq!(display_name(&[card(*b":1\0x"), 0, 0]).as_deref(), Some(":1"));
        assert_eq!(display_name(&[card(*b":12\0")]).as_deref(), Some(":12"));
        // Xlib widens a 32-bit value with its sign.
        #[cfg(target_pointer_width = "64")]
        assert_eq!(display_name(&[card(*b":1\0\xff") | 0xffff_ffff_0000_0000]).as_deref(), Some(":1"));
        // A Wayland window ("gamescope-0"), or nothing.
        assert_eq!(display_name(&[card(*b"game")]), None);
        assert_eq!(display_name(&[card(*b":\0\0\0")]), None);
        assert_eq!(display_name(&[]), None);
    }

    #[test]
    fn a_hidden_pointer_is_in_the_last_pixel() {
        assert!(parked(((1279, 799), (1280, 800))));
        assert!(!parked(((1279, 400), (1280, 800))));
        assert!(!parked(((0, 0), (1280, 800))));
    }

    #[test]
    fn this_apps_own_server_is_asked_first() {
        assert_eq!(servers(Some(":77".into())).first().map(String::as_str), Some(":77"));
    }
}
