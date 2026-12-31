// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::*;

/// Which part of the elevated step failed, for the app to log (#567). The app
/// learns it from the exit code alone: nothing is written for it to read,
/// since a file both could reach is one the account that asked could also
/// put there or replace first.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SetupFailure {
    /// The sign-in DLL isn't next to the app in a folder only administrators can change.
    NotInSafeFolder,
    /// The machine key couldn't be made, opened or protected.
    MachineKey,
    /// The registry couldn't be changed.
    Registry,
}

impl SetupFailure {
    pub(super) const ALL: [SetupFailure; 3] =
        [SetupFailure::NotInSafeFolder, SetupFailure::MachineKey, SetupFailure::Registry];

    /// The elevated step's exit code. Clear of 0 (done) and 1 (any other failure).
    pub fn exit_code(self) -> u8 {
        match self {
            SetupFailure::NotInSafeFolder => 10,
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
            SetupFailure::NotInSafeFolder => {
                "the sign-in DLL isn't next to the app in a folder only administrators can change"
            }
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
    pub(super) fn new(failure: SetupFailure, detail: impl Into<String>) -> Self {
        SetupError { failure, detail: detail.into() }
    }
}

impl std::fmt::Display for SetupError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.failure.reason(), self.detail)
    }
}

fn dll_path() -> Option<PathBuf> {
    Some(std::env::current_exe().ok()?.parent()?.join("nectarlink_credprov.dll"))
}

/// Whether only administrators can change the file at `path`. A DLL that LogonUI
/// (SYSTEM) loads from anywhere a user can change would let that user become
/// SYSTEM, so nothing else is ever registered. The virtual camera's DLL, which
/// Windows' camera service loads, is held to the same.
///
/// So it is in setup's default folder, and in one the user chose that setup
/// locked, when the ones above are as safe (`nectarlink_update::win::permissions`).
pub(crate) fn protected(path: &Path) -> bool {
    // From Windows, not the environment, which the user can set to anything.
    let Some(base) =
        crate::platform::shortcut::known_folder(&windows::Win32::UI::Shell::FOLDERID_ProgramFiles)
    else {
        return false;
    };
    path.is_file()
        && (path.parent().is_some_and(|dir| is_default_dir(dir, &base))
            || nectarlink_update::win::permissions::file_is_safe(path))
}

/// Whether `dir` is where setup installs by itself, with Program Files at `base`.
pub(super) fn is_default_dir(dir: &Path, base: &Path) -> bool {
    let lower = |path: &Path| path.to_string_lossy().to_lowercase();
    lower(dir) == lower(&base.join(crate::platform::install_dir::FOLDER_NAME))
}

/// Whether this copy of the app can register the provider: it sits next to
/// it in a folder only administrators can change ([`protected`]), which one the
/// user chose often isn't (#783).
pub fn installed_in_safe_folder() -> bool {
    dll_path().is_some_and(|dll| protected(&dll))
}

pub(super) fn reg_string(subkey: &str, name: Option<&str>) -> Option<String> {
    crate::platform::reg_string(HKEY_LOCAL_MACHINE, subkey, name.unwrap_or_default())
}

/// Whether the credential provider is registered, for this install's DLL.
pub fn is_registered() -> bool {
    let (Some(dll), Some(registered)) =
        (dll_path(), reg_string(&format!(r"{CLASSES}\{CLSID_TEXT}\InprocServer32"), None))
    else {
        return false;
    };
    reg_string(&format!(r"{PROVIDERS}\{CLSID_TEXT}"), None).is_some()
        // Windows' file names don't tell case, and the app may be started by either.
        && registered.to_lowercase() == dll.to_string_lossy().to_lowercase()
        && protected(&dll)
        && machine_public_key().is_some()
}

/// Registers the credential provider (run elevated, with [`REGISTER_ARG`]).
pub fn register_hklm() -> Result<(), SetupError> {
    let dll = dll_path().ok_or_else(|| {
        SetupError::new(SetupFailure::NotInSafeFolder, "can't find nectarlink_credprov.dll")
    })?;
    if !protected(&dll) {
        return Err(SetupError::new(
            SetupFailure::NotInSafeFolder,
            format!("others can change the folder {} is in; not registering it", dll.display()),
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
    // Setup makes it too. Without it this still works, for the accounts together.
    if let Err(e) = unlock_users::set_up() {
        eprintln!("nectarlink: the accounts that unlock with a phone can't be noted: {e}");
    }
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
