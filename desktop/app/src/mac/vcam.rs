// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! macOS CoreMediaIO Camera Extension (`CMIOExtension`) discovery, registration,
//! and CoreMediaIO frame sink for `"NectarLink Webcam"`.

use std::{
    ffi::{CString, c_char, c_int, c_void},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{
        Mutex, OnceLock,
        atomic::{AtomicBool, AtomicI32, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

use nectarlink_core::WebcamPicture;

use crate::i18n::tr;

/// The extension's bundle ID. macOS only installs a system extension whose ID
/// starts with its host app's (`app.nectarlink.desktop`).
pub const BUNDLE_ID: &str = "app.nectarlink.desktop.camera-extension";
pub const EXTENSION_BUNDLE_NAME: &str = "app.nectarlink.desktop.camera-extension.systemextension";
pub const REGISTER_ARG: &str = "--register-vcam";
pub const UNREGISTER_ARG: &str = "--unregister-vcam";

/// Parses `systemextensionsctl list` output and returns `true` when
/// [`BUNDLE_ID`] is both activated and enabled (`[activated enabled]`).
pub fn parse_systemextensionsctl_list(output: &str) -> bool {
    active_extension(output).is_some()
}

/// What follows [`BUNDLE_ID`] on the line of the extension that's activated
/// and enabled: its versions, name and state.
fn active_extension(output: &str) -> Option<&str> {
    output.lines().find_map(|line| {
        let rest = &line[line.find(BUNDLE_ID)? + BUNDLE_ID.len()..];
        let boundary_ok = rest.is_empty() || rest.starts_with(char::is_whitespace) || rest.starts_with('(');
        (boundary_ok && line.contains("[activated enabled]")).then_some(rest)
    })
}

/// The installed extension's version as `systemextensionsctl list` shows it,
/// "short version/bundle version".
fn installed_version(output: &str) -> Option<&str> {
    let version = active_extension(output)?.trim_start().strip_prefix('(')?;
    version.split_once(')').map(|(version, _)| version)
}

/// The version of the extension whose `Info.plist` this is, written the same way.
fn bundled_version(plist: &str) -> Option<String> {
    let value = |key: &str| {
        let after = plist.split_once(&format!("<key>{key}</key>"))?.1;
        let value = after.trim_start().strip_prefix("<string>")?;
        value.split_once("</string>").map(|(value, _)| value.trim().to_owned())
    };
    Some(format!("{}/{}", value("CFBundleShortVersionString")?, value("CFBundleVersion")?))
}

/// The system extensions macOS knows, as `systemextensionsctl list` prints them.
fn list_extensions() -> Option<String> {
    ["/usr/bin/systemextensionsctl", "systemextensionsctl"].into_iter().find_map(|bin| {
        let out = Command::new(bin).arg("list").stdin(Stdio::null()).stderr(Stdio::null()).output().ok()?;
        out.status.success().then(|| String::from_utf8_lossy(&out.stdout).into_owned())
    })
}

/// How long after a set-up or removal macOS's list may still change.
const SETTLES_IN: Duration = Duration::from_secs(10);

/// Whether the extension is registered, as last read. Asking starts a program,
/// and only a set-up or removal changes the answer.
struct Registered {
    answer: Option<bool>,
    changed_at: Option<Instant>,
}

impl Registered {
    /// The answer that still holds, or `None` when macOS has to be asked.
    fn known(&self, now: Instant) -> Option<bool> {
        let settling = self.changed_at.is_some_and(|at| now.saturating_duration_since(at) < SETTLES_IN);
        if settling { None } else { self.answer }
    }
}

static REGISTERED: Mutex<Registered> = Mutex::new(Registered { answer: None, changed_at: None });

fn registered() -> std::sync::MutexGuard<'static, Registered> {
    REGISTERED.lock().unwrap_or_else(|e| e.into_inner())
}

/// A set-up or removal starts or ended: macOS is asked again.
fn registration_changed() {
    *registered() = Registered { answer: None, changed_at: Some(Instant::now()) };
}

/// Returns `true` if the NectarLink CoreMediaIO Camera Extension is currently
/// activated and enabled in macOS (`systemextensionsctl list`). Never for a
/// copy of NectarLink that can't install it.
pub fn is_registered() -> bool {
    if !can_install() {
        return false;
    }
    // Held while asking, so callers at the same moment ask once.
    let mut registered = registered();
    if let Some(known) = registered.known(Instant::now()) {
        return known;
    }
    let answer = list_extensions().is_some_and(|list| parse_systemextensionsctl_list(&list));
    registered.answer = Some(answer);
    answer
}

/// After an app update, asks macOS to replace the camera extension with the
/// one in this copy of NectarLink: macOS keeps the installed one until asked.
/// Waits for macOS, so off the main thread.
fn update_extension() {
    if !is_registered() {
        return;
    }
    let bundled = extension_bundle_path()
        .and_then(|bundle| std::fs::read_to_string(bundle.join("Contents/Info.plist")).ok())
        .and_then(|plist| bundled_version(&plist));
    let list = list_extensions().unwrap_or_default();
    let (Some(bundled), Some(installed)) = (bundled, installed_version(&list)) else { return };
    if bundled == installed {
        return;
    }
    tracing::info!(installed, bundled, "updating the camera extension");
    let result = request_extension(false);
    AWAITING_APPROVAL.store(false, Ordering::Relaxed);
    registration_changed();
    match result {
        Ok(()) => set_status(""),
        Err(error) => {
            tracing::warn!(%error, "couldn't update the camera extension");
            set_status(error);
        }
    }
}

/// [`update_extension`] on its own thread, once at start.
pub fn update_in_background() {
    if can_install() {
        let _ = thread::Builder::new().name("vcam-update".into()).spawn(update_extension);
    }
}

/// Locates the `.systemextension` bundle inside the `.app` bundle (or alongside
/// the executable in development builds).
pub fn extension_bundle_path() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let exe_dir = exe.parent()?;
    find_extension_bundle_near(exe_dir)
}

fn find_extension_bundle_near(exe_dir: &Path) -> Option<PathBuf> {
    let candidates = [
        exe_dir.join("../Library/SystemExtensions").join(EXTENSION_BUNDLE_NAME),
        exe_dir.join("../Library/SystemExtensions/NectarLinkCamera.systemextension"),
        exe_dir.join(EXTENSION_BUNDLE_NAME),
        exe_dir.join("NectarLinkCamera.systemextension"),
    ];
    candidates.into_iter().find(|p| p.is_dir())
}

/// Returns `true` when the macOS Camera Extension is registered or its
/// `.systemextension` bundle is present in the app bundle.
pub fn is_available() -> bool {
    extension_bundle_path().is_some() || is_registered()
}

/// How long to wait for the user to approve the extension in System Settings.
const APPROVAL_TIMEOUT_SECS: c_int = 15 * 60;

/// macOS is waiting for the user to allow the extension in System Settings.
static AWAITING_APPROVAL: AtomicBool = AtomicBool::new(false);
static SETUP_STATUS: Mutex<String> = Mutex::new(String::new());
static STATUS_HOOK: OnceLock<Box<dyn Fn() + Send + Sync>> = OnceLock::new();

/// Whether macOS is waiting for the user to allow the extension.
pub fn awaiting_approval() -> bool {
    AWAITING_APPROVAL.load(Ordering::Relaxed)
}

/// Opens System Settings at Login Items & Extensions, where the extension is allowed.
pub fn open_approval_settings() {
    let mut cmd = Command::new("/usr/bin/open");
    cmd.arg("x-apple.systempreferences:com.apple.LoginItems-Settings.extension");
    let _ = super::spawn_and_reap(cmd);
}

/// What the last "Set up" is waiting for or why it failed, ready to show;
/// empty when there is nothing to say.
pub fn setup_status() -> String {
    SETUP_STATUS.lock().map(|s| s.clone()).unwrap_or_default()
}

/// Calls `hook` whenever [`setup_status`] changes, from the setup thread.
pub fn set_status_hook(hook: impl Fn() + Send + Sync + 'static) {
    let _ = STATUS_HOOK.set(Box::new(hook));
}

fn set_status(text: impl Into<String>) {
    let text = text.into();
    if let Ok(mut s) = SETUP_STATUS.lock() {
        if *s == text {
            return;
        }
        *s = text;
    }
    if let Some(hook) = STATUS_HOOK.get() {
        hook();
    }
}

fn approval_message() -> String {
    tr!(
        "Webcam",
        "Waiting for your approval: turn on NectarLink Webcam in System Settings › General › Login Items & Extensions › Camera Extensions."
    )
}

// `cpp/mac_sysext.mm`. It runs in this executable because macOS only honors the
// system-extension entitlement for an app bundle's main executable.
const SYSEXT_DONE: c_int = 0;
const SYSEXT_RESTART: c_int = 2;
const SYSEXT_TIMEOUT: c_int = 3;

#[allow(unsafe_code)]
unsafe extern "C" {
    fn nl_sysext_request(
        bundle_id: *const c_char,
        deactivate: c_int,
        timeout_secs: c_int,
        on_approval: extern "C" fn(*mut c_void),
        ctx: *mut c_void,
        error_code: *mut c_int,
        error_text: *mut c_char,
        error_text_len: usize,
    ) -> c_int;
    fn nl_sysext_can_install() -> c_int;
}

/// Whether this copy of NectarLink may install the camera extension. macOS
/// only lets an app signed with an Apple Developer ID, and a provisioning
/// profile that allows system extensions, install one; an ad-hoc signed build
/// can't. The signature doesn't change while the app runs, so it's read once.
#[allow(unsafe_code)]
pub fn can_install() -> bool {
    static CAN_INSTALL: OnceLock<bool> = OnceLock::new();
    // SAFETY: takes no arguments and only reads this process's own signature.
    *CAN_INSTALL.get_or_init(|| unsafe { nl_sysext_can_install() } != 0)
}

extern "C" fn on_approval_needed(_ctx: *mut c_void) {
    AWAITING_APPROVAL.store(true, Ordering::Relaxed);
    set_status(approval_message());
}

/// Words for an `OSSystemExtensionError` code, the system's own `text` when
/// there are none better.
fn describe_sysext_error(code: i32, text: &str) -> String {
    match code {
        2 => tr!(
            "Webcam",
            "macOS didn't let this copy of NectarLink install the camera extension: its signature or provisioning profile doesn't allow system extensions."
        ),
        3 => tr!("Webcam", "Move NectarLink.app to the Applications folder, then try again."),
        4 => tr!("Webcam", "The camera extension isn't inside this copy of NectarLink.app."),
        8..=10 => tr!("Webcam", "macOS rejected the camera extension: %1", text),
        11 | 12 => tr!("Webcam", "The camera extension request was canceled."),
        13 => tr!(
            "Webcam",
            "Allow NectarLink Webcam in System Settings › General › Login Items & Extensions › Camera Extensions, then try again."
        ),
        _ if text.is_empty() => tr!("Webcam", "The camera extension request failed (%1).", code),
        _ => tr!("Webcam", "The camera extension request failed: %1", text),
    }
}

#[allow(unsafe_code)]
/// Asks macOS to activate (or remove) the camera extension and waits, telling
/// the status hook if the user has to approve it. Fails with a message fit to show.
fn request_extension(deactivate: bool) -> Result<(), String> {
    let id = CString::new(BUNDLE_ID).map_err(|e| e.to_string())?;
    let mut code: c_int = 0;
    let mut text = [0 as c_char; 512];
    // SAFETY: `id` and `text` outlive the call, and `text`'s length is passed along.
    let result = unsafe {
        nl_sysext_request(
            id.as_ptr(),
            c_int::from(deactivate),
            APPROVAL_TIMEOUT_SECS,
            on_approval_needed,
            std::ptr::null_mut(),
            &mut code,
            text.as_mut_ptr(),
            text.len(),
        )
    };
    match result {
        SYSEXT_DONE => Ok(()),
        SYSEXT_RESTART => {
            Err(tr!("Webcam", "The camera extension will be ready after you restart your Mac."))
        }
        SYSEXT_TIMEOUT => Err(tr!(
            "Webcam",
            "The camera extension wasn't approved in time. Click Set up again, then turn on NectarLink Webcam in System Settings › General › Login Items & Extensions › Camera Extensions."
        )),
        _ => {
            // SAFETY: the function wrote a NUL-terminated string into `text` on failure.
            let text = unsafe { std::ffi::CStr::from_ptr(text.as_ptr()) }.to_string_lossy().into_owned();
            Err(describe_sysext_error(code, &text))
        }
    }
}

/// Activates the camera extension through `OSSystemExtensionManager` when it's
/// bundled in a signed `.app`. macOS may ask the user to approve it.
pub fn register_hklm() -> Result<(), String> {
    if is_registered() {
        return Ok(());
    }
    if extension_bundle_path().is_none() {
        return Err(tr!(
            "Webcam",
            "This copy of NectarLink doesn't include the camera extension. Install NectarLink from its DMG into the Applications folder."
        ));
    }
    request_extension(false)
}

/// Deactivates the camera extension through `OSSystemExtensionManager`.
pub fn unregister_hklm() -> Result<(), String> {
    if !is_registered() {
        return Ok(());
    }
    request_extension(true)
}

/// Runs Camera Extension registration or unregistration on a background thread
/// and invokes `on_done` with whether the operation succeeded. A failure or a
/// wait for approval is left in [`setup_status`].
pub fn run_elevated(arg: &'static str, on_done: impl FnOnce(bool) + Send + 'static) {
    thread::spawn(move || {
        AWAITING_APPROVAL.store(false, Ordering::Relaxed);
        set_status("");
        registration_changed();
        let res = match arg {
            REGISTER_ARG => register_hklm(),
            UNREGISTER_ARG => unregister_hklm(),
            _ => Err(format!("unknown vcam action: {arg}")),
        };
        AWAITING_APPROVAL.store(false, Ordering::Relaxed);
        registration_changed();
        match &res {
            Ok(()) => set_status(""),
            Err(e) => {
                tracing::warn!(error = %e, arg, "macOS virtual camera setup failed");
                set_status(e.clone());
            }
        }
        on_done(res.is_ok());
    });
}

// `cpp/mac_vcam.mm`: pushes frames into the camera extension's sink stream.
#[allow(unsafe_code)]
unsafe extern "C" {
    fn nl_vcam_send(
        bgrx: *const u8,
        width: u32,
        height: u32,
        mirror: bool,
        find_bars: bool,
        picture_x: u32,
        picture_y: u32,
        picture_width: u32,
        picture_height: u32,
    ) -> c_int;
    fn nl_vcam_stop();
}

/// What the last `nl_vcam_send` said, so a failure is logged once, not per frame.
static LAST_SEND_CODE: AtomicI32 = AtomicI32::new(0);

fn describe_send_error(code: c_int) -> &'static str {
    match code {
        1 => "the NectarLink Webcam device isn't there (is the camera extension running?)",
        2 => "the camera extension has no input stream (an older extension: set it up again in Settings)",
        3 => "CoreMediaIO refused the camera extension's frame queue",
        4 => "CoreMediaIO wouldn't start the camera extension's input stream (is camera access blocked?)",
        6 => "the camera extension stopped taking frames; reconnecting",
        _ => "unknown error",
    }
}

/// Which part of a frame is the picture to show.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Picture {
    /// All of it: a video file, a window, the phone's screen.
    Whole,
    /// The box the phone said it put the picture in, between its letterbox bars.
    Boxed(WebcamPicture),
    /// The phone's camera from a phone that doesn't say: look for the bars.
    FindBars,
}

/// Active macOS virtual camera frame sink bridging `webcam.rs` decoded BGRX
/// frames to `NectarLinkCamera.systemextension` through its CoreMediaIO sink stream.
#[derive(Debug, Default)]
pub struct VirtualCameraHandle;

impl VirtualCameraHandle {
    /// The sink connects on the first frame, once the extension is running.
    #[allow(clippy::unnecessary_wraps)]
    pub fn start() -> Result<Self, String> {
        Ok(Self)
    }

    /// Sends a live BGRX frame to the camera extension, showing `picture` of it.
    #[allow(unsafe_code, clippy::too_many_arguments)]
    pub fn write_frame(
        &self,
        _phone_name: &str,
        width: u32,
        height: u32,
        _timestamp_us: u64,
        bgrx: &[u8],
        mirror: bool,
        picture: Picture,
    ) {
        let Some(needed) = (width as usize).checked_mul(height as usize).and_then(|n| n.checked_mul(4))
        else {
            return;
        };
        if bgrx.len() < needed {
            return;
        }
        let (find_bars, b) = match picture {
            Picture::Whole => (false, WebcamPicture { x: 0, y: 0, width: 0, height: 0 }),
            Picture::Boxed(b) => (false, b),
            Picture::FindBars => (true, WebcamPicture { x: 0, y: 0, width: 0, height: 0 }),
        };
        // SAFETY: `bgrx` holds `width * height` BGRX pixels, checked above.
        let code = unsafe {
            nl_vcam_send(bgrx.as_ptr(), width, height, mirror, find_bars, b.x, b.y, b.width, b.height)
        };
        let previous = LAST_SEND_CODE.swap(code, Ordering::Relaxed);
        if code != previous {
            if code == 0 {
                tracing::info!("macOS virtual camera is receiving frames");
            } else {
                tracing::warn!(
                    code,
                    reason = describe_send_error(code),
                    "macOS virtual camera can't send frames"
                );
            }
        }
    }

    /// Stops sending: the extension shows its idle slate again.
    #[allow(unsafe_code)]
    pub fn set_idle(&self, _phone_name: &str) {
        // SAFETY: takes no arguments.
        unsafe { nl_vcam_stop() };
        LAST_SEND_CODE.store(0, Ordering::Relaxed);
    }
}

impl Drop for VirtualCameraHandle {
    fn drop(&mut self) {
        self.set_idle("");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_systemextensionsctl_list_matches_activated_enabled() {
        let sample = "\
5 extension(s)
--- com.apple.system_extension.cmio (Go to 'System Settings > General > Login Items & Extensions > Camera Extensions')
enabled\tactive\tteamID\tbundleID (version)\tname\t[state]
*\t*\tABC1234567\tapp.nectarlink.desktop.camera-extension (0.1.0/1)\tNectarLink Webcam\t[activated enabled]
";
        assert!(parse_systemextensionsctl_list(sample));
    }

    #[test]
    fn parse_systemextensionsctl_list_ignores_waiting_for_user_and_other_bundles() {
        let waiting = "\
--- com.apple.system_extension.cmio
\t*\tABC1234567\tapp.nectarlink.desktop.camera-extension (0.1.0/1)\tNectarLink Webcam\t[activated waiting for user]
";
        assert!(!parse_systemextensionsctl_list(waiting));

        let other = "\
--- com.apple.system_extension.cmio
*\t*\tR84MX49LQY\tcom.iriun.macwebcam.extension (1.2/3)\tExtension\t[activated enabled]
";
        assert!(!parse_systemextensionsctl_list(other));
    }

    #[test]
    fn the_installed_and_bundled_versions_compare() {
        let list = "\
--- com.apple.system_extension.cmio
\t\tABC1234567\tapp.nectarlink.desktop.camera-extension (0.1.6/0.1.6)\tNectarLink Webcam\t[terminated waiting to uninstall on reboot]
*\t*\tABC1234567\tapp.nectarlink.desktop.camera-extension (0.1.8-nightly.3/108003)\tNectarLink Webcam\t[activated enabled]
";
        assert_eq!(installed_version(list), Some("0.1.8-nightly.3/108003"));
        assert_eq!(installed_version("--- com.apple.system_extension.cmio\n"), None);

        let plist = |short: &str, bundle: &str| {
            include_str!("../../../vcam/macos/NectarLinkCamera/Info.plist.in")
                .replace("@VERSION@", short)
                .replace("@BUNDLE_VERSION@", bundle)
        };
        assert_eq!(bundled_version(&plist("0.1.8-nightly.3", "108003")).as_deref(), installed_version(list));
        assert_ne!(bundled_version(&plist("0.1.8-nightly.4", "108004")).as_deref(), installed_version(list));
        assert_eq!(bundled_version("<plist/>"), None);
    }

    #[test]
    fn the_registration_is_asked_again_only_around_a_change() {
        let now = Instant::now();
        let mut state = Registered { answer: None, changed_at: None };
        assert_eq!(state.known(now), None, "not asked yet");
        state.answer = Some(true);
        assert_eq!(state.known(now), Some(true));
        state.changed_at = Some(now);
        assert_eq!(state.known(now + Duration::from_secs(1)), None, "macOS's list may trail");
        assert_eq!(state.known(now + SETTLES_IN), Some(true));
    }

    #[test]
    fn describe_sysext_error_explains_the_codes_users_hit() {
        assert!(describe_sysext_error(2, "").contains("provisioning profile"));
        assert!(describe_sysext_error(3, "").contains("Applications folder"));
        assert!(describe_sysext_error(13, "").contains("Camera Extensions"));
        assert!(describe_sysext_error(10, "blocked").contains("blocked"));
        assert!(describe_sysext_error(99, "Boom").contains("Boom"));
        assert!(describe_sysext_error(99, "").contains("99"));
    }

    #[test]
    fn find_extension_bundle_in_app_layout() {
        let root = std::env::temp_dir().join(format!("nl_vcam_bundle_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let macos_dir = root.join("NectarLink.app/Contents/MacOS");
        let sysx_dir =
            root.join("NectarLink.app/Contents/Library/SystemExtensions").join(EXTENSION_BUNDLE_NAME);
        std::fs::create_dir_all(&macos_dir).unwrap();
        std::fs::create_dir_all(&sysx_dir).unwrap();

        let found = find_extension_bundle_near(&macos_dir);
        assert_eq!(found.and_then(|p| p.canonicalize().ok()), sysx_dir.canonicalize().ok());

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn virtual_camera_handle_starts_and_clears_idle_frame() {
        let handle = VirtualCameraHandle::start().expect("should start the macOS vcam handle");
        handle.set_idle("Test Phone");
        drop(handle);
    }
}
