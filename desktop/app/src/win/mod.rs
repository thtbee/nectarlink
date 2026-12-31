// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Windows integration: system facts, single instance, tray, power and
//! network notifications, ringing. Window chrome lives in C++
//! (`cpp/native_window.cpp`) because it hooks Qt's native event handling.

pub mod admin_folder;
pub mod audio;
pub mod audio_in;
pub mod audio_out;
pub mod autostart;
pub mod badge;
pub mod ble_beacon;
pub mod bluetooth_link;
pub mod browser;
pub mod bt_hfp;
pub mod clipboard;
#[cfg(test)]
mod closing_click;
pub mod crash_note;
pub mod displays;
pub mod doctor;
pub mod edge_drop;
pub mod elevated;
pub mod encoder_memory;
pub mod encoder_pump;
pub mod extra_monitor;
#[cfg(test)]
pub mod fake_encoder_mft;
pub mod gpu_video;
pub mod h264;
mod hdr;
pub mod hidden_admin;
pub mod http;
pub mod icon;
pub mod image;
pub mod input;
pub mod install_dir;
pub mod island_aware;
pub mod jumplist;
mod limited;
pub mod magnifier;
pub mod media_sessions;
pub mod media_tray;
pub mod mic_use;
pub mod mp4;
pub mod net;
pub mod pen;
pub mod player_window;
pub mod pointer_hooks;
pub mod programs;
pub mod radios;
mod recycle;
pub mod resources;
pub mod screen_capture;
pub mod secure_desktop;
pub mod send_menu;
pub mod session_end;
pub mod setup_asks;
pub mod share;
pub mod share_target;
pub mod shell;
pub mod shortcut;
pub mod single_instance;
pub mod smtc;
pub mod sound;
pub mod stack_overflow;
mod stuck_pointer;
pub mod thumb_pipe;
pub mod toast;
pub mod tray;
mod tray_hook;
pub mod unlock;
pub mod update_off;
pub mod usb_driver;
pub mod vcam;
mod video_shader;
pub(crate) mod video_source;
pub(crate) use video_source::screen_keeper;
pub mod wallpaper;
pub mod widget;
pub mod wifi;
pub mod wifi_share;
pub mod window_capture;
pub mod wol;

use windows::{
    Win32::{
        Foundation::ERROR_SUCCESS,
        Graphics::Gdi::{
            COLOR_HIGHLIGHT, COLOR_HIGHLIGHTTEXT, COLOR_HOTLIGHT, COLOR_WINDOW, COLOR_WINDOWTEXT, GetSysColor,
        },
        System::{
            Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize},
            Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS},
            Registry::{
                HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, RRF_RT_REG_BINARY, RRF_RT_REG_DWORD,
                RRF_RT_REG_SZ, RegGetValueW,
            },
            SystemInformation::{GetSystemFirmwareTable, GetTickCount64, RSMB},
        },
        UI::{
            Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW},
            WindowsAndMessaging::{
                GetSystemMetrics, SM_REMOTESESSION, SPI_GETCLIENTAREAANIMATION, SPI_GETHIGHCONTRAST,
                SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SystemParametersInfoW,
            },
        },
    },
    core::{BOOL, HSTRING},
};

#[allow(unsafe_code)]
fn reg_dword(root: HKEY, key: &str, value: &str) -> Option<u32> {
    let mut data = 0u32;
    let mut size = std::mem::size_of::<u32>() as u32;
    // SAFETY: data/size describe a live u32 buffer of the given size.
    let status = unsafe {
        RegGetValueW(
            root,
            &HSTRING::from(key),
            &HSTRING::from(value),
            RRF_RT_REG_DWORD,
            None,
            Some(std::ptr::from_mut(&mut data).cast()),
            Some(&mut size),
        )
    };
    (status == ERROR_SUCCESS).then_some(data)
}

/// How long Windows has been running, in seconds, sleep and hibernation (so
/// Fast Startup's shutdown too) included.
#[allow(unsafe_code)]
pub fn uptime() -> Option<u64> {
    // SAFETY: only reads a counter.
    Some(unsafe { GetTickCount64() } / 1000)
}

/// The user's accent color as WinUI 3 apps use it: `(light, dark)`, the
/// palette's Dark1 shade for light mode and Light2 for dark mode, from the 32
/// bytes Windows keeps in `Explorer\Accent\AccentPalette` (eight RGBA colors,
/// lightest first, the accent itself fourth).
#[allow(unsafe_code)]
pub fn accent_colors() -> Option<([u8; 3], [u8; 3])> {
    let mut data = [0u8; 32];
    let mut size = data.len() as u32;
    // SAFETY: data/size describe a live 32-byte buffer.
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            &HSTRING::from(r"Software\Microsoft\Windows\CurrentVersion\Explorer\Accent"),
            &HSTRING::from("AccentPalette"),
            RRF_RT_REG_BINARY,
            None,
            Some(data.as_mut_ptr().cast()),
            Some(&mut size),
        )
    };
    (status == ERROR_SUCCESS && size >= 32).then(|| accent_from_palette(&data))
}

fn accent_from_palette(palette: &[u8; 32]) -> ([u8; 3], [u8; 3]) {
    let color = |i: usize| [palette[i * 4], palette[i * 4 + 1], palette[i * 4 + 2]];
    (color(4), color(1))
}

/// Windows' per-installation machine GUID. It stays the same across app reinstalls, so a
/// hash of it lets phones recognise this PC after NectarLink is reinstalled.
pub fn machine_guid() -> Option<String> {
    reg_string(HKEY_LOCAL_MACHINE, r"SOFTWARE\Microsoft\Cryptography", "MachineGuid")
}

/// The signed-in Windows account, by its SID: every account here has the same
/// [`machine_guid`].
pub fn account_id() -> Option<String> {
    unlock::current_user_sid()
}

/// This PC by its hardware: the UUID in its firmware, which another PC with a copy of this
/// Windows doesn't share, though its [`machine_guid`] and [`account_id`] are the same.
#[allow(unsafe_code)]
pub fn computer_id() -> Option<String> {
    // SAFETY: without a buffer it only says how long the tables are.
    let size = unsafe { GetSystemFirmwareTable(RSMB, 0, None) };
    let mut tables = vec![0u8; usize::try_from(size).ok()?];
    // SAFETY: writes at most the length of the buffer passed.
    let read = unsafe { GetSystemFirmwareTable(RSMB, 0, Some(&mut tables)) };
    nectarlink_desktop_logic::smbios::system_uuid(tables.get(..usize::try_from(read).ok()?)?)
}

#[allow(unsafe_code)]
pub(crate) fn reg_string(root: HKEY, key: &str, value: &str) -> Option<String> {
    // Long enough for a path (an install folder) or a key as well as short values.
    let mut buf = [0u16; 2048];
    let mut size = std::mem::size_of_val(&buf) as u32;
    // SAFETY: buf/size describe a live UTF-16 buffer of the given byte size.
    let status = unsafe {
        RegGetValueW(
            root,
            &HSTRING::from(key),
            &HSTRING::from(value),
            RRF_RT_REG_SZ,
            None,
            Some(buf.as_mut_ptr().cast()),
            Some(&mut size),
        )
    };
    if status != ERROR_SUCCESS {
        return None;
    }
    let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    Some(String::from_utf16_lossy(&buf[..len]))
}

const CURRENT_VERSION: &str = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion";

/// The Windows version as "10.0.<build>", which is what phones compare
/// against for features that need a minimum build.
pub fn os_version() -> String {
    let major = reg_dword(HKEY_LOCAL_MACHINE, CURRENT_VERSION, "CurrentMajorVersionNumber").unwrap_or(10);
    let minor = reg_dword(HKEY_LOCAL_MACHINE, CURRENT_VERSION, "CurrentMinorVersionNumber").unwrap_or(0);
    let build = reg_string(HKEY_LOCAL_MACHINE, CURRENT_VERSION, "CurrentBuildNumber").unwrap_or_default();
    format!("{major}.{minor}.{build}")
}

/// How many bytes wait to be read in a named pipe (the Discord status,
/// #925), without taking them.
#[allow(unsafe_code)]
pub fn pipe_bytes_waiting(pipe: &std::fs::File) -> std::io::Result<u32> {
    use std::os::windows::io::AsRawHandle;
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn PeekNamedPipe(
            pipe: *mut core::ffi::c_void,
            buffer: *mut core::ffi::c_void,
            size: u32,
            read: *mut u32,
            available: *mut u32,
            left: *mut u32,
        ) -> i32;
    }
    let mut available = 0u32;
    // SAFETY: the handle is the open pipe's, no buffer is passed and
    // `available` outlives the call.
    let ok = unsafe {
        PeekNamedPipe(
            pipe.as_raw_handle(),
            std::ptr::null_mut(),
            0,
            std::ptr::null_mut(),
            &mut available,
            std::ptr::null_mut(),
        )
    };
    if ok == 0 { Err(std::io::Error::last_os_error()) } else { Ok(available) }
}

/// Whether Windows says this session is locked (`Some(true)`), unlocked
/// (`Some(false)`), or unknown (`None`), without counting a UAC prompt as locked.
pub fn session_lock_state() -> Option<bool> {
    unlock::this_session_lock_state()
}

/// Whether the session is locked: another desktop takes the input then.
#[allow(unsafe_code)]
pub fn session_locked() -> bool {
    #[link(name = "user32")]
    unsafe extern "system" {
        fn OpenInputDesktop(flags: u32, inherit: i32, access: u32) -> isize;
        fn SwitchDesktop(desktop: isize) -> i32;
        fn CloseDesktop(desktop: isize) -> i32;
    }
    const DESKTOP_SWITCHDESKTOP: u32 = 0x0100;
    // SAFETY: plain calls; the handle is checked, used here and closed.
    unsafe {
        let desktop = OpenInputDesktop(0, 0, DESKTOP_SWITCHDESKTOP);
        if desktop == 0 {
            return true;
        }
        let ours = SwitchDesktop(desktop) != 0;
        CloseDesktop(desktop);
        !ours
    }
}

/// Whether this PC runs on a battery (so phones can show a laptop).
#[allow(unsafe_code)]
pub fn is_laptop() -> bool {
    let mut status = SYSTEM_POWER_STATUS::default();
    // SAFETY: status is a live, writable struct.
    let ok = unsafe { GetSystemPowerStatus(&mut status) }.is_ok();
    // 128 = "no system battery", 255 = unknown.
    ok && status.BatteryFlag != 128 && status.BatteryFlag != 255
}

/// Whether this PC runs on its battery right now (unplugged).
#[allow(unsafe_code)]
pub fn on_battery() -> bool {
    let mut status = SYSTEM_POWER_STATUS::default();
    // SAFETY: status is a live, writable struct.
    let ok = unsafe { GetSystemPowerStatus(&mut status) }.is_ok();
    // ACLineStatus: 0 offline, 1 online, 255 unknown.
    ok && status.ACLineStatus == 0
}

/// Whether battery saver (energy saver on Windows 11) is on: decorative
/// animation should rest.
#[allow(unsafe_code)]
pub fn power_saver() -> bool {
    let mut status = SYSTEM_POWER_STATUS::default();
    // SAFETY: status is a live, writable struct.
    let ok = unsafe { GetSystemPowerStatus(&mut status) }.is_ok();
    ok && status.SystemStatusFlag == 1
}

/// Whether Windows is set to dark mode for apps.
pub fn system_dark() -> bool {
    reg_dword(
        HKEY_CURRENT_USER,
        r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize",
        "AppsUseLightTheme",
    ) == Some(0)
}

/// Whether the taskbar is light (Windows mode set to Light), for a
/// one-colour tray icon that has to stand out on it.
pub fn taskbar_light() -> bool {
    reg_dword(
        HKEY_CURRENT_USER,
        r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize",
        "SystemUsesLightTheme",
    ) == Some(1)
}

/// The text colour of the high contrast theme, as RGB, while one is on: the
/// tray draws its one-colour glyph in it.
pub fn high_contrast_ink() -> Option<[u8; 3]> {
    high_contrast_colors().map(|colors| colors.text)
}

/// A high contrast theme's own colours, as RGB: the app draws with these
/// alone while one is on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ContrastColors {
    pub window: [u8; 3],
    pub text: [u8; 3],
    pub highlight: [u8; 3],
    pub highlight_text: [u8; 3],
    pub link: [u8; 3],
}

/// The colours of the high contrast theme while one is on.
#[allow(unsafe_code)]
pub fn high_contrast_colors() -> Option<ContrastColors> {
    let mut contrast =
        HIGHCONTRASTW { cbSize: std::mem::size_of::<HIGHCONTRASTW>() as u32, ..Default::default() };
    // SAFETY: SPI_GETHIGHCONTRAST fills the HIGHCONTRASTW whose size cbSize gives.
    let ok = unsafe {
        SystemParametersInfoW(
            SPI_GETHIGHCONTRAST,
            contrast.cbSize,
            Some(std::ptr::from_mut(&mut contrast).cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
    }
    .is_ok();
    if !ok || !contrast.dwFlags.contains(HCF_HIGHCONTRASTON) {
        return None;
    }
    // SAFETY: GetSysColor has no preconditions.
    let color = |index| colorref_rgb(unsafe { GetSysColor(index) });
    Some(ContrastColors {
        window: color(COLOR_WINDOW),
        text: color(COLOR_WINDOWTEXT),
        highlight: color(COLOR_HIGHLIGHT),
        highlight_text: color(COLOR_HIGHLIGHTTEXT),
        link: color(COLOR_HOTLIGHT),
    })
}

/// A COLORREF (0x00BBGGRR) as RGB.
fn colorref_rgb(color: u32) -> [u8; 3] {
    [(color & 0xFF) as u8, ((color >> 8) & 0xFF) as u8, ((color >> 16) & 0xFF) as u8]
}

/// Whether this session is shown over Remote Desktop.
#[allow(unsafe_code)]
pub fn remote_session() -> bool {
    // SAFETY: reads a number; no pointers.
    unsafe { GetSystemMetrics(SM_REMOTESESSION) != 0 }
}

/// Whether the user turned off animations in Windows settings.
#[allow(unsafe_code)]
pub fn reduce_motion() -> bool {
    let mut enabled = BOOL(1);
    // SAFETY: SPI_GETCLIENTAREAANIMATION writes a BOOL to the given pointer.
    let ok = unsafe {
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            Some(std::ptr::from_mut(&mut enabled).cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
    }
    .is_ok();
    ok && !enabled.as_bool()
}

/// The primary display's work area (the screen minus the taskbar), in physical pixels:
/// `(left, top, width, height)`. Qt only reports its size, not where it starts.
#[allow(unsafe_code)]
pub fn work_area() -> Option<(i32, i32, i32, i32)> {
    let mut rect = windows::Win32::Foundation::RECT::default();
    // SAFETY: SPI_GETWORKAREA writes a RECT to the given pointer.
    unsafe {
        SystemParametersInfoW(
            windows::Win32::UI::WindowsAndMessaging::SPI_GETWORKAREA,
            0,
            Some(std::ptr::from_mut(&mut rect).cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
    }
    .ok()?;
    (rect.right > rect.left && rect.bottom > rect.top).then_some((
        rect.left,
        rect.top,
        rect.right - rect.left,
        rect.bottom - rect.top,
    ))
}

/// How far this PC's time zone is from UTC at `at_ms` (Unix milliseconds),
/// daylight saving included; 0 when Windows can't say.
#[allow(unsafe_code)]
pub fn local_offset_ms(at_ms: i64) -> i64 {
    use windows::Win32::{
        Foundation::{FILETIME, SYSTEMTIME},
        System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime},
    };
    // FILETIME counts 100 ns from 1601-01-01.
    let ticks = (at_ms.max(0) as u64).saturating_mul(10_000).saturating_add(116_444_736_000_000_000);
    let ft = FILETIME { dwLowDateTime: ticks as u32, dwHighDateTime: (ticks >> 32) as u32 };
    let mut utc = SYSTEMTIME::default();
    let mut local = SYSTEMTIME::default();
    // SAFETY: valid, initialized structs on the stack; no time zone means this PC's.
    let ok = unsafe {
        FileTimeToSystemTime(&ft, &mut utc).is_ok()
            && SystemTimeToTzSpecificLocalTime(None, &utc, &mut local).is_ok()
    };
    if !ok {
        return 0;
    }
    let minutes = |t: &SYSTEMTIME| i64::from(t.wHour) * 60 + i64::from(t.wMinute);
    let mut diff = minutes(&local) - minutes(&utc);
    // Across midnight the calendar day differs too.
    if local.wDay != utc.wDay {
        diff += if (local.wYear, local.wMonth, local.wDay) > (utc.wYear, utc.wMonth, utc.wDay) {
            1_440
        } else {
            -1_440
        };
    }
    diff * 60_000
}

/// Free bytes on the drive holding `path`, if Windows can say.
#[allow(unsafe_code)]
pub fn free_space(path: &std::path::Path) -> Option<u64> {
    use windows::{Win32::Storage::FileSystem::GetDiskFreeSpaceExW, core::HSTRING};
    let mut free = 0u64;
    // SAFETY: a valid path string and an out pointer to a local.
    unsafe { GetDiskFreeSpaceExW(&HSTRING::from(path.as_os_str()), Some(&mut free), None, None) }
        .ok()
        .map(|()| free)
}

/// Fills `buf` from the system-preferred cryptographic RNG (CNG). False on failure.
#[allow(unsafe_code)]
pub fn secure_random(buf: &mut [u8]) -> bool {
    use windows::Win32::Security::Cryptography::{BCRYPT_USE_SYSTEM_PREFERRED_RNG, BCryptGenRandom};
    // SAFETY: BCryptGenRandom writes exactly `buf.len()` bytes into `buf`.
    unsafe { BCryptGenRandom(None, buf, BCRYPT_USE_SYSTEM_PREFERRED_RNG) }.is_ok()
}

/// Keeps Windows' multithreaded COM apartment for as long as the app runs.
///
/// windows-rs caches each agile WinRT factory (the radios', for one) in a
/// static for the life of the process. A thread that set COM up only around
/// one call and then took it down again could be the last one in the
/// apartment, and ending the apartment can unload the factory's code, so the
/// next call through the cached factory read freed memory and the app
/// crashed (#1099, `Radio::GetRadiosAsync` under the Deck's live state).
/// Held for the whole run, the apartment never ends under a cached factory.
#[allow(unsafe_code)]
pub fn keep_mta() {
    use windows::Win32::System::Com::CoIncrementMTAUsage;
    static KEPT: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    KEPT.get_or_init(|| {
        // SAFETY: no arguments; the cookie is never handed back, which is
        // what keeps the apartment for the rest of the process.
        match unsafe { CoIncrementMTAUsage() } {
            Ok(_cookie) => true,
            Err(e) => {
                tracing::warn!(error = %e, "can't keep COM's multithreaded apartment");
                false
            }
        }
    });
}

/// Runs `f` with COM available on this thread.
#[allow(unsafe_code)]
pub fn with_com<T>(f: impl FnOnce() -> T) -> T {
    // SAFETY: balanced below; if the thread already has COM in another mode
    // (RPC_E_CHANGED_MODE), it's usable as is and isn't uninitialized here.
    let initialized = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.is_ok();
    let result = f();
    if initialized {
        // SAFETY: pairs with the successful CoInitializeEx above.
        unsafe { CoUninitialize() };
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn this_pc_says_the_same_id_each_time() {
        let id = computer_id();
        assert!(id.as_ref().is_none_or(|id| id.len() == 32 && id.bytes().all(|b| b.is_ascii_hexdigit())));
        assert_eq!(id, computer_id());
    }

    #[test]
    fn a_colorref_is_blue_green_red() {
        assert_eq!(colorref_rgb(0x00FF_8040), [0x40, 0x80, 0xFF]);
        assert_eq!(colorref_rgb(0x00FF_FFFF), [0xFF, 0xFF, 0xFF]);
    }

    #[test]
    fn the_accent_is_windows_dark1_in_light_mode_and_light2_in_dark() {
        // Windows' default blue AccentPalette: Light3, Light2, Light1, Accent, Dark1, Dark2, Dark3, unused.
        let colors: [[u8; 3]; 8] = [
            [0x99, 0xEB, 0xFF],
            [0x4C, 0xC2, 0xFF],
            [0x00, 0x91, 0xF8],
            [0x00, 0x78, 0xD4],
            [0x00, 0x5F, 0xB8],
            [0x00, 0x3D, 0x92],
            [0x00, 0x19, 0x68],
            [0x88, 0x17, 0x98],
        ];
        let mut palette = [0u8; 32];
        for (i, c) in colors.iter().enumerate() {
            palette[i * 4..i * 4 + 3].copy_from_slice(c);
            palette[i * 4 + 3] = 0xFF;
        }
        assert_eq!(accent_from_palette(&palette), ([0x00, 0x5F, 0xB8], [0x4C, 0xC2, 0xFF]));
    }

    #[test]
    fn reads_the_windows_version() {
        let version = os_version();
        let parts: Vec<&str> = version.split('.').collect();
        assert_eq!(parts.len(), 3, "{version}");
        // Any real build number; Windows 10 (19041+) runs the app too.
        assert!(parts[2].parse::<u32>().unwrap() >= 10240, "not a Windows 10 or 11 build: {version}");
    }
}
