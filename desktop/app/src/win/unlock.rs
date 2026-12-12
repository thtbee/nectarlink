// SPDX-License-Identifier: GPL-3.0-or-later
//! Unlock this PC with the phone (docs/adr/0009-unlock-with-phone.md), the app's
//! half on Windows:
//!
//! - registers the credential provider (`nectarlink_credprov.dll`, next to the
//!   app in Program Files) when the user turns it on, with one administrator
//!   prompt, and removes it when it's off;
//! - serves the unlock pipe the provider asks on: only SYSTEM can open it, only
//!   LogonUI in this session is answered, and only while the session is locked;
//! - enrolls the signed-in Windows user with a phone, after checking the
//!   password with Windows.

#![allow(unsafe_code)]

use std::{
    path::{Path, PathBuf},
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use nectarlink_core::{
    DeviceId, Error,
    unlock::{FromPhoneRefusal, Secret},
};
use windows::{
    Win32::{
        Foundation::{
            CloseHandle, ERROR_BROKEN_PIPE, ERROR_FILE_NOT_FOUND, ERROR_LOGON_FAILURE, ERROR_PATH_NOT_FOUND,
            ERROR_PIPE_CONNECTED, ERROR_SUCCESS, HANDLE, HLOCAL, LocalFree,
        },
        Security::{
            Authentication::Identity::{
                EXTENDED_NAME_FORMAT, GetUserNameExW, NameDisplay, NameSamCompatible,
            },
            Authorization::{
                ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
            },
            GetTokenInformation, IsWellKnownSid, LOGON32_LOGON_INTERACTIVE, LOGON32_LOGON_NETWORK,
            LOGON32_PROVIDER_DEFAULT, LogonUserW, PSECURITY_DESCRIPTOR, RevertToSelf, SECURITY_ATTRIBUTES,
            TOKEN_QUERY, TOKEN_USER, TokenUser, WinLocalSystemSid,
        },
        Storage::FileSystem::{
            FILE_FLAG_FIRST_PIPE_INSTANCE, FlushFileBuffers, PIPE_ACCESS_DUPLEX, ReadFile, WriteFile,
        },
        System::{
            Diagnostics::ToolHelp::{
                CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW,
                TH32CS_SNAPPROCESS,
            },
            Pipes::{
                ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, GetNamedPipeClientProcessId,
                GetNamedPipeClientSessionId, ImpersonateNamedPipeClient, PIPE_READMODE_MESSAGE,
                PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_MESSAGE, PIPE_WAIT,
            },
            Registry::{
                HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_WRITE, REG_CREATE_KEY_DISPOSITION,
                REG_CREATED_NEW_KEY, REG_DWORD, REG_EXPAND_SZ, REG_OPEN_CREATE_OPTIONS,
                REG_OPTION_NON_VOLATILE, REG_OPTION_VOLATILE, REG_SZ, RRF_RT_REG_SZ, RegCloseKey,
                RegCreateKeyExW, RegDeleteTreeW, RegGetValueW, RegSetValueExW,
            },
            RemoteDesktop::{
                ProcessIdToSessionId, WTS_CURRENT_SERVER_HANDLE, WTS_INFO_CLASS, WTSDomainName,
                WTSFreeMemory, WTSINFOEXW, WTSQuerySessionInformationW, WTSSessionInfoEx, WTSUserName,
            },
            Threading::{
                GetCurrentProcess, GetCurrentProcessId, GetCurrentThread, OpenProcessToken, OpenThreadToken,
            },
        },
    },
    core::{HSTRING, PCWSTR, PWSTR},
};
use wire::CLSID_TEXT;

/// The unlock pipe's messages, shared with the credential provider by source.
#[path = "../../../credprov/src/wire.rs"]
#[allow(dead_code)]
mod wire;

/// The password sealed so only SYSTEM can open it, shared with the credential
/// provider by source.
#[path = "../../../credprov/src/system_seal.rs"]
mod system_seal;

/// Where registering publishes the machine key's public half, under the provider's
/// class key (so removing the provider removes it too).
const PUBLIC_KEY_VALUE: &str = "UnlockKey";
/// Application event log source for `nectarlink_credprov.dll`'s `%1` message table.
const EVENT_LOG_KEY: &str = r"SYSTEM\CurrentControlSet\Services\EventLog\Application\NectarLink Unlock";
/// `EVENTLOG_ERROR_TYPE | EVENTLOG_WARNING_TYPE | EVENTLOG_INFORMATION_TYPE`.
const EVENT_LOG_TYPES_SUPPORTED: u32 = 7;

pub const REGISTER_ARG: &str = "--register-unlock";
pub const UNREGISTER_ARG: &str = "--unregister-unlock";

/// Which part of the elevated step failed, for the app to log (#567). The app
/// learns it from the exit code alone: nothing is written for it to read,
/// since a file both could reach is one the account that asked could also
/// put there or replace first.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SetupFailure {
    /// The sign-in DLL isn't next to the app in Program Files.
    NotInProgramFiles,
    /// The machine key couldn't be made, opened or protected.
    MachineKey,
    /// The registry couldn't be changed.
    Registry,
}

impl SetupFailure {
    const ALL: [SetupFailure; 3] =
        [SetupFailure::NotInProgramFiles, SetupFailure::MachineKey, SetupFailure::Registry];

    /// The elevated step's exit code. Clear of 0 (done) and 1 (any other failure).
    pub fn exit_code(self) -> u8 {
        match self {
            SetupFailure::NotInProgramFiles => 10,
            SetupFailure::MachineKey => 11,
            SetupFailure::Registry => 12,
        }
    }

    pub fn from_exit_code(code: u32) -> Option<Self> {
        Self::ALL.into_iter().find(|failure| u32::from(failure.exit_code()) == code)
    }

    /// For the log.
    pub fn reason(self) -> &'static str {
        match self {
            SetupFailure::NotInProgramFiles => "the sign-in DLL isn't next to the app in Program Files",
            SetupFailure::MachineKey => "the machine key couldn't be set up",
            SetupFailure::Registry => "the registry couldn't be changed",
        }
    }
}

/// Why the elevated step failed: which part, and what Windows said.
#[derive(Debug)]
pub struct SetupError {
    pub failure: SetupFailure,
    pub detail: String,
}

impl SetupError {
    fn new(failure: SetupFailure, detail: impl Into<String>) -> Self {
        SetupError { failure, detail: detail.into() }
    }
}

impl std::fmt::Display for SetupError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.failure.reason(), self.detail)
    }
}

const CLASSES: &str = r"SOFTWARE\Classes\CLSID";
const PROVIDERS: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Authentication\Credential Providers";
/// `WTS_SESSIONSTATE_LOCK` in `WTSINFOEX_LEVEL1_W::SessionFlags`.
const SESSION_LOCKED: i32 = 0;
/// `WTS_SESSIONSTATE_UNLOCK` in `WTSINFOEX_LEVEL1_W::SessionFlags`.
const SESSION_UNLOCKED: i32 = 1;

fn dll_path() -> Option<PathBuf> {
    Some(std::env::current_exe().ok()?.parent()?.join("nectarlink_credprov.dll"))
}

/// Whether `path` is under Program Files, where only administrators can write.
/// A DLL that LogonUI (SYSTEM) loads from anywhere a user can change would let
/// that user become SYSTEM, so nothing else is ever registered. The virtual
/// camera's DLL, which Windows' camera service loads, is held to the same.
pub(crate) fn protected(path: &Path) -> bool {
    // From Windows, not the environment, which the user can set to anything.
    let Some(base) =
        crate::platform::shortcut::known_folder(&windows::Win32::UI::Shell::FOLDERID_ProgramFiles)
    else {
        return false;
    };
    path.is_file()
        && path.parent().is_some_and(|dir| {
            dir.to_string_lossy().to_lowercase().starts_with(&(base.to_string_lossy().to_lowercase() + "\\"))
        })
}

/// Whether this copy of the app can register the provider: it sits next to
/// it in Program Files ([`protected`]). Not when NectarLink was installed to
/// a folder of its own choosing (#783).
pub fn installed_in_program_files() -> bool {
    dll_path().is_some_and(|dll| protected(&dll))
}

fn reg_string(subkey: &str, name: Option<&str>) -> Option<String> {
    let mut buf = [0u16; 2048];
    let mut size = std::mem::size_of_val(&buf) as u32;
    let name = name.map(HSTRING::from);
    // SAFETY: `buf` and `size` describe a valid buffer.
    let status = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            &HSTRING::from(subkey),
            name.as_ref().map_or(PCWSTR::null(), |n| PCWSTR(n.as_ptr())),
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

/// Whether the credential provider is registered, for this install's DLL.
pub fn is_registered() -> bool {
    let (Some(dll), Some(registered)) =
        (dll_path(), reg_string(&format!(r"{CLASSES}\{CLSID_TEXT}\InprocServer32"), None))
    else {
        return false;
    };
    reg_string(&format!(r"{PROVIDERS}\{CLSID_TEXT}"), None).is_some()
        && PathBuf::from(registered).eq(&dll)
        && protected(&dll)
        && machine_public_key().is_some()
}

/// The machine key's public half, as registering published it.
fn machine_public_key() -> Option<Vec<u8>> {
    let hex = reg_string(&format!(r"{CLASSES}\{CLSID_TEXT}"), Some(PUBLIC_KEY_VALUE))?;
    from_hex(&hex).filter(|key| !key.is_empty())
}

fn to_hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn from_hex(hex: &str) -> Option<Vec<u8>> {
    if !hex.len().is_multiple_of(2) {
        return None;
    }
    (0..hex.len()).step_by(2).map(|i| u8::from_str_radix(hex.get(i..i + 2)?, 16).ok()).collect()
}

trait KeyStore {
    type Key;

    fn open(&mut self) -> Option<Self::Key>;
    fn create(&mut self) -> Result<Self::Key, String>;
    fn read_dacl(&mut self, key: &Self::Key) -> Option<Vec<u8>>;
    fn apply_target_dacl(&mut self, key: &Self::Key) -> Result<(), String>;
    fn restore_dacl(&mut self, key: &Self::Key, dacl: &[u8]);
    fn finalize(&mut self, key: &Self::Key) -> Result<(), String>;
    fn export_public(&mut self, key: &Self::Key) -> Result<Vec<u8>, String>;
    fn delete(&mut self, key: Self::Key);
    fn free(&mut self, key: Self::Key);
}

/// Creates or opens the machine key, ensures its access list restricts access
/// to SYSTEM and administrators, and exports its public half.
///
/// For a new key, the access list is applied before finalizing so the key is
/// never persisted with a wider access list, and the key is deleted if export
/// fails afterwards. For an existing key, the previous access list is saved and
/// restored if export fails after updating it.
fn provision_machine_key<S: KeyStore>(store: &mut S) -> Result<Vec<u8>, String> {
    if let Some(key) = store.open() {
        let previous = store.read_dacl(&key);
        if let Err(err) = store.apply_target_dacl(&key) {
            store.free(key);
            return Err(err);
        }
        return match store.export_public(&key) {
            Ok(public) => {
                store.free(key);
                Ok(public)
            }
            Err(err) => {
                if let Some(prev) = previous {
                    store.restore_dacl(&key, &prev);
                }
                store.free(key);
                Err(err)
            }
        };
    }

    let key = store.create()?;
    if let Err(err) = store.apply_target_dacl(&key) {
        store.free(key);
        return Err(err);
    }
    if let Err(err) = store.finalize(&key) {
        store.free(key);
        return Err(err);
    }
    match store.export_public(&key) {
        Ok(public) => {
            store.free(key);
            Ok(public)
        }
        Err(err) => {
            store.delete(key);
            Err(err)
        }
    }
}

/// Opens the machine key, or makes it: RSA, not exportable, usable only by SYSTEM
/// and administrators. Returns its public half. Run elevated.
fn machine_key_public() -> Result<Vec<u8>, String> {
    use windows::Win32::Security::Cryptography::{
        BCRYPT_RSA_ALGORITHM, BCRYPT_RSAPUBLIC_BLOB, MS_KEY_STORAGE_PROVIDER, NCRYPT_FLAGS, NCRYPT_HANDLE,
        NCRYPT_KEY_HANDLE, NCRYPT_LENGTH_PROPERTY, NCRYPT_MACHINE_KEY_FLAG, NCRYPT_PROV_HANDLE,
        NCRYPT_SILENT_FLAG, NCryptCreatePersistedKey, NCryptDeleteKey, NCryptExportKey, NCryptFinalizeKey,
        NCryptFreeObject, NCryptOpenKey, NCryptOpenStorageProvider, NCryptSetProperty,
    };

    struct CngKeyStore {
        provider: NCRYPT_PROV_HANDLE,
        name: HSTRING,
        flags: NCRYPT_FLAGS,
    }

    impl Drop for CngKeyStore {
        fn drop(&mut self) {
            // SAFETY: `provider` was opened in `machine_key_public` and is freed once here.
            let _ = unsafe { NCryptFreeObject(NCRYPT_HANDLE(self.provider.0)) };
        }
    }

    impl KeyStore for CngKeyStore {
        type Key = NCRYPT_KEY_HANDLE;

        fn open(&mut self) -> Option<Self::Key> {
            let mut key = NCRYPT_KEY_HANDLE::default();
            // SAFETY: valid out pointer; freed by caller via `free` or `delete`.
            unsafe { NCryptOpenKey(self.provider, &mut key, &self.name, Default::default(), self.flags) }
                .ok()
                .map(|()| key)
        }

        fn create(&mut self) -> Result<Self::Key, String> {
            let mut key = NCRYPT_KEY_HANDLE::default();
            // SAFETY: valid out pointer; freed below on error or by caller on success.
            unsafe {
                NCryptCreatePersistedKey(
                    self.provider,
                    &mut key,
                    BCRYPT_RSA_ALGORITHM,
                    &self.name,
                    Default::default(),
                    self.flags,
                )
            }
            .map_err(|e| e.message())?;
            // SAFETY: `key` is open and the byte slice outlives the call.
            if let Err(e) = unsafe {
                NCryptSetProperty(
                    NCRYPT_HANDLE(key.0),
                    NCRYPT_LENGTH_PROPERTY,
                    &system_seal::KEY_BITS.to_le_bytes(),
                    NCRYPT_FLAGS(0),
                )
            } {
                // SAFETY: `key` was created above and not finalized.
                let _ = unsafe { NCryptFreeObject(NCRYPT_HANDLE(key.0)) };
                return Err(e.message());
            }
            Ok(key)
        }

        fn read_dacl(&mut self, key: &Self::Key) -> Option<Vec<u8>> {
            read_key_dacl(*key)
        }

        fn apply_target_dacl(&mut self, key: &Self::Key) -> Result<(), String> {
            only_system_and_admins(*key)
        }

        fn restore_dacl(&mut self, key: &Self::Key, dacl: &[u8]) {
            let _ = set_key_dacl(*key, dacl);
        }

        fn finalize(&mut self, key: &Self::Key) -> Result<(), String> {
            // SAFETY: `key` is an open unfinalized persisted key.
            unsafe { NCryptFinalizeKey(*key, NCRYPT_SILENT_FLAG) }.map_err(|e| e.message())
        }

        fn export_public(&mut self, key: &Self::Key) -> Result<Vec<u8>, String> {
            let mut len = 0u32;
            // SAFETY: size query against a valid finalized key handle.
            unsafe {
                NCryptExportKey(*key, None, BCRYPT_RSAPUBLIC_BLOB, None, None, &mut len, NCRYPT_FLAGS(0))
            }
            .map_err(|e| e.message())?;
            let mut public = vec![0u8; len as usize];
            // SAFETY: `public` has `len` bytes for the exported public key blob.
            unsafe {
                NCryptExportKey(
                    *key,
                    None,
                    BCRYPT_RSAPUBLIC_BLOB,
                    None,
                    Some(public.as_mut_slice()),
                    &mut len,
                    NCRYPT_FLAGS(0),
                )
            }
            .map_err(|e| e.message())?;
            public.truncate(len as usize);
            Ok(public)
        }

        fn delete(&mut self, key: Self::Key) {
            // SAFETY: `key` is an open handle; `NCryptDeleteKey` frees it on success.
            if unsafe { NCryptDeleteKey(key, NCRYPT_SILENT_FLAG.0) }.is_err() {
                // SAFETY: `NCryptDeleteKey` leaves the handle open if deletion fails.
                let _ = unsafe { NCryptFreeObject(NCRYPT_HANDLE(key.0)) };
            }
        }

        fn free(&mut self, key: Self::Key) {
            // SAFETY: `key` is an open handle freed once here.
            let _ = unsafe { NCryptFreeObject(NCRYPT_HANDLE(key.0)) };
        }
    }

    let mut provider = NCRYPT_PROV_HANDLE::default();
    // SAFETY: valid out pointer; owned and freed by `CngKeyStore`.
    unsafe { NCryptOpenStorageProvider(&mut provider, MS_KEY_STORAGE_PROVIDER, 0) }
        .map_err(|e| e.message())?;
    let mut store = CngKeyStore {
        provider,
        name: HSTRING::from(system_seal::KEY_NAME),
        flags: NCRYPT_MACHINE_KEY_FLAG | NCRYPT_SILENT_FLAG,
    };
    provision_machine_key(&mut store).map_err(|_| "couldn't make the unlock key".into())
}

/// Reads the current DACL security descriptor bytes of `key`, if available.
fn read_key_dacl(key: windows::Win32::Security::Cryptography::NCRYPT_KEY_HANDLE) -> Option<Vec<u8>> {
    use windows::Win32::Security::{
        Cryptography::{
            NCRYPT_HANDLE, NCRYPT_SECURITY_DESCR_PROPERTY, NCRYPT_SILENT_FLAG, NCryptGetProperty,
        },
        DACL_SECURITY_INFORMATION, OBJECT_SECURITY_INFORMATION,
    };
    let flags = OBJECT_SECURITY_INFORMATION(DACL_SECURITY_INFORMATION.0 | NCRYPT_SILENT_FLAG.0);
    let mut len = 0u32;
    // SAFETY: size query against a valid key handle.
    unsafe { NCryptGetProperty(NCRYPT_HANDLE(key.0), NCRYPT_SECURITY_DESCR_PROPERTY, None, &mut len, flags) }
        .ok()?;
    if len == 0 {
        return None;
    }
    let mut buf = vec![0u8; len as usize];
    // SAFETY: `buf` has `len` bytes for the self-relative security descriptor.
    unsafe {
        NCryptGetProperty(
            NCRYPT_HANDLE(key.0),
            NCRYPT_SECURITY_DESCR_PROPERTY,
            Some(buf.as_mut_slice()),
            &mut len,
            flags,
        )
    }
    .ok()?;
    buf.truncate(len as usize);
    Some(buf)
}

/// Applies raw self-relative DACL security descriptor `bytes` to `key`.
fn set_key_dacl(
    key: windows::Win32::Security::Cryptography::NCRYPT_KEY_HANDLE,
    bytes: &[u8],
) -> Result<(), String> {
    use windows::Win32::Security::{
        Cryptography::{
            NCRYPT_FLAGS, NCRYPT_HANDLE, NCRYPT_SECURITY_DESCR_PROPERTY, NCRYPT_SILENT_FLAG,
            NCryptSetProperty,
        },
        DACL_SECURITY_INFORMATION,
    };
    // SAFETY: `bytes` outlives the call.
    unsafe {
        NCryptSetProperty(
            NCRYPT_HANDLE(key.0),
            NCRYPT_SECURITY_DESCR_PROPERTY,
            bytes,
            NCRYPT_FLAGS(DACL_SECURITY_INFORMATION.0) | NCRYPT_SILENT_FLAG,
        )
    }
    .map_err(|e| e.message())
}

/// Lets only SYSTEM and administrators use `key`.
fn only_system_and_admins(
    key: windows::Win32::Security::Cryptography::NCRYPT_KEY_HANDLE,
) -> Result<(), String> {
    let sddl = HSTRING::from("D:P(A;;GA;;;SY)(A;;GA;;;BA)");
    let mut descriptor = PSECURITY_DESCRIPTOR::default();
    let mut size = 0u32;
    // SAFETY: `descriptor` is freed with LocalFree below.
    unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            &sddl,
            SDDL_REVISION_1,
            &mut descriptor,
            Some(&mut size),
        )
    }
    .map_err(|e| e.message())?;
    // SAFETY: `descriptor` is `size` bytes, self-relative, alive until LocalFree.
    let bytes = unsafe { std::slice::from_raw_parts(descriptor.0.cast::<u8>(), size as usize) };
    let set = set_key_dacl(key, bytes);
    // SAFETY: allocated by ConvertStringSecurityDescriptorToSecurityDescriptorW.
    unsafe { LocalFree(Some(HLOCAL(descriptor.0))) };
    set
}

/// Deletes the machine key, if there is one. Run elevated.
fn delete_machine_key() {
    use windows::Win32::Security::Cryptography::{
        MS_KEY_STORAGE_PROVIDER, NCRYPT_HANDLE, NCRYPT_KEY_HANDLE, NCRYPT_MACHINE_KEY_FLAG,
        NCRYPT_PROV_HANDLE, NCRYPT_SILENT_FLAG, NCryptDeleteKey, NCryptFreeObject, NCryptOpenKey,
        NCryptOpenStorageProvider,
    };
    let mut provider = NCRYPT_PROV_HANDLE::default();
    // SAFETY: valid out pointer; freed below.
    if unsafe { NCryptOpenStorageProvider(&mut provider, MS_KEY_STORAGE_PROVIDER, 0) }.is_err() {
        return;
    }
    let mut key = NCRYPT_KEY_HANDLE::default();
    let flags = NCRYPT_MACHINE_KEY_FLAG | NCRYPT_SILENT_FLAG;
    let name = HSTRING::from(system_seal::KEY_NAME);
    // SAFETY: valid out pointer; deleting the key frees it.
    if unsafe { NCryptOpenKey(provider, &mut key, &name, Default::default(), flags) }.is_ok() {
        // SAFETY: `key` is open; deleting frees it.
        let _ = unsafe { NCryptDeleteKey(key, NCRYPT_SILENT_FLAG.0) };
    }
    // SAFETY: opened above.
    let _ = unsafe { NCryptFreeObject(NCRYPT_HANDLE(provider.0)) };
}

/// Registers the credential provider (run elevated, with [`REGISTER_ARG`]).
pub fn register_hklm() -> Result<(), SetupError> {
    let dll = dll_path().ok_or_else(|| {
        SetupError::new(SetupFailure::NotInProgramFiles, "can't find nectarlink_credprov.dll")
    })?;
    if !protected(&dll) {
        return Err(SetupError::new(
            SetupFailure::NotInProgramFiles,
            format!("{} isn't in Program Files; not registering it", dll.display()),
        ));
    }
    let dll = dll.to_string_lossy();
    let public = to_hex(&machine_key_public().map_err(|e| SetupError::new(SetupFailure::MachineKey, e))?);
    let class = format!(r"{CLASSES}\{CLSID_TEXT}");
    let registry = |e: String| SetupError::new(SetupFailure::Registry, e);
    crate::platform::vcam::create_and_set(
        HKEY_LOCAL_MACHINE,
        &class,
        &[(None, "NectarLink unlock with phone"), (Some(PUBLIC_KEY_VALUE), &public)],
    )
    .map_err(registry)?;
    crate::platform::vcam::create_and_set(
        HKEY_LOCAL_MACHINE,
        &format!(r"{class}\InprocServer32"),
        &[(None, dll.as_ref()), (Some("ThreadingModel"), "Apartment")],
    )
    .map_err(registry)?;
    crate::platform::vcam::create_and_set(
        HKEY_LOCAL_MACHINE,
        &format!(r"{PROVIDERS}\{CLSID_TEXT}"),
        &[(None, "NectarLink")],
    )
    .map_err(registry)?;
    register_event_source(dll.as_ref()).map_err(registry)
}

/// Points Event Viewer's "NectarLink Unlock" source at `dll`'s message table so
/// log entries show our text without the "description cannot be found" prefix.
/// Setup writes this too; doing it here keeps it registered even when the
/// provider is enabled without re-running the installer. Left in place on
/// `unregister_hklm` so past Event Viewer entries stay readable until uninstall.
fn register_event_source(dll: &str) -> Result<(), String> {
    let mut hkey = HKEY::default();
    // SAFETY: creates or opens the HKLM event source key; closed below.
    let status = unsafe {
        RegCreateKeyExW(
            HKEY_LOCAL_MACHINE,
            &HSTRING::from(EVENT_LOG_KEY),
            Some(0),
            PCWSTR::null(),
            REG_OPTION_NON_VOLATILE,
            KEY_WRITE,
            None,
            &mut hkey,
            None,
        )
    };
    if status != ERROR_SUCCESS {
        return Err(format!("RegCreateKeyExW({EVENT_LOG_KEY}) failed: {}", status.0));
    }
    let res = (|| {
        let bytes: Vec<u8> =
            dll.encode_utf16().chain(std::iter::once(0)).flat_map(u16::to_le_bytes).collect();
        // SAFETY: `hkey` is open; `bytes` is a NUL-terminated UTF-16LE string for REG_EXPAND_SZ.
        let status = unsafe {
            RegSetValueExW(hkey, &HSTRING::from("EventMessageFile"), Some(0), REG_EXPAND_SZ, Some(&bytes))
        };
        if status != ERROR_SUCCESS {
            return Err(format!("RegSetValueExW(EventMessageFile) failed: {}", status.0));
        }
        let types = EVENT_LOG_TYPES_SUPPORTED.to_le_bytes();
        // SAFETY: `hkey` is open; `types` is a 4-byte little-endian REG_DWORD.
        let status = unsafe {
            RegSetValueExW(hkey, &HSTRING::from("TypesSupported"), Some(0), REG_DWORD, Some(&types))
        };
        if status != ERROR_SUCCESS {
            return Err(format!("RegSetValueExW(TypesSupported) failed: {}", status.0));
        }
        Ok(())
    })();
    // SAFETY: `hkey` was opened above.
    unsafe {
        let _ = RegCloseKey(hkey);
    }
    res
}

/// A local, paired phone requested a fresh biometric prompt. No credential is held here.
static PHONE_REQUEST: Mutex<Option<(DeviceId, Instant)>> = Mutex::new(None);

fn phone_request_ready(session: u32) -> bool {
    UNLOCKED_SINCE_START.load(Ordering::SeqCst) && session_locked(session)
}

/// A local, paired phone asks to unlock: notes the request for the lock
/// screen, or says which check failed. The checks are those of
/// [`phone_request_ready`] and [`requested_phone`], plus this phone being
/// enrolled and no other request waiting.
pub(crate) fn request_from_phone(phone: DeviceId) -> Result<(), FromPhoneRefusal> {
    let state = this_session().map(|session| session_info(session).0);
    from_phone_check(
        state,
        enrolled_with(phone),
        SERVING.load(Ordering::SeqCst),
        UNLOCKED_SINCE_START.load(Ordering::SeqCst),
    )?;
    let Ok(mut request) = PHONE_REQUEST.lock() else { return Err(FromPhoneRefusal::NotReady) };
    let now = Instant::now();
    if request.is_some_and(|(_, expires)| now < expires) {
        return Err(FromPhoneRefusal::Busy);
    }
    *request = Some((phone, now + Duration::from_secs(10)));
    Ok(())
}

/// Which check a phone's request fails, in the order that tells the user the
/// most: no point typing the password on a PC that isn't locked, or one that
/// isn't set up for this phone. Every check must pass for `Ok`; a session
/// Windows says nothing about is never taken as locked.
fn from_phone_check(
    state: Option<SessionState>,
    enrolled: bool,
    serving: bool,
    unlocked_since_start: bool,
) -> Result<(), FromPhoneRefusal> {
    match state {
        None | Some(SessionState::Unknown) => Err(FromPhoneRefusal::NotReady),
        Some(SessionState::Unlocked) => Err(FromPhoneRefusal::NotLocked),
        Some(SessionState::Locked) if !enrolled => Err(FromPhoneRefusal::NotEnrolled),
        Some(SessionState::Locked) if !serving => Err(FromPhoneRefusal::NotReady),
        Some(SessionState::Locked) if !unlocked_since_start => Err(FromPhoneRefusal::PasswordFirst),
        Some(SessionState::Locked) => Ok(()),
    }
}

fn requested_phone(session: u32, take: bool) -> Option<DeviceId> {
    let mut request = PHONE_REQUEST.lock().ok()?;
    if !phone_request_ready(session) || request.is_some_and(|(_, expires)| Instant::now() >= expires) {
        *request = None;
    }
    let (phone, _) = (*request)?;
    if take {
        *request = None;
    }
    Some(phone)
}

/// Removes the credential provider (run elevated, with [`UNREGISTER_ARG`]; the
/// uninstaller does it too).
pub fn unregister_hklm() -> Result<(), SetupError> {
    delete_machine_key();
    for subkey in [format!(r"{PROVIDERS}\{CLSID_TEXT}"), format!(r"{CLASSES}\{CLSID_TEXT}")] {
        // SAFETY: deleting a key by name.
        let status = unsafe { RegDeleteTreeW(HKEY_LOCAL_MACHINE, &HSTRING::from(subkey.as_str())) };
        if status != ERROR_SUCCESS && status != ERROR_FILE_NOT_FOUND && status != ERROR_PATH_NOT_FOUND {
            return Err(SetupError::new(
                SetupFailure::Registry,
                format!("RegDeleteTreeW({subkey}) failed: {}", status.0),
            ));
        }
    }
    Ok(())
}

// ---- Who is signed in ----

/// The signed-in user's security identifier.
pub fn current_user_sid() -> Option<String> {
    let mut token = HANDLE::default();
    // SAFETY: this process's pseudo handle; the token is closed below.
    unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) }.ok()?;
    let mut buf = vec![0u8; 256];
    let mut len = 0u32;
    // SAFETY: `buf` has `buf.len()` bytes.
    let ok = unsafe {
        GetTokenInformation(token, TokenUser, Some(buf.as_mut_ptr().cast()), buf.len() as u32, &mut len)
    };
    // SAFETY: opened above, closed once.
    let _ = unsafe { CloseHandle(token) };
    ok.ok()?;
    // SAFETY: GetTokenInformation filled `buf` with a TOKEN_USER.
    let user = unsafe { std::ptr::read_unaligned(buf.as_ptr().cast::<TOKEN_USER>()) };
    let mut text = PWSTR::null();
    // SAFETY: the SID points into `buf`, still alive; `text` is freed below.
    unsafe { ConvertSidToStringSidW(user.User.Sid, &mut text) }.ok()?;
    // SAFETY: a valid string from ConvertSidToStringSidW.
    let sid = unsafe { text.to_string() }.ok();
    // SAFETY: allocated by ConvertSidToStringSidW with LocalAlloc.
    unsafe { LocalFree(Some(HLOCAL(text.0.cast()))) };
    sid
}

fn user_name(format: EXTENDED_NAME_FORMAT) -> Option<String> {
    let mut buf = [0u16; 512];
    let mut len = buf.len() as u32;
    // SAFETY: `buf` and `len` describe a valid buffer.
    (unsafe { GetUserNameExW(format, Some(PWSTR(buf.as_mut_ptr())), &mut len) } != 0).then_some(())?;
    Some(String::from_utf16_lossy(&buf[..len as usize])).filter(|s| !s.is_empty())
}

/// The name the phone shows: the account's display name, or `PC\user`.
pub fn current_user_name() -> String {
    user_name(NameDisplay)
        .or_else(|| user_name(NameSamCompatible))
        .or_else(|| std::env::var("USERNAME").ok())
        .unwrap_or_default()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LogonOutcome {
    Success,
    WrongPassword,
    Unavailable,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PasswordVerdict {
    Accepted,
    Rejected,
    Unknown,
}

/// What a set of logon attempts says about a password. A Microsoft account's
/// password can be refused for a network logon yet accepted for an interactive
/// one, so one `ERROR_LOGON_FAILURE` is not enough to call it wrong.
fn password_verdict(outcomes: &[LogonOutcome]) -> PasswordVerdict {
    let mut wrong = false;
    let mut unavailable = false;
    for outcome in outcomes {
        match outcome {
            LogonOutcome::Success => return PasswordVerdict::Accepted,
            LogonOutcome::WrongPassword => wrong = true,
            LogonOutcome::Unavailable => unavailable = true,
        }
    }
    if wrong && !unavailable { PasswordVerdict::Rejected } else { PasswordVerdict::Unknown }
}

/// Checks `password` with Windows for the signed-in user. `Ok(false)` when
/// it's wrong; `Err` when Windows couldn't say (the lock screen will).
pub fn password_ok(password: &str) -> Result<bool, String> {
    let qualified = user_name(NameSamCompatible).ok_or("can't tell who's signed in")?;
    let (domain, user) = wire::split_qualified(&qualified);
    let (domain, user) = (HSTRING::from(domain), HSTRING::from(user));
    let mut wide = Vec::with_capacity(password.len() + 1);
    wide.extend(password.encode_utf16());
    wide.push(0);
    let mut last = String::new();
    let mut outcomes = Vec::new();
    // A network check first (no session made); Microsoft accounts may only take
    // an interactive one.
    for kind in [LOGON32_LOGON_NETWORK, LOGON32_LOGON_INTERACTIVE] {
        let mut token = HANDLE::default();
        // SAFETY: NUL-terminated strings that outlive the call; the token is closed.
        let result = unsafe {
            LogonUserW(&user, &domain, PCWSTR(wide.as_ptr()), kind, LOGON32_PROVIDER_DEFAULT, &mut token)
        };
        match result {
            Ok(()) => {
                // SAFETY: a token LogonUserW returned.
                let _ = unsafe { CloseHandle(token) };
                outcomes.push(LogonOutcome::Success);
                break;
            }
            Err(e) if e.code() == ERROR_LOGON_FAILURE.to_hresult() => {
                outcomes.push(LogonOutcome::WrongPassword);
            }
            Err(e) => {
                last = e.message();
                outcomes.push(LogonOutcome::Unavailable);
            }
        }
    }
    wire::wipe_u16(&mut wide);
    match password_verdict(&outcomes) {
        PasswordVerdict::Accepted => Ok(true),
        PasswordVerdict::Rejected => Ok(false),
        PasswordVerdict::Unknown => Err(last),
    }
}

// ---- The pipe the credential provider asks on ----

fn this_session() -> Option<u32> {
    let mut session = 0;
    // SAFETY: valid out pointer.
    unsafe { ProcessIdToSessionId(GetCurrentProcessId(), &mut session) }.ok()?;
    Some(session)
}

/// What Windows says about a session's lock.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SessionState {
    Locked,
    Unlocked,
    /// Windows didn't say (the call failed, or `WTS_SESSIONSTATE_UNKNOWN`).
    Unknown,
}

/// A session's lock state and logon time (a FILETIME, 0 when Windows has none).
fn session_info(session: u32) -> (SessionState, i64) {
    let mut info = PWSTR::null();
    let mut len = 0u32;
    // SAFETY: Windows allocates `info`, freed with WTSFreeMemory below.
    if unsafe {
        WTSQuerySessionInformationW(
            Some(WTS_CURRENT_SERVER_HANDLE),
            session,
            WTSSessionInfoEx,
            &mut info,
            &mut len,
        )
    }
    .is_err()
    {
        return (SessionState::Unknown, 0);
    }
    let level1 = if (len as usize) >= std::mem::size_of::<WTSINFOEXW>() {
        // SAFETY: Windows filled `info` with a WTSINFOEXW of at least that size.
        let ex = unsafe { std::ptr::read_unaligned(info.0.cast::<WTSINFOEXW>()) };
        // SAFETY: level 1 is the only level Windows returns; its fields are plain
        // integers, valid for any bytes, and kept only when the level says 1.
        (ex.Level == 1).then_some(unsafe { ex.Data.WTSInfoExLevel1 })
    } else {
        None
    };
    // SAFETY: allocated by WTSQuerySessionInformationW.
    unsafe { WTSFreeMemory(info.0.cast()) };
    let Some(level1) = level1 else {
        return (SessionState::Unknown, 0);
    };
    let state = match level1.SessionFlags {
        SESSION_LOCKED => SessionState::Locked,
        SESSION_UNLOCKED => SessionState::Unlocked,
        _ => SessionState::Unknown,
    };
    (state, level1.LogonTime)
}

/// One of a session's strings, such as its user's name.
fn session_string(session: u32, class: WTS_INFO_CLASS) -> Option<String> {
    let mut buf = PWSTR::null();
    let mut len = 0u32;
    // SAFETY: Windows allocates `buf`, freed with WTSFreeMemory below.
    unsafe {
        WTSQuerySessionInformationW(Some(WTS_CURRENT_SERVER_HANDLE), session, class, &mut buf, &mut len)
    }
    .ok()?;
    // SAFETY: a NUL-terminated string Windows returned.
    let s = unsafe { buf.to_string() }.ok();
    // SAFETY: allocated by WTSQuerySessionInformationW.
    unsafe { WTSFreeMemory(buf.0.cast()) };
    s.filter(|s| !s.is_empty())
}

/// `DOMAIN\user` of the account signed in to `session`, the account the lock
/// screen's tile is for.
fn session_account(session: u32) -> Option<String> {
    let user = session_string(session, WTSUserName)?;
    Some(match session_string(session, WTSDomainName) {
        Some(domain) => format!(r"{domain}\{user}"),
        None => user,
    })
}

/// Whether two `DOMAIN\user` names are the same account, as Windows compares
/// them (without case).
fn same_account(a: &str, b: &str) -> bool {
    a.to_lowercase() == b.to_lowercase()
}

fn session_locked(session: u32) -> bool {
    session_info(session).0 == SessionState::Locked
}

/// This app's own session: `Some(true)` locked, `Some(false)` unlocked,
/// `None` when Windows doesn't say (#1160).
pub fn this_session_lock_state() -> Option<bool> {
    match session_info(this_session()?).0 {
        SessionState::Locked => Some(true),
        SessionState::Unlocked => Some(false),
        SessionState::Unknown => None,
    }
}

/// Whether Windows says this app's own session is locked: the lock screen,
/// rather than a UAC prompt, holds the secure desktop.
pub fn this_session_locked() -> bool {
    this_session().is_some_and(session_locked)
}

/// Whether the pipe's client is LogonUI in `session`: running as SYSTEM (as
/// the pipe's ACL already demands), in this session, from `logonui.exe`. This
/// app runs as the user, so it can't open LogonUI's process to read its path;
/// it reads the client's token while impersonating it at identification level
/// (all the credential provider allows) instead. Call after reading from the
/// pipe: Windows impersonates a client only once it has written.
fn is_logonui(pipe: HANDLE, pid: u32, session: u32) -> bool {
    // From the pipe, not the process: asking for a SYSTEM process's session
    // needs a handle to it, which this app can't have.
    let mut their_session = u32::MAX;
    // SAFETY: a connected server handle and a valid out pointer.
    if unsafe { GetNamedPipeClientSessionId(pipe, &mut their_session) }.is_err() || their_session != session {
        tracing::warn!("unlock pipe: the caller is in another session");
        return false;
    }
    if !client_is_system(pipe) {
        tracing::warn!("unlock pipe: the caller isn't SYSTEM");
        return false;
    }
    if !process_name(pid).is_some_and(|name| name.eq_ignore_ascii_case("logonui.exe")) {
        tracing::warn!("unlock pipe: the caller isn't LogonUI");
        return false;
    }
    true
}

/// Whether the pipe's client runs as SYSTEM.
fn client_is_system(pipe: HANDLE) -> bool {
    // SAFETY: a connected pipe the client has written to; reverted below.
    if unsafe { ImpersonateNamedPipeClient(pipe) }.is_err() {
        return false;
    }
    let mut token = HANDLE::default();
    // SAFETY: this thread's impersonation token, read as the app itself.
    let opened = unsafe { OpenThreadToken(GetCurrentThread(), TOKEN_QUERY, true, &mut token) };
    // SAFETY: ends the impersonation started above, whatever happened.
    let reverted = unsafe { RevertToSelf() };
    if reverted.is_err() {
        // Never carry on as someone else.
        std::process::abort();
    }
    if opened.is_err() {
        return false;
    }
    let mut buf = [0u8; 256];
    let mut len = 0u32;
    // SAFETY: `buf` is large enough for a TOKEN_USER and its SID.
    let read = unsafe {
        GetTokenInformation(token, TokenUser, Some(buf.as_mut_ptr().cast()), buf.len() as u32, &mut len)
    };
    // SAFETY: opened above.
    let _ = unsafe { CloseHandle(token) };
    if read.is_err() {
        return false;
    }
    // SAFETY: Windows filled `buf` with a TOKEN_USER.
    let user = unsafe { std::ptr::read_unaligned(buf.as_ptr().cast::<TOKEN_USER>()) };
    // SAFETY: the SID points into `buf`, still alive.
    unsafe { IsWellKnownSid(user.User.Sid, WinLocalSystemSid) }.as_bool()
}

/// The file name of process `pid`'s program, without opening the process.
fn process_name(pid: u32) -> Option<String> {
    // SAFETY: a snapshot handle, closed below.
    let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) }.ok()?;
    let mut entry =
        PROCESSENTRY32W { dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
    let mut name = None;
    // SAFETY: `entry` is a valid, sized PROCESSENTRY32W.
    let mut more = unsafe { Process32FirstW(snapshot, &mut entry) }.is_ok();
    while more {
        if entry.th32ProcessID == pid {
            let len = entry.szExeFile.iter().position(|&c| c == 0).unwrap_or(entry.szExeFile.len());
            name = Some(String::from_utf16_lossy(&entry.szExeFile[..len]));
            break;
        }
        // SAFETY: as above.
        more = unsafe { Process32NextW(snapshot, &mut entry) }.is_ok();
    }
    // SAFETY: opened above.
    let _ = unsafe { CloseHandle(snapshot) };
    name
}

static SERVING: AtomicBool = AtomicBool::new(false);

/// Whether this session has been unlocked, or was unlocked, since NectarLink started.
/// Windows can sign in by itself after an update and lock the session ("use my
/// sign-in info to finish setting up"); then nobody has typed the password since
/// the restart, and the phone mustn't stand in for it (ADR 0009: a restart always
/// asks for the real password).
static UNLOCKED_SINCE_START: AtomicBool = AtomicBool::new(false);

/// Notes whether the session is unlocked now; while it isn't, checks again every
/// few seconds until it is. Only Windows saying "unlocked" counts: a session
/// whose state can't be read is treated as locked.
///
/// A NectarLink restart inside the same Windows logon (an update installed
/// while the PC was locked, a crash) isn't a Windows restart, so a logon that
/// was already unlocked is noted in [`LOGON_MARKER`] and taken as unlocked again.
fn watch_first_unlock(session: u32, user: &str) {
    let (state, logon) = session_info(session);
    if state == SessionState::Unlocked {
        return unlocked(session, logon, user);
    }
    if state == SessionState::Locked && same_logon_as_before(session, logon, user) {
        return;
    }
    // One watcher is enough: the pipe starting over while the session stays
    // locked mustn't add another each time (#1222).
    static WATCHING: AtomicBool = AtomicBool::new(false);
    if WATCHING.swap(true, Ordering::SeqCst) {
        return;
    }
    struct Watching;
    impl Drop for Watching {
        fn drop(&mut self) {
            WATCHING.store(false, Ordering::SeqCst);
        }
    }
    let user = user.to_owned();
    let mut looked = state == SessionState::Locked;
    let watching = Watching;
    let _ = std::thread::Builder::new().name("unlock-first".into()).spawn(move || {
        // Ends the watch however the thread ends, or with the closure if it never starts.
        let _watching = watching;
        loop {
            std::thread::sleep(std::time::Duration::from_secs(2));
            let (state, logon) = session_info(session);
            if state == SessionState::Unlocked {
                return unlocked(session, logon, &user);
            }
            // Windows couldn't say at first: look for the note once it can.
            if state == SessionState::Locked && !looked {
                looked = true;
                if same_logon_as_before(session, logon, &user) {
                    return;
                }
            }
        }
    });
}

/// Whether this locked session was unlocked earlier in the same logon, before
/// NectarLink restarted; if so, it counts as unlocked now.
fn same_logon_as_before(session: u32, logon: i64, user: &str) -> bool {
    if !read_marker().is_some_and(|marker| marker_accepted(&marker, session, logon, user)) {
        return false;
    }
    tracing::info!("unlock: same logon as before the restart");
    UNLOCKED_SINCE_START.store(true, Ordering::SeqCst);
    true
}

/// The session was seen unlocked: noted for this app and for this logon.
fn unlocked(session: u32, logon: i64, user: &str) {
    UNLOCKED_SINCE_START.store(true, Ordering::SeqCst);
    if !should_record(SessionState::Unlocked, logon) {
        return;
    }
    let (parent, child, value) = LOGON_MARKER;
    if let Err(error) =
        write_volatile(HKEY_CURRENT_USER, parent, child, value, &marker_text(session, logon, user))
    {
        tracing::warn!(%error, "unlock: couldn't note this logon as unlocked");
    }
}

/// Where an unlocked logon is noted, under `HKEY_CURRENT_USER`: a key, a
/// volatile key under it (gone at sign-out and at a restart, with nothing to
/// clean up) and the value. The app runs as a plain Win32 app even with its
/// package identity, so this is the user's real registry.
const LOGON_MARKER: (&str, &str, &str) = (r"Software\Nectarlink", "Volatile", "UnlockedLogon");

/// Only a positive "unlocked" with a real logon time is noted: an error or an
/// unknown state must not turn the password-first rule off for a whole logon.
fn should_record(state: SessionState, logon: i64) -> bool {
    state == SessionState::Unlocked && logon > 0
}

/// The note for an unlocked logon: the session, its logon time and the user's
/// SID. No secret: no password, key or token.
fn marker_text(session: u32, logon: i64, user: &str) -> String {
    format!("v1;{session};{logon};{user}")
}

/// Whether `marker` says this exact logon (session, logon time and user) was
/// unlocked. Anything else, another format included, doesn't count.
fn marker_accepted(marker: &str, session: u32, logon: i64, user: &str) -> bool {
    logon > 0 && !user.is_empty() && marker == marker_text(session, logon, user)
}

fn read_marker() -> Option<String> {
    let (parent, child, value) = LOGON_MARKER;
    crate::platform::reg_string(HKEY_CURRENT_USER, &format!(r"{parent}\{child}"), value)
}

/// Sets `value` to `data` in `root\parent\child`, where `child` is a volatile
/// key. `REG_OPTION_VOLATILE` is ignored for a key that already exists, which
/// may not be volatile, so an existing one is deleted and made again.
fn write_volatile(root: HKEY, parent: &str, child: &str, value: &str, data: &str) -> Result<(), String> {
    // The parent is a normal key: a volatile one can't hold normal keys.
    let (parent_key, _) = create_key(root, parent, REG_OPTION_NON_VOLATILE)?;
    let result = (|| {
        let (mut key, disposition) = create_key(parent_key, child, REG_OPTION_VOLATILE)?;
        if disposition != REG_CREATED_NEW_KEY {
            close_key(key);
            // SAFETY: a live key handle and a valid wide string.
            let status = unsafe { RegDeleteTreeW(parent_key, &HSTRING::from(child)) };
            if status != ERROR_SUCCESS {
                return Err(format!("RegDeleteTreeW({child}) failed: {}", status.0));
            }
            let (again, disposition) = create_key(parent_key, child, REG_OPTION_VOLATILE)?;
            if disposition != REG_CREATED_NEW_KEY {
                close_key(again);
                return Err(format!("{child} came back before it could be made volatile"));
            }
            key = again;
        }
        let mut wide: Vec<u16> = data.encode_utf16().collect();
        wide.push(0);
        // SAFETY: `wide` outlives the call; the byte view covers exactly it.
        let bytes = unsafe { std::slice::from_raw_parts(wide.as_ptr().cast::<u8>(), wide.len() * 2) };
        // SAFETY: a live key handle, a valid name and a REG_SZ buffer.
        let status = unsafe { RegSetValueExW(key, &HSTRING::from(value), Some(0), REG_SZ, Some(bytes)) };
        close_key(key);
        if status != ERROR_SUCCESS {
            return Err(format!("RegSetValueExW({value}) failed: {}", status.0));
        }
        Ok(())
    })();
    close_key(parent_key);
    result
}

fn create_key(
    root: HKEY,
    subkey: &str,
    options: REG_OPEN_CREATE_OPTIONS,
) -> Result<(HKEY, REG_CREATE_KEY_DISPOSITION), String> {
    let mut key = HKEY::default();
    let mut disposition = REG_CREATE_KEY_DISPOSITION::default();
    // SAFETY: valid out pointers; the caller closes the key.
    let status = unsafe {
        RegCreateKeyExW(
            root,
            &HSTRING::from(subkey),
            Some(0),
            PCWSTR::null(),
            options,
            KEY_WRITE,
            None,
            &mut key,
            Some(&mut disposition),
        )
    };
    if status != ERROR_SUCCESS {
        return Err(format!("RegCreateKeyExW({subkey}) failed: {}", status.0));
    }
    Ok((key, disposition))
}

fn close_key(key: HKEY) {
    // SAFETY: a key from create_key, closed once.
    let _ = unsafe { RegCloseKey(key) };
}

/// Starts serving the unlock pipe if the credential provider is registered, the
/// signed-in user is set up with a phone, and it isn't served yet. The lock screen
/// offers the tile only while the pipe is served, so other accounts on this PC,
/// and this one before setting up, never see it.
pub fn serve() {
    if !is_registered() || !enrolled_with_any() || SERVING.swap(true, Ordering::SeqCst) {
        return;
    }
    let started = std::thread::Builder::new().name("unlock-pipe".into()).spawn(|| {
        if let Err(e) = run_pipe() {
            tracing::warn!(error = %e, "unlock pipe stopped");
        }
        SERVING.store(false, Ordering::SeqCst);
    });
    if started.is_err() {
        SERVING.store(false, Ordering::SeqCst);
    }
}

struct Pipe(HANDLE);

impl Drop for Pipe {
    fn drop(&mut self) {
        // SAFETY: owned here, closed once.
        let _ = unsafe { CloseHandle(self.0) };
    }
}

fn run_pipe() -> Result<(), String> {
    let session = this_session().ok_or("no session")?;
    let user = current_user_sid().ok_or("no user")?;
    // Only SYSTEM (LogonUI) may open it: never the user's own processes, so
    // nothing running as the user can ask for the password. OWNER RIGHTS keeps
    // the user, who owns it, from changing that: an owner may otherwise always
    // rewrite the access list.
    let sddl = HSTRING::from("D:P(A;;GA;;;SY)(A;;RC;;;OW)");
    let mut descriptor = PSECURITY_DESCRIPTOR::default();
    // SAFETY: `descriptor` is freed with LocalFree below.
    unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(&sddl, SDDL_REVISION_1, &mut descriptor, None)
    }
    .map_err(|e| e.message())?;
    let attributes = SECURITY_ATTRIBUTES {
        nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: descriptor.0,
        bInheritHandle: false.into(),
    };
    let instance = rand::random::<u128>();
    let name = HSTRING::from(wire::pipe_name(session, instance));
    // First instance only: if anything else made a pipe by this name, don't
    // share it. One instance: one unlock at a time.
    // SAFETY: `attributes` and `name` outlive the call; the handle is owned by `Pipe`.
    let pipe = unsafe {
        CreateNamedPipeW(
            &name,
            PIPE_ACCESS_DUPLEX | FILE_FLAG_FIRST_PIPE_INSTANCE,
            PIPE_TYPE_MESSAGE | PIPE_READMODE_MESSAGE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
            1,
            4096,
            4096,
            0,
            Some(&attributes),
        )
    };
    // SAFETY: allocated by ConvertStringSecurityDescriptorToSecurityDescriptorW.
    unsafe { LocalFree(Some(HLOCAL(descriptor.0))) };
    if pipe.is_invalid() {
        let error = windows::core::Error::from_thread();
        return Err(format!(
            "can't create the unlock pipe in session {session} (another one exists?): {:#010x}",
            error.code().0
        ));
    }
    let pipe = Pipe(pipe);
    write_volatile(
        HKEY_CURRENT_USER,
        wire::PIPE_PARENT,
        &wire::pipe_key(session),
        wire::PIPE_VALUE,
        &format!("{instance:032x}"),
    )?;
    // The lock screen only asks this app if it runs as the account signed in
    // to this session: say so, without names, so a report shows it (#1357).
    let session_user = match (session_account(session), user_name(NameSamCompatible)) {
        (Some(session_user), Some(this_user)) => {
            if same_account(&session_user, &this_user) {
                "yes"
            } else {
                "no"
            }
        }
        _ => "unknown",
    };
    tracing::info!(
        session,
        elevated = crate::platform::elevated::is_elevated(),
        session_user,
        "unlock pipe: serving the lock screen"
    );
    // Only once there's a pipe to answer on: no watcher left behind otherwise.
    watch_first_unlock(session, &user);
    // The lock screen checks who serves the pipe before it asks, and leaves
    // without asking when it doesn't trust this app. Its check for a request
    // from a phone runs a few times a second, so that is said at most every
    // ten minutes.
    let mut left: u32 = 0;
    let mut said_left: Option<Instant> = None;
    loop {
        // SAFETY: a valid server handle; blocks until a client connects.
        // A client that connected before this call is ERROR_PIPE_CONNECTED: fine.
        if let Err(e) = unsafe { ConnectNamedPipe(pipe.0, None) }
            && e.code() != ERROR_PIPE_CONNECTED.to_hresult()
        {
            return Err(format!("ConnectNamedPipe failed: {}", e.message()));
        }
        if serve_one(pipe.0, session, &user) == Served::LeftWithoutAsking {
            left = left.saturating_add(1);
            if said_left.is_none_or(|said| said.elapsed() >= Duration::from_secs(600)) {
                tracing::info!(
                    times = left,
                    "unlock pipe: a caller left without asking (the lock screen may not trust this app)"
                );
                said_left = Some(Instant::now());
                left = 0;
            }
        }
        // SAFETY: valid handle; lets the client read before disconnecting.
        unsafe {
            let _ = FlushFileBuffers(pipe.0);
            let _ = DisconnectNamedPipe(pipe.0);
        }
    }
}

/// How one connection to the unlock pipe ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Served {
    /// A request was read and handled (or answered).
    Handled,
    /// The caller closed the pipe without writing anything.
    LeftWithoutAsking,
    /// What the caller sent couldn't be read.
    Unreadable,
    /// The caller isn't this session's LogonUI.
    Refused,
}

fn serve_one(pipe: HANDLE, session: u32, user: &str) -> Served {
    let mut request = [0u8; 256];
    let mut read = 0u32;
    // SAFETY: `request` is a valid buffer.
    if let Err(e) = unsafe { ReadFile(pipe, Some(&mut request), Some(&mut read), None) } {
        return if e.code() == ERROR_BROKEN_PIPE.to_hresult() {
            Served::LeftWithoutAsking
        } else {
            Served::Unreadable
        };
    }
    let mut client = 0u32;
    // SAFETY: a connected server handle.
    if unsafe { GetNamedPipeClientProcessId(pipe, &mut client) }.is_err()
        || !is_logonui(pipe, client, session)
    {
        tracing::warn!("unlock pipe: refused a caller that isn't this session's LogonUI");
        return Served::Refused;
    }
    if let Some(rejected) = wire::parse_rejected(&request[..read as usize]) {
        if rejected == user {
            forget_rejected(user);
        }
        return Served::Handled;
    }
    let request = &request[..read as usize];
    let (status, mut password) = if request == wire::PEEK_PHONE_REQUEST {
        let status = if requested_phone(session, false).is_some() {
            wire::Status::Ready
        } else {
            wire::Status::Failed
        };
        (status, Vec::new())
    } else if let Some(asked) = wire::parse_phone_request(request) {
        match (asked == user).then(|| requested_phone(session, true)).flatten() {
            Some(phone) => answer(user, Some(phone)),
            None => (wire::Status::Failed, Vec::new()),
        }
    } else {
        match wire::parse_request(request) {
            Some(asked)
                if asked == user
                    && session_locked(session)
                    && !UNLOCKED_SINCE_START.load(Ordering::SeqCst) =>
            {
                (wire::Status::PasswordFirst, Vec::new())
            }
            Some(asked) if asked == user && session_locked(session) => answer(user, None),
            Some(_) => (wire::Status::NotEnrolled, Vec::new()),
            None => (wire::Status::Failed, Vec::new()),
        }
    };
    // The phone takes a while: if the session was unlocked some other way
    // meanwhile, the password isn't needed and isn't handed out.
    let (status, mut password) = if status == wire::Status::Ok && !session_locked(session) {
        wire::wipe(&mut password);
        (wire::Status::Failed, Vec::new())
    } else {
        (status, password)
    };
    let mut reply = wire::answer(status, Some(&password));
    wire::wipe(&mut password);
    let mut written = 0u32;
    // SAFETY: `reply` is a valid buffer.
    let _ = unsafe { WriteFile(pipe, Some(&reply), Some(&mut written), None) };
    wire::wipe(&mut reply);
    Served::Handled
}

/// Windows refused the password a phone gave for `user`: it was changed since
/// setting up. Forgets it on every phone, so the lock screen stops offering it,
/// and says how to set it up again.
fn forget_rejected(user: &str) {
    let Some(node) = crate::core_host::node() else { return };
    let phones: Vec<(DeviceId, String)> = node
        .paired_devices()
        .unwrap_or_default()
        .into_iter()
        .filter(|d| node.unlock_users(d.id).is_ok_and(|users| users.iter().any(|(sid, _)| sid == user)))
        .map(|d| (d.id, d.info.name.clone()))
        .collect();
    let user = user.to_owned();
    crate::core_host::host().runtime.spawn(async move {
        for (phone, name) in phones {
            if let Err(e) = node.unlock_forget(phone, Some(&user)).await {
                tracing::warn!(error = %e, "couldn't forget an out-of-date unlock password");
                continue;
            }
            tracing::info!("Windows refused the unlock password; it was forgotten");
            crate::platform::toast::show(crate::platform::toast::Toast {
                device: phone.to_string(),
                key: "unlock-rejected".into(),
                title: crate::i18n::tr!("Unlock", "Set up unlocking with %1 again", name),
                body: crate::i18n::tr!(
                    "Unlock",
                    "Windows didn't accept the password saved for it, so it was probably changed. Set it up again under Unlock this PC with the phone."
                ),
                attribution: "NectarLink".into(),
                icon: None,
                image: None,
                actions: Vec::new(),
                reply: None,
                silent: false,
                progress: None,
                call: false,
                persistent: false,
            });
        }
    });
}

/// Asks the phone `user` is enrolled with for the password.
fn answer(user: &str, requested: Option<DeviceId>) -> (wire::Status, Vec<u8>) {
    let Some(node) = crate::core_host::node() else { return (wire::Status::Failed, Vec::new()) };
    let phones: Vec<DeviceId> = node
        .paired_devices()
        .unwrap_or_default()
        .into_iter()
        .filter(|d| requested.is_none_or(|phone| d.id == phone))
        .filter(|d| node.unlock_users(d.id).is_ok_and(|users| users.iter().any(|(sid, _)| sid == user)))
        .map(|d| d.id)
        .collect();
    if phones.is_empty() {
        return (wire::Status::NotEnrolled, Vec::new());
    }
    let mut last = wire::Status::PhoneAway;
    for phone in phones {
        let asked = crate::core_host::host().runtime.block_on(async {
            tokio::time::timeout(std::time::Duration::from_secs(35), node.unlock_password(phone, user)).await
        });
        match asked {
            Ok(Ok(password)) => return (wire::Status::Ok, password.expose().to_vec()),
            // Not connected, or only away from this network: the next phone may be here.
            Ok(Err(Error::Offline)) => last = wire::Status::PhoneAway,
            Ok(Err(Error::NotFound)) => last = wire::Status::NotEnrolled,
            // The phone's prompt closed without its owner's answer (#929): not a no, so
            // the next phone may still answer; with none, it wasn't confirmed.
            Ok(Err(Error::Declined)) => last = wire::Status::Declined,
            Ok(Err(Error::Denied)) if node.unlock_locked_out() => {
                return (wire::Status::LockedOut, Vec::new());
            }
            Ok(Err(Error::Denied | Error::Timeout)) | Err(_) => return (wire::Status::Declined, Vec::new()),
            Ok(Err(_)) => last = wire::Status::Failed,
        }
    }
    (last, Vec::new())
}

// ---- Enrolling ----

/// How setting up with a phone ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Enrolled {
    Done,
    WrongPassword,
    Declined,
    PhoneAway,
    /// The phone has it off for this PC.
    PhoneCant,
    /// The phone can't keep keys behind a strong biometric (Android 11+ and a
    /// Class 3 fingerprint or face), so it doesn't offer it (#578).
    NoBiometric,
    Failed,
}

/// Sets up the signed-in Windows user to unlock with `phone`: checks the
/// password with Windows, then the phone's owner agrees on the phone.
pub async fn enroll(phone: DeviceId, password: String) -> Enrolled {
    let mut bytes = password.into_bytes();
    let copy = bytes.clone();
    let checked = tokio::task::spawn_blocking(move || {
        let mut copy = copy;
        let result = std::str::from_utf8(&copy).map_err(|e| e.to_string()).and_then(password_ok);
        wire::wipe(&mut copy);
        result
    })
    .await;
    if matches!(checked, Ok(Ok(false))) {
        wire::wipe(&mut bytes);
        return Enrolled::WrongPassword;
    }
    if let Ok(Err(e)) = checked {
        tracing::warn!(error = %e, "couldn't check the Windows password here");
    }
    let (Some(node), Some(sid)) = (crate::core_host::node(), current_user_sid()) else {
        wire::wipe(&mut bytes);
        return Enrolled::Failed;
    };
    // Sealed so only SYSTEM (the credential provider) can open it: from here on
    // this app only ever holds that, never the password.
    let sealed = machine_public_key()
        .ok_or_else(|| "no unlock key; turn it on again".to_owned())
        .and_then(|public| system_seal::seal(&public, &sid, &bytes));
    wire::wipe(&mut bytes);
    let secret = match sealed {
        Ok(sealed) => Secret::new(sealed),
        Err(e) => {
            tracing::warn!(error = %e, "couldn't seal the unlock password");
            return Enrolled::Failed;
        }
    };
    let name: String = current_user_name().chars().filter(|c| !c.is_control()).take(60).collect();
    match node.unlock_enroll(phone, &sid, if name.is_empty() { "Windows" } else { &name }, secret).await {
        Ok(()) => {
            // The lock screen offers the tile from now on.
            serve();
            Enrolled::Done
        }
        Err(Error::Denied) => Enrolled::Declined,
        Err(Error::Offline | Error::Timeout) => Enrolled::PhoneAway,
        // Off on the phone, or the phone doesn't offer it at all.
        Err(Error::Unsupported) if !node.peer_offers(phone, nectarlink_core::unlock::KEY) => {
            Enrolled::NoBiometric
        }
        Err(Error::Unsupported) => Enrolled::PhoneCant,
        Err(_) => Enrolled::Failed,
    }
}

/// Whether the signed-in user is set up to unlock with any phone.
fn enrolled_with_any() -> bool {
    let Some(node) = crate::core_host::node() else { return false };
    node.paired_devices().unwrap_or_default().iter().any(|d| enrolled_with(d.id))
}

/// Whether the signed-in user is set up to unlock with `phone`.
pub fn enrolled_with(phone: DeviceId) -> bool {
    let (Some(node), Some(sid)) = (crate::core_host::node(), current_user_sid()) else { return false };
    node.unlock_users(phone).is_ok_and(|users| users.iter().any(|(s, _)| *s == sid))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_program_files_counts_as_protected() {
        let exe = std::env::current_exe().unwrap();
        // Tests run from the build folder, which any user can write.
        assert!(!protected(&exe));
        assert!(!protected(Path::new(r"C:\Users\Public\nectarlink_credprov.dll")));
    }

    #[test]
    fn hex_round_trips_and_rejects_junk() {
        let bytes = [0u8, 1, 0xab, 0xff];
        assert_eq!(from_hex(&to_hex(&bytes)).as_deref(), Some(bytes.as_slice()));
        assert_eq!(from_hex("abc"), None);
        assert_eq!(from_hex("zz"), None);
        assert_eq!(from_hex("\u{e9}1"), None);
    }

    #[test]
    fn the_signed_in_user_has_a_sid() {
        let sid = current_user_sid().unwrap();
        assert!(wire::user_ok(&sid), "{sid}");
        assert!(!current_user_name().is_empty());
    }

    // No test tries a wrong password: each failed check counts toward Windows'
    // account lockout on the PC running the tests.

    #[test]
    fn a_network_logon_refusal_does_not_end_the_password_check() {
        use LogonOutcome::{Success, Unavailable, WrongPassword};
        use PasswordVerdict::{Accepted, Rejected, Unknown};
        assert_eq!(password_verdict(&[WrongPassword, Success]), Accepted);
        assert_eq!(password_verdict(&[WrongPassword, WrongPassword]), Rejected);
        assert_eq!(password_verdict(&[WrongPassword, Unavailable]), Unknown);
        assert_eq!(password_verdict(&[Unavailable]), Unknown);
    }

    const SID: &str = "S-1-5-21-1004336348-1177238915-682003330-1001";
    const LOGON: i64 = 134_090_000_000_000_000;

    #[test]
    fn the_logon_marker_counts_only_for_the_same_logon() {
        let marker = marker_text(3, LOGON, SID);
        assert!(marker_accepted(&marker, 3, LOGON, SID));
        // Another session, a new sign-in, another user.
        assert!(!marker_accepted(&marker, 4, LOGON, SID));
        assert!(!marker_accepted(&marker, 3, LOGON + 1, SID));
        assert!(!marker_accepted(&marker, 3, LOGON, "S-1-5-21-1-2-3-1002"));
        // Another format, junk, extra fields, nothing.
        assert!(!marker_accepted(&format!("v2;3;{LOGON};{SID}"), 3, LOGON, SID));
        assert!(!marker_accepted("junk", 3, LOGON, SID));
        assert!(!marker_accepted(&format!("{marker};x"), 3, LOGON, SID));
        assert!(!marker_accepted(&format!(" {marker}"), 3, LOGON, SID));
        assert!(!marker_accepted("", 3, LOGON, SID));
        // A session Windows gives no logon time, or no user: never.
        assert!(!marker_accepted(&marker_text(3, 0, SID), 3, 0, SID));
        assert!(!marker_accepted(&marker_text(3, LOGON, ""), 3, LOGON, ""));
    }

    #[test]
    fn only_windows_saying_unlocked_is_noted() {
        assert!(should_record(SessionState::Unlocked, LOGON));
        assert!(!should_record(SessionState::Unknown, LOGON));
        assert!(!should_record(SessionState::Locked, LOGON));
        assert!(!should_record(SessionState::Unlocked, 0));
        assert!(!should_record(SessionState::Unlocked, -1));
    }

    #[test]
    fn a_phone_hears_which_unlock_check_failed() {
        use FromPhoneRefusal::*;
        use SessionState::{Locked, Unknown, Unlocked};
        let check = from_phone_check;
        assert_eq!(check(Some(Locked), true, true, true), Ok(()));
        // Windows can't say which session, or how it is.
        assert_eq!(check(None, true, true, true), Err(NotReady));
        assert_eq!(check(Some(Unknown), true, true, true), Err(NotReady));
        assert_eq!(check(Some(Unlocked), true, true, true), Err(NotLocked));
        assert_eq!(check(Some(Locked), false, true, true), Err(NotEnrolled));
        assert_eq!(check(Some(Locked), true, false, true), Err(NotReady));
        assert_eq!(check(Some(Locked), true, true, false), Err(PasswordFirst));
        // The most useful reason wins when several checks fail.
        assert_eq!(check(Some(Unlocked), false, false, false), Err(NotLocked));
        assert_eq!(check(Some(Locked), false, false, false), Err(NotEnrolled));
        assert_eq!(check(Some(Locked), true, false, false), Err(NotReady));
        // Every check has to pass: no combination but all of them unlocks.
        for (enrolled, serving, since) in (0..8).map(|b| (b & 1 != 0, b & 2 != 0, b & 4 != 0)) {
            for state in [None, Some(Locked), Some(Unlocked), Some(Unknown)] {
                let all = state == Some(Locked) && enrolled && serving && since;
                assert_eq!(
                    check(state, enrolled, serving, since).is_ok(),
                    all,
                    "{state:?} {enrolled} {serving} {since}"
                );
            }
        }
    }

    #[test]
    fn this_session_reads_with_a_logon_time() {
        let (state, logon) = session_info(this_session().unwrap());
        // Tests run signed in; CI runs them in a service session that may say neither.
        if state != SessionState::Unknown {
            assert!(logon > 0);
        }
    }

    #[test]
    fn accounts_match_without_case() {
        assert!(same_account(r"PC\Jürgen", r"pc\JÜRGEN"));
        assert!(!same_account(r"PC\Jürgen", r"PC\admin"));
        assert!(!same_account(r"PC\Jürgen", r"OTHER\Jürgen"));
    }

    /// Whether `key` is volatile: Windows refuses a normal key under a volatile one.
    fn is_volatile(key: &str) -> bool {
        let (parent, _) = create_key(HKEY_CURRENT_USER, key, REG_OPTION_NON_VOLATILE).unwrap();
        let mut child = HKEY::default();
        // SAFETY: valid out pointer; closed below when made.
        let status = unsafe {
            RegCreateKeyExW(
                parent,
                &HSTRING::from("Normal"),
                Some(0),
                PCWSTR::null(),
                REG_OPTION_NON_VOLATILE,
                KEY_WRITE,
                None,
                &mut child,
                None,
            )
        };
        if status == ERROR_SUCCESS {
            close_key(child);
            // SAFETY: a live key handle and a valid wide string.
            let _ = unsafe { RegDeleteTreeW(parent, &HSTRING::from("Normal")) };
        }
        close_key(parent);
        status == windows::Win32::Foundation::ERROR_CHILD_MUST_BE_VOLATILE
    }

    #[test]
    fn the_logon_marker_is_written_to_a_volatile_key() {
        let base = format!(r"Software\NectarlinkTest_Unlock_{}", std::process::id());
        let volatile = format!(r"{base}\Volatile");
        let read = || crate::platform::reg_string(HKEY_CURRENT_USER, &volatile, "UnlockedLogon");

        write_volatile(HKEY_CURRENT_USER, &base, "Volatile", "UnlockedLogon", "first").unwrap();
        assert_eq!(read().as_deref(), Some("first"));
        assert!(is_volatile(&volatile));
        // Written again over its own key.
        write_volatile(HKEY_CURRENT_USER, &base, "Volatile", "UnlockedLogon", "second").unwrap();
        assert_eq!(read().as_deref(), Some("second"));

        // A normal key in its place, with a stale value, is replaced by a volatile one.
        // SAFETY: a valid wide string.
        let _ = unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, &HSTRING::from(volatile.as_str())) };
        crate::platform::vcam::create_and_set(
            HKEY_CURRENT_USER,
            &volatile,
            &[(Some("UnlockedLogon"), "stale")],
        )
        .unwrap();
        assert!(!is_volatile(&volatile));
        write_volatile(HKEY_CURRENT_USER, &base, "Volatile", "UnlockedLogon", "third").unwrap();
        assert_eq!(read().as_deref(), Some("third"));
        assert!(is_volatile(&volatile));

        // SAFETY: a valid wide string.
        let _ = unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, &HSTRING::from(base.as_str())) };
    }

    struct FakeKeyStore {
        existing: bool,
        current_dacl: Vec<u8>,
        fail_apply: bool,
        fail_finalize: bool,
        fail_export: bool,
        steps: Vec<&'static str>,
        persisted: bool,
        freed: usize,
    }

    impl FakeKeyStore {
        fn new(existing: bool, initial_dacl: &[u8]) -> Self {
            Self {
                existing,
                current_dacl: initial_dacl.to_vec(),
                fail_apply: false,
                fail_finalize: false,
                fail_export: false,
                steps: Vec::new(),
                persisted: existing,
                freed: 0,
            }
        }
    }

    impl KeyStore for FakeKeyStore {
        type Key = u32;

        fn open(&mut self) -> Option<Self::Key> {
            self.steps.push("open");
            self.existing.then_some(1)
        }

        fn create(&mut self) -> Result<Self::Key, String> {
            self.steps.push("create");
            Ok(2)
        }

        fn read_dacl(&mut self, _key: &Self::Key) -> Option<Vec<u8>> {
            self.steps.push("read_dacl");
            Some(self.current_dacl.clone())
        }

        fn apply_target_dacl(&mut self, _key: &Self::Key) -> Result<(), String> {
            self.steps.push("apply_dacl");
            if self.fail_apply {
                return Err("dacl failed".into());
            }
            self.current_dacl = b"target".to_vec();
            Ok(())
        }

        fn restore_dacl(&mut self, _key: &Self::Key, dacl: &[u8]) {
            self.steps.push("restore_dacl");
            self.current_dacl = dacl.to_vec();
        }

        fn finalize(&mut self, _key: &Self::Key) -> Result<(), String> {
            self.steps.push("finalize");
            if self.fail_finalize {
                return Err("finalize failed".into());
            }
            self.persisted = true;
            Ok(())
        }

        fn export_public(&mut self, _key: &Self::Key) -> Result<Vec<u8>, String> {
            self.steps.push("export");
            if self.fail_export {
                return Err("export failed".into());
            }
            Ok(vec![1, 2, 3])
        }

        fn delete(&mut self, _key: Self::Key) {
            self.steps.push("delete");
            self.persisted = false;
            self.freed += 1;
        }

        fn free(&mut self, _key: Self::Key) {
            self.steps.push("free");
            self.freed += 1;
        }
    }

    #[test]
    fn new_key_sets_acl_before_finalize_and_cleans_up_on_failure() {
        let mut ok_store = FakeKeyStore::new(false, b"default");
        assert_eq!(provision_machine_key(&mut ok_store).unwrap(), vec![1, 2, 3]);
        assert_eq!(ok_store.steps, ["open", "create", "apply_dacl", "finalize", "export", "free"]);
        assert_eq!(ok_store.current_dacl, b"target");
        assert!(ok_store.persisted);
        assert_eq!(ok_store.freed, 1);

        let mut acl_fail = FakeKeyStore::new(false, b"default");
        acl_fail.fail_apply = true;
        assert!(provision_machine_key(&mut acl_fail).is_err());
        assert_eq!(acl_fail.steps, ["open", "create", "apply_dacl", "free"]);
        assert!(!acl_fail.persisted);
        assert_eq!(acl_fail.freed, 1);

        let mut export_fail = FakeKeyStore::new(false, b"default");
        export_fail.fail_export = true;
        assert!(provision_machine_key(&mut export_fail).is_err());
        assert_eq!(export_fail.steps, ["open", "create", "apply_dacl", "finalize", "export", "delete"]);
        assert!(!export_fail.persisted);
        assert_eq!(export_fail.freed, 1);
    }

    #[test]
    fn existing_key_updates_acl_and_restores_previous_on_export_failure() {
        let mut ok_store = FakeKeyStore::new(true, b"old");
        assert_eq!(provision_machine_key(&mut ok_store).unwrap(), vec![1, 2, 3]);
        assert_eq!(ok_store.steps, ["open", "read_dacl", "apply_dacl", "export", "free"]);
        assert_eq!(ok_store.current_dacl, b"target");
        assert_eq!(ok_store.freed, 1);

        let mut export_fail = FakeKeyStore::new(true, b"old");
        export_fail.fail_export = true;
        assert!(provision_machine_key(&mut export_fail).is_err());
        assert_eq!(export_fail.steps, ["open", "read_dacl", "apply_dacl", "export", "restore_dacl", "free"]);
        assert_eq!(export_fail.current_dacl, b"old");
        assert_eq!(export_fail.freed, 1);
    }

    #[test]
    fn a_failed_setup_says_which_part_by_its_exit_code() {
        for failure in SetupFailure::ALL {
            let code = failure.exit_code();
            // Never "done", nor the code any other failure ends with.
            assert!(code > 1, "{failure:?}");
            assert_eq!(SetupFailure::from_exit_code(u32::from(code)), Some(failure));
        }
        for other in [0, 1, 2, 259, u32::MAX] {
            assert_eq!(SetupFailure::from_exit_code(other), None, "{other}");
        }
        let error = SetupError::new(SetupFailure::Registry, "RegDeleteTreeW(x) failed: 5");
        assert_eq!(error.to_string(), "the registry couldn't be changed: RegDeleteTreeW(x) failed: 5");
    }
}
