// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Opt-in setup of the standard VB-Audio cable. Never match a different cable
//! or a physical microphone by a substring of its editable name.
#![allow(unsafe_code)]

use super::{audio, elevated};
use sha2::{Digest, Sha256};
use std::{
    fs::File,
    io::{Read, Write},
    path::Path,
    time::Duration,
};
use windows::{
    Win32::{
        Foundation::PROPERTYKEY,
        Media::Audio::{
            DEVICE_STATE_ACTIVE, DEVICE_STATE_DISABLED, DEVICE_STATE_UNPLUGGED, EDataFlow, ERole, IMMDevice,
            IMMDeviceEnumerator, MMDeviceEnumerator, eCapture, eCommunications, eConsole, eMultimedia,
            eRender,
        },
        System::{
            Com::{
                CLSCTX_ALL, CoCreateInstance, STGM_READ,
                StructuredStorage::{PROPVARIANT, PVCHF_DEFAULT, PropVariantChangeType},
            },
            Variant::VT_LPWSTR,
        },
    },
    core::{GUID, HRESULT, HSTRING, IUnknown, Interface, PCWSTR},
};

pub const ROUTE: &str = "nectarlink:vb-cable";
const ORIGINAL: &str = "CABLE Output";
const LABEL: &str = "NectarLink Microphone";
const SERVICE: &str = r"SYSTEM\CurrentControlSet\Services\VBAudioVACMME";
const UNINSTALL: &str =
    r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\VB:VBCABLE {87459874-1236-4469}";
const DESCRIPTION: PROPERTYKEY =
    PROPERTYKEY { fmtid: GUID::from_u128(0xa45c254e_df1c_4efd_8020_67d146a850e0), pid: 2 };
const ADAPTER: PROPERTYKEY =
    PROPERTYKEY { fmtid: GUID::from_u128(0x026e516e_b814_414b_83cd_856d6fef4822), pid: 2 };

#[derive(Default, Debug)]
pub struct Cable {
    pub render: String,
    capture: String,
    pub name: String,
    present: bool,
}

impl Cable {
    pub fn ready(&self) -> bool {
        !self.render.is_empty() && !self.capture.is_empty()
    }

    pub fn state(&self) -> &'static str {
        if !self.present {
            "missing"
        } else if !self.ready() {
            "blocked"
        } else if self.name == ORIGINAL {
            "stock"
        } else if self.name == LABEL {
            "named"
        } else {
            "custom"
        }
    }
}

fn adapter(name: &str) -> bool {
    let name = name
        .split_once("- ")
        .filter(|(n, _)| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
        .map(|(_, label)| label)
        .unwrap_or(name);
    name.eq_ignore_ascii_case("VB-Audio Virtual Cable")
}

fn property(device: &IMMDevice, key: &PROPERTYKEY) -> Option<String> {
    // SAFETY: A read-only property store on a live endpoint in the calling apartment.
    unsafe { device.OpenPropertyStore(STGM_READ).ok()?.GetValue(key).ok().map(|v| v.to_string()) }
}

fn enumerator() -> windows::core::Result<IMMDeviceEnumerator> {
    // SAFETY: callers hold a ComGuard.
    unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }
}

fn inspect() -> windows::core::Result<Cable> {
    let _guard = audio::ComGuard::new();
    let devices = enumerator()?;
    let mut cable = Cable::default();
    // Include disabled endpoints so setup doesn't reinstall an existing cable.
    // SAFETY: all endpoint objects stay within this COM apartment.
    unsafe {
        for flow in [eCapture, eRender] {
            let list = devices.EnumAudioEndpoints(
                flow,
                windows::Win32::Media::Audio::DEVICE_STATE(
                    DEVICE_STATE_ACTIVE.0 | DEVICE_STATE_DISABLED.0 | DEVICE_STATE_UNPLUGGED.0,
                ),
            )?;
            for i in 0..list.GetCount()? {
                let item = list.Item(i)?;
                if !property(&item, &ADAPTER).is_some_and(|s| adapter(&s)) {
                    continue;
                }
                cable.present = true;
                if item.GetState()? != DEVICE_STATE_ACTIVE {
                    continue;
                }
                let Some(id) = audio::device_id_string(&item) else { continue };
                let Some(desc) = property(&item, &DESCRIPTION) else { continue };
                if flow == eCapture {
                    if !cable.capture.is_empty() {
                        return Ok(Cable { present: true, ..Default::default() });
                    }
                    cable.capture = id;
                    cable.name = desc;
                } else if desc == "CABLE Input" {
                    if !cable.render.is_empty() {
                        return Ok(Cable { present: true, ..Default::default() });
                    }
                    cable.render = id;
                }
            }
        }
    }
    // A disabled adapter or a pending reboot can leave no endpoints.
    // Setup must never toggle an existing driver off.
    if !cable.present {
        cable.present = registered(UNINSTALL);
    }
    Ok(cable)
}

pub fn detect() -> Cable {
    inspect().unwrap_or_else(|_| Cable { present: true, ..Default::default() })
}

fn default_id(flow: EDataFlow, role: ERole) -> Option<String> {
    let _guard = audio::ComGuard::new();
    // SAFETY: The endpoint is held while copying its ID.
    unsafe { audio::device_id_string(&enumerator().ok()?.GetDefaultAudioEndpoint(flow, role).ok()?) }
}

fn defaults() -> Vec<(EDataFlow, ERole, String)> {
    let mut ids = Vec::new();
    for flow in [eRender, eCapture] {
        for role in [eConsole, eMultimedia, eCommunications] {
            if let Some(id) = default_id(flow, role) {
                ids.push((flow, role, id));
            }
        }
    }
    ids
}

fn restore_defaults(before: &[(EDataFlow, ERole, String)]) {
    let _guard = audio::ComGuard::new();
    let Ok(devices) = enumerator() else { return };
    for (flow, role, id) in before {
        let Some(now) = default_id(*flow, *role) else { continue };
        if *id == now {
            continue;
        }
        // Only undo switches to the newly installed cable.
        // SAFETY: GetDevice copies the string in this call.
        if let Ok(item) = unsafe { devices.GetDevice(&HSTRING::from(&now)) }
            && property(&item, &ADAPTER).is_some_and(|s| adapter(&s))
            && let Err(e) = audio::set_default_roles(id, &[*role])
        {
            tracing::warn!(%e, "could not restore a default after cable setup");
        }
    }
}

fn rename(cable: &Cable, restore: bool) -> Result<(), String> {
    let (from, to) = if restore { (LABEL, ORIGINAL) } else { (ORIGINAL, LABEL) };
    if !cable.ready() || cable.name != from {
        return Err("Not a stock VB-CABLE recording endpoint".into());
    }
    let _guard = audio::ComGuard::new();
    let id = HSTRING::from(&cable.capture);
    let set_name = || -> windows::core::Result<()> {
        // Windows 10/11 IPolicyConfig, as in audio::set_default_roles. Slot 12
        // sets a property. FALSE selects the endpoint store instead of effects.
        type SetValue = unsafe extern "system" fn(
            *mut std::ffi::c_void,
            PCWSTR,
            i32,
            *const PROPERTYKEY,
            *const PROPVARIANT,
        ) -> HRESULT;
        // SAFETY: query the exact interface, take ownership of the reference, and keep
        // the ID and VT_LPWSTR string alive through SetPropertyValue.
        unsafe {
            let client: IUnknown = CoCreateInstance(&audio::CLSID_POLICY_CONFIG, None, CLSCTX_ALL)?;
            let mut raw = std::ptr::null_mut();
            client.query(&audio::IID_POLICY_CONFIG, &mut raw).ok()?;
            let policy = IUnknown::from_raw(raw);
            let vtable = *raw.cast::<*const usize>();
            let set: SetValue = std::mem::transmute(*vtable.add(12));
            let mut value = PROPVARIANT::default();
            PropVariantChangeType(&mut value, &PROPVARIANT::from(to), PVCHF_DEFAULT, VT_LPWSTR)?;
            set(policy.as_raw(), PCWSTR(id.as_ptr()), 0, &DESCRIPTION, &value).ok()
        }
    };
    set_name().map_err(|e| e.to_string())?;
    for _ in 0..10 {
        std::thread::sleep(Duration::from_millis(100));
        let current = detect();
        if current.capture == cable.capture && current.name == to {
            return Ok(());
        }
    }
    Err("Windows did not confirm the recording device name".into())
}

const URL: &str = "https://download.vb-audio.com/Download_CABLE/VBCABLE_Driver_Pack46.zip";
const SETUP: &str = "VBCABLE_Setup_x64.exe";
const INSTALL: &str = "--install-vb-cable";
const REMOVE: &str = "--remove-vb-cable";
// Pack 46 and its signed x64 setup program. Review both before changing either digest.
const ZIP_SHA: &str = "bc44e8974191a5a2427d6c979e2dab08dbb09925f3f435dfa2f0ba3e45b6eb90";
const EXE_SHA: &str = "734c35dfa6d98f48782a451633ceb471166ec70d60482fd89a1123d0ee3c4f41";

fn checked(bytes: &[u8], expected: &str) -> Result<(), String> {
    if data_encoding::HEXLOWER.encode(&Sha256::digest(bytes)) != expected {
        return Err("Unexpected VB-CABLE package".into());
    }
    Ok(())
}

fn unpack(bytes: &[u8], dir: &Path) -> Result<(), String> {
    checked(bytes, ZIP_SHA)?;
    for (name, content) in crate::phone_install::unzip(bytes, |_| true)? {
        if Path::new(&name).file_name() != Some(name.as_ref()) || name.contains(':') {
            return Err("Unexpected path in the VB-CABLE distribution".into());
        }
        File::create_new(dir.join(name))
            .and_then(|mut f| f.write_all(&content))
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}

fn registered(key: &str) -> bool {
    super::shell::key_exists(windows::Win32::System::Registry::HKEY_LOCAL_MACHINE, key)
}

fn removal_result(code: Option<u32>, registered: bool, ready: bool) -> &'static str {
    if code == Some(0) && !registered && !ready { "removed" } else { "remove_failed" }
}

fn read_setup(path: &Path) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    File::open(path).and_then(|f| f.take(2_000_000).read_to_end(&mut bytes)).map_err(|e| e.to_string())?;
    checked(&bytes, EXE_SHA)?;
    Ok(bytes)
}

fn run_driver(dir: &Path, remove: bool) -> Result<(), String> {
    let setup = dir.join(SETUP);
    if remove {
        // Use the installed copy offline. Never execute a registry command or
        // run from a folder that another user could populate with DLLs.
        if !registered(SERVICE) || !registered(UNINSTALL) {
            return Err("Missing VB-CABLE registration".into());
        }
        let installed = super::shell::read_reg_sz(
            windows::Win32::System::Registry::HKEY_LOCAL_MACHINE,
            UNINSTALL,
            "UninstallString",
        )
        .ok_or("Missing VB-CABLE setup")?;
        let path = Path::new(installed.trim_matches('"'));
        if !matches!(path.components().next(), Some(std::path::Component::Prefix(p)) if matches!(p.kind(), std::path::Prefix::Disk(_)))
            || !path.is_absolute()
            || path.file_name() != setup.file_name()
        {
            return Err("Unexpected VB-CABLE setup path".into());
        }
        let bytes = read_setup(path)?;
        File::create_new(&setup).and_then(|mut f| f.write_all(&bytes)).map_err(|e| e.to_string())?;
    } else {
        let bytes = super::http::get(URL, 2_000_000)?;
        unpack(&bytes, dir)?;
        read_setup(&setup)?;
        if detect().present {
            return Err("Cable already present".into());
        }
    }
    let status = std::process::Command::new(setup)
        .current_dir(dir)
        .args([if remove { "-u" } else { "-i" }, "-h"])
        .status()
        .map_err(|e| e.to_string())?;
    if !matches!(status.code(), Some(0 | 3010)) {
        return Err("VB-CABLE setup failed".into());
    }
    Ok(())
}

/// The elevated copy accepts exactly one fixed operation and no paths or URLs.
pub fn handle_setup() -> Option<std::process::ExitCode> {
    use std::process::ExitCode;
    let mut args = std::env::args_os().skip(1);
    let remove = match args.next()?.to_str()? {
        INSTALL => false,
        REMOVE => true,
        _ => return None,
    };
    if args.next().is_some() || !elevated::is_elevated() {
        return Some(ExitCode::FAILURE);
    }
    let Some(parent) = super::admin_folder::windows_dir() else { return Some(ExitCode::FAILURE) };
    let name = format!("NectarLink-Mic-{:032x}", rand::random::<u128>());
    let Ok(dir) = super::admin_folder::create(&parent, &name) else { return Some(ExitCode::FAILURE) };
    let result = run_driver(&dir, remove);
    let _ = std::fs::remove_dir_all(dir);
    Some(if result.is_ok() { ExitCode::SUCCESS } else { ExitCode::FAILURE })
}

fn setup(remove: bool) -> Result<&'static str, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let before = if remove { Vec::new() } else { defaults() };
    let process = match elevated::start(&exe, if remove { REMOVE } else { INSTALL }) {
        Ok(p) => p,
        Err(elevated::Error::Declined) => return Ok(""),
        Err(elevated::Error::Other(e)) => return Err(e),
    };
    let code = process.wait(Duration::from_secs(300));
    if remove {
        // Keep the saved route so a missing mic never falls back to the speakers.
        for _ in 0..18 {
            if code != Some(0) || (!registered(UNINSTALL) && !detect().ready()) {
                break;
            }
            std::thread::sleep(Duration::from_millis(450));
        }
        return Ok(removal_result(code, registered(UNINSTALL), detect().ready()));
    }

    let mut device = detect();
    for _ in 0..18 {
        if device.ready() || code != Some(0) {
            break;
        }
        std::thread::sleep(Duration::from_millis(450));
        device = detect();
    }
    restore_defaults(&before);
    if code != Some(0) || (!device.ready() && !registered(UNINSTALL)) {
        return Err(format!("VB-CABLE setup returned {code:?} without a usable pair"));
    }
    // Remember the destination even if Windows needs a restart to expose it.
    crate::phone_mic::set_output(ROUTE.to_owned());
    if device.state() == "stock"
        && let Err(e) = rename(&device, false)
    {
        tracing::warn!(%e, "VB-CABLE is ready with its original name");
        return Ok("unchanged");
    }
    Ok("restart")
}

pub fn run(action: &str) -> &'static str {
    let cable = detect();
    match action {
        "remove" => setup(true).unwrap_or_else(|e| {
            tracing::warn!(%e, "microphone removal failed");
            "remove_failed"
        }),
        "install" if !cable.present => setup(false).unwrap_or_else(|e| {
            tracing::warn!(%e, "microphone setup failed");
            "failed"
        }),
        "use" if cable.ready() => {
            crate::phone_mic::set_output(ROUTE.to_owned());
            ""
        }
        "rename" | "restore" if cable.ready() => {
            if let Err(e) = rename(&cable, action == "restore") {
                tracing::warn!(%e, "recording device name unchanged");
                "unchanged"
            } else {
                ""
            }
        }
        _ => "check",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn removal_requires_a_successful_exit_and_disappearing_registration_and_pair() {
        assert_eq!(removal_result(Some(0), false, false), "removed");

        for code in [Some(1), None, Some(1223)] {
            assert_eq!(removal_result(code, false, false), "remove_failed");
        }
        assert_eq!(removal_result(Some(0), true, false), "remove_failed");
        assert_eq!(removal_result(Some(0), false, true), "remove_failed");
    }

    #[test]
    fn only_the_standard_cable_can_be_set_up() {
        assert!(adapter("VB-Audio Virtual Cable"));
        assert!(adapter("2- VB-Audio Virtual Cable"));
        for other in
            ["CABLE Output", "VB-Audio Virtual Cable A", "NectarLink Microphone", "VB-Audio VoiceMeeter VAIO"]
        {
            assert!(!adapter(other));
        }
        let mut c = Cable::default();
        assert_eq!(c.state(), "missing");
        c.present = true;
        c.render = "out".into();
        assert_eq!(c.state(), "blocked");
        c.capture = "in".into();
        c.name = "My workflow".into();
        assert_eq!(c.state(), "custom");
        assert!(rename(&c, false).is_err() && rename(&c, true).is_err());
        c.name = ORIGINAL.into();
        assert_eq!(c.state(), "stock");
        c.name = LABEL.into();
        assert_eq!(c.state(), "named");
    }

    #[test]
    fn a_substituted_setup_package_is_never_opened() {
        let dir = tempfile::tempdir().unwrap();
        assert!(unpack(b"wrong file", dir.path()).is_err());
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
    }

    #[test]
    #[ignore = "requires the separately distributed VB-Audio package"]
    fn reviewed_package_extracts_without_running_the_installer() {
        let dir = tempfile::tempdir().unwrap();
        let package = std::env::var_os("NECTARLINK_MIC_PACKAGE").unwrap();
        let bytes = std::fs::read(Path::new(&package).join("VB-CABLE/VBCABLE_Driver_Pack46.zip")).unwrap();
        unpack(&bytes, dir.path()).unwrap();
        assert!(read_setup(&dir.path().join(SETUP)).is_ok());
        assert!(read_setup(&dir.path().join("VBCABLE_Setup.exe")).is_err());
        assert!(dir.path().join("vbaudio_cable64_win10.cat").is_file());
    }
}
