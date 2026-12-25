// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::*;

#[test]
fn players_are_looked_for_every_few_seconds_while_a_phone_is_connected() {
    let secs = |d: Duration| d.as_secs_f32();
    assert_eq!(rescan_after(true, false, false, false), Duration::from_millis(400));
    // A phone shows the media centre: a new, paused or quiet player shows up in moments.
    assert_eq!(secs(rescan_after(false, false, true, true)), 4.0);
    assert_eq!(secs(rescan_after(false, false, false, true)), 4.0);
    assert_eq!(secs(rescan_after(false, true, true, false)), 4.0);
    // No phone and nothing playing: change events, and a rare look.
    assert_eq!(secs(rescan_after(false, false, true, false)), 30.0);
    assert_eq!(secs(rescan_after(false, false, false, false)), 60.0);
}

#[test]
fn nectarlinks_own_sessions_are_left_out() {
    assert!(is_own_id("Nectarlink.Desktop"));
    assert!(is_own_id("Nectarlink.Desktop_x9vsc3j3gdrmg!Nectarlink"));
    assert!(!is_own_id("Spotify.exe"));
    assert!(!is_own_id("Nectarlink.DesktopOther"));
    assert!(!is_own_id("Nectar"));
}

fn playing(title: &str, timeline: Option<(u64, u64)>, seek: bool) -> MediaPlayer {
    MediaPlayer {
        id: "Chrome".into(),
        app: "Chrome".into(),
        title: Some(title.into()),
        artist: None,
        album: None,
        playing: true,
        duration: timeline.map(|t| t.0),
        position: timeline.map(|t| t.1),
        actions: [Some("pause"), seek.then_some("seek")].into_iter().flatten().map(str::to_owned).collect(),
        art_key: None,
        art: None,
    }
}

#[test]
fn a_moment_without_a_timeline_keeps_the_seek_bar() {
    let mut steady = SteadyTimelines::default();
    let start = Instant::now();
    let mut first = [playing("Clip", Some((600_000, 10_000)), true)];
    steady.steady(&mut first, start);

    // The app drops its timeline and seeking for a moment.
    let mut blip = [playing("Clip", None, false)];
    steady.steady(&mut blip, start + Duration::from_secs(2));
    assert_eq!(blip[0].duration, Some(600_000));
    assert_eq!(blip[0].position, Some(12_000));
    assert!(blip[0].actions.iter().any(|a| a == "seek"));

    // Seeking alone dropping out is held too.
    let mut no_seek = [playing("Clip", Some((600_000, 13_000)), false)];
    steady.steady(&mut no_seek, start + Duration::from_secs(3));
    assert!(no_seek[0].actions.iter().any(|a| a == "seek"));
}

#[test]
fn a_long_stretch_without_a_timeline_keeps_the_seek_bar_while_the_track_plays() {
    let mut steady = SteadyTimelines::default();
    let start = Instant::now();
    steady.steady(&mut [playing("Clip", Some((600_000, 10_000)), true)], start);

    // The app reports no timeline and no seeking for two minutes.
    let mut gap = [playing("Clip", None, false)];
    steady.steady(&mut gap, start + Duration::from_secs(120));
    assert_eq!(gap[0].duration, Some(600_000));
    assert_eq!(gap[0].position, Some(130_000));
    assert!(gap[0].actions.iter().any(|a| a == "seek"));

    // Seeking it had stopped offering before then isn't brought back.
    let mut steady = SteadyTimelines::default();
    steady.steady(&mut [playing("Clip", Some((600_000, 10_000)), true)], start);
    let at = start + TIMELINE_HOLD * 2;
    steady.steady(&mut [playing("Clip", Some((600_000, 30_000)), false)], at);
    let mut gap = [playing("Clip", None, false)];
    steady.steady(&mut gap, at + Duration::from_secs(1));
    assert_eq!(gap[0].duration, Some(600_000));
    assert!(!gap[0].actions.iter().any(|a| a == "seek"));
}

#[test]
fn a_lasting_or_new_track_without_a_timeline_shows_none() {
    let mut steady = SteadyTimelines::default();
    let start = Instant::now();
    steady.steady(&mut [playing("Clip", Some((600_000, 10_000)), true)], start);

    let mut next = [playing("Another", None, false)];
    steady.steady(&mut next, start + Duration::from_secs(1));
    assert_eq!(next[0].duration, None);
    assert!(!next[0].actions.iter().any(|a| a == "seek"));

    // Carried on past where the track would have ended, it stops.
    steady.steady(&mut [playing("Clip", Some((15_000, 10_000)), true)], start);
    let mut ended = [playing("Clip", None, false)];
    steady.steady(&mut ended, start + Duration::from_secs(5) + TIMELINE_HOLD);
    assert_eq!(ended[0].duration, None);

    let mut seekless = [playing("Clip", Some((600_000, 10_000)), false)];
    steady.steady(&mut seekless, start + TIMELINE_HOLD * 3);
    assert!(!seekless[0].actions.iter().any(|a| a == "seek"));
}

#[test]
fn a_player_that_pauses_without_a_timeline_stops_where_it_paused() {
    let secs = Duration::from_secs;
    let paused = |p: MediaPlayer| MediaPlayer { playing: false, ..p };
    let mut steady = SteadyTimelines::default();
    let start = Instant::now();
    steady.steady(&mut [playing("Song", Some((300_000, 10_000)), true)], start);
    // Paused 2 s on, and the timeline went with it.
    let mut first = [paused(playing("Song", None, false))];
    steady.steady(&mut first, start + secs(2));
    assert_eq!(first[0].position, Some(12_000));
    // Still paused a while later: the bar stays there.
    let mut later = [paused(playing("Song", None, false))];
    steady.steady(&mut later, start + secs(30));
    assert_eq!(later[0].position, Some(12_000));
    // Playing again, it runs on from there.
    let mut again = [playing("Song", None, false)];
    steady.steady(&mut again, start + secs(40));
    assert_eq!(again[0].position, Some(12_000));
    let mut on = [playing("Song", None, false)];
    steady.steady(&mut on, start + secs(45));
    assert_eq!(on[0].position, Some(17_000));
}

#[test]
fn play_or_pause_falls_back_to_the_toggle_only_to_change_state() {
    use Call::*;
    // The button asked for first; the toggle when it's offered and the
    // player isn't already there.
    assert_eq!(play_pause_tries(false, true, true), [Pause, Toggle]);
    assert_eq!(play_pause_tries(true, false, true), [Play, Toggle]);
    // Already there: a toggle would undo it.
    assert_eq!(play_pause_tries(false, false, true), [Pause]);
    assert_eq!(play_pause_tries(true, true, true), [Play]);
    // No toggle offered.
    assert_eq!(play_pause_tries(false, true, false), [Pause]);
}

#[test]
fn app_ids_are_logged_by_kind_and_a_short_hash() {
    assert_eq!(id_kind("SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify"), "packaged");
    assert_eq!(id_kind(r"C:\Program Files\AIMP\AIMP.exe"), "exe_path");
    assert_eq!(id_kind("AIMP.exe"), "exe");
    assert_eq!(id_kind("mpc-be64.exe#2"), "exe");
    assert_eq!(id_kind("Spotifast"), "name");
    let id = log_id(r"C:\Users\someone\AIMP\AIMP.exe");
    assert_eq!(id.len(), 8);
    assert!(id.chars().all(|c| c.is_ascii_hexdigit()));
    assert!(!id.contains("someone"));
    assert_eq!(id, log_id(r"C:\Users\someone\AIMP\AIMP.exe"), "the same player reads the same");
    assert_ne!(id, log_id("AIMP.exe"));
}

#[test]
fn app_ids_read_as_names() {
    assert_eq!(readable_name("Spotify.exe"), "Spotify");
    assert_eq!(readable_name(r"C:\Program Files\VideoLAN\vlc.exe"), "vlc");
    assert_eq!(readable_name("Microsoft.ZuneMusic_8wekyb3d8bbwe!Microsoft.ZuneMusic"), "Media Player");
    assert_eq!(readable_name("F0DC299D809B9700"), "Browser");
    assert_eq!(readable_name("Chrome"), "Chrome");
    assert_eq!(readable_name(""), "Media");
}

fn track<'a>(title: &'a Option<String>, album: &'a Option<String>) -> Playing<'a> {
    Playing { id: "app", title, artist: &None, album }
}

#[test]
fn artwork_is_read_until_it_settles_and_then_not_again() {
    let mut cache = ArtCache::default();
    let title = Some("Song".to_owned());
    let album = Some("Album".to_owned());
    let start = Instant::now();
    let at = |ms: u64| start + Duration::from_millis(ms);
    let mut reads = 0;
    // The browser still shows the last track's cover under the new title.
    for (ms, player_has, expected) in [(0, 9, 9), (400, 1, 1), (3000, 1, 1), (7000, 7, 1), (9000, 7, 1)] {
        let art = cache.get(track(&title, &album), true, at(ms), || {
            reads += 1;
            Some(vec![player_has])
        });
        assert_eq!(art.map(|(_, b)| b), Some(vec![expected]), "at {ms} ms");
    }
    assert_eq!(reads, 3, "final once it settled");
    assert!(cache.get(track(&Some("Other".into()), &None), false, at(0), || None).is_none());
    // Another track of the album without a cover gets the settled one.
    let fallback = cache.get(track(&Some("Track 2".into()), &album), false, at(9000), || None);
    assert_eq!(fallback.map(|(_, b)| b), Some(vec![1]));
}

#[test]
fn a_cover_that_cant_be_read_for_a_moment_stays() {
    let mut cache = ArtCache::default();
    let title = Some("Song".to_owned());
    let start = Instant::now();
    assert!(cache.get(track(&title, &None), true, start, || Some(vec![1])).is_some());
    let later = start + Duration::from_secs(1);
    let art = cache.get(track(&title, &None), true, later, || None);
    assert_eq!(art.map(|(_, b)| b), Some(vec![1]));
}

#[test]
fn the_position_moves_at_the_players_speed() {
    assert_eq!(played_since(4_000, 1.0), 4_000);
    assert_eq!(played_since(4_000, 1.5), 6_000);
    assert_eq!(played_since(4_000, 0.0), 4_000, "a player that never says");
    assert_eq!(played_since(4_000, f64::NAN), 4_000);
    assert_eq!(played_since(-50, 2.0), 0, "a clock that's a moment behind");
}

#[test]
fn paused_for_call_resumes_only_what_we_paused_and_drops_user_resumed() {
    let mut state = PausedForCall::default();
    let t0 = Instant::now();
    state.record_paused("Spotify.exe".into(), t0);
    state.record_paused("vlc.exe".into(), t0);

    // Seen paused after the pause, then playing: the user started it again.
    state.observe("Spotify.exe", false, t0 + Duration::from_millis(100));
    assert!(state.sessions.contains_key("Spotify.exe"));
    state.observe("Spotify.exe", true, t0 + Duration::from_secs(2));
    assert!(!state.sessions.contains_key("Spotify.exe"));

    // When the call ends, only VLC is resumed, and only once.
    let resumed = state.take_to_resume();
    assert_eq!(resumed, HashSet::from(["vlc.exe".to_owned()]));
    assert!(state.take_to_resume().is_empty());
}

#[test]
fn a_player_still_seen_playing_after_its_pause_is_resumed_when_the_call_ends() {
    // #1618: a look at the sessions begun before the pause, or a browser
    // that takes a while to pause, saw it playing well after the pause.
    let mut state = PausedForCall::default();
    let t0 = Instant::now();
    state.record_paused("Chrome".into(), t0);
    state.observe("Chrome", true, t0 - Duration::from_millis(50));
    state.observe("Chrome", true, t0 + Duration::from_secs(1));
    state.observe("Chrome", true, t0 + Duration::from_secs(3));
    assert!(state.sessions.contains_key("Chrome"));
    // A look begun before the pause that saw it paused says nothing either.
    state.observe("Chrome", false, t0 - Duration::from_millis(10));
    state.observe("Chrome", true, t0 + Duration::from_secs(4));
    assert_eq!(state.take_to_resume(), HashSet::from(["Chrome".to_owned()]));
}

#[test]
fn other_players_and_looks_with_nothing_paused_change_nothing() {
    let mut state = PausedForCall::default();
    let t0 = Instant::now();
    state.observe("Spotify.exe", false, t0);
    state.observe("Spotify.exe", true, t0);
    assert!(state.take_to_resume().is_empty());
    state.record_paused("Spotify.exe".into(), t0);
    state.observe("vlc.exe", false, t0);
    state.observe("vlc.exe", true, t0 + Duration::from_secs(1));
    assert_eq!(state.take_to_resume(), HashSet::from(["Spotify.exe".to_owned()]));
}

#[test]
fn session_ids_disambiguate_same_app_and_stay_stable_when_one_closes() {
    let mut tracker = SessionIds::default();
    tracker.sync(&[
        (1u32, "mpc-be64.exe".to_owned()),
        (2u32, "mpc-be64.exe".to_owned()),
        (3u32, "mpc-be64.exe".to_owned()),
    ]);
    assert_eq!(tracker.id_for(&1), Some("mpc-be64.exe"));
    assert_eq!(tracker.id_for(&2), Some("mpc-be64.exe#2"));
    assert_eq!(tracker.id_for(&3), Some("mpc-be64.exe#3"));
    assert_eq!(tracker.session_for("mpc-be64.exe#2"), Some(&2));
    assert_eq!(tracker.aumid_for("mpc-be64.exe#2"), Some("mpc-be64.exe"));

    // Close window 1: windows 2 and 3 keep their assigned IDs.
    tracker.sync(&[(2u32, "mpc-be64.exe".to_owned()), (3u32, "mpc-be64.exe".to_owned())]);
    assert_eq!(tracker.id_for(&1), None);
    assert_eq!(tracker.id_for(&2), Some("mpc-be64.exe#2"));
    assert_eq!(tracker.id_for(&3), Some("mpc-be64.exe#3"));

    // Close window 2: window 3 keeps #3; opening window 4 reuses the base AUMID.
    tracker.sync(&[(3u32, "mpc-be64.exe".to_owned()), (4u32, "mpc-be64.exe".to_owned())]);
    assert_eq!(tracker.id_for(&3), Some("mpc-be64.exe#3"));
    assert_eq!(tracker.id_for(&4), Some("mpc-be64.exe"));

    // Long AUMIDs stay within the 256-byte protocol limit when suffixed.
    let long_aumid = "a".repeat(255);
    tracker.sync(&[(10u32, long_aumid.clone()), (11u32, long_aumid)]);
    assert!(tracker.id_for(&10).unwrap().len() <= MAX_ID_BYTES);
    let suffixed = tracker.id_for(&11).unwrap();
    assert!(suffixed.ends_with("#2"));
    assert!(suffixed.len() <= MAX_ID_BYTES);
}

#[test]
fn strip_instance_suffix_removes_only_numeric_instance_tags() {
    assert_eq!(strip_instance_suffix("mpc-be64.exe#2"), "mpc-be64.exe");
    assert_eq!(strip_instance_suffix("mpc-be64.exe#12"), "mpc-be64.exe");
    assert_eq!(strip_instance_suffix(r"C:\C#\mpc-be64.exe"), r"C:\C#\mpc-be64.exe");
    assert_eq!(strip_instance_suffix(r"C:\C#\mpc-be64.exe#2"), r"C:\C#\mpc-be64.exe");
    assert_eq!(strip_instance_suffix("mpc-be64.exe#1"), "mpc-be64.exe#1");
    assert_eq!(strip_instance_suffix("mpc-be64.exe#02"), "mpc-be64.exe#02");
    assert_eq!(
        strip_instance_suffix("SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify#2"),
        "SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify"
    );
}

#[test]
fn snapshot_sort_puts_playing_before_paused_and_current_first_in_each_group() {
    let make = |id: &str, is_playing: bool| MediaPlayer {
        id: id.into(),
        playing: is_playing,
        ..playing("Song", None, false)
    };
    let mut list = vec![
        (true, make("ytm-rs", false)),
        (false, make("chrome", true)),
        (false, make("vlc", false)),
        (true, make("spotify", true)),
    ];
    sort_snapshot(&mut list);
    let ids: Vec<&str> = list.iter().map(|(_, p)| p.id.as_str()).collect();
    assert_eq!(ids, ["spotify", "chrome", "ytm-rs", "vlc"]);
}

fn said(status: GlobalSystemMediaTransportControlsSessionPlaybackStatus, position: i64) -> Said {
    Said {
        playback: Some(Playback {
            status,
            play: true,
            pause: true,
            toggle: true,
            next: false,
            previous: false,
            seek: true,
            rate: 1.0,
        }),
        timeline: Some(Timeline { start: 0, end: 6_000_000_000, position, updated: 0 }),
    }
}

#[test]
fn a_session_is_read_off_its_own_queue_once_at_most() {
    // #1510: a read while Windows swaps what it reads corrupts the heap.
    use GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status;
    let start = Instant::now();
    let at = |ms: u64| start + Duration::from_millis(ms);

    // It speaks up: never read.
    let mut heard = Heard::new(None, start);
    assert!(!heard.read_due(at(100)), "it may still say something");
    heard.say(said(Status::Playing, 10));
    assert!(!heard.read_due(at(1_000)));
    assert!(!heard.read_due(at(60_000)));

    // A quiet, paused one: read once, and then only its events count.
    let mut heard = Heard::new(None, start);
    assert!(heard.read_due(at(300)));
    heard.read(said(Status::Paused, 20));
    assert!(!heard.read_due(at(60_000)));
    assert_eq!(heard.said(), Some(said(Status::Paused, 20)));
    heard.say(said(Status::Playing, 30));
    assert_eq!(heard.said(), Some(said(Status::Playing, 30)));

    // An event that came while it was read is the newer of the two.
    let mut heard = Heard::new(None, start);
    assert!(heard.read_due(at(300)));
    heard.say(said(Status::Playing, 40));
    heard.read(said(Status::Paused, 5));
    assert_eq!(heard.said(), Some(said(Status::Playing, 40)));
}

/// AIMP and Spotifast don't always say that they paused (#1157).
#[test]
fn a_player_that_says_nothing_after_a_command_counts_as_having_done_it() {
    use GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status;
    let start = Instant::now();
    let mut heard = Heard::new(None, start);
    heard.did(0, false, 0);
    assert_eq!(heard.said(), None, "nothing known about it yet");
    heard.say(said(Status::Playing, 10));

    // Told to pause, and silent about it: the next press plays.
    let times = heard.times();
    heard.did(times, false, 0);
    assert_eq!(heard.said(), Some(said(Status::Paused, 10)));
    assert!(!heard.read_due(start + Duration::from_secs(60)), "nor is it read for that (#1510)");
    heard.did(times, true, 0);
    assert_eq!(heard.said(), Some(said(Status::Playing, 10)));

    // What it says itself counts, before the command is done or after.
    heard.say(said(Status::Playing, 30));
    heard.did(times, false, 0);
    assert_eq!(heard.said(), Some(said(Status::Playing, 30)));
    let times = heard.times();
    heard.did(times, false, 0);
    heard.say(said(Status::Playing, 40));
    assert_eq!(heard.said(), Some(said(Status::Playing, 40)));
}

/// One that offers only Pause while it plays has to offer Play once it counts as paused.
#[test]
fn a_quiet_player_can_be_played_again_from_where_it_stopped() {
    use GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status;
    const SECOND: i64 = 10_000_000;
    let mut heard = Heard::new(None, Instant::now());
    let mut playing = said(Status::Playing, 60 * SECOND);
    playing.playback.as_mut().unwrap().play = false;
    heard.say(playing);

    heard.did(1, false, 30 * SECOND);
    let paused = heard.said().unwrap();
    assert!(paused.playback.unwrap().is_paused() && paused.playback.unwrap().play);
    assert_eq!(paused.timeline.unwrap().position, 90 * SECOND);
    // Told again: it hasn't moved.
    heard.did(1, false, 50 * SECOND);
    assert_eq!(heard.said(), Some(paused));

    heard.did(1, true, 200 * SECOND);
    let again = heard.said().unwrap();
    assert!(again.playback.unwrap().is_playing());
    let timeline = again.timeline.unwrap();
    assert_eq!((timeline.position, timeline.updated), (90 * SECOND, 200 * SECOND), "the pause doesn't count");
}

#[test]
fn a_paused_player_stays_listed_when_windows_makes_its_session_anew() {
    use GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status;
    let start = Instant::now();
    let mut heard = Heard::new(Some(said(Status::Paused, 10)), start);
    assert_eq!(heard.said(), Some(said(Status::Paused, 10)));
    // What the old one said is only for the meantime.
    assert!(heard.read_due(start + QUIET));
    heard.read(said(Status::Playing, 20));
    assert_eq!(heard.said(), Some(said(Status::Playing, 20)));
}

/// #1510 on this PC: a player that updates its timeline as fast as Windows
/// takes it, while its session is watched. The heap corruption this looks for
/// only shows for certain with page heap on (docs/technical/building-and-testing.md).
///
/// With `NECTARLINK_MEDIA_OLD_READ=1` it reads the way 0.1.7 did, from other
/// threads: that run is expected to crash.
#[test]
#[ignore = "plays a silent session to Windows for a minute, and needs a signed-in desktop"]
fn a_player_that_updates_all_the_time_is_watched_safely() {
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use windows::{
        Foundation::TimeSpan,
        Media::{
            Control::TimelinePropertiesChangedEventArgs, MediaPlaybackStatus,
            Playback::MediaPlayer as Player, SystemMediaTransportControlsTimelineProperties,
        },
    };

    let old = std::env::var_os("NECTARLINK_MEDIA_OLD_READ").is_some();
    let secs = std::env::var("NECTARLINK_MEDIA_STRESS_SECS").ok().and_then(|s| s.parse().ok()).unwrap_or(60);
    // SAFETY: COM for this test's thread; the others do the same.
    unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.ok().unwrap();
    let manager = GlobalSystemMediaTransportControlsSessionManager::RequestAsync().unwrap().join().unwrap();
    let player = Player::new().unwrap();
    player.CommandManager().unwrap().SetIsEnabled(false).unwrap();
    let controls = player.SystemMediaTransportControls().unwrap();
    controls.SetIsEnabled(true).unwrap();
    controls.SetIsPlayEnabled(true).unwrap();
    controls.SetIsPauseEnabled(true).unwrap();
    let display = controls.DisplayUpdater().unwrap();
    display.SetType(MediaPlaybackType::Music).unwrap();
    let title = format!("NectarLink stress {}", std::process::id());
    display.MusicProperties().unwrap().SetTitle(&HSTRING::from(&title)).unwrap();
    display.Update().unwrap();
    controls.SetPlaybackStatus(MediaPlaybackStatus::Playing).unwrap();

    let until = Instant::now() + Duration::from_secs(secs);
    let session = loop {
        let ours = manager.GetSessions().unwrap().into_iter().find(|s| {
            answer(|done| s.TryGetMediaPropertiesAsync()?.when(done))
                .and_then(|p| p.Title())
                .is_ok_and(|t| t.to_string_lossy() == title)
        });
        match ours {
            Some(session) => break session,
            None if Instant::now() > until => panic!("Windows doesn't list the test's session"),
            None => std::thread::sleep(Duration::from_millis(100)),
        }
    };

    // What the fix rests on: a session's handlers never run at the same time.
    let (busy, overlaps) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicUsize::new(0)));
    let handler = TypedEventHandler::<
        GlobalSystemMediaTransportControlsSession,
        TimelinePropertiesChangedEventArgs,
    >::new({
        let (busy, overlaps) = (busy.clone(), overlaps.clone());
        move |_, _| {
            if busy.swap(true, Ordering::SeqCst) {
                overlaps.fetch_add(1, Ordering::SeqCst);
            }
            std::thread::sleep(Duration::from_millis(1));
            busy.store(false, Ordering::SeqCst);
            Ok(())
        }
    });
    session.TimelinePropertiesChanged(&handler).unwrap();

    let (changed, changes) = mpsc::channel();
    let watched = Watched::new(session.clone(), "stress".into(), None, &changed).unwrap();
    std::thread::scope(|scope| {
        for _ in 0..4 {
            scope.spawn(|| {
                // SAFETY: as above.
                unsafe {
                    let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
                }
                while Instant::now() < until {
                    if old {
                        let _ = session.GetTimelineProperties().and_then(|t| t.Position());
                        let _ = session.GetPlaybackInfo().and_then(|i| i.Controls());
                    } else {
                        watched.read_if_quiet(Instant::now());
                        let _ = watched.said();
                    }
                }
            });
        }
        let mut position = 0;
        while Instant::now() < until {
            position += 10_000;
            let timeline = SystemMediaTransportControlsTimelineProperties::new().unwrap();
            timeline.SetEndTime(TimeSpan { duration: i64::MAX / 4 }).unwrap();
            timeline.SetMaxSeekTime(TimeSpan { duration: i64::MAX / 4 }).unwrap();
            timeline.SetPosition(TimeSpan { duration: position }).unwrap();
            controls.UpdateTimelineProperties(&timeline).unwrap();
            let status = if position % 20_000 == 0 {
                MediaPlaybackStatus::Playing
            } else {
                MediaPlaybackStatus::Paused
            };
            controls.SetPlaybackStatus(status).unwrap();
            // As fast as it can fill Windows' queue would only grow it.
            std::thread::sleep(Duration::from_millis(1));
        }
    });
    let heard = changes.try_iter().count();
    println!("{heard} events in {secs} s, {} at the same time", overlaps.load(Ordering::SeqCst));
    assert!(heard > 100, "only {heard} events came");
    assert_eq!(overlaps.load(Ordering::SeqCst), 0, "a session's events run one at a time");
    assert!(watched.said().is_some_and(|s| s.playback.is_some() && s.timeline.is_some()));
}
