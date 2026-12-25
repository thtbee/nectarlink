// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::*;

/// Cached display name and PNG data-URL icon for a Windows executable, keyed
/// by lowercase executable file name.
#[derive(Clone)]
pub(super) struct CachedAppInfo {
    pub(super) name: String,
    icon: String,
}

static APP_INFO_CACHE: Mutex<Option<HashMap<String, CachedAppInfo>>> = Mutex::new(None);

/// Full executable path of the window that owns the clipboard now, or `None`
/// when Windows reports no owner or the owning process can't be queried.
pub(super) fn clipboard_owner_path() -> Option<String> {
    // SAFETY: GetClipboardOwner has no preconditions; no owner returns Err or NULL.
    let owner = unsafe { GetClipboardOwner() }.ok()?;
    if owner.is_invalid() {
        return None;
    }
    window_process_path(owner)
}

/// Full executable path of the process `hwnd` belongs to, or `None` when it
/// can't be queried.
pub(in super::super) fn window_process_path(hwnd: HWND) -> Option<String> {
    let mut pid = 0u32;
    // SAFETY: queries the owning process of a window handle; a stale handle gives 0.
    unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
    if pid == 0 {
        return None;
    }
    process_image_path(pid)
}

pub(super) fn process_image_path(pid: u32) -> Option<String> {
    // SAFETY: plain process query; the handle is closed below.
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buffer = [0u16; 1024];
        let mut len = buffer.len() as u32;
        let ok = QueryFullProcessImageNameW(handle, PROCESS_NAME_WIN32, PWSTR(buffer.as_mut_ptr()), &mut len)
            .is_ok();
        let _ = CloseHandle(handle);
        ok.then(|| String::from_utf16_lossy(&buffer[..len as usize]))
    }
}

/// Whether the clipboard's current owner matches the user's exclusion list
/// (#1279). Skips all Win32 queries while the list is empty, and never
/// excludes when Windows reports no owner.
pub(super) fn is_owner_excluded() -> bool {
    if !crate::settings::has_clipboard_excluded_apps() {
        return false;
    }
    let excluded = crate::settings::clipboard_excluded_apps();
    let owner_path = clipboard_owner_path();
    crate::settings::is_excluded_owner(owner_path.as_deref(), &excluded)
}

/// Shell chrome window classes that shouldn't appear in the running-apps picker.
const PICKER_SKIP_CLASSES: &[&str] =
    &["Progman", "WorkerW", "Shell_TrayWnd", "Shell_SecondaryTrayWnd", "Windows.UI.Core.CoreWindow"];

fn is_picker_window(hwnd: HWND) -> bool {
    // SAFETY: plain read-only queries on a handle EnumWindows just supplied.
    unsafe {
        if !IsWindowVisible(hwnd).as_bool() {
            return false;
        }
        let mut cloaked = 0u32;
        let _ = DwmGetWindowAttribute(
            hwnd,
            DWMWA_CLOAKED,
            std::ptr::from_mut(&mut cloaked).cast(),
            std::mem::size_of::<u32>() as u32,
        );
        if cloaked != 0 {
            return false;
        }
        if GetWindow(hwnd, GW_OWNER).is_ok_and(|owner| !owner.is_invalid()) {
            return false;
        }
        let ex_style = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
        if ex_style & (WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE).0 != 0 {
            return false;
        }
        let mut title = [0u16; 64];
        if GetWindowTextW(hwnd, &mut title) <= 0 {
            return false;
        }
        let mut class = [0u16; 128];
        let class_len = GetClassNameW(hwnd, &mut class).max(0) as usize;
        let class_name = String::from_utf16_lossy(&class[..class_len]);
        !PICKER_SKIP_CLASSES.iter().any(|skip| skip.eq_ignore_ascii_case(&class_name))
    }
}

fn uwp_child_pid(frame: HWND, frame_pid: u32) -> Option<u32> {
    struct Search {
        frame_pid: u32,
        found: Option<u32>,
    }
    unsafe extern "system" fn each(child: HWND, param: LPARAM) -> BOOL {
        // SAFETY: `param` points to `Search` on the caller's stack for the call.
        let search = unsafe { &mut *(param.0 as *mut Search) };
        let mut pid = 0u32;
        // SAFETY: queries the child handle EnumChildWindows just supplied.
        unsafe { GetWindowThreadProcessId(child, Some(&mut pid)) };
        if pid != 0 && pid != search.frame_pid {
            search.found = Some(pid);
            return BOOL(0);
        }
        BOOL(1)
    }
    let mut search = Search { frame_pid, found: None };
    // SAFETY: `search` outlives EnumChildWindows; callback only reads/writes it.
    let _ = unsafe { EnumChildWindows(Some(frame), Some(each), LPARAM(&mut search as *mut Search as isize)) };
    search.found
}

fn exe_version_string(path: &str) -> Option<String> {
    let wide = HSTRING::from(path);
    let mut handle = 0u32;
    // SAFETY: GetFileVersionInfoSizeW reads a NUL-terminated path and writes `handle`.
    let size = unsafe { GetFileVersionInfoSizeW(&wide, Some(&mut handle)) };
    if size == 0 || size > 4 * 1024 * 1024 {
        return None;
    }
    let mut data = vec![0u8; size as usize];
    // SAFETY: `data` has `size` writable bytes.
    unsafe { GetFileVersionInfoW(&wide, Some(handle), size, data.as_mut_ptr().cast()) }.ok()?;

    let mut trans_ptr: *mut core::ffi::c_void = std::ptr::null_mut();
    let mut trans_len = 0u32;
    // SAFETY: `VerQueryValueW` returns a pointer into `data` valid while `data` lives.
    let (lang, cp) = if unsafe {
        VerQueryValueW(data.as_ptr().cast(), w!(r"\VarFileInfo\Translation"), &mut trans_ptr, &mut trans_len)
    }
    .as_bool()
        && !trans_ptr.is_null()
        && trans_len >= 4
    {
        // SAFETY: `trans_ptr` points to at least 4 readable bytes inside `data`.
        let bytes = unsafe { std::slice::from_raw_parts(trans_ptr.cast::<u8>(), 4) };
        (u16::from_le_bytes([bytes[0], bytes[1]]), u16::from_le_bytes([bytes[2], bytes[3]]))
    } else {
        (0x0409u16, 0x04B0u16)
    };

    for field in ["FileDescription", "ProductName"] {
        let query = HSTRING::from(format!(r"\StringFileInfo\{lang:04x}{cp:04x}\{field}"));
        let mut val_ptr: *mut core::ffi::c_void = std::ptr::null_mut();
        let mut val_len = 0u32;
        // SAFETY: `VerQueryValueW` returns a pointer into `data` of `val_len` UTF-16 units.
        let ok =
            unsafe { VerQueryValueW(data.as_ptr().cast(), &query, &mut val_ptr, &mut val_len) }.as_bool();
        if ok && !val_ptr.is_null() && val_len > 0 {
            // Never past the end of `data`: the length is what the program's file says.
            let start = (val_ptr as usize).saturating_sub(data.as_ptr() as usize);
            let byte_len = (val_len as usize).saturating_mul(2).min(data.len().saturating_sub(start));
            // SAFETY: `val_ptr` points into `data`, with at least `byte_len` bytes left in it.
            let raw = unsafe { std::slice::from_raw_parts(val_ptr.cast::<u8>(), byte_len) };
            let units: Vec<u16> = raw.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect();
            let end = units.iter().position(|&c| c == 0).unwrap_or(units.len());
            let text = String::from_utf16_lossy(&units[..end]);
            let trimmed = text.trim();
            if !trimmed.is_empty() && !trimmed.chars().any(char::is_control) {
                return Some(trimmed.to_owned());
            }
        }
    }
    None
}

fn exe_icon_data_url(path: &str) -> String {
    let mut info = SHFILEINFOW::default();
    let wide = HSTRING::from(path);
    // SAFETY: SHGetFileInfoW fills `info`; any returned HICON is encoded and destroyed below.
    let ok = unsafe {
        SHGetFileInfoW(
            &wide,
            FILE_FLAGS_AND_ATTRIBUTES(0),
            Some(&mut info),
            std::mem::size_of::<SHFILEINFOW>() as u32,
            SHGFI_ICON | SHGFI_LARGEICON,
        )
    };
    if ok == 0 || info.hIcon.is_invalid() {
        return String::new();
    }
    let encoded = super::image::encode_hicon_png(info.hIcon).ok();
    // SAFETY: we own the HICON returned by SHGetFileInfoW(SHGFI_ICON).
    unsafe {
        let _ = DestroyIcon(info.hIcon);
    }
    encoded
        .filter(|png| !png.is_empty())
        .map(|png| format!("data:image/png;base64,{}", data_encoding::BASE64.encode(&png)))
        .unwrap_or_default()
}

fn load_app_info(exe: &str, path: &str) -> CachedAppInfo {
    let key = exe.to_ascii_lowercase();
    if let Some(cached) =
        APP_INFO_CACHE.lock().unwrap_or_else(|e| e.into_inner()).as_ref().and_then(|m| m.get(&key).cloned())
    {
        return cached;
    }
    let name = exe_version_string(path).unwrap_or_else(|| crate::clipboard::display_name_from_exe(exe));
    let icon = exe_icon_data_url(path);
    let info = CachedAppInfo { name, icon };
    APP_INFO_CACHE
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get_or_insert_with(HashMap::new)
        .insert(key, info.clone());
    info
}

/// Remembers a browsed `.exe` path so its display name and icon show right away.
pub fn remember_app_path(path: &Path) {
    if !path.is_file() {
        return;
    }
    let raw = path.to_string_lossy();
    let Some(exe) = crate::settings::executable_name(&raw) else {
        return;
    };
    super::with_com(|| {
        let _ = load_app_info(exe, &raw);
    });
}

fn app_paths_lookup(exe: &str) -> Option<String> {
    let subkey = format!(r"SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths\{exe}");
    for root in [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE] {
        if let Some(val) = super::reg_string(root, &subkey, "") {
            let trimmed = val.trim().trim_matches('"');
            if !trimmed.is_empty() && Path::new(trimmed).is_file() {
                return Some(trimmed.to_owned());
            }
        }
    }
    None
}

/// Lists apps currently running with visible windows on this PC, deduplicated
/// by executable file name and sorted by display name.
pub fn running_windowed_apps() -> Vec<crate::clipboard::ExcludedAppEntry> {
    unsafe extern "system" fn each(hwnd: HWND, found: LPARAM) -> BOOL {
        // SAFETY: `found` is the Vec passed to EnumWindows below, alive for the call.
        let found = unsafe { &mut *(found.0 as *mut Vec<HWND>) };
        found.push(hwnd);
        BOOL(1)
    }
    let mut handles: Vec<HWND> = Vec::new();
    // SAFETY: the callback only pushes to `handles`, which outlives EnumWindows.
    let _ = unsafe { EnumWindows(Some(each), LPARAM(&mut handles as *mut Vec<HWND> as isize)) };

    let own_pid = std::process::id();
    let mut seen: HashMap<String, (String, String)> = HashMap::new();
    for hwnd in handles {
        if !is_picker_window(hwnd) {
            continue;
        }
        let mut pid = 0u32;
        // SAFETY: plain query on a handle EnumWindows just supplied.
        unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
        if pid == 0 || pid == own_pid {
            continue;
        }
        let Some(mut path) = process_image_path(pid) else {
            continue;
        };
        let Some(mut exe) = crate::settings::executable_name(&path).map(str::to_owned) else {
            continue;
        };
        if exe.eq_ignore_ascii_case("ApplicationFrameHost.exe") {
            let Some(child_pid) = uwp_child_pid(hwnd, pid) else {
                continue;
            };
            let Some(child_path) = process_image_path(child_pid) else {
                continue;
            };
            let Some(child_exe) = crate::settings::executable_name(&child_path).map(str::to_owned) else {
                continue;
            };
            path = child_path;
            exe = child_exe;
        }
        let key = exe.to_ascii_lowercase();
        seen.entry(key).or_insert((exe, path));
    }

    let mut entries: Vec<crate::clipboard::ExcludedAppEntry> = super::with_com(|| {
        seen.into_values()
            .map(|(exe, path)| {
                let info = load_app_info(&exe, &path);
                crate::clipboard::ExcludedAppEntry {
                    exe,
                    name: info.name,
                    icon: info.icon,
                    mode: String::new(),
                }
            })
            .collect()
    });
    entries.sort_by(|a, b| {
        a.name
            .to_lowercase()
            .cmp(&b.name.to_lowercase())
            .then_with(|| a.exe.to_ascii_lowercase().cmp(&b.exe.to_ascii_lowercase()))
    });
    entries
}

/// Builds UI entries (`{ exe, name, icon, mode }`) for saved excluded app names.
/// When `lookup_icons` is false (startup), skips Shell/registry I/O.
pub fn describe_excluded_apps(
    items: &[(String, &str)],
    lookup_icons: bool,
) -> Vec<crate::clipboard::ExcludedAppEntry> {
    if !lookup_icons {
        return items
            .iter()
            .map(|(exe, mode)| crate::clipboard::ExcludedAppEntry {
                exe: exe.clone(),
                name: crate::clipboard::display_name_from_exe(exe),
                icon: String::new(),
                mode: (*mode).to_owned(),
            })
            .collect();
    }
    super::with_com(|| {
        items
            .iter()
            .map(|(exe, mode)| {
                let key = exe.to_ascii_lowercase();
                if let Some(cached) = APP_INFO_CACHE
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .as_ref()
                    .and_then(|m| m.get(&key).cloned())
                {
                    return crate::clipboard::ExcludedAppEntry {
                        exe: exe.clone(),
                        name: cached.name,
                        icon: cached.icon,
                        mode: (*mode).to_owned(),
                    };
                }
                if let Some(path) = app_paths_lookup(exe) {
                    let info = load_app_info(exe, &path);
                    return crate::clipboard::ExcludedAppEntry {
                        exe: exe.clone(),
                        name: info.name,
                        icon: info.icon,
                        mode: (*mode).to_owned(),
                    };
                }
                crate::clipboard::ExcludedAppEntry {
                    exe: exe.clone(),
                    name: crate::clipboard::display_name_from_exe(exe),
                    icon: String::new(),
                    mode: (*mode).to_owned(),
                }
            })
            .collect()
    })
}
