// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! The sound this PC rings with when a phone finds it: the default sound, or
//! a file picked in Settings. Each platform's `sound` module plays it, and
//! falls back to the default when the file is gone or won't play.

use std::{
    path::{Path, PathBuf},
    time::Duration,
};

/// The kinds of sound file each platform's player handles.
#[cfg(target_os = "macos")]
pub const EXTENSIONS: &[&str] = &["wav", "mp3", "flac", "aiff", "m4a"];
#[cfg(not(target_os = "macos"))]
pub const EXTENSIONS: &[&str] = &["wav", "mp3", "ogg", "flac"];

/// How long the Play button in Settings rings for.
pub const PREVIEW: Duration = Duration::from_secs(5);

/// Whether `path` has one of [`EXTENSIONS`], in any case.
pub fn is_sound_file(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| EXTENSIONS.iter().any(|known| known.eq_ignore_ascii_case(ext)))
}

/// The picked sound to ring with, or `None` for the default sound: nothing
/// was picked, the file is gone, or it isn't a kind of sound this PC plays.
pub fn playable(custom: Option<&Path>) -> Option<PathBuf> {
    let path = custom?;
    (is_sound_file(path) && path.is_file()).then(|| path.to_path_buf())
}

/// What a ring plays right now (`None` is the default sound).
pub fn current() -> Option<PathBuf> {
    playable(crate::settings::ring_sound().as_deref())
}

/// The name Settings shows for a picked sound.
pub fn display_name(path: &Path) -> String {
    path.file_name().map_or_else(|| path.to_string_lossy().into_owned(), |n| n.to_string_lossy().into_owned())
}

/// A phone looks for this PC: rings, with the speakers turned on and up so
/// it's heard on a muted PC too, until [`stop_ring`] (which the core calls
/// after a minute at the latest). They go back as they were then.
pub fn ring() {
    crate::speakers::loud();
    crate::platform::sound::start_ringing();
}

/// The PC was found, or the phone stopped looking.
pub fn stop_ring() {
    // Silent first: the ring's last moment isn't heard at another volume.
    crate::platform::sound::stop_ringing();
    crate::speakers::loud_over();
}

/// Plays the ring sound briefly, the way a ring would, at the volume the
/// speakers have.
pub fn preview() {
    crate::platform::sound::ring_for(PREVIEW);
}

/// Stops a preview (or a ring) early.
pub fn stop_preview() {
    stop_ring();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_picked_rings_with_the_default() {
        assert_eq!(playable(None), None);
    }

    #[test]
    fn a_missing_file_rings_with_the_default() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(playable(Some(&dir.path().join("gone.wav"))), None);
    }

    #[test]
    fn a_folder_or_an_unknown_kind_of_file_rings_with_the_default() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("sounds.wav");
        std::fs::create_dir(&folder).unwrap();
        assert_eq!(playable(Some(&folder)), None);
        let text = dir.path().join("notes.txt");
        std::fs::write(&text, b"not a sound").unwrap();
        assert_eq!(playable(Some(&text)), None);
    }

    #[test]
    fn a_picked_sound_that_exists_is_played() {
        let dir = tempfile::tempdir().unwrap();
        let bell = dir.path().join("Bell.WAV");
        std::fs::write(&bell, b"RIFF").unwrap();
        assert_eq!(playable(Some(&bell)), Some(bell.clone()));
        assert_eq!(display_name(&bell), "Bell.WAV");
    }

    #[test]
    fn every_platform_plays_wav_mp3_and_flac() {
        for ext in ["wav", "mp3", "flac"] {
            assert!(is_sound_file(Path::new(&format!("ring.{ext}"))), "{ext}");
        }
        assert!(!is_sound_file(Path::new("ring")));
    }
}
