// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! The song's cover for the Discord status, off by default. Discord takes a
//! public address, not a picture, so the cover has to be found online:
//! MusicBrainz says which release a song is on, from its title and artist,
//! and the Cover Art Archive has that release's cover, which Discord then
//! fetches itself. Neither needs a key or an account, and nothing else is
//! sent to them.
//!
//! MusicBrainz takes one request a second from an address and answers 503
//! beyond that, or when it's busy; then nothing is asked for a while. One
//! thread asks, one song at a time, and only once the status without the
//! cover is out.

use std::{
    collections::VecDeque,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};

use percent_encoding::{NON_ALPHANUMERIC, utf8_percent_encode};
use serde_json::Value;

use super::song::{Credit, Song};

/// The songs whose cover, or lack of one, it remembers. In memory only.
const KEPT: usize = 64;
/// The least time between two lookups.
const SPACING: Duration = Duration::from_millis(1_200);
/// After a refusal or no answer it waits this long, then twice as long each
/// time, up to [`MAX_PAUSE`].
const FIRST_PAUSE: Duration = Duration::from_secs(15);
const MAX_PAUSE: Duration = Duration::from_secs(15 * 60);
/// The largest answer it reads: 25 recordings with their releases are up to
/// a few hundred kilobytes.
const MAX_ANSWER: usize = 2 * 1024 * 1024;
/// The Cover Art Archive's answer is a redirect with a line of text.
const MAX_REDIRECT: usize = 64 * 1024;
/// The releases whose cover it asks for before it gives up.
const TRIES: usize = 2;
/// The longest address Discord takes for a picture.
const URL_MAX: usize = 256;

/// The app's name for the two services, as MusicBrainz asks for it: with a
/// version and where to reach its makers. Everyone's is the same.
const AGENT: &str = concat!("NectarLink/", env!("CARGO_PKG_VERSION"), " ( https://nectarlink.org )");

/// What plays, as the player says it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Track {
    pub song: Option<Song>,
    /// The cover's address from the player itself, when it's one to share.
    pub own_cover: Option<String>,
}

/// Why there's no answer.
#[derive(Debug, Clone, PartialEq, Eq)]
enum NoAnswer {
    /// Refused, busy or unreachable: later, maybe.
    Failed(String),
    /// Nobody wants it anymore.
    Stopped,
}

type Found = Result<Option<String>, NoAnswer>;
/// A status and a body, or why there's none.
type Fetched = Result<(u16, Vec<u8>), String>;

/// What the worker should do about a song's cover.
#[derive(Debug, PartialEq, Eq)]
enum Next {
    Nothing,
    /// Come back then.
    Wait(Duration),
    Ask(Song),
}

/// What's known of covers, without the asking.
#[derive(Default)]
struct Known {
    /// Oldest first; `None` for a song without a cover.
    songs: VecDeque<(Song, Option<String>)>,
    asking: Option<Song>,
    failures: u32,
    not_before: Option<Instant>,
}

impl Known {
    fn cover(&self, song: &Song) -> Option<&Option<String>> {
        self.songs.iter().find(|(s, _)| s == song).map(|(_, cover)| cover)
    }

    fn next(&mut self, song: &Song, now: Instant) -> Next {
        // One at a time: the answer to the last one wakes the worker.
        if self.asking.is_some() || self.cover(song).is_some() {
            return Next::Nothing;
        }
        if let Some(left) =
            self.not_before.and_then(|at| at.checked_duration_since(now)).filter(|d| !d.is_zero())
        {
            return Next::Wait(left);
        }
        self.asking = Some(song.clone());
        Next::Ask(song.clone())
    }

    /// Takes the answer for `song`, kept under that song only: one that
    /// comes after the song changed never shows on the next.
    fn take(&mut self, song: Song, found: Found, now: Instant) {
        // From before the switch was turned off.
        if self.asking.as_ref() != Some(&song) {
            return;
        }
        self.asking = None;
        match found {
            Ok(cover) => {
                self.failures = 0;
                self.not_before = None;
                if self.songs.len() >= KEPT {
                    self.songs.pop_front();
                }
                self.songs.push_back((song, cover));
            }
            Err(NoAnswer::Failed(reason)) => {
                let pause = FIRST_PAUSE.saturating_mul(1 << self.failures.min(10)).min(MAX_PAUSE);
                self.failures += 1;
                self.not_before = Some(now + pause);
                tracing::debug!(reason, pause_secs = pause.as_secs(), "no answer about a cover");
            }
            Err(NoAnswer::Stopped) => {}
        }
    }

    /// Forgets everything but when it may ask again.
    fn clear(&mut self) {
        self.songs.clear();
        self.asking = None;
    }
}

/// The covers, for the status's worker.
#[derive(Default)]
pub struct Covers {
    known: Known,
    thread: Option<Thread>,
    /// Whether anyone waits for an answer; the thread looks before every
    /// request.
    wanted: Arc<AtomicBool>,
}

struct Thread {
    ask: mpsc::Sender<Song>,
    answers: mpsc::Receiver<(Song, Found)>,
}

impl Covers {
    /// The cover to show for `track`, from what's known already.
    pub fn of(&mut self, track: &Track) -> Option<String> {
        self.take_answers();
        track.own_cover.clone().or_else(|| self.known.cover(track.song.as_ref()?)?.clone())
    }

    /// Looks for `track`'s cover when it isn't known. It's asked for by
    /// another thread, which calls `wake` with the answer. Returns when to
    /// come back, if it has to wait first.
    pub fn find(&mut self, track: &Track, wake: fn()) -> Option<Duration> {
        let song = track.song.as_ref().filter(|_| track.own_cover.is_none())?;
        self.wanted.store(true, Ordering::Release);
        match self.known.next(song, Instant::now()) {
            Next::Nothing => None,
            Next::Wait(left) => Some(left),
            Next::Ask(song) => {
                let asked = self.thread(wake).is_some_and(|t| t.ask.send(song).is_ok());
                if !asked {
                    self.known.asking = None;
                    self.thread = None;
                }
                None
            }
        }
    }

    /// Nothing shows now: a lookup that's under way asks no further.
    pub fn stop(&mut self) {
        self.wanted.store(false, Ordering::Release);
    }

    /// The switch is off: nothing is asked or remembered.
    pub fn clear(&mut self) {
        self.stop();
        self.known.clear();
        // Its thread ends once it finds nobody to ask it anything.
        self.thread = None;
    }

    fn take_answers(&mut self) {
        if let Some(thread) = &self.thread {
            while let Ok((song, found)) = thread.answers.try_recv() {
                self.known.take(song, found, Instant::now());
            }
        }
    }

    fn thread(&mut self, wake: fn()) -> Option<&Thread> {
        if self.thread.is_none() {
            let (ask, asked) = mpsc::channel::<Song>();
            let (answer, answers) = mpsc::channel();
            let wanted = Arc::clone(&self.wanted);
            let spawned = std::thread::Builder::new().name("discord-cover".into()).spawn(move || {
                for song in asked {
                    let started = Instant::now();
                    let found = look_up(&song, &fetch, &|| wanted.load(Ordering::Acquire));
                    // The next one waits its turn, however fast this one was.
                    if answer.send((song, found)).is_err() {
                        return;
                    }
                    wake();
                    std::thread::sleep(SPACING.saturating_sub(started.elapsed()));
                }
            });
            match spawned {
                Ok(_) => self.thread = Some(Thread { ask, answers }),
                Err(e) => tracing::warn!(error = %e, "no thread to look for covers"),
            }
        }
        self.thread.as_ref()
    }
}

fn fetch(url: &str, limit: usize) -> Fetched {
    crate::platform::http::get_quick(url, AGENT, limit)
}

/// Asks MusicBrainz for `song`'s releases and the Cover Art Archive whether
/// one has a cover. `wanted` is asked before each request.
fn look_up(song: &Song, fetch: &dyn Fn(&str, usize) -> Fetched, wanted: &dyn Fn() -> bool) -> Found {
    let ask = |url: &str, limit: usize| {
        if !wanted() {
            return Err(NoAnswer::Stopped);
        }
        fetch(url, limit).map_err(NoAnswer::Failed)
    };
    let answer: Value = match ask(&search_url(song), MAX_ANSWER)? {
        (200, body) => serde_json::from_slice(&body)
            .map_err(|_| NoAnswer::Failed("not the catalogue's answer".into()))?,
        // A search it can't make sense of: another try wouldn't help.
        (400 | 404, _) => return Ok(None),
        (status, _) => return Err(NoAnswer::Failed(format!("HTTP {status}"))),
    };
    for id in releases(song, &answer).into_iter().take(TRIES) {
        let url = format!("https://coverartarchive.org/release-group/{id}/front-500");
        match ask(&url, MAX_REDIRECT)?.0 {
            // It sends whoever asks on to the picture. Discord follows.
            200 | 301 | 302 | 303 | 307 | 308 => return Ok(Some(url)),
            404 => {}
            status => return Err(NoAnswer::Failed(format!("HTTP {status}"))),
        }
    }
    Ok(None)
}

/// MusicBrainz's search for `song`: its title and artists, and no more.
fn search_url(song: &Song) -> String {
    let quoted = |text: &str| format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\""));
    let mut query = format!("recording:{}", quoted(&song.title));
    // Several names in one line aren't written the same everywhere.
    for artist in song.artists().iter().take(3) {
        query.push_str(&format!(" AND artist:{}", quoted(artist)));
    }
    query.push_str(" AND status:official");
    if !song.says("live") {
        // Some songs have hundreds of live recordings with the same title.
        query.push_str(" AND NOT comment:live");
    }
    format!(
        "https://musicbrainz.org/ws/2/recording?fmt=json&limit=25&query={}",
        utf8_percent_encode(&query, NON_ALPHANUMERIC)
    )
}

/// The IDs of the release groups whose cover is `song`'s, best first: the
/// album the player names, the song's own single, then the artist's albums
/// and EPs, the oldest first.
fn releases(song: &Song, answer: &Value) -> Vec<String> {
    let mut found: Vec<(u8, String, String)> = Vec::new();
    for recording in list(answer, "recordings") {
        let credits = credits(recording);
        if !song.has_title(text(recording, "title"))
            || !song.is_by(&credits)
            || song.is_other_version(text(recording, "disambiguation"))
        {
            continue;
        }
        let artists = artist_ids(recording);
        for release in list(recording, "releases") {
            // A hits collection's cover isn't the song's.
            let own = artist_ids(release).first().is_some_and(|id| artists.contains(id));
            let group = &release["release-group"];
            let id = text(group, "id");
            if text(release, "status") != "Official" || !own || !is_id(id) {
                continue;
            }
            let from_album = song.is_from(text(group, "title")) || song.is_from(text(release, "title"));
            let fits = list(group, "secondary-types").iter().all(|kind| match kind.as_str() {
                Some("Soundtrack" | "Mixtape/Street") => true,
                Some("Live") => song.says("live"),
                Some("Remix") => song.says("remix"),
                Some("Compilation") => from_album,
                _ => false,
            });
            let rank = match text(group, "primary-type") {
                "Album" | "EP" | "Single" if from_album => 0,
                "Single" if song.has_title(text(group, "title")) => 1,
                "Album" => 2,
                "EP" => 3,
                "Single" => 4,
                _ => continue,
            };
            if fits {
                let date = Some(text(release, "date")).filter(|d| !d.is_empty()).unwrap_or("9999");
                found.push((rank, date.to_owned(), id.to_owned()));
            }
        }
    }
    found.sort();
    let mut ids: Vec<String> = Vec::new();
    for (_, _, id) in found {
        if !ids.contains(&id) {
            ids.push(id);
        }
    }
    ids
}

fn text<'a>(value: &'a Value, key: &str) -> &'a str {
    value.get(key).and_then(Value::as_str).unwrap_or_default()
}

fn list<'a>(value: &'a Value, key: &str) -> &'a [Value] {
    value.get(key).and_then(Value::as_array).map_or(&[], Vec::as_slice)
}

/// Who a recording is credited to.
fn credits(recording: &Value) -> Vec<Credit> {
    list(recording, "artist-credit")
        .iter()
        .map(|credit| {
            let artist = &credit["artist"];
            let aliases = list(artist, "aliases")
                .iter()
                // Search hints are how people misspell it.
                .filter(|alias| text(alias, "type") != "Search hint")
                .map(|alias| text(alias, "name"));
            let names = [text(credit, "name"), text(artist, "name")].into_iter().chain(aliases);
            Credit { names: names.map(str::to_owned).collect(), join: text(credit, "joinphrase").to_owned() }
        })
        .collect()
}

fn artist_ids(credited: &Value) -> Vec<&str> {
    list(credited, "artist-credit")
        .iter()
        .map(|credit| text(&credit["artist"], "id"))
        .filter(|id| !id.is_empty())
        .collect()
}

/// Whether `id` is a MusicBrainz ID (a UUID), safe to put in an address.
fn is_id(id: &str) -> bool {
    id.len() == 36 && id.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-')
}

/// Where players' public covers live. A cover from anywhere else, like the
/// user's own music server, would tell others where that is.
const COVER_HOSTS: &[&str] = &[
    // Spotify
    "i.scdn.co",
    "image-cdn-ak.spotifycdn.com",
    "image-cdn-fa.spotifycdn.com",
    // Apple Music (is1-ssl.mzstatic.com and others)
    ".mzstatic.com",
    // YouTube and YouTube Music
    "i.ytimg.com",
    "lh3.googleusercontent.com",
    "yt3.googleusercontent.com",
    // Deezer
    "cdn-images.dzcdn.net",
    "e-cdns-images.dzcdn.net",
    // TIDAL, SoundCloud, Bandcamp, Qobuz
    "resources.tidal.com",
    "i1.sndcdn.com",
    "f4.bcbits.com",
    "static.qobuz.com",
    "coverartarchive.org",
];

/// `url` when it's a public cover other people may see: `https`, on one of
/// [`COVER_HOSTS`], and without anything that could be a sign-in, a
/// signature or a token.
pub fn shareable(url: &str) -> Option<String> {
    let url = url.trim();
    if url.len() > URL_MAX || !url.bytes().all(|b| b.is_ascii_graphic()) || url.contains(['\\', '?', '#']) {
        return None;
    }
    let rest = url.get(..8).filter(|s| s.eq_ignore_ascii_case("https://")).map(|_| &url[8..])?;
    let (host, path) = rest.split_once('/')?;
    // A port or a sign-in makes it no host of ours either.
    let host = host.to_ascii_lowercase();
    let public = COVER_HOSTS.iter().any(|known| match known.strip_prefix('.') {
        Some(domain) => host.strip_suffix(domain).is_some_and(|sub| sub.len() > 1 && sub.ends_with('.')),
        None => host == *known,
    });
    let path = path.to_ascii_lowercase();
    let secret = ["token", "signature", "expires", "sig=", "key=", "auth"].iter().any(|s| path.contains(s));
    (public && !path.is_empty() && !secret).then(|| format!("https://{host}/{}", &rest[host.len() + 1..]))
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use serde_json::json;

    use super::*;

    const ALBUM: &str = "88ccbeeb-db49-4437-999f-10f03cef937a";
    const SINGLE: &str = "11111111-1111-4111-8111-111111111111";
    const HITS: &str = "22222222-2222-4222-8222-222222222222";

    fn song(title: &str, artist: &str) -> Song {
        Song::of(title, Some(artist), None).expect("a song")
    }

    fn track(title: &str) -> Track {
        Track { song: Some(song(title, "Adele")), own_cover: None }
    }

    fn artist(name: &str) -> Value {
        json!({ "name": name, "artist": { "id": format!("id of {name}"), "name": name } })
    }

    fn release(group: &str, title: &str, kind: &str, more: &[&str], date: &str, by: &str) -> Value {
        json!({
            "title": title, "status": "Official", "date": date, "artist-credit": [artist(by)],
            "release-group": { "id": group, "title": title, "primary-type": kind, "secondary-types": more },
        })
    }

    fn recording(title: &str, by: &str, note: &str, releases: Vec<Value>) -> Value {
        json!({
            "title": title, "disambiguation": note, "artist-credit": [artist(by)], "releases": releases,
        })
    }

    fn answer(recordings: Vec<Value>) -> Value {
        json!({ "recordings": recordings })
    }

    fn hello() -> Value {
        answer(vec![recording(
            "Hello",
            "Adele",
            "",
            vec![release(ALBUM, "25", "Album", &[], "2015", "Adele")],
        )])
    }

    #[test]
    fn the_search_has_the_title_and_the_artists_only() {
        let song = Song::of("Say \"Hi\"", Some("A, B"), Some("Secret Album")).unwrap();
        let url = search_url(&song);
        let query = url.split_once("query=").unwrap().1;
        let query = percent_encoding::percent_decode_str(query).decode_utf8().unwrap();
        assert_eq!(
            query,
            r#"recording:"Say \"Hi\"" AND artist:"A" AND artist:"B" AND status:official AND NOT comment:live"#
        );
        assert!(url.starts_with("https://musicbrainz.org/ws/2/recording?fmt=json&limit=25&query="));
        assert!(!url.contains("Secret"));
        assert!(!search_url(&self::song("Hello (Live)", "A")).contains("NOT"));
        assert!(search_url(&self::song("モニタリング", "DECO*27")).is_ascii());
        assert!(AGENT.starts_with("NectarLink/"));
    }

    #[test]
    fn the_songs_own_single_goes_before_its_album_and_hits_collections_never_do() {
        let song = song("Hello", "Adele");
        let found = answer(vec![recording(
            "Hello",
            "Adele",
            "",
            vec![
                release(HITS, "Hits 2015", "Album", &["Compilation"], "2015", "Various Artists"),
                release(HITS, "Best of Adele", "Album", &["Compilation"], "2015", "Adele"),
                release(ALBUM, "25", "Album", &[], "2015-11-20", "Adele"),
                release(ALBUM, "25", "Album", &[], "2016", "Adele"),
                release(SINGLE, "Hello", "Single", &[], "2015-10-23", "Adele"),
            ],
        )]);
        assert_eq!(releases(&song, &found), [SINGLE, ALBUM]);
        // The album the player says it's from comes first, whatever it is.
        let from = |album: &str| Song::of("Hello", Some("Adele"), Some(album)).unwrap();
        assert_eq!(releases(&from("25"), &found), [ALBUM, SINGLE]);
        assert_eq!(releases(&from("Best of Adele"), &found), [HITS, SINGLE, ALBUM]);
    }

    #[test]
    fn other_versions_artists_and_titles_have_no_cover_here() {
        let wanted = song("Hello", "Adele");
        let on = |more: &[&str]| vec![release(ALBUM, "25", "Album", more, "2015", "Adele")];
        let none = |r: Value| assert!(releases(&wanted, &answer(vec![r.clone()])).is_empty(), "{r}");
        none(recording("Hello", "Adele", "live, 2016-03-01: London", on(&[])));
        none(recording("Hello", "Adele", "karaoke version", on(&[])));
        none(recording("Hello", "Adele", "", on(&["Live"])));
        none(recording("Hello", "Adele", "", on(&["Remix"])));
        none(recording("Hello", "Adele", "", on(&["DJ-mix"])));
        none(recording("Hello (live)", "Adele", "", on(&[])));
        none(recording("Hello Again", "Adele", "", on(&[])));
        none(recording("Hello", "Lionel Richie", "", on(&[])));
        // A release that isn't out officially, of no kind, or with a bad ID.
        let mut odd = release(ALBUM, "25", "Album", &[], "2015", "Adele");
        odd["status"] = json!("Bootleg");
        none(recording("Hello", "Adele", "", vec![odd]));
        none(recording("Hello", "Adele", "", vec![release(ALBUM, "25", "Broadcast", &[], "2015", "Adele")]));
        none(recording("Hello", "Adele", "", vec![release("../x", "25", "Album", &[], "2015", "Adele")]));

        let live = answer(vec![recording("Hello (live)", "Adele", "live, 2016", on(&["Live"]))]);
        assert_eq!(releases(&song("Hello (Live)", "Adele"), &live), [ALBUM]);
        for odd in [json!(null), json!([]), json!({ "recordings": "x" }), json!({ "recordings": [1, null] })]
        {
            assert!(releases(&wanted, &odd).is_empty());
        }
    }

    #[test]
    fn a_release_by_one_of_the_songs_artists_counts() {
        let mut both = recording(
            "Sunflower",
            "Post Malone",
            "",
            vec![release(ALBUM, "Hollywood's Bleeding", "Album", &[], "2019", "Post Malone")],
        );
        both["artist-credit"][0]["joinphrase"] = json!(" & ");
        both["artist-credit"].as_array_mut().unwrap().push(artist("Swae Lee"));
        let found = answer(vec![both]);
        assert_eq!(releases(&song("Sunflower", "Post Malone, Swae Lee"), &found), [ALBUM]);
        assert_eq!(releases(&song("Sunflower", "Post Malone"), &found), [ALBUM]);
        assert!(releases(&song("Sunflower", "Swae Lee"), &found).is_empty());
    }

    #[test]
    fn an_artists_other_names_count_but_not_misspellings() {
        let mut lemon = recording(
            "Lemon",
            "米津玄師",
            "",
            vec![release(ALBUM, "Lemon", "Single", &[], "2018", "米津玄師")],
        );
        lemon["artist-credit"][0]["artist"]["aliases"] = json!([
            { "name": "Kenshi Yonezu", "type": "Artist name" },
            { "name": "Yonezu Kensi", "type": "Search hint" },
        ]);
        let found = answer(vec![lemon]);
        assert_eq!(releases(&song("Lemon", "Kenshi Yonezu"), &found), [ALBUM]);
        assert!(releases(&song("Lemon", "Yonezu Kensi"), &found).is_empty());
    }

    /// Runs a lookup against `replies`, in order, and returns what it asked.
    fn looked_up(replies: Vec<Fetched>, wanted: usize) -> (Found, Vec<String>) {
        let replies = RefCell::new(VecDeque::from(replies));
        let asked = RefCell::new(Vec::new());
        let fetch = |url: &str, _: usize| {
            asked.borrow_mut().push(url.to_owned());
            replies.borrow_mut().pop_front().expect("no more requests than replies")
        };
        let found = look_up(&song("Hello", "Adele"), &fetch, &|| asked.borrow().len() < wanted);
        (found, asked.into_inner())
    }

    #[test]
    fn a_lookup_asks_for_the_release_and_then_whether_it_has_a_cover() {
        let body = || Ok((200, hello().to_string().into_bytes()));
        let cover = format!("https://coverartarchive.org/release-group/{ALBUM}/front-500");
        let (found, asked) = looked_up(vec![body(), Ok((307, Vec::new()))], 9);
        assert_eq!(found, Ok(Some(cover.clone())));
        assert_eq!(asked[1..], [cover.as_str()]);
        assert!(shareable(&cover).is_some());
        // No cover there, or no such song.
        assert_eq!(looked_up(vec![body(), Ok((404, Vec::new()))], 9).0, Ok(None));
        let nothing = answer(Vec::new()).to_string().into_bytes();
        assert_eq!(looked_up(vec![Ok((200, nothing))], 9).0, Ok(None));
        assert_eq!(looked_up(vec![Ok((400, Vec::new()))], 9).0, Ok(None));
    }

    #[test]
    fn a_refusal_or_a_strange_answer_is_a_failure_and_a_lookup_stops_when_unwanted() {
        for reply in
            [Ok((503, Vec::new())), Ok((429, Vec::new())), Ok((200, b"<html>".to_vec())), Err("x".into())]
        {
            assert!(matches!(looked_up(vec![reply], 9).0, Err(NoAnswer::Failed(_))));
        }
        let body = Ok((200, hello().to_string().into_bytes()));
        let (found, asked) = looked_up(vec![body], 1);
        assert_eq!((found, asked.len()), (Err(NoAnswer::Stopped), 1), "turned off after the first request");
        assert_eq!(looked_up(Vec::new(), 0), (Err(NoAnswer::Stopped), Vec::new()));
    }

    #[test]
    fn each_song_is_asked_for_once_and_misses_are_remembered() {
        let (mut known, now) = (Known::default(), Instant::now());
        let (one, two) = (song("One", "A"), song("Two", "A"));
        assert_eq!(known.next(&one, now), Next::Ask(one.clone()));
        assert_eq!(known.next(&one, now), Next::Nothing, "already asking");
        assert_eq!(known.next(&two, now), Next::Nothing, "one at a time");
        known.take(one.clone(), Ok(None), now);
        assert_eq!(known.next(&one, now), Next::Nothing);
        assert_eq!(known.cover(&one), Some(&None));
        assert_eq!(known.next(&two, now), Next::Ask(two));
        for n in 0..KEPT * 2 {
            let song = song(&format!("Song {n}"), "A");
            known.asking = Some(song.clone());
            known.take(song, Ok(None), now);
        }
        assert_eq!(known.songs.len(), KEPT);
        assert_eq!(known.cover(&one), None, "the oldest went");
    }

    #[test]
    fn a_late_answer_stays_with_its_own_song() {
        let (mut known, now) = (Known::default(), Instant::now());
        let (one, two) = (song("One", "A"), song("Two", "A"));
        known.next(&one, now);
        // The song changed, then the answer came.
        known.take(one.clone(), Ok(Some("https://one".into())), now);
        assert_eq!(known.cover(&two), None);
        assert_eq!(known.cover(&one), Some(&Some("https://one".into())));
        // Turned off meanwhile: dropped.
        known.next(&two, now);
        known.clear();
        known.take(two.clone(), Ok(Some("https://two".into())), now);
        assert_eq!((known.cover(&one), known.cover(&two)), (None, None));
    }

    #[test]
    fn refusals_make_it_wait_longer_each_time() {
        let (mut known, start) = (Known::default(), Instant::now());
        let one = song("One", "A");
        let refused = || Err(NoAnswer::Failed("HTTP 503".into()));
        let mut now = start;
        for secs in [15, 30, 60, 120, 240, 480, 900, 900] {
            assert_eq!(known.next(&one, now), Next::Ask(one.clone()));
            known.take(one.clone(), refused(), now);
            assert_eq!(known.next(&song("Two", "A"), now), Next::Wait(Duration::from_secs(secs)));
            now += Duration::from_secs(secs);
        }
        // Turning it off and on doesn't get around the wait.
        known.next(&one, now);
        known.take(one.clone(), refused(), now);
        known.clear();
        assert!(matches!(known.next(&one, now), Next::Wait(_)));
        now += MAX_PAUSE;
        known.next(&one, now);
        known.take(one.clone(), Ok(None), now);
        assert_eq!(known.next(&song("Two", "A"), now), Next::Ask(song("Two", "A")));
        assert_eq!(known.failures, 0);
        // Stopped isn't a refusal.
        known.take(song("Two", "A"), Err(NoAnswer::Stopped), now);
        assert_eq!(known.next(&song("Two", "A"), now), Next::Ask(song("Two", "A")));
    }

    #[test]
    fn a_players_own_cover_is_used_without_asking_anyone() {
        fn nobody() {}
        let mut covers = Covers::default();
        let own = Track { own_cover: Some("https://i.scdn.co/image/ab67".into()), ..track("Hello") };
        assert_eq!(covers.of(&own).as_deref(), Some("https://i.scdn.co/image/ab67"));
        assert_eq!(covers.find(&own, nobody), None);
        assert_eq!(covers.find(&Track { song: None, own_cover: None }, nobody), None);
        assert!(covers.thread.is_none() && covers.known.asking.is_none());
        assert_eq!(covers.of(&track("Hello")), None);
    }

    #[test]
    fn only_public_covers_are_shared() {
        for good in [
            "https://i.scdn.co/image/ab67616d0000b273e2e352d89826aef6dbd5ff8f",
            "https://is1-ssl.mzstatic.com/image/thumb/Music/v4/cover.jpg/600x600bb.jpg",
            "https://lh3.googleusercontent.com/abc-DEF_1=w544-h544-l90-rj",
            "https://i.ytimg.com/vi/abc/hqdefault.jpg",
        ] {
            assert_eq!(shareable(good).as_deref(), Some(good));
        }
        assert_eq!(
            shareable(" HTTPS://I.scdn.co/image/AbC ").as_deref(),
            Some("https://i.scdn.co/image/AbC"),
            "the path keeps its case"
        );
        for bad in [
            "",
            "https://",
            "https://i.scdn.co",
            "https://i.scdn.co/",
            "file:///home/me/.cache/cover.jpg",
            "data:image/png;base64,AAAA",
            "http://i.scdn.co/image/ab67",
            "https://localhost/cover.jpg",
            "https://127.0.0.1/cover.jpg",
            "https://192.168.1.20/cover.jpg",
            "https://[::1]/cover.jpg",
            "https://music.example.org/Items/1/Images/Primary",
            "https://nas.local/cover.jpg",
            "https://i.scdn.co:8443/image/ab67",
            "https://me:secret@i.scdn.co/image/ab67",
            "https://i.scdn.co@evil.example/image/ab67",
            "https://i.scdn.co.evil.example/image/ab67",
            "https://evilmzstatic.com/cover.jpg",
            "https://.mzstatic.com/cover.jpg",
            "https://i.ytimg.com/vi/abc/hqdefault.jpg?sqp=abc&rs=def",
            "https://i.scdn.co/image/ab67#me",
            "https://i.scdn.co/image/token/abc",
            "https://i.scdn.co\\image",
            "https://i.scdn.co/ima ge",
        ] {
            assert_eq!(shareable(bad), None, "{bad}");
        }
        assert_eq!(shareable(&format!("https://i.scdn.co/{}", "a".repeat(URL_MAX))), None);
    }
}
