// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::*;

/// Returns true if `s` looks like an opaque hex hash (e.g. `F0DC299D809B9700`
/// or `308046B0AF4A39CB` used by Chromium/Gecko AUMIDs) or a raw GUID/CRX id.
pub(super) fn is_opaque_id(s: &str) -> bool {
    let trimmed = s.trim();
    if trimmed.is_empty() {
        return true;
    }
    if trimmed.len() >= 8
        && trimmed.chars().any(|c| c.is_ascii_digit())
        && trimmed.chars().all(|c| c.is_ascii_hexdigit() || c == '-')
    {
        return true;
    }
    let lower = trimmed.to_ascii_lowercase();
    lower.starts_with("_crx_")
        || lower.starts_with("crx_")
        || lower.starts_with('{')
        || lower.contains("._crx_")
}

/// Looks up `Software\Classes\AppUserModelId\<id>` (`DisplayName`) in the Windows Registry,
/// where unpackaged Win32 browsers (Chrome, Brave, Edge, Firefox, Zen) register their hashed AUMIDs.
fn registry_aumid_display_name(id: &str) -> Option<String> {
    use windows::Win32::System::Registry::{
        HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ, RegGetValueW,
    };
    let subkey = HSTRING::from(format!(r"Software\Classes\AppUserModelId\{id}"));
    let value_name = HSTRING::from("DisplayName");
    for root in [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE] {
        let mut buf = [0u16; 256];
        let mut byte_len = (buf.len() * 2) as u32;
        let status = unsafe {
            RegGetValueW(
                root,
                &subkey,
                &value_name,
                RRF_RT_REG_SZ,
                None,
                Some(buf.as_mut_ptr().cast()),
                Some(&mut byte_len),
            )
        };
        if status.is_ok() && byte_len >= 2 {
            let len = (byte_len as usize / 2).saturating_sub(1);
            let name = String::from_utf16_lossy(&buf[..len]).trim().to_owned();
            if !name.is_empty() && !name.starts_with('@') && !is_opaque_id(&name) {
                return Some(name);
            }
        }
    }
    None
}

static APP_NAME_CACHE: OnceLock<Mutex<HashMap<String, String>>> = OnceLock::new();

/// The app's name as Windows shows it, or a readable form of its ID (memoized per AUMID).
pub(super) fn app_name(id: &str) -> String {
    let cache = APP_NAME_CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Some(cached) = cache.lock().unwrap_or_else(|e| e.into_inner()).get(id).cloned() {
        return cached;
    }
    let resolved = (|| {
        let display = AppInfo::GetFromAppUserModelId(&HSTRING::from(id))
            .and_then(|info| info.DisplayInfo()?.DisplayName());
        if let Ok(name) = display {
            let name = name.to_string_lossy();
            if !name.trim().is_empty() && !is_opaque_id(&name) {
                return name;
            }
        }
        if let Some(reg_name) = registry_aumid_display_name(id) {
            return reg_name;
        }
        readable_name(id)
    })();
    cache.lock().unwrap_or_else(|e| e.into_inner()).insert(id.to_owned(), resolved.clone());
    resolved
}

/// "Spotify.exe" → "Spotify", `C:\…\vlc.exe` → "vlc", "Microsoft.ZuneMusic_8wekyb3d8bbwe!App" → "Media Player",
/// "F0DC299D809B9700" → "Browser".
pub(super) fn readable_name(id: &str) -> String {
    let id = id.rsplit(['\\', '/']).next().unwrap_or(id);
    let id = id.split('!').next().unwrap_or(id);
    let id = id.split("._crx_").next().unwrap_or(id);
    let base = id.split('_').next().unwrap_or(id);
    let base = base.strip_suffix(".exe").or_else(|| base.strip_suffix(".EXE")).unwrap_or(base);
    let base = base.split('.').next_back().unwrap_or(base).trim();
    let base = match base.rsplit_once('-') {
        Some((prefix, suffix))
            if !prefix.is_empty() && suffix.len() >= 8 && suffix.chars().all(|c| c.is_ascii_hexdigit()) =>
        {
            prefix
        }
        _ => base,
    };
    if base.is_empty() {
        return "Media".into();
    }
    if is_opaque_id(base) {
        return "Browser".into();
    }
    match base.to_ascii_lowercase().as_str() {
        "msedge" => "Edge".into(),
        "chrome" => "Chrome".into(),
        "brave" => "Brave".into(),
        "firefox" => "Firefox".into(),
        "zunemusic" => "Media Player".into(),
        "zunevideo" => "Movies & TV".into(),
        "spotifymusic" | "spotify" => "Spotify".into(),
        "applemusicwin" => "Apple Music".into(),
        _ => base.to_owned(),
    }
}
