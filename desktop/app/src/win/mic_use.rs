// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Whether an app records from the other end of a virtual audio cable
//! (`crate::phone_mic::auto_start`), from Core Audio's sessions, which also say
//! when one comes up or starts. Nothing is recorded to find out.

#![allow(unsafe_code)]

use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use windows::{
    Win32::{
        Foundation::PROPERTYKEY,
        Media::Audio::{
            AudioSessionDisconnectReason, AudioSessionState, AudioSessionStateActive,
            AudioSessionStateExpired, DEVICE_STATE_ACTIVE, IAudioSessionControl, IAudioSessionControl2,
            IAudioSessionEvents, IAudioSessionEvents_Impl, IAudioSessionManager2, IAudioSessionNotification,
            IAudioSessionNotification_Impl, IMMDevice, IMMDeviceEnumerator, MMDeviceEnumerator, eCapture,
        },
        System::Com::{CLSCTX_ALL, CoCreateInstance, CoTaskMemFree, STGM_READ},
    },
    core::{BOOL, GUID, HSTRING, Interface, PCWSTR, Ref},
};

use super::audio::{ComGuard, device_changes};

/// `PKEY_DeviceInterface_FriendlyName`: the sound card or cable an endpoint
/// belongs to ("VB-Audio Virtual Cable"), whatever the endpoint is called.
const PKEY_ADAPTER_NAME: PROPERTYKEY =
    PROPERTYKEY { fmtid: GUID::from_u128(0x026e516e_b814_414b_83cd_856d6fef4822), pid: 2 };

/// How often to look, whatever Windows says by itself. Asking an open session
/// manager takes well under a millisecond, and it's only done with the switch on.
pub const LOOK_EVERY: Option<Duration> = Some(Duration::from_secs(1));

/// After Windows said that something changed, how often to look and for how long.
/// A session that just came up may not be on the list yet, and starts a moment later.
const LOOK_SOON: Duration = Duration::from_millis(100);
const LOOK_SOON_FOR: Duration = Duration::from_secs(1);

/// Hears from Windows when an app opens the microphone, starts or stops. Called
/// on Windows' own threads, where nothing may wait or call back into the
/// sessions: it only wakes whoever looks.
#[windows::core::implement(IAudioSessionNotification, IAudioSessionEvents)]
struct Heard {
    /// Something changed since the last look.
    news: Arc<AtomicBool>,
    changed: Arc<dyn Fn() + Send + Sync>,
}

impl Heard {
    fn tell(&self) {
        self.news.store(true, Ordering::Release);
        (self.changed)();
    }
}

impl IAudioSessionNotification_Impl for Heard_Impl {
    fn OnSessionCreated(&self, _: Ref<IAudioSessionControl>) -> windows::core::Result<()> {
        self.tell();
        Ok(())
    }
}

impl IAudioSessionEvents_Impl for Heard_Impl {
    fn OnDisplayNameChanged(&self, _: &PCWSTR, _: *const GUID) -> windows::core::Result<()> {
        Ok(())
    }
    fn OnIconPathChanged(&self, _: &PCWSTR, _: *const GUID) -> windows::core::Result<()> {
        Ok(())
    }
    fn OnSimpleVolumeChanged(&self, _: f32, _: BOOL, _: *const GUID) -> windows::core::Result<()> {
        Ok(())
    }
    fn OnChannelVolumeChanged(
        &self,
        _: u32,
        _: *const f32,
        _: u32,
        _: *const GUID,
    ) -> windows::core::Result<()> {
        Ok(())
    }
    fn OnGroupingParamChanged(&self, _: *const GUID, _: *const GUID) -> windows::core::Result<()> {
        Ok(())
    }
    fn OnStateChanged(&self, _: AudioSessionState) -> windows::core::Result<()> {
        self.tell();
        Ok(())
    }
    fn OnSessionDisconnected(&self, _: AudioSessionDisconnectReason) -> windows::core::Result<()> {
        self.tell();
        Ok(())
    }
}

/// A microphone and the sessions on it that are followed.
struct Microphone {
    manager: IAudioSessionManager2,
    /// `None` when Windows won't tell: it's only looked at every [`LOOK_EVERY`] then.
    created: Option<IAudioSessionNotification>,
    events: Option<IAudioSessionEvents>,
    /// By their instance ID.
    followed: Vec<(String, IAudioSessionControl2)>,
}

impl Microphone {
    fn new(
        manager: IAudioSessionManager2,
        news: &Arc<AtomicBool>,
        changed: &Arc<dyn Fn() + Send + Sync>,
    ) -> Self {
        let heard: IAudioSessionNotification = Heard { news: news.clone(), changed: changed.clone() }.into();
        let events = heard.cast::<IAudioSessionEvents>().ok();
        // SAFETY: this thread is in the multithreaded apartment, as the sessions ask for, and
        // `Drop` takes `heard` back before the manager goes. They start to tell once the list
        // has been read, which the first look does.
        let told = unsafe { manager.RegisterSessionNotification(&heard) }.is_ok();
        Self { manager, created: told.then_some(heard), events, followed: Vec::new() }
    }

    /// Whether an app other than `own` records from it. Follows the sessions that are new.
    fn recorded(&mut self, own: u32) -> windows::core::Result<bool> {
        let mut recorded = false;
        let mut there = Vec::new();
        // SAFETY: reads the sessions of a device that `manager` was opened for.
        unsafe {
            let sessions = self.manager.GetSessionEnumerator()?;
            for i in 0..sessions.GetCount()? {
                // One that ended meanwhile says nothing about the others.
                let Ok(session) = sessions.GetSession(i) else { continue };
                let Ok(state) = session.GetState() else { continue };
                let Ok(session) = session.cast::<IAudioSessionControl2>() else { continue };
                if state == AudioSessionStateExpired || session.GetProcessId().unwrap_or(0) == own {
                    continue;
                }
                recorded |= state == AudioSessionStateActive;
                if let Some(id) = instance_id(&session) {
                    there.push((id, session));
                }
            }
        }
        self.follow(there);
        Ok(recorded)
    }

    /// Hears from the sessions that are `there`, and no longer from others.
    fn follow(&mut self, there: Vec<(String, IAudioSessionControl2)>) {
        let Some(events) = &self.events else { return };
        self.followed.retain(|(id, session)| {
            let stays = there.iter().any(|(other, _)| other == id);
            if !stays {
                // SAFETY: registered below with the same object, and not from a callback.
                let _ = unsafe { session.UnregisterAudioSessionNotification(events) };
            }
            stays
        });
        for (id, session) in there {
            if self.followed.iter().any(|(other, _)| *other == id) {
                continue;
            }
            // SAFETY: the session is kept until it's unregistered, here or in `Drop`.
            if unsafe { session.RegisterAudioSessionNotification(events) }.is_ok() {
                self.followed.push((id, session));
            }
        }
    }
}

impl Drop for Microphone {
    fn drop(&mut self) {
        self.follow(Vec::new());
        if let Some(created) = &self.created {
            // SAFETY: registered in `new` with the same object, and not from a callback.
            let _ = unsafe { self.manager.UnregisterSessionNotification(created) };
        }
    }
}

/// What tells a session from every other, also one of the same app.
fn instance_id(session: &IAudioSessionControl2) -> Option<String> {
    // SAFETY: a task-allocated wide string, freed with `CoTaskMemFree`.
    unsafe {
        let raw = session.GetSessionInstanceIdentifier().ok()?;
        if raw.is_null() {
            return None;
        }
        let id = raw.to_string().ok();
        CoTaskMemFree(Some(raw.0 as *const _));
        id
    }
}

pub struct MicUse {
    /// The microphones that carry what's played into `output`.
    microphones: Vec<Microphone>,
    output: String,
    changes: u64,
    news: Arc<AtomicBool>,
    changed: Arc<dyn Fn() + Send + Sync>,
    /// When something changed, for as long as it's looked at more often.
    soon: Option<Instant>,
    /// Last: the microphones go before COM does.
    _com: ComGuard,
}

impl MicUse {
    /// Calls `changed` on another thread when it's time to look.
    pub fn new(changed: impl Fn() + Send + Sync + 'static) -> Self {
        Self {
            microphones: Vec::new(),
            output: String::new(),
            changes: device_changes(),
            news: Arc::new(AtomicBool::new(false)),
            changed: Arc::new(changed),
            soon: None,
            _com: ComGuard::new(),
        }
    }

    /// Whether the sound devices changed since the last look.
    pub fn devices_changed(&mut self) -> bool {
        let now = device_changes();
        let changed = std::mem::replace(&mut self.changes, now) != now;
        if changed {
            self.output.clear();
        }
        changed
    }

    /// Whether an app other than this one records what's played into `output`
    /// (an endpoint ID).
    pub fn in_use(&mut self, output: &str) -> bool {
        if self.output != output {
            self.microphones = other_ends(output)
                .unwrap_or_default()
                .into_iter()
                .map(|manager| Microphone::new(manager, &self.news, &self.changed))
                .collect();
            output.clone_into(&mut self.output);
        }
        if self.news.swap(false, Ordering::AcqRel) {
            self.soon = Some(Instant::now());
        }
        let own = std::process::id();
        let mut in_use = false;
        for microphone in &mut self.microphones {
            // Each one, also after one that's in use: its sessions are followed then.
            in_use |= microphone.recorded(own).unwrap_or(false);
        }
        if in_use {
            self.soon = None;
        }
        in_use
    }

    /// When to look again by itself: soon, for a moment after something changed.
    pub fn look_again(&self) -> Option<Duration> {
        self.soon.filter(|at| at.elapsed() < LOOK_SOON_FOR).map(|_| LOOK_SOON)
    }
}

/// The microphones of the cable that `output` is the playback end of.
fn other_ends(output: &str) -> windows::core::Result<Vec<IAudioSessionManager2>> {
    // SAFETY: plain Core Audio calls in this thread's apartment.
    unsafe {
        let enumerator: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let Some(cable) = adapter_name(&enumerator.GetDevice(&HSTRING::from(output))?) else {
            return Ok(Vec::new());
        };
        let microphones = enumerator.EnumAudioEndpoints(eCapture, DEVICE_STATE_ACTIVE)?;
        Ok((0..microphones.GetCount()?)
            .filter_map(|i| microphones.Item(i).ok())
            .filter(|device| adapter_name(device).as_deref() == Some(cable.as_str()))
            .filter_map(|device| device.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None).ok())
            .collect())
    }
}

fn adapter_name(device: &IMMDevice) -> Option<String> {
    // SAFETY: reads one property of the device's read-only store.
    let name = unsafe { device.OpenPropertyStore(STGM_READ).ok()?.GetValue(&PKEY_ADAPTER_NAME).ok()? };
    let name = name.to_string();
    let name = name.trim();
    (!name.is_empty()).then(|| name.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_output_that_isnt_there_is_never_in_use() {
        let mut uses = MicUse::new(|| {});
        assert!(!uses.in_use("{0.0.0.00000000}.{not-a-device}"));
        assert!(uses.microphones.is_empty());
    }

    #[test]
    fn a_change_wakes_whoever_looks_and_has_them_look_soon_again() {
        let (wake, woken) = std::sync::mpsc::channel();
        let mut uses = MicUse::new(move || {
            let _ = wake.send(());
        });
        assert_eq!(uses.look_again(), None);
        let heard: IAudioSessionNotification =
            Heard { news: uses.news.clone(), changed: uses.changed.clone() }.into();
        let events: IAudioSessionEvents = heard.cast().unwrap();
        // SAFETY: calls this test's own object, as Windows does.
        unsafe { events.OnStateChanged(AudioSessionStateActive) }.unwrap();
        assert!(woken.try_recv().is_ok());
        assert!(!uses.in_use("{0.0.0.00000000}.{not-a-device}"));
        assert_eq!(uses.look_again(), Some(LOOK_SOON));
        uses.soon = Instant::now().checked_sub(LOOK_SOON_FOR);
        assert_eq!(uses.look_again(), None, "only for a moment");
    }

    #[test]
    fn a_change_to_the_devices_looks_for_the_cable_again() {
        let mut uses = MicUse::new(|| {});
        uses.output = "cable".into();
        uses.changes = uses.changes.wrapping_sub(1);
        assert!(uses.devices_changed());
        assert!(uses.output.is_empty());
    }
}
