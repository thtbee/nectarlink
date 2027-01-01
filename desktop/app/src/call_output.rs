// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Where a call plays on this PC (#1811): the system's default output,
//! Windows' device for calls, or one chosen in Settings › Calls. Only a call's
//! sound asks here ([`Speaker`]); the phone's media, mirroring and the
//! system's default stay as they are.
//!
//! A chosen device that isn't there is never swapped for another: a private
//! call would come out of the loudspeakers. Whoever plays is told that it's
//! gone, and gives the sound back to the phone (`call_audio`). Windows and
//! macOS; on Linux a call comes over Bluetooth, and its sound server decides
//! where it plays.

use std::sync::{
    Arc, Mutex, MutexGuard, Weak,
    atomic::{AtomicBool, Ordering},
};

use nectarlink_core::AudioOutputDevice;

use crate::i18n::tr;

/// Windows' device for calls, as the settings name it: no endpoint ID.
pub const COMMUNICATIONS: &str = "nectarlink:communications";

/// What a call plays on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Output {
    /// The system's default output, whichever it is.
    Default,
    /// The one Windows uses for calls, whichever it is.
    Communications,
    /// This device (its endpoint ID or CoreAudio UID), and no other.
    Device(String),
}

impl Output {
    fn from_saved(saved: Option<&str>) -> Output {
        match saved.map(str::trim) {
            None | Some("") => Output::Default,
            Some(COMMUNICATIONS) => Output::Communications,
            Some(id) => Output::Device(id.to_owned()),
        }
    }

    /// Whether this is a chosen device that isn't one of `devices`.
    fn is_missing(&self, devices: &[AudioOutputDevice]) -> bool {
        matches!(self, Output::Device(id) if !devices.iter().any(|d| d.id == *id))
    }
}

/// Told, from any thread and without waiting, that the chosen device is gone.
pub type Gone = Box<dyn Fn() + Send + Sync>;

/// The output chosen in Settings, if any (kept when other settings save).
static CHOSEN: Mutex<Option<String>> = Mutex::new(None);

pub fn init(settings: &crate::settings::Settings) {
    *lock(&CHOSEN) = settings.call_speaker.clone();
}

/// As it's saved: nothing for the system's default.
pub fn chosen_id() -> Option<String> {
    lock(&CHOSEN).clone()
}

pub fn chosen() -> Output {
    Output::from_saved(chosen_id().as_deref())
}

/// This PC's outputs a call can play on.
pub fn devices() -> Vec<AudioOutputDevice> {
    #[cfg(windows)]
    {
        crate::platform::audio::output_devices()
    }
    #[cfg(target_os = "macos")]
    {
        crate::platform::audio::outputs()
            .into_iter()
            .map(|o| AudioOutputDevice { id: o.id, name: o.name, is_default: o.is_default })
            .collect()
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        Vec::new()
    }
}

/// Whether the chosen device isn't there. Asks the system: off the window's thread.
pub fn missing() -> bool {
    let chosen = chosen();
    matches!(chosen, Output::Device(_)) && chosen.is_missing(&devices())
}

/// What the test and Settings say while the chosen device isn't there.
pub fn missing_message() -> String {
    tr!("Calls", "Your headset isn't there. Plug it in, or choose another speaker for calls.")
}

/// Calls play on `id` from now on ([`COMMUNICATIONS`], a device's ID, or
/// empty for the system's default), the one in progress too.
pub fn choose(id: &str) {
    let id = Some(id.trim().to_owned()).filter(|id| !id.is_empty());
    let changed = std::mem::replace(&mut *lock(&CHOSEN), id.clone()) != id;
    if changed {
        let saved =
            crate::settings::Settings::update(&crate::core_host::host().data_dir, |s| s.call_speaker = id);
        if let Err(e) = saved {
            tracing::warn!(error = %e, "can't save the speaker for calls");
        }
    }
    // Closing one output and opening another takes a moment.
    nectarlink_core::threads::spawn("call-speaker", || {
        // One at a time, each with the output chosen by then.
        static MOVING: Mutex<()> = Mutex::new(());
        let _moving = lock(&MOVING);
        crate::call_audio::output_chosen();
        let playing: Vec<_> = lock(&SPEAKERS).iter().filter_map(Weak::upgrade).collect();
        for speaker in playing {
            speaker.move_to(chosen());
        }
        crate::call_audio::outputs_changed();
    });
}

/// What plays sound on an output: this system's player, or a test's.
pub(crate) trait Play: Sized + Send + 'static {
    /// Plays on `to`. On a [`Output::Device`] that isn't there, or goes away,
    /// it plays nowhere and calls `gone`.
    fn start(to: &Output, rate: u32, channels: u16, gone: Gone) -> std::io::Result<Self>;
    fn push(&self, pcm: Vec<u8>);
}

#[cfg(any(windows, target_os = "macos"))]
pub(crate) use crate::platform::audio_out::Player;

#[cfg(any(windows, target_os = "macos"))]
impl Play for Player {
    fn start(to: &Output, rate: u32, channels: u16, gone: Gone) -> std::io::Result<Self> {
        Player::start_for_call(to, rate, channels, gone)
    }

    fn push(&self, pcm: Vec<u8>) {
        Player::push(self, pcm);
    }
}

/// Never made: no call plays through NectarLink here.
#[cfg(not(any(windows, target_os = "macos")))]
pub(crate) enum Player {}

#[cfg(not(any(windows, target_os = "macos")))]
impl Play for Player {
    fn start(_to: &Output, _rate: u32, _channels: u16, _gone: Gone) -> std::io::Result<Self> {
        Err(std::io::ErrorKind::Unsupported.into())
    }

    fn push(&self, _pcm: Vec<u8>) {
        match *self {}
    }
}

/// The call sounds playing here now (one, or the test's), to move them.
static SPEAKERS: Mutex<Vec<Weak<Speaker<Player>>>> = Mutex::new(Vec::new());

/// One call's sound on this PC, on the output chosen for calls.
pub(crate) struct Speaker<P: Play = Player> {
    inner: Mutex<Inner<P>>,
    gone: Arc<dyn Fn() + Send + Sync>,
}

struct Inner<P> {
    to: Output,
    /// The sound's rate and channels, once known: what to start again with.
    format: Option<(u32, u16)>,
    player: Option<P>,
    /// Unset when another player takes over: what an older one still says is late.
    current: Arc<AtomicBool>,
}

impl Speaker {
    /// For sound on the chosen output, or on the system's default one when
    /// the person asked for it `anywhere`. `gone` is told when the chosen
    /// device isn't there.
    pub fn open(anywhere: bool, gone: impl Fn() + Send + Sync + 'static) -> Arc<Speaker> {
        // Held while the choice is read, so a change meanwhile finds it.
        let mut speakers = lock(&SPEAKERS);
        speakers.retain(|s| s.strong_count() > 0);
        let speaker = Arc::new(Speaker::on(if anywhere { Output::Default } else { chosen() }, gone));
        speakers.push(Arc::downgrade(&speaker));
        speaker
    }
}

impl<P: Play> Speaker<P> {
    fn on(to: Output, gone: impl Fn() + Send + Sync + 'static) -> Speaker<P> {
        let inner = Inner { to, format: None, player: None, current: Arc::default() };
        Speaker { inner: Mutex::new(inner), gone: Arc::new(gone) }
    }

    /// Starts playing sound of this format. An error when nothing could be
    /// started; a missing chosen device is told to `gone` instead.
    pub fn start(&self, rate: u32, channels: u16) -> std::io::Result<()> {
        lock(&self.inner).format = Some((rate, channels));
        self.restart()
    }

    pub fn push(&self, pcm: Vec<u8>) {
        if let Some(player) = lock(&self.inner).player.as_ref() {
            crate::pc_mute::playing_here(&pcm);
            player.push(pcm);
        }
    }

    pub fn stop(&self) {
        let player = {
            let mut inner = lock(&self.inner);
            inner.format = None;
            inner.current.store(false, Ordering::Release);
            inner.player.take()
        };
        // Outside the lock: it may wait for the player's own thread.
        drop(player);
    }

    /// Plays on `to` from now on.
    fn move_to(&self, to: Output) {
        {
            let mut inner = lock(&self.inner);
            if inner.to == to {
                return;
            }
            inner.to = to;
        }
        if let Err(e) = self.restart() {
            tracing::warn!(error = %e, "can't play the call on the chosen output");
        }
    }

    fn restart(&self) -> std::io::Result<()> {
        let current = Arc::new(AtomicBool::new(true));
        let (to, (rate, channels), old) = {
            let mut inner = lock(&self.inner);
            let Some(format) = inner.format else { return Ok(()) };
            std::mem::replace(&mut inner.current, current.clone()).store(false, Ordering::Release);
            (inner.to.clone(), format, inner.player.take())
        };
        drop(old);
        let (tell, mine) = (self.gone.clone(), current.clone());
        let gone: Gone = Box::new(move || {
            // Told once, and only by the one that plays.
            if mine.swap(false, Ordering::AcqRel) {
                tell();
            }
        });
        match P::start(&to, rate, channels, gone) {
            Ok(player) => {
                let mut inner = lock(&self.inner);
                if Arc::ptr_eq(&inner.current, &current) && inner.format.is_some() {
                    inner.player = Some(player);
                } else {
                    // Stopped or moved on meanwhile.
                    drop(inner);
                    drop(player);
                }
                Ok(())
            }
            // It's there and can't be played on: as good as gone.
            Err(e) if matches!(to, Output::Device(_)) => {
                tracing::warn!(error = %e, "can't play on the device chosen for calls");
                if current.swap(false, Ordering::AcqRel) {
                    (self.gone)();
                }
                Ok(())
            }
            Err(e) => Err(e),
        }
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::AtomicUsize;

    use super::*;

    /// The outputs plugged in, and what each played, for one test.
    #[derive(Default)]
    struct Desk {
        there: Vec<&'static str>,
        /// `(output, sound)` in the order it was played.
        played: Vec<(Output, Vec<u8>)>,
        /// The players' own word that the device went.
        gone: Vec<Arc<Gone>>,
        open: usize,
    }

    thread_local! {
        static DESK: std::cell::RefCell<Desk> = std::cell::RefCell::default();
    }

    fn desk<T>(f: impl FnOnce(&mut Desk) -> T) -> T {
        DESK.with_borrow_mut(f)
    }

    struct Fake(Output);

    impl Play for Fake {
        fn start(to: &Output, _rate: u32, _channels: u16, gone: Gone) -> std::io::Result<Self> {
            let gone = Arc::new(gone);
            let there = desk(|d| {
                assert_eq!(d.open, 0, "the one before is closed first");
                d.open += 1;
                d.gone.push(gone.clone());
                !matches!(to, Output::Device(id) if !d.there.contains(&id.as_str()))
            });
            if !there {
                gone();
            }
            Ok(Fake(to.clone()))
        }

        fn push(&self, pcm: Vec<u8>) {
            desk(|d| d.played.push((self.0.clone(), pcm)));
        }
    }

    impl Drop for Fake {
        fn drop(&mut self) {
            desk(|d| d.open -= 1);
        }
    }

    fn device(id: &str) -> Output {
        Output::Device(id.into())
    }

    fn speaker(to: Output) -> (Speaker<Fake>, Arc<AtomicUsize>) {
        let told = Arc::new(AtomicUsize::new(0));
        let count = told.clone();
        (Speaker::on(to, move || _ = count.fetch_add(1, Ordering::SeqCst)), told)
    }

    fn listed(id: &str, is_default: bool) -> AudioOutputDevice {
        AudioOutputDevice { id: id.into(), name: id.into(), is_default }
    }

    #[test]
    fn a_saved_choice_is_the_default_the_calls_device_or_one_device() {
        assert_eq!(Output::from_saved(None), Output::Default);
        assert_eq!(Output::from_saved(Some(" ")), Output::Default);
        assert_eq!(Output::from_saved(Some(COMMUNICATIONS)), Output::Communications);
        assert_eq!(Output::from_saved(Some("{0.0.0.00000000}.{a}")), device("{0.0.0.00000000}.{a}"));
    }

    #[test]
    fn only_a_chosen_device_can_be_missing() {
        let devices = [listed("speakers", true), listed("headset", false)];
        assert!(!device("headset").is_missing(&devices));
        assert!(device("headset").is_missing(&devices[..1]), "never the speakers instead");
        assert!(device("headset").is_missing(&[]), "nor when the system lists nothing");
        assert!(!Output::Default.is_missing(&[]));
        assert!(!Output::Communications.is_missing(&[]));
    }

    #[test]
    fn a_call_plays_on_the_chosen_device_and_nowhere_else() {
        desk(|d| d.there = vec!["speakers", "headset"]);
        let (speaker, told) = speaker(device("headset"));
        speaker.push(vec![0]);
        assert!(desk(|d| d.played.is_empty()), "no format yet");
        speaker.start(16_000, 1).unwrap();
        speaker.push(vec![1]);
        assert_eq!(desk(|d| d.played.clone()), [(device("headset"), vec![1])]);
        speaker.stop();
        speaker.push(vec![2]);
        assert_eq!(desk(|d| (d.played.len(), d.open)), (1, 0), "over");
        assert_eq!(told.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn a_device_missing_at_the_start_is_told_once() {
        desk(|d| d.there = vec!["speakers"]);
        let (speaker, told) = speaker(device("headset"));
        speaker.start(16_000, 1).unwrap();
        assert_eq!(told.load(Ordering::SeqCst), 1);
        desk(|d| d.gone.clone()).iter().for_each(|gone| gone());
        assert_eq!(told.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn a_change_during_a_call_moves_it_and_the_old_one_is_no_longer_asked() {
        desk(|d| d.there = vec!["speakers", "headset", "earbuds"]);
        let (speaker, told) = speaker(device("headset"));
        speaker.start(16_000, 1).unwrap();
        speaker.push(vec![1]);
        speaker.move_to(device("earbuds"));
        speaker.push(vec![2]);
        assert_eq!(desk(|d| d.played.clone()), [(device("headset"), vec![1]), (device("earbuds"), vec![2])]);
        // The headset is unplugged now: that's nothing to the call.
        desk(|d| d.gone[0].clone())();
        assert_eq!(told.load(Ordering::SeqCst), 0);
        // The earbuds are.
        desk(|d| d.gone[1].clone())();
        assert_eq!(told.load(Ordering::SeqCst), 1);
        // The same one again changes nothing.
        speaker.move_to(device("earbuds"));
        assert_eq!(desk(|d| d.gone.len()), 2);
    }

    #[test]
    fn a_change_before_the_sound_comes_is_what_it_starts_on() {
        desk(|d| d.there = vec!["earbuds"]);
        let (speaker, told) = speaker(device("headset"));
        speaker.move_to(device("earbuds"));
        assert_eq!(desk(|d| d.gone.len()), 0, "nothing to play yet");
        speaker.start(16_000, 1).unwrap();
        speaker.push(vec![1]);
        assert_eq!(desk(|d| d.played.clone()), [(device("earbuds"), vec![1])]);
        assert_eq!(told.load(Ordering::SeqCst), 0);
    }
}
