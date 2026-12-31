// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Opt-in setup of the standard VB-Audio cable. Never match a different cable
//! or a physical microphone by a substring of its editable name.
//!
//! This side runs as the user: it finds the cable, names it and looks after the
//! default devices ([`kept`]). Installing and removing is [`helper`]'s, as
//! administrator.
#![allow(unsafe_code)]

use super::{audio, elevated};
use std::time::Duration;
use windows::{
    Win32::{
        Foundation::PROPERTYKEY,
        Media::Audio::{
            DEVICE_STATE, DEVICE_STATE_ACTIVE, DEVICE_STATE_DISABLED, DEVICE_STATE_UNPLUGGED, EDataFlow,
            ERole, IMMDevice, IMMDeviceEnumerator, MMDeviceEnumerator, eCapture, eRender,
        },
        System::{
            Com::{
                CLSCTX_ALL, CoCreateInstance, STGM_READ,
                StructuredStorage::{PROPVARIANT, PVCHF_DEFAULT, PropVariantChangeType},
            },
            SystemInformation::{IMAGE_FILE_MACHINE, IMAGE_FILE_MACHINE_ARM64},
            Threading::{GetCurrentProcess, IsWow64Process2},
            Variant::VT_LPWSTR,
        },
    },
    core::{GUID, HRESULT, HSTRING, IUnknown, Interface, PCWSTR},
};

mod helper;
mod kept;

pub use helper::handle_setup;
pub use kept::{cable_was_removed, finish_later, remember_output};

/// The saved output that means VB-CABLE, whatever its ID is now.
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

/// VB-CABLE as Windows has it now.
#[derive(Default, Debug)]
pub struct Cable {
    /// The ID of the output NectarLink plays into; empty when there's none.
    pub render: String,
    /// The ID of the microphone apps record from.
    capture: String,
    /// What that microphone is called.
    pub name: String,
    /// It's on this PC, also turned off or before the restart it needs.
    present: bool,
    /// Set-up is done but for a restart of Windows.
    waiting: bool,
    /// NectarLink installed it.
    ours: bool,
}

impl Cable {
    /// It's installed, but something is unclear about it.
    fn unclear() -> Cable {
        Cable { present: true, ..Default::default() }
    }

    /// Both ends are there and on.
    pub fn ready(&self) -> bool {
        !self.render.is_empty() && !self.capture.is_empty()
    }

    /// It isn't on this PC at all.
    pub fn is_gone(&self) -> bool {
        !self.present
    }

    /// Whether NectarLink offers to remove it: only one it installed.
    pub fn removable(&self) -> bool {
        self.present && self.ours && !by_hand()
    }

    /// For Settings: "missing", "restart" (Windows has to), "blocked" (turned
    /// off, say), or what its microphone is called: "stock", "named" or "custom".
    pub fn state(&self) -> &'static str {
        if !self.present {
            "missing"
        } else if !self.ready() && self.waiting {
            "restart"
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

/// The one NectarLink plays into among the cable's outputs that are on (ID and
/// name). Newer ones have a second with 16 channels; the user can have renamed
/// the usual one.
fn stereo(outputs: Vec<(String, String)>) -> Option<String> {
    let mut usual: Vec<_> = outputs.iter().filter(|(_, name)| name == "CABLE Input").collect();
    if usual.is_empty() {
        usual = outputs.iter().filter(|(_, name)| !name.starts_with("CABLE In 16")).collect();
    }
    match usual[..] {
        [(id, _)] => Some(id.clone()),
        _ => None,
    }
}

fn inspect() -> windows::core::Result<Cable> {
    let _guard = audio::ComGuard::new();
    let devices = enumerator()?;
    let mut cable = Cable::default();
    let mut outputs = Vec::new();
    // Include disabled endpoints so setup doesn't reinstall an existing cable.
    // SAFETY: all endpoint objects stay within this COM apartment.
    unsafe {
        for flow in [eCapture, eRender] {
            let list = devices.EnumAudioEndpoints(
                flow,
                DEVICE_STATE(DEVICE_STATE_ACTIVE.0 | DEVICE_STATE_DISABLED.0 | DEVICE_STATE_UNPLUGGED.0),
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
                        return Ok(Cable::unclear());
                    }
                    cable.capture = id;
                    cable.name = desc;
                } else {
                    outputs.push((id, desc));
                }
            }
        }
    }
    cable.render = stereo(outputs).unwrap_or_default();
    // A disabled adapter or a pending reboot can leave no endpoints.
    // Setup must never toggle an existing driver off.
    if !cable.present {
        cable.present = registered(UNINSTALL);
    }
    Ok(cable)
}

/// Looks for the cable. Unclear counts as there: set-up must not run then.
pub fn detect() -> Cable {
    inspect().unwrap_or_else(|_| Cable::unclear())
}

/// [`detect`], with what set-up knows about it, for Settings.
pub fn look() -> Cable {
    let kept = kept::load();
    Cable { waiting: kept.is_waiting(), ours: kept.installed, ..detect() }
}

/// Whether VB-CABLE has to be installed by hand here: nobody has seen its setup
/// work on Windows on ARM, though it has a driver for it. And a copy of NectarLink that's
/// only this account's never gets administrator rights.
pub fn by_hand() -> bool {
    static ARM: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    super::scope::only_me()
        || *ARM.get_or_init(|| {
            let (mut process, mut native) = (IMAGE_FILE_MACHINE::default(), IMAGE_FILE_MACHINE::default());
            // SAFETY: this process's own handle, and two values that outlive the call.
            let asked = unsafe { IsWow64Process2(GetCurrentProcess(), &mut process, Some(&mut native)) };
            asked.is_ok() && native == IMAGE_FILE_MACHINE_ARM64
        })
}

/// The speakers or microphones that are on: each one's ID, and whether it's the cable.
fn endpoints(flow: EDataFlow) -> windows::core::Result<Vec<(String, bool)>> {
    let _guard = audio::ComGuard::new();
    // SAFETY: plain calls on live objects in this apartment.
    unsafe {
        let list = enumerator()?.EnumAudioEndpoints(flow, DEVICE_STATE_ACTIVE)?;
        Ok((0..list.GetCount()?)
            .filter_map(|i| list.Item(i).ok())
            .filter_map(|item| {
                let cable = property(&item, &ADAPTER).is_some_and(|s| adapter(&s));
                Some((audio::device_id_string(&item)?, cable))
            })
            .collect())
    }
}

fn default_id(flow: EDataFlow, role: ERole) -> Option<String> {
    let _guard = audio::ComGuard::new();
    // SAFETY: The endpoint is held while copying its ID.
    unsafe { audio::device_id_string(&enumerator().ok()?.GetDefaultAudioEndpoint(flow, role).ok()?) }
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

fn registered(key: &str) -> bool {
    super::shell::key_exists(windows::Win32::System::Registry::HKEY_LOCAL_MACHINE, key)
}

/// How long the helper may take before Settings says that it's still going, and
/// before it isn't waited for any more. Windows can ask about the driver in a
/// window of its own, and that waits for the user.
const SLOW_AFTER: Duration = Duration::from_secs(5 * 60);
const WAIT_MOST: Duration = Duration::from_secs(25 * 60);

/// Waits for the helper: its exit code, or `None` if it still runs after all
/// that time. `slow` is told once when it takes long.
fn wait_for(process: &elevated::Process, slow: impl FnOnce()) -> Option<u32> {
    process.wait(SLOW_AFTER).or_else(|| {
        slow();
        process.wait(WAIT_MOST)
    })
}

/// Tries `done` for about eight seconds: Windows shows a change to its devices
/// a moment after the setup ended.
fn soon(done: impl Fn() -> bool) -> bool {
    (0..18).any(|look| {
        if look > 0 {
            std::thread::sleep(Duration::from_millis(450));
        }
        done()
    })
}

fn start_helper(word: &str) -> Result<Option<elevated::Process>, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    match elevated::start(&exe, word) {
        Ok(process) => Ok(Some(process)),
        Err(elevated::Error::Declined) => Ok(None),
        Err(elevated::Error::Other(e)) => Err(e),
    }
}

fn remove(slow: impl FnOnce()) -> &'static str {
    let process = match start_helper(helper::REMOVE) {
        Ok(Some(process)) => process,
        Ok(None) => return "",
        Err(e) => {
            tracing::warn!(%e, "microphone removal didn't start");
            return "remove_failed";
        }
    };
    let Some(code) = wait_for(&process, slow) else {
        tracing::warn!("microphone removal still runs");
        return "still";
    };
    if code != 0 {
        tracing::warn!(why = ?helper::Failed::from_code(code), "microphone removal failed");
        return "remove_failed";
    }
    if !soon(|| !registered(UNINSTALL) && !detect().ready()) {
        tracing::warn!("microphone removal ended, but the cable is still there");
        return "remove_failed";
    }
    cable_was_removed();
    "removed"
}

fn install(slow: impl FnOnce()) -> &'static str {
    // Before anything is changed: this may be all that's left after a restart.
    kept::update(|kept| {
        *kept = kept::Kept { defaults: kept::defaults(), since: kept::now(), ..Default::default() };
    });
    let process = match start_helper(helper::INSTALL) {
        Ok(Some(process)) => process,
        started => {
            kept::update(|kept| *kept = kept::Kept::default());
            let Err(e) = started else { return "" };
            tracing::warn!(%e, "microphone setup didn't start");
            return "failed";
        }
    };
    let Some(code) = wait_for(&process, slow) else {
        // It may well end later: the default devices are looked after then too.
        tracing::warn!("microphone setup still runs");
        finish_later();
        return "still";
    };
    if code != 0 {
        let why = helper::Failed::from_code(code);
        tracing::warn!(?why, "microphone setup failed");
        // VB-Audio's setup can have got as far as the cable.
        if detect().present && matches!(why, helper::Failed::Setup(_) | helper::Failed::Other(_)) {
            finish_later();
        } else {
            kept::update(|kept| *kept = kept::Kept::default());
        }
        return why.result();
    }
    let ready = soon(|| detect().ready());
    if !ready && !registered(UNINSTALL) {
        tracing::warn!("microphone setup ended without a cable");
        kept::update(|kept| *kept = kept::Kept::default());
        return "failed";
    }
    kept::update(|kept| {
        kept.installed = true;
        kept.rename = true;
    });
    // Remember the destination even if Windows needs a restart to expose it.
    crate::phone_mic::set_output(ROUTE.to_owned());
    // Names it and restores the default devices: now, or after the restart.
    finish_later();
    "restart"
}

/// Does what the user clicked in Settings: what to say about it, "" for nothing.
/// `slow` is told when it takes long.
pub fn run(action: &str, slow: impl FnOnce()) -> &'static str {
    let cable = look();
    match action {
        "remove" if cable.removable() => remove(slow),
        "install" if !cable.present && !by_hand() => install(slow),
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
        // It changed since Settings looked, and Settings looks again now.
        _ => "",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
    fn the_usual_output_is_played_into_also_under_a_new_name() {
        let named =
            |names: &[&str]| stereo(names.iter().map(|n| (format!("id of {n}"), (*n).into())).collect());
        assert_eq!(named(&["CABLE In 16 Ch", "CABLE Input"]).as_deref(), Some("id of CABLE Input"));
        assert_eq!(named(&["CABLE In 16 Ch", "To my calls"]).as_deref(), Some("id of To my calls"));
        // Turned off, or impossible to tell.
        assert_eq!(named(&["CABLE In 16 Ch"]), None);
        assert_eq!(named(&["One", "Two"]), None);
        assert_eq!(named(&[]), None);
    }

    #[test]
    fn only_a_cable_from_here_is_offered_for_removal() {
        let mut cable = Cable::unclear();
        assert!(!cable.removable() && !cable.is_gone());
        cable.ours = true;
        assert!(cable.removable());
        // Before the restart it's there and can't be used yet.
        assert_eq!(cable.state(), "blocked");
        cable.waiting = true;
        assert_eq!(cable.state(), "restart");
        assert!(!Cable { ours: true, ..Default::default() }.removable());
    }

    #[test]
    fn a_change_is_waited_for_a_moment() {
        let looks = std::cell::Cell::new(0);
        assert!(soon(|| looks.replace(looks.get() + 1) == 1));
        assert_eq!(looks.get(), 2);
    }
}
