// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! The players the Discord status knows: the name it shows for each and its
//! icon, a file in this repository's `assets/player-icons`.
//!
//! Discord fetches the icon itself from [`ICONS`], so a new or better one
//! needs no upload to the Discord application, and a changed file shows
//! without an app update. An icon that's there never goes: older versions
//! still point at it.

/// Where Discord fetches the icons from.
const ICONS: &str = "https://raw.githubusercontent.com/offhive/nectarlink/main/assets/player-icons/";

/// One player.
struct Known {
    /// Its icon's file name, without `.png`.
    icon: &'static str,
    /// Its name in the status.
    name: &'static str,
    /// Other names it goes by, in lower case.
    also: &'static [&'static str],
    /// Its IDs as [`id_key`] leaves them: Android packages, Windows app IDs
    /// and exe names, MPRIS bus names, macOS bundle IDs. One that ends in
    /// `*` stands for every ID that starts like it.
    ids: &'static [&'static str],
}

const fn known(
    icon: &'static str,
    name: &'static str,
    also: &'static [&'static str],
    ids: &'static [&'static str],
) -> Known {
    Known { icon, name, also, ids }
}

/// Chromium's and Firefox's relatives on Linux can share their bus names, so
/// `chromium` isn't here and a player's own name is looked at first.
const PLAYERS: &[Known] = &[
    // Browsers.
    known(
        "firefox",
        "Firefox",
        &["mozilla firefox"],
        &[
            "org.mozilla.firefox",
            "org.mozilla.firefox_beta",
            "org.mozilla.fenix",
            "firefox",
            "mozilla.firefox",
            // Firefox in its usual folder on Windows.
            "308046b0af4a39cb",
        ],
    ),
    known(
        "chrome",
        "Chrome",
        &["google chrome"],
        &[
            "com.android.chrome",
            "com.chrome.beta",
            "com.chrome.dev",
            "com.chrome.canary",
            "chrome",
            "google-chrome",
            "com.google.chrome",
        ],
    ),
    known(
        "brave",
        "Brave",
        &["brave browser"],
        &[
            "com.brave.browser",
            "com.brave.browser_beta",
            "com.brave.browser_nightly",
            "brave",
            "brave-browser",
        ],
    ),
    known(
        "opera-gx",
        "Opera GX",
        &["opera gx browser"],
        &["com.opera.gx", "operasoftware.operagxwebbrowser*", "com.operasoftware.operagx"],
    ),
    known(
        "opera",
        "Opera",
        &["opera browser"],
        &[
            "com.opera.browser",
            "com.opera.mini.native",
            "opera",
            "operasoftware.operawebbrowser*",
            "com.operasoftware.opera",
        ],
    ),
    known("vivaldi", "Vivaldi", &[], &["com.vivaldi.browser", "com.vivaldi.vivaldi", "vivaldi", "vivaldi.*"]),
    known(
        "arc",
        "Arc",
        &[],
        &["thebrowsercompany.arc", "company.thebrowser.arc", "company.thebrowser.browser"],
    ),
    known("zen", "Zen Browser", &["zen"], &["zen", "app.zen_browser.zen", "app.zen-browser.zen"]),
    known(
        "librewolf",
        "LibreWolf",
        &[],
        &["librewolf", "io.gitlab.librewolf-community", "io.gitlab.librewolf-community.librewolf"],
    ),
    known(
        "duckduckgo",
        "DuckDuckGo",
        &[],
        &["com.duckduckgo.mobile.android", "duckduckgo.desktopbrowser", "com.duckduckgo.macos.browser"],
    ),
    // Music.
    known(
        "spotify",
        "Spotify",
        &["spotify lite"],
        &["com.spotify.music", "com.spotify.lite", "spotify", "spotifyab.spotifymusic", "com.spotify.client"],
    ),
    known(
        "youtube-music",
        "YouTube Music",
        &["yt music"],
        &[
            "com.google.android.apps.youtube.music",
            "app.revanced.android.apps.youtube.music",
            "com.github.th-ch.youtube-music",
            "youtube-music",
        ],
    ),
    known(
        "apple-music",
        "Apple Music",
        &[],
        &["com.apple.android.music", "appleinc.applemusicwin", "applemusic", "com.apple.music"],
    ),
    known(
        "tidal",
        "TIDAL",
        &[],
        &["com.aspiro.tidal", "com.squirrel.tidal.tidal", "tidal", "tidal-hifi", "com.tidal.desktop"],
    ),
    known(
        "deezer",
        "Deezer",
        &[],
        &["deezer.android.app", "deezer", "deezer.*", "com.deezer.deezer-desktop"],
    ),
    known("soundcloud", "SoundCloud", &[], &["com.soundcloud.android"]),
    known("bandcamp", "Bandcamp", &[], &["com.bandcamp.android"]),
    known("pandora", "Pandora", &[], &["com.pandora.android"]),
    known("mixcloud", "Mixcloud", &[], &["com.mixcloud.player"]),
    known(
        "netease-cloud-music",
        "NetEase Cloud Music",
        &["网易云音乐"],
        &["com.netease.cloudmusic", "cloudmusic", "netease-cloud-music"],
    ),
    known("foobar2000", "foobar2000", &[], &["com.foobar2000.foobar2000", "foobar2000"]),
    // Podcasts and books.
    known("pocket-casts", "Pocket Casts", &[], &["au.com.shiftyjelly.pocketcasts"]),
    known("podcast-addict", "Podcast Addict", &[], &["com.bambuna.podcastaddict"]),
    known("antennapod", "AntennaPod", &[], &["de.danoeh.antennapod"]),
    known("audible", "Audible", &[], &["com.audible.application"]),
    // Video.
    known(
        "youtube",
        "YouTube",
        &[],
        &["com.google.android.youtube", "com.google.android.youtube.tv", "app.revanced.android.youtube"],
    ),
    known("vlc", "VLC", &["vlc media player"], &["org.videolan.vlc", "vlc"]),
    known("mpv", "mpv", &["mpv media player"], &["is.xyz.mpv", "mpv", "io.mpv"]),
    known(
        "plex",
        "Plexamp",
        &[],
        &["tv.plex.labs.plexamp", "tv.plex.plexamp", "com.plexamp.plexamp", "plexamp"],
    ),
    known(
        "plex",
        "Plex",
        &["plex htpc"],
        &["com.plexapp.android", "tv.plex.desktop", "plex", "plexmediaplayer"],
    ),
    known(
        "jellyfin",
        "Jellyfin",
        &["jellyfin media player", "jellyfin desktop"],
        &[
            "org.jellyfin.mobile",
            "jellyfinmediaplayer",
            "jellyfindesktop",
            "com.github.iwalton3.jellyfin-media-player",
        ],
    ),
    known("emby", "Emby", &[], &["com.mb.android", "emby"]),
    known("kodi", "Kodi", &[], &["org.xbmc.kodi", "kodi"]),
    known("netflix", "Netflix", &[], &["com.netflix.mediaclient", "4df9e0f8.netflix"]),
    known("twitch", "Twitch", &[], &["tv.twitch.android.app"]),
    known("crunchyroll", "Crunchyroll", &[], &["com.crunchyroll.crunchyroid"]),
    known("bilibili", "bilibili", &["哔哩哔哩"], &["tv.danmaku.bili", "com.bilibili.app.in", "bilibili"]),
];

/// What the app says for a player it can't name (`win::media_sessions`,
/// `linux::media_sessions`): no name for a status.
const NAMELESS: &[&str] = &["browser", "media"];

/// A player as the status shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Player {
    pub name: String,
    /// Its icon's address; `None` for a player that's not in the table.
    pub icon: Option<String>,
}

/// The player with this ID, which the app calls `app`. `None` when it has no
/// name to show.
pub fn player(id: &str, app: &str) -> Option<Player> {
    let app = app.trim();
    let name = app.to_lowercase();
    let key = id_key(id);
    let named = |p: &&Known| p.name.to_lowercase() == name || p.also.contains(&name.as_str());
    let found =
        PLAYERS.iter().find(named).or_else(|| PLAYERS.iter().find(|p| p.ids.iter().any(|i| is_id(i, &key))));
    match found {
        Some(p) => Some(Player { name: p.name.to_owned(), icon: Some(format!("{ICONS}{}.png", p.icon)) }),
        None if name.is_empty() || NAMELESS.contains(&name.as_str()) => None,
        None => Some(Player { name: app.to_owned(), icon: None }),
    }
}

fn is_id(known: &str, key: &str) -> bool {
    match known.strip_suffix('*') {
        Some(start) => key.starts_with(start),
        None => key == known,
    }
}

/// The part of a player's ID that says which app it is, in lower case:
/// without an app's second player (`#2`), a Windows exe's folder and `.exe`,
/// a package's publisher (`_8wekyb3d8bbwe!App`), a browser's profile or web
/// app, an install's hash (`Firefox-308046B0AF4A39CB`) and an MPRIS instance
/// (`.instance42`).
fn id_key(id: &str) -> String {
    let id = id.trim().to_lowercase();
    let id = id.split('#').next().unwrap_or_default();
    let id = id.rsplit(['\\', '/']).next().unwrap_or_default();
    let id = match id.split_once('!') {
        Some((package, _)) => package.rsplit_once('_').map_or(package, |(name, _)| name),
        None => id,
    };
    let id =
        ["._crx_", ".userdata", ".instance"].iter().fold(id, |id, end| id.split(end).next().unwrap_or(id));
    let id = id.strip_suffix(".exe").unwrap_or(id);
    let id = match id.rsplit_once('-') {
        Some((name, hash)) if hash.len() == 16 && hash.bytes().all(|b| b.is_ascii_hexdigit()) => name,
        _ => id,
    };
    id.to_owned()
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;

    fn icon_of(id: &str, app: &str) -> Option<String> {
        let icon = player(id, app)?.icon?;
        Some(icon.strip_prefix(ICONS)?.strip_suffix(".png")?.to_owned())
    }

    fn name_of(id: &str, app: &str) -> Option<String> {
        player(id, app).map(|p| p.name)
    }

    /// A player the table knows never points Discord at a picture that isn't
    /// there.
    #[test]
    fn every_icon_is_in_the_repository_and_every_file_is_used() {
        let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/player-icons");
        let files: BTreeSet<String> = std::fs::read_dir(&folder)
            .expect("assets/player-icons")
            .filter_map(|entry| entry.ok()?.file_name().into_string().ok())
            .filter_map(|name| name.strip_suffix(".png").map(str::to_owned))
            .collect();
        let used: BTreeSet<String> = PLAYERS.iter().map(|p| p.icon.to_owned()).collect();
        assert_eq!(files, used);
        for name in &files {
            let bytes = std::fs::read(folder.join(format!("{name}.png"))).unwrap();
            assert!(bytes.starts_with(b"\x89PNG\r\n\x1a\n"), "{name} is a PNG");
            assert!(
                name.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-'),
                "{name}"
            );
        }
    }

    #[test]
    fn ids_and_names_are_lower_case_and_belong_to_one_player() {
        let mut seen = BTreeSet::new();
        for p in PLAYERS {
            for id in p.ids {
                assert_eq!(*id, id.to_lowercase());
                assert_eq!(id_key(id.trim_end_matches('*')), id.trim_end_matches('*'), "{id} can be found");
                assert!(seen.insert(format!("id {id}")), "{id} is there twice");
            }
            for name in p.also.iter().map(|n| (*n).to_owned()).chain([p.name.to_lowercase()]) {
                assert_eq!(name, name.to_lowercase());
                assert!(seen.insert(format!("name {name}")), "{name} is there twice");
            }
        }
    }

    #[test]
    fn phone_players_are_known_by_their_package() {
        assert_eq!(icon_of("org.mozilla.firefox", "Firefox").as_deref(), Some("firefox"));
        assert_eq!(icon_of("com.spotify.music", "Spotify").as_deref(), Some("spotify"));
        assert_eq!(icon_of("com.google.android.youtube#2", "YouTube").as_deref(), Some("youtube"));
        // The app's name in the phone's language.
        assert_eq!(name_of("com.netease.cloudmusic", "网易云音乐").as_deref(), Some("NetEase Cloud Music"));
        assert_eq!(name_of("com.android.chrome", "Хром").as_deref(), Some("Chrome"));
        assert_eq!(icon_of("org.mozilla.firefox_beta", "Firefox Beta").as_deref(), Some("firefox"));
    }

    #[test]
    fn windows_players_are_known_by_app_id_or_exe() {
        for id in
            ["308046B0AF4A39CB", "Firefox-308046B0AF4A39CB", r"C:\Program Files\Mozilla Firefox\firefox.exe"]
        {
            assert_eq!(icon_of(id, "Browser").as_deref(), Some("firefox"), "{id}");
        }
        assert_eq!(icon_of("Mozilla.Firefox_n80bbvh6b1yt2!App", "").as_deref(), Some("firefox"));
        assert_eq!(icon_of("SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify", "x").as_deref(), Some("spotify"));
        assert_eq!(icon_of("Spotify.exe#2", "x").as_deref(), Some("spotify"));
        assert_eq!(icon_of("Chrome.UserData.Profile1", "Profile1").as_deref(), Some("chrome"));
        assert_eq!(icon_of("OperaSoftware.OperaWebBrowser.1700000000", "x").as_deref(), Some("opera"));
        assert_eq!(icon_of("OperaSoftware.OperaGXWebBrowser.1700000000", "x").as_deref(), Some("opera-gx"));
        // A site's web app goes by its own name, else by its browser.
        assert_eq!(icon_of("Chrome._crx_cinhimbnkk", "YouTube Music").as_deref(), Some("youtube-music"));
        assert_eq!(icon_of("Chrome._crx_cinhimbnkk", "x").as_deref(), Some("chrome"));
    }

    #[test]
    fn linux_players_are_known_by_name_then_bus_name() {
        assert_eq!(icon_of("firefox.instance_1_42", "Mozilla Firefox").as_deref(), Some("firefox"));
        assert_eq!(icon_of("vlc.instance42", "VLC media player").as_deref(), Some("vlc"));
        // Chromium's relatives share its bus name.
        assert_eq!(icon_of("chromium.instance42", "Brave").as_deref(), Some("brave"));
        assert_eq!(icon_of("chromium.instance42", "Chromium"), None);
        assert_eq!(icon_of("firefox.instance_1_42", "LibreWolf").as_deref(), Some("librewolf"));
        assert_eq!(icon_of("plasma-browser-integration", "Mozilla Firefox").as_deref(), Some("firefox"));
    }

    #[test]
    fn an_unknown_player_has_a_name_but_no_icon_and_a_nameless_one_neither() {
        assert_eq!(player("com.example.tunes", " Tunes "), Some(Player { name: "Tunes".into(), icon: None }));
        assert_eq!(player("F0DC299D809B9700", "Browser"), None);
        assert_eq!(player("x", "Media"), None);
        assert_eq!(player("", " "), None);
        // Close to a known one isn't one.
        assert_eq!(icon_of("com.spotify.music.fake", "Spotifast"), None);
    }
}
