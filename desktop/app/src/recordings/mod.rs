// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Voice recordings received from a paired phone (docs/protocol/recorder.md):
//! naming by date and time without overwriting, optional Media Foundation
//! conversion (`M4A` kept as recorded, `MP3`, `WAV`, or `FLAC`), marker sidecar
//! files (`<stem>.markers.txt`), and the Windows notification on completion.

#![allow(unsafe_code)]

use crate::i18n::tr;
use std::{
    fs,
    path::{Path, PathBuf},
    sync::Mutex,
    time::{Instant, SystemTime},
};

use nectarlink_core::{RecordingMarker, Transfer, TransferState};
#[cfg(windows)]
use windows::{
    Win32::{
        Media::MediaFoundation::{
            IMFAttributes, IMFMediaType, IMFSample, IMFSourceReader, MF_MT_AUDIO_AVG_BYTES_PER_SECOND,
            MF_MT_AUDIO_BITS_PER_SAMPLE, MF_MT_AUDIO_NUM_CHANNELS, MF_MT_AUDIO_SAMPLES_PER_SECOND,
            MF_MT_MAJOR_TYPE, MF_MT_SUBTYPE, MF_SOURCE_READER_FIRST_AUDIO_STREAM,
            MF_SOURCE_READERF_ENDOFSTREAM, MF_TRANSCODE_CONTAINERTYPE, MFAudioFormat_FLAC, MFAudioFormat_MP3,
            MFAudioFormat_PCM, MFCreateAttributes, MFCreateMediaType, MFCreateSinkWriterFromURL,
            MFCreateSourceReaderFromURL, MFMediaType_Audio, MFT_ENUM_FLAG_ALL, MFTranscodeContainerType_MP3,
            MFTranscodeGetAudioOutputAvailableTypes,
        },
        System::SystemInformation::GetLocalTime,
    },
    core::{HSTRING, Interface},
};

#[cfg(windows)]
use crate::platform::h264::ensure_mf_started;
use crate::{
    core_host,
    platform::toast::{self, Toast},
    settings::{RecordingFormat, Settings},
    transfers::{ACTION_OPEN, ACTION_SHOW, TOAST_GROUP},
};

#[derive(Debug, Default)]
struct RuntimeConfig {
    folder: Option<PathBuf>,
    format: RecordingFormat,
    updated_at: Option<SystemTime>,
}

static CONFIG: Mutex<RuntimeConfig> =
    Mutex::new(RuntimeConfig { folder: None, format: RecordingFormat::M4a, updated_at: None });

/// Initializes the in-memory recording preferences from loaded settings.
pub fn init(settings: &Settings) {
    let mut cfg = CONFIG.lock().unwrap_or_else(|e| e.into_inner());
    cfg.folder = settings.recordings_folder.clone();
    cfg.format = settings.recordings_format;
    cfg.updated_at = Some(SystemTime::now());
}

pub fn set_folder(folder: Option<PathBuf>) {
    let mut cfg = CONFIG.lock().unwrap_or_else(|e| e.into_inner());
    cfg.folder = folder;
    cfg.updated_at = Some(SystemTime::now());
}

pub fn set_format(format: RecordingFormat) {
    let mut cfg = CONFIG.lock().unwrap_or_else(|e| e.into_inner());
    cfg.format = format;
    cfg.updated_at = Some(SystemTime::now());
}

/// Default folder: `Documents\Nectarlink Recordings`.
pub fn default_folder() -> PathBuf {
    dirs::document_dir()
        .unwrap_or_else(|| core_host::host().data_dir.join("recordings"))
        .join("Nectarlink Recordings")
}

/// The folder where recordings go right now (`configured` if set, otherwise
/// `Documents\Nectarlink Recordings`).
pub fn effective_folder(configured: Option<&Path>) -> PathBuf {
    configured.filter(|p| !p.as_os_str().is_empty()).map(Path::to_path_buf).unwrap_or_else(default_folder)
}

fn active_config() -> (PathBuf, RecordingFormat) {
    let data_dir = &core_host::host().data_dir;
    let settings_path = data_dir.join("desktop-settings.json");
    let disk_mtime = fs::metadata(&settings_path).and_then(|m| m.modified()).ok();
    let cfg = CONFIG.lock().unwrap_or_else(|e| e.into_inner());
    let disk_is_newer = match (disk_mtime, cfg.updated_at) {
        (Some(m), Some(u)) => m > u,
        (Some(_), None) => true,
        _ => false,
    };
    if disk_is_newer {
        drop(cfg);
        let loaded = Settings::load(data_dir);
        let folder = effective_folder(loaded.recordings_folder.as_deref());
        return (folder, loaded.recordings_format);
    }
    (effective_folder(cfg.folder.as_deref()), cfg.format)
}

mod audio;
mod names;

pub use audio::*;
pub use names::*;

/// Handles a completed incoming voice recording transfer off the UI thread:
/// moves/converts the file into the Recordings folder, writes markers when
/// present, updates the transfer entry in Home, and posts the Windows toast.
pub fn on_done(transfer: Transfer) {
    let TransferState::Done { ref saved } = transfer.state else { return };
    let Some(src) = saved.first().cloned() else { return };
    let (dest_dir, format) = active_config();
    let stem = transfer.names.first().and_then(|n| stem_from_phone(n)).unwrap_or_else(current_recording_stem);

    core_host::spawn(async move {
        let markers = transfer.markers.clone();
        let src_for_job = src.clone();
        let dir_for_job = dest_dir.clone();
        let result = tokio::task::spawn_blocking(move || {
            save_received_recording(&src_for_job, &dir_for_job, &stem, format, &markers)
        })
        .await;

        let final_path = match result {
            Ok(Ok(path)) => path,
            Ok(Err(e)) => {
                tracing::warn!(error = %e, "couldn't move or convert recording; keeping received path");
                src
            }
            Err(e) => {
                tracing::warn!(error = %e, "recording task panicked");
                src
            }
        };

        let file_name = final_path
            .file_name()
            .and_then(|n| n.to_str())
            .map(str::to_owned)
            .unwrap_or_else(|| "Recording.m4a".into());

        let mut updated = transfer.clone();
        updated.names = vec![file_name.clone()];
        if let Ok(meta) = fs::metadata(&final_path) {
            updated.total = meta.len();
            updated.done = meta.len();
        }
        updated.state = TransferState::Done { saved: vec![final_path.clone()] };
        let total_bytes = updated.total;
        core_host::host().hub.update(|s| s.update_transfer(updated, Instant::now()));
        if let Some(node) = core_host::node() {
            let final_path_str = final_path.to_string_lossy();
            let detail = match transfer.markers.len() {
                0 => String::new(),
                // Stored with the row, so in the language at the time.
                1 => tr!("Recordings", "1 marker"),
                n => tr!("Recordings", "%1 markers", n),
            };
            node.update_timeline_by_ref(
                &transfer.id,
                nectarlink_core::TimelineKind::Recording,
                &file_name,
                &detail,
                &final_path_str,
                total_bytes,
            );
        }

        let device = core_host::host()
            .hub
            .read(|s| s.name_of(&transfer.device))
            .unwrap_or_else(|| tr!("App", "your phone"));

        let body = if transfer.markers.is_empty() {
            file_name
        } else if transfer.markers.len() == 1 {
            tr!("Recordings", "%1 · 1 marker", file_name)
        } else {
            tr!("Recordings", "%1 · %2 markers", file_name, transfer.markers.len())
        };

        toast::show(Toast {
            device: TOAST_GROUP.into(),
            key: final_path.to_string_lossy().into_owned(),
            title: tr!("Recordings", "Recording from %1 saved", device),
            body,
            attribution: "NectarLink".into(),
            icon: None,
            image: None,
            actions: vec![
                (ACTION_OPEN.into(), tr!("Recordings", "Open")),
                (ACTION_SHOW.into(), tr!("Recordings", "Show in folder")),
            ],
            reply: None,
            silent: false,
            progress: None,
            call: false,
            persistent: false,
        });
    });
}

#[cfg(test)]
mod tests;
