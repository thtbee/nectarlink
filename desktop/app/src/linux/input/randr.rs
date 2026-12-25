// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! X11's screens, from RandR: where each is on the one desktop X11 has.

use super::*;
use crate::pointer_desk::Screen;

/// `XRRMonitorInfo`.
#[repr(C)]
#[allow(dead_code)]
struct MonitorInfo {
    name: c_ulong,
    primary: c_int,
    automatic: c_int,
    noutput: c_int,
    x: c_int,
    y: c_int,
    width: c_int,
    height: c_int,
    mwidth: c_int,
    mheight: c_int,
    outputs: *mut c_ulong,
}

struct RandrApi {
    root: unsafe extern "C" fn(*mut c_void) -> c_ulong,
    query_extension: unsafe extern "C" fn(*mut c_void, *mut c_int, *mut c_int) -> c_int,
    query_version: unsafe extern "C" fn(*mut c_void, *mut c_int, *mut c_int) -> c_int,
    get_monitors: unsafe extern "C" fn(*mut c_void, c_ulong, c_int, *mut c_int) -> *mut MonitorInfo,
    free_monitors: unsafe extern "C" fn(*mut MonitorInfo),
}

/// `None` without libXrandr, or with one from before it knew monitors (1.5).
fn randr_api() -> Option<&'static RandrApi> {
    static API: OnceLock<Option<RandrApi>> = OnceLock::new();
    // SAFETY: the libraries stay loaded, and each symbol has the type Xlib and
    // libXrandr declare for it.
    API.get_or_init(|| unsafe {
        let x11 = libc::dlopen(c"libX11.so.6".as_ptr(), libc::RTLD_LAZY | libc::RTLD_LOCAL);
        let xrandr = libc::dlopen(c"libXrandr.so.2".as_ptr(), libc::RTLD_LAZY | libc::RTLD_LOCAL);
        if x11.is_null() || xrandr.is_null() {
            return None;
        }
        Some(RandrApi {
            root: load_sym(x11, c"XDefaultRootWindow")?,
            query_extension: load_sym(xrandr, c"XRRQueryExtension")?,
            query_version: load_sym(xrandr, c"XRRQueryVersion")?,
            get_monitors: load_sym(xrandr, c"XRRGetMonitors")?,
            free_monitors: load_sym(xrandr, c"XRRFreeMonitors")?,
        })
    })
    .as_ref()
}

/// The screens in use, the main one first, in pixels of X11's desktop. Empty
/// when they can't be read. X11 has one scaling for all of them.
pub(super) fn x11_screens() -> Vec<Screen> {
    let Some(randr) = randr_api() else { return Vec::new() };
    let mut found: Vec<(bool, Screen)> = Vec::new();
    // SAFETY: `dpy` is the open display `with_xtest` holds. The server is only
    // asked for monitors when it knows them (an unknown request ends the
    // program); the list has `count` entries until it's freed here.
    with_xtest(|_, dpy| unsafe {
        let (mut event, mut error, mut major, mut minor) = (0, 0, 0, 0);
        if (randr.query_extension)(dpy, &mut event, &mut error) == 0
            || (randr.query_version)(dpy, &mut major, &mut minor) == 0
            || (major, minor) < (1, 5)
        {
            return;
        }
        let mut count = 0;
        let monitors = (randr.get_monitors)(dpy, (randr.root)(dpy), 1, &mut count);
        if monitors.is_null() {
            return;
        }
        if let Ok(count) = usize::try_from(count) {
            found.extend(
                std::slice::from_raw_parts(monitors, count)
                    .iter()
                    .map(|m| (m.primary != 0, Screen::new(m.x, m.y, m.width, m.height, 1.0))),
            );
        }
        (randr.free_monitors)(monitors);
    });
    // Stable: with no main one set, the first stays first.
    found.sort_by_key(|&(primary, _)| !primary);
    found.into_iter().map(|(_, screen)| screen).collect()
}
