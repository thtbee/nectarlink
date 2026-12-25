// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::*;

/// How long seeking is kept through a moment without it, and how far past
/// its end a track's held timeline may run.
pub(super) const TIMELINE_HOLD: Duration = Duration::from_secs(10);

/// Players' timelines as last reported. Apps (browsers above all) report an
/// empty timeline, or stop offering seeking, around play and pause or
/// between updates, sometimes for longer stretches; each gap reached the
/// phone, and its media controls dropped the seek bar until play or pause
/// brought the timeline back (#392). For the same track, a missing timeline
/// is carried on from the last one for as long as that track would still be
/// playing, and seeking that drops out alone is kept for [`TIMELINE_HOLD`].
#[derive(Default)]
pub(super) struct SteadyTimelines {
    pub(super) seen: HashMap<String, SeenTimeline>,
}

pub(super) struct SeenTimeline {
    pub(super) title: Option<String>,
    pub(super) duration: u64,
    pub(super) position: u64,
    pub(super) playing: bool,
    /// When the app last reported this timeline itself.
    pub(super) at: Instant,
    /// When the app last offered seeking.
    seek_at: Option<Instant>,
}

impl SeenTimeline {
    /// Whether this timeline still stands in for one the app stopped
    /// reporting: while paused, or until the track would have ended.
    fn lasts(&self, now: Instant) -> bool {
        let since = now.saturating_duration_since(self.at);
        !self.playing
            || since < TIMELINE_HOLD
            || self.position.saturating_add(since.as_millis() as u64) < self.duration
    }

    /// Whether the app offered seeking while it still reported this timeline.
    fn could_seek(&self) -> bool {
        self.seek_at.is_some_and(|at| self.at.saturating_duration_since(at) < TIMELINE_HOLD)
    }
}

impl SteadyTimelines {
    pub(super) fn steady(&mut self, players: &mut [MediaPlayer], now: Instant) {
        self.seen.retain(|id, _| players.iter().any(|p| &p.id == id));
        for p in players.iter_mut() {
            let offers_seek = p.actions.iter().any(|a| a == "seek");
            let same_track = self.seen.get(&p.id).filter(|s| s.title == p.title);
            let held = |at: Instant| now.saturating_duration_since(at) < TIMELINE_HOLD;
            if let (Some(duration), Some(position)) = (p.duration, p.position) {
                let seek_at = if offers_seek { Some(now) } else { same_track.and_then(|s| s.seek_at) };
                if !offers_seek && seek_at.is_some_and(held) {
                    p.actions.push("seek".to_owned());
                }
                self.seen.insert(
                    p.id.clone(),
                    SeenTimeline {
                        title: p.title.clone(),
                        duration,
                        position,
                        playing: p.playing,
                        at: now,
                        seek_at,
                    },
                );
            } else if let Some(s) = same_track.filter(|s| s.lasts(now)) {
                let moved =
                    if s.playing { now.saturating_duration_since(s.at).as_millis() as u64 } else { 0 };
                let position = s.position.saturating_add(moved).min(s.duration);
                let (duration, could_seek) = (s.duration, s.could_seek());
                // A player that stops reporting its timeline as it pauses
                // stays where the first look saw it paused, rather than
                // running on as if it still played (#1157), and runs on
                // from there once it plays again.
                let (paused_now, resumed_now) = (s.playing && !p.playing, !s.playing && p.playing);
                p.duration = Some(duration);
                p.position = Some(position);
                if !offers_seek && could_seek {
                    p.actions.push("seek".to_owned());
                }
                if (paused_now || resumed_now)
                    && let Some(seen) = self.seen.get_mut(&p.id)
                {
                    seen.position = position;
                    seen.playing = p.playing;
                    if resumed_now {
                        seen.at = now;
                    }
                }
            } else {
                self.seen.remove(&p.id);
            }
        }
    }
}

/// Compares two snapshots of [`MediaPlayer`]s while ignoring normal linear playback
/// position progression so the 4-second poll does not trigger spurious UI/network updates.
pub(super) fn players_meaningfully_changed(
    old: &[MediaPlayer],
    new: &[MediaPlayer],
    elapsed: Duration,
) -> bool {
    if old.len() != new.len() {
        return true;
    }
    let elapsed_ms = elapsed.as_millis() as u64;
    for (a, b) in old.iter().zip(new.iter()) {
        if a.id != b.id
            || a.app != b.app
            || a.title != b.title
            || a.artist != b.artist
            || a.album != b.album
            || a.playing != b.playing
            || a.duration != b.duration
            || a.actions != b.actions
            || a.art_key != b.art_key
            || a.art.is_some() != b.art.is_some()
        {
            return true;
        }
        match (a.position, b.position) {
            (None, None) => {}
            (Some(_), None) | (None, Some(_)) => return true,
            (Some(old_pos), Some(new_pos)) => {
                let expected = if a.playing {
                    old_pos.saturating_add(elapsed_ms).min(a.duration.unwrap_or(u64::MAX))
                } else {
                    old_pos
                };
                if new_pos.abs_diff(expected) > 1500 {
                    return true;
                }
            }
        }
    }
    false
}
