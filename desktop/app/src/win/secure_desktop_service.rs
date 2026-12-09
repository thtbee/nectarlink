// SPDX-License-Identifier: GPL-3.0-or-later
//! Windows secure-desktop (`winsta0\Winlogon`) broker, Winlogon helper, HKLM
//! policy store, and user-mode relay.
//!
//! Security model (see `.private/plans/secure-desktop-control/SPEC.md`):
//! - Never modifies any Windows UAC or SAS policy registry value.
//! - Default OFF; turning it on for a paired phone requires an elevated UAC
//!   prompt (`--secure-desktop-enable <user_sid> <device_id>`).
//! - The SYSTEM host Ed25519 seed lives under
//!   `HKLM\Software\Nectarlink\SecureDesktop\Secret\HostSeed` with an explicit
//!   `SYSTEM + Administrators` DACL (standard users have zero access).
//! - The per-user phone allowlist lives under
//!   `HKLM\Software\Nectarlink\SecureDesktop\Users\<SID>\Allowed` (read-only for
//!   standard users). Both broker and helper fail closed if any HKLM ACL or the
//!   installed executable path is writable by non-administrators.
//! - The SYSTEM helper runs an end-to-end authenticated X25519 + Ed25519 +
//!   AES-256-GCM session directly with the paired phone. The user-mode desktop
//!   app relays opaque envelopes over the per-session named pipe and cannot
//!   forge frames, forge `Grant`, forge input, or replay old packets.
//! - Every screen capture and `SendInput` verifies `OpenInputDesktop == Winlogon`
//!   first, and the helper exits as soon as Winlogon closes or the session ends.

#![allow(unsafe_code)]

use std::{
    ffi::OsStr,
    os::windows::{ffi::OsStrExt, process::CommandExt},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use nectarlink_core::{
    ButtonAction, DeviceId, INPUT_SECURE_DESKTOP, KeyMod, MouseButton, Node, SdEnd, SdHostHello, SdHostKey,
    SdHostPayload, SdInput, SdPacket, SdPhoneHello, SdPhonePayload, SecureDesktopKind,
    secure_desktop::{HostKeyPair, HostPending, HostSession, generate_host_seed, proto, verify_host_bind},
};
use nectarlink_protocol::{Envelope, MAX_FRAME_LEN, messages::types};
use windows::{
    Win32::{
        Foundation::{
            CloseHandle, ERROR_FILE_NOT_FOUND, ERROR_IO_PENDING, ERROR_MORE_DATA, ERROR_PIPE_CONNECTED,
            ERROR_SUCCESS, GENERIC_READ, GENERIC_WRITE, HANDLE, HLOCAL, LUID, LocalFree, RECT, WAIT_OBJECT_0,
        },
        Graphics::Gdi::{
            BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BitBlt, CreateCompatibleDC, CreateDIBSection,
            DIB_RGB_COLORS, DeleteDC, DeleteObject, GetDC, HALFTONE, HBITMAP, ReleaseDC, SRCCOPY,
            SelectObject, SetStretchBltMode, StretchBlt,
        },
        Security::{
            ACCESS_ALLOWED_ACE, ACE_HEADER, ACL, AdjustTokenPrivileges,
            Authorization::{
                ConvertStringSecurityDescriptorToSecurityDescriptorW, GetSecurityInfo, SDDL_REVISION_1,
                SE_REGISTRY_KEY,
            },
            DACL_SECURITY_INFORMATION, DuplicateTokenEx, GetAce, GetTokenInformation, IsWellKnownSid,
            LUID_AND_ATTRIBUTES, LookupPrivilegeValueW, OWNER_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR,
            PSID, RevertToSelf, SE_ASSIGNPRIMARYTOKEN_NAME, SE_INCREASE_QUOTA_NAME, SE_PRIVILEGE_ENABLED,
            SE_TCB_NAME, SECURITY_ATTRIBUTES, SecurityIdentification, SetTokenInformation,
            TOKEN_ADJUST_PRIVILEGES, TOKEN_ALL_ACCESS, TOKEN_DUPLICATE, TOKEN_PRIVILEGES, TOKEN_QUERY,
            TOKEN_USER, TokenPrimary, TokenSessionId, TokenUser, WinLocalSystemSid,
        },
        Storage::FileSystem::{
            CreateFileW, FILE_ATTRIBUTE_NORMAL, FILE_FLAG_FIRST_PIPE_INSTANCE, FILE_FLAG_OVERLAPPED,
            FILE_SHARE_NONE, FlushFileBuffers, OPEN_EXISTING, PIPE_ACCESS_DUPLEX, ReadFile,
            SECURITY_IDENTIFICATION, SECURITY_SQOS_PRESENT, WriteFile,
        },
        System::{
            IO::{CancelIo, GetOverlappedResult, OVERLAPPED},
            Pipes::{
                ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, GetNamedPipeClientSessionId,
                ImpersonateNamedPipeClient, PIPE_READMODE_BYTE, PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE,
                PIPE_WAIT, PeekNamedPipe,
            },
            Registry::{
                HKEY, HKEY_LOCAL_MACHINE, KEY_ALL_ACCESS, KEY_READ, KEY_SET_VALUE, REG_BINARY,
                REG_CREATE_KEY_DISPOSITION, REG_OPTION_NON_VOLATILE, REG_SAM_FLAGS, RRF_RT_REG_BINARY,
                RegCloseKey, RegCreateKeyExW, RegDeleteValueW, RegEnumKeyExW, RegEnumValueW, RegGetValueW,
                RegOpenKeyExW, RegSetKeySecurity, RegSetValueExW,
            },
            RemoteDesktop::{
                ProcessIdToSessionId, WTS_CURRENT_SERVER_HANDLE, WTS_SESSION_INFOW, WTSActive,
                WTSEnumerateSessionsW, WTSFreeMemory, WTSINFOEXW, WTSQuerySessionInformationW,
                WTSQueryUserToken, WTSSessionInfoEx,
            },
            Threading::{
                CREATE_NO_WINDOW, CreateEventW, CreateProcessAsUserW, GetCurrentProcess, GetCurrentProcessId,
                GetCurrentThread, OpenProcessToken, OpenThreadToken, PROCESS_INFORMATION, STARTUPINFOW,
                WaitForSingleObject,
            },
        },
        UI::{
            HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext},
            Input::KeyboardAndMouse::{
                INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBD_EVENT_FLAGS, KEYBDINPUT,
                KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP, KEYEVENTF_UNICODE, MOUSE_EVENT_FLAGS,
                MOUSEEVENTF_ABSOLUTE, MOUSEEVENTF_HWHEEL, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP,
                MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP, MOUSEEVENTF_MOVE, MOUSEEVENTF_RIGHTDOWN,
                MOUSEEVENTF_RIGHTUP, MOUSEEVENTF_WHEEL, MOUSEINPUT, SendInput, VIRTUAL_KEY, VK_BACK,
                VK_CONTROL, VK_DELETE, VK_DOWN, VK_END, VK_ESCAPE, VK_F1, VK_HOME, VK_LEFT, VK_MENU, VK_NEXT,
                VK_PRIOR, VK_RETURN, VK_RIGHT, VK_SHIFT, VK_SPACE, VK_TAB, VK_UP,
            },
            WindowsAndMessaging::{
                CURSOR_SHOWING, CURSORINFO, DI_NORMAL, DrawIconEx, GetCursorInfo, GetSystemMetrics,
                SM_CXSCREEN, SM_CYSCREEN, WHEEL_DELTA,
            },
        },
    },
    core::{HSTRING, PCWSTR, PWSTR},
};

use super::{
    admin_folder, elevated,
    image::{Bitmap, encode_jpeg, scale_to},
    install_dir::{Ace, exe_is_admin_only, sid_string},
    screen_capture::{cursor_hotspot, pointer_in_frame},
    secure_desktop::{InputDesktop, input_desktop},
    unlock::current_user_sid,
    update_off::is_sid,
};

/// Scheduled task name registered when at least one phone has secure-desktop control enabled.
pub const TASK: &str = "Nectarlink Secure Desktop";
/// Task entry point running as SYSTEM in session 0; launches [`HELPER_ARG`] on `winsta0\Winlogon`.
pub const BROKER_ARG: &str = "--secure-desktop-broker";
/// Short-lived SYSTEM helper running inside the active user's session on `winsta0\Winlogon`.
pub const HELPER_ARG: &str = "--secure-desktop-helper";
/// Elevated setup step: enables secure-desktop control for `<user_sid> <device_id>`.
pub const ENABLE_ARG: &str = "--secure-desktop-enable";
/// Elevated teardown step: disables secure-desktop control for `<user_sid> <device_id>`.
pub const DISABLE_ARG: &str = "--secure-desktop-disable";
/// Installer step (elevated): if any user has secure-desktop control enabled,
/// updates the scheduled task to point at the newly installed executable.
pub const REPAIR_TASK_ARG: &str = "--secure-desktop-repair-task";

const PARENT_KEY: &str = r"Software\Nectarlink";
pub const ROOT_KEY: &str = r"Software\Nectarlink\SecureDesktop";
pub const SECRET_KEY: &str = r"Software\Nectarlink\SecureDesktop\Secret";
pub const USERS_KEY: &str = r"Software\Nectarlink\SecureDesktop\Users";

const VALUE_HOST_SEED: &str = "HostSeed";
const VALUE_HOST_PUBKEY: &str = "HostPublicKey";

const WRITE_DAC: u32 = 0x0004_0000;
const WRITE_OWNER: u32 = 0x0008_0000;
const ACCESS_ALLOWED_ACE_TYPE: u8 = 0;
const ACCESS_DENIED_ACE_TYPE: u8 = 1;
const INHERIT_ONLY_ACE: u8 = 0x08;

/// SYSTEM and Built-in Administrators.
const TRUSTED_SECRET_SIDS: [&str; 2] = ["S-1-5-18", "S-1-5-32-544"];
/// SYSTEM, Built-in Administrators, and TrustedInstaller (for inherited parent HKLM keys).
const TRUSTED_POLICY_SIDS: [&str; 3] =
    ["S-1-5-18", "S-1-5-32-544", "S-1-5-80-956008885-3418522649-1831038044-1853292631-2271478464"];

/// Owned by Administrators; SYSTEM and Admins full control; Users read-only; no inheritance.
const POLICY_SDDL: &str = "O:BAD:P(A;CI;KA;;;SY)(A;CI;KA;;;BA)(A;CI;KR;;;BU)";
/// Owned by Administrators; SYSTEM and Admins full control ONLY; no inheritance.
const SECRET_SDDL: &str = "O:BAD:P(A;;KA;;;SY)(A;;KA;;;BA)";

/// `WTS_SESSIONSTATE_LOCK` in `WTSINFOEX_LEVEL1_W::SessionFlags`.
const SESSION_LOCKED: i32 = 0;

/// Helper lifecycle limits.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);
const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(15);
const IDLE_TIMEOUT: Duration = Duration::from_secs(120);
const MAX_LIFETIME: Duration = Duration::from_secs(300);
const CAPTURE_INTERVAL: Duration = Duration::from_millis(150);

/// Why enabling or disabling secure-desktop control failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ToggleError {
    /// NectarLink is not installed in an administrator-only folder.
    NotProtectedFolder,
    /// The user declined the Windows administrator prompt.
    Declined,
    /// Something else failed (safe short reason for logs/UI).
    Failed(String),
}

// ---- Pure ACL & XML validation (unit-tested) ----

/// Whether `owner` and `aces` restrict a secret key exclusively to SYSTEM and
/// Built-in Administrators (not even read access for standard users).
pub fn is_trusted_secret_acl(owner: &str, aces: &[Ace]) -> bool {
    TRUSTED_SECRET_SIDS.contains(&owner)
        && aces.iter().all(|ace| match ace.kind {
            ACCESS_DENIED_ACE_TYPE => true,
            _ if ace.flags & INHERIT_ONLY_ACE != 0 => true,
            ACCESS_ALLOWED_ACE_TYPE => TRUSTED_SECRET_SIDS.contains(&ace.sid.as_str()),
            _ => false,
        })
}

/// Whether `owner` and `aces` prevent any non-administrator from writing,
/// renaming, deleting, or re-permissioning a policy key.
pub fn is_trusted_policy_acl(owner: &str, aces: &[Ace]) -> bool {
    TRUSTED_POLICY_SIDS.contains(&owner)
        && aces.iter().all(|ace| match ace.kind {
            ACCESS_DENIED_ACE_TYPE => true,
            _ if ace.flags & INHERIT_ONLY_ACE != 0 => true,
            ACCESS_ALLOWED_ACE_TYPE => {
                TRUSTED_POLICY_SIDS.contains(&ace.sid.as_str()) || (ace.mask & !KEY_READ.0 == 0)
            }
            _ => false,
        })
}

fn xml_escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            _ => out.push(ch),
        }
    }
    out
}

/// Task Scheduler XML for [`TASK`], matching `"Nectarlink Update"`'s security
/// descriptor so signed-in users can start it on demand without modifying it.
pub fn task_xml(exe: &Path) -> String {
    let escaped = xml_escape(&exe.to_string_lossy());
    format!(
        concat!(
            "<?xml version=\"1.0\" encoding=\"UTF-16\"?>\r\n",
            "<Task version=\"1.2\" xmlns=\"http://schemas.microsoft.com/windows/2004/02/mit/task\">\r\n",
            "  <RegistrationInfo>\r\n",
            "    <Description>Lets an opted-in paired phone view and control Windows admin prompts and the lock screen.</Description>\r\n",
            "    <SecurityDescriptor>D:(A;;FA;;;SY)(A;;FA;;;BA)(A;;GRGX;;;AU)</SecurityDescriptor>\r\n",
            "  </RegistrationInfo>\r\n",
            "  <Principals>\r\n",
            "    <Principal id=\"Author\"><UserId>S-1-5-18</UserId><RunLevel>HighestAvailable</RunLevel></Principal>\r\n",
            "  </Principals>\r\n",
            "  <Settings>\r\n",
            "    <MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy>\r\n",
            "    <DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>\r\n",
            "    <StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>\r\n",
            "    <AllowStartOnDemand>true</AllowStartOnDemand>\r\n",
            "    <Enabled>true</Enabled>\r\n",
            "    <Hidden>true</Hidden>\r\n",
            "    <ExecutionTimeLimit>PT5M</ExecutionTimeLimit>\r\n",
            "  </Settings>\r\n",
            "  <Actions Context=\"Author\">\r\n",
            "    <Exec><Command>\"{escaped}\"</Command><Arguments>{BROKER_ARG}</Arguments></Exec>\r\n",
            "  </Actions>\r\n",
            "</Task>\r\n"
        ),
        escaped = escaped,
        BROKER_ARG = BROKER_ARG
    )
}

// ---- Low-level Registry & Security helpers ----

struct RegKey(HKEY);

impl Drop for RegKey {
    fn drop(&mut self) {
        // SAFETY: key opened by this process, closed once here.
        let _ = unsafe { RegCloseKey(self.0) };
    }
}

struct Descriptor(PSECURITY_DESCRIPTOR);

impl Descriptor {
    fn from_sddl(sddl: &str) -> Result<Self, String> {
        let mut sd = PSECURITY_DESCRIPTOR::default();
        // SAFETY: valid out pointer; freed in Drop.
        unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                &HSTRING::from(sddl),
                SDDL_REVISION_1,
                &mut sd,
                None,
            )
        }
        .map_err(|e| e.message())?;
        Ok(Self(sd))
    }
}

impl Drop for Descriptor {
    fn drop(&mut self) {
        // SAFETY: allocated by ConvertStringSecurityDescriptorToSecurityDescriptorW.
        let _ = unsafe { LocalFree(Some(HLOCAL(self.0.0))) };
    }
}

impl RegKey {
    fn open(parent: HKEY, path: &str, access: u32) -> Option<Self> {
        let mut key = HKEY::default();
        // SAFETY: valid out pointer; handle owned by returned RegKey.
        let status =
            unsafe { RegOpenKeyExW(parent, &HSTRING::from(path), Some(0), REG_SAM_FLAGS(access), &mut key) };
        (status == ERROR_SUCCESS).then_some(Self(key))
    }

    fn create_or_harden(parent: HKEY, path: &str, sddl: &str) -> Result<Self, String> {
        let descriptor = Descriptor::from_sddl(sddl)?;
        let attrs = SECURITY_ATTRIBUTES {
            nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: descriptor.0.0,
            bInheritHandle: false.into(),
        };
        let mut key = HKEY::default();
        let mut disp = REG_CREATE_KEY_DISPOSITION::default();
        // SAFETY: `attrs` and path outlive the call; handle owned by returned RegKey.
        let status = unsafe {
            RegCreateKeyExW(
                parent,
                &HSTRING::from(path),
                Some(0),
                PCWSTR::null(),
                REG_OPTION_NON_VOLATILE,
                REG_SAM_FLAGS(KEY_ALL_ACCESS.0 | WRITE_DAC | WRITE_OWNER),
                Some(&attrs),
                &mut key,
                Some(&mut disp),
            )
        };
        if status != ERROR_SUCCESS {
            return Err(format!("RegCreateKeyExW({path}): {}", status.0));
        }
        let key = Self(key);
        // Always re-apply owner and DACL so a pre-existing key cannot keep weaker ACLs.
        // SAFETY: live key opened with WRITE_DAC | WRITE_OWNER and valid descriptor.
        let sec_status = unsafe {
            RegSetKeySecurity(key.0, OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION, descriptor.0)
        };
        if sec_status != ERROR_SUCCESS {
            return Err(format!("RegSetKeySecurity({path}): {}", sec_status.0));
        }
        Ok(key)
    }

    fn security(&self) -> Option<(String, Vec<Ace>)> {
        let mut owner = PSID::default();
        let mut dacl: *mut ACL = std::ptr::null_mut();
        let mut sd = PSECURITY_DESCRIPTOR::default();
        // SAFETY: out pointers live across the call; `sd` freed below.
        let status = unsafe {
            GetSecurityInfo(
                HANDLE(self.0.0),
                SE_REGISTRY_KEY,
                OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION,
                Some(&mut owner),
                None,
                Some(&mut dacl),
                None,
                Some(&mut sd),
            )
        };
        if status != ERROR_SUCCESS {
            return None;
        }
        let result = if dacl.is_null() { None } else { sid_string(owner).zip(read_aces(dacl)) };
        // SAFETY: allocated by GetSecurityInfo with LocalAlloc.
        let _ = unsafe { LocalFree(Some(HLOCAL(sd.0))) };
        result
    }

    fn get_binary(&self, name: &str, expected_len: usize) -> Option<Vec<u8>> {
        let mut buf = vec![0u8; expected_len];
        let mut size = expected_len as u32;
        // SAFETY: `buf` has `size` writable bytes.
        let status = unsafe {
            RegGetValueW(
                self.0,
                PCWSTR::null(),
                &HSTRING::from(name),
                RRF_RT_REG_BINARY,
                None,
                Some(buf.as_mut_ptr().cast()),
                Some(&mut size),
            )
        };
        (status == ERROR_SUCCESS && size as usize == expected_len).then_some(buf)
    }

    fn set_binary(&self, name: &str, data: &[u8]) -> Result<(), String> {
        // SAFETY: live key and slice.
        let status = unsafe { RegSetValueExW(self.0, &HSTRING::from(name), None, REG_BINARY, Some(data)) };
        if status != ERROR_SUCCESS {
            return Err(format!("RegSetValueExW({name}): {}", status.0));
        }
        Ok(())
    }

    fn delete_value(&self, name: &str) -> Result<(), String> {
        // SAFETY: live key and wide string.
        let status = unsafe { RegDeleteValueW(self.0, &HSTRING::from(name)) };
        if status != ERROR_SUCCESS && status != ERROR_FILE_NOT_FOUND {
            return Err(format!("RegDeleteValueW({name}): {}", status.0));
        }
        Ok(())
    }

    fn subkeys(&self) -> Vec<String> {
        let mut names = Vec::new();
        for index in 0u32.. {
            let mut buf = [0u16; 256];
            let mut len = buf.len() as u32;
            // SAFETY: `buf` holds `len` UTF-16 code units.
            let status = unsafe {
                RegEnumKeyExW(self.0, index, Some(PWSTR(buf.as_mut_ptr())), &mut len, None, None, None, None)
            };
            if status == ERROR_MORE_DATA {
                continue;
            }
            if status != ERROR_SUCCESS {
                break;
            }
            names.push(String::from_utf16_lossy(&buf[..len as usize]));
        }
        names
    }

    /// Reads all valid 32-byte `REG_BINARY` phone public keys stored as values in this key.
    fn allowed_phone_keys(&self) -> Vec<[u8; 32]> {
        let mut out = Vec::new();
        for index in 0u32.. {
            let mut name_buf = [0u16; 256];
            let mut name_len = name_buf.len() as u32;
            let mut value_type = 0u32;
            let mut data = [0u8; 32];
            let mut data_len = data.len() as u32;
            // SAFETY: buffers match their lengths.
            let status = unsafe {
                RegEnumValueW(
                    self.0,
                    index,
                    Some(PWSTR(name_buf.as_mut_ptr())),
                    &mut name_len,
                    None,
                    Some(&mut value_type),
                    Some(data.as_mut_ptr()),
                    Some(&mut data_len),
                )
            };
            if status == ERROR_MORE_DATA {
                continue;
            }
            if status != ERROR_SUCCESS {
                break;
            }
            if value_type == REG_BINARY.0 && data_len == 32 {
                let name = String::from_utf16_lossy(&name_buf[..name_len as usize]);
                if let Ok(id) = name.parse::<DeviceId>()
                    && id.as_bytes() == &data
                {
                    out.push(data);
                }
            }
        }
        out
    }
}

fn read_aces(dacl: *mut ACL) -> Option<Vec<Ace>> {
    // SAFETY: `dacl` points to a valid ACL inside a live security descriptor.
    let count = unsafe { (*dacl).AceCount };
    let mut aces = Vec::with_capacity(usize::from(count));
    for index in 0..u32::from(count) {
        let mut raw = std::ptr::null_mut();
        // SAFETY: `index < count`; `raw` points into `dacl`.
        unsafe { GetAce(dacl, index, &mut raw) }.ok()?;
        // SAFETY: every ACE begins with an `ACE_HEADER`.
        let header = unsafe { *(raw as *const ACE_HEADER) };
        let ace = if matches!(header.AceType, ACCESS_ALLOWED_ACE_TYPE | ACCESS_DENIED_ACE_TYPE) {
            let entry = raw as *const ACCESS_ALLOWED_ACE;
            // SAFETY: allowed and denied ACEs share `Mask` + `SidStart` layout.
            let (mask, sid) =
                unsafe { ((*entry).Mask, PSID(std::ptr::addr_of!((*entry).SidStart) as *mut _)) };
            Ace { kind: header.AceType, flags: header.AceFlags, sid: sid_string(sid)?, mask }
        } else {
            Ace { kind: header.AceType, flags: header.AceFlags, sid: String::new(), mask: 0 }
        };
        aces.push(ace);
    }
    Some(aces)
}

fn verify_policy_key(path: &str) -> Option<RegKey> {
    let key = RegKey::open(HKEY_LOCAL_MACHINE, path, KEY_READ.0)?;
    let (owner, aces) = key.security()?;
    is_trusted_policy_acl(&owner, &aces).then_some(key)
}

fn verify_secret_key() -> Option<RegKey> {
    let key = RegKey::open(HKEY_LOCAL_MACHINE, SECRET_KEY, KEY_READ.0)?;
    let (owner, aces) = key.security()?;
    is_trusted_secret_acl(&owner, &aces).then_some(key)
}

fn verify_policy_tree(user_sid: &str) -> Option<RegKey> {
    if !is_sid(user_sid) {
        return None;
    }
    let _parent = verify_policy_key(PARENT_KEY)?;
    let _root = verify_policy_key(ROOT_KEY)?;
    let _users = verify_policy_key(USERS_KEY)?;
    let user_path = format!(r"{USERS_KEY}\{user_sid}");
    let _user_key = verify_policy_key(&user_path)?;
    let allowed_path = format!(r"{user_path}\Allowed");
    verify_policy_key(&allowed_path)
}

fn token_user_sid(token: HANDLE) -> Option<String> {
    let mut buf = vec![0u8; 256];
    let mut len = 0u32;
    // SAFETY: `buf` has `buf.len()` writable bytes for `TOKEN_USER`.
    unsafe {
        GetTokenInformation(token, TokenUser, Some(buf.as_mut_ptr().cast()), buf.len() as u32, &mut len)
    }
    .ok()?;
    // SAFETY: `GetTokenInformation` populated `TOKEN_USER` in `buf`.
    let user = unsafe { std::ptr::read_unaligned(buf.as_ptr().cast::<TOKEN_USER>()) };
    sid_string(user.User.Sid)
}

fn is_running_as_system() -> bool {
    let mut token = HANDLE::default();
    // SAFETY: pseudo handle; closed below.
    if unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) }.is_err() {
        return false;
    }
    let mut buf = vec![0u8; 256];
    let mut len = 0u32;
    // SAFETY: `buf` holds `TOKEN_USER`.
    let ok = unsafe {
        GetTokenInformation(token, TokenUser, Some(buf.as_mut_ptr().cast()), buf.len() as u32, &mut len)
    }
    .is_ok();
    // SAFETY: opened above, closed once.
    let _ = unsafe { CloseHandle(token) };
    if !ok {
        return false;
    }
    // SAFETY: `TOKEN_USER` points into `buf`, still alive.
    let user = unsafe { std::ptr::read_unaligned(buf.as_ptr().cast::<TOKEN_USER>()) };
    // SAFETY: valid SID from token.
    unsafe { IsWellKnownSid(user.User.Sid, WinLocalSystemSid) }.as_bool()
}

fn session_user_sid(session_id: u32) -> Option<String> {
    let mut token = HANDLE::default();
    // SAFETY: `WTSQueryUserToken` returns an owned token handle when running as SYSTEM.
    unsafe { WTSQueryUserToken(session_id, &mut token) }.ok()?;
    let sid = token_user_sid(token);
    // SAFETY: opened above, closed once.
    let _ = unsafe { CloseHandle(token) };
    sid
}

fn current_session_id() -> Option<u32> {
    let mut id = 0u32;
    // SAFETY: valid PID and writable output pointer.
    unsafe { ProcessIdToSessionId(GetCurrentProcessId(), &mut id) }.ok()?;
    (id != 0).then_some(id)
}

fn pipe_name(session_id: u32) -> String {
    format!(r"\\.\pipe\NectarLink.SecureDesktop.{session_id}")
}

fn schtasks_path() -> Result<PathBuf, String> {
    let windows = admin_folder::windows_dir().ok_or_else(|| "Windows directory unknown".to_owned())?;
    Ok(windows.join("System32").join("schtasks.exe"))
}

// ---- Public user-mode queries & elevated toggle ----

/// Whether this executable is installed in an administrator-only folder
/// (Program Files or a similarly locked folder) safe for SYSTEM execution.
pub fn installed_in_protected_folder() -> bool {
    std::env::current_exe().ok().is_some_and(|exe| exe_is_admin_only(&exe))
}

/// Whether `device` is currently allowed for secure-desktop control for the
/// signed-in Windows account (reading the admin-only HKLM policy tree).
pub fn is_device_allowed(device: &DeviceId) -> bool {
    let Some(sid) = current_user_sid() else { return false };
    let Some(root) = verify_policy_key(ROOT_KEY) else { return false };
    if root.get_binary(VALUE_HOST_PUBKEY, 32).is_none() {
        return false;
    }
    let Some(allowed) = verify_policy_tree(&sid) else { return false };
    let name = device.to_string();
    allowed.get_binary(&name, 32).is_some_and(|bytes| bytes.as_slice() == device.as_bytes())
}

/// Reads the public host key + binding signature (`sd.key`) for `device` so
/// the user-mode app can deliver it to the phone on enable and reconnect.
pub fn host_key_for_device(device: &DeviceId) -> Option<SdHostKey> {
    let sid = current_user_sid()?;
    let root = verify_policy_key(ROOT_KEY)?;
    let pub_bytes: [u8; 32] = root.get_binary(VALUE_HOST_PUBKEY, 32)?.try_into().ok()?;
    let allowed = verify_policy_tree(&sid)?;
    let name = device.to_string();
    if allowed.get_binary(&name, 32)?.as_slice() != device.as_bytes() {
        return None;
    }
    let bind_path = format!(r"{USERS_KEY}\{sid}\BindSigs");
    let bind_key = verify_policy_key(&bind_path)?;
    let sig_bytes: [u8; 64] = bind_key.get_binary(&name, 64)?.try_into().ok()?;
    let host_key = SdHostKey { host_key: pub_bytes, bind_sig: sig_bytes };
    verify_host_bind(&host_key, device.as_bytes()).ok()?;
    Some(host_key)
}

/// Prompts for Windows administrator approval (UAC) and enables or disables
/// secure-desktop control for `device` under the current Windows account.
/// Blocking: call from a background worker thread, never on the UI thread.
pub fn set_device_enabled_elevated(device: DeviceId, enable: bool) -> Result<(), ToggleError> {
    if !installed_in_protected_folder() {
        return Err(ToggleError::NotProtectedFolder);
    }
    let exe = std::env::current_exe().map_err(|e| ToggleError::Failed(e.to_string()))?;
    let sid = current_user_sid().ok_or_else(|| ToggleError::Failed("no Windows user SID".into()))?;
    if !is_sid(&sid) {
        return Err(ToggleError::Failed("invalid Windows user SID".into()));
    }
    let arg = if enable { ENABLE_ARG } else { DISABLE_ARG };
    let params = format!("{arg} {sid} {device}");
    let proc = elevated::start(&exe, &params).map_err(|e| match e {
        elevated::Error::Declined => ToggleError::Declined,
        elevated::Error::Other(msg) => ToggleError::Failed(msg),
    })?;
    match proc.wait(Duration::from_secs(60)) {
        Some(0) => Ok(()),
        Some(code) => Err(ToggleError::Failed(format!("setup exited with code {code}"))),
        None => Err(ToggleError::Failed("setup timed out".into())),
    }
}

// ---- Elevated enable / disable entry points ----

fn create_admin_temp_dir() -> Result<PathBuf, String> {
    let windows = admin_folder::windows_dir().ok_or_else(|| "Windows directory unknown".to_owned())?;
    let mut rnd = [0u8; 8];
    if !super::secure_random(&mut rnd) {
        return Err("no secure random source".into());
    }
    let name = format!("nectarlink-sd-{}", rnd.iter().map(|b| format!("{b:02x}")).collect::<String>());
    for parent in [windows.join("SystemTemp"), windows.join("Temp")] {
        if admin_folder::is_admin_only(&parent)
            && let Ok(dir) = admin_folder::create(&parent, &name)
        {
            return Ok(dir);
        }
    }
    Err("no admin-only temp folder available".into())
}

fn register_scheduled_task(exe: &Path) -> Result<(), String> {
    let dir = create_admin_temp_dir()?;
    let xml_path = dir.join("secure-desktop-task.xml");
    let xml = task_xml(exe);
    let mut utf16 = Vec::with_capacity(2 + xml.len() * 2);
    utf16.extend_from_slice(&[0xFF, 0xFE]); // UTF-16LE BOM
    for unit in xml.encode_utf16() {
        utf16.extend_from_slice(&unit.to_le_bytes());
    }
    let write_res = std::fs::write(&xml_path, &utf16);
    if let Err(e) = write_res {
        let _ = std::fs::remove_dir_all(&dir);
        return Err(format!("write task xml: {e}"));
    }
    let schtasks = schtasks_path()?;
    let status = std::process::Command::new(&schtasks)
        .args(["/Create", "/TN", TASK, "/XML"])
        .arg(&xml_path)
        .arg("/F")
        .creation_flags(CREATE_NO_WINDOW.0)
        .status();
    let _ = std::fs::remove_file(&xml_path);
    let _ = std::fs::remove_dir(&dir);
    match status {
        Ok(s) if s.success() => Ok(()),
        Ok(s) => Err(format!("schtasks /Create failed ({:?})", s.code())),
        Err(e) => Err(format!("schtasks /Create: {e}")),
    }
}

fn delete_scheduled_task() {
    if let Ok(schtasks) = schtasks_path() {
        let _ = std::process::Command::new(&schtasks)
            .args(["/Delete", "/TN", TASK, "/F"])
            .creation_flags(CREATE_NO_WINDOW.0)
            .status();
    }
}

/// Elevated entry point for `--secure-desktop-enable <sid> <device_id>`.
pub fn run_enable(sid: &str, device_str: &str) -> i32 {
    match run_enable_inner(sid, device_str) {
        Ok(()) => 0,
        Err(e) => {
            tracing::error!(error = %e, "secure-desktop enable failed");
            1
        }
    }
}

fn run_enable_inner(sid: &str, device_str: &str) -> Result<(), String> {
    if !elevated::is_elevated() {
        return Err("administrator privileges required".into());
    }
    if !is_sid(sid) {
        return Err("invalid user SID".into());
    }
    let device: DeviceId = device_str.parse().map_err(|_| "invalid device ID".to_owned())?;
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    if !exe_is_admin_only(&exe) {
        return Err("executable is not in an administrator-only folder".into());
    }

    let root = RegKey::create_or_harden(HKEY_LOCAL_MACHINE, ROOT_KEY, POLICY_SDDL)?;
    let secret = RegKey::create_or_harden(HKEY_LOCAL_MACHINE, SECRET_KEY, SECRET_SDDL)?;
    let _users = RegKey::create_or_harden(HKEY_LOCAL_MACHINE, USERS_KEY, POLICY_SDDL)?;
    let user_path = format!(r"{USERS_KEY}\{sid}");
    let _user_key = RegKey::create_or_harden(HKEY_LOCAL_MACHINE, &user_path, POLICY_SDDL)?;
    let allowed_key =
        RegKey::create_or_harden(HKEY_LOCAL_MACHINE, &format!(r"{user_path}\Allowed"), POLICY_SDDL)?;
    let bind_key =
        RegKey::create_or_harden(HKEY_LOCAL_MACHINE, &format!(r"{user_path}\BindSigs"), POLICY_SDDL)?;

    let mut seed: [u8; 32] = match secret.get_binary(VALUE_HOST_SEED, 32) {
        Some(existing) => existing.try_into().map_err(|_| "corrupt host seed".to_owned())?,
        None => {
            let fresh = generate_host_seed().map_err(|e| e.to_string())?;
            secret.set_binary(VALUE_HOST_SEED, &fresh)?;
            fresh
        }
    };
    let host_keypair = HostKeyPair::from_seed(&seed);
    seed.fill(0);

    root.set_binary(VALUE_HOST_PUBKEY, &host_keypair.public_bytes())?;
    let dev_name = device.to_string();
    allowed_key.set_binary(&dev_name, device.as_bytes())?;
    let bind = host_keypair.sign_bind(device.as_bytes());
    bind_key.set_binary(&dev_name, &bind.bind_sig)?;

    register_scheduled_task(&exe)?;
    Ok(())
}

/// Elevated entry point for `--secure-desktop-disable <sid> <device_id>`.
pub fn run_disable(sid: &str, device_str: &str) -> i32 {
    match run_disable_inner(sid, device_str) {
        Ok(()) => 0,
        Err(e) => {
            tracing::error!(error = %e, "secure-desktop disable failed");
            1
        }
    }
}

fn run_disable_inner(sid: &str, device_str: &str) -> Result<(), String> {
    if !elevated::is_elevated() {
        return Err("administrator privileges required".into());
    }
    if !is_sid(sid) {
        return Err("invalid user SID".into());
    }
    let device: DeviceId = device_str.parse().map_err(|_| "invalid device ID".to_owned())?;
    let dev_name = device.to_string();
    let user_path = format!(r"{USERS_KEY}\{sid}");
    if let Some(allowed) = RegKey::open(HKEY_LOCAL_MACHINE, &format!(r"{user_path}\Allowed"), KEY_SET_VALUE.0)
    {
        allowed.delete_value(&dev_name)?;
    }
    if let Some(binds) = RegKey::open(HKEY_LOCAL_MACHINE, &format!(r"{user_path}\BindSigs"), KEY_SET_VALUE.0)
    {
        binds.delete_value(&dev_name)?;
    }

    // If no Windows user on this PC still has an allowed device, remove the scheduled task.
    let any_left = any_user_has_allowed_devices();
    if !any_left {
        delete_scheduled_task();
    }
    Ok(())
}

fn any_user_has_allowed_devices() -> bool {
    RegKey::open(HKEY_LOCAL_MACHINE, USERS_KEY, KEY_READ.0).is_some_and(|users| {
        users.subkeys().into_iter().any(|u| {
            RegKey::open(HKEY_LOCAL_MACHINE, &format!(r"{USERS_KEY}\{u}\Allowed"), KEY_READ.0)
                .is_some_and(|k| !k.allowed_phone_keys().is_empty())
        })
    })
}

/// Installer step (`--secure-desktop-repair-task`): updates the scheduled task's
/// executable path after an install/upgrade if the feature is already enabled for
/// any user on this PC, or removes it if no user has it enabled.
pub fn run_repair_task() -> i32 {
    if !elevated::is_elevated() {
        return 1;
    }
    let Ok(exe) = std::env::current_exe() else { return 1 };
    if !exe_is_admin_only(&exe) || !any_user_has_allowed_devices() {
        delete_scheduled_task();
        return 0;
    }
    match register_scheduled_task(&exe) {
        Ok(()) => 0,
        Err(e) => {
            tracing::error!(error = %e, "secure-desktop repair-task failed");
            1
        }
    }
}

// ---- SYSTEM Broker (--secure-desktop-broker) ----

fn enable_privilege(token: HANDLE, name: PCWSTR) -> bool {
    let mut luid = LUID::default();
    // SAFETY: static privilege name string and valid LUID output.
    if unsafe { LookupPrivilegeValueW(PCWSTR::null(), name, &mut luid) }.is_err() {
        return false;
    }
    let tp = TOKEN_PRIVILEGES {
        PrivilegeCount: 1,
        Privileges: [LUID_AND_ATTRIBUTES { Luid: luid, Attributes: SE_PRIVILEGE_ENABLED }],
    };
    // SAFETY: live token and initialized `TOKEN_PRIVILEGES`.
    unsafe { AdjustTokenPrivileges(token, false, Some(&tp), 0, None, None) }.is_ok()
}

fn spawn_helper_in_session(exe: &Path, session_id: u32) -> Result<HANDLE, String> {
    let mut proc_token = HANDLE::default();
    // SAFETY: pseudo handle; closed below.
    unsafe {
        OpenProcessToken(
            GetCurrentProcess(),
            TOKEN_DUPLICATE | TOKEN_QUERY | TOKEN_ADJUST_PRIVILEGES,
            &mut proc_token,
        )
    }
    .map_err(|e| format!("OpenProcessToken: {e}"))?;

    let _ = enable_privilege(proc_token, SE_TCB_NAME);
    let _ = enable_privilege(proc_token, SE_ASSIGNPRIMARYTOKEN_NAME);
    let _ = enable_privilege(proc_token, SE_INCREASE_QUOTA_NAME);

    let mut dup_token = HANDLE::default();
    // SAFETY: duplicating current SYSTEM token as a primary token; closed below.
    let dup_res = unsafe {
        DuplicateTokenEx(
            proc_token,
            TOKEN_ALL_ACCESS,
            None,
            SecurityIdentification,
            TokenPrimary,
            &mut dup_token,
        )
    };
    // SAFETY: closed once.
    let _ = unsafe { CloseHandle(proc_token) };
    dup_res.map_err(|e| format!("DuplicateTokenEx: {e}"))?;

    // SAFETY: setting TokenSessionId (`u32`) on our duplicated SYSTEM primary token.
    let set_res = unsafe {
        SetTokenInformation(
            dup_token,
            TokenSessionId,
            std::ptr::from_ref(&session_id).cast(),
            std::mem::size_of::<u32>() as u32,
        )
    };
    if let Err(e) = set_res {
        // SAFETY: closed once on error.
        let _ = unsafe { CloseHandle(dup_token) };
        return Err(format!("SetTokenInformation(TokenSessionId): {e}"));
    }

    let mut desktop: Vec<u16> = OsStr::new(r"winsta0\Winlogon").encode_wide().chain(Some(0)).collect();
    let mut cmdline: Vec<u16> =
        format!("\"{}\" {HELPER_ARG}", exe.display()).encode_utf16().chain(Some(0)).collect();
    let si = STARTUPINFOW {
        cb: std::mem::size_of::<STARTUPINFOW>() as u32,
        lpDesktop: PWSTR(desktop.as_mut_ptr()),
        ..Default::default()
    };
    let mut pi = PROCESS_INFORMATION::default();
    // SAFETY: `dup_token`, `desktop`, `cmdline`, and `si` remain alive across the call.
    let create_res = unsafe {
        CreateProcessAsUserW(
            Some(dup_token),
            &HSTRING::from(exe.as_os_str()),
            Some(PWSTR(cmdline.as_mut_ptr())),
            None,
            None,
            false,
            CREATE_NO_WINDOW,
            None,
            PCWSTR::null(),
            &si,
            &mut pi,
        )
    };
    // SAFETY: duplicated token no longer needed after process creation.
    let _ = unsafe { CloseHandle(dup_token) };
    create_res.map_err(|e| format!("CreateProcessAsUserW: {e}"))?;
    // SAFETY: thread handle not needed; caller owns `pi.hProcess`.
    let _ = unsafe { CloseHandle(pi.hThread) };
    Ok(pi.hProcess)
}

/// Entry point for the SYSTEM scheduled task (`--secure-desktop-broker`).
pub fn run_broker() -> i32 {
    if !is_running_as_system() {
        return 1;
    }
    let Ok(exe) = std::env::current_exe() else { return 1 };
    if !exe_is_admin_only(&exe) {
        return 1;
    }
    if verify_policy_key(PARENT_KEY).is_none()
        || verify_policy_key(ROOT_KEY).is_none()
        || verify_policy_key(USERS_KEY).is_none()
        || verify_secret_key().is_none()
    {
        return 1;
    }

    let mut sessions_ptr: *mut WTS_SESSION_INFOW = std::ptr::null_mut();
    let mut count = 0u32;
    // SAFETY: out pointers live across the call; freed with WTSFreeMemory below.
    if unsafe { WTSEnumerateSessionsW(Some(WTS_CURRENT_SERVER_HANDLE), 0, 1, &mut sessions_ptr, &mut count) }
        .is_err()
        || sessions_ptr.is_null()
    {
        return 1;
    }

    let mut active_session = None;
    // SAFETY: Windows returned `count` valid `WTS_SESSION_INFOW` entries.
    let slice = unsafe { std::slice::from_raw_parts(sessions_ptr, count as usize) };
    for info in slice {
        if info.State == WTSActive && info.SessionId != 0 {
            if let Some(sid) = session_user_sid(info.SessionId)
                && let Some(allowed) = verify_policy_tree(&sid)
                && !allowed.allowed_phone_keys().is_empty()
            {
                active_session = Some(info.SessionId);
                break;
            }
        }
    }
    // SAFETY: allocated by WTSEnumerateSessionsW.
    unsafe { WTSFreeMemory(sessions_ptr.cast()) };

    let Some(session_id) = active_session else {
        return 0;
    };

    match spawn_helper_in_session(&exe, session_id) {
        Ok(process) => {
            // SAFETY: valid process handle; wait bounded slightly above helper's max lifetime.
            unsafe {
                let _ =
                    WaitForSingleObject(process, (MAX_LIFETIME.as_millis() as u32).saturating_add(10_000));
                let _ = CloseHandle(process);
            }
            0
        }
        Err(_) => 1,
    }
}

// ---- SYSTEM Winlogon Helper (--secure-desktop-helper) ----

#[link(name = "user32")]
unsafe extern "system" {
    fn OpenInputDesktop(flags: u32, inherit: i32, access: u32) -> isize;
    fn SetThreadDesktop(desktop: isize) -> i32;
    fn CloseDesktop(desktop: isize) -> i32;
    fn GetUserObjectInformationW(
        object: isize,
        index: i32,
        info: *mut std::ffi::c_void,
        length: u32,
        needed: *mut u32,
    ) -> i32;
}

const DESKTOP_READOBJECTS: u32 = 0x0001;
const DESKTOP_HELPER_ACCESS: u32 = 0x01FF;
const UOI_NAME: i32 = 2;

fn desktop_name(hdesk: isize) -> Option<String> {
    let mut name = [0u16; 64];
    let mut needed = 0u32;
    // SAFETY: valid desktop handle and stack buffer matching passed byte size.
    let ok = unsafe {
        GetUserObjectInformationW(
            hdesk,
            UOI_NAME,
            name.as_mut_ptr().cast(),
            std::mem::size_of_val(&name) as u32,
            &mut needed,
        ) != 0
    };
    ok.then(|| {
        let len = name.iter().position(|&c| c == 0).unwrap_or(name.len());
        String::from_utf16_lossy(&name[..len])
    })
}

/// Strictly verifies that the current input desktop is named `"Winlogon"`.
fn is_winlogon_active() -> bool {
    // SAFETY: plain user32 desktop query; closed immediately.
    unsafe {
        let h = OpenInputDesktop(0, 0, DESKTOP_READOBJECTS);
        if h == 0 {
            return false;
        }
        let is_wl = desktop_name(h).is_some_and(|n| n.eq_ignore_ascii_case("Winlogon"));
        CloseDesktop(h);
        is_wl
    }
}

/// Opens the input desktop if and only if its name is `"Winlogon"`.
fn open_winlogon_desktop() -> Option<isize> {
    // SAFETY: opens input desktop and closes it immediately if it isn't Winlogon.
    unsafe {
        let h = OpenInputDesktop(0, 0, DESKTOP_HELPER_ACCESS);
        if h == 0 {
            return None;
        }
        if desktop_name(h).is_some_and(|n| n.eq_ignore_ascii_case("Winlogon")) {
            Some(h)
        } else {
            CloseDesktop(h);
            None
        }
    }
}

struct DesktopGuard(isize);

impl Drop for DesktopGuard {
    fn drop(&mut self) {
        if self.0 != 0 {
            // SAFETY: desktop handle opened by `open_winlogon_desktop`.
            unsafe {
                CloseDesktop(self.0);
            }
        }
    }
}

fn detect_secure_desktop_kind(session_id: u32) -> SecureDesktopKind {
    let mut info = PWSTR::null();
    let mut len = 0u32;
    // SAFETY: queries WTSInfoEx for `session_id`; freed below.
    if unsafe {
        WTSQuerySessionInformationW(
            Some(WTS_CURRENT_SERVER_HANDLE),
            session_id,
            WTSSessionInfoEx,
            &mut info,
            &mut len,
        )
    }
    .is_err()
    {
        return SecureDesktopKind::Prompt;
    }
    let locked = if (len as usize) >= std::mem::size_of::<WTSINFOEXW>() && !info.is_null() {
        // SAFETY: Windows filled `info` with `WTSINFOEXW`.
        let ex = unsafe { std::ptr::read_unaligned(info.0.cast::<WTSINFOEXW>()) };
        // SAFETY: `Level == 1` indicates `WTSInfoExLevel1` is valid.
        ex.Level == 1 && unsafe { ex.Data.WTSInfoExLevel1.SessionFlags } == SESSION_LOCKED
    } else {
        false
    };
    // SAFETY: allocated by WTSQuerySessionInformationW.
    unsafe { WTSFreeMemory(info.0.cast()) };
    if locked { SecureDesktopKind::Lock } else { SecureDesktopKind::Prompt }
}

struct OwnedHandle(HANDLE);

impl Drop for OwnedHandle {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            // SAFETY: owned Win32 handle closed once.
            let _ = unsafe { CloseHandle(self.0) };
        }
    }
}

/// Overlapped connect with timeout and Winlogon liveness checks.
fn connect_pipe_overlapped(pipe: HANDLE, deadline: Instant) -> bool {
    // SAFETY: anonymous manual-reset event closed by `OwnedHandle`.
    let Ok(event_h) = (unsafe { CreateEventW(None, true, false, PCWSTR::null()) }) else {
        return false;
    };
    let event = OwnedHandle(event_h);
    let mut ov = OVERLAPPED { hEvent: event.0, ..Default::default() };
    // SAFETY: `pipe` is overlapped and `ov` lives until the I/O finishes or is cancelled.
    match unsafe { ConnectNamedPipe(pipe, Some(&mut ov)) } {
        Ok(()) => return true,
        Err(e) if e.code() == ERROR_PIPE_CONNECTED.to_hresult() => return true,
        Err(e) if e.code() == ERROR_IO_PENDING.to_hresult() => {}
        Err(_) => return false,
    }
    loop {
        if Instant::now() >= deadline || !is_winlogon_active() {
            // SAFETY: cancels our pending ConnectNamedPipe before `ov` drops.
            let _ = unsafe { CancelIo(pipe) };
            let mut transferred = 0u32;
            let _ = unsafe { GetOverlappedResult(pipe, &ov, &mut transferred, true) };
            return false;
        }
        // SAFETY: valid event handle.
        let wait = unsafe { WaitForSingleObject(event.0, 100) };
        if wait == WAIT_OBJECT_0 {
            let mut transferred = 0u32;
            // SAFETY: overlapped operation signaled complete.
            return unsafe { GetOverlappedResult(pipe, &ov, &mut transferred, false) }.is_ok();
        }
    }
}

fn write_all_overlapped(pipe: HANDLE, mut data: &[u8], timeout: Duration) -> bool {
    let Ok(event_h) = (unsafe { CreateEventW(None, true, false, PCWSTR::null()) }) else {
        return false;
    };
    let event = OwnedHandle(event_h);
    let deadline = Instant::now() + timeout;
    while !data.is_empty() {
        let mut ov = OVERLAPPED { hEvent: event.0, ..Default::default() };
        // SAFETY: `pipe` is overlapped, `data` and `ov` stay alive until completion/cancel.
        let pending = match unsafe { WriteFile(pipe, Some(data), None, Some(&mut ov)) } {
            Ok(()) => false,
            Err(e) if e.code() == ERROR_IO_PENDING.to_hresult() => true,
            Err(_) => return false,
        };
        if pending {
            let rem = deadline.saturating_duration_since(Instant::now());
            let ms = u32::try_from(rem.as_millis()).unwrap_or(2000).min(2000);
            // SAFETY: valid event handle.
            if unsafe { WaitForSingleObject(event.0, ms) } != WAIT_OBJECT_0 {
                let _ = unsafe { CancelIo(pipe) };
                let mut ignored = 0u32;
                let _ = unsafe { GetOverlappedResult(pipe, &ov, &mut ignored, true) };
                return false;
            }
        }
        let mut written = 0u32;
        // SAFETY: overlapped write completed.
        if unsafe { GetOverlappedResult(pipe, &ov, &mut written, false) }.is_err() || written == 0 {
            return false;
        }
        data = &data[written as usize..];
    }
    true
}

fn write_envelope_overlapped(pipe: HANDLE, env: &Envelope) -> bool {
    let body = env.to_cbor();
    if body.len() > MAX_FRAME_LEN {
        return false;
    }
    let mut frame = Vec::with_capacity(4 + body.len());
    frame.extend_from_slice(&(body.len() as u32).to_be_bytes());
    frame.extend_from_slice(&body);
    write_all_overlapped(pipe, &frame, Duration::from_secs(2))
}

fn read_some_overlapped(pipe: HANDLE, buf: &mut [u8], timeout: Duration) -> Result<usize, ()> {
    let Ok(event_h) = (unsafe { CreateEventW(None, true, false, PCWSTR::null()) }) else {
        return Err(());
    };
    let event = OwnedHandle(event_h);
    let mut ov = OVERLAPPED { hEvent: event.0, ..Default::default() };
    // SAFETY: `buf` and `ov` stay live until completion or cancellation.
    let pending = match unsafe { ReadFile(pipe, Some(buf), None, Some(&mut ov)) } {
        Ok(()) => false,
        Err(e) if e.code() == ERROR_IO_PENDING.to_hresult() => true,
        Err(_) => return Err(()),
    };
    if pending {
        let ms = u32::try_from(timeout.as_millis()).unwrap_or(1000).min(1000);
        // SAFETY: valid event handle.
        if unsafe { WaitForSingleObject(event.0, ms) } != WAIT_OBJECT_0 {
            let _ = unsafe { CancelIo(pipe) };
            let mut ignored = 0u32;
            let _ = unsafe { GetOverlappedResult(pipe, &ov, &mut ignored, true) };
            return Err(());
        }
    }
    let mut read = 0u32;
    // SAFETY: overlapped read completed.
    unsafe { GetOverlappedResult(pipe, &ov, &mut read, false) }.map_err(|_| ())?;
    if read == 0 {
        return Err(());
    }
    Ok(read as usize)
}

/// Non-blocking poll + frame decode from the named pipe.
/// Returns `Ok(Some(env))` when a full frame is ready, `Ok(None)` when waiting,
/// or `Err(())` when disconnected or framing is invalid.
fn poll_pipe_envelope(pipe: HANDLE, read_buf: &mut Vec<u8>) -> Result<Option<Envelope>, ()> {
    let mut avail = 0u32;
    // SAFETY: valid connected pipe handle.
    unsafe { PeekNamedPipe(pipe, None, 0, None, Some(&mut avail), None) }.map_err(|_| ())?;
    if avail > 0 {
        let to_read = (avail as usize).min(64 * 1024);
        let start = read_buf.len();
        if start.saturating_add(to_read) > MAX_FRAME_LEN + 4 + 64 * 1024 {
            return Err(());
        }
        read_buf.resize(start + to_read, 0);
        let got = read_some_overlapped(pipe, &mut read_buf[start..], Duration::from_secs(1))?;
        read_buf.truncate(start + got);
    }
    if read_buf.len() < 4 {
        return Ok(None);
    }
    let len = u32::from_be_bytes([read_buf[0], read_buf[1], read_buf[2], read_buf[3]]) as usize;
    if len == 0 || len > MAX_FRAME_LEN {
        return Err(());
    }
    if read_buf.len() < 4 + len {
        return Ok(None);
    }
    let env = Envelope::from_cbor(&read_buf[4..4 + len]).map_err(|_| ())?;
    read_buf.drain(..4 + len);
    Ok(Some(env))
}

/// Verifies the connected pipe client belongs to `expected_sid` (or SYSTEM)
/// after reading at least one message from the pipe.
fn verify_pipe_client_sid(pipe: HANDLE, expected_sid: &str) -> bool {
    // SAFETY: client has written to the pipe; reverted immediately below.
    if unsafe { ImpersonateNamedPipeClient(pipe) }.is_err() {
        return false;
    }
    let mut token = HANDLE::default();
    // SAFETY: opens impersonation token on current thread.
    let opened = unsafe { OpenThreadToken(GetCurrentThread(), TOKEN_QUERY, true, &mut token) };
    // SAFETY: always revert impersonation immediately; abort if RevertToSelf fails.
    if unsafe { RevertToSelf() }.is_err() {
        std::process::abort();
    }
    if opened.is_err() {
        return false;
    }
    let sid = token_user_sid(token);
    // SAFETY: opened above, closed once.
    let _ = unsafe { CloseHandle(token) };
    sid.as_deref().is_some_and(|s| s == expected_sid || s == "S-1-5-18")
}

/// Captures the primary Winlogon screen via GDI (`BitBlt` / `StretchBlt`) with
/// the hardware pointer drawn via `DrawIconEx`, scaled so the longest side is
/// at most `max_size`. Must be called on the thread bound to `winsta0\Winlogon`.
fn capture_primary_screen(max_size: u32) -> Option<Bitmap> {
    if !is_winlogon_active() {
        return None;
    }
    // SAFETY: plain GDI queries on the thread's attached desktop (`winsta0\Winlogon`).
    unsafe {
        let src_w = GetSystemMetrics(SM_CXSCREEN);
        let src_h = GetSystemMetrics(SM_CYSCREEN);
        if src_w <= 0 || src_h <= 0 {
            return None;
        }
        let max_side = max_size.clamp(proto::MIN_FRAME_SIDE, proto::MAX_FRAME_SIDE);
        let longest = (src_w as u32).max(src_h as u32);
        let (dst_w, dst_h) = if longest <= max_side {
            (src_w, src_h)
        } else {
            let scale = f64::from(max_side) / f64::from(longest);
            (
                ((f64::from(src_w) * scale).round() as i32).max(1),
                ((f64::from(src_h) * scale).round() as i32).max(1),
            )
        };

        let screen_dc = GetDC(None);
        if screen_dc.is_invalid() {
            return None;
        }
        let mem_dc = CreateCompatibleDC(Some(screen_dc));
        if mem_dc.is_invalid() {
            let _ = ReleaseDC(None, screen_dc);
            return None;
        }
        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: dst_w,
                biHeight: -dst_h, // top-down DIB
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits: *mut core::ffi::c_void = std::ptr::null_mut();
        let Ok(dib): windows::core::Result<HBITMAP> =
            CreateDIBSection(Some(mem_dc), &bmi, DIB_RGB_COLORS, &mut bits, None, 0)
        else {
            let _ = DeleteDC(mem_dc);
            let _ = ReleaseDC(None, screen_dc);
            return None;
        };
        if bits.is_null() {
            let _ = DeleteObject(dib.into());
            let _ = DeleteDC(mem_dc);
            let _ = ReleaseDC(None, screen_dc);
            return None;
        }

        let prev = SelectObject(mem_dc, dib.into());
        let blitted = if dst_w == src_w && dst_h == src_h {
            BitBlt(mem_dc, 0, 0, dst_w, dst_h, Some(screen_dc), 0, 0, SRCCOPY).is_ok()
        } else {
            let _ = SetStretchBltMode(mem_dc, HALFTONE);
            StretchBlt(mem_dc, 0, 0, dst_w, dst_h, Some(screen_dc), 0, 0, src_w, src_h, SRCCOPY).as_bool()
        };

        if blitted {
            let mut cursor =
                CURSORINFO { cbSize: std::mem::size_of::<CURSORINFO>() as u32, ..Default::default() };
            if GetCursorInfo(&mut cursor).is_ok()
                && cursor.flags.0 & CURSOR_SHOWING.0 != 0
                && !cursor.hCursor.is_invalid()
            {
                let hotspot = cursor_hotspot(cursor.hCursor);
                let area = RECT { left: 0, top: 0, right: src_w, bottom: src_h };
                if let Some((cx, cy)) = pointer_in_frame(
                    (cursor.ptScreenPos.x, cursor.ptScreenPos.y),
                    hotspot,
                    area,
                    (dst_w as u32, dst_h as u32),
                ) {
                    let _ = DrawIconEx(mem_dc, cx, cy, cursor.hCursor.into(), 0, 0, 0, None, DI_NORMAL);
                }
            }
        }

        let byte_len = (dst_w as usize).checked_mul(dst_h as usize).and_then(|n| n.checked_mul(4));
        let bitmap = if blitted && let Some(len) = byte_len {
            let pixels = std::slice::from_raw_parts(bits.cast::<u8>(), len).to_vec();
            Some(Bitmap { width: dst_w as u32, height: dst_h as u32, bgra: pixels })
        } else {
            None
        };

        let _ = SelectObject(mem_dc, prev);
        let _ = DeleteObject(dib.into());
        let _ = DeleteDC(mem_dc);
        let _ = ReleaseDC(None, screen_dc);
        bitmap
    }
}

#[derive(Default)]
struct HelperInputState {
    move_rem_x: f32,
    move_rem_y: f32,
    scroll_rem_x: f32,
    scroll_rem_y: f32,
    held_left: bool,
    held_right: bool,
    held_middle: bool,
}

impl HelperInputState {
    fn release_held_buttons(&mut self) {
        let mut release = Vec::new();
        if std::mem::take(&mut self.held_left) {
            release.push(mouse_input(0, 0, 0, MOUSEEVENTF_LEFTUP));
        }
        if std::mem::take(&mut self.held_right) {
            release.push(mouse_input(0, 0, 0, MOUSEEVENTF_RIGHTUP));
        }
        if std::mem::take(&mut self.held_middle) {
            release.push(mouse_input(0, 0, 0, MOUSEEVENTF_MIDDLEUP));
        }
        if !release.is_empty() && is_winlogon_active() {
            send_inputs(&release);
        }
    }
}

impl Drop for HelperInputState {
    fn drop(&mut self) {
        self.release_held_buttons();
    }
}

fn send_inputs(inputs: &[INPUT]) {
    if inputs.is_empty() {
        return;
    }
    // SAFETY: `inputs` is a valid slice of initialized `INPUT` structs.
    unsafe {
        let _ = SendInput(inputs, std::mem::size_of::<INPUT>() as i32);
    }
}

fn mouse_input(dx: i32, dy: i32, mouse_data: i32, flags: MOUSE_EVENT_FLAGS) -> INPUT {
    INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT { dx, dy, mouseData: mouse_data as u32, dwFlags: flags, time: 0, dwExtraInfo: 0 },
        },
    }
}

fn vk_input(vk: VIRTUAL_KEY, extended: bool, up: bool) -> INPUT {
    let mut flags = KEYBD_EVENT_FLAGS(0);
    if extended {
        flags |= KEYEVENTF_EXTENDEDKEY;
    }
    if up {
        flags |= KEYEVENTF_KEYUP;
    }
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: vk, wScan: 0, dwFlags: flags, time: 0, dwExtraInfo: 0 } },
    }
}

fn unicode_input(unit: u16, up: bool) -> INPUT {
    let mut flags = KEYEVENTF_UNICODE;
    if up {
        flags |= KEYEVENTF_KEYUP;
    }
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT { wVk: VIRTUAL_KEY(0), wScan: unit, dwFlags: flags, time: 0, dwExtraInfo: 0 },
        },
    }
}

fn map_sd_key(key: &str) -> Option<(VIRTUAL_KEY, bool)> {
    Some(match key {
        "enter" => (VK_RETURN, false),
        "backspace" => (VK_BACK, false),
        "tab" => (VK_TAB, false),
        "escape" => (VK_ESCAPE, false),
        "space" => (VK_SPACE, false),
        "left" => (VK_LEFT, true),
        "right" => (VK_RIGHT, true),
        "up" => (VK_UP, true),
        "down" => (VK_DOWN, true),
        "home" => (VK_HOME, true),
        "end" => (VK_END, true),
        "page_up" => (VK_PRIOR, true),
        "page_down" => (VK_NEXT, true),
        "delete" => (VK_DELETE, true),
        "f1" => (VK_F1, false),
        "f2" => (VIRTUAL_KEY(VK_F1.0 + 1), false),
        "f3" => (VIRTUAL_KEY(VK_F1.0 + 2), false),
        "f4" => (VIRTUAL_KEY(VK_F1.0 + 3), false),
        "f5" => (VIRTUAL_KEY(VK_F1.0 + 4), false),
        "f6" => (VIRTUAL_KEY(VK_F1.0 + 5), false),
        "f7" => (VIRTUAL_KEY(VK_F1.0 + 6), false),
        "f8" => (VIRTUAL_KEY(VK_F1.0 + 7), false),
        "f9" => (VIRTUAL_KEY(VK_F1.0 + 8), false),
        "f10" => (VIRTUAL_KEY(VK_F1.0 + 9), false),
        "f11" => (VIRTUAL_KEY(VK_F1.0 + 10), false),
        "f12" => (VIRTUAL_KEY(VK_F1.0 + 11), false),
        other => match other.as_bytes() {
            [b] if b.is_ascii_lowercase() => (VIRTUAL_KEY(u16::from(b.to_ascii_uppercase())), false),
            [b] if b.is_ascii_digit() => (VIRTUAL_KEY(u16::from(*b)), false),
            _ => return None,
        },
    })
}

fn inject_sd_input(input: &SdInput, state: &mut HelperInputState) {
    if !input.is_valid() || !is_winlogon_active() {
        return;
    }
    match input {
        SdInput::MoveRel { dx, dy } => {
            let total_x = state.move_rem_x + dx;
            let total_y = state.move_rem_y + dy;
            let ix = total_x.round() as i32;
            let iy = total_y.round() as i32;
            state.move_rem_x = total_x - ix as f32;
            state.move_rem_y = total_y - iy as f32;
            if ix != 0 || iy != 0 {
                send_inputs(&[mouse_input(ix, iy, 0, MOUSEEVENTF_MOVE)]);
            }
        }
        SdInput::MoveAbs { x, y } => {
            let ax = (x.clamp(0.0, 1.0) * 65535.0).round() as i32;
            let ay = (y.clamp(0.0, 1.0) * 65535.0).round() as i32;
            send_inputs(&[mouse_input(ax, ay, 0, MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE)]);
        }
        SdInput::Button { button, action } => {
            let (down, up, slot) = match button {
                MouseButton::Left => (MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, &mut state.held_left),
                MouseButton::Right => (MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP, &mut state.held_right),
                MouseButton::Middle => (MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP, &mut state.held_middle),
            };
            *slot = matches!(action, ButtonAction::Down);
            match action {
                ButtonAction::Down => send_inputs(&[mouse_input(0, 0, 0, down)]),
                ButtonAction::Up => send_inputs(&[mouse_input(0, 0, 0, up)]),
                ButtonAction::Click => send_inputs(&[mouse_input(0, 0, 0, down), mouse_input(0, 0, 0, up)]),
            }
        }
        SdInput::Scroll { dx, dy } => {
            let total_x = state.scroll_rem_x + dx * (WHEEL_DELTA as f32);
            let total_y = state.scroll_rem_y - dy * (WHEEL_DELTA as f32);
            let ix = total_x.round() as i32;
            let iy = total_y.round() as i32;
            state.scroll_rem_x = total_x - ix as f32;
            state.scroll_rem_y = total_y - iy as f32;
            let mut batch = Vec::with_capacity(2);
            if iy != 0 {
                batch.push(mouse_input(0, 0, iy, MOUSEEVENTF_WHEEL));
            }
            if ix != 0 {
                batch.push(mouse_input(0, 0, ix, MOUSEEVENTF_HWHEEL));
            }
            send_inputs(&batch);
        }
        SdInput::Text { text } => {
            let mut batch = Vec::with_capacity(text.len() * 2);
            for unit in text.encode_utf16() {
                batch.push(unicode_input(unit, false));
                batch.push(unicode_input(unit, true));
            }
            if is_winlogon_active() {
                send_inputs(&batch);
            }
        }
        SdInput::Key { key, mods } => {
            if !proto::is_valid_key(key, mods) {
                return;
            }
            let Some((vk, extended)) = map_sd_key(key) else {
                return;
            };
            let mut mod_vks = Vec::with_capacity(mods.len());
            for m in mods {
                match m {
                    KeyMod::Ctrl => mod_vks.push(VK_CONTROL),
                    KeyMod::Alt => mod_vks.push(VK_MENU),
                    KeyMod::Shift => mod_vks.push(VK_SHIFT),
                    KeyMod::Win => return,
                }
            }
            let mut batch = Vec::with_capacity(mod_vks.len() * 2 + 2);
            for &m in &mod_vks {
                batch.push(vk_input(m, false, false));
            }
            batch.push(vk_input(vk, extended, false));
            batch.push(vk_input(vk, extended, true));
            for &m in mod_vks.iter().rev() {
                batch.push(vk_input(m, false, true));
            }
            if is_winlogon_active() {
                send_inputs(&batch);
            }
        }
    }
}

/// Entry point for the short-lived SYSTEM Winlogon helper (`--secure-desktop-helper`).
pub fn run_helper() -> i32 {
    if !is_running_as_system() {
        return 1;
    }
    let Ok(exe) = std::env::current_exe() else { return 1 };
    if !exe_is_admin_only(&exe) {
        return 1;
    }
    // SAFETY: per-monitor DPI awareness before any GetSystemMetrics / GDI calls.
    let _ = unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };

    let Some(session_id) = current_session_id() else { return 1 };
    let Some(user_sid) = session_user_sid(session_id) else { return 1 };
    if !is_sid(&user_sid) {
        return 1;
    }
    let Some(allowed_key) = verify_policy_tree(&user_sid) else { return 1 };
    let Some(secret_key) = verify_secret_key() else { return 1 };

    let allowed_phones = allowed_key.allowed_phone_keys();
    if allowed_phones.is_empty() {
        return 0;
    }
    let Some(seed_vec) = secret_key.get_binary(VALUE_HOST_SEED, 32) else { return 1 };
    let Ok(mut seed): Result<[u8; 32], _> = seed_vec.try_into() else { return 1 };
    let host_keypair = HostKeyPair::from_seed(&seed);
    seed.fill(0);

    // Wait briefly for Winlogon to finish switching, then attach this thread to
    // `winsta0\Winlogon` BEFORE any COM/WIC initialization creates a hidden window.
    let attach_deadline = Instant::now() + Duration::from_secs(2);
    let winlogon_handle = loop {
        if let Some(h) = open_winlogon_desktop() {
            break h;
        }
        if Instant::now() >= attach_deadline {
            return 0;
        }
        std::thread::sleep(Duration::from_millis(50));
    };
    let _desktop_guard = DesktopGuard(winlogon_handle);
    // SAFETY: valid Winlogon desktop handle; thread has no windows or hooks yet.
    if unsafe { SetThreadDesktop(winlogon_handle) } == 0 {
        return 1;
    }

    let kind = detect_secure_desktop_kind(session_id);
    // SAFETY: plain screen size queries on the attached Winlogon desktop.
    let (width, height) = unsafe { (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN)) };
    if width <= 0 || height <= 0 {
        return 1;
    }

    // Create single-instance named pipe accessible only to SYSTEM and this session's user.
    let sddl = format!("D:P(A;;GA;;;SY)(A;;GRGW;;;{user_sid})");
    let Ok(sd) = Descriptor::from_sddl(&sddl) else { return 1 };
    let attrs = SECURITY_ATTRIBUTES {
        nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: sd.0.0,
        bInheritHandle: false.into(),
    };
    let pipe_path = HSTRING::from(pipe_name(session_id));
    // SAFETY: `attrs` and `pipe_path` outlive the call; handle owned by `OwnedHandle`.
    let pipe_raw = unsafe {
        CreateNamedPipeW(
            &pipe_path,
            PIPE_ACCESS_DUPLEX | FILE_FLAG_FIRST_PIPE_INSTANCE | FILE_FLAG_OVERLAPPED,
            PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
            1,
            64 * 1024,
            64 * 1024,
            0,
            Some(&attrs),
        )
    };
    if pipe_raw.is_invalid() {
        return 1;
    }
    let pipe = OwnedHandle(pipe_raw);

    let started = Instant::now();
    let max_deadline = started + MAX_LIFETIME;
    if !connect_pipe_overlapped(pipe.0, started + CONNECT_TIMEOUT) {
        return 0;
    }

    // Verify connecting process belongs to this session.
    let mut client_session = 0u32;
    // SAFETY: connected server pipe handle.
    if unsafe { GetNamedPipeClientSessionId(pipe.0, &mut client_session) }.is_err()
        || client_session != session_id
    {
        return 1;
    }

    // Begin cryptographic handshake and send signed `sd.hello`.
    let Ok((pending, hello)) = HostPending::begin(&host_keypair, kind, width as u32, height as u32) else {
        return 1;
    };
    let Ok(hello_env) = Envelope::new(types::SD_HELLO, &hello) else { return 1 };
    if !write_envelope_overlapped(pipe.0, &hello_env) {
        return 0;
    }

    // Wait for `sd.join` from an allowlisted paired phone.
    let mut read_buf = Vec::new();
    let hs_deadline = Instant::now() + HANDSHAKE_TIMEOUT;
    let mut session: HostSession = loop {
        if !is_winlogon_active() || Instant::now() >= hs_deadline {
            let end = SdEnd {
                session_id: pending.session_id(),
                reason: if is_winlogon_active() {
                    proto::REASON_TIMEOUT.into()
                } else {
                    proto::REASON_DESKTOP_CLOSED.into()
                },
            };
            if let Ok(env) = Envelope::new(types::SD_END, &end) {
                let _ = write_envelope_overlapped(pipe.0, &env);
            }
            return 0;
        }
        match poll_pipe_envelope(pipe.0, &mut read_buf) {
            Ok(Some(env)) => {
                // Client has now written to the pipe; verify its user SID matches this session.
                if !verify_pipe_client_sid(pipe.0, &user_sid) {
                    return 1;
                }
                if env.t == types::SD_END {
                    return 0;
                }
                if env.t == types::SD_JOIN
                    && let Ok(join) = env.body::<SdPhoneHello>()
                {
                    match pending.accept_phone(&join, &allowed_phones) {
                        Ok(established) => break established,
                        Err(_) => {
                            let end = SdEnd {
                                session_id: hello.session_id,
                                reason: proto::REASON_NOT_ALLOWED.into(),
                            };
                            if let Ok(reply) = Envelope::new(types::SD_END, &end) {
                                let _ = write_envelope_overlapped(pipe.0, &reply);
                            }
                            return 0;
                        }
                    }
                }
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(15)),
            Err(()) => return 0,
        }
    };

    let mut input_state = HelperInputState::default();
    let mut last_activity = Instant::now();
    let mut last_capture: Option<Instant> = None;
    let mut last_frame_hash: Option<[u8; 32]> = None;

    let close_reason = loop {
        if !is_winlogon_active() {
            break proto::REASON_DESKTOP_CLOSED;
        }
        if Instant::now() >= max_deadline || last_activity.elapsed() >= IDLE_TIMEOUT {
            break proto::REASON_TIMEOUT;
        }

        let mut handled_any = false;
        let mut stop_reason: Option<&'static str> = None;
        loop {
            match poll_pipe_envelope(pipe.0, &mut read_buf) {
                Ok(Some(env)) => {
                    handled_any = true;
                    if env.t == types::SD_END {
                        stop_reason = Some(proto::REASON_USER_STOPPED);
                        break;
                    }
                    if env.t == types::SD_PACKET
                        && let Ok(pkt) = env.body::<SdPacket>()
                    {
                        match session.decrypt(&pkt) {
                            Ok(SdPhonePayload::Grant) => {
                                last_activity = Instant::now();
                            }
                            Ok(SdPhonePayload::Input { input }) => {
                                last_activity = Instant::now();
                                if session.granted() {
                                    inject_sd_input(&input, &mut input_state);
                                }
                            }
                            Ok(SdPhonePayload::Video { .. }) => {
                                last_activity = Instant::now();
                                last_frame_hash = None;
                                last_capture = None;
                            }
                            Ok(SdPhonePayload::Ping) => {
                                last_activity = Instant::now();
                            }
                            Ok(SdPhonePayload::Close) => {
                                stop_reason = Some(proto::REASON_USER_STOPPED);
                                break;
                            }
                            Err(_) => {}
                        }
                    }
                }
                Ok(None) => break,
                Err(()) => {
                    stop_reason = Some(proto::REASON_DISCONNECTED);
                    break;
                }
            }
        }
        if let Some(reason) = stop_reason {
            break reason;
        }

        if session.want_video() && last_capture.is_none_or(|t| t.elapsed() >= CAPTURE_INTERVAL) {
            last_capture = Some(Instant::now());
            if let Some(bitmap) = capture_primary_screen(session.max_size()) {
                let hash = *blake3::hash(&bitmap.bgra).as_bytes();
                if last_frame_hash != Some(hash) {
                    let mut encoded = encode_jpeg(&bitmap).ok();
                    let mut frame_w = bitmap.width;
                    let mut frame_h = bitmap.height;
                    if let Some(ref jpeg) = encoded
                        && jpeg.len() > proto::MAX_FRAME_JPEG_BYTES
                    {
                        let smaller_side =
                            (bitmap.width.max(bitmap.height) * 3 / 4).max(proto::MIN_FRAME_SIDE);
                        let smaller = scale_to(&bitmap, smaller_side);
                        frame_w = smaller.width;
                        frame_h = smaller.height;
                        encoded = encode_jpeg(&smaller).ok();
                    }
                    if let Some(jpeg) = encoded
                        && jpeg.len() <= proto::MAX_FRAME_JPEG_BYTES
                        && let Ok(pkt) =
                            session.encrypt(&SdHostPayload::Frame { width: frame_w, height: frame_h, jpeg })
                        && let Ok(env) = Envelope::new(types::SD_PACKET, &pkt)
                    {
                        if !write_envelope_overlapped(pipe.0, &env) {
                            break proto::REASON_DISCONNECTED;
                        }
                        last_frame_hash = Some(hash);
                    }
                }
            } else if !is_winlogon_active() {
                break proto::REASON_DESKTOP_CLOSED;
            }
        }

        if !handled_any {
            std::thread::sleep(Duration::from_millis(12));
        }
    };

    input_state.release_held_buttons();
    if let Ok(pkt) = session.encrypt(&SdHostPayload::Closed { reason: close_reason.into() })
        && let Ok(env) = Envelope::new(types::SD_PACKET, &pkt)
    {
        let _ = write_envelope_overlapped(pipe.0, &env);
    }
    // SAFETY: flush final Closed packet before disconnecting the pipe.
    unsafe {
        let _ = FlushFileBuffers(pipe.0);
        let _ = DisconnectNamedPipe(pipe.0);
    }
    0
}

// ---- User-mode relay (untrusted transport bridge inside desktop app) ----

pub mod relay {
    use std::sync::mpsc::{self, SyncSender};

    use super::*;

    struct ActiveRelay {
        peer: DeviceId,
        tx: SyncSender<Envelope>,
        stop: Arc<AtomicBool>,
    }

    static ACTIVE: Mutex<Option<ActiveRelay>> = Mutex::new(None);

    /// Whether a secure-desktop relay is currently running for `peer`.
    pub fn is_active_for(peer: &DeviceId) -> bool {
        ACTIVE
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
            .is_some_and(|a| a.peer == *peer && !a.stop.load(Ordering::Acquire))
    }

    /// Starts the SYSTEM broker + pipe relay for `peer` if and only if:
    /// - this PC has secure-desktop control allowed for `peer` in HKLM,
    /// - `peer` has `remote_input` enabled,
    /// - `peer` offers `input.secure_desktop`.
    ///
    /// Returns `true` when the relay is active (or was already active for `peer`).
    /// Returns `false` when the caller should fall back to the #1110 notice.
    pub fn start_if_allowed(peer: DeviceId, node: Node, rt: tokio::runtime::Handle) -> bool {
        if !is_device_allowed(&peer) {
            return false;
        }
        if !node.peer_offers(peer, INPUT_SECURE_DESKTOP) {
            return false;
        }
        let remote_on = node
            .device_toggles(peer)
            .is_ok_and(|toggles| toggles.iter().any(|(name, on)| *name == "remote_input" && *on));
        if !remote_on {
            return false;
        }

        let (rx, stop) = {
            let mut slot = ACTIVE.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(existing) = slot.as_ref()
                && !existing.stop.load(Ordering::Acquire)
            {
                return existing.peer == peer;
            }
            let (tx, rx) = mpsc::sync_channel(64);
            let stop = Arc::new(AtomicBool::new(false));
            *slot = Some(ActiveRelay { peer, tx, stop: Arc::clone(&stop) });
            (rx, stop)
        };

        let stop_thread = Arc::clone(&stop);
        let spawned = std::thread::Builder::new().name("sd-relay".into()).spawn(move || {
            run_relay_thread(peer, node, rt, rx, &stop_thread);
            stop_thread.store(true, Ordering::Release);
            let mut slot = ACTIVE.lock().unwrap_or_else(|e| e.into_inner());
            if slot.as_ref().is_some_and(|a| Arc::ptr_eq(&a.stop, &stop_thread)) {
                *slot = None;
            }
        });
        if spawned.is_err() {
            stop.store(true, Ordering::Release);
            let mut slot = ACTIVE.lock().unwrap_or_else(|e| e.into_inner());
            if slot.as_ref().is_some_and(|a| Arc::ptr_eq(&a.stop, &stop)) {
                *slot = None;
            }
            return false;
        }
        true
    }

    pub fn on_join(peer: &DeviceId, join: SdPhoneHello) {
        if let Ok(env) = Envelope::new(types::SD_JOIN, &join) {
            forward(peer, env);
        }
    }

    pub fn on_packet(peer: &DeviceId, packet: SdPacket) {
        if let Ok(env) = Envelope::new(types::SD_PACKET, &packet) {
            forward(peer, env);
        }
    }

    pub fn on_end(peer: &DeviceId, end: SdEnd) {
        if let Ok(env) = Envelope::new(types::SD_END, &end) {
            forward(peer, env);
        }
    }

    pub fn on_peer_disconnected(peer: &DeviceId) {
        let slot = ACTIVE.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(active) = slot.as_ref()
            && active.peer == *peer
        {
            active.stop.store(true, Ordering::Release);
        }
    }

    pub fn stop_all() {
        let slot = ACTIVE.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(active) = slot.as_ref() {
            active.stop.store(true, Ordering::Release);
        }
    }

    fn forward(peer: &DeviceId, env: Envelope) {
        let slot = ACTIVE.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(active) = slot.as_ref()
            && active.peer == *peer
            && !active.stop.load(Ordering::Acquire)
        {
            let _ = active.tx.try_send(env);
        }
    }

    fn trigger_broker_task() -> bool {
        let Ok(schtasks) = schtasks_path() else { return false };
        std::process::Command::new(&schtasks)
            .args(["/Run", "/TN", TASK])
            .creation_flags(CREATE_NO_WINDOW.0)
            .status()
            .is_ok_and(|s| s.success())
    }

    fn open_client_pipe(session_id: u32, stop: &AtomicBool) -> Option<OwnedHandle> {
        let name = HSTRING::from(pipe_name(session_id));
        let deadline = Instant::now() + Duration::from_secs(5);
        while !stop.load(Ordering::Acquire) && Instant::now() < deadline {
            if input_desktop() != InputDesktop::Secure {
                return None;
            }
            // SAFETY: opens client end of the SYSTEM helper's named pipe with
            // identification-only SQOS and overlapped I/O.
            let opened = unsafe {
                CreateFileW(
                    &name,
                    GENERIC_READ.0 | GENERIC_WRITE.0,
                    FILE_SHARE_NONE,
                    None,
                    OPEN_EXISTING,
                    FILE_ATTRIBUTE_NORMAL
                        | FILE_FLAG_OVERLAPPED
                        | SECURITY_SQOS_PRESENT
                        | SECURITY_IDENTIFICATION,
                    None,
                )
            };
            if let Ok(h) = opened {
                return Some(OwnedHandle(h));
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        None
    }

    enum Outbound {
        Hello(SdHostHello),
        Packet(SdPacket),
        End(SdEnd),
    }

    fn run_relay_thread(
        peer: DeviceId,
        node: Node,
        rt: tokio::runtime::Handle,
        rx: mpsc::Receiver<Envelope>,
        stop: &AtomicBool,
    ) {
        let Some(session_id) = current_session_id() else { return };
        if !trigger_broker_task() {
            tracing::warn!(%peer, "secure-desktop relay: couldn't start scheduled task");
            return;
        }
        let Some(pipe) = open_client_pipe(session_id, stop) else {
            tracing::debug!(%peer, "secure-desktop relay: helper pipe didn't open");
            return;
        };

        // Single ordered sender task so `sd.hello`, sequential `sd.packet`s, and
        // `sd.end` never overtake each other on the QUIC control stream.
        let (out_tx, mut out_rx) = tokio::sync::mpsc::channel::<Outbound>(64);
        let send_node = node.clone();
        rt.spawn(async move {
            while let Some(msg) = out_rx.recv().await {
                let res = match msg {
                    Outbound::Hello(hello) => send_node.send_secure_desktop_hello(peer, hello).await,
                    Outbound::Packet(pkt) => send_node.send_secure_desktop_packet(peer, pkt).await,
                    Outbound::End(end) => send_node.send_secure_desktop_end(peer, end).await,
                };
                if res.is_err() {
                    break;
                }
            }
        });

        let mut read_buf = Vec::new();
        while !stop.load(Ordering::Acquire) {
            let mut active = false;
            while let Ok(env) = rx.try_recv() {
                active = true;
                if !write_envelope_overlapped(pipe.0, &env) {
                    return;
                }
            }
            loop {
                match poll_pipe_envelope(pipe.0, &mut read_buf) {
                    Ok(Some(env)) => {
                        active = true;
                        match env.t.as_str() {
                            types::SD_HELLO => {
                                if let Ok(hello) = env.body::<SdHostHello>()
                                    && out_tx.blocking_send(Outbound::Hello(hello)).is_err()
                                {
                                    return;
                                }
                            }
                            types::SD_PACKET => {
                                if let Ok(pkt) = env.body::<SdPacket>()
                                    && out_tx.blocking_send(Outbound::Packet(pkt)).is_err()
                                {
                                    return;
                                }
                            }
                            types::SD_END => {
                                if let Ok(end) = env.body::<SdEnd>() {
                                    let _ = out_tx.blocking_send(Outbound::End(end));
                                }
                                return;
                            }
                            _ => {}
                        }
                    }
                    Ok(None) => break,
                    Err(()) => return,
                }
            }
            if !active {
                std::thread::sleep(Duration::from_millis(10));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SYSTEM: &str = "S-1-5-18";
    const ADMINS: &str = "S-1-5-32-544";
    const USERS: &str = "S-1-5-32-545";
    const EVERYONE: &str = "S-1-1-0";
    const USER_SID: &str = "S-1-5-21-1-2-3-1001";
    const KEY_ALL: u32 = 0x000F_003F;

    fn allow(sid: &str, mask: u32) -> Ace {
        Ace { kind: ACCESS_ALLOWED_ACE_TYPE, flags: 0, sid: sid.into(), mask }
    }

    #[test]
    fn secret_acl_only_trusts_system_and_admins() {
        let valid = [allow(SYSTEM, KEY_ALL), allow(ADMINS, KEY_ALL)];
        assert!(is_trusted_secret_acl(ADMINS, &valid));
        assert!(is_trusted_secret_acl(SYSTEM, &valid));
        // Even read-only access for Users or Everyone on Secret is rejected.
        assert!(!is_trusted_secret_acl(ADMINS, &[allow(SYSTEM, KEY_ALL), allow(USERS, KEY_READ.0)]));
        assert!(!is_trusted_secret_acl(ADMINS, &[allow(SYSTEM, KEY_ALL), allow(EVERYONE, KEY_READ.0)]));
        assert!(!is_trusted_secret_acl(USER_SID, &valid));
        assert!(!is_trusted_secret_acl(
            ADMINS,
            &[allow(SYSTEM, KEY_ALL), Ace { kind: 9, flags: 0, sid: String::new(), mask: 0 }]
        ));
    }

    #[test]
    fn policy_acl_allows_user_read_and_rejects_any_non_admin_write() {
        let valid = [allow(SYSTEM, KEY_ALL), allow(ADMINS, KEY_ALL), allow(USERS, KEY_READ.0)];
        assert!(is_trusted_policy_acl(ADMINS, &valid));
        assert!(is_trusted_policy_acl(SYSTEM, &valid));
        assert!(!is_trusted_policy_acl(USER_SID, &valid));

        for extra in [
            0x0000_0002, // KEY_SET_VALUE
            0x0000_0004, // KEY_CREATE_SUB_KEY
            0x0000_0020, // KEY_CREATE_LINK
            0x0001_0000, // DELETE
            WRITE_DAC,
            WRITE_OWNER,
            0x1000_0000, // GENERIC_ALL
            0x4000_0000, // GENERIC_WRITE
        ] {
            let mut tampered = valid.to_vec();
            tampered[2].mask |= extra;
            assert!(!is_trusted_policy_acl(ADMINS, &tampered), "mask {extra:#x} must be rejected");
        }
    }

    #[test]
    fn task_xml_escapes_path_and_sets_hardened_sddl() {
        let xml = task_xml(Path::new(r"C:\Program Files\A & B\nectarlink-desktop.exe"));
        assert!(xml.contains(r#"<Command>"C:\Program Files\A &amp; B\nectarlink-desktop.exe"</Command>"#));
        assert!(xml.contains(&format!("<Arguments>{BROKER_ARG}</Arguments>")));
        assert!(
            xml.contains("<SecurityDescriptor>D:(A;;FA;;;SY)(A;;FA;;;BA)(A;;GRGX;;;AU)</SecurityDescriptor>")
        );
        assert!(xml.contains("<UserId>S-1-5-18</UserId>"));
        assert!(xml.contains("<ExecutionTimeLimit>PT5M</ExecutionTimeLimit>"));
    }

    #[test]
    fn key_mapping_matches_protocol_allowlist() {
        assert!(map_sd_key("enter").is_some());
        assert!(map_sd_key("f12").is_some());
        assert!(map_sd_key("y").is_some());
        assert!(map_sd_key("0").is_some());
        assert!(map_sd_key("win").is_none());
        assert!(map_sd_key("lock").is_none());
        assert!(map_sd_key("task_view").is_none());
    }
}
