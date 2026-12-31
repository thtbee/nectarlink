// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Windows camera registration and Media Foundation session management.

#![allow(unsafe_code)]

use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use nectarlink_vcam::channel::{CameraChannel, OWNER_SID_ATTRIBUTE, SECRET_ATTRIBUTE};
use nectarlink_vcam::directshow;

use windows::{
    Win32::{
        Foundation::{CloseHandle, ERROR_FILE_NOT_FOUND, ERROR_PATH_NOT_FOUND, ERROR_SUCCESS, WAIT_OBJECT_0},
        Media::{
            KernelStreaming::{KSCATEGORY_CAPTURE, KSCATEGORY_VIDEO, KSCATEGORY_VIDEO_CAMERA},
            MediaFoundation::{
                IMFVirtualCamera, MF_VERSION, MFSTARTUP_NOSOCKET, MFShutdown, MFStartup,
                MFVirtualCameraAccess, MFVirtualCameraAccess_CurrentUser, MFVirtualCameraLifetime,
                MFVirtualCameraLifetime_Session, MFVirtualCameraType,
                MFVirtualCameraType_SoftwareCameraSource,
            },
        },
        System::{
            LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW},
            Registry::{
                HKEY, HKEY_LOCAL_MACHINE, KEY_READ, KEY_WRITE, REG_OPTION_NON_VOLATILE, REG_SZ,
                RRF_RT_REG_SZ, RegCloseKey, RegCreateKeyExW, RegDeleteTreeW, RegGetValueW, RegSetValueExW,
            },
            Threading::{GetExitCodeProcess, WaitForSingleObject},
        },
        UI::{
            Shell::{SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW},
            WindowsAndMessaging::SW_HIDE,
        },
    },
    core::{GUID, HRESULT, HSTRING, Interface, PCWSTR, s, w},
};

pub const CLSID_STR: &str = "{8E6C3B74-5D4A-4B9E-9A12-7C8F1E2D3A40}";
pub const FRIENDLY_NAME: &str = "NectarLink Webcam";
pub const REGISTER_ARG: &str = "--register-vcam";
pub const UNREGISTER_ARG: &str = "--unregister-vcam";

const HKLM_CLSID_PREFIX: &str = r"SOFTWARE\Classes\CLSID";
const HKLM_FRAMESERVER_PREFIX: &str =
    r"SOFTWARE\Microsoft\Windows Media Foundation\Platform\FrameServer\Sources";

/// Resolves `nectarlink_vcam.dll` alongside `nectarlink-desktop.exe`.
pub fn dll_path() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let dir = exe.parent()?;
    Some(dir.join("nectarlink_vcam.dll"))
}

/// Whether this copy of the app can register the add-on: its DLL sits next
/// to it in a folder only administrators can change. Windows'
/// camera service loads the DLL registered in `HKLM`, so one from a folder a
/// user can write to would run that user's code as the service. One the
/// user chose for NectarLink often is one (#783).
pub fn installed_in_safe_folder() -> bool {
    dll_path().is_some_and(|dll| crate::platform::unlock::protected(&dll))
}

/// Checks whether the virtual camera COM media source is registered under `root\classes_prefix`
/// and its `InprocServer32` DLL exists on disk.
pub fn is_registered_under(root: HKEY, classes_prefix: &str) -> bool {
    is_class_registered_under(root, classes_prefix, CLSID_STR)
}

fn is_class_registered_under(root: HKEY, classes_prefix: &str, clsid: &str) -> bool {
    let subkey = format!(r"{classes_prefix}\{clsid}\InprocServer32");
    let mut buf = [0u16; 512];
    let mut size = std::mem::size_of_val(&buf) as u32;
    let status = unsafe {
        RegGetValueW(
            root,
            &HSTRING::from(subkey.as_str()),
            PCWSTR::null(),
            RRF_RT_REG_SZ,
            None,
            Some(buf.as_mut_ptr().cast()),
            Some(&mut size),
        )
    };
    if status != ERROR_SUCCESS {
        return false;
    }
    let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    if len == 0 {
        return false;
    }
    let path = PathBuf::from(String::from_utf16_lossy(&buf[..len]));
    path.is_file()
}

/// Returns `true` if `nectarlink_vcam.dll` is registered in `HKLM` and exists on disk.
pub fn is_registered() -> bool {
    if uses_directshow() {
        is_class_registered_under(HKEY_LOCAL_MACHINE, HKLM_CLSID_PREFIX, directshow::CLSID_STR)
            && directshow_entry_exists()
    } else {
        is_registered_under(HKEY_LOCAL_MACHINE, HKLM_CLSID_PREFIX)
    }
}

fn directshow_entry_exists() -> bool {
    let subkey = format!(
        r"{HKLM_CLSID_PREFIX}\{}\Instance\{}",
        directshow::VIDEO_INPUT_CATEGORY,
        directshow::CLSID_STR
    );
    let mut size = 0;
    // The filter mapper stores the class ID under the video-input category.
    unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            &HSTRING::from(subkey),
            w!("CLSID"),
            RRF_RT_REG_SZ,
            None,
            None,
            Some(&mut size),
        ) == ERROR_SUCCESS
    }
}

fn set_reg_sz(key: HKEY, name: Option<&str>, value: &str) -> Result<(), String> {
    let mut wide: Vec<u16> = value.encode_utf16().collect();
    wide.push(0);
    let bytes: &[u8] = unsafe { std::slice::from_raw_parts(wide.as_ptr().cast::<u8>(), wide.len() * 2) };
    let name_h = name.map(HSTRING::from);
    let name_pcwstr = name_h.as_ref().map_or(PCWSTR::null(), |h| PCWSTR(h.as_ptr()));
    let status = unsafe { RegSetValueExW(key, name_pcwstr, Some(0), REG_SZ, Some(bytes)) };
    if status != ERROR_SUCCESS {
        return Err(format!("RegSetValueExW failed: {}", status.0));
    }
    Ok(())
}

pub(crate) fn create_and_set(
    root: HKEY,
    subkey: &str,
    values: &[(Option<&str>, &str)],
) -> Result<(), String> {
    let mut hkey = HKEY::default();
    let status = unsafe {
        RegCreateKeyExW(
            root,
            &HSTRING::from(subkey),
            Some(0),
            PCWSTR::null(),
            REG_OPTION_NON_VOLATILE,
            KEY_WRITE | KEY_READ,
            None,
            &mut hkey,
            None,
        )
    };
    if status != ERROR_SUCCESS {
        return Err(format!("RegCreateKeyExW({subkey}) failed: {}", status.0));
    }
    let res = (|| {
        for &(name, val) in values {
            set_reg_sz(hkey, name, val)?;
        }
        Ok(())
    })();
    unsafe {
        let _ = RegCloseKey(hkey);
    }
    res
}

/// Writes the COM `InprocServer32` and FrameServer source registration keys under `root`.
pub fn register_under(
    root: HKEY,
    classes_prefix: &str,
    frameserver_prefix: &str,
    dll: &Path,
) -> Result<(), String> {
    if !dll.is_file() {
        return Err(format!("missing {}", dll.display()));
    }
    let dll_str = dll.to_string_lossy();
    let clsid_key = format!(r"{classes_prefix}\{CLSID_STR}");
    let inproc_key = format!(r"{clsid_key}\InprocServer32");
    let fs_key = format!(r"{frameserver_prefix}\{CLSID_STR}");

    create_and_set(root, &clsid_key, &[(None, "NectarLink Virtual Camera Media Source")])?;
    create_and_set(root, &inproc_key, &[(None, dll_str.as_ref()), (Some("ThreadingModel"), "Both")])?;
    create_and_set(root, &fs_key, &[(Some("FriendlyName"), FRIENDLY_NAME)])?;
    Ok(())
}

/// Removes the COM `CLSID` and FrameServer source registration keys under `root`.
pub fn unregister_under(root: HKEY, classes_prefix: &str, frameserver_prefix: &str) -> Result<(), String> {
    for subkey in [format!(r"{classes_prefix}\{CLSID_STR}"), format!(r"{frameserver_prefix}\{CLSID_STR}")] {
        delete_registration(root, &subkey)?;
    }
    Ok(())
}

fn delete_registration(root: HKEY, subkey: &str) -> Result<(), String> {
    let status = unsafe { RegDeleteTreeW(root, &HSTRING::from(subkey)) };
    if status != ERROR_SUCCESS && status != ERROR_FILE_NOT_FOUND && status != ERROR_PATH_NOT_FOUND {
        return Err(format!("RegDeleteTreeW({subkey}) failed: {}", status.0));
    }
    Ok(())
}

/// Registers `nectarlink_vcam.dll` in `HKLM` (requires administrator
/// privileges), only from a safe folder ([`installed_in_safe_folder`]).
pub fn register_hklm() -> Result<(), String> {
    let dll = dll_path().ok_or_else(|| "cannot resolve nectarlink_vcam.dll path".to_owned())?;
    if !crate::platform::unlock::protected(&dll) {
        return Err(format!("{} is in a folder others can change; not registering it", dll.display()));
    }
    if !uses_directshow() {
        unregister_directshow()?;
        return register_under(HKEY_LOCAL_MACHINE, HKLM_CLSID_PREFIX, HKLM_FRAMESERVER_PREFIX, &dll);
    }

    if !dll.is_file() {
        return Err(format!("missing {}", dll.display()));
    }
    let clsid = directshow::CLSID_STR;
    let class = format!(r"{HKLM_CLSID_PREFIX}\{clsid}");
    create_and_set(
        HKEY_LOCAL_MACHINE,
        &format!(r"{class}\InprocServer32"),
        &[(None, &dll.to_string_lossy()), (Some("ThreadingModel"), "Both")],
    )?;
    if let Err(error) = directshow::register_filter(true) {
        let _ = delete_registration(HKEY_LOCAL_MACHINE, &class);
        return Err(format!("register DirectShow camera: {error}"));
    }
    Ok(())
}

/// Unregisters `nectarlink_vcam.dll` from `HKLM` (requires administrator privileges).
pub fn unregister_hklm() -> Result<(), String> {
    let legacy = unregister_directshow();
    let media_foundation = unregister_under(HKEY_LOCAL_MACHINE, HKLM_CLSID_PREFIX, HKLM_FRAMESERVER_PREFIX);
    legacy.and(media_foundation)
}

fn unregister_directshow() -> Result<(), String> {
    if directshow_entry_exists() {
        directshow::register_filter(false)
            .map_err(|error| format!("unregister DirectShow camera: {error}"))?;
    }
    delete_registration(HKEY_LOCAL_MACHINE, &format!(r"{HKLM_CLSID_PREFIX}\{}", directshow::CLSID_STR))
}

/// Launches `nectarlink-desktop.exe <arg>` elevated via `ShellExecuteExW` (`"runas"`)
/// and invokes `on_done` once the helper process exits.
pub fn run_elevated(arg: &'static str, on_done: impl FnOnce(bool) + Send + 'static) {
    run_elevated_for_code(arg, move |code| on_done(code == Some(0)));
}

/// [`run_elevated`], telling `on_done` the exit code: `None` when it didn't
/// start (the prompt was declined) or was still running after a minute.
pub fn run_elevated_for_code(arg: &'static str, on_done: impl FnOnce(Option<u32>) + Send + 'static) {
    fn take<T>(slot: &std::sync::Mutex<Option<T>>) -> Option<T> {
        slot.lock().unwrap_or_else(|e| e.into_inner()).take()
    }
    // Shared with the thread, so a thread that never starts still answers.
    let on_done = std::sync::Arc::new(std::sync::Mutex::new(Some(on_done)));
    let worker = on_done.clone();
    let started = nectarlink_core::threads::spawn("run-elevated", move || {
        let code = elevated_exit_code(arg);
        if let Some(done) = take(&*worker) {
            done(code);
        }
    });
    if started.is_none()
        && let Some(done) = take(&*on_done)
    {
        done(None);
    }
}

/// Runs `nectarlink-desktop.exe <arg>` elevated and waits up to a minute for
/// its exit code: `None` when it didn't start or didn't end in time.
fn elevated_exit_code(arg: &str) -> Option<u32> {
    // Other programs of this account can change a copy that's only its own.
    if super::scope::only_me() {
        return None;
    }
    let exe = std::env::current_exe().ok()?;
    let exe_h = HSTRING::from(exe.as_os_str());
    let params_h = HSTRING::from(arg);
    let mut info = SHELLEXECUTEINFOW {
        cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS,
        lpVerb: w!("runas"),
        lpFile: PCWSTR(exe_h.as_ptr()),
        lpParameters: PCWSTR(params_h.as_ptr()),
        nShow: SW_HIDE.0,
        ..Default::default()
    };
    let ok = unsafe { ShellExecuteExW(&mut info) }.is_ok();
    if !ok || info.hProcess.is_invalid() {
        return None;
    }
    // SAFETY: a valid process handle from ShellExecuteExW, closed once here.
    unsafe {
        let exited = WaitForSingleObject(info.hProcess, 60_000) == WAIT_OBJECT_0;
        let mut code = 1u32;
        let read = GetExitCodeProcess(info.hProcess, &mut code).is_ok();
        let _ = CloseHandle(info.hProcess);
        (exited && read).then_some(code)
    }
}

/// `MFCreateVirtualCamera`, from `mfsensorgroup.dll`.
type CreateVirtualCamera = unsafe extern "system" fn(
    MFVirtualCameraType,
    MFVirtualCameraLifetime,
    MFVirtualCameraAccess,
    PCWSTR,
    PCWSTR,
    *const GUID,
    u32,
    *mut *mut c_void,
) -> HRESULT;

/// Looks up `MFCreateVirtualCamera` when the webcam first starts. It exists on
/// Windows 11 (build 22000) and later only, and a linked import would stop the
/// whole app (and its installer, the same exe) from starting on Windows 10.
fn create_virtual_camera() -> Option<CreateVirtualCamera> {
    static FOUND: OnceLock<Option<CreateVirtualCamera>> = OnceLock::new();
    *FOUND.get_or_init(|| unsafe {
        let module = LoadLibraryExW(w!("mfsensorgroup.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32).ok()?;
        let found = GetProcAddress(module, s!("MFCreateVirtualCamera"))?;
        // SAFETY: the signature matches the export's documented prototype.
        Some(std::mem::transmute::<unsafe extern "system" fn() -> isize, CreateVirtualCamera>(found))
    })
}

pub fn uses_directshow() -> bool {
    create_virtual_camera().is_none()
}

/// Active Media Foundation session or a registered DirectShow source.
pub struct VirtualCameraHandle {
    vcam: Option<IMFVirtualCamera>,
    /// The shared memory this camera's media source reads, private to this
    /// account. None for the DirectShow camera, which reads this session's
    /// own mapping from inside each camera app.
    channel: Option<CameraChannel>,
}

// SAFETY: `IMFVirtualCamera` is a thread-safe COM interface.
unsafe impl Send for VirtualCameraHandle {}
unsafe impl Sync for VirtualCameraHandle {}

impl std::fmt::Debug for VirtualCameraHandle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("VirtualCameraHandle").field("channel", &self.channel).finish()
    }
}

impl VirtualCameraHandle {
    /// Creates and starts the `"NectarLink Webcam"` session-lifetime virtual camera.
    /// Succeeds when `nectarlink_vcam.dll` is registered in `HKLM`.
    pub fn start() -> Result<Self, String> {
        if !super::h264::media_foundation_available() {
            return Err(super::h264::MF_MISSING.to_owned());
        }
        let Some(create) = create_virtual_camera() else {
            // DirectShow clients instantiate the registered filter themselves.
            return Ok(Self { vcam: None, channel: None });
        };
        // A new secret for every camera, so each one (and each account) gets
        // its own shared memory.
        let channel = super::unlock::current_user_sid()
            .and_then(|sid| CameraChannel::with_random_secret(&sid, rand::random()))
            .ok_or_else(|| "can't read this account's SID for the virtual camera".to_owned())?;
        unsafe {
            MFStartup(MF_VERSION, MFSTARTUP_NOSOCKET).map_err(|e| e.to_string())?;
            let categories = [KSCATEGORY_VIDEO_CAMERA, KSCATEGORY_VIDEO, KSCATEGORY_CAPTURE];
            let name = HSTRING::from(FRIENDLY_NAME);
            let source = HSTRING::from(CLSID_STR);
            let mut raw = std::ptr::null_mut();
            if let Err(e) = create(
                MFVirtualCameraType_SoftwareCameraSource,
                MFVirtualCameraLifetime_Session,
                MFVirtualCameraAccess_CurrentUser,
                PCWSTR(name.as_ptr()),
                PCWSTR(source.as_ptr()),
                categories.as_ptr(),
                categories.len() as u32,
                &mut raw,
            )
            .ok()
            {
                let _ = MFShutdown();
                return Err(e.to_string());
            }
            // SAFETY: on success the out parameter holds an owned IMFVirtualCamera reference.
            let vcam = IMFVirtualCamera::from_raw(raw);
            let handle = Self { vcam: Some(vcam), channel: Some(channel.clone()) };
            if let Some(vcam) = &handle.vcam {
                // Frame Server hands the camera's attributes to the media
                // source when it activates it, so they must be set before Start.
                vcam.SetString(&OWNER_SID_ATTRIBUTE, &HSTRING::from(channel.owner_sid()))
                    .map_err(|e| e.to_string())?;
                vcam.SetString(&SECRET_ATTRIBUTE, &HSTRING::from(channel.secret()))
                    .map_err(|e| e.to_string())?;
                vcam.Start(None).map_err(|e| e.to_string())?;
            }
            tracing::debug!(channel = channel.id(), "virtual camera started");
            Ok(handle)
        }
    }

    /// The shared memory this camera reads frames from, when it's the Media
    /// Foundation camera.
    pub fn channel(&self) -> Option<&CameraChannel> {
        self.channel.as_ref()
    }
}

impl Drop for VirtualCameraHandle {
    fn drop(&mut self) {
        unsafe {
            if let Some(vcam) = self.vcam.take() {
                let _ = vcam.Stop();
                let _ = vcam.Remove();
                drop(vcam);
                let _ = MFShutdown();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::System::Registry::HKEY_CURRENT_USER;

    #[test]
    fn selects_the_camera_backend_for_the_windows_build() {
        let version = crate::platform::os_version();
        let build: u32 = version.rsplit('.').next().unwrap().parse().unwrap();
        assert_eq!(uses_directshow(), build < 22000);
        if uses_directshow() {
            assert!(VirtualCameraHandle::start().unwrap().vcam.is_none());
        }
    }

    #[test]
    fn registers_checks_and_unregisters_under_test_key() {
        let pid = std::process::id();
        let base = format!(r"Software\NectarlinkTest_Vcam_{pid}");
        let classes = format!(r"{base}\Classes\CLSID");
        let fs = format!(r"{base}\FrameServer\Sources");

        // Create a temporary dummy DLL file so `is_registered_under` sees an existing file.
        let tmp = tempfile::NamedTempFile::new().unwrap();
        assert!(!is_registered_under(HKEY_CURRENT_USER, &classes));

        register_under(HKEY_CURRENT_USER, &classes, &fs, tmp.path()).unwrap();
        assert!(is_registered_under(HKEY_CURRENT_USER, &classes));

        unregister_under(HKEY_CURRENT_USER, &classes, &fs).unwrap();
        assert!(!is_registered_under(HKEY_CURRENT_USER, &classes));

        // Clean up the test root key completely.
        unsafe {
            let _ = RegDeleteTreeW(HKEY_CURRENT_USER, &HSTRING::from(base.as_str()));
        }
    }

    #[test]
    fn only_a_dll_in_a_safe_folder_is_registered_for_the_camera_service() {
        // A DLL a user can write to, like one in the temporary folder, isn't protected.
        let tmp = tempfile::NamedTempFile::new().unwrap();
        assert!(!crate::platform::unlock::protected(tmp.path()));
        // The test runs from the build folder: nothing is written, the step refuses first.
        assert!(!installed_in_safe_folder());
        let refused = register_hklm().unwrap_err();
        assert!(refused.contains("others can change"), "{refused}");
    }
}
