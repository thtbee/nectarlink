// SPDX-License-Identifier: GPL-3.0-or-later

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

fn playing<'a>(title: &'a Option<String>, album: &'a Option<String>) -> Playing<'a> {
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
        let art = cache.get(playing(&title, &album), true, at(ms), || {
            reads += 1;
            Some(vec![player_has])
        });
        assert_eq!(art.map(|(_, b)| b), Some(vec![expected]), "at {ms} ms");
    }
    assert_eq!(reads, 3, "final once it settled");
    assert!(cache.get(playing(&Some("Other".into()), &None), false, at(0), || None).is_none());
    // Another track of the album without a cover gets the settled one.
    let fallback = cache.get(playing(&Some("Track 2".into()), &album), false, at(9000), || None);
    assert_eq!(fallback.map(|(_, b)| b), Some(vec![1]));
}

#[test]
fn a_cover_that_cant_be_read_for_a_moment_stays() {
    let mut cache = ArtCache::default();
    let title = Some("Song".to_owned());
    let start = Instant::now();
    assert!(cache.get(playing(&title, &None), true, start, || Some(vec![1])).is_some());
    let later = start + Duration::from_secs(1);
    let art = cache.get(playing(&title, &None), true, later, || None);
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
