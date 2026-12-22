// SPDX-License-Identifier: GPL-3.0-or-later
//! Windows Share sheet target (`windows.shareTarget`): receives files, web
//! links, text, or bitmaps shared from any Windows app (when registered via the
//! Sparse Package `AppxManifest.xml`) or passed on the command line with
//! `--share <target…>`.

#![allow(unsafe_code)]

use std::{
    ffi::OsString,
    path::{Component, Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

use windows::{
    ApplicationModel::{
        Activation::{ActivationKind, IShareTargetActivatedEventArgs},
        AppInstance,
        DataTransfer::StandardDataFormats,
    },
    Storage::Streams::DataReader,
    core::Interface,
};

/// Command-line flag to share files, URLs, or text with a paired phone.
pub const ARG: &str = "--share";

/// Payload extracted from a Windows Share sheet activation or `--share` CLI invocation.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SharedPayload {
    pub files: Vec<PathBuf>,
    pub url: Option<String>,
    pub text: Option<String>,
}

impl SharedPayload {
    pub fn is_empty(&self) -> bool {
        self.files.is_empty() && self.url.is_none() && self.text.is_none()
    }
}

fn is_share_url(s: &str) -> bool {
    let s = s.trim();
    if s.is_empty() || s.len() > 4096 || s.chars().any(char::is_whitespace) {
        return false;
    }
    let lower: String = s.chars().take(8).collect::<String>().to_ascii_lowercase();
    lower.starts_with("http://")
        || lower.starts_with("https://")
        || (lower.starts_with("geo:") && s.len() > 4)
}

fn looks_like_path(s: &str) -> bool {
    let bytes = s.as_bytes();
    Path::new(s).exists()
        || s.contains('\\')
        || s.contains('/')
        || (bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':')
}

/// Classifies `--share <target…>` CLI arguments into files, a link, or text.
pub fn parse_targets(targets: &[String]) -> SharedPayload {
    let mut payload = SharedPayload::default();
    let mut text_parts = Vec::new();
    for raw in targets {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            continue;
        }
        if payload.url.is_none() && is_share_url(trimmed) {
            payload.url = Some(trimmed.to_owned());
        } else if looks_like_path(trimmed) {
            payload.files.push(PathBuf::from(trimmed));
        } else {
            text_parts.push(trimmed.to_owned());
        }
    }
    if !text_parts.is_empty() {
        payload.text = Some(text_parts.join(" "));
    }
    payload
}

/// The flag that starts the app as the elevated helper registering the package.
pub const REGISTER_ARG: &str = "--register-package";

/// Makes sure the sparse package is registered for this Windows user, which the
/// Share sheet needs (#84).
///
/// The package isn't signed, so Windows only registers it with Developer Mode on;
/// without it this just logs why. Setup registers it on a fresh install. An update
/// runs as SYSTEM, which can't, and the app can't either without admin rights:
/// Windows creates `microsoft.system.package.metadata` in the install folder under
/// Program Files. So when that's what stops it, this asks for admin rights, once
/// per version of the app, so saying no isn't asked again until the next update.
/// A folder setup locked goes straight to that helper ([`first_attempt`]).
/// Leave earlier registrations alone if they already include the required capabilities.
pub fn ensure_sparse_package(data_dir: PathBuf) {
    let Ok(exe) = std::env::current_exe() else { return };
    let Some(dir) = exe.parent().map(Path::to_path_buf) else { return };
    let Ok(manifest) = std::fs::read_to_string(dir.join("AppxManifest.xml")) else { return };
    let Some(name) = manifest_name(&manifest) else { return };
    std::thread::spawn(move || {
        // After the window: the prompt shouldn't be the first thing on screen.
        std::thread::sleep(std::time::Duration::from_secs(5));
        if registered(&name) {
            return;
        }
        match first_attempt(locked_custom_folder(&dir), developer_mode()) {
            Attempt::AsUser => match register(&dir) {
                Ok(()) => return tracing::info!("sparse package registered"),
                Err(error) if !needs_admin(&error) => {
                    return tracing::info!(%error, "sparse package not registered (an unsigned one needs Developer Mode)");
                }
                Err(error) => {
                    tracing::info!(%error, "can't register the sparse package without admin rights")
                }
            },
            Attempt::Elevated => {
                tracing::info!("the install folder's permissions need the elevated helper to register")
            }
            Attempt::Skip => {
                return tracing::info!(
                    "sparse package not registered (an unsigned one needs Developer Mode)"
                );
            }
        }
        let asked = data_dir.join("sparse-package-asked");
        let version = env!("CARGO_PKG_VERSION");
        if std::fs::read_to_string(&asked).is_ok_and(|v| v.trim() == version) {
            return tracing::warn!(
                "sparse package not registered: Share and notification buttons won't work"
            );
        }
        if let Err(error) = std::fs::write(&asked, version) {
            tracing::warn!(%error, "can't note that admin rights were asked for");
        }
        match run_elevated(&exe) {
            Ok(true) if registered(&name) => tracing::info!("sparse package registered with admin rights"),
            Ok(true) => tracing::warn!("sparse package still not registered after the elevated helper"),
            Ok(false) => {
                tracing::warn!("sparse package not registered: admin rights declined or the helper failed")
            }
            Err(error) => tracing::warn!(%error, "can't start the helper that registers the sparse package"),
        }
    });
}

/// How [`ensure_sparse_package`] first tries to register.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Attempt {
    /// As this user, asking for admin rights only if Windows needs them.
    AsUser,
    /// Straight through the elevated helper, which keeps the folder locked.
    Elevated,
    /// Not at all: Windows would refuse whoever asks.
    Skip,
}

/// Registering as this user turns a locked folder's inheritance back on, and
/// only an administrator can turn it off again, so a locked folder goes to the
/// elevated helper ([`register_keeping_lock`]). Without Developer Mode that
/// would fail too (0x80073CFF), so it isn't asked for. Other folders go as
/// before.
fn first_attempt(locked: bool, developer_mode: bool) -> Attempt {
    match (locked, developer_mode) {
        (false, _) => Attempt::AsUser,
        (true, true) => Attempt::Elevated,
        (true, false) => Attempt::Skip,
    }
}

/// Whether Developer Mode is on, which an unsigned package needs to register.
fn developer_mode() -> bool {
    use windows::Win32::System::Registry::HKEY_LOCAL_MACHINE;
    super::reg_dword(
        HKEY_LOCAL_MACHINE,
        r"SOFTWARE\Microsoft\Windows\CurrentVersion\AppModelUnlock",
        "AllowDevelopmentWithoutDevLicense",
    ) == Some(1)
}

/// The elevated helper ([`REGISTER_ARG`]): registers the package next to this exe.
pub fn register_elevated() -> std::process::ExitCode {
    let dir = std::env::current_exe().ok().and_then(|exe| exe.parent().map(Path::to_path_buf));
    match dir.map(|dir| register_keeping_lock(&dir)) {
        Some(Ok(())) => std::process::ExitCode::SUCCESS,
        Some(Err(error)) => {
            eprintln!("nectarlink: register-package failed: {error}");
            std::process::ExitCode::FAILURE
        }
        None => std::process::ExitCode::FAILURE,
    }
}

/// Registers the package in `dir` ([`register`]) and leaves a locked folder
/// locked. Registering (`Add-AppxPackage -ExternalLocation`) turns the
/// folder's inheritance back on. Under Program Files that's how the folder
/// always is. Setup locks a folder of the user's choosing to inherit nothing
/// from the folder above, and turns inheritance off again after it
/// registers; this does the same: keep the entries registering added,
/// inherit nothing. A folder that already inherited is left as it is for
/// setup, which checks and replaces everything in it on the next update.
fn register_keeping_lock(dir: &Path) -> Result<(), String> {
    let locked = locked_custom_folder(dir);
    register(dir)?;
    lock_again(dir, locked)
}

/// After registering: turns `dir`'s inheritance off again if it was `locked`
/// before and now inherits.
fn lock_again(dir: &Path, locked: bool) -> Result<(), String> {
    if locked && inherits(dir) != Some(false) { stop_inheriting(dir) } else { Ok(()) }
}

/// Whether `dir` is a folder of the user's choosing (not under Program Files)
/// that inherits nothing from the folder above it.
fn locked_custom_folder(dir: &Path) -> bool {
    !in_program_files(dir) && inherits(dir) == Some(false)
}

/// Whether `dir` is under Program Files (either one), which setup doesn't
/// lock itself. From Windows, not the environment, which the user can set
/// to anything.
fn in_program_files(dir: &Path) -> bool {
    use windows::Win32::UI::Shell::{FOLDERID_ProgramFiles, FOLDERID_ProgramFilesX86};
    let bases: Vec<PathBuf> = [&FOLDERID_ProgramFiles, &FOLDERID_ProgramFilesX86]
        .into_iter()
        .filter_map(super::shortcut::known_folder)
        .collect();
    is_under(dir, &bases)
}

/// Whether `dir` is inside one of `bases` (not one of them itself), ignoring case.
fn is_under(dir: &Path, bases: &[PathBuf]) -> bool {
    let dir = dir.to_string_lossy().to_lowercase();
    bases.iter().any(|base| {
        let base = base.to_string_lossy().to_lowercase();
        let base = base.trim_end_matches('\\');
        !base.is_empty()
            && dir
                .strip_prefix(base)
                .and_then(|rest| rest.strip_prefix('\\'))
                .is_some_and(|rest| !rest.is_empty())
    })
}

/// Whether `dir` takes entries from the folder above it (its permissions
/// aren't protected). `None` when they can't be read.
fn inherits(dir: &Path) -> Option<bool> {
    use windows::{
        Win32::{
            Foundation::{ERROR_SUCCESS, HLOCAL, LocalFree},
            Security::{
                Authorization::{GetNamedSecurityInfoW, SE_FILE_OBJECT},
                DACL_SECURITY_INFORMATION, GetSecurityDescriptorControl, PSECURITY_DESCRIPTOR,
                SE_DACL_PROTECTED,
            },
        },
        core::HSTRING,
    };
    let mut sd = PSECURITY_DESCRIPTOR::default();
    // SAFETY: `sd` lives across the call and is freed below.
    let status = unsafe {
        GetNamedSecurityInfoW(
            &HSTRING::from(dir.as_os_str()),
            SE_FILE_OBJECT,
            DACL_SECURITY_INFORMATION,
            None,
            None,
            None,
            None,
            &mut sd,
        )
    };
    if status != ERROR_SUCCESS {
        return None;
    }
    let mut control = 0u16;
    let mut revision = 0u32;
    // SAFETY: `sd` is the security descriptor the call above returned.
    let read = unsafe { GetSecurityDescriptorControl(sd, &mut control, &mut revision) };
    // SAFETY: allocated by GetNamedSecurityInfoW with LocalAlloc.
    unsafe {
        let _ = LocalFree(Some(HLOCAL(sd.0)));
    }
    read.ok().map(|()| control & SE_DACL_PROTECTED.0 == 0)
}

/// Turns off `dir`'s inheritance, dropping what it inherited and keeping its
/// own entries, as setup does (`icacls /L /inheritance:r`, never following a link).
fn stop_inheriting(dir: &Path) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let icacls = super::admin_folder::windows_dir()
        .map(|windows| windows.join(r"System32\icacls.exe"))
        .ok_or("Windows didn't say where it is")?;
    let out = std::process::Command::new(icacls)
        .arg(dir)
        .args(["/L", "/inheritance:r"])
        .stdin(std::process::Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| e.to_string())?;
    if out.status.success() && inherits(dir) == Some(false) {
        Ok(())
    } else {
        Err(format!("couldn't lock {} again: {}", dir.display(), String::from_utf8_lossy(&out.stdout).trim()))
    }
}

/// Whether admin rights would get the registration past `error`: access denied
/// (0x80070005), creating the metadata folder under Program Files. Not, say, the
/// missing developer license (0x80073CFF), which admin rights don't change.
fn needs_admin(error: &str) -> bool {
    error.contains("0x80070005")
}

/// The package name in an `AppxManifest.xml` (`<Identity Name="...">`).
fn manifest_name(manifest: &str) -> Option<String> {
    let identity = &manifest[manifest.find("<Identity")?..];
    let identity = &identity[..identity.find('>')?];
    let start = identity.find("Name=\"")? + "Name=\"".len();
    let name = &identity[start..];
    let name = &name[..name.find('"')?];
    (!name.is_empty()).then(|| name.to_owned())
}

/// Windows PowerShell 5.1 from the Windows folder, never whatever `powershell.exe` comes first
/// on PATH: the package registration can run elevated.
fn powershell_exe(windows: &Path) -> PathBuf {
    windows.join(r"System32\WindowsPowerShell\v1.0\powershell.exe")
}

/// The whole environment [`powershell`] runs in, the same on every PC:
/// Windows' own folders, and where the profile and temporary files are.
fn powershell_env(
    windows: &Path,
    inherited: impl Fn(&'static str) -> Option<OsString>,
) -> Vec<(&'static str, OsString)> {
    const KEPT: [&str; 8] = [
        "USERPROFILE",
        "APPDATA",
        "LOCALAPPDATA",
        "TEMP",
        "TMP",
        "USERNAME",
        "USERDOMAIN",
        "PROCESSOR_ARCHITECTURE",
    ];
    let system = windows.join("System32");
    let mut path = OsString::from(&system);
    path.push(";");
    path.push(windows);
    let mut env = vec![
        ("SystemRoot", OsString::from(windows)),
        ("windir", OsString::from(windows)),
        ("ComSpec", OsString::from(system.join("cmd.exe"))),
        ("PATH", path),
        ("PATHEXT", OsString::from(".COM;.EXE;.BAT;.CMD")),
    ];
    if let Some(Component::Prefix(drive)) = windows.components().next() {
        env.push(("SystemDrive", drive.as_os_str().to_owned()));
    }
    env.extend(KEPT.into_iter().filter_map(|name| Some((name, inherited(name)?))));
    env
}

/// Runs `script` in a hidden Windows PowerShell. Its stdout is UTF-8 (without
/// a byte order mark): left alone, PowerShell writes redirected output in the
/// console code page (CP866 on Russian Windows, for one), and Windows' error
/// messages came out garbled in the log. Every command comes from Windows' own
/// modules.
fn powershell(script: &str, dir: Option<&Path>, name: Option<&str>) -> std::io::Result<std::process::Output> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let script = format!(
        "$env:PSModulePath = \"$PSHOME\\Modules\"; \
         [Console]::OutputEncoding = New-Object System.Text.UTF8Encoding $false; {script}"
    );
    let windows = super::admin_folder::windows_dir()
        .ok_or_else(|| std::io::Error::other("Windows didn't say where it is"))?;
    let mut command = std::process::Command::new(powershell_exe(&windows));
    command
        .env_clear()
        .envs(powershell_env(&windows, std::env::var_os))
        .args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-Command", &script])
        .stdin(std::process::Stdio::null())
        .creation_flags(CREATE_NO_WINDOW);
    if let Some(dir) = dir {
        command.env("NECTARLINK_INSTDIR", dir);
    }
    if let Some(name) = name {
        command.env("NECTARLINK_PACKAGE", name);
    }
    command.output()
}

// First manifest with graphicsCaptureWithoutBorder. Ordinary builds do not need another prompt.
fn supports_capture(version: &str) -> bool {
    let mut parts = version.trim().split('.');
    let mut numbers = [0u16; 4];
    for number in &mut numbers {
        let Some(value) = parts.next().and_then(|n| n.parse().ok()) else { return false };
        *number = value;
    }
    parts.next().is_none() && numbers >= [0, 1, 7, 0]
}

fn registered(name: &str) -> bool {
    powershell(
        "Get-AppxPackage -Name $env:NECTARLINK_PACKAGE | Select-Object -ExpandProperty Version",
        None,
        Some(name),
    )
    .is_ok_and(|out| {
        out.status.success() && String::from_utf8_lossy(&out.stdout).lines().any(supports_capture)
    })
}

/// Registers the package in `dir`; Windows' message if it can't.
fn register(dir: &Path) -> Result<(), String> {
    let script = "try { Add-AppxPackage -Register \"$env:NECTARLINK_INSTDIR\\AppxManifest.xml\" \
                  -ExternalLocation $env:NECTARLINK_INSTDIR -ErrorAction Stop } \
                  catch { $_.Exception.Message; exit 1 }";
    let out = powershell(script, Some(dir), None).map_err(|e| e.to_string())?;
    if out.status.success() { Ok(()) } else { Err(String::from_utf8_lossy(&out.stdout).trim().to_owned()) }
}

/// Starts this exe as the elevated helper (the UAC prompt) and waits for it.
/// `Ok(false)` when the prompt is declined or the helper fails.
fn run_elevated(exe: &Path) -> windows::core::Result<bool> {
    use windows::{
        Win32::{
            Foundation::{CloseHandle, WAIT_OBJECT_0},
            System::Threading::{GetExitCodeProcess, WaitForSingleObject},
            UI::{
                Shell::{SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW},
                WindowsAndMessaging::SW_HIDE,
            },
        },
        core::{HSTRING, PCWSTR, w},
    };
    let file = HSTRING::from(exe.as_os_str());
    let parameters = HSTRING::from(REGISTER_ARG);
    let mut info = SHELLEXECUTEINFOW {
        cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS,
        lpVerb: w!("runas"),
        lpFile: PCWSTR(file.as_ptr()),
        lpParameters: PCWSTR(parameters.as_ptr()),
        nShow: SW_HIDE.0,
        ..Default::default()
    };
    // SAFETY: the structure and its strings outlive the call; the process
    // handle is waited on and closed.
    unsafe {
        if ShellExecuteExW(&mut info).is_err() {
            // Most often: the user said no to the prompt.
            return Ok(false);
        }
        if info.hProcess.is_invalid() {
            return Ok(false);
        }
        let waited = WaitForSingleObject(info.hProcess, 60_000);
        let mut exit_code = 1u32;
        let _ = GetExitCodeProcess(info.hProcess, &mut exit_code);
        let _ = CloseHandle(info.hProcess);
        Ok(waited == WAIT_OBJECT_0 && exit_code == 0)
    }
}

/// Checks if the current process was activated by the Windows Share sheet
/// (`ActivationKind::ShareTarget`). If so, reads the shared storage items,
/// link, text, or bitmap, marks the share operation completed, and returns
/// the extracted [`SharedPayload`].
pub fn take_activated_share(data_dir: &Path) -> Option<SharedPayload> {
    super::with_com(|| {
        let args = AppInstance::GetActivatedEventArgs().ok()?;
        if args.Kind().ok()? != ActivationKind::ShareTarget {
            return None;
        }
        let share_args: IShareTargetActivatedEventArgs = args.cast().ok()?;
        let share_op = share_args.ShareOperation().ok()?;
        let data = share_op.Data().ok()?;
        let mut payload = SharedPayload::default();

        if let Ok(fmt) = StandardDataFormats::StorageItems()
            && data.Contains(&fmt).unwrap_or(false)
            && let Ok(op) = data.GetStorageItemsAsync()
            && let Ok(items) = op.join()
        {
            for item in items {
                if let Ok(path) = item.Path() {
                    let s = path.to_string_lossy();
                    if !s.is_empty() {
                        payload.files.push(PathBuf::from(s));
                    }
                }
            }
        }

        if payload.url.is_none()
            && let Ok(fmt) = StandardDataFormats::WebLink()
            && data.Contains(&fmt).unwrap_or(false)
            && let Ok(op) = data.GetWebLinkAsync()
            && let Ok(uri) = op.join()
            && let Ok(raw) = uri.RawUri()
        {
            let s = raw.to_string_lossy();
            if !s.is_empty() {
                payload.url = Some(s);
            }
        }

        if payload.url.is_none()
            && let Ok(fmt) = StandardDataFormats::Uri()
            && data.Contains(&fmt).unwrap_or(false)
            && let Ok(op) = data.GetUriAsync()
            && let Ok(uri) = op.join()
            && let Ok(raw) = uri.RawUri()
        {
            let s = raw.to_string_lossy();
            if !s.is_empty() {
                payload.url = Some(s);
            }
        }

        if let Ok(fmt) = StandardDataFormats::Text()
            && data.Contains(&fmt).unwrap_or(false)
            && let Ok(op) = data.GetTextAsync()
            && let Ok(text) = op.join()
        {
            let s = text.to_string_lossy();
            let trimmed = s.trim();
            if !trimmed.is_empty() {
                if payload.url.is_none() && is_share_url(trimmed) {
                    payload.url = Some(trimmed.to_owned());
                } else {
                    payload.text = Some(s);
                }
            }
        }

        if payload.files.is_empty()
            && let Ok(fmt) = StandardDataFormats::Bitmap()
            && data.Contains(&fmt).unwrap_or(false)
            && let Some(saved) = save_shared_bitmap(&data, data_dir)
        {
            payload.files.push(saved);
        }

        let _ = share_op.ReportCompleted();
        (!payload.is_empty()).then_some(payload)
    })
}

fn save_shared_bitmap(
    data: &windows::ApplicationModel::DataTransfer::DataPackageView,
    data_dir: &Path,
) -> Option<PathBuf> {
    let stream_ref = data.GetBitmapAsync().ok()?.join().ok()?;
    let stream = stream_ref.OpenReadAsync().ok()?.join().ok()?;
    let size = stream.Size().ok()?;
    let reader = DataReader::CreateDataReader(&stream).ok()?;
    let loaded = reader.LoadAsync(u32::try_from(size).unwrap_or(u32::MAX)).ok()?.join().ok()?;
    let mut bytes = vec![0u8; loaded as usize];
    reader.ReadBytes(&mut bytes).ok()?;
    if bytes.is_empty() {
        return None;
    }
    let png = if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        bytes
    } else {
        let bmp = super::image::decode(&bytes).ok()?;
        super::image::encode_png(&bmp).ok()?
    };
    let dir = data_dir.join("cache").join("shared");
    std::fs::create_dir_all(&dir).ok()?;
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_nanos());
    let path = dir.join(format!("shared-{nanos}.png"));
    std::fs::write(&path, png).ok()?;
    Some(path)
}

#[cfg(test)]
mod tests {
    use windows::{Data::Xml::Dom::XmlDocument, core::HSTRING};

    use super::*;

    #[test]
    fn registration_needs_the_capture_manifest_not_the_latest_build() {
        for old in ["", "0.1.6.999", "0.1.7", "0.1.bad.0"] {
            assert!(!supports_capture(old));
        }
        for current in ["0.1.7.0", "0.1.7.999", "0.1.10.1", "1.0.0.0"] {
            assert!(supports_capture(current));
        }
    }

    #[test]
    fn parses_cli_share_targets() {
        let files = parse_targets(&[r"C:\Users\Alice\Pictures\photo.jpg".into(), r"D:\notes.txt".into()]);
        assert_eq!(
            files,
            SharedPayload {
                files: vec![
                    PathBuf::from(r"C:\Users\Alice\Pictures\photo.jpg"),
                    PathBuf::from(r"D:\notes.txt")
                ],
                url: None,
                text: None,
            }
        );

        let link = parse_targets(&["https://example.com/watch?v=42".into()]);
        assert_eq!(
            link,
            SharedPayload {
                files: Vec::new(),
                url: Some("https://example.com/watch?v=42".into()),
                text: None,
            }
        );

        let text = parse_targets(&["Meet me at 7pm".into()]);
        assert_eq!(text, SharedPayload { files: Vec::new(), url: None, text: Some("Meet me at 7pm".into()) });
    }

    #[test]
    fn sparse_package_manifest_is_valid_xml_with_share_target() {
        let manifest_path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../installer/AppxManifest.xml");
        let xml_str = std::fs::read_to_string(&manifest_path).expect("read AppxManifest.xml");
        let doc = XmlDocument::new().unwrap();
        doc.LoadXml(&HSTRING::from(&xml_str)).expect("valid AppxManifest.xml");
        assert!(xml_str.contains(r#"Name="Nectarlink.Desktop""#));
        assert!(xml_str.contains("uap10:AllowExternalContent"));
        assert!(xml_str.contains(r#"Category="windows.shareTarget""#));
        for format in ["StorageItems", "WebLink", "Uri", "Text", "Bitmap"] {
            assert!(xml_str.contains(&format!("<uap:DataFormat>{format}</uap:DataFormat>")));
        }
        // Without braces: the schema rejects them, and the package then never registers (#84).
        assert!(xml_str.contains(r#"ToastActivatorCLSID="7B9E0E64-5C5A-4E8B-9D31-5A4C2B10F6E1""#));
    }

    #[test]
    fn the_package_name_comes_from_the_installed_manifest() {
        let manifest = include_str!("../../../installer/AppxManifest.xml");
        assert_eq!(manifest_name(manifest).as_deref(), Some("Nectarlink.Desktop"));
        assert_eq!(manifest_name(r#"<Identity Version="1.0.0.0" Name="A.B" />"#).as_deref(), Some("A.B"));
        // Only the Identity's own Name, never one further on.
        assert_eq!(manifest_name(r#"<Identity Version="1" /><Application Name="x" />"#), None);
        assert_eq!(manifest_name("<Package />"), None);
    }

    #[test]
    fn only_the_program_files_error_asks_for_admin_rights() {
        // An auto-updated install with Developer Mode on (#84).
        assert!(needs_admin(
            "Deployment failed with HRESULT: 0x80070005, Access is denied. Creating the package metadata \
             directory C:\\Program Files\\Nectarlink\\microsoft.system.package.metadata failed."
        ));
        // Without Developer Mode: admin rights don't help, so no prompt.
        assert!(!needs_admin(
            "Deployment failed with HRESULT: 0x80073CFF, To install this application you need either a \
             Windows developer license or a sideloading-enabled system."
        ));
        assert!(!needs_admin(""));
    }

    #[test]
    fn a_locked_folder_registers_only_through_the_elevated_helper() {
        assert_eq!(first_attempt(false, true), Attempt::AsUser);
        // Unlocked folders keep trying as the user, which logs why it can't.
        assert_eq!(first_attempt(false, false), Attempt::AsUser);
        assert_eq!(first_attempt(true, true), Attempt::Elevated);
        // No prompt for a registration Windows would refuse anyway.
        assert_eq!(first_attempt(true, false), Attempt::Skip);
    }

    #[test]
    fn only_folders_inside_program_files_count_as_program_files() {
        let bases = [PathBuf::from(r"C:\Program Files"), PathBuf::from(r"C:\Program Files (x86)\")];
        assert!(is_under(Path::new(r"C:\Program Files\Nectarlink"), &bases));
        assert!(is_under(Path::new(r"c:\program files (x86)\Nectarlink"), &bases));
        assert!(!is_under(Path::new(r"C:\Program Files"), &bases));
        assert!(!is_under(Path::new(r"C:\Program Files\"), &bases));
        assert!(!is_under(Path::new(r"C:\Program Files Extra\Nectarlink"), &bases));
        assert!(!is_under(Path::new(r"D:\Nectarlink"), &bases));
        assert!(!is_under(Path::new(r"C:\Program Files\Nectarlink"), &[]));
        assert!(in_program_files(&super::super::install_dir::default_dir()));
        assert!(!in_program_files(Path::new(r"C:\Nectarlink")));
    }

    #[test]
    fn a_locked_custom_folder_inherits_nothing_after_registering() {
        let icacls = |dir: &Path, args: &[&str]| {
            let status = std::process::Command::new("icacls.exe")
                .arg(dir)
                .args(args)
                .stdout(std::process::Stdio::null())
                .status()
                .unwrap();
            assert!(status.success(), "icacls {args:?}");
        };
        let base = tempfile::tempdir().unwrap();
        let dir = base.path().join("Nectarlink");
        std::fs::create_dir(&dir).unwrap();
        // Setup's own entries are explicit, so they stay; here the owner's.
        icacls(&dir, &["/grant", "*S-1-3-4:(OI)(CI)F"]);
        // A new folder inherits from the one above it: not locked.
        assert_eq!(inherits(&dir), Some(true));
        assert!(!locked_custom_folder(&dir));
        lock_again(&dir, false).unwrap();
        assert_eq!(inherits(&dir), Some(true));
        // Locked as setup leaves it.
        stop_inheriting(&dir).unwrap();
        assert!(locked_custom_folder(&dir));
        // Registering turns inheritance back on; the helper turns it off.
        icacls(&dir, &["/inheritance:e"]);
        assert_eq!(inherits(&dir), Some(true));
        lock_again(&dir, true).unwrap();
        assert_eq!(inherits(&dir), Some(false));
        // Its own entries stay, so the folder can still be used.
        std::fs::write(dir.join("probe.txt"), "ok").unwrap();
        assert_eq!(inherits(&base.path().join("missing")), None);
    }

    #[test]
    fn a_package_that_isnt_there_is_not_registered() {
        assert!(!registered("Nectarlink.NoSuchPackage"));
    }

    #[test]
    fn powershell_comes_from_the_windows_folder() {
        let windows = super::super::admin_folder::windows_dir().unwrap();
        let exe = powershell_exe(&windows);
        assert!(exe.is_absolute() && exe.is_file(), "{}", exe.display());
        assert!(exe.starts_with(windows));
    }

    #[test]
    fn powershell_gets_only_the_variables_it_needs() {
        // Whatever the account sets, only the profile's folders come along.
        let env = powershell_env(Path::new(r"C:\Windows"), |name| Some(format!("mine {name}").into()));
        let names: Vec<&str> = env.iter().map(|(name, _)| *name).collect();
        for name in ["PSModulePath", "COR_PROFILER", "COR_ENABLE_PROFILING", "APPDOMAIN_MANAGER_ASM"] {
            assert!(!names.contains(&name), "{name}");
        }
        let value = |name: &str| env.iter().find(|(n, _)| *n == name).map(|(_, v)| v.to_str().unwrap());
        assert_eq!(value("SystemRoot"), Some(r"C:\Windows"));
        assert_eq!(value("SystemDrive"), Some("C:"));
        assert_eq!(value("PATH"), Some(r"C:\Windows\System32;C:\Windows"));
        assert_eq!(value("LOCALAPPDATA"), Some("mine LOCALAPPDATA"));
        assert_eq!(names.len(), names.iter().collect::<std::collections::HashSet<_>>().len());
    }

    #[test]
    fn powershell_takes_its_commands_from_windows() {
        let out = powershell(
            "$env:PSModulePath; (Get-Command Add-AppxPackage).Name; [string](Test-Path env:CARGO_MANIFEST_DIR)",
            None,
            None,
        )
        .unwrap();
        assert!(out.status.success());
        let text = String::from_utf8(out.stdout).unwrap();
        let lines: Vec<&str> = text.lines().collect();
        let modules = powershell_exe(&super::super::admin_folder::windows_dir().unwrap())
            .with_file_name("Modules")
            .to_string_lossy()
            .to_lowercase();
        assert_eq!(lines[0].to_lowercase(), modules);
        assert_eq!(lines[1..], ["Add-AppxPackage", "False"], "cargo test's own variables stay out");
    }

    #[test]
    fn powershell_output_is_utf8_whatever_the_code_page() {
        // Cyrillic, CJK and an emoji: none of them survive an OEM code page.
        let text = "\u{41e}\u{448}\u{438}\u{431}\u{43a}\u{430} \u{9519}\u{8bef} \u{1f41d}";
        let out = powershell("$env:NECTARLINK_PACKAGE", None, Some(text)).unwrap();
        assert!(out.status.success());
        assert_eq!(String::from_utf8(out.stdout).unwrap().trim_end(), text);
    }
}
