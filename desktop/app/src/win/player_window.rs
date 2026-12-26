// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! The app behind one of this PC's media sessions, for Open the player's app
//! (#868, #1157): its processes, found from the session's app ID (a packaged
//! app's ID, an executable's name or path, or a name the app chose for
//! itself), and the window to bring up. A player that hides in the
//! notification area (AIMP, Spotifast) has no visible window: its hidden
//! main window is shown again, and failing that the caller starts the app
//! again, which brings up the running copy of an app that only runs once.
//!
//! Window titles are read to pick the window that plays, never logged.

#![allow(unsafe_code)]

use std::collections::HashMap;

use windows::{
    Win32::{
        Foundation::{CloseHandle, HANDLE, HWND, LPARAM},
        Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute},
        Storage::Packaging::Appx::GetApplicationUserModelId,
        System::{
            Diagnostics::ToolHelp::{
                CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW,
                TH32CS_SNAPPROCESS,
            },
            Threading::{
                OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
                QueryFullProcessImageNameW,
            },
        },
        UI::WindowsAndMessaging::{
            ASFW_ANY, AllowSetForegroundWindow, EnumWindows, GW_OWNER, GWL_EXSTYLE, GWL_STYLE, GetClassNameW,
            GetForegroundWindow, GetWindow, GetWindowLongW, GetWindowPlacement, GetWindowTextW,
            GetWindowThreadProcessId, IsIconic, IsWindowVisible, SW_RESTORE, SW_SHOW, ShowWindowAsync,
            WINDOWPLACEMENT, WS_CAPTION, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
        },
    },
    core::{BOOL, PWSTR},
};

/// The smallest a hidden window can be, when restored, to be taken for an
/// app's main window: an app's hidden helper windows are tiny or empty.
const MIN_HIDDEN_SIZE: (i32, i32) = (200, 120);
/// The smallest a shown window can be to be brought to the front.
const MIN_SHOWN_SIZE: (i32, i32) = (32, 16);

/// Window classes that are never an app's main window, shown or hidden:
/// Delphi's application window (AIMP has one, 0 by 0), a UWP app's inner
/// window (its frame belongs to another process), input method and GDI+
/// helpers, and Chromium's hidden ones.
const NOT_MAIN: &[&str] = &[
    "TApplication",
    "Windows.UI.Core.CoreWindow",
    "IME",
    "MSCTFIME UI",
    "GDI+ Window",
    "tooltips_class32",
    "Chrome_WidgetWin_0",
];

/// Words in a desktop app's chosen ID that don't name its program
/// (`com.squirrel.Spotifast.Spotifast`).
const GENERIC_ID_WORDS: &[&str] =
    &["com", "org", "net", "app", "apps", "desktop", "squirrel", "electron", "github", "windows", "exe"];

/// What a session's app ID says about the program behind it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Wanted {
    /// A packaged app's ID (`Family_hash!App`), compared to its process's own.
    pub package: Option<String>,
    /// Executable file names, lowercase (`aimp.exe`).
    pub programs: Vec<String>,
    /// The executable's full path, when the ID is one.
    pub path: Option<String>,
}

/// What the session's app ID `aumid` says about its program.
pub fn wanted(aumid: &str) -> Wanted {
    let id = super::media_sessions::strip_instance_suffix(aumid.trim());
    if id.contains('!') {
        return Wanted { package: Some(id.to_owned()), ..Wanted::default() };
    }
    let lower = id.to_ascii_lowercase();
    let is_path = lower.contains(['\\', '/']);
    let path = (is_path && lower.ends_with(".exe")).then(|| id.to_owned());
    let mut programs = super::browser::programs_for(id);
    if !is_path && !lower.ends_with(".exe") {
        // A name the app chose for itself: "Spotifast", or the words of
        // "com.squirrel.Spotifast.Spotifast", may be its program's name.
        for word in lower.split(['.', ' ', '_']) {
            let word = word.trim();
            if word.chars().count() >= 3 && !GENERIC_ID_WORDS.contains(&word) && !is_hex_hash(word) {
                programs.push(format!("{word}.exe"));
            }
        }
    }
    let mut seen = Vec::new();
    programs.retain(|p| {
        let new = !seen.contains(p);
        seen.push(p.clone());
        new
    });
    Wanted { package: None, programs, path }
}

/// A browser's hashed ID (`308046B0AF4A39CB`) names no program.
fn is_hex_hash(word: &str) -> bool {
    word.len() >= 8 && word.chars().all(|c| c.is_ascii_hexdigit())
}

/// Whether a process is the wanted program: by its packaged app's ID for a
/// packaged app, else by its executable's path or file name. `program` is
/// the file name, lowercase; `package` the process's packaged app ID.
pub fn is_wanted(wanted: &Wanted, program: &str, path: &str, package: Option<&str>) -> bool {
    if let Some(id) = &wanted.package {
        return package.is_some_and(|p| p.eq_ignore_ascii_case(id));
    }
    wanted.path.as_deref().is_some_and(|p| p.eq_ignore_ascii_case(path))
        || wanted.programs.iter().any(|p| p == program)
}

/// One top-level window of the player, as `choose` needs it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WindowInfo {
    pub hwnd: isize,
    pub title: String,
    pub class: String,
    pub visible: bool,
    /// Hidden by DWM: a suspended app's or one on another virtual desktop.
    pub cloaked: bool,
    /// It belongs to another window (a dialog, a popup).
    pub owned: bool,
    /// A tool or no-activate window: never an app's main window.
    pub tool: bool,
    /// It has a title bar.
    pub caption: bool,
    /// Its size when restored, in pixels.
    pub size: (i32, i32),
}

/// How to bring the player's window up.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Bring {
    /// A shown (maybe minimized) window: to the front.
    Front(isize),
    /// A hidden one, the app in the notification area: shown again.
    Restore(isize),
}

fn is_main_class(class: &str) -> bool {
    !NOT_MAIN.iter().any(|c| c.eq_ignore_ascii_case(class))
}

fn fits(size: (i32, i32), min: (i32, i32)) -> bool {
    size.0 >= min.0 && size.1 >= min.1
}

/// The window to bring up among the player's top-level windows (front to
/// back): a shown one first, one whose title has the media's `title` in it
/// before the frontmost; else a hidden main window, by the same order. A
/// hidden window must look like a main window: a title bar and a title, no
/// owner, a real size.
pub fn choose(windows: &[WindowInfo], title: &str) -> Option<Bring> {
    let wanted = title.trim().to_lowercase();
    let shown: Vec<&WindowInfo> = windows
        .iter()
        .filter(|w| {
            w.visible
                && !w.cloaked
                && !w.owned
                && !w.tool
                && is_main_class(&w.class)
                && fits(w.size, MIN_SHOWN_SIZE)
        })
        .collect();
    if let Some(w) = prefer(&shown, &wanted) {
        return Some(Bring::Front(w.hwnd));
    }
    let hidden: Vec<&WindowInfo> = windows
        .iter()
        .filter(|w| {
            !w.visible
                && !w.owned
                && !w.tool
                && w.caption
                && !w.title.trim().is_empty()
                && is_main_class(&w.class)
                && fits(w.size, MIN_HIDDEN_SIZE)
        })
        .collect();
    prefer(&hidden, &wanted).map(|w| Bring::Restore(w.hwnd))
}

fn prefer<'a>(list: &[&'a WindowInfo], wanted: &str) -> Option<&'a WindowInfo> {
    list.iter()
        .copied()
        .find(|w| !wanted.is_empty() && w.title.to_lowercase().contains(wanted))
        .or_else(|| list.first().copied())
}

/// The player's windows and one of its processes.
#[derive(Debug, Default)]
pub struct Found {
    /// Its top-level windows, front to back, hidden ones too.
    pub windows: Vec<WindowInfo>,
    /// One of its processes and that process's executable, if any runs.
    pub process: Option<(u32, String)>,
}

/// A process's executable path and file name (lowercase), and its packaged
/// app ID when asked for.
struct Process {
    path: String,
    program: String,
    package: Option<String>,
}

/// Finds the program behind session app ID `aumid`: its windows and a
/// process of it.
pub fn find(aumid: &str) -> Found {
    let wanted = wanted(aumid);
    let own = std::process::id();
    let mut processes: HashMap<u32, Option<Process>> = HashMap::new();
    let mut found = Found::default();
    for hwnd in top_level_windows() {
        let mut pid = 0u32;
        // SAFETY: queries the owner of a handle EnumWindows just gave; a stale one gives 0.
        unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
        if pid == 0 || pid == own {
            continue;
        }
        let Some(process) =
            processes.entry(pid).or_insert_with(|| read_process(pid, wanted.package.is_some()))
        else {
            continue;
        };
        if !is_wanted(&wanted, &process.program, &process.path, process.package.as_deref()) {
            continue;
        }
        if found.process.is_none() {
            found.process = Some((pid, process.path.clone()));
        }
        found.windows.push(window_info(hwnd));
    }
    if found.process.is_none() && wanted.package.is_none() {
        found.process = running(&wanted, own);
    }
    found
}

/// Brings `bring` up and tries to put it in front. Returns whether the
/// window shows, and whether it's in front (Windows may keep another app
/// in front and flash this one's taskbar button instead).
pub fn bring_up(bring: Bring) -> (bool, bool) {
    let raw = match bring {
        Bring::Front(raw) => raw,
        Bring::Restore(raw) => {
            let hwnd = HWND(raw as *mut _);
            // SAFETY: shows another app's hidden window; a stale handle just fails.
            unsafe {
                let how = if IsIconic(hwnd).as_bool() { SW_RESTORE } else { SW_SHOW };
                // Not waited for: a player that hangs would hold this up.
                let _ = ShowWindowAsync(hwnd, how);
            }
            raw
        }
    };
    let shows = super::tray::focus_window(raw);
    // SAFETY: plain query.
    let front = shows && unsafe { GetForegroundWindow() } == HWND(raw as *mut _);
    (shows, front)
}

/// Lets the running player (`pid`) and whatever this app starts come to the
/// front, as this app may: the user just asked for it here.
pub fn allow_front(pid: Option<u32>) {
    // SAFETY: plain calls; they fail harmlessly when this app can't pass the right on.
    unsafe {
        if let Some(pid) = pid {
            let _ = AllowSetForegroundWindow(pid);
        }
        let _ = AllowSetForegroundWindow(ASFW_ANY);
    }
}

fn top_level_windows() -> Vec<HWND> {
    unsafe extern "system" fn each(hwnd: HWND, found: LPARAM) -> BOOL {
        // SAFETY: `found` is the Vec passed to EnumWindows below, alive for the call.
        let found = unsafe { &mut *(found.0 as *mut Vec<HWND>) };
        found.push(hwnd);
        BOOL(1)
    }
    let mut handles: Vec<HWND> = Vec::new();
    // SAFETY: the callback only pushes to `handles`, which outlives the call.
    let _ = unsafe { EnumWindows(Some(each), LPARAM(&mut handles as *mut Vec<HWND> as isize)) };
    handles
}

fn window_info(hwnd: HWND) -> WindowInfo {
    let mut title = [0u16; 512];
    let mut class = [0u16; 128];
    let mut placement = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
    let mut cloaked = 0u32;
    // SAFETY: plain queries on a window handle (a stale one just fails); the
    // buffers' lengths bound what's written.
    unsafe {
        let title_len = GetWindowTextW(hwnd, &mut title).max(0) as usize;
        let class_len = GetClassNameW(hwnd, &mut class).max(0) as usize;
        let style = GetWindowLongW(hwnd, GWL_STYLE) as u32;
        let ex_style = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
        let _ = DwmGetWindowAttribute(
            hwnd,
            DWMWA_CLOAKED,
            (&mut cloaked as *mut u32).cast(),
            size_of::<u32>() as u32,
        );
        let size = if GetWindowPlacement(hwnd, &mut placement).is_ok() {
            let r = placement.rcNormalPosition;
            (r.right - r.left, r.bottom - r.top)
        } else {
            (0, 0)
        };
        WindowInfo {
            hwnd: hwnd.0 as isize,
            title: String::from_utf16_lossy(&title[..title_len]),
            class: String::from_utf16_lossy(&class[..class_len]),
            visible: IsWindowVisible(hwnd).as_bool(),
            cloaked: cloaked != 0,
            owned: GetWindow(hwnd, GW_OWNER).is_ok_and(|owner| !owner.is_invalid()),
            tool: ex_style & (WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE).0 != 0,
            caption: style & WS_CAPTION.0 == WS_CAPTION.0,
            size,
        }
    }
}

/// A process's executable, and with `package` its packaged app ID.
fn read_process(pid: u32, package: bool) -> Option<Process> {
    // SAFETY: plain process queries; the handle is closed below.
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let path = image_path(handle);
        let package = if package { package_id(handle) } else { None };
        let _ = CloseHandle(handle);
        let path = path?;
        let program = path.rsplit('\\').next().unwrap_or(&path).to_ascii_lowercase();
        Some(Process { path, program, package })
    }
}

/// # Safety
/// `handle` is an open process handle with query rights.
unsafe fn image_path(handle: HANDLE) -> Option<String> {
    let mut buffer = [0u16; 1024];
    let mut len = buffer.len() as u32;
    // SAFETY: the buffer's length is passed and bounds what's written.
    unsafe { QueryFullProcessImageNameW(handle, PROCESS_NAME_WIN32, PWSTR(buffer.as_mut_ptr()), &mut len) }
        .ok()?;
    Some(String::from_utf16_lossy(&buffer[..len as usize]))
}

/// # Safety
/// `handle` is an open process handle with query rights.
unsafe fn package_id(handle: HANDLE) -> Option<String> {
    let mut buffer = [0u16; 256];
    let mut len = buffer.len() as u32;
    // SAFETY: the buffer's length is passed and bounds what's written; an
    // unpackaged process just returns an error.
    let status = unsafe { GetApplicationUserModelId(handle, &mut len, Some(PWSTR(buffer.as_mut_ptr()))) };
    if !status.is_ok() {
        return None;
    }
    let len = (len as usize).min(buffer.len());
    let id = String::from_utf16_lossy(&buffer[..len]);
    let id = id.trim_end_matches('\0');
    (!id.is_empty()).then(|| id.to_owned())
}

/// A running process of the wanted program with no top-level window, and
/// its executable. Only processes whose file name could be it are opened.
fn running(wanted: &Wanted, own: u32) -> Option<(u32, String)> {
    let path_name =
        wanted.path.as_deref().map(|p| p.rsplit(['\\', '/']).next().unwrap_or(p).to_ascii_lowercase());
    // SAFETY: a process snapshot, walked and closed here.
    unsafe {
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0).ok()?;
        let mut entry = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut found = None;
        let mut more = Process32FirstW(snapshot, &mut entry).is_ok();
        while more {
            let pid = entry.th32ProcessID;
            let len = entry.szExeFile.iter().position(|&c| c == 0).unwrap_or(entry.szExeFile.len());
            let program = String::from_utf16_lossy(&entry.szExeFile[..len]).to_ascii_lowercase();
            let could_be = wanted.programs.contains(&program) || path_name.as_ref() == Some(&program);
            if could_be
                && pid != own
                && pid != 0
                && let Some(process) = read_process(pid, false)
                && is_wanted(wanted, &process.program, &process.path, None)
            {
                found = Some((pid, process.path));
                break;
            }
            more = Process32NextW(snapshot, &mut entry).is_ok();
        }
        let _ = CloseHandle(snapshot);
        found
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn window(hwnd: isize, title: &str, visible: bool) -> WindowInfo {
        WindowInfo {
            hwnd,
            title: title.into(),
            class: "MainWindow".into(),
            visible,
            cloaked: false,
            owned: false,
            tool: false,
            caption: true,
            size: (900, 600),
        }
    }

    #[test]
    fn the_app_id_names_the_program() {
        assert_eq!(wanted("AIMP.exe").programs, ["aimp.exe"]);
        let path = wanted(r"C:\Program Files\AIMP\AIMP.exe");
        assert_eq!(path.path.as_deref(), Some(r"C:\Program Files\AIMP\AIMP.exe"));
        assert!(path.programs.contains(&"aimp.exe".to_owned()));
        // A name the app chose for itself.
        assert!(wanted("Spotifast").programs.contains(&"spotifast.exe".to_owned()));
        assert!(wanted("com.squirrel.Spotifast.Spotifast").programs.contains(&"spotifast.exe".to_owned()));
        assert!(!wanted("com.squirrel.Spotifast.Spotifast").programs.contains(&"com.exe".to_owned()));
        // A second window of the same app.
        assert_eq!(wanted("mpc-be64.exe#2").programs, ["mpc-be64.exe"]);
        // A packaged app is matched by its ID, not a program.
        let packaged = wanted("SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify");
        assert_eq!(packaged.package.as_deref(), Some("SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify"));
        assert!(packaged.programs.is_empty());
        // A browser's hashed ID names no program of its own.
        assert!(!wanted("F0DC299D809B9700").programs.iter().any(|p| p.starts_with("f0dc")));
    }

    #[test]
    fn a_process_is_the_player_by_its_path_name_or_packaged_id() {
        let aimp = wanted(r"C:\Program Files\AIMP\AIMP.exe");
        assert!(is_wanted(&aimp, "aimp.exe", r"c:\program files\aimp\aimp.exe", None));
        assert!(is_wanted(&aimp, "aimp.exe", r"D:\Other\AIMP.exe", None), "by name too");
        assert!(!is_wanted(&aimp, "vlc.exe", r"C:\Program Files\VLC\vlc.exe", None));
        let packaged = wanted("SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify");
        assert!(is_wanted(
            &packaged,
            "spotify.exe",
            r"C:\x\Spotify.exe",
            Some("SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify")
        ));
        assert!(
            !is_wanted(&packaged, "spotify.exe", r"C:\x\Spotify.exe", None),
            "the desktop Spotify isn't the Store one"
        );
    }

    #[test]
    fn a_shown_window_comes_first_the_one_playing_before_the_frontmost() {
        let windows =
            [window(1, "Settings", true), window(2, "Song - Player", true), window(3, "Hidden", false)];
        assert_eq!(choose(&windows, "song"), Some(Bring::Front(2)));
        assert_eq!(choose(&windows, "something else"), Some(Bring::Front(1)));
        assert_eq!(choose(&windows, ""), Some(Bring::Front(1)));
    }

    #[test]
    fn a_player_in_the_notification_area_gets_its_hidden_main_window_back() {
        let tiny = WindowInfo { size: (0, 0), class: "TApplication".into(), ..window(1, "AIMP", false) };
        let helper = WindowInfo { caption: false, ..window(2, "helper", false) };
        let untitled = window(3, "", false);
        let main = window(4, "AIMP", false);
        let windows = [tiny, helper, untitled, main];
        assert_eq!(choose(&windows, "Clair de lune"), Some(Bring::Restore(4)));
        // Owned and tool windows are never main windows.
        let dialog = WindowInfo { owned: true, ..window(5, "Clair de lune", false) };
        let tool = WindowInfo { tool: true, ..window(6, "Clair de lune", false) };
        assert_eq!(choose(&[dialog, tool], "Clair de lune"), None);
        // A shown window still wins over a hidden one.
        assert_eq!(choose(&[window(7, "x", false), window(8, "y", true)], ""), Some(Bring::Front(8)));
    }

    #[test]
    fn helper_windows_that_show_are_not_brought_to_the_front() {
        let cloaked = WindowInfo { cloaked: true, ..window(1, "Player", true) };
        let tool = WindowInfo { tool: true, ..window(2, "Player", true) };
        let speck = WindowInfo { size: (1, 1), ..window(3, "Player", true) };
        let core = WindowInfo { class: "Windows.UI.Core.CoreWindow".into(), ..window(4, "Player", true) };
        assert_eq!(choose(&[cloaked, tool, speck, core], "Player"), None);
        // A small shown player (a mini skin) is still the player.
        let mini = WindowInfo { size: (300, 40), caption: false, ..window(5, "", true) };
        assert_eq!(choose(&[mini], "Player"), Some(Bring::Front(5)));
    }
}
