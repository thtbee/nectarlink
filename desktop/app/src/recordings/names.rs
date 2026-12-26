// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::*;

/// Formats a recording's base name (`Recording 2026-10-07 14.32`).
pub fn format_recording_stem(year: u16, month: u16, day: u16, hour: u16, minute: u16) -> String {
    format!("Recording {year:04}-{month:02}-{day:02} {hour:02}.{minute:02}")
}

/// Base name for a recording saved right now, in local time.
#[cfg(windows)]
pub fn current_recording_stem() -> String {
    // SAFETY: GetLocalTime always succeeds and writes a SYSTEMTIME struct.
    let st = unsafe { GetLocalTime() };
    format_recording_stem(st.wYear, st.wMonth, st.wDay, st.wHour, st.wMinute)
}

#[cfg(not(windows))]
pub fn current_recording_stem() -> String {
    // SAFETY: `libc::time` and `libc::localtime_r` are thread-safe POSIX calls
    // operating on stack-allocated `time_t` and `tm` values.
    unsafe {
        let mut t: libc::time_t = 0;
        libc::time(&mut t);
        let mut tm = std::mem::zeroed::<libc::tm>();
        libc::localtime_r(&t, &mut tm);
        format_recording_stem(
            (tm.tm_year + 1900) as u16,
            (tm.tm_mon + 1) as u16,
            tm.tm_mday as u16,
            tm.tm_hour as u16,
            tm.tm_min as u16,
        )
    }
}

/// The name the phone gave a recording (`Recording 2026-10-07 14.32`, from
/// when it started), so one that waited for the PC keeps its own time.
/// `None` for anything else.
pub fn stem_from_phone(name: &str) -> Option<String> {
    let stem = Path::new(name).file_stem()?.to_str()?;
    // The phone's own " (2)" for two in a minute goes; this folder numbers its own.
    let stem = stem.rsplit_once(" (").filter(|(_, n)| n.ends_with(')')).map_or(stem, |(s, _)| s);
    let time = stem.strip_prefix("Recording ")?;
    let ok = time.len() == "2026-10-07 14.32".len()
        && time.chars().enumerate().all(|(i, c)| match i {
            4 | 7 => c == '-',
            10 => c == ' ',
            13 => c == '.',
            _ => c.is_ascii_digit(),
        });
    ok.then(|| stem.to_owned())
}

/// Picks `dir/<stem>.<ext>`, or `dir/<stem> (2).<ext>` and so on if either the
/// audio file or its `.markers.txt` companion already exists. Never overwrites.
pub fn unique_recording_path(dir: &Path, stem: &str, ext: &str) -> PathBuf {
    let ext = ext.trim_start_matches('.');
    let first = dir.join(format!("{stem}.{ext}"));
    let first_markers = dir.join(format!("{stem}.markers.txt"));
    if !first.exists() && !first_markers.exists() {
        return first;
    }
    (2..)
        .map(|n| {
            let candidate_stem = format!("{stem} ({n})");
            (dir.join(format!("{candidate_stem}.{ext}")), dir.join(format!("{candidate_stem}.markers.txt")))
        })
        .find(|(audio, markers)| !audio.exists() && !markers.exists())
        .map(|(audio, _)| audio)
        .unwrap_or_else(|| first)
}

/// Companion marker file path next to `audio_path` (`<stem>.markers.txt`).
pub fn markers_path_for(audio_path: &Path) -> PathBuf {
    let stem = audio_path.file_stem().and_then(|s| s.to_str()).unwrap_or("Recording");
    audio_path.with_file_name(format!("{stem}.markers.txt"))
}

/// Formats recording markers as human-readable lines (`MM:SS.mmm  <label>`).
pub fn format_markers(markers: &[RecordingMarker]) -> String {
    let mut out = String::new();
    for (i, m) in markers.iter().enumerate() {
        let ts = format_timestamp_ms(m.at_ms);
        match m.label.as_deref().map(str::trim).filter(|l| !l.is_empty()) {
            Some(label) => out.push_str(&format!("{ts}  {label}\n")),
            None => out.push_str(&format!("{ts}  Marker {}\n", i + 1)),
        }
    }
    out
}

fn format_timestamp_ms(ms: u64) -> String {
    let total_secs = ms / 1000;
    let millis = ms % 1000;
    let hours = total_secs / 3600;
    let mins = (total_secs % 3600) / 60;
    let secs = total_secs % 60;
    if hours > 0 {
        format!("{hours:02}:{mins:02}:{secs:02}.{millis:03}")
    } else {
        format!("{mins:02}:{secs:02}.{millis:03}")
    }
}

/// Moves or converts a received `.m4a` recording into `dest_dir` under `stem`
/// in `format`, falling back to keeping the original `.m4a` if conversion
/// fails, and writes `<stem>.markers.txt` when `markers` is non-empty.
pub fn save_received_recording(
    src_m4a: &Path,
    dest_dir: &Path,
    stem: &str,
    format: RecordingFormat,
    markers: &[RecordingMarker],
) -> std::io::Result<PathBuf> {
    fs::create_dir_all(dest_dir)?;

    let final_path = match format {
        RecordingFormat::M4a => {
            let dest = unique_recording_path(dest_dir, stem, "m4a");
            move_file(src_m4a, &dest)?;
            dest
        }
        RecordingFormat::Mp3 | RecordingFormat::Wav | RecordingFormat::Flac => {
            let dest = unique_recording_path(dest_dir, stem, format.as_str());
            match convert_audio(src_m4a, &dest, format) {
                Ok(()) if dest.exists() && fs::metadata(&dest).is_ok_and(|m| m.len() > 0) => {
                    let _ = fs::remove_file(src_m4a);
                    dest
                }
                Ok(()) => {
                    let _ = fs::remove_file(&dest);
                    tracing::warn!(format = %format.as_str(), "converted audio was empty; keeping original .m4a");
                    let fallback = unique_recording_path(dest_dir, stem, "m4a");
                    move_file(src_m4a, &fallback)?;
                    fallback
                }
                Err(e) => {
                    let _ = fs::remove_file(&dest);
                    tracing::warn!(error = %e, format = %format.as_str(), "audio conversion failed; keeping original .m4a");
                    let fallback = unique_recording_path(dest_dir, stem, "m4a");
                    move_file(src_m4a, &fallback)?;
                    fallback
                }
            }
        }
    };

    if !markers.is_empty() {
        let markers_file = markers_path_for(&final_path);
        if let Err(e) = fs::write(&markers_file, format_markers(markers)) {
            tracing::warn!(error = %e, "can't write recording markers file");
        }
    }

    Ok(final_path)
}

fn move_file(src: &Path, dest: &Path) -> std::io::Result<()> {
    if fs::rename(src, dest).is_ok() {
        return Ok(());
    }
    fs::copy(src, dest)?;
    let _ = fs::remove_file(src);
    Ok(())
}
