// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Ringing the PC ("find my PC" from the phone): the sound picked in
//! Settings, or the Windows looping alarm sound, until stopped or for at
//! most a minute.

#![allow(unsafe_code)]

use std::{
    path::Path,
    sync::{
        Mutex,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};

use windows::{
    Foundation::TypedEventHandler,
    Media::{
        Core::MediaSource,
        Playback::{MediaPlayer, MediaPlayerAudioCategory},
    },
    Storage::StorageFile,
    Win32::Media::Audio::{PlaySoundW, SND_ALIAS, SND_ASYNC, SND_FLAGS, SND_LOOP, SND_NODEFAULT},
    core::{HSTRING, PCWSTR},
};

/// Rings stop by themselves after this long.
const MAX_RING: Duration = Duration::from_secs(60);

/// Bumped on every start/stop, so an old timer can't stop a newer ring.
static GENERATION: AtomicU64 = AtomicU64::new(0);

/// The player for a picked sound file, while it rings.
static PLAYER: Mutex<Option<MediaPlayer>> = Mutex::new(None);

pub fn start_ringing() {
    ring_for(MAX_RING);
}

/// Rings with the picked sound (or the default) for at most `duration`.
pub fn ring_for(duration: Duration) {
    let generation = GENERATION.fetch_add(1, Ordering::SeqCst) + 1;
    stop_sounds();
    // Opening the file waits on the disk, so it happens off the caller's thread.
    let _ = std::thread::Builder::new().name("ring".into()).spawn(move || {
        let custom = crate::ring_sound::current();
        if !custom.is_some_and(|path| play_file(&path, generation)) {
            fall_back(generation);
        }
        std::thread::sleep(duration);
        if GENERATION.load(Ordering::SeqCst) == generation {
            stop_ringing();
        }
    });
}

pub fn stop_ringing() {
    GENERATION.fetch_add(1, Ordering::SeqCst);
    stop_sounds();
}

/// Loops a sound file through Media Foundation. False when it can't start,
/// so the caller falls back (or the ring stopped meanwhile, and the fallback
/// does nothing). If it fails later (an unplayable file), the default sound
/// takes over.
fn play_file(path: &Path, generation: u64) -> bool {
    let started = (|| -> windows::core::Result<MediaPlayer> {
        let file = StorageFile::GetFileFromPathAsync(&HSTRING::from(path.as_os_str()))?.join()?;
        let player = MediaPlayer::new()?;
        player.SetAudioCategory(MediaPlayerAudioCategory::Alerts)?;
        player.SetIsLoopingEnabled(true)?;
        // Not in Windows' media flyout, where a media key would pause it.
        player.CommandManager()?.SetIsEnabled(false)?;
        player.MediaFailed(&TypedEventHandler::new(move |_, _| {
            // Closing the player inside its own event could wait on itself,
            // so the switch happens on another thread.
            let _ = std::thread::Builder::new().name("ring-fallback".into()).spawn(move || {
                tracing::warn!("the ring sound won't play; ringing with the default");
                fall_back(generation);
            });
            Ok(())
        }))?;
        player.SetSource(&MediaSource::CreateFromStorageFile(&file)?)?;
        Ok(player)
    })();
    let player = match started {
        Ok(player) => player,
        Err(e) => {
            tracing::warn!(error = %e, "can't open the ring sound; ringing with the default");
            return false;
        }
    };
    {
        let mut slot = PLAYER.lock().unwrap_or_else(|e| e.into_inner());
        if GENERATION.load(Ordering::SeqCst) != generation {
            // Stopped while the file opened.
            let _ = player.Close();
            return false;
        }
        // In place before it plays, so a stop or a failure finds it.
        *slot = Some(player.clone());
    }
    // Not under the lock: a failure takes it to switch to the default.
    if let Err(e) = player.Play() {
        tracing::warn!(error = %e, "can't play the ring sound; ringing with the default");
        return false;
    }
    true
}

/// Rings with the default sound instead of a picked one, unless the ring
/// already stopped. Holds the player's lock throughout: [`stop_sounds`]
/// takes it before silencing, so a stop can't slip in before the default
/// starts and leave it looping.
fn fall_back(generation: u64) {
    let mut slot = PLAYER.lock().unwrap_or_else(|e| e.into_inner());
    if GENERATION.load(Ordering::SeqCst) != generation {
        return;
    }
    if let Some(player) = slot.take() {
        let _ = player.Pause();
        let _ = player.Close();
    }
    play_default();
}

/// The Windows alarm sound, or a plain system sound where that's missing.
fn play_default() {
    let played = ["Notification.Looping.Alarm", "SystemExclamation"].iter().any(|alias| {
        let alias = HSTRING::from(*alias);
        // SAFETY: the alias is a valid null-terminated string for the call.
        unsafe { PlaySoundW(&alias, None, SND_ALIAS | SND_ASYNC | SND_LOOP | SND_NODEFAULT) }.as_bool()
    });
    if !played {
        tracing::warn!("no sound available to ring with");
    }
}

fn stop_sounds() {
    let mut slot = PLAYER.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(player) = slot.take() {
        let _ = player.Pause();
        let _ = player.Close();
    }
    // SAFETY: a null sound stops whatever this process is playing.
    unsafe {
        let _ = PlaySoundW(PCWSTR::null(), None, SND_FLAGS(0));
    }
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use windows::Media::Playback::MediaPlaybackState;

    use super::*;

    /// Waits up to five seconds for `done`.
    fn eventually(done: impl Fn() -> bool) -> bool {
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(5) {
            if done() {
                return true;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        false
    }

    fn player_state() -> Option<MediaPlaybackState> {
        let slot = PLAYER.lock().unwrap_or_else(|e| e.into_inner());
        slot.as_ref().and_then(|player| player.PlaybackSession().ok()?.PlaybackState().ok())
    }

    // These make sound and need an audio device, so they run by hand:
    // cargo test -p nectarlink-desktop win::sound -- --ignored --test-threads=1
    #[test]
    #[ignore = "plays a sound"]
    fn a_picked_file_plays_and_stops() {
        let generation = GENERATION.fetch_add(1, Ordering::SeqCst) + 1;
        assert!(play_file(Path::new(r"C:\Windows\Media\Alarm01.wav"), generation));
        assert!(eventually(|| player_state() == Some(MediaPlaybackState::Playing)));
        stop_ringing();
        assert!(player_state().is_none());
    }

    #[test]
    #[ignore = "plays a sound"]
    fn a_file_that_wont_play_falls_back_to_the_default() {
        let dir = tempfile::tempdir().unwrap();
        let broken = dir.path().join("broken.mp3");
        std::fs::write(&broken, b"not a sound at all").unwrap();
        let generation = GENERATION.fetch_add(1, Ordering::SeqCst) + 1;
        if play_file(&broken, generation) {
            // Media Foundation finds out while it plays; the fallback drops the player.
            assert!(eventually(|| PLAYER.lock().unwrap_or_else(|e| e.into_inner()).is_none()));
        }
        stop_ringing();
    }
}
