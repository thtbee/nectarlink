// SPDX-License-Identifier: GPL-3.0-or-later
//! Ringing the PC ("find my PC" from the phone): the sound picked in
//! Settings, or the Windows looping alarm sound, until stopped or for at
//! most a minute.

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

/// Loops a sound file through Media Foundation. False when it can't start;
/// if it fails later (an unplayable file), the default sound takes over.
fn play_file(path: &Path, generation: u64) -> bool {
    let started = (|| -> windows::core::Result<MediaPlayer> {
        let file = StorageFile::GetFileFromPathAsync(&HSTRING::from(path.as_os_str()))?.join()?;
        let player = MediaPlayer::new()?;
        player.SetAudioCategory(MediaPlayerAudioCategory::Alerts)?;
        player.SetIsLoopingEnabled(true)?;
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
    if let Err(e) = player.Play() {
        tracing::warn!(error = %e, "can't play the ring sound; ringing with the default");
        let _ = player.Close();
        return false;
    }
    // Not held while playing starts: a failure closes the player under it.
    let mut slot = PLAYER.lock().unwrap_or_else(|e| e.into_inner());
    if GENERATION.load(Ordering::SeqCst) == generation {
        *slot = Some(player);
    } else {
        // Stopped while the file opened.
        let _ = player.Pause();
        let _ = player.Close();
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
