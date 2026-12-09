// SPDX-License-Identifier: GPL-3.0-or-later
//! Phone control of Windows UAC consent prompts: the elevated setup step, the
//! SYSTEM broker and helper, the admin-only policy in HKLM, and the user-mode
//! relay.
//!
//! - Nothing here changes a Windows UAC or SAS policy value; it only reads them.
//! - Off by default. Turning it on for a phone runs the elevated setup step
//!   (`--secure-desktop-enroll`), where the user types the code the phone shows
//!   ([`super::secure_desktop_code`]). Only a phone that proved it knew that
//!   code is written to `HKLM\Software\Nectarlink\SecureDesktop\Users\<SID>\Allowed`,
//!   and the phone pins this PC's host key in the same exchange.
//! - The host key's seed is in `...\SecureDesktop\Secret`, readable only by
//!   SYSTEM and Administrators. Broker, helper and setup fail closed when an
//!   HKLM key's owner or DACL, or the installed executable, is writable by
//!   non-administrators.
//! - The helper runs only for a UAC consent prompt (a single `consent.exe` on
//!   the secure desktop, an unlocked session, an admin-approval account and a
//!   consent policy), binds itself to that one `consent.exe` process, checks it
//!   and the input desktop before every `SendInput`, and exits when either goes.
//!   Pipe reads and writes run on their own threads, so the user-mode relay
//!   can't stall those checks.
//! - The desktop app relays opaque `sd.*` envelopes. It can't read the picture,
//!   forge or replay a tap, or hold one back past the freshness window.

#![allow(unsafe_code)]

use std::{
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
        mpsc::{self, Receiver, RecvTimeoutError, SyncSender, TrySendError},
    },
    time::{Duration, Instant},
};

use nectarlink_core::{
    ButtonAction, DeviceId, INPUT_SECURE_DESKTOP, MouseButton, Node, SdEnd, SdEnrollDone, SdEnrollEnd,
    SdEnrollPhone, SdHostPayload, SdInput, SdPacket, SdPhoneHello, SecureDesktopError,
    secure_desktop::{
        EnrollHost, EnrollWithShare, HostKeyPair, HostPending, HostSession, PhoneAction, generate_host_seed,
        proto,
    },
};
use nectarlink_protocol::{Envelope, MAX_FRAME_LEN, messages::types};
use windows::{
    Win32::{
        Foundation::{
            CloseHandle, ERROR_FILE_NOT_FOUND, ERROR_IO_PENDING, ERROR_MORE_DATA, ERROR_NOT_ALL_ASSIGNED,
            ERROR_PIPE_CONNECTED, ERROR_SUCCESS, GENERIC_READ, GENERIC_WRITE, GetLastError, HANDLE, HLOCAL,
            HWND, LUID, LocalFree, RECT, WAIT_OBJECT_0, WAIT_TIMEOUT,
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
                SE_KERNEL_OBJECT, SE_REGISTRY_KEY,
            },
            DACL_SECURITY_INFORMATION, DuplicateTokenEx, GetAce, GetTokenInformation, IsWellKnownSid,
            LUID_AND_ATTRIBUTES, LookupPrivilegeValueW, OWNER_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR,
            PSID, SE_ASSIGNPRIMARYTOKEN_NAME, SE_CHANGE_NOTIFY_NAME, SE_INCREASE_QUOTA_NAME,
            SE_PRIVILEGE_ENABLED, SE_PRIVILEGE_REMOVED, SE_TCB_NAME, SECURITY_ATTRIBUTES,
            SecurityIdentification, SetTokenInformation, TOKEN_ADJUST_PRIVILEGES, TOKEN_ALL_ACCESS,
            TOKEN_DUPLICATE, TOKEN_ELEVATION_TYPE, TOKEN_PRIVILEGES, TOKEN_QUERY, TOKEN_USER,
            TokenElevationType, TokenElevationTypeFull, TokenElevationTypeLimited, TokenPrimary,
            TokenPrivileges, TokenSessionId, TokenUser, WinLocalSystemSid,
        },
        Storage::FileSystem::{
            CreateFileW, FILE_ATTRIBUTE_NORMAL, FILE_FLAG_FIRST_PIPE_INSTANCE, FILE_FLAG_OVERLAPPED,
            FILE_SHARE_NONE, OPEN_EXISTING, PIPE_ACCESS_DUPLEX, ReadFile, SECURITY_IDENTIFICATION,
            SECURITY_SQOS_PRESENT, WriteFile,
        },
        System::{
            IO::{CancelIo, CancelIoEx, GetOverlappedResult, OVERLAPPED},
            Pipes::{
                ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, GetNamedPipeClientProcessId,
                GetNamedPipeClientSessionId, GetNamedPipeServerSessionId, PIPE_READMODE_BYTE,
                PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE, PIPE_WAIT,
            },
            Registry::{
                HKEY, HKEY_LOCAL_MACHINE, KEY_ALL_ACCESS, KEY_READ, KEY_SET_VALUE, REG_BINARY,
                REG_CREATE_KEY_DISPOSITION, REG_OPTION_NON_VOLATILE, REG_SAM_FLAGS, RRF_RT_REG_BINARY,
                RRF_RT_REG_DWORD, RegCloseKey, RegCreateKeyExW, RegDeleteValueW, RegEnumKeyExW,
                RegEnumValueW, RegGetValueW, RegOpenKeyExW, RegSetKeySecurity, RegSetValueExW,
            },
            RemoteDesktop::{
                ProcessIdToSessionId, WTS_CURRENT_SERVER_HANDLE, WTS_SESSION_INFOW, WTSActive,
                WTSEnumerateSessionsW, WTSFreeMemory, WTSINFOEXW, WTSQuerySessionInformationW,
                WTSQueryUserToken, WTSSessionInfoEx,
            },
            Threading::{
                CREATE_NO_WINDOW, CreateEventW, CreateProcessAsUserW, GetCurrentProcess, GetCurrentProcessId,
                OpenProcess, OpenProcessToken, PROCESS_INFORMATION, PROCESS_NAME_WIN32,
                PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE, QueryFullProcessImageNameW,
                STARTUPINFOW, WaitForSingleObject,
            },
        },
        UI::{
            Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent},
            HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext},
            Input::KeyboardAndMouse::{
                INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBD_EVENT_FLAGS, KEYBDINPUT,
                KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP, MOUSE_EVENT_FLAGS, MOUSEEVENTF_ABSOLUTE,
                MOUSEEVENTF_HWHEEL, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, MOUSEEVENTF_MIDDLEDOWN,
                MOUSEEVENTF_MIDDLEUP, MOUSEEVENTF_MOVE, MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP,
                MOUSEEVENTF_WHEEL, MOUSEINPUT, SendInput, VIRTUAL_KEY, VK_DOWN, VK_ESCAPE, VK_LEFT,
                VK_RETURN, VK_RIGHT, VK_SPACE, VK_TAB, VK_UP,
            },
            WindowsAndMessaging::{
                CURSOR_SHOWING, CURSORINFO, DI_NORMAL, DispatchMessageW, DrawIconEx, GetCursorInfo,
                GetSystemMetrics, GetWindowThreadProcessId, IsWindowVisible, MSG, PM_REMOVE, PeekMessageW,
                SM_CXSCREEN, SM_CYSCREEN, TranslateMessage, WHEEL_DELTA, WINEVENT_OUTOFCONTEXT,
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
    secure_desktop_code::{CodeScreen, ScreenEvent},
    unlock::current_user_sid,
    update_off::is_sid,
};

/// Scheduled task, registered while at least one phone is enrolled.
pub const TASK: &str = "Nectarlink Secure Desktop";
/// The task's entry point: SYSTEM in session 0, starts [`HELPER_ARG`] for a consent prompt.
pub const BROKER_ARG: &str = "--secure-desktop-broker";
/// The short-lived SYSTEM helper in the user's session, on `winsta0\Winlogon`.
pub const HELPER_ARG: &str = "--secure-desktop-helper";
/// Elevated setup step: `--secure-desktop-enroll <device_id> <pipe_name>`.
pub const ENROLL_ARG: &str = "--secure-desktop-enroll";
/// Elevated step: `--secure-desktop-disable <device_id>`.
pub const DISABLE_ARG: &str = "--secure-desktop-disable";
/// Installer step (elevated): points the task at the newly installed executable, or removes it.
pub const REPAIR_TASK_ARG: &str = "--secure-desktop-repair-task";

const PARENT_KEY: &str = r"Software\Nectarlink";
pub const ROOT_KEY: &str = r"Software\Nectarlink\SecureDesktop";
pub const SECRET_KEY: &str = r"Software\Nectarlink\SecureDesktop\Secret";
pub const USERS_KEY: &str = r"Software\Nectarlink\SecureDesktop\Users";
/// Read only: Windows' UAC policy values.
const UAC_POLICY_KEY: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Policies\System";

const VALUE_HOST_SEED: &str = "HostSeed";
const VALUE_HOST_PUBKEY: &str = "HostPublicKey";

const WRITE_DAC: u32 = 0x0004_0000;
const WRITE_OWNER: u32 = 0x0008_0000;
const ACCESS_ALLOWED_ACE_TYPE: u8 = 0;
const ACCESS_DENIED_ACE_TYPE: u8 = 1;
const INHERIT_ONLY_ACE: u8 = 0x08;

const SYSTEM_SID: &str = "S-1-5-18";
const ADMINS_SID: &str = "S-1-5-32-544";
/// SYSTEM and Built-in Administrators.
const TRUSTED_SECRET_SIDS: [&str; 2] = [SYSTEM_SID, ADMINS_SID];
/// SYSTEM, Built-in Administrators, and TrustedInstaller (for inherited parent HKLM keys).
const TRUSTED_POLICY_SIDS: [&str; 3] =
    [SYSTEM_SID, ADMINS_SID, "S-1-5-80-956008885-3418522649-1831038044-1853292631-2271478464"];

/// Owned by Administrators; SYSTEM and Admins full control; Users read-only; no inheritance.
const POLICY_SDDL: &str = "O:BAD:P(A;CI;KA;;;SY)(A;CI;KA;;;BA)(A;CI;KR;;;BU)";
/// Owned by Administrators; SYSTEM and Admins full control only; no inheritance.
const SECRET_SDDL: &str = "O:BAD:P(A;;KA;;;SY)(A;;KA;;;BA)";

/// `WTS_SESSIONSTATE_UNLOCK` in `WTSINFOEX_LEVEL1_W::SessionFlags`.
const SESSION_UNLOCKED: i32 = 1;
/// `EVENT_SYSTEM_DESKTOPSWITCH`.
const EVENT_SYSTEM_DESKTOPSWITCH: u32 = 0x0020;

/// Helper limits.
const CONSENT_WAIT: Duration = Duration::from_secs(3);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);
const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(15);
/// The phone pings every second while it watches; this long without one ends the session.
const IDLE_TIMEOUT: Duration = Duration::from_secs(30);
const MAX_LIFETIME: Duration = Duration::from_secs(300);
const CAPTURE_INTERVAL: Duration = Duration::from_millis(150);
/// The relay stopped reading for this long: end the session.
const WRITER_STALL: Duration = Duration::from_secs(3);
/// The broker waits this long for the helper, then leaves it running.
const BROKER_WAIT: Duration = Duration::from_secs(20);
/// The broker never ends sooner than this, so the task's `IgnoreNew` limits
/// how often anyone (including a program of the user's) can start it.
const BROKER_MIN_LIFETIME: Duration = Duration::from_secs(3);
/// How long the relay looks for the helper's pipe after starting the task.
const HELPER_PIPE_WAIT: Duration = Duration::from_secs(4);
/// How long the relay remembers that a phone isn't enrolled here.
const NOT_ALLOWED_CACHE: Duration = Duration::from_secs(5);
/// How often the helper re-checks the prompt is still a consent prompt on
/// an unlocked session (and always before input).
const PROMPT_RECHECK: Duration = Duration::from_millis(250);

/// The setup step's limits.
const ENROLL_CONNECT_TIMEOUT: Duration = Duration::from_secs(20);
/// How long one code stays on the screen waiting for the phone.
const ENROLL_CODE_TIMEOUT: Duration = Duration::from_secs(120);
/// Fresh codes per approval after a mismatch; each takes one guess.
const ENROLL_MAX_CODES: usize = proto::ENROLL_MAX_CODES as usize;
const ENROLL_DONE_TIMEOUT: Duration = Duration::from_secs(30);
/// What the user-mode side waits for the whole setup step.
/// Longer than connecting plus every code's wait and confirmation, so the
/// setup step always finishes (and puts the user's desktop back) first.
const ENROLL_TOTAL_TIMEOUT: Duration = Duration::from_secs(480);

/// Exit codes of the elevated steps, read by [`enroll_device`] and [`disable_device`].
pub mod exit {
    pub const OK: i32 = 0;
    pub const NOT_PROTECTED_FOLDER: i32 = 20;
    pub const BAD_ARGUMENTS: i32 = 21;
    pub const KEY_FAILURE: i32 = 22;
    pub const TASK_FAILURE: i32 = 23;
    /// The account that approved isn't the signed-in one, or isn't an admin-approval account.
    pub const NEEDS_ADMIN_ACCOUNT: i32 = 24;
    /// The user closed the code window.
    pub const CANCELLED: i32 = 25;
    /// The phone said the code didn't match.
    pub const CODE_MISMATCH: i32 = 26;
    /// The phone was busy, cancelled, timed out or never answered.
    pub const PHONE_UNAVAILABLE: i32 = 27;
    /// The desktop app never connected, or the link broke.
    pub const LINK_FAILURE: i32 = 28;
    /// Something switched the screen away from the code: that code was dropped.
    pub const INTERRUPTED: i32 = 29;
}

/// Why turning phone control of admin prompts on or off failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ToggleError {
    /// NectarLink isn't installed in an administrator-only folder.
    NotProtectedFolder,
    /// The user said no to Windows' prompt or closed the code window.
    Declined,
    /// Needs an administrator account with admin approval (consent prompts).
    NeedsAdminAccount,
    /// The phone said the typed code didn't match.
    CodeMismatch,
    /// The phone isn't connected, is too old, was busy, or didn't answer.
    PhoneUnavailable,
    /// Something switched the screen away from the code, so setup stopped.
    Interrupted,
    /// Something else (a short reason for logs).
    Failed(String),
}

/// What an elevated step's exit code means for the toggle.
pub fn toggle_result(code: Option<u32>) -> Result<(), ToggleError> {
    match code.map(|c| c as i32) {
        Some(exit::OK) => Ok(()),
        Some(exit::NOT_PROTECTED_FOLDER) => Err(ToggleError::NotProtectedFolder),
        Some(exit::CANCELLED) => Err(ToggleError::Declined),
        Some(exit::NEEDS_ADMIN_ACCOUNT) => Err(ToggleError::NeedsAdminAccount),
        Some(exit::CODE_MISMATCH) => Err(ToggleError::CodeMismatch),
        Some(exit::PHONE_UNAVAILABLE) => Err(ToggleError::PhoneUnavailable),
        Some(exit::INTERRUPTED) => Err(ToggleError::Interrupted),
        Some(other) => Err(ToggleError::Failed(format!("setup exited with code {other}"))),
        None => Err(ToggleError::Failed("setup timed out".into())),
    }
}

// ---- Pure checks (unit-tested) ----

/// Whether `owner` and `aces` keep a key to SYSTEM and Administrators only
/// (not even read access for anyone else).
pub fn is_trusted_secret_acl(owner: &str, aces: &[Ace]) -> bool {
    TRUSTED_SECRET_SIDS.contains(&owner)
        && aces.iter().all(|ace| match ace.kind {
            ACCESS_DENIED_ACE_TYPE => true,
            _ if ace.flags & INHERIT_ONLY_ACE != 0 => true,
            ACCESS_ALLOWED_ACE_TYPE => TRUSTED_SECRET_SIDS.contains(&ace.sid.as_str()),
            _ => false,
        })
}

/// Whether `owner` and `aces` stop any non-administrator writing, renaming,
/// deleting or re-permissioning a policy key.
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

/// Whether Windows' UAC policy shows an administrator a consent prompt (Yes or
/// No) rather than asking for a password, PIN or Windows Hello. Missing values
/// mean Windows' defaults.
///
/// `ConsentPromptBehaviorAdmin`: 2, 4 and 5 ask for consent; 1 and 3 ask for
/// credentials; 0 doesn't ask. `TypeOfAdminApprovalMode` 2 is Administrator
/// protection, which asks for Windows Hello.
pub fn consent_policy_allows(behavior_admin: Option<u32>, admin_approval_mode: Option<u32>) -> bool {
    matches!(behavior_admin.unwrap_or(5), 2 | 4 | 5) && admin_approval_mode.unwrap_or(1) != 2
}

/// What's on the secure desktop, from the image paths of the processes that
/// own its visible windows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PromptKind {
    /// Exactly one `consent.exe`, and no lock or Ctrl+Alt+Del screen: a UAC prompt, by its process ID.
    Consent(u32),
    /// Anything else: nothing to control.
    Other,
}

/// Classifies the secure desktop from `(pid, image path)` pairs.
/// An owner whose image couldn't be read (`None`) makes it `Other`: the
/// rule is exactly one consent.exe and nothing unknown beside it.
pub fn classify_prompt(owners: &[(u32, Option<PathBuf>)], system32: &Path) -> PromptKind {
    let is = |path: &Path, name: &str| {
        path.parent().is_some_and(|dir| dir.as_os_str().eq_ignore_ascii_case(system32.as_os_str()))
            && path.file_name().is_some_and(|f| f.eq_ignore_ascii_case(name))
    };
    if owners.iter().any(|(_, path)| path.as_deref().is_none_or(|path| is(path, "LogonUI.exe"))) {
        return PromptKind::Other;
    }
    let mut consent: Vec<u32> = owners
        .iter()
        .filter(|(_, path)| path.as_deref().is_some_and(|path| is(path, "consent.exe")))
        .map(|(pid, _)| *pid)
        .collect();
    consent.sort_unstable();
    consent.dedup();
    match consent.as_slice() {
        [pid] => PromptKind::Consent(*pid),
        _ => PromptKind::Other,
    }
}

/// Whether the helper may keep going: the session is still unlocked and the
/// secure desktop still shows the same single `consent.exe` (no lock or
/// Ctrl+Alt+Del screen, which live on the same desktop).
pub fn prompt_still_qualifies(unlocked: bool, now: PromptKind, consent_pid: u32) -> bool {
    unlocked && now == PromptKind::Consent(consent_pid)
}

/// Whether `name` is a pipe name the setup step may serve: `NectarLink.SdEnroll.` and 32 hex digits.
pub fn is_enroll_pipe_name(name: &str) -> bool {
    name.strip_prefix("NectarLink.SdEnroll.")
        .is_some_and(|rest| rest.len() == 32 && rest.bytes().all(|b| b.is_ascii_hexdigit()))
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

/// Task Scheduler XML for [`TASK`]: runs as SYSTEM, and only interactive
/// (signed-in) users may start it. A start does nothing without an enrolled
/// phone, a consent prompt and the phone's keys.
pub fn task_xml(exe: &Path) -> String {
    let escaped = xml_escape(&exe.to_string_lossy());
    format!(
        concat!(
            "<?xml version=\"1.0\" encoding=\"UTF-16\"?>\r\n",
            "<Task version=\"1.2\" xmlns=\"http://schemas.microsoft.com/windows/2004/02/mit/task\">\r\n",
            "  <RegistrationInfo>\r\n",
            "    <Description>Lets an enrolled phone answer Windows admin prompts.</Description>\r\n",
            "    <SecurityDescriptor>D:(A;;FA;;;SY)(A;;FA;;;BA)(A;;GRGX;;;IU)</SecurityDescriptor>\r\n",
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
            "    <ExecutionTimeLimit>PT1M</ExecutionTimeLimit>\r\n",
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

/// Wait before the next task start after `failures` starts in a row whose
/// helper never answered: 3 s, then 5 s doubling up to a minute.
pub fn start_backoff(failures: u32) -> Duration {
    if failures == 0 {
        return Duration::from_secs(3);
    }
    Duration::from_secs(5).saturating_mul(1 << (failures - 1).min(4)).min(Duration::from_secs(60))
}

// ---- Registry & security ----

struct RegKey(HKEY);

impl Drop for RegKey {
    fn drop(&mut self) {
        // SAFETY: key opened by this process, closed once here.
        let _ = unsafe { RegCloseKey(self.0) };
    }
}

pub(super) struct Descriptor(PSECURITY_DESCRIPTOR);

impl Descriptor {
    pub(super) fn from_sddl(sddl: &str) -> Result<Self, String> {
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

    pub(super) fn attributes(&self) -> SECURITY_ATTRIBUTES {
        SECURITY_ATTRIBUTES {
            nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: self.0.0,
            bInheritHandle: false.into(),
        }
    }
}

impl Drop for Descriptor {
    fn drop(&mut self) {
        // SAFETY: allocated by ConvertStringSecurityDescriptorToSecurityDescriptorW.
        let _ = unsafe { LocalFree(Some(HLOCAL(self.0.0))) };
    }
}

fn read_owner_and_aces(
    handle: HANDLE,
    kind: windows::Win32::Security::Authorization::SE_OBJECT_TYPE,
) -> Option<(String, Vec<Ace>)> {
    let mut owner = PSID::default();
    let mut dacl: *mut ACL = std::ptr::null_mut();
    let mut sd = PSECURITY_DESCRIPTOR::default();
    // SAFETY: out pointers live across the call; `sd` freed below.
    let status = unsafe {
        GetSecurityInfo(
            handle,
            kind,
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
        let attrs = descriptor.attributes();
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
        // Re-apply owner and DACL so a key someone made earlier can't keep weaker ones.
        // SAFETY: live key opened with WRITE_DAC | WRITE_OWNER and a valid descriptor.
        let sec_status = unsafe {
            RegSetKeySecurity(key.0, OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION, descriptor.0)
        };
        if sec_status != ERROR_SUCCESS {
            return Err(format!("RegSetKeySecurity({path}): {}", sec_status.0));
        }
        Ok(key)
    }

    fn security(&self) -> Option<(String, Vec<Ace>)> {
        read_owner_and_aces(HANDLE(self.0.0), SE_REGISTRY_KEY)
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

    fn get_dword(&self, name: &str) -> Option<u32> {
        let mut value = 0u32;
        let mut size = 4u32;
        // SAFETY: a 4-byte output for a REG_DWORD.
        let status = unsafe {
            RegGetValueW(
                self.0,
                PCWSTR::null(),
                &HSTRING::from(name),
                RRF_RT_REG_DWORD,
                None,
                Some(std::ptr::from_mut(&mut value).cast()),
                Some(&mut size),
            )
        };
        (status == ERROR_SUCCESS).then_some(value)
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

    /// The enrolled phone keys: 32-byte `REG_BINARY` values named by their device ID.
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
                if name.parse::<DeviceId>().is_ok_and(|id| id.as_bytes() == &data) {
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
            // SAFETY: allowed and denied ACEs share the `Mask` + `SidStart` layout.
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
    verify_policy_key(&format!(r"{user_path}\Allowed"))
}

struct OwnedHandle(HANDLE);

// SAFETY: a kernel handle may be used and closed from any thread.
unsafe impl Send for OwnedHandle {}
// SAFETY: as above; overlapped calls from two threads each use their own OVERLAPPED.
unsafe impl Sync for OwnedHandle {}

impl Drop for OwnedHandle {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            // SAFETY: owned Win32 handle closed once.
            let _ = unsafe { CloseHandle(self.0) };
        }
    }
}

fn token_user_sid(token: HANDLE) -> Option<String> {
    let mut buf = vec![0u8; 256];
    let mut len = 0u32;
    // SAFETY: `buf` has `buf.len()` writable bytes for `TOKEN_USER`.
    unsafe {
        GetTokenInformation(token, TokenUser, Some(buf.as_mut_ptr().cast()), buf.len() as u32, &mut len)
    }
    .ok()?;
    // SAFETY: `GetTokenInformation` populated `TOKEN_USER` in `buf`, still alive.
    let user = unsafe { std::ptr::read_unaligned(buf.as_ptr().cast::<TOKEN_USER>()) };
    sid_string(user.User.Sid)
}

fn is_running_as_system() -> bool {
    let mut token = HANDLE::default();
    // SAFETY: pseudo handle; token closed by OwnedHandle.
    if unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) }.is_err() {
        return false;
    }
    let token = OwnedHandle(token);
    let mut buf = vec![0u8; 256];
    let mut len = 0u32;
    // SAFETY: `buf` holds `TOKEN_USER`.
    if unsafe {
        GetTokenInformation(token.0, TokenUser, Some(buf.as_mut_ptr().cast()), buf.len() as u32, &mut len)
    }
    .is_err()
    {
        return false;
    }
    // SAFETY: `TOKEN_USER` points into `buf`, still alive.
    let user = unsafe { std::ptr::read_unaligned(buf.as_ptr().cast::<TOKEN_USER>()) };
    // SAFETY: valid SID from the token.
    unsafe { IsWellKnownSid(user.User.Sid, WinLocalSystemSid) }.as_bool()
}

/// The session's user token (SYSTEM only).
fn session_user_token(session_id: u32) -> Option<OwnedHandle> {
    let mut token = HANDLE::default();
    // SAFETY: returns an owned token handle when running as SYSTEM.
    unsafe { WTSQueryUserToken(session_id, &mut token) }.ok()?;
    Some(OwnedHandle(token))
}

/// Whether a user token is an admin-approval account's filtered token, the
/// kind Windows shows a consent prompt for.
fn is_admin_approval_token(token: HANDLE) -> bool {
    let mut kind = TOKEN_ELEVATION_TYPE(0);
    let mut len = 0u32;
    // SAFETY: a TOKEN_ELEVATION_TYPE-sized output.
    unsafe {
        GetTokenInformation(
            token,
            TokenElevationType,
            Some(std::ptr::from_mut(&mut kind).cast()),
            std::mem::size_of::<TOKEN_ELEVATION_TYPE>() as u32,
            &mut len,
        )
    }
    .is_ok()
        && kind == TokenElevationTypeLimited
}

fn current_session_id() -> Option<u32> {
    let mut id = 0u32;
    // SAFETY: valid PID and writable output pointer.
    unsafe { ProcessIdToSessionId(GetCurrentProcessId(), &mut id) }.ok()?;
    (id != 0).then_some(id)
}

fn process_user_sid(pid: u32) -> Option<String> {
    // SAFETY: a query-only handle to a live process, closed by OwnedHandle.
    let process = OwnedHandle(unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }.ok()?);
    let mut token = HANDLE::default();
    // SAFETY: query-only token of that process, closed by OwnedHandle.
    unsafe { OpenProcessToken(process.0, TOKEN_QUERY, &mut token) }.ok()?;
    token_user_sid(OwnedHandle(token).0)
}

fn session_unlocked(session_id: u32) -> bool {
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
        return false;
    }
    let unlocked = if (len as usize) >= std::mem::size_of::<WTSINFOEXW>() && !info.is_null() {
        // SAFETY: Windows filled `info` with a `WTSINFOEXW`.
        let ex = unsafe { std::ptr::read_unaligned(info.0.cast::<WTSINFOEXW>()) };
        // SAFETY: `Level == 1` means `WTSInfoExLevel1` is the valid member.
        ex.Level == 1 && unsafe { ex.Data.WTSInfoExLevel1.SessionFlags } == SESSION_UNLOCKED
    } else {
        false
    };
    // SAFETY: allocated by WTSQuerySessionInformationW.
    unsafe { WTSFreeMemory(info.0.cast()) };
    unlocked
}

fn system32() -> Option<PathBuf> {
    admin_folder::windows_dir().map(|w| w.join("System32"))
}

fn schtasks_path() -> Result<PathBuf, String> {
    system32().map(|s| s.join("schtasks.exe")).ok_or_else(|| "Windows directory unknown".to_owned())
}

fn pipe_name(session_id: u32) -> String {
    format!(r"\\.\pipe\NectarLink.SecureDesktop.{session_id}")
}

// ---- Named pipe links ----

fn new_event() -> Option<OwnedHandle> {
    // SAFETY: an anonymous manual-reset event, closed by OwnedHandle.
    unsafe { CreateEventW(None, true, false, PCWSTR::null()) }.ok().map(OwnedHandle)
}

/// Overlapped `ConnectNamedPipe`, given up at `deadline` or once `keep_going` says so.
fn connect_pipe(pipe: HANDLE, deadline: Instant, keep_going: impl Fn() -> bool) -> bool {
    let Some(event) = new_event() else { return false };
    let mut ov = OVERLAPPED { hEvent: event.0, ..Default::default() };
    // SAFETY: `pipe` is overlapped and `ov` lives until the I/O finishes or is cancelled.
    match unsafe { ConnectNamedPipe(pipe, Some(&mut ov)) } {
        Ok(()) => return true,
        Err(e) if e.code() == ERROR_PIPE_CONNECTED.to_hresult() => return true,
        Err(e) if e.code() == ERROR_IO_PENDING.to_hresult() => {}
        Err(_) => return false,
    }
    loop {
        if Instant::now() >= deadline || !keep_going() {
            // SAFETY: cancels our pending connect before `ov` drops, and waits for it.
            unsafe {
                let _ = CancelIo(pipe);
                let mut transferred = 0u32;
                let _ = GetOverlappedResult(pipe, &ov, &mut transferred, true);
            }
            return false;
        }
        // SAFETY: valid event handle.
        if unsafe { WaitForSingleObject(event.0, 100) } == WAIT_OBJECT_0 {
            let mut transferred = 0u32;
            // SAFETY: the operation signalled completion.
            return unsafe { GetOverlappedResult(pipe, &ov, &mut transferred, false) }.is_ok();
        }
    }
}

enum Read {
    Data(usize),
    Timeout,
    Closed,
}

fn read_some(pipe: HANDLE, buf: &mut [u8], wait: Duration) -> Read {
    let Some(event) = new_event() else { return Read::Closed };
    let mut ov = OVERLAPPED { hEvent: event.0, ..Default::default() };
    // SAFETY: `buf` and `ov` stay alive until completion or cancellation below.
    match unsafe { ReadFile(pipe, Some(buf), None, Some(&mut ov)) } {
        Ok(()) => {}
        Err(e) if e.code() == ERROR_IO_PENDING.to_hresult() => {
            let ms = u32::try_from(wait.as_millis()).unwrap_or(1000);
            // SAFETY: valid event handle.
            if unsafe { WaitForSingleObject(event.0, ms) } != WAIT_OBJECT_0 {
                // SAFETY: cancel our read and wait for it, so `ov`/`buf` aren't used after.
                unsafe {
                    let _ = CancelIo(pipe);
                }
                let mut read = 0u32;
                // SAFETY: waits for the cancelled (or just-finished) read.
                return match unsafe { GetOverlappedResult(pipe, &ov, &mut read, true) } {
                    Ok(()) if read > 0 => Read::Data(read as usize),
                    _ => Read::Timeout,
                };
            }
        }
        Err(_) => return Read::Closed,
    }
    let mut read = 0u32;
    // SAFETY: the read completed.
    match unsafe { GetOverlappedResult(pipe, &ov, &mut read, false) } {
        Ok(()) if read > 0 => Read::Data(read as usize),
        _ => Read::Closed,
    }
}

/// Writes all of `data`, giving up if `stop` is set.
fn write_all(pipe: HANDLE, mut data: &[u8], stop: &AtomicBool) -> bool {
    let Some(event) = new_event() else { return false };
    while !data.is_empty() {
        let mut ov = OVERLAPPED { hEvent: event.0, ..Default::default() };
        // SAFETY: `data` and `ov` stay alive until completion or cancellation.
        let pending = match unsafe { WriteFile(pipe, Some(data), None, Some(&mut ov)) } {
            Ok(()) => false,
            Err(e) if e.code() == ERROR_IO_PENDING.to_hresult() => true,
            Err(_) => return false,
        };
        if pending {
            loop {
                // SAFETY: valid event handle.
                if unsafe { WaitForSingleObject(event.0, 250) } == WAIT_OBJECT_0 {
                    break;
                }
                if stop.load(Ordering::Acquire) {
                    // SAFETY: cancel and wait, so `ov`/`data` aren't used after.
                    unsafe {
                        let _ = CancelIo(pipe);
                        let mut ignored = 0u32;
                        let _ = GetOverlappedResult(pipe, &ov, &mut ignored, true);
                    }
                    return false;
                }
            }
        }
        let mut written = 0u32;
        // SAFETY: the write completed.
        if unsafe { GetOverlappedResult(pipe, &ov, &mut written, false) }.is_err() || written == 0 {
            return false;
        }
        data = &data[written as usize..];
    }
    true
}

fn frame_envelope(env: &Envelope) -> Option<Vec<u8>> {
    let body = env.to_cbor();
    if body.is_empty() || body.len() > MAX_FRAME_LEN {
        return None;
    }
    let mut frame = Vec::with_capacity(4 + body.len());
    frame.extend_from_slice(&(body.len() as u32).to_be_bytes());
    frame.extend_from_slice(&body);
    Some(frame)
}

/// Takes whole envelopes off the front of `buf`; `Err` on a bad frame.
fn take_envelopes(buf: &mut Vec<u8>) -> Result<Vec<Envelope>, ()> {
    let mut out = Vec::new();
    loop {
        if buf.len() < 4 {
            return Ok(out);
        }
        let len = u32::from_be_bytes([buf[0], buf[1], buf[2], buf[3]]) as usize;
        if len == 0 || len > MAX_FRAME_LEN {
            return Err(());
        }
        if buf.len() < 4 + len {
            return Ok(out);
        }
        let env = Envelope::from_cbor(&buf[4..4 + len]).map_err(|_| ())?;
        buf.drain(..4 + len);
        out.push(env);
    }
}

/// A connected pipe with its reads and writes on threads of their own, so
/// whoever holds it never blocks on the other end.
struct PipeLink {
    pipe: Arc<OwnedHandle>,
    depth: usize,
    out: Option<SyncSender<Vec<u8>>>,
    incoming: Receiver<Envelope>,
    closed: Arc<AtomicBool>,
    queued: Arc<AtomicUsize>,
    last_progress: Arc<Mutex<Instant>>,
    threads: Vec<std::thread::JoinHandle<()>>,
}

impl PipeLink {
    fn start(pipe: OwnedHandle, out_depth: usize) -> Option<Self> {
        let pipe = Arc::new(pipe);
        let closed = Arc::new(AtomicBool::new(false));
        let queued = Arc::new(AtomicUsize::new(0));
        let last_progress = Arc::new(Mutex::new(Instant::now()));
        let (out_tx, out_rx) = mpsc::sync_channel::<Vec<u8>>(out_depth);
        let (in_tx, in_rx) = mpsc::sync_channel::<Envelope>(64);

        let reader = {
            let (pipe, closed) = (Arc::clone(&pipe), Arc::clone(&closed));
            std::thread::Builder::new()
                .name("sd-pipe-read".into())
                .spawn(move || {
                    let mut buf = Vec::new();
                    let mut chunk = vec![0u8; 64 * 1024];
                    while !closed.load(Ordering::Acquire) {
                        match read_some(pipe.0, &mut chunk, Duration::from_millis(250)) {
                            Read::Data(n) => {
                                buf.extend_from_slice(&chunk[..n]);
                                if buf.len() > MAX_FRAME_LEN + 4 + chunk.len() {
                                    break;
                                }
                                let Ok(envs) = take_envelopes(&mut buf) else { break };
                                if envs.into_iter().any(|env| in_tx.send(env).is_err()) {
                                    break;
                                }
                            }
                            Read::Timeout => {}
                            Read::Closed => break,
                        }
                    }
                    closed.store(true, Ordering::Release);
                })
                .ok()?
        };
        let writer = {
            let (pipe, closed, queued, progress) =
                (Arc::clone(&pipe), Arc::clone(&closed), Arc::clone(&queued), Arc::clone(&last_progress));
            std::thread::Builder::new()
                .name("sd-pipe-write".into())
                .spawn(move || {
                    for frame in out_rx {
                        if !write_all(pipe.0, &frame, &closed) {
                            break;
                        }
                        queued.fetch_sub(1, Ordering::AcqRel);
                        *progress.lock().unwrap_or_else(|e| e.into_inner()) = Instant::now();
                    }
                    closed.store(true, Ordering::Release);
                })
                .ok()?
        };
        Some(Self {
            pipe,
            depth: out_depth,
            out: Some(out_tx),
            incoming: in_rx,
            closed,
            queued,
            last_progress,
            threads: vec![reader, writer],
        })
    }

    fn is_closed(&self) -> bool {
        self.closed.load(Ordering::Acquire)
    }

    /// Whether one more record fits. Check before sealing one, so a full
    /// queue never costs a sequence number (a skipped number ends the session
    /// on the phone).
    fn has_room(&self) -> bool {
        self.queued.load(Ordering::Acquire) < self.depth
    }

    fn mark_queued(&self) {
        if self.queued.fetch_add(1, Ordering::AcqRel) == 0 {
            *self.last_progress.lock().unwrap_or_else(|e| e.into_inner()) = Instant::now();
        }
    }

    /// Queues `env` if there's room; never blocks.
    fn try_send(&self, env: &Envelope) -> bool {
        let (Some(out), Some(frame)) = (self.out.as_ref(), frame_envelope(env)) else { return false };
        self.mark_queued();
        match out.try_send(frame) {
            Ok(()) => true,
            Err(TrySendError::Full(_) | TrySendError::Disconnected(_)) => {
                self.queued.fetch_sub(1, Ordering::AcqRel);
                false
            }
        }
    }

    /// Queues `env`, waiting for room.
    fn send(&self, env: &Envelope) -> bool {
        let (Some(out), Some(frame)) = (self.out.as_ref(), frame_envelope(env)) else { return false };
        self.mark_queued();
        if out.send(frame).is_err() {
            self.queued.fetch_sub(1, Ordering::AcqRel);
            return false;
        }
        true
    }

    /// Whether something waits to be written and the other end hasn't read for `limit`.
    fn stalled(&self, limit: Duration) -> bool {
        self.queued.load(Ordering::Acquire) > 0
            && self.last_progress.lock().unwrap_or_else(|e| e.into_inner()).elapsed() > limit
    }

    /// Waits up to `limit` for everything queued to be written.
    fn flush(&self, limit: Duration) {
        let deadline = Instant::now() + limit;
        while self.queued.load(Ordering::Acquire) > 0 && !self.is_closed() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}

impl Drop for PipeLink {
    fn drop(&mut self) {
        self.closed.store(true, Ordering::Release);
        self.out = None;
        // SAFETY: cancels every pending read and write on our handle, from any thread.
        let _ = unsafe { CancelIoEx(self.pipe.0, None) };
        for thread in self.threads.drain(..) {
            let _ = thread.join();
        }
    }
}

/// Creates a single-instance, local-only, overlapped server pipe with `sddl`.
fn create_server_pipe(name: &str, sddl: &str) -> Option<OwnedHandle> {
    let sd = Descriptor::from_sddl(sddl).ok()?;
    let attrs = sd.attributes();
    // SAFETY: `attrs` and the name outlive the call; the handle is owned by OwnedHandle.
    let pipe = unsafe {
        CreateNamedPipeW(
            &HSTRING::from(name),
            PIPE_ACCESS_DUPLEX | FILE_FLAG_FIRST_PIPE_INSTANCE | FILE_FLAG_OVERLAPPED,
            PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
            1,
            64 * 1024,
            64 * 1024,
            0,
            Some(&attrs),
        )
    };
    (!pipe.is_invalid()).then_some(OwnedHandle(pipe))
}

/// Opens the client end of `name` (identification-only, overlapped).
fn open_client_pipe(name: &str) -> Option<OwnedHandle> {
    // SAFETY: opening a pipe by name; the handle is owned by OwnedHandle.
    unsafe {
        CreateFileW(
            &HSTRING::from(name),
            GENERIC_READ.0 | GENERIC_WRITE.0,
            FILE_SHARE_NONE,
            None,
            OPEN_EXISTING,
            FILE_ATTRIBUTE_NORMAL | FILE_FLAG_OVERLAPPED | SECURITY_SQOS_PRESENT | SECURITY_IDENTIFICATION,
            None,
        )
    }
    .ok()
    .map(OwnedHandle)
}

/// Whether a connected server pipe's client is in `session` and runs as `sid`.
fn pipe_client_is(pipe: HANDLE, session: u32, sid: &str) -> bool {
    let mut client_session = 0u32;
    let mut client_pid = 0u32;
    // SAFETY: connected server pipe handle and plain outputs.
    let ok = unsafe {
        GetNamedPipeClientSessionId(pipe, &mut client_session).is_ok()
            && GetNamedPipeClientProcessId(pipe, &mut client_pid).is_ok()
    };
    ok && client_session == session && process_user_sid(client_pid).as_deref() == Some(sid)
}

/// Whether a client pipe's server is in `session` and the pipe is owned by one of `owners`.
fn pipe_server_is(pipe: HANDLE, session: u32, owners: &[&str]) -> bool {
    let mut server_session = 0u32;
    // SAFETY: connected client pipe handle and a plain output.
    let in_session = unsafe { GetNamedPipeServerSessionId(pipe, &mut server_session) }.is_ok()
        && server_session == session;
    in_session
        && read_owner_and_aces(pipe, SE_KERNEL_OBJECT)
            .is_some_and(|(owner, _)| owners.contains(&owner.as_str()))
}

// ---- User-mode queries & the toggle ----

/// Whether this executable is in an administrator-only folder, safe for SYSTEM to run.
pub fn installed_in_protected_folder() -> bool {
    std::env::current_exe().ok().is_some_and(|exe| exe_is_admin_only(&exe))
}

/// Whether `device` is enrolled for the signed-in account (read from the
/// admin-only HKLM policy).
pub fn is_device_allowed(device: &DeviceId) -> bool {
    let Some(sid) = current_user_sid() else { return false };
    let Some(root) = verify_policy_key(ROOT_KEY) else { return false };
    if root.get_binary(VALUE_HOST_PUBKEY, 32).is_none() {
        return false;
    }
    let Some(allowed) = verify_policy_tree(&sid) else { return false };
    allowed.get_binary(&device.to_string(), 32).is_some_and(|bytes| bytes.as_slice() == device.as_bytes())
}

/// Turns phone control of admin prompts on for `device`: Windows asks for
/// administrator approval, the setup step shows a code on its private
/// desktop, the phone asks for it, and this relays the code-based exchange
/// between the two. Blocking: call from a worker thread.
pub fn enroll_device(device: DeviceId, node: Node, rt: tokio::runtime::Handle) -> Result<(), ToggleError> {
    if !installed_in_protected_folder() {
        return Err(ToggleError::NotProtectedFolder);
    }
    if node.session_epoch(&device).is_none() || !node.peer_offers(device, INPUT_SECURE_DESKTOP) {
        return Err(ToggleError::PhoneUnavailable);
    }
    let exe = std::env::current_exe().map_err(|e| ToggleError::Failed(e.to_string()))?;
    let mut rnd = [0u8; 16];
    if !super::secure_random(&mut rnd) {
        return Err(ToggleError::Failed("no secure random source".into()));
    }
    let name = format!("NectarLink.SdEnroll.{}", rnd.iter().map(|b| format!("{b:02x}")).collect::<String>());
    let Some(session) = current_session_id() else { return Err(ToggleError::Failed("no session".into())) };
    // One enrollment per phone at a time.
    let Some(from_phone) = relay::begin_enroll(device) else { return Err(ToggleError::PhoneUnavailable) };
    let result = (|| {
        let proc = elevated::start(&exe, &format!("{ENROLL_ARG} {device} {name}")).map_err(|e| match e {
            elevated::Error::Declined => ToggleError::Declined,
            elevated::Error::Other(msg) => ToggleError::Failed(msg),
        })?;
        let deadline = Instant::now() + ENROLL_CONNECT_TIMEOUT;
        let path = format!(r"\\.\pipe\{name}");
        let pipe = loop {
            if let Some(code) = proc.exit_code() {
                return toggle_result(Some(code));
            }
            if let Some(pipe) = open_client_pipe(&path) {
                break pipe;
            }
            if Instant::now() >= deadline {
                return Err(ToggleError::Failed("setup step didn't open its pipe".into()));
            }
            std::thread::sleep(Duration::from_millis(100));
        };
        // The setup step runs as an administrator: its pipe is owned by Administrators.
        if !pipe_server_is(pipe.0, session, &[ADMINS_SID, SYSTEM_SID]) {
            return Err(ToggleError::Failed("setup pipe isn't the setup step's".into()));
        }
        let link = PipeLink::start(pipe, 16).ok_or_else(|| ToggleError::Failed("pipe threads".into()))?;
        let deadline = Instant::now() + ENROLL_TOTAL_TIMEOUT;
        loop {
            if let Some(code) = proc.exit_code() {
                return toggle_result(Some(code));
            }
            if Instant::now() >= deadline {
                // Close our end first: the setup step sees it, drops its screen
                // (the user's desktop comes back) and exits.
                drop(link);
                return toggle_result(proc.wait(Duration::from_secs(10)));
            }
            while let Ok(env) = from_phone.try_recv() {
                let _ = link.send(&env);
            }
            match link.incoming.recv_timeout(Duration::from_millis(50)) {
                Ok(env) => {
                    let node = node.clone();
                    let _ = rt.block_on(async move { node.relay_secure_desktop(device, env).await });
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => {
                    return toggle_result(proc.wait(Duration::from_secs(10)));
                }
            }
        }
    })();
    relay::end_enroll(device);
    if result.is_ok() {
        relay::forget_not_allowed(&device);
    }
    result
}

/// The phones enrolled for the signed-in account (read from the admin-only
/// HKLM policy), including ones no longer paired.
pub fn allowed_devices() -> Vec<DeviceId> {
    let Some(sid) = current_user_sid() else { return Vec::new() };
    verify_policy_tree(&sid)
        .map(|allowed| allowed.allowed_phone_keys().into_iter().map(DeviceId).collect())
        .unwrap_or_default()
}

/// Turns phone control of admin prompts off for `devices` (Windows asks for
/// administrator approval once). Blocking: call from a worker thread.
pub fn disable_devices(devices: &[DeviceId]) -> Result<(), ToggleError> {
    if devices.is_empty() {
        return Ok(());
    }
    let exe = std::env::current_exe().map_err(|e| ToggleError::Failed(e.to_string()))?;
    let list = devices.iter().map(ToString::to_string).collect::<Vec<_>>().join(",");
    let proc = elevated::start(&exe, &format!("{DISABLE_ARG} {list}")).map_err(|e| match e {
        elevated::Error::Declined => ToggleError::Declined,
        elevated::Error::Other(msg) => ToggleError::Failed(msg),
    })?;
    for device in devices {
        relay::on_peer_gone(device);
    }
    toggle_result(proc.wait(Duration::from_secs(60)))
}

/// What `--secure-desktop-disable` was given: every phone, or a list.
#[derive(Debug, PartialEq, Eq)]
pub enum DisableTarget {
    All,
    Devices(Vec<DeviceId>),
}

/// Parses `all` or comma-separated device IDs; `None` if any part is wrong.
pub fn parse_disable_target(arg: &str) -> Option<DisableTarget> {
    if arg == "all" {
        return Some(DisableTarget::All);
    }
    let devices = arg.split(',').map(|part| part.parse::<DeviceId>().ok()).collect::<Option<Vec<_>>>()?;
    (!devices.is_empty() && devices.len() <= 64).then_some(DisableTarget::Devices(devices))
}

// ---- Elevated steps ----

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
    let mut utf16 = vec![0xFF, 0xFE]; // UTF-16LE BOM
    for unit in task_xml(exe).encode_utf16() {
        utf16.extend_from_slice(&unit.to_le_bytes());
    }
    if let Err(e) = std::fs::write(&xml_path, &utf16) {
        let _ = std::fs::remove_dir_all(&dir);
        return Err(format!("write task xml: {e}"));
    }
    let status = std::process::Command::new(schtasks_path()?)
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

/// Elevated entry point for `--secure-desktop-enroll <device_id> <pipe_name>`.
pub fn run_enroll(device_str: &str, pipe: &str) -> i32 {
    match run_enroll_inner(device_str, pipe) {
        Ok(()) => exit::OK,
        Err((code, reason)) => {
            tracing::warn!(code, reason, "secure-desktop enrollment stopped");
            code
        }
    }
}

type StepResult = Result<(), (i32, String)>;

fn fail(code: i32, reason: impl Into<String>) -> (i32, String) {
    (code, reason.into())
}

fn own_token_is_admin_approval_full() -> bool {
    let mut token = HANDLE::default();
    // SAFETY: our own token, query only, closed by OwnedHandle.
    if unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) }.is_err() {
        return false;
    }
    let token = OwnedHandle(token);
    let mut kind = TOKEN_ELEVATION_TYPE(0);
    let mut len = 0u32;
    // SAFETY: a TOKEN_ELEVATION_TYPE-sized output.
    unsafe {
        GetTokenInformation(
            token.0,
            TokenElevationType,
            Some(std::ptr::from_mut(&mut kind).cast()),
            std::mem::size_of::<TOKEN_ELEVATION_TYPE>() as u32,
            &mut len,
        )
    }
    .is_ok()
        && kind == TokenElevationTypeFull
}

fn uac_policy() -> (Option<u32>, Option<u32>) {
    let policy = RegKey::open(HKEY_LOCAL_MACHINE, UAC_POLICY_KEY, KEY_READ.0);
    (
        policy.as_ref().and_then(|k| k.get_dword("ConsentPromptBehaviorAdmin")),
        policy.as_ref().and_then(|k| k.get_dword("TypeOfAdminApprovalMode")),
    )
}

/// The host key, and its seed when it's new and still has to be stored.
type HostKeyAndNewSeed = (HostKeyPair, Option<[u8; 32]>);

/// The host key: the stored one when its key is intact, else a fresh one
/// that's only written once a phone has proved itself.
fn load_or_new_host_key() -> Result<HostKeyAndNewSeed, (i32, String)> {
    if let Some(secret) = verify_secret_key()
        && let Some(existing) = secret.get_binary(VALUE_HOST_SEED, 32)
    {
        let mut seed: [u8; 32] =
            existing.try_into().map_err(|_| fail(exit::KEY_FAILURE, "corrupt host seed"))?;
        let host = HostKeyPair::from_seed(&seed);
        nectarlink_core::secure_desktop::wipe_bytes(&mut seed);
        return Ok((host, None));
    }
    let seed = generate_host_seed().map_err(|e| fail(exit::KEY_FAILURE, e.to_string()))?;
    Ok((HostKeyPair::from_seed(&seed), Some(seed)))
}

/// Offers one `sd.enroll.phone` to the waiting enrollment. `Some` once it
/// takes a share; otherwise the enrollment stays waiting for the next one.
fn take_share(
    waiting: &mut Option<EnrollHost>,
    env: &Envelope,
    device: &DeviceId,
) -> Option<EnrollWithShare> {
    // Parse before taking the enrollment out, so a body that doesn't parse
    // leaves it waiting instead of dropping it (and with it, the code).
    let Ok(msg) = env.body::<SdEnrollPhone>() else { return None };
    let enroll = waiting.take()?;
    match enroll.accept_share(&msg, device.as_bytes()) {
        Ok(taken) => Some(taken),
        Err((back, reason)) => {
            tracing::debug!(%reason, "ignoring an enrollment share");
            *waiting = Some(back);
            None
        }
    }
}

/// What ended one code's turn.
enum CodeTurn {
    /// The phone confirmed: this key may be enrolled.
    Enrolled([u8; 32]),
    /// The phone's code didn't match; show a fresh one.
    Mismatch,
}

fn run_enroll_inner(device_str: &str, pipe_name_arg: &str) -> StepResult {
    if !elevated::is_elevated() {
        return Err(fail(exit::BAD_ARGUMENTS, "not elevated"));
    }
    let device: DeviceId = device_str.parse().map_err(|_| fail(exit::BAD_ARGUMENTS, "bad device ID"))?;
    if !is_enroll_pipe_name(pipe_name_arg) {
        return Err(fail(exit::BAD_ARGUMENTS, "bad pipe name"));
    }
    let exe = std::env::current_exe().map_err(|e| fail(exit::BAD_ARGUMENTS, e.to_string()))?;
    if !exe_is_admin_only(&exe) {
        return Err(fail(exit::NOT_PROTECTED_FOLDER, "executable isn't in an administrator-only folder"));
    }
    // Only an account that gets Yes/No prompts can use this: an elevated
    // admin-approval token (linked to a filtered one) and a consent policy.
    let (behavior, approval_mode) = uac_policy();
    if !own_token_is_admin_approval_full() || !consent_policy_allows(behavior, approval_mode) {
        return Err(fail(exit::NEEDS_ADMIN_ACCOUNT, "this account doesn't get consent prompts"));
    }
    // The helper refuses a tree whose parent key non-admins can change; don't
    // show a code for an allowlist it would never read.
    if RegKey::open(HKEY_LOCAL_MACHINE, PARENT_KEY, KEY_READ.0).is_some()
        && verify_policy_key(PARENT_KEY).is_none()
    {
        return Err(fail(
            exit::KEY_FAILURE,
            "HKLM\\Software\\Nectarlink can be changed by non-administrators",
        ));
    }
    // The allowlist is this account's: the elevated account, which must be the
    // one signed in (the desktop app connecting below runs as it).
    let sid =
        current_user_sid().filter(|s| is_sid(s)).ok_or_else(|| fail(exit::NEEDS_ADMIN_ACCOUNT, "no SID"))?;
    let session = current_session_id().ok_or_else(|| fail(exit::LINK_FAILURE, "no session"))?;

    // Medium-integrity label so the desktop app can write to it; only this account may connect.
    let sddl = format!("O:BAD:P(A;;GA;;;SY)(A;;GA;;;BA)(A;;GRGW;;;{sid})S:(ML;;NW;;;ME)");
    let pipe = create_server_pipe(&format!(r"\\.\pipe\{pipe_name_arg}"), &sddl)
        .ok_or_else(|| fail(exit::LINK_FAILURE, "couldn't create the pipe"))?;
    if !connect_pipe(pipe.0, Instant::now() + ENROLL_CONNECT_TIMEOUT, || true) {
        return Err(fail(exit::LINK_FAILURE, "the desktop app didn't connect"));
    }
    if !pipe_client_is(pipe.0, session, &sid) {
        return Err(fail(exit::NEEDS_ADMIN_ACCOUNT, "the approving account isn't the signed-in one"));
    }
    let link = PipeLink::start(pipe, 16).ok_or_else(|| fail(exit::LINK_FAILURE, "pipe threads"))?;
    let (host, new_seed) = load_or_new_host_key()?;

    let mut screen: Option<(CodeScreen, Receiver<ScreenEvent>)> = None;
    let mut enrolled = None;
    let mut last_session = None;
    for _ in 0..ENROLL_MAX_CODES {
        let (enroll, start) = EnrollHost::begin(&host).map_err(|e| fail(exit::KEY_FAILURE, e.to_string()))?;
        last_session = Some(start.session);
        match &screen {
            None => screen = Some(CodeScreen::open(enroll.code())),
            Some((open, _)) => open.show_new_code(enroll.code()),
        }
        let Some((_, events)) = screen.as_ref() else { unreachable!("opened above") };
        match one_code(&link, events, &host, enroll, &start, &device)? {
            CodeTurn::Enrolled(key) => {
                enrolled = Some(key);
                break;
            }
            CodeTurn::Mismatch => {}
        }
    }
    // Back to the user's desktop before anything else.
    drop(screen);
    let Some(phone_key) = enrolled else {
        // The phone waits for a next code after each mismatch: tell it there's
        // none, so it shows that the code didn't match instead of waiting.
        if let Some(session) = last_session
            && let Ok(env) = Envelope::new(
                types::SD_ENROLL_END,
                &SdEnrollEnd { session, reason: proto::REASON_CODE_MISMATCH.into() },
            )
        {
            let _ = link.send(&env);
            link.flush(Duration::from_secs(1));
        }
        return Err(fail(exit::CODE_MISMATCH, "codes didn't match"));
    };
    if phone_key != *device.as_bytes() {
        return Err(fail(exit::PHONE_UNAVAILABLE, "a different phone answered"));
    }

    // Only now, with the phone's proof, does anything reach HKLM.
    let root = RegKey::create_or_harden(HKEY_LOCAL_MACHINE, ROOT_KEY, POLICY_SDDL)
        .map_err(|e| fail(exit::KEY_FAILURE, e))?;
    if let Some(mut seed) = new_seed {
        let secret = RegKey::create_or_harden(HKEY_LOCAL_MACHINE, SECRET_KEY, SECRET_SDDL)
            .map_err(|e| fail(exit::KEY_FAILURE, e))?;
        let written = secret.set_binary(VALUE_HOST_SEED, &seed);
        nectarlink_core::secure_desktop::wipe_bytes(&mut seed);
        written.map_err(|e| fail(exit::KEY_FAILURE, e))?;
    }
    root.set_binary(VALUE_HOST_PUBKEY, &host.public_bytes()).map_err(|e| fail(exit::KEY_FAILURE, e))?;
    let _users = RegKey::create_or_harden(HKEY_LOCAL_MACHINE, USERS_KEY, POLICY_SDDL)
        .map_err(|e| fail(exit::KEY_FAILURE, e))?;
    let user_path = format!(r"{USERS_KEY}\{sid}");
    let _user = RegKey::create_or_harden(HKEY_LOCAL_MACHINE, &user_path, POLICY_SDDL)
        .map_err(|e| fail(exit::KEY_FAILURE, e))?;
    let allowed = RegKey::create_or_harden(HKEY_LOCAL_MACHINE, &format!(r"{user_path}\Allowed"), POLICY_SDDL)
        .map_err(|e| fail(exit::KEY_FAILURE, e))?;
    allowed.set_binary(&device.to_string(), device.as_bytes()).map_err(|e| fail(exit::KEY_FAILURE, e))?;
    // What the broker and helper will read must pass their checks.
    if verify_policy_tree(&sid).is_none() || verify_secret_key().is_none() {
        return Err(fail(exit::KEY_FAILURE, "the written policy doesn't pass the helper's checks"));
    }
    register_scheduled_task(&exe).map_err(|e| fail(exit::TASK_FAILURE, e))?;
    Ok(())
}

/// One code's turn: send `sd.enroll.start`, take exactly one share from
/// `device`, answer it, and wait for the phone's verdict.
fn one_code(
    link: &PipeLink,
    events: &Receiver<ScreenEvent>,
    host: &HostKeyPair,
    enroll: EnrollHost,
    start: &nectarlink_core::SdEnrollStart,
    device: &DeviceId,
) -> Result<CodeTurn, (i32, String)> {
    let session_tag = start.session;
    let send_end = |reason: &str| {
        if let Ok(env) =
            Envelope::new(types::SD_ENROLL_END, &SdEnrollEnd { session: session_tag, reason: reason.into() })
        {
            let _ = link.send(&env);
            link.flush(Duration::from_secs(1));
        }
    };
    // Something the user or the screen did ends everything.
    let check_screen = || -> Result<(), (i32, String)> {
        match events.try_recv() {
            Ok(ScreenEvent::Cancelled) => {
                send_end(proto::REASON_CANCELLED);
                Err(fail(exit::CANCELLED, "cancelled on the PC"))
            }
            Ok(ScreenEvent::Interrupted) => {
                send_end(proto::REASON_INTERRUPTED);
                Err(fail(exit::INTERRUPTED, "the screen switched away from the code"))
            }
            Err(_) => Ok(()),
        }
    };
    let phone_stopped = |end: SdEnrollEnd| {
        let code =
            if end.reason == proto::REASON_CANCELLED { exit::CANCELLED } else { exit::PHONE_UNAVAILABLE };
        fail(code, format!("the phone stopped: {}", end.reason))
    };
    let start_env =
        Envelope::new(types::SD_ENROLL_START, start).map_err(|e| fail(exit::LINK_FAILURE, e.to_string()))?;
    if !link.send(&start_env) {
        return Err(fail(exit::LINK_FAILURE, "couldn't reach the desktop app"));
    }

    // The share: the first one from `device` for this session, and no other.
    let deadline = Instant::now() + ENROLL_CODE_TIMEOUT;
    let mut waiting = Some(enroll);
    let with_share = loop {
        check_screen()?;
        if Instant::now() >= deadline {
            send_end(proto::REASON_TIMEOUT);
            return Err(fail(exit::PHONE_UNAVAILABLE, "timed out"));
        }
        if link.is_closed() {
            return Err(fail(exit::LINK_FAILURE, "the desktop app went away"));
        }
        match link.incoming.recv_timeout(Duration::from_millis(50)) {
            Ok(env) if env.t == types::SD_ENROLL_PHONE => {
                if let Some(taken) = take_share(&mut waiting, &env, device) {
                    break taken;
                }
            }
            Ok(env) if env.t == types::SD_ENROLL_END => {
                if let Ok(end) = env.body::<SdEnrollEnd>()
                    && end.session == session_tag
                {
                    return Err(phone_stopped(end));
                }
            }
            _ => {}
        }
    };
    let (await_done, reply) = with_share.respond(host).map_err(|e| {
        send_end(proto::REASON_NOT_ALLOWED);
        fail(exit::PHONE_UNAVAILABLE, e.to_string())
    })?;
    let reply_env =
        Envelope::new(types::SD_ENROLL_HOST, &reply).map_err(|e| fail(exit::LINK_FAILURE, e.to_string()))?;
    if !link.send(&reply_env) {
        return Err(fail(exit::LINK_FAILURE, "couldn't reach the desktop app"));
    }
    let deadline = Instant::now() + ENROLL_DONE_TIMEOUT;
    let done = loop {
        check_screen()?;
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() || link.is_closed() {
            return Err(fail(exit::PHONE_UNAVAILABLE, "the phone didn't confirm"));
        }
        match link.incoming.recv_timeout(left.min(Duration::from_millis(100))) {
            Ok(env) if env.t == types::SD_ENROLL_DONE => {
                if let Ok(done) = env.body::<SdEnrollDone>()
                    && done.session == session_tag
                {
                    break done;
                }
            }
            Ok(env) if env.t == types::SD_ENROLL_END => {
                if let Ok(end) = env.body::<SdEnrollEnd>()
                    && end.session == session_tag
                {
                    if end.reason == proto::REASON_CODE_MISMATCH {
                        return Ok(CodeTurn::Mismatch);
                    }
                    return Err(phone_stopped(end));
                }
            }
            _ => {}
        }
    };
    let phone_key = await_done
        .verify(&done)
        .map_err(|_| fail(exit::CODE_MISMATCH, "the phone's confirmation didn't verify"))?;
    Ok(CodeTurn::Enrolled(phone_key))
}

/// Elevated entry point for `--secure-desktop-disable <all | id,id,...>`.
pub fn run_disable(arg: &str) -> i32 {
    match run_disable_inner(arg) {
        Ok(()) => exit::OK,
        Err((code, reason)) => {
            tracing::warn!(code, reason, "secure-desktop disable failed");
            code
        }
    }
}

fn run_disable_inner(arg: &str) -> StepResult {
    if !elevated::is_elevated() {
        return Err(fail(exit::BAD_ARGUMENTS, "not elevated"));
    }
    let target = parse_disable_target(arg).ok_or_else(|| fail(exit::BAD_ARGUMENTS, "bad device list"))?;
    let sid = current_user_sid().filter(|s| is_sid(s)).ok_or_else(|| fail(exit::BAD_ARGUMENTS, "no SID"))?;
    let path = format!(r"{USERS_KEY}\{sid}\Allowed");
    if let Some(allowed) = RegKey::open(HKEY_LOCAL_MACHINE, &path, KEY_READ.0 | KEY_SET_VALUE.0) {
        let devices = match target {
            DisableTarget::All => allowed.allowed_phone_keys().into_iter().map(DeviceId).collect(),
            DisableTarget::Devices(list) => list,
        };
        for device in devices {
            allowed.delete_value(&device.to_string()).map_err(|e| fail(exit::KEY_FAILURE, e))?;
        }
    }
    if !any_user_has_allowed_devices() {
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

/// Installer step (`--secure-desktop-repair-task`): keeps the task pointed at
/// the installed executable while a phone is enrolled, or removes it.
pub fn run_repair_task() -> i32 {
    if !elevated::is_elevated() {
        return exit::BAD_ARGUMENTS;
    }
    let Ok(exe) = std::env::current_exe() else { return exit::BAD_ARGUMENTS };
    if !exe_is_admin_only(&exe) || !any_user_has_allowed_devices() {
        delete_scheduled_task();
        return exit::OK;
    }
    match register_scheduled_task(&exe) {
        Ok(()) => exit::OK,
        Err(e) => {
            tracing::error!(error = %e, "secure-desktop repair-task failed");
            exit::TASK_FAILURE
        }
    }
}

// ---- SYSTEM broker (--secure-desktop-broker) ----

fn enable_privilege(token: HANDLE, name: PCWSTR) -> bool {
    let mut luid = LUID::default();
    // SAFETY: static privilege name and a valid LUID output.
    if unsafe { LookupPrivilegeValueW(PCWSTR::null(), name, &mut luid) }.is_err() {
        return false;
    }
    let tp = TOKEN_PRIVILEGES {
        PrivilegeCount: 1,
        Privileges: [LUID_AND_ATTRIBUTES { Luid: luid, Attributes: SE_PRIVILEGE_ENABLED }],
    };
    // SAFETY: live token and an initialized `TOKEN_PRIVILEGES`.
    unsafe { AdjustTokenPrivileges(token, false, Some(&tp), 0, None, None) }.is_ok()
}

fn spawn_helper_in_session(exe: &Path, session_id: u32) -> Result<OwnedHandle, String> {
    let mut proc_token = HANDLE::default();
    // SAFETY: pseudo handle; token closed by OwnedHandle.
    unsafe {
        OpenProcessToken(
            GetCurrentProcess(),
            TOKEN_DUPLICATE | TOKEN_QUERY | TOKEN_ADJUST_PRIVILEGES,
            &mut proc_token,
        )
    }
    .map_err(|e| format!("OpenProcessToken: {e}"))?;
    let proc_token = OwnedHandle(proc_token);
    // Setting a token's session and creating a process with it need these in
    // the caller's own token. The helper removes every privilege it gets.
    let _ = enable_privilege(proc_token.0, SE_TCB_NAME);
    let _ = enable_privilege(proc_token.0, SE_ASSIGNPRIMARYTOKEN_NAME);
    let _ = enable_privilege(proc_token.0, SE_INCREASE_QUOTA_NAME);

    let mut dup = HANDLE::default();
    // SAFETY: duplicating our SYSTEM token as a primary token; closed by OwnedHandle.
    unsafe {
        DuplicateTokenEx(proc_token.0, TOKEN_ALL_ACCESS, None, SecurityIdentification, TokenPrimary, &mut dup)
    }
    .map_err(|e| format!("DuplicateTokenEx: {e}"))?;
    let dup = OwnedHandle(dup);
    // SAFETY: setting TokenSessionId (`u32`) on our duplicated primary token.
    unsafe {
        SetTokenInformation(
            dup.0,
            TokenSessionId,
            std::ptr::from_ref(&session_id).cast(),
            std::mem::size_of::<u32>() as u32,
        )
    }
    .map_err(|e| format!("SetTokenInformation(TokenSessionId): {e}"))?;

    let mut desktop: Vec<u16> = r"winsta0\Winlogon".encode_utf16().chain(Some(0)).collect();
    let mut cmdline: Vec<u16> =
        format!("\"{}\" {HELPER_ARG}", exe.display()).encode_utf16().chain(Some(0)).collect();
    let si = STARTUPINFOW {
        cb: std::mem::size_of::<STARTUPINFOW>() as u32,
        lpDesktop: PWSTR(desktop.as_mut_ptr()),
        ..Default::default()
    };
    let mut pi = PROCESS_INFORMATION::default();
    // SAFETY: the token, desktop, command line and `si` stay alive across the call.
    unsafe {
        CreateProcessAsUserW(
            Some(dup.0),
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
    }
    .map_err(|e| format!("CreateProcessAsUserW: {e}"))?;
    drop(OwnedHandle(pi.hThread));
    Ok(OwnedHandle(pi.hProcess))
}

/// Entry point for the SYSTEM scheduled task (`--secure-desktop-broker`).
/// It always lives at least [`BROKER_MIN_LIFETIME`], so with `IgnoreNew` the
/// task itself limits how often it can run, whoever starts it.
pub fn run_broker() -> i32 {
    let started = Instant::now();
    let code = run_broker_inner();
    if let Some(left) = BROKER_MIN_LIFETIME.checked_sub(started.elapsed()) {
        std::thread::sleep(left);
    }
    code
}

fn run_broker_inner() -> i32 {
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
    let mut chosen = None;
    // SAFETY: Windows returned `count` valid entries.
    for info in unsafe { std::slice::from_raw_parts(sessions_ptr, count as usize) } {
        if info.State == WTSActive
            && info.SessionId != 0
            && let Some(token) = session_user_token(info.SessionId)
            && let Some(sid) = token_user_sid(token.0)
            && verify_policy_tree(&sid).is_some_and(|allowed| !allowed.allowed_phone_keys().is_empty())
        {
            chosen = Some(info.SessionId);
            break;
        }
    }
    // SAFETY: allocated by WTSEnumerateSessionsW.
    unsafe { WTSFreeMemory(sessions_ptr.cast()) };
    let Some(session_id) = chosen else { return 0 };
    match spawn_helper_in_session(&exe, session_id) {
        Ok(process) => {
            // Long enough to see the helper through its checks and connect;
            // after that the task ends and a new start is possible.
            // SAFETY: a valid process handle.
            let _ = unsafe { WaitForSingleObject(process.0, BROKER_WAIT.as_millis() as u32) };
            0
        }
        Err(_) => 1,
    }
}

// ---- SYSTEM helper (--secure-desktop-helper) ----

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
    fn EnumDesktopWindows(
        desktop: isize,
        func: unsafe extern "system" fn(isize, isize) -> i32,
        lparam: isize,
    ) -> i32;
}

const DESKTOP_READOBJECTS: u32 = 0x0001;
const DESKTOP_HELPER_ACCESS: u32 = 0x01FF;
const UOI_NAME: i32 = 2;

fn desktop_name(hdesk: isize) -> Option<String> {
    let mut name = [0u16; 64];
    let mut needed = 0u32;
    // SAFETY: valid desktop handle and a stack buffer of the size passed.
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

/// Whether the input desktop right now is `Winlogon`.
fn is_winlogon_active() -> bool {
    // SAFETY: a desktop query, closed straight away.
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

/// Opens the input desktop only if it's `Winlogon`.
fn open_winlogon_desktop() -> Option<DesktopGuard> {
    // SAFETY: opens the input desktop and closes it at once if it isn't Winlogon.
    unsafe {
        let h = OpenInputDesktop(0, 0, DESKTOP_HELPER_ACCESS);
        if h == 0 {
            return None;
        }
        if desktop_name(h).is_some_and(|n| n.eq_ignore_ascii_case("Winlogon")) {
            Some(DesktopGuard(h))
        } else {
            CloseDesktop(h);
            None
        }
    }
}

struct DesktopGuard(isize);

impl Drop for DesktopGuard {
    fn drop(&mut self) {
        // SAFETY: a desktop handle we opened.
        unsafe {
            CloseDesktop(self.0);
        }
    }
}

unsafe extern "system" fn collect_window(hwnd: isize, out: isize) -> i32 {
    // SAFETY: `out` is the `Vec<isize>` passed by `desktop_window_owners`, alive for the enumeration.
    unsafe { (*(out as *mut Vec<isize>)).push(hwnd) };
    1
}

/// What the helper learned about a window's owner.
enum Owner {
    /// Its image, and a handle that keeps its ID from being reused.
    Known(OwnedHandle, PathBuf),
    /// It exited between the window list and the look.
    Gone,
    /// It runs but couldn't be opened or read.
    Unknown,
}

fn process_image(pid: u32) -> Owner {
    // `E_INVALIDARG`: no process has that ID any more.
    const GONE: i32 = 0x8007_0057_u32 as i32;
    // SAFETY: a query-and-wait handle to `pid`, owned by OwnedHandle.
    let process =
        match unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE, false, pid) } {
            Ok(handle) => OwnedHandle(handle),
            Err(e) if e.code().0 == GONE => return Owner::Gone,
            Err(_) => return Owner::Unknown,
        };
    let mut buf = [0u16; 1024];
    let mut len = buf.len() as u32;
    // SAFETY: `buf` holds `len` UTF-16 units.
    if unsafe { QueryFullProcessImageNameW(process.0, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len) }
        .is_err()
    {
        return Owner::Unknown;
    }
    Owner::Known(process, PathBuf::from(String::from_utf16_lossy(&buf[..len as usize])))
}

/// The processes owning visible windows on `desktop`, with their images.
fn desktop_window_owners(desktop: isize) -> Vec<(u32, Option<PathBuf>, Option<OwnedHandle>)> {
    let mut windows: Vec<isize> = Vec::new();
    // SAFETY: the callback only pushes into `windows`, alive across the call.
    unsafe { EnumDesktopWindows(desktop, collect_window, std::ptr::from_mut(&mut windows) as isize) };
    let mut owners: Vec<(u32, Option<PathBuf>, Option<OwnedHandle>)> = Vec::new();
    for hwnd in windows {
        let hwnd = HWND(hwnd as *mut _);
        // SAFETY: plain window queries; a window that went away just answers 0.
        let (visible, pid) = unsafe {
            let mut pid = 0u32;
            let visible = IsWindowVisible(hwnd).as_bool();
            GetWindowThreadProcessId(hwnd, Some(&mut pid));
            (visible, pid)
        };
        if !visible || pid == 0 || owners.iter().any(|(p, _, _)| *p == pid) {
            continue;
        }
        match process_image(pid) {
            Owner::Known(handle, image) => owners.push((pid, Some(image), Some(handle))),
            // Fails closed: an owner it can't name makes the desktop `Other`.
            Owner::Unknown => owners.push((pid, None, None)),
            Owner::Gone => {}
        }
    }
    owners
}

fn classify_desktop(owners: &[(u32, Option<PathBuf>, Option<OwnedHandle>)]) -> PromptKind {
    let Some(system32) = system32() else { return PromptKind::Other };
    let named: Vec<(u32, Option<PathBuf>)> =
        owners.iter().map(|(pid, path, _)| (*pid, path.clone())).collect();
    classify_prompt(&named, &system32)
}

/// The one UAC consent prompt this helper serves: the `consent.exe` process,
/// held open so its ID can't be reused while the helper runs.
struct ConsentPrompt {
    process: OwnedHandle,
    pid: u32,
}

impl ConsentPrompt {
    /// Finds it among the processes owning visible windows on `desktop`.
    fn find(desktop: isize) -> Option<Self> {
        let owners = desktop_window_owners(desktop);
        match classify_desktop(&owners) {
            PromptKind::Consent(pid) => owners
                .into_iter()
                .find(|(p, _, _)| *p == pid)
                .and_then(|(pid, _, process)| Some(Self { process: process?, pid })),
            PromptKind::Other => None,
        }
    }

    /// Whether that same prompt is still up.
    fn alive(&self) -> bool {
        // SAFETY: a process handle with SYNCHRONIZE; zero wait.
        let state = unsafe { WaitForSingleObject(self.process.0, 0) };
        state == WAIT_TIMEOUT
    }

    /// Whether the session is still unlocked and the desktop still shows only
    /// this `consent.exe`: the lock and Ctrl+Alt+Del screens share Winlogon,
    /// so a desktop check alone doesn't see them.
    fn still_qualifies(&self, desktop: isize, session_id: u32) -> bool {
        let owners = desktop_window_owners(desktop);
        prompt_still_qualifies(session_unlocked(session_id), classify_desktop(&owners), self.pid)
    }
}

/// Removes every privilege from this process's token except
/// `SeChangeNotifyPrivilege`, so a bug past this point can't use SYSTEM's.
fn drop_privileges() -> bool {
    let mut token = HANDLE::default();
    // SAFETY: our own token, closed by OwnedHandle.
    if unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY | TOKEN_ADJUST_PRIVILEGES, &mut token) }
        .is_err()
    {
        return false;
    }
    let token = OwnedHandle(token);
    // u32 buffer, so TOKEN_PRIVILEGES (4-byte aligned) can be read and written in place.
    let mut buf = vec![0u32; 1024];
    let mut len = 0u32;
    // SAFETY: `buf` has `buf.len() * 4` writable bytes.
    if unsafe {
        GetTokenInformation(
            token.0,
            TokenPrivileges,
            Some(buf.as_mut_ptr().cast()),
            (buf.len() * 4) as u32,
            &mut len,
        )
    }
    .is_err()
    {
        return false;
    }
    let mut keep = LUID::default();
    // SAFETY: a static privilege name and a LUID output.
    if unsafe { LookupPrivilegeValueW(PCWSTR::null(), SE_CHANGE_NOTIFY_NAME, &mut keep) }.is_err() {
        return false;
    }
    let count = buf[0] as usize;
    if 1 + count * 3 > buf.len() {
        return false;
    }
    // Each LUID_AND_ATTRIBUTES is three u32s: LUID low, LUID high, attributes.
    let mut removed = 0usize;
    let mut out = vec![0u32; 1 + count * 3];
    for i in 0..count {
        let (low, high) = (buf[1 + i * 3], buf[2 + i * 3]);
        if low == keep.LowPart && high as i32 == keep.HighPart {
            continue;
        }
        out[1 + removed * 3] = low;
        out[2 + removed * 3] = high;
        out[3 + removed * 3] = SE_PRIVILEGE_REMOVED.0;
        removed += 1;
    }
    out[0] = removed as u32;
    if removed == 0 {
        return true;
    }
    // SAFETY: `out` is a TOKEN_PRIVILEGES with `removed` entries, 4-byte aligned.
    let ok = unsafe {
        AdjustTokenPrivileges(token.0, false, Some(out.as_ptr().cast::<TOKEN_PRIVILEGES>()), 0, None, None)
    }
    .is_ok();
    // SAFETY: reads this thread's last error right after the call.
    ok && unsafe { GetLastError() } != ERROR_NOT_ALL_ASSIGNED
}

/// Set by the desktop-switch event hook; the helper ends on any switch.
static DESKTOP_SWITCHED: AtomicBool = AtomicBool::new(false);

unsafe extern "system" fn on_desktop_switch(
    _: HWINEVENTHOOK,
    _: u32,
    _: HWND,
    _: i32,
    _: i32,
    _: u32,
    _: u32,
) {
    DESKTOP_SWITCHED.store(true, Ordering::Release);
}

struct EventHook(HWINEVENTHOOK);

impl EventHook {
    fn desktop_switch() -> Option<Self> {
        // SAFETY: an out-of-context hook whose callback only sets an atomic.
        let hook = unsafe {
            SetWinEventHook(
                EVENT_SYSTEM_DESKTOPSWITCH,
                EVENT_SYSTEM_DESKTOPSWITCH,
                None,
                Some(on_desktop_switch),
                0,
                0,
                WINEVENT_OUTOFCONTEXT,
            )
        };
        (!hook.is_invalid()).then_some(Self(hook))
    }
}

impl Drop for EventHook {
    fn drop(&mut self) {
        // SAFETY: a hook we installed.
        let _ = unsafe { UnhookWinEvent(self.0) };
    }
}

fn pump_messages() {
    let mut msg = MSG::default();
    // SAFETY: drains this thread's queue so the out-of-context hook is delivered.
    unsafe {
        while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

/// Captures the primary screen of the secure desktop with the pointer drawn
/// in, scaled so its longest side is at most `max_size`. Call on the thread
/// attached to `winsta0\Winlogon`.
fn capture_primary_screen(max_size: u32) -> Option<Bitmap> {
    // SAFETY: GDI calls on this thread's desktop; every object is released below.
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
                biHeight: -dst_h, // top-down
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

/// A JPEG of `bitmap` within the frame limit, smaller if it has to be.
fn encode_frame(bitmap: &Bitmap) -> Option<(u32, u32, Vec<u8>)> {
    let jpeg = encode_jpeg(bitmap).ok()?;
    if jpeg.len() <= proto::MAX_FRAME_JPEG_BYTES {
        return Some((bitmap.width, bitmap.height, jpeg));
    }
    let smaller = scale_to(bitmap, (bitmap.width.max(bitmap.height) * 3 / 4).max(proto::MIN_FRAME_SIDE));
    let jpeg = encode_jpeg(&smaller).ok()?;
    (jpeg.len() <= proto::MAX_FRAME_JPEG_BYTES).then_some((smaller.width, smaller.height, jpeg))
}

/// `SendInput` was refused or did only part of the batch.
struct Blocked;

#[derive(Default)]
struct HeldButtons {
    left: bool,
    right: bool,
    middle: bool,
    move_rem: (f32, f32),
    scroll_rem: (f32, f32),
}

impl HeldButtons {
    /// Lets go of every held button, whatever the desktop: a button left down
    /// across a desktop switch would stay down. A failure here
    /// only means there was nothing to release on.
    fn release_all(&mut self) {
        let mut ups = Vec::new();
        if std::mem::take(&mut self.left) {
            ups.push(mouse_input(0, 0, 0, MOUSEEVENTF_LEFTUP));
        }
        if std::mem::take(&mut self.right) {
            ups.push(mouse_input(0, 0, 0, MOUSEEVENTF_RIGHTUP));
        }
        if std::mem::take(&mut self.middle) {
            ups.push(mouse_input(0, 0, 0, MOUSEEVENTF_MIDDLEUP));
        }
        let _ = send_inputs(&ups);
    }
}

impl Drop for HeldButtons {
    fn drop(&mut self) {
        self.release_all();
    }
}

fn send_inputs(inputs: &[INPUT]) -> Result<(), Blocked> {
    if inputs.is_empty() {
        return Ok(());
    }
    // SAFETY: a slice of initialized INPUT structs.
    let sent = unsafe { SendInput(inputs, std::mem::size_of::<INPUT>() as i32) };
    if sent as usize == inputs.len() { Ok(()) } else { Err(Blocked) }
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

/// The virtual key for one of [`proto::KEYS`].
fn map_sd_key(key: &str) -> Option<(VIRTUAL_KEY, bool)> {
    Some(match key {
        "tab" => (VK_TAB, false),
        "enter" => (VK_RETURN, false),
        "escape" => (VK_ESCAPE, false),
        "space" => (VK_SPACE, false),
        "left" => (VK_LEFT, true),
        "right" => (VK_RIGHT, true),
        "up" => (VK_UP, true),
        "down" => (VK_DOWN, true),
        _ => return None,
    })
}

fn absolute_move(x: f32, y: f32) -> INPUT {
    let ax = (x.clamp(0.0, 1.0) * 65535.0).round() as i32;
    let ay = (y.clamp(0.0, 1.0) * 65535.0).round() as i32;
    mouse_input(ax, ay, 0, MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE)
}

fn button_flags(button: MouseButton) -> (MOUSE_EVENT_FLAGS, MOUSE_EVENT_FLAGS) {
    match button {
        MouseButton::Left => (MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP),
        MouseButton::Right => (MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP),
        MouseButton::Middle => (MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP),
    }
}

/// The inputs for one action, updating held buttons and remainders.
fn inputs_for(input: &SdInput, held: &mut HeldButtons) -> Vec<INPUT> {
    match input {
        SdInput::MoveRel { dx, dy } => {
            let (tx, ty) = (held.move_rem.0 + dx, held.move_rem.1 + dy);
            let (ix, iy) = (tx.round() as i32, ty.round() as i32);
            held.move_rem = (tx - ix as f32, ty - iy as f32);
            if ix == 0 && iy == 0 { Vec::new() } else { vec![mouse_input(ix, iy, 0, MOUSEEVENTF_MOVE)] }
        }
        SdInput::MoveAbs { x, y } => vec![absolute_move(*x, *y)],
        SdInput::Button { button, action } => {
            let (down, up, slot) = match button {
                MouseButton::Left => (MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, &mut held.left),
                MouseButton::Right => (MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP, &mut held.right),
                MouseButton::Middle => (MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP, &mut held.middle),
            };
            *slot = matches!(action, ButtonAction::Down);
            match action {
                ButtonAction::Down => vec![mouse_input(0, 0, 0, down)],
                ButtonAction::Up => vec![mouse_input(0, 0, 0, up)],
                ButtonAction::Click => vec![mouse_input(0, 0, 0, down), mouse_input(0, 0, 0, up)],
            }
        }
        SdInput::Tap { x, y, button } => {
            // Move, press and release in one batch: one record, one SendInput.
            let (down, up) = button_flags(*button);
            vec![absolute_move(*x, *y), mouse_input(0, 0, 0, down), mouse_input(0, 0, 0, up)]
        }
        SdInput::ScrollAt { x, y, dx, dy } => {
            let mut batch = vec![absolute_move(*x, *y)];
            batch.extend(inputs_for(&SdInput::Scroll { dx: *dx, dy: *dy }, held));
            batch
        }
        SdInput::Scroll { dx, dy } => {
            let tx = held.scroll_rem.0 + dx * (WHEEL_DELTA as f32);
            let ty = held.scroll_rem.1 - dy * (WHEEL_DELTA as f32);
            let (ix, iy) = (tx.round() as i32, ty.round() as i32);
            held.scroll_rem = (tx - ix as f32, ty - iy as f32);
            let mut batch = Vec::with_capacity(2);
            if iy != 0 {
                batch.push(mouse_input(0, 0, iy, MOUSEEVENTF_WHEEL));
            }
            if ix != 0 {
                batch.push(mouse_input(0, 0, ix, MOUSEEVENTF_HWHEEL));
            }
            batch
        }
        SdInput::Key { key } => match map_sd_key(key) {
            Some((vk, extended)) => vec![vk_input(vk, extended, false), vk_input(vk, extended, true)],
            None => Vec::new(),
        },
    }
}

/// Entry point for the short-lived SYSTEM helper (`--secure-desktop-helper`).
pub fn run_helper() -> i32 {
    match run_helper_inner() {
        Ok(()) => 0,
        Err(reason) => {
            tracing::debug!(reason, "secure-desktop helper stopped");
            1
        }
    }
}

fn run_helper_inner() -> Result<(), &'static str> {
    if !is_running_as_system() {
        return Err("not SYSTEM");
    }
    let exe = std::env::current_exe().map_err(|_| "no exe")?;
    if !exe_is_admin_only(&exe) {
        return Err("exe not admin-only");
    }
    // SAFETY: per-monitor DPI awareness before any GDI or metrics call.
    let _ = unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    let session_id = current_session_id().ok_or("no session")?;
    let user_token = session_user_token(session_id).ok_or("no user token")?;
    let user_sid = token_user_sid(user_token.0).filter(|s| is_sid(s)).ok_or("no user SID")?;
    // Consent prompts only: an admin-approval account, an unlocked session,
    // and a policy that asks for consent rather than a password or PIN.
    if !is_admin_approval_token(user_token.0) {
        return Err("not an admin-approval account");
    }
    drop(user_token);
    if !session_unlocked(session_id) {
        return Err("session locked");
    }
    let policy = RegKey::open(HKEY_LOCAL_MACHINE, UAC_POLICY_KEY, KEY_READ.0);
    let behavior = policy.as_ref().and_then(|k| k.get_dword("ConsentPromptBehaviorAdmin"));
    let approval_mode = policy.as_ref().and_then(|k| k.get_dword("TypeOfAdminApprovalMode"));
    drop(policy);
    if !consent_policy_allows(behavior, approval_mode) {
        return Err("policy asks for credentials");
    }
    let allowed_phones = verify_policy_tree(&user_sid).ok_or("policy tree")?.allowed_phone_keys();
    if allowed_phones.is_empty() {
        return Err("no enrolled phone");
    }
    let secret = verify_secret_key().ok_or("secret key")?;
    let mut seed: [u8; 32] =
        secret.get_binary(VALUE_HOST_SEED, 32).and_then(|v| v.try_into().ok()).ok_or("seed")?;
    drop(secret);
    let host_key = HostKeyPair::from_seed(&seed);
    nectarlink_core::secure_desktop::wipe_bytes(&mut seed);

    // Attach to Winlogon before anything (COM, WIC) makes a hidden window here.
    let attach_deadline = Instant::now() + Duration::from_secs(2);
    let desktop = loop {
        if let Some(d) = open_winlogon_desktop() {
            break d;
        }
        if Instant::now() >= attach_deadline {
            return Err("no Winlogon desktop");
        }
        std::thread::sleep(Duration::from_millis(50));
    };
    // SAFETY: a Winlogon desktop handle; this thread has no windows or hooks yet.
    if unsafe { SetThreadDesktop(desktop.0) } == 0 {
        return Err("SetThreadDesktop");
    }
    let consent_deadline = Instant::now() + CONSENT_WAIT;
    let prompt = loop {
        if let Some(p) = ConsentPrompt::find(desktop.0) {
            break p;
        }
        if Instant::now() >= consent_deadline || !is_winlogon_active() {
            return Err("not a consent prompt");
        }
        std::thread::sleep(Duration::from_millis(100));
    };
    // Everything that needed SYSTEM's privileges is done.
    if !drop_privileges() {
        return Err("couldn't drop privileges");
    }
    let (width, height) = {
        // SAFETY: screen size on the attached desktop.
        let (w, h) = unsafe { (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN)) };
        (u32::try_from(w).map_err(|_| "screen")?, u32::try_from(h).map_err(|_| "screen")?)
    };

    // Only this session's user may connect; medium-integrity label so its desktop app can write.
    let sddl = format!("O:SYD:P(A;;GA;;;SY)(A;;GRGW;;;{user_sid})S:(ML;;NW;;;ME)");
    let pipe = create_server_pipe(&pipe_name(session_id), &sddl).ok_or("pipe")?;
    let started = Instant::now();
    if !connect_pipe(pipe.0, started + CONNECT_TIMEOUT, || prompt.alive() && is_winlogon_active()) {
        return Err("no relay");
    }
    if !pipe_client_is(pipe.0, session_id, &user_sid) {
        return Err("pipe client isn't the session user");
    }
    let link = PipeLink::start(pipe, 8).ok_or("pipe threads")?;
    let (pending, hello) = HostPending::begin(&host_key, width, height).map_err(|_| "hello")?;
    if !link.send(&Envelope::new(types::SD_HELLO, &hello).map_err(|_| "hello")?) {
        return Err("relay gone");
    }
    let end_with = |session_id: [u8; 16], reason: &str| {
        if let Ok(env) = Envelope::new(types::SD_END, &SdEnd { session_id, reason: reason.into() }) {
            let _ = link.try_send(&env);
            link.flush(Duration::from_millis(500));
        }
    };

    let hs_deadline = Instant::now() + HANDSHAKE_TIMEOUT;
    let mut session: HostSession = loop {
        if !prompt.alive() || !is_winlogon_active() {
            end_with(hello.session_id, proto::REASON_DESKTOP_CLOSED);
            return Ok(());
        }
        if Instant::now() >= hs_deadline || link.is_closed() {
            end_with(hello.session_id, proto::REASON_TIMEOUT);
            return Ok(());
        }
        match link.incoming.recv_timeout(Duration::from_millis(50)) {
            Ok(env) if env.t == types::SD_END => return Ok(()),
            Ok(env) if env.t == types::SD_JOIN => {
                let Ok(join) = env.body::<SdPhoneHello>() else { continue };
                match pending.accept_phone(&join, &allowed_phones) {
                    Ok(established) => break established,
                    Err(_) => {
                        end_with(hello.session_id, proto::REASON_NOT_ALLOWED);
                        return Ok(());
                    }
                }
            }
            _ => {}
        }
    };
    // The lock or Ctrl+Alt+Del screen may have come up during the handshake
    // (same Winlogon desktop, consent.exe still alive underneath): check
    // before the first frame.
    if !prompt.still_qualifies(desktop.0, session_id) {
        end_with(session.session_id(), proto::REASON_DESKTOP_CLOSED);
        return Ok(());
    }

    DESKTOP_SWITCHED.store(false, Ordering::Release);
    let _hook = EventHook::desktop_switch();
    let mut held = HeldButtons::default();
    let mut last_phone = Instant::now();
    let mut last_capture: Option<Instant> = None;
    let mut last_frame_sent: Option<Instant> = None;
    let mut last_record = Instant::now();
    let mut last_hash: Option<[u8; 32]> = None;
    let mut last_recheck = Instant::now();
    let max_deadline = started + MAX_LIFETIME;
    // Same prompt, same desktop, no switch since: cheap, checked all the time.
    let still_ours = |prompt: &ConsentPrompt| {
        !DESKTOP_SWITCHED.load(Ordering::Acquire) && prompt.alive() && is_winlogon_active()
    };
    // Also unlocked and still only that consent.exe: every PROMPT_RECHECK, and before input.
    let fully_ours =
        |prompt: &ConsentPrompt| still_ours(prompt) && prompt.still_qualifies(desktop.0, session_id);

    let close_reason = 'session: loop {
        pump_messages();
        let now = Instant::now();
        if !still_ours(&prompt) {
            break proto::REASON_DESKTOP_CLOSED;
        }
        if now.duration_since(last_recheck) >= PROMPT_RECHECK {
            last_recheck = now;
            if !prompt.still_qualifies(desktop.0, session_id) {
                break proto::REASON_DESKTOP_CLOSED;
            }
        }
        if now >= max_deadline || now.duration_since(last_phone) >= IDLE_TIMEOUT {
            break proto::REASON_TIMEOUT;
        }
        if link.is_closed() || link.stalled(WRITER_STALL) {
            break proto::REASON_DISCONNECTED;
        }
        for _ in 0..32 {
            let Ok(env) = link.incoming.try_recv() else { break };
            if env.t == types::SD_END {
                break 'session proto::REASON_USER_STOPPED;
            }
            if env.t != types::SD_PACKET {
                continue;
            }
            let Ok(pkt) = env.body::<SdPacket>() else { continue };
            match session.open(&pkt, Instant::now()) {
                Ok(PhoneAction::Granted | PhoneAction::Ping) => last_phone = Instant::now(),
                Ok(PhoneAction::Input(input)) => {
                    last_phone = Instant::now();
                    // Checked before the batch is built, so held-button state
                    // only changes for input that's really sent.
                    if !fully_ours(&prompt) {
                        break 'session proto::REASON_DESKTOP_CLOSED;
                    }
                    let batch = inputs_for(&input, &mut held);
                    if send_inputs(&batch).is_err() {
                        break 'session proto::REASON_DESKTOP_CLOSED;
                    }
                }
                Ok(PhoneAction::Close) => break 'session proto::REASON_USER_STOPPED,
                // A record was dropped on the way: nothing after it can be trusted.
                Err(SecureDesktopError::Gap) => break 'session proto::REASON_OUT_OF_ORDER,
                // Late, ungranted or forged: dropped.
                Err(_) => {}
            }
        }
        let now = Instant::now();
        // Seal only what fits: a sealed record that can't be queued would
        // leave a gap the phone ends the session on.
        if last_capture.is_none_or(|t| now.duration_since(t) >= CAPTURE_INTERVAL) && link.has_room() {
            last_capture = Some(now);
            // Never a frame of the lock or Ctrl+Alt+Del screen: the same prompt
            // on an unlocked session before the capture and after it.
            if !prompt.still_qualifies(desktop.0, session_id) {
                break proto::REASON_DESKTOP_CLOSED;
            }
            let bitmap = capture_primary_screen(session.max_size());
            if bitmap.is_some() && !prompt.still_qualifies(desktop.0, session_id) {
                break proto::REASON_DESKTOP_CLOSED;
            }
            if let Some(bitmap) = bitmap {
                let hash = *blake3::hash(&bitmap.bgra).as_bytes();
                let keyframe_due = last_frame_sent.is_none_or(|t| {
                    now.duration_since(t) >= Duration::from_millis(proto::KEYFRAME_INTERVAL_MS)
                });
                if (last_hash != Some(hash) || keyframe_due)
                    && let Some((w, h, jpeg)) = encode_frame(&bitmap)
                    && let Ok(pkt) = session.seal(&SdHostPayload::Frame { width: w, height: h, jpeg })
                {
                    let Ok(env) = Envelope::new(types::SD_PACKET, &pkt) else {
                        break proto::REASON_DISCONNECTED;
                    };
                    if !link.try_send(&env) {
                        break proto::REASON_DISCONNECTED;
                    }
                    let sent_at = Instant::now();
                    session.note_sent(&pkt, true, sent_at);
                    last_hash = Some(hash);
                    last_frame_sent = Some(sent_at);
                    last_record = sent_at;
                }
            }
        }
        if now.duration_since(last_record) >= Duration::from_millis(proto::TICK_INTERVAL_MS)
            && link.has_room()
            && let Ok(pkt) = session.seal(&SdHostPayload::Tick)
        {
            let Ok(env) = Envelope::new(types::SD_PACKET, &pkt) else { break proto::REASON_DISCONNECTED };
            if !link.try_send(&env) {
                break proto::REASON_DISCONNECTED;
            }
            let sent_at = Instant::now();
            session.note_sent(&pkt, false, sent_at);
            last_record = sent_at;
        }
        std::thread::sleep(Duration::from_millis(10));
    };

    held.release_all();
    if link.has_room()
        && let Ok(pkt) = session.seal(&SdHostPayload::Closed { reason: close_reason.into() })
        && let Ok(env) = Envelope::new(types::SD_PACKET, &pkt)
    {
        let _ = link.try_send(&env);
        link.flush(Duration::from_millis(500));
    }
    // SAFETY: our server pipe; the link's threads stop when it drops.
    let _ = unsafe { DisconnectNamedPipe(link.pipe.0) };
    drop(desktop);
    Ok(())
}

// ---- User-mode relay (an untrusted bridge inside the desktop app) ----

pub mod relay {
    use std::collections::HashMap;

    use super::*;

    struct Active {
        peer: DeviceId,
        // Unbounded: dropping a phone record here would leave a gap, which
        // ends the session at the helper.
        to_helper: mpsc::Sender<Envelope>,
        stop: Arc<AtomicBool>,
    }

    #[derive(Default)]
    struct Backoff {
        next_start: Option<Instant>,
        failures: u32,
    }

    static ACTIVE: Mutex<Option<Active>> = Mutex::new(None);
    /// One enrollment per phone, each with its own channel to its setup step.
    static ENROLLING: Mutex<Option<HashMap<DeviceId, mpsc::Sender<Envelope>>>> = Mutex::new(None);
    static BACKOFF: Mutex<Backoff> = Mutex::new(Backoff { next_start: None, failures: 0 });
    /// Phones found not enrolled here, and when: asked again only after a while.
    static NOT_ALLOWED: Mutex<Option<HashMap<DeviceId, Instant>>> = Mutex::new(None);

    fn lock<T>(m: &'static Mutex<T>) -> std::sync::MutexGuard<'static, T> {
        m.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Whether a relay is running for `peer`.
    pub fn is_active_for(peer: &DeviceId) -> bool {
        lock(&ACTIVE).as_ref().is_some_and(|a| a.peer == *peer && !a.stop.load(Ordering::Acquire))
    }

    /// Starts the broker and the pipe relay for `peer` when it's enrolled here,
    /// has remote control on and offers `input.secure_desktop`, the session
    /// isn't locked, and the last start isn't too recent. `true` while the
    /// relay runs; `false` means the caller keeps today's notice.
    pub fn start_if_allowed(peer: DeviceId, node: Node, rt: tokio::runtime::Handle) -> bool {
        if let Some(active) = lock(&ACTIVE).as_ref()
            && !active.stop.load(Ordering::Acquire)
        {
            return active.peer == peer;
        }
        let now = Instant::now();
        if lock(&BACKOFF).next_start.is_some_and(|at| now < at) {
            return false;
        }
        // Called for every input while the secure desktop is up: remember a no.
        if lock(&NOT_ALLOWED)
            .as_ref()
            .and_then(|m| m.get(&peer))
            .is_some_and(|at| now.duration_since(*at) < NOT_ALLOWED_CACHE)
        {
            return false;
        }
        // A locked session is never a consent prompt: keep today's notice at once.
        if super::super::unlock::this_session_locked() {
            return false;
        }
        let remote_on = node
            .device_toggles(peer)
            .is_ok_and(|toggles| toggles.iter().any(|(name, on)| *name == "remote_input" && *on));
        if !remote_on || !node.peer_offers(peer, INPUT_SECURE_DESKTOP) || !is_device_allowed(&peer) {
            let mut cache = lock(&NOT_ALLOWED);
            let map = cache.get_or_insert_with(HashMap::new);
            map.retain(|_, at| now.duration_since(*at) < NOT_ALLOWED_CACHE);
            map.insert(peer, now);
            return false;
        }
        let (rx, stop) = {
            let mut slot = lock(&ACTIVE);
            if let Some(existing) = slot.as_ref()
                && !existing.stop.load(Ordering::Acquire)
            {
                return existing.peer == peer;
            }
            let (tx, rx) = mpsc::channel();
            let stop = Arc::new(AtomicBool::new(false));
            *slot = Some(Active { peer, to_helper: tx, stop: Arc::clone(&stop) });
            (rx, stop)
        };
        {
            let mut backoff = lock(&BACKOFF);
            backoff.next_start = Some(now + start_backoff(backoff.failures));
        }
        let thread_stop = Arc::clone(&stop);
        let spawned = std::thread::Builder::new().name("sd-relay".into()).spawn(move || {
            // Only a task that couldn't be started counts against the next
            // start. A helper that answered and ended, or one that rightly
            // refused (a password prompt, the lock screen), doesn't.
            let started = run(peer, &node, &rt, &rx, &thread_stop);
            {
                let mut backoff = lock(&BACKOFF);
                backoff.failures = if started { 0 } else { backoff.failures.saturating_add(1) };
                backoff.next_start = Some(Instant::now() + start_backoff(backoff.failures));
            }
            thread_stop.store(true, Ordering::Release);
            let mut slot = lock(&ACTIVE);
            if slot.as_ref().is_some_and(|a| Arc::ptr_eq(&a.stop, &thread_stop)) {
                *slot = None;
            }
        });
        if spawned.is_err() {
            stop.store(true, Ordering::Release);
            *lock(&ACTIVE) = None;
            return false;
        }
        true
    }

    /// An `sd.*` message from `peer`, for the helper or the setup step.
    pub fn on_message(peer: &DeviceId, env: Envelope) {
        if env.t.starts_with("sd.enroll.") {
            if let Some(tx) = lock(&ENROLLING).as_ref().and_then(|m| m.get(peer)) {
                let _ = tx.send(env);
            }
            return;
        }
        if let Some(active) = lock(&ACTIVE).as_ref()
            && active.peer == *peer
            && !active.stop.load(Ordering::Acquire)
        {
            let _ = active.to_helper.send(env);
        }
    }

    /// Starts relaying an enrollment for `peer`; `None` while one already runs for it.
    pub(super) fn begin_enroll(peer: DeviceId) -> Option<Receiver<Envelope>> {
        let mut slot = lock(&ENROLLING);
        let map = slot.get_or_insert_with(HashMap::new);
        if map.contains_key(&peer) {
            return None;
        }
        let (tx, rx) = mpsc::channel();
        map.insert(peer, tx);
        Some(rx)
    }

    pub(super) fn end_enroll(peer: DeviceId) {
        if let Some(map) = lock(&ENROLLING).as_mut() {
            map.remove(&peer);
        }
    }

    /// `peer` disconnected, was unpaired or lost remote control.
    pub fn on_peer_gone(peer: &DeviceId) {
        if let Some(active) = lock(&ACTIVE).as_ref()
            && active.peer == *peer
        {
            active.stop.store(true, Ordering::Release);
        }
        forget_not_allowed(peer);
    }

    /// Drops a remembered "not enrolled" for `peer` (it was just enrolled, or it's gone).
    pub(super) fn forget_not_allowed(peer: &DeviceId) {
        if let Some(map) = lock(&NOT_ALLOWED).as_mut() {
            map.remove(peer);
        }
    }

    pub fn stop_all() {
        if let Some(active) = lock(&ACTIVE).as_ref() {
            active.stop.store(true, Ordering::Release);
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

    /// Opens the helper's pipe once it's there, and only if its server is
    /// SYSTEM's in this session.
    fn open_helper_pipe(session_id: u32, stop: &AtomicBool) -> Option<OwnedHandle> {
        let name = pipe_name(session_id);
        let deadline = Instant::now() + HELPER_PIPE_WAIT;
        while !stop.load(Ordering::Acquire) && Instant::now() < deadline {
            if input_desktop() != InputDesktop::Secure {
                return None;
            }
            if let Some(pipe) = open_client_pipe(&name) {
                return pipe_server_is(pipe.0, session_id, &[SYSTEM_SID]).then_some(pipe);
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        None
    }

    /// Relays until the helper or the phone ends it. `false` only when the
    /// scheduled task couldn't be started.
    fn run(
        peer: DeviceId,
        node: &Node,
        rt: &tokio::runtime::Handle,
        rx: &Receiver<Envelope>,
        stop: &AtomicBool,
    ) -> bool {
        let Some(session_id) = current_session_id() else { return false };
        if !trigger_broker_task() {
            tracing::warn!(peer = %peer.short(), "secure-desktop relay: couldn't start the scheduled task");
            return false;
        }
        let Some(pipe) = open_helper_pipe(session_id, stop) else {
            tracing::debug!(peer = %peer.short(), "secure-desktop relay: no helper pipe (refused or not a consent prompt)");
            return true;
        };
        let Some(link) = PipeLink::start(pipe, 64) else { return true };
        // One ordered sender, so hello, records and end keep their order on the control stream.
        let (out_tx, mut out_rx) = tokio::sync::mpsc::channel::<Envelope>(64);
        let send_node = node.clone();
        rt.spawn(async move {
            while let Some(env) = out_rx.recv().await {
                if send_node.relay_secure_desktop(peer, env).await.is_err() {
                    break;
                }
            }
        });
        while !stop.load(Ordering::Acquire) && !link.is_closed() {
            while let Ok(env) = rx.try_recv() {
                let ended = env.t == types::SD_END;
                // Waits for room rather than dropping: a dropped record is a gap.
                if !link.send(&env) {
                    return true;
                }
                if ended {
                    link.flush(Duration::from_millis(500));
                    return true;
                }
            }
            match link.incoming.recv_timeout(Duration::from_millis(20)) {
                Ok(env) => {
                    let ended = env.t == types::SD_END;
                    if out_tx.blocking_send(env).is_err() || ended {
                        return true;
                    }
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return true,
            }
        }
        true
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
            0x0000_0002,
            0x0000_0004,
            0x0000_0020,
            0x0001_0000,
            WRITE_DAC,
            WRITE_OWNER,
            0x1000_0000,
            0x4000_0000,
        ] {
            let mut tampered = valid.to_vec();
            tampered[2].mask |= extra;
            assert!(!is_trusted_policy_acl(ADMINS, &tampered), "mask {extra:#x} must be rejected");
        }
    }

    #[test]
    fn task_xml_escapes_the_path_and_lets_only_interactive_users_start_it() {
        let xml = task_xml(Path::new(r"C:\Program Files\A & B\nectarlink-desktop.exe"));
        assert!(xml.contains(r#"<Command>"C:\Program Files\A &amp; B\nectarlink-desktop.exe"</Command>"#));
        assert!(xml.contains(&format!("<Arguments>{BROKER_ARG}</Arguments>")));
        assert!(
            xml.contains("<SecurityDescriptor>D:(A;;FA;;;SY)(A;;FA;;;BA)(A;;GRGX;;;IU)</SecurityDescriptor>")
        );
        assert!(!xml.contains(";;;AU)"));
        assert!(xml.contains("<UserId>S-1-5-18</UserId>"));
        assert!(xml.contains("<ExecutionTimeLimit>PT1M</ExecutionTimeLimit>"));
    }

    #[test]
    fn task_starts_back_off() {
        assert_eq!(start_backoff(0), Duration::from_secs(3));
        assert_eq!(start_backoff(1), Duration::from_secs(5));
        assert_eq!(start_backoff(2), Duration::from_secs(10));
        assert_eq!(start_backoff(4), Duration::from_secs(40));
        assert_eq!(start_backoff(5), Duration::from_secs(60));
        assert_eq!(start_backoff(50), Duration::from_secs(60));
    }

    #[test]
    fn only_consent_policies_qualify() {
        // Windows' defaults: consent for non-Windows binaries.
        assert!(consent_policy_allows(None, None));
        for consent in [2, 4, 5] {
            assert!(consent_policy_allows(Some(consent), Some(1)), "{consent}");
        }
        // Credentials on the secure desktop, credentials, or no prompt at all.
        for other in [0, 1, 3, 6] {
            assert!(!consent_policy_allows(Some(other), None), "{other}");
        }
        // Administrator protection asks for Windows Hello: stays a notice.
        assert!(!consent_policy_allows(Some(5), Some(2)));
    }

    #[test]
    fn only_a_single_consent_exe_counts_as_a_consent_prompt() {
        let sys = Path::new(r"C:\Windows\System32");
        let at = |path: &str| Some(PathBuf::from(path));
        let consent = |pid| (pid, at(r"C:\Windows\System32\consent.exe"));
        assert_eq!(classify_prompt(&[consent(40)], sys), PromptKind::Consent(40));
        assert_eq!(
            classify_prompt(&[consent(40), (40, at(r"c:\windows\system32\CONSENT.EXE"))], sys),
            PromptKind::Consent(40)
        );
        // Lock screen or Ctrl+Alt+Del screen.
        assert_eq!(classify_prompt(&[(7, at(r"C:\Windows\System32\LogonUI.exe"))], sys), PromptKind::Other);
        assert_eq!(
            classify_prompt(&[consent(40), (7, at(r"C:\Windows\System32\LogonUI.exe"))], sys),
            PromptKind::Other
        );
        // Two prompts at once, none, or a look-alike outside System32.
        assert_eq!(classify_prompt(&[consent(40), consent(41)], sys), PromptKind::Other);
        assert_eq!(classify_prompt(&[], sys), PromptKind::Other);
        assert_eq!(classify_prompt(&[(9, at(r"C:\Users\x\consent.exe"))], sys), PromptKind::Other);
    }

    #[test]
    fn an_owner_that_cant_be_identified_fails_closed() {
        let sys = Path::new(r"C:\Windows\System32");
        let consent = (40, Some(PathBuf::from(r"C:\Windows\System32\consent.exe")));
        // Some visible window's owner couldn't be opened or read: not "only consent.exe".
        assert_eq!(classify_prompt(&[consent.clone(), (7, None)], sys), PromptKind::Other);
        assert_eq!(classify_prompt(&[(7, None)], sys), PromptKind::Other);
        assert_eq!(classify_prompt(&[consent], sys), PromptKind::Consent(40));
    }

    #[test]
    fn the_prompt_must_stay_the_same_consent_exe_on_an_unlocked_session() {
        assert!(prompt_still_qualifies(true, PromptKind::Consent(40), 40));
        // Win+L or LockWorkStation while the prompt is up: the session locks.
        assert!(!prompt_still_qualifies(false, PromptKind::Consent(40), 40));
        // The lock or Ctrl+Alt+Del screen comes up on the same Winlogon desktop.
        assert!(!prompt_still_qualifies(true, PromptKind::Other, 40));
        // Another consent.exe took its place.
        assert!(!prompt_still_qualifies(true, PromptKind::Consent(41), 40));
    }

    #[test]
    fn disable_takes_all_or_a_list_of_devices() {
        assert_eq!(parse_disable_target("all"), Some(DisableTarget::All));
        let a = DeviceId([1; 32]);
        let b = DeviceId([2; 32]);
        assert_eq!(parse_disable_target(&a.to_string()), Some(DisableTarget::Devices(vec![a])));
        assert_eq!(parse_disable_target(&format!("{a},{b}")), Some(DisableTarget::Devices(vec![a, b])));
        assert_eq!(parse_disable_target(""), None);
        assert_eq!(parse_disable_target(&format!("{a},nope")), None);
        assert_eq!(parse_disable_target("ALL"), None);
    }

    #[test]
    fn a_malformed_share_doesnt_throw_the_code_away() {
        use nectarlink_core::secure_desktop::EnrollPhone;
        let host = HostKeyPair::from_seed(&[5; 32]);
        let phone = iroh::SecretKey::from_bytes(&[6; 32]);
        let device = DeviceId(*phone.public().as_bytes());
        let (enroll, start) = EnrollHost::begin(&host).unwrap();
        let code = enroll.code().to_owned();
        let mut waiting = Some(enroll);
        // The relay sends garbage with the share's type first...
        let garbage =
            Envelope::new(types::SD_ENROLL_PHONE, &SdEnd { session_id: [0; 16], reason: "x".into() })
                .unwrap();
        assert!(take_share(&mut waiting, &garbage, &device).is_none());
        assert!(waiting.is_some(), "the code is still waiting for the real share");
        // ...and the real phone's share still enrolls.
        let (_, share) = EnrollPhone::start(&phone, &start, &code).unwrap();
        let real = Envelope::new(types::SD_ENROLL_PHONE, &share).unwrap();
        assert!(take_share(&mut waiting, &real, &device).is_some());
    }

    #[test]
    fn the_outer_wait_covers_every_code() {
        // Three codes, each with its wait for the phone and its confirmation,
        // plus connecting: the desktop app mustn't give up first.
        let needed =
            ENROLL_CONNECT_TIMEOUT + (ENROLL_CODE_TIMEOUT + ENROLL_DONE_TIMEOUT) * ENROLL_MAX_CODES as u32;
        assert!(ENROLL_TOTAL_TIMEOUT > needed, "{ENROLL_TOTAL_TIMEOUT:?} <= {needed:?}");
    }

    #[test]
    fn setup_pipe_names_are_strict() {
        assert!(is_enroll_pipe_name("NectarLink.SdEnroll.0123456789abcdef0123456789ABCDEF"));
        assert!(!is_enroll_pipe_name("NectarLink.SdEnroll.0123"));
        assert!(!is_enroll_pipe_name(r"NectarLink.SdEnroll.0123456789abcdef0123456789abcde\"));
        assert!(!is_enroll_pipe_name("NectarLink.SecureDesktop.1"));
        assert!(!is_enroll_pipe_name(r"..\NectarLink.SdEnroll.0123456789abcdef0123456789abcdef"));
    }

    #[test]
    fn setup_exit_codes_map_to_toggle_results() {
        assert_eq!(toggle_result(Some(0)), Ok(()));
        assert_eq!(toggle_result(Some(25)), Err(ToggleError::Declined));
        assert_eq!(toggle_result(Some(26)), Err(ToggleError::CodeMismatch));
        assert_eq!(toggle_result(Some(24)), Err(ToggleError::NeedsAdminAccount));
        assert_eq!(toggle_result(Some(27)), Err(ToggleError::PhoneUnavailable));
        assert_eq!(toggle_result(Some(20)), Err(ToggleError::NotProtectedFolder));
        assert_eq!(toggle_result(Some(29)), Err(ToggleError::Interrupted));
        assert!(matches!(toggle_result(Some(1)), Err(ToggleError::Failed(_))));
        assert!(matches!(toggle_result(None), Err(ToggleError::Failed(_))));
    }

    #[test]
    fn pipe_frames_split_and_join() {
        let a = Envelope::new(types::SD_END, &SdEnd { session_id: [1; 16], reason: "x".into() }).unwrap();
        let b = Envelope::new(types::SD_END, &SdEnd { session_id: [2; 16], reason: String::new() }).unwrap();
        let mut stream = frame_envelope(&a).unwrap();
        stream.extend(frame_envelope(&b).unwrap());
        let mut buf = stream[..5].to_vec();
        assert!(take_envelopes(&mut buf).unwrap().is_empty());
        buf.extend_from_slice(&stream[5..]);
        let envs = take_envelopes(&mut buf).unwrap();
        assert_eq!(envs.len(), 2);
        assert!(buf.is_empty());
        let mut bad = vec![0, 0, 0, 0];
        assert!(take_envelopes(&mut bad).is_err());
        let mut huge = ((MAX_FRAME_LEN + 1) as u32).to_be_bytes().to_vec();
        assert!(take_envelopes(&mut huge).is_err());
    }

    #[test]
    fn keys_map_only_the_consent_set() {
        for key in proto::KEYS {
            assert!(map_sd_key(key).is_some(), "{key}");
        }
        for key in ["win", "y", "f4", "delete", "lock", "task_view"] {
            assert!(map_sd_key(key).is_none(), "{key}");
        }
    }

    #[test]
    fn a_tap_and_a_positioned_scroll_are_one_batch_each() {
        let mut held = HeldButtons::default();
        let tap = inputs_for(&SdInput::Tap { x: 0.5, y: 0.5, button: MouseButton::Left }, &mut held);
        assert_eq!(tap.len(), 3, "move, press and release together");
        let scroll = inputs_for(&SdInput::ScrollAt { x: 0.5, y: 0.5, dx: 0.0, dy: 1.0 }, &mut held);
        assert_eq!(scroll.len(), 2, "move and wheel together");
        assert!(!held.left);
        std::mem::forget(held);
    }

    #[test]
    fn a_tap_is_one_click_and_held_buttons_are_tracked() {
        let mut held = HeldButtons::default();
        let click = inputs_for(
            &SdInput::Button { button: MouseButton::Left, action: ButtonAction::Click },
            &mut held,
        );
        assert_eq!(click.len(), 2);
        assert!(!held.left);
        inputs_for(&SdInput::Button { button: MouseButton::Left, action: ButtonAction::Down }, &mut held);
        assert!(held.left);
        inputs_for(&SdInput::Button { button: MouseButton::Left, action: ButtonAction::Up }, &mut held);
        assert!(!held.left);
        // Nothing held, so dropping sends nothing.
        std::mem::forget(held);
    }
}
