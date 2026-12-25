// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Telling whether a catalogue's song is the one that plays. A wrong cover is
//! worse than none, so the title and the artist must both be the same once
//! what players add to them is gone: "DECO*27 - モニタリング feat. 初音ミク" by
//! "DECO*27" is "モニタリング", and "Hello (Official Video)" is "Hello", but
//! "Hello (Live)" stays a song of its own.

use unicode_normalization::UnicodeNormalization;

/// Longer than any song's title or artist: nothing to look up.
const TEXT_MAX: usize = 200;

/// Words that say what kind of upload it is, not which song.
const UPLOAD_WORDS: &[&str] = &[
    "official",
    "video",
    "music",
    "audio",
    "lyric",
    "lyrics",
    "visualizer",
    "visualiser",
    "mv",
    "clip",
    "videoclip",
    "hd",
    "hq",
    "4k",
    "uhd",
    "explicit",
    "remaster",
    "remastered",
    "oficial",
    "officiel",
    "offizielles",
    "vídeo",
    "vidéo",
    "clipe",
    "公式",
    "公式ミュージックビデオ",
    "ミュージックビデオ",
    "オフィシャルビデオ",
    "オフィシャルミュージックビデオ",
    "歌詞",
    "歌詞付き",
    "공식",
    "뮤직비디오",
    "가사",
];
/// Words that may stand beside those.
const FILLER_WORDS: &[&str] = &["with", "and", "the", "in", "full", "version", "ver"];

/// How uploads end when it isn't in brackets.
const UPLOAD_ENDINGS: &[&[&str]] = &[
    &["official", "music", "video"],
    &["official", "lyric", "video"],
    &["official", "video"],
    &["official", "audio"],
    &["official", "visualizer"],
    &["official", "mv"],
    &["official", "m/v"],
    &["music", "video"],
    &["lyric", "video"],
    &["lyrics", "video"],
    &["mv"],
    &["m/v"],
];

/// Words that make it another recording of the song. The catalogue says them
/// in a note beside the title.
const OTHER_VERSIONS: &[&str] = &[
    "live",
    "remix",
    "karaoke",
    "instrumental",
    "demo",
    "acoustic",
    "cover",
    "cappella",
    "acapella",
    "rehearsal",
    "parody",
    "mashup",
    "medley",
    "nightcore",
    "slowed",
    "sped",
];

/// What stands between an artist and a title, or between two artists.
const BETWEEN: &[&str] = &[" - ", " – ", " — ", " ‐ ", " / ", " | ", "/"];

/// The song that plays, as it's looked up.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Song {
    pub title: String,
    pub artist: String,
    /// Only to choose between the catalogue's releases; never sent.
    pub album: Option<String>,
}

impl Song {
    /// The song in what a player says. `None` when it can't be one: no
    /// artist, or no letters.
    pub fn of(title: &str, artist: Option<&str>, album: Option<&str>) -> Option<Song> {
        let artist = clean_artist(artist?);
        let title: String = title.nfkc().collect();
        if title.chars().count() > TEXT_MAX || artist.chars().count() > TEXT_MAX {
            return None;
        }
        let title = without_artist(&plain_title(&title), &artist);
        let title = plain_title(&title);
        if key(&title).is_empty() || key(&artist).is_empty() {
            return None;
        }
        let album = album.map(str::trim).filter(|a| !a.is_empty()).map(str::to_owned);
        Some(Song { title, artist, album })
    }

    /// Whether the catalogue's `title` is this song's.
    pub fn has_title(&self, title: &str) -> bool {
        let title: String = title.nfkc().collect();
        key(&plain_title(&title)) == key(&self.title)
    }

    /// Whether `album` is the one the player says it's from.
    pub fn is_from(&self, album: &str) -> bool {
        self.album.as_deref().is_some_and(|own| {
            let own = key(own);
            !own.is_empty() && own == key(album)
        })
    }

    /// Whether the title has this word.
    pub fn says(&self, word: &str) -> bool {
        words(&self.title).iter().any(|w| w == word)
    }

    /// Whether the catalogue's note on a recording ("live, 2009-08-02",
    /// "karaoke version") makes it another version than this one.
    pub fn is_other_version(&self, note: &str) -> bool {
        words(note).iter().any(|w| OTHER_VERSIONS.contains(&w.as_str()) && !self.says(w))
    }

    /// The artists, when the player names several in one line.
    pub fn artists(&self) -> Vec<String> {
        artists_in(&self.artist)
    }

    /// Whether the catalogue credits this song's artist: the same line, or
    /// everyone the player names, the first credited one among them.
    pub fn is_by(&self, credits: &[Credit]) -> bool {
        let Some(first) = credits.first() else { return false };
        let own = artist_key(&self.artist);
        if first.is(&own) || artist_key(&credit_line(credits)) == own {
            return true;
        }
        let artists: Vec<String> = self.artists().iter().map(|a| artist_key(a)).collect();
        !artists.is_empty()
            && artists.iter().any(|a| first.is(a))
            && artists.iter().all(|a| credits.iter().any(|c| c.is(a)))
    }
}

/// One credited artist.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Credit {
    /// As credited here, then the names the catalogue knows them by.
    pub names: Vec<String>,
    /// What stands before the next one: " & ", " feat. ".
    pub join: String,
}

impl Credit {
    fn is(&self, own: &str) -> bool {
        !own.is_empty() && self.names.iter().any(|n| artist_key(n) == own)
    }
}

/// The credit as one line, without the featured ones.
fn credit_line(credits: &[Credit]) -> String {
    let mut line = String::new();
    for credit in credits {
        line.push_str(credit.names.first().map_or("", String::as_str));
        if starts_featuring(credit.join.trim_start()) {
            break;
        }
        line.push_str(&credit.join);
    }
    line
}

/// `text` to compare: no case, width, accents, spaces or punctuation.
/// Accents only go from Latin letters: が isn't か.
fn key(text: &str) -> String {
    let mut plain = String::new();
    let mut latin = false;
    for c in text.nfkd() {
        if ('\u{300}'..='\u{36f}').contains(&c) {
            if !latin {
                plain.push(c);
            }
            continue;
        }
        latin = c.is_ascii_alphabetic();
        plain.push(c);
    }
    let mut key = String::new();
    for c in plain.nfkc().flat_map(char::to_lowercase) {
        match c {
            '&' => key.push_str("and"),
            // Titles that differ only in these are different songs.
            '+' | '#' | '$' | '%' | '=' | '÷' | '×' => key.push(c),
            c if c.is_alphanumeric() => key.push(c),
            _ => {}
        }
    }
    key
}

/// An artist's [`key`], the same with and without "The".
fn artist_key(artist: &str) -> String {
    let artist = artist.trim();
    let rest = artist.get(..4).filter(|the| the.eq_ignore_ascii_case("the ")).map(|_| &artist[4..]);
    match rest.map(key) {
        Some(key) if !key.is_empty() => key,
        _ => key(artist),
    }
}

/// The words of `text`, in lower case.
fn words(text: &str) -> Vec<String> {
    text.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_owned)
        .collect()
}

/// The artist without what a video site adds to a channel's name.
fn clean_artist(artist: &str) -> String {
    let artist: String = artist.nfkc().collect();
    let mut artist = cut_featured(artist.trim());
    for ending in [" - topic", " official", "vevo"] {
        // Lower case can change a text's length outside ASCII: compare ends.
        let at = artist.len().saturating_sub(ending.len());
        if let Some(end) = artist.get(at..)
            && end.eq_ignore_ascii_case(ending)
            && !key(&artist[..at]).is_empty()
        {
            artist = artist[..at].trim_end().to_owned();
        }
    }
    artist
}

/// The artists in a line like "Post Malone, Swae Lee" or "A x B".
fn artists_in(line: &str) -> Vec<String> {
    let mut artists = vec![line.to_owned()];
    for between in [",", ";", "、", "&", " / ", " x ", " X ", " × ", " and ", " with "] {
        artists = artists.iter().flat_map(|a| a.split(between)).map(str::to_owned).collect();
    }
    artists.into_iter().map(|a| a.trim().to_owned()).filter(|a| !key(a).is_empty()).collect()
}

/// `title` without the notes of an upload and the featured artists.
fn plain_title(title: &str) -> String {
    let title = cut_upload_words(&without_notes(title));
    cut_upload_words(&cut_featured(&title))
}

/// Whether `note` only says what kind of upload it is: "Official Video",
/// "Remastered 2011".
fn is_upload_note(note: &str) -> bool {
    let note = note.to_lowercase().replace("m/v", "mv");
    let words: Vec<&str> =
        note.split(|c: char| !c.is_alphanumeric() && c != '\'').filter(|w| !w.is_empty()).collect();
    let is_year = |w: &str| w.len() == 4 && w.bytes().all(|b| b.is_ascii_digit());
    words.iter().any(|w| UPLOAD_WORDS.contains(w))
        && words.iter().all(|w| UPLOAD_WORDS.contains(w) || FILLER_WORDS.contains(w) || is_year(w))
}

/// Whether `text` starts with "feat." and the like.
fn starts_featuring(text: &str) -> bool {
    let start: String = text.chars().take(10).flat_map(char::to_lowercase).collect();
    ["feat.", "feat ", "ft.", "ft ", "featuring "].iter().any(|f| start.starts_with(f))
}

/// Whether a bracket's text names guests or producers, not a version.
fn is_people_note(note: &str) -> bool {
    let note = note.trim_start();
    let start: String = note.chars().take(8).flat_map(char::to_lowercase).collect();
    starts_featuring(note) || ["with ", "prod.", "prod "].iter().any(|p| start.starts_with(p))
}

fn closing(open: char) -> Option<char> {
    match open {
        '(' => Some(')'),
        '[' => Some(']'),
        '【' => Some('】'),
        _ => None,
    }
}

/// `title` without the brackets that aren't part of the song's name. Any
/// other bracket stays: "(Live)", "(Taylor's Version)".
fn without_notes(title: &str) -> String {
    let chars: Vec<char> = title.chars().collect();
    let mut out = String::new();
    let mut at = 0;
    while at < chars.len() {
        let end = closing(chars[at]).and_then(|close| {
            let mut depth = 0usize;
            chars[at..].iter().position(|&c| {
                if c == chars[at] {
                    depth += 1;
                } else if c == close {
                    depth -= 1;
                }
                depth == 0
            })
        });
        if let Some(end) = end {
            let note: String = chars[at + 1..at + end].iter().collect();
            if is_upload_note(&note) || is_people_note(&note) {
                out.push(' ');
                at += end + 1;
                continue;
            }
        }
        out.push(chars[at]);
        at += 1;
    }
    if key(&out).is_empty() { title.trim().to_owned() } else { out.trim().to_owned() }
}

/// `text` up to its "feat.", when something stands before it. What follows
/// the guests after a dash stays: "A feat. B - Song".
fn cut_featured(text: &str) -> String {
    let starts =
        text.char_indices().map(|(at, _)| at).filter(|&at| text[..at].ends_with(char::is_whitespace));
    for at in starts {
        let before = text[..at].trim_end();
        if !starts_featuring(&text[at..]) || key(before).is_empty() {
            continue;
        }
        let rest = &text[at..];
        let after = rest.find(" - ").map_or("", |dash| &rest[dash..]);
        return format!("{before}{after}").trim().to_owned();
    }
    text.trim().to_owned()
}

/// `title` without an upload's ending: "Song - Remastered 2011", "Song
/// Official Video".
fn cut_upload_words(title: &str) -> String {
    let mut title = title.trim().to_owned();
    loop {
        let dash = BETWEEN
            .iter()
            .filter_map(|between| title.rfind(between).map(|at| (at, at + between.len())))
            .find(|&(at, end)| is_upload_note(&title[end..]) && !key(&title[..at]).is_empty())
            .map(|(at, _)| at);
        if let Some(at) = dash {
            title = title[..at].trim_end().to_owned();
            continue;
        }
        let words: Vec<&str> = title.split_whitespace().collect();
        let ending = UPLOAD_ENDINGS.iter().find(|ending| {
            words.len() > ending.len()
                && words[words.len() - ending.len()..]
                    .iter()
                    .zip(**ending)
                    .all(|(w, e)| w.to_lowercase() == **e)
        });
        let Some(ending) = ending else { return title };
        let kept = words[..words.len() - ending.len()].join(" ");
        if key(&kept).is_empty() {
            return title;
        }
        title = kept;
    }
}

/// `title` without the artist's own name around it: "Artist - Song", "Song /
/// Artist", "Artist「Song」".
fn without_artist(title: &str, artist: &str) -> String {
    let own: Vec<String> =
        artists_in(artist).iter().map(|a| artist_key(a)).chain([artist_key(artist)]).collect();
    let is_own = |text: &str| {
        let text = cut_featured(text);
        own.contains(&artist_key(&text)) || {
            let named = artists_in(&text);
            !named.is_empty() && named.iter().all(|a| own.contains(&artist_key(a)))
        }
    };
    for between in BETWEEN {
        for (at, _) in title.match_indices(between) {
            let (left, right) = (&title[..at], &title[at + between.len()..]);
            if is_own(left) && !key(right).is_empty() {
                return right.trim().to_owned();
            }
            if is_own(right) && !key(left).is_empty() {
                return left.trim().to_owned();
            }
        }
    }
    for (open, close) in [('「', '」'), ('『', '』')] {
        if let Some((left, rest)) = title.split_once(open)
            && let Some((name, after)) = rest.split_once(close)
            && is_own(left)
            && !key(name).is_empty()
        {
            return if key(after).is_empty() || is_upload_note(after) || is_people_note(after) {
                name.trim().to_owned()
            } else {
                format!("{} {}", name.trim(), after.trim())
            };
        }
    }
    title.to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn title(title: &str, artist: &str) -> String {
        Song::of(title, Some(artist), None).expect("a song").title
    }

    fn song(title: &str, artist: &str) -> Song {
        Song::of(title, Some(artist), None).expect("a song")
    }

    fn credits(names: &[(&str, &str)]) -> Vec<Credit> {
        names.iter().map(|(n, join)| Credit { names: vec![(*n).into()], join: (*join).into() }).collect()
    }

    #[test]
    fn what_uploads_add_to_a_title_goes() {
        assert_eq!(title("DECO*27 - モニタリング feat. 初音ミク", "DECO*27"), "モニタリング");
        assert_eq!(title("モニタリング / DECO*27 feat. 初音ミク", "DECO*27 - Topic"), "モニタリング");
        assert_eq!(title("YOASOBI「アイドル」 Official Music Video", "YOASOBI"), "アイドル");
        assert_eq!(title("【公式】アイドル", "YOASOBI"), "アイドル");
        assert_eq!(title("Adele - Hello (Official Music Video)", "AdeleVEVO"), "Hello");
        assert_eq!(title("Hello [Official Video] [4K]", "Adele"), "Hello");
        assert_eq!(title("Here Comes The Sun - Remastered 2009", "The Beatles"), "Here Comes The Sun");
        assert_eq!(
            title("BLACKPINK - '뚜두뚜두 (DDU-DU DDU-DU)' M/V", "BLACKPINK"),
            "'뚜두뚜두 (DDU-DU DDU-DU)'"
        );
        assert_eq!(title("Sunflower (feat. Swae Lee)", "Post Malone"), "Sunflower");
        assert_eq!(title("Song (with Someone)", "A"), "Song");
        assert_eq!(title("A feat. B - Song", "A"), "Song");
        // Full-width letters and brackets.
        assert_eq!(title("Ｈｅｌｌｏ（Ｏｆｆｉｃｉａｌ　Ｖｉｄｅｏ）", "Adele"), "Hello");
    }

    #[test]
    fn what_makes_it_another_song_stays() {
        assert_eq!(title("Hello (Live)", "Adele"), "Hello (Live)");
        assert_eq!(
            title("Hello - Live at the Royal Albert Hall", "Adele"),
            "Hello - Live at the Royal Albert Hall"
        );
        assert_eq!(title("Hello (Official Live Video)", "Adele"), "Hello (Official Live Video)");
        assert_eq!(title("Love Story (Taylor's Version)", "Taylor Swift"), "Love Story (Taylor's Version)");
        assert_eq!(title("Hello (Someone Remix)", "Adele"), "Hello (Someone Remix)");
        assert_eq!(title("1999 (1999)", "Prince"), "1999 (1999)");
        // Another artist's name before the dash isn't the player's artist.
        assert_eq!(title("Adele - Hello", "Some Channel"), "Adele - Hello");
        // Titles made of an upload's words.
        assert_eq!(title("Video", "India.Arie"), "Video");
        assert_eq!(title("Music", "Madonna"), "Music");
        assert_eq!(title("(Official Video)", "A"), "(Official Video)");
    }

    #[test]
    fn a_player_without_an_artist_or_letters_has_no_song() {
        assert_eq!(Song::of("Hello", None, None), None);
        assert_eq!(Song::of("Hello", Some("  "), None), None);
        assert_eq!(Song::of("???", Some("A"), None), None);
        assert_eq!(Song::of(&"x".repeat(TEXT_MAX + 1), Some("A"), None), None);
    }

    #[test]
    fn the_same_title_matches_whatever_its_case_width_or_accents() {
        assert!(song("DEJA VU", "Beyonce").has_title("Déjà vu"));
        assert!(song("ﾓﾆﾀﾘﾝｸﾞ", "DECO*27").has_title("モニタリング"));
        assert!(song("뚜두뚜두(DDU-DU DDU-DU)", "BLACKPINK").has_title("뚜두뚜두 (DDU‐DU DDU‐DU)"));
        assert!(song("Rock & Roll", "A").has_title("Rock and Roll"));
        assert!(
            song("Sunflower - Spider-Man: Into the Spider-Verse", "Post Malone")
                .has_title("Sunflower (Spider‐Man: Into the Spider‐Verse)")
        );
    }

    #[test]
    fn a_near_miss_is_another_song() {
        for other in
            ["Hello (live)", "Hello (remix)", "Hello Again", "Hell", "Hello, Goodbye", "Hello (cover)"]
        {
            assert!(!song("Hello", "Adele").has_title(other), "{other}");
        }
        assert!(!song("Hello (Live)", "Adele").has_title("Hello"));
        assert!(!song("モニタリング", "DECO*27").has_title("モニタリング -Instrumental-"));
        assert!(!song("モニタリング", "DECO*27").has_title("モニタリング (Best Friend Remix)"));
        // Voiced and unvoiced kana are different letters.
        assert!(!song("かき", "A").has_title("がき"));
        assert!(!song("1+1", "Beyoncé").has_title("11"));
        assert!(!song("Episode 12: Hello", "Some Podcast").has_title("Hello"));
    }

    #[test]
    fn notes_tell_other_versions_apart() {
        let plain = song("Déjà Vu", "Beyoncé");
        assert!(plain.is_other_version("live, 2009‐08‐02: Encore Las Vegas"));
        assert!(plain.is_other_version("karaoke version - no vocals"));
        assert!(!plain.is_other_version("album version"));
        assert!(!plain.is_other_version("Dolby Atmos mix"));
        assert!(!plain.is_other_version(""));
        assert!(!song("Hello (Live)", "Adele").is_other_version("live, 2011"));
        // "Alive" has no "live".
        assert!(!plain.is_other_version("alive"));
    }

    #[test]
    fn the_artist_must_be_credited() {
        let malone = credits(&[("Post Malone", " & "), ("Swae Lee", "")]);
        assert!(song("S", "Post Malone, Swae Lee").is_by(&malone));
        assert!(song("S", "Post Malone & Swae Lee").is_by(&malone));
        assert!(song("S", "Swae Lee; Post Malone").is_by(&malone));
        assert!(song("S", "Post Malone").is_by(&malone));
        assert!(!song("S", "Swae Lee").is_by(&malone), "only the second one");
        assert!(!song("S", "Post Malone, Someone").is_by(&malone));
        assert!(!song("S", "Post").is_by(&malone));
        assert!(!song("S", "Post Malone").is_by(&[]));

        let miku = credits(&[("DECO*27", " feat. "), ("初音ミク", "")]);
        assert!(song("S", "DECO*27").is_by(&miku));
        assert!(song("S", "DECO*27 feat. 初音ミク").is_by(&miku));
        assert!(!song("S", "初音ミク").is_by(&miku));

        // One artist whose name reads like several.
        let band = credits(&[("Earth, Wind & Fire", "")]);
        assert!(song("S", "Earth, Wind & Fire").is_by(&band));
        assert!(!song("S", "Earth").is_by(&band));
        assert!(song("S", "Beatles").is_by(&credits(&[("The Beatles", "")])));
        assert!(song("S", "Beyonce").is_by(&credits(&[("Beyoncé", "")])));
        assert!(!song("S", "Vitamin String Quartet").is_by(&credits(&[("Adele", "")])));
    }

    #[test]
    fn an_artist_goes_by_any_name_the_catalogue_knows() {
        let yonezu =
            [Credit { names: vec!["米津玄師".into(), "Kenshi Yonezu".into()], join: String::new() }];
        assert!(song("Lemon", "Kenshi Yonezu").is_by(&yonezu));
        assert!(song("Lemon", "米津玄師").is_by(&yonezu));
        assert!(!song("Lemon", "Kenshi").is_by(&yonezu));
    }

    #[test]
    fn the_album_is_the_players_own() {
        let song = Song::of("Hello", Some("Adele"), Some("25")).unwrap();
        assert!(song.is_from("25"));
        assert!(!song.is_from("21"));
        assert!(!self::song("Hello", "Adele").is_from("25"));
    }
}
