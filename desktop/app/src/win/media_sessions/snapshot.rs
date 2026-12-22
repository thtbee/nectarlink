// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;

pub(super) fn watch(
    session: &GlobalSystemMediaTransportControlsSession,
    changed: &mpsc::Sender<()>,
) -> windows::core::Result<()> {
    session.MediaPropertiesChanged(&TypedEventHandler::new({
        let changed = changed.clone();
        move |_, _| {
            let _ = changed.send(());
            Ok(())
        }
    }))?;
    session.PlaybackInfoChanged(&TypedEventHandler::new({
        let changed = changed.clone();
        move |_, _| {
            let _ = changed.send(());
            Ok(())
        }
    }))?;
    session.TimelinePropertiesChanged(&TypedEventHandler::new({
        let changed = changed.clone();
        move |_, _| {
            let _ = changed.send(());
            Ok(())
        }
    }))?;
    Ok(())
}

/// Every session but NectarLink's own, playing ones first (with Windows'
/// current session first within each group).
pub(super) fn snapshot(
    live: &[(GlobalSystemMediaTransportControlsSession, String)],
    current: Option<&GlobalSystemMediaTransportControlsSession>,
    art: &mut ArtCache,
) -> Vec<MediaPlayer> {
    let looked_at = Instant::now();
    let mut players: Vec<(bool, MediaPlayer)> = live
        .iter()
        .filter_map(|(session, aumid)| {
            let id =
                with_sessions(|ids| ids.id_for(session).map(str::to_owned)).unwrap_or_else(|| aumid.clone());
            match player(session, id, aumid, art) {
                Ok(Some(p)) => Some((current.is_some_and(|c| c == session), p)),
                Ok(None) => None,
                Err(e) => {
                    tracing::debug!(error = %e, "can't read a media session");
                    None
                }
            }
        })
        .collect();
    {
        let mut guard = VIDEO.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(set) = guard.as_mut() {
            set.retain(|id| players.iter().any(|(_, p)| &p.id == id));
        }
    }
    for (_, p) in &players {
        paused_for_call(|s| s.observe(&p.id, p.playing, looked_at));
    }
    sort_snapshot(&mut players);
    players.into_iter().map(|(_, p)| p).collect()
}

/// Orders Windows media sessions with playing players first, then Windows'
/// current session within each group (#1574).
pub(super) fn sort_snapshot(players: &mut [(bool, MediaPlayer)]) {
    players.sort_by_key(|(is_current, p)| (!p.playing, !*is_current));
}

/// Whether a session's app ID is NectarLink's own: the process's ID, or the
/// sparse package's (`Nectarlink.Desktop_<publisher>!Nectarlink`) when the
/// app runs with package identity.
pub(super) fn is_own_id(id: &str) -> bool {
    id.eq_ignore_ascii_case(AUMID)
        || id.get(..AUMID.len() + 1).is_some_and(|p| p.eq_ignore_ascii_case(&format!("{AUMID}_")))
}

/// How far a player that says it plays at `rate` got in `ms`.
pub(super) fn played_since(ms: i64, rate: f64) -> u64 {
    // Some leave it at 0 while they play; none plays backwards.
    let rate = if rate.is_finite() && rate > 0.0 { rate.min(16.0) } else { 1.0 };
    (ms.max(0) as f64 * rate) as u64
}

pub(super) fn player(
    session: &GlobalSystemMediaTransportControlsSession,
    id: String,
    raw_aumid: &str,
    art: &mut ArtCache,
) -> windows::core::Result<Option<MediaPlayer>> {
    if is_own_id(raw_aumid) {
        return Ok(None);
    }
    let info = session.GetPlaybackInfo()?;
    let status = info.PlaybackStatus()?;
    if status == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Closed {
        return Ok(None);
    }
    let properties = answer(|done| session.TryGetMediaPropertiesAsync()?.when(done))?;
    // A phone's media this PC shows in the flyout, under whatever ID Windows
    // gives it: sending it on would play a phone's music back to it (#653).
    let raw = |s: windows::core::Result<HSTRING>| s.map(|s| s.to_string_lossy()).unwrap_or_default();
    if super::smtc::is_published(&raw(properties.Title()), &raw(properties.Artist())) {
        return Ok(None);
    }
    let text = |s: windows::core::Result<HSTRING>| {
        s.ok().map(|s| s.to_string_lossy()).filter(|s| !s.trim().is_empty())
    };
    let mut title = text(properties.Title());
    let artist = text(properties.Artist()).filter(|a| !is_opaque_id(a));
    let album = text(properties.AlbumTitle()).filter(|a| !is_opaque_id(a));
    if title.is_none() {
        return Ok(None);
    }
    let video =
        properties.PlaybackType().and_then(|t| t.Value()).is_ok_and(|t| t == MediaPlaybackType::Video);
    {
        let mut guard = VIDEO.lock().unwrap_or_else(|e| e.into_inner());
        let set = guard.get_or_insert_default();
        if video {
            set.insert(id.clone());
        } else {
            set.remove(&id);
        }
    }
    let playing = status == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing;
    let controls = info.Controls()?;
    let mut actions = Vec::new();
    for (on, action) in [
        (controls.IsPlayEnabled()?, "play"),
        (controls.IsPauseEnabled()?, "pause"),
        (controls.IsNextEnabled()?, "next"),
        (controls.IsPreviousEnabled()?, "previous"),
        (controls.IsPlaybackPositionEnabled()?, "seek"),
    ] {
        if on {
            actions.push(action.to_owned());
        }
    }

    let timeline = session.GetTimelineProperties()?;
    let ms = |ticks: i64| u64::try_from(ticks / 10_000).unwrap_or(0);
    let duration = ms(timeline.EndTime()?.duration - timeline.StartTime()?.duration);
    let (duration, position) = if duration > 0 {
        let mut position = ms(timeline.Position()?.duration);
        // The position is as of the last update; it has moved on since.
        if playing {
            let updated = timeline.LastUpdatedTime()?.universal_time;
            let updated_ms = updated / 10_000 - WINDOWS_TO_UNIX_SECS * 1000;
            let now_ms = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64);
            let rate = info.PlaybackRate().and_then(|rate| rate.Value()).unwrap_or(1.0);
            position = position.saturating_add(played_since(now_ms - updated_ms, rate));
        }
        (Some(duration), Some(position.min(duration)))
    } else {
        (None, None)
    };

    let mut resolved_app = app_name(raw_aumid);
    let is_browser_app = matches!(
        resolved_app.as_str(),
        "Browser" | "Media" | "Chrome" | "Edge" | "Brave" | "Firefox" | "Vivaldi" | "Opera" | "Zen"
    );
    if is_browser_app
        && let Some(t) = title.clone()
        && let Some((clean_title, site)) = t.rsplit_once(" on ")
    {
        let site = site.trim();
        let clean_title = clean_title.trim();
        if !site.is_empty() && !clean_title.is_empty() && site.len() <= 28 && !is_opaque_id(site) {
            resolved_app = site.to_owned();
            title = Some(clean_title.to_owned());
        }
    }
    let has_smtc_thumb = properties.Thumbnail().is_ok();
    let (art_key, art_bytes) = art
        .get(
            Playing { id: raw_aumid, title: &title, artist: &artist, album: &album },
            has_smtc_thumb,
            Instant::now(),
            || thumbnail(&properties),
        )
        .unzip();
    Ok(Some(MediaPlayer {
        app: resolved_app,
        id,
        title,
        artist,
        album,
        playing,
        duration,
        position,
        actions,
        art_key,
        art: art_bytes,
    }))
}
