// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Tells the app that another app is using NectarLink Webcam (#1665).
//!
//! The app makes a named event and sleeps on it ([`CameraWatch`]). The camera
//! sets it about once a second for as long as an app takes frames from it
//! ([`CameraBeat`]). Listing the cameras takes no frames, so it sets nothing.
//!
//! There's no count to go wrong: an app, or the camera service, that ends
//! without a word just stops setting the event. A camera from before this
//! never sets it, so nothing starts by itself until Windows loads the new one,
//! and a camera newer than the app finds no event and goes on without it.

#![allow(unsafe_code)]

use std::{
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};

use windows::{
    Win32::{
        Foundation::{CloseHandle, HANDLE, HLOCAL, LocalFree, WAIT_EVENT, WAIT_OBJECT_0, WAIT_TIMEOUT},
        Security::{
            Authorization::{ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1},
            PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES,
        },
        System::Threading::{
            CreateEventW, EVENT_MODIFY_STATE, INFINITE, OpenEventW, SetEvent, WaitForMultipleObjects,
        },
    },
    core::{HSTRING, PCWSTR},
};

use crate::channel::CameraChannel;

/// How often the camera says it's in use.
pub const BEAT_EVERY: Duration = Duration::from_secs(1);

/// The event of the DirectShow camera, which runs inside each camera app in
/// the app's own session, as its frame mapping does.
const SESSION_EVENT: &str = "Local\\NectarlinkVcamInUse_v1";

/// An event handle, closed when dropped.
#[derive(Debug)]
struct Event(HANDLE);

// SAFETY: an event handle belongs to the process, not to a thread, and every
// call made with it here may run on any thread at the same time as others.
unsafe impl Send for Event {}
unsafe impl Sync for Event {}

impl Event {
    /// Makes an event that resets itself once a wait has seen it, or opens
    /// `name` if it's still there. `sddl` says who may open it; without it,
    /// whoever the account's own objects are open to.
    fn create(name: Option<&str>, sddl: Option<&str>) -> windows::core::Result<Self> {
        let name = name.map(HSTRING::from);
        let mut sd = PSECURITY_DESCRIPTOR::default();
        if let Some(sddl) = sddl {
            // SAFETY: a NUL-terminated SDDL string; the descriptor is freed below.
            unsafe {
                ConvertStringSecurityDescriptorToSecurityDescriptorW(
                    &HSTRING::from(sddl),
                    SDDL_REVISION_1,
                    &mut sd,
                    None,
                )?;
            }
        }
        let attrs = SECURITY_ATTRIBUTES {
            nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: sd.0,
            bInheritHandle: false.into(),
        };
        // SAFETY: `name`, `attrs` and the descriptor it points to outlive the call.
        let created = unsafe {
            CreateEventW(
                (!sd.0.is_null()).then_some(&raw const attrs),
                false,
                false,
                name.as_ref().map_or(PCWSTR::null(), |name| PCWSTR(name.as_ptr())),
            )
        };
        if !sd.0.is_null() {
            // SAFETY: allocated with LocalAlloc by the conversion above.
            unsafe {
                let _ = LocalFree(Some(HLOCAL(sd.0)));
            }
        }
        created.map(Self)
    }

    /// Opens an event to set it, if someone made it.
    fn open(name: &str) -> Option<Self> {
        // SAFETY: a NUL-terminated name that outlives the call.
        unsafe { OpenEventW(EVENT_MODIFY_STATE, false, &HSTRING::from(name)) }.ok().map(Self)
    }

    fn set(&self) -> bool {
        // SAFETY: a valid event handle opened with the right to set it.
        unsafe { SetEvent(self.0) }.is_ok()
    }
}

impl Drop for Event {
    fn drop(&mut self) {
        // SAFETY: the handle is owned here and closed once.
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

/// Why [`CameraWatch::wait`] returned.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Woke {
    /// An app took a frame from the camera within the last moments.
    InUse,
    /// The time given ran out, or [`CameraWatch::poke`] asked for another look.
    Look,
    /// The watch is over.
    Closed,
}

/// The app's end: sleeps until the camera is used, without polling.
#[derive(Debug)]
pub struct CameraWatch {
    in_use: Event,
    poke: Event,
    closed: AtomicBool,
}

impl CameraWatch {
    /// Watches the Media Foundation camera of `channel`, or with `None` the
    /// DirectShow camera of this session.
    pub fn new(channel: Option<&CameraChannel>) -> windows::core::Result<Self> {
        match channel {
            Some(channel) => Self::named(&channel.in_use_name(), Some(&channel.in_use_sddl())),
            None => Self::named(SESSION_EVENT, None),
        }
    }

    pub(crate) fn named(name: &str, sddl: Option<&str>) -> windows::core::Result<Self> {
        Ok(Self {
            in_use: Event::create(Some(name), sddl)?,
            poke: Event::create(None, None)?,
            closed: AtomicBool::new(false),
        })
    }

    /// Sleeps until the camera is used, for at most `timeout` (`None`: as long as it takes).
    pub fn wait(&self, timeout: Option<Duration>) -> Woke {
        let millis =
            timeout.map_or(INFINITE, |t| u32::try_from(t.as_millis()).unwrap_or(INFINITE).min(INFINITE - 1));
        // SAFETY: both handles stay open for as long as `self` does.
        let woke = unsafe { WaitForMultipleObjects(&[self.poke.0, self.in_use.0], false, millis) };
        if self.closed.load(Ordering::Acquire) {
            return Woke::Closed;
        }
        const IN_USE: WAIT_EVENT = WAIT_EVENT(WAIT_OBJECT_0.0 + 1);
        match woke {
            IN_USE => Woke::InUse,
            WAIT_OBJECT_0 | WAIT_TIMEOUT => Woke::Look,
            // A wait that fails would fail again at once.
            _ => Woke::Closed,
        }
    }

    /// Makes [`Self::wait`] return now.
    pub fn poke(&self) {
        self.poke.set();
    }

    /// Ends the watch: [`Self::wait`] returns [`Woke::Closed`] from now on.
    pub fn close(&self) {
        self.closed.store(true, Ordering::Release);
        self.poke();
    }
}

/// The camera's end: sets the app's event while frames are taken. With no
/// name it does nothing.
#[derive(Debug, Default)]
pub(crate) struct CameraBeat {
    name: Option<String>,
    event: Option<Event>,
    last: Option<Instant>,
}

impl CameraBeat {
    pub(crate) fn for_channel(channel: &CameraChannel) -> Self {
        Self::named(channel.in_use_name())
    }

    pub(crate) fn for_session() -> Self {
        Self::named(SESSION_EVENT.to_owned())
    }

    pub(crate) fn named(name: String) -> Self {
        Self { name: Some(name), event: None, last: None }
    }

    /// An app is taking a frame.
    pub(crate) fn frame_taken(&mut self) {
        self.frame_taken_at(Instant::now());
    }

    fn frame_taken_at(&mut self, now: Instant) {
        let Some(name) = &self.name else { return };
        if self.last.is_some_and(|last| now.saturating_duration_since(last) < BEAT_EVERY) {
            return;
        }
        self.last = Some(now);
        // No event: the app isn't watching, or it's from before this. It's
        // looked for again with the next beat.
        if self.event.is_none() {
            self.event = Event::open(name);
        }
        if self.event.as_ref().is_some_and(|event| !event.set()) {
            self.event = None;
        }
    }

    /// The camera stopped: the next frame says so at once.
    pub(crate) fn stopped(&mut self) {
        self.event = None;
        self.last = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: Option<Duration> = Some(Duration::ZERO);

    fn name(of: &str) -> String {
        format!("Local\\NectarlinkVcamInUseTest_{}_{of}", std::process::id())
    }

    #[test]
    fn frames_wake_the_watch_about_once_a_second() {
        let name = name("beats");
        let watch = CameraWatch::named(&name, None).unwrap();
        let mut beat = CameraBeat::named(name);
        assert_eq!(watch.wait(NOW), Woke::Look, "nobody uses the camera yet");

        let start = Instant::now();
        beat.frame_taken_at(start);
        assert_eq!(watch.wait(NOW), Woke::InUse);
        assert_eq!(watch.wait(NOW), Woke::Look, "one beat wakes it once");
        beat.frame_taken_at(start + Duration::from_millis(500));
        assert_eq!(watch.wait(NOW), Woke::Look);
        beat.frame_taken_at(start + BEAT_EVERY);
        assert_eq!(watch.wait(NOW), Woke::InUse);

        // Stopped and started again within the second: it says so at once.
        beat.stopped();
        beat.frame_taken_at(start + BEAT_EVERY + Duration::from_millis(100));
        assert_eq!(watch.wait(NOW), Woke::InUse);
    }

    #[test]
    fn a_camera_whose_app_doesnt_watch_goes_on_and_finds_the_event_later() {
        let name = name("late");
        let mut beat = CameraBeat::named(name.clone());
        let start = Instant::now();
        // An app from before this, or one with the switch off: no event.
        beat.frame_taken_at(start);
        assert!(beat.event.is_none());

        // The switch goes on while the camera is in use.
        let watch = CameraWatch::named(&name, None).unwrap();
        assert_eq!(watch.wait(NOW), Woke::Look);
        beat.frame_taken_at(start + BEAT_EVERY);
        assert_eq!(watch.wait(NOW), Woke::InUse);

        // Off and on again, with the camera still holding the old event.
        drop(watch);
        let watch = CameraWatch::named(&name, None).unwrap();
        beat.frame_taken_at(start + BEAT_EVERY * 2);
        assert_eq!(watch.wait(NOW), Woke::InUse);
    }

    #[test]
    fn a_camera_from_before_this_never_wakes_the_watch() {
        // It has no name to set: the watch only ever times out.
        let watch = CameraWatch::named(&name("old"), None).unwrap();
        let mut beat = CameraBeat::default();
        beat.frame_taken();
        assert_eq!(watch.wait(Some(Duration::from_millis(20))), Woke::Look);
    }

    #[test]
    fn two_apps_at_once_share_the_event() {
        let name = name("shared");
        let watch = CameraWatch::named(&name, None).unwrap();
        let (mut one, mut other) = (CameraBeat::named(name.clone()), CameraBeat::named(name));
        let start = Instant::now();
        one.frame_taken_at(start);
        other.frame_taken_at(start);
        assert_eq!(watch.wait(NOW), Woke::InUse);
        // One of them ends without a word: the other's frames still count.
        drop(one);
        other.frame_taken_at(start + BEAT_EVERY);
        assert_eq!(watch.wait(NOW), Woke::InUse);
    }

    #[test]
    fn poking_wakes_a_sleeping_watch_and_closing_ends_it() {
        let watch = CameraWatch::named(&name("poke"), None).unwrap();
        watch.poke();
        assert_eq!(watch.wait(None), Woke::Look);
        std::thread::scope(|threads| {
            let sleeping = threads.spawn(|| watch.wait(None));
            watch.close();
            assert_eq!(sleeping.join().unwrap(), Woke::Closed);
        });
        assert_eq!(watch.wait(NOW), Woke::Closed);
    }

    #[test]
    fn a_channels_event_is_closed_to_other_accounts() {
        // The owner isn't the account running the test, so it can't open it.
        let owner = "S-1-5-21-1000-2000-3000-1001";
        let mut random = [0xa5u8; 16];
        random[..4].copy_from_slice(&std::process::id().to_le_bytes());
        let channel = CameraChannel::with_random_secret(owner, random).unwrap();
        let _watch = CameraWatch::new(Some(&channel)).unwrap();
        assert!(Event::open(&channel.in_use_name()).is_none());
    }
}
