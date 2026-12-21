// SPDX-License-Identifier: GPL-3.0-or-later
//! `MediaList`: what plays on paired devices as a Qt list model, plus the
//! commands QML sends to those players.

use std::{pin::Pin, time::UNIX_EPOCH};

use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::{QByteArray, QHash, QHashPair_i32_QByteArray, QList, QModelIndex, QString, QUrl, QVariant};
use nectarlink_core::{DeviceId, MediaAction};

use super::{Edit, diff};
use crate::{
    core_host, media,
    state::{Changes, PlayerView},
};

#[cxx_qt::bridge]
pub mod qobject {
    unsafe extern "C++" {
        include!(<QtCore/QAbstractListModel>);
        type QAbstractListModel;

        include!("cxx-qt-lib/qmodelindex.h");
        type QModelIndex = cxx_qt_lib::QModelIndex;
        include!("cxx-qt-lib/qvariant.h");
        type QVariant = cxx_qt_lib::QVariant;
        include!("cxx-qt-lib/qhash.h");
        type QHash_i32_QByteArray = cxx_qt_lib::QHash<cxx_qt_lib::QHashPair_i32_QByteArray>;
        include!("cxx-qt-lib/qlist.h");
        type QList_i32 = cxx_qt_lib::QList<i32>;
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
    }

    unsafe extern "RustQt" {
        #[qobject]
        #[base = QAbstractListModel]
        #[qml_element]
        #[qml_singleton]
        #[qproperty(i32, count)]
        /// Bumped when players come or go, for bindings on [`first_for`].
        #[qproperty(i32, revision)]
        #[qproperty(QString, active_art, cxx_name = "activeArt")]
        #[qproperty(QString, active_colors, cxx_name = "activeColors")]
        /// The phone Play on phone plays on (its name), or "" when none is online.
        #[qproperty(QString, play_on_phone_name, cxx_name = "playOnPhoneName")]
        /// Whether a video plays on this PC that Play on phone can take.
        #[qproperty(bool, can_play_on_phone, cxx_name = "canPlayOnPhone")]
        /// Whether clicking a local PC player can open or focus its source application (#868).
        #[qproperty(bool, can_open_app, cxx_name = "canOpenApp")]
        /// Play on phone: "off", "asking" (the phone's notification is up) or "watching".
        #[qproperty(QString, play_on_phone_state, cxx_name = "playOnPhoneState")]
        /// The player the tray acts on when nothing plays (#1083), as
        /// "device|player" ("local" for this PC), or "".
        #[qproperty(QString, remembered)]
        /// True while `refresh` is applying row edits so QML listeners see
        /// reordered sessions atomically (#1574).
        #[qproperty(bool, updating)]
        type MediaList = super::MediaListRust;
    }

    // Inherited from QAbstractListModel.
    unsafe extern "RustQt" {
        #[inherit]
        #[cxx_name = "beginInsertRows"]
        unsafe fn begin_insert_rows(self: Pin<&mut MediaList>, parent: &QModelIndex, first: i32, last: i32);
        #[inherit]
        #[cxx_name = "endInsertRows"]
        unsafe fn end_insert_rows(self: Pin<&mut MediaList>);
        #[inherit]
        #[cxx_name = "beginRemoveRows"]
        unsafe fn begin_remove_rows(self: Pin<&mut MediaList>, parent: &QModelIndex, first: i32, last: i32);
        #[inherit]
        #[cxx_name = "endRemoveRows"]
        unsafe fn end_remove_rows(self: Pin<&mut MediaList>);
        #[inherit]
        fn index(self: &MediaList, row: i32, column: i32, parent: &QModelIndex) -> QModelIndex;

        #[inherit]
        #[qsignal]
        #[cxx_name = "dataChanged"]
        fn data_changed(
            self: Pin<&mut MediaList>,
            top_left: &QModelIndex,
            bottom_right: &QModelIndex,
            roles: &QList_i32,
        );
    }

    unsafe extern "RustQt" {
        #[qinvokable]
        #[cxx_override]
        fn data(self: &MediaList, index: &QModelIndex, role: i32) -> QVariant;
        #[qinvokable]
        #[cxx_override]
        #[cxx_name = "roleNames"]
        fn role_names(self: &MediaList) -> QHash_i32_QByteArray;
        #[qinvokable]
        #[cxx_override]
        #[cxx_name = "rowCount"]
        fn row_count(self: &MediaList, parent: &QModelIndex) -> i32;

        /// Runs "play", "pause", "next", "previous" or "seek" (to
        /// `position_ms`) on a device's player, or for this PC's,
        /// "play_on_phone".
        #[qinvokable]
        fn command(self: &MediaList, device: &QString, player: &QString, action: &QString, position_ms: f64);
        /// The row of a device's first player (the one to show), or -1.
        #[qinvokable]
        #[cxx_name = "firstFor"]
        fn first_for(self: &MediaList, device: &QString) -> i32;
        /// A device's players ("local" for this PC, "phone" for every
        /// phone), as JSON in row order (#665, #869): `[{ "id", "app",
        /// "playing", "device", "deviceName", "title", "artist", "art",
        /// "canPlay", "canPause" }]`. `device` is "local" or the phone's ID;
        /// `deviceName` is the phone's name, "" for this PC.
        #[qinvokable]
        #[cxx_name = "playersFor"]
        fn players_for(self: &MediaList, device: &QString) -> QString;
        /// The row of one of a device's players, or -1 once it's gone.
        #[qinvokable]
        #[cxx_name = "rowOf"]
        fn row_of(self: &MediaList, device: &QString, player: &QString) -> i32;
        /// Whether the player at `row` is currently playing.
        #[qinvokable]
        #[cxx_name = "isPlaying"]
        fn is_playing(self: &MediaList, row: i32) -> bool;
        /// A player picked in Now playing ("local" for this PC): the tray
        /// acts on it too (#1083).
        #[qinvokable]
        fn remember(self: &MediaList, device: &QString, player: &QString);
        /// The Play on phone toggle.
        #[qinvokable]
        #[cxx_name = "setPlayOnPhone"]
        fn set_play_on_phone(self: &MediaList, on: bool);
        /// The phone sound on this PC toggle.
        #[qinvokable]
        #[cxx_name = "setPhoneSound"]
        fn set_phone_sound(self: &MediaList, device: &QString, on: bool);
        /// Sound state for this device. Bindings also depend on `revision`.
        #[qinvokable]
        #[cxx_name = "phoneSoundState"]
        fn phone_sound_state(self: &MediaList, device: &QString) -> QString;
        /// How loud a phone's sound plays here, `0..=100`. Bindings also
        /// depend on `revision`.
        #[qinvokable]
        #[cxx_name = "phoneSoundVolume"]
        fn phone_sound_volume(self: &MediaList) -> i32;
        /// The slider under Phone sound on this PC; `done` once let go.
        #[qinvokable]
        #[cxx_name = "setPhoneSoundVolume"]
        fn set_phone_sound_volume(self: &MediaList, level: i32, done: bool);
    }

    impl cxx_qt::Threading for MediaList {}
    impl cxx_qt::Initialize for MediaList {}
}

#[derive(Default)]
pub struct MediaListRust {
    count: i32,
    revision: i32,
    active_art: QString,
    active_colors: QString,
    play_on_phone_name: QString,
    can_play_on_phone: bool,
    can_open_app: bool,
    play_on_phone_state: QString,
    remembered: QString,
    updating: bool,
    rows: Vec<PlayerView>,
}

/// Model roles (Qt::UserRole + n).
const ROLES: &[&str] = &[
    "deviceId",
    "playerId",
    "app",
    "title",
    "artist",
    "album",
    "playing",
    "duration",
    "position",
    "positionAt",
    "art",
    "canPlay",
    "canPause",
    "canNext",
    "canPrevious",
    "canSeek",
];
const USER_ROLE: i32 = 0x0100;

/// Whether `row` is a player of `device`: "local" for this PC, "phone" for any
/// paired phone, else a specific device ID.
fn of_device(row: &PlayerView, device: &str) -> bool {
    if device == "local" {
        row.device == media::LOCAL_DEVICE
    } else if device == "phone" {
        row.device != media::LOCAL_DEVICE
    } else {
        row.device != media::LOCAL_DEVICE && row.device.to_string() == device
    }
}

/// A row's device as QML names it: "local" for this PC, else the phone's ID.
fn device_key(row: &PlayerView) -> String {
    device_name(row.device)
}

/// A device as QML names it: "local" for this PC, else the phone's ID.
fn device_name(device: DeviceId) -> String {
    if device == media::LOCAL_DEVICE { "local".to_owned() } else { device.to_string() }
}

/// [`qobject::MediaList::remembered`]: "device|player", or "".
fn remembered_key(remembered: Option<&(DeviceId, String)>) -> String {
    remembered.map(|(device, player)| format!("{}|{player}", device_name(*device))).unwrap_or_default()
}

/// A row's artwork as a `file:` URL, or "".
fn art_url(row: &PlayerView) -> String {
    row.art
        .as_deref()
        .map(|path| {
            String::from(&QUrl::from_local_file(&QString::from(&*path.to_string_lossy())).to_qstring())
        })
        .unwrap_or_default()
}

/// [`qobject::MediaList::players_for`]'s JSON; `name_of` names a phone.
fn players_json(rows: &[PlayerView], device: &str, name_of: impl Fn(&DeviceId) -> Option<String>) -> String {
    let players: Vec<serde_json::Value> = rows
        .iter()
        .filter(|r| of_device(r, device))
        .map(|r| {
            let p = &r.player;
            let can = |action: &str| p.actions.iter().any(|a| a == action);
            let name = if r.device == media::LOCAL_DEVICE {
                String::new()
            } else {
                name_of(&r.device).unwrap_or_default()
            };
            serde_json::json!({
                "id": p.id,
                "app": p.app,
                "playing": p.playing,
                "device": device_key(r),
                "deviceName": name,
                "title": p.title.as_deref().unwrap_or_default(),
                "artist": p.artist.as_deref().unwrap_or_default(),
                "art": art_url(r),
                "canPlay": can("play"),
                "canPause": can("pause"),
            })
        })
        .collect();
    serde_json::Value::Array(players).to_string()
}

fn role_value(row: &PlayerView, role: &str) -> QVariant {
    let text = |s: &str| QVariant::from(&QString::from(s));
    let p = &row.player;
    let can = |action: &str| QVariant::from(&p.actions.iter().any(|a| a == action));
    match role {
        "deviceId" => text(&device_key(row)),
        "playerId" => text(&p.id),
        "app" => text(&p.app),
        "title" => text(p.title.as_deref().unwrap_or_default()),
        "artist" => text(p.artist.as_deref().unwrap_or_default()),
        "album" => text(p.album.as_deref().unwrap_or_default()),
        "playing" => QVariant::from(&p.playing),
        // Milliseconds; -1 when the player doesn't say.
        "duration" => QVariant::from(&p.duration.map_or(-1.0, |d| d as f64)),
        "position" => QVariant::from(&p.position.map_or(-1.0, |d| d as f64)),
        // When `position` was current, as JavaScript time.
        "positionAt" => {
            QVariant::from(&row.at.duration_since(UNIX_EPOCH).map_or(0.0, |d| d.as_millis() as f64))
        }
        "art" => text(&art_url(row)),
        "canPlay" => can("play"),
        "canPause" => can("pause"),
        "canNext" => can("next"),
        "canPrevious" => can("previous"),
        "canSeek" => can("seek"),
        _ => QVariant::default(),
    }
}

impl cxx_qt::Initialize for qobject::MediaList {
    fn initialize(mut self: Pin<&mut Self>) {
        self.as_mut().set_can_open_app(media::can_open_app());
        super::subscribe(
            self.qt_thread(),
            Changes::MEDIA | Changes::DEVICES | Changes::CAPABILITIES | Changes::REMOTE,
            Self::refresh,
        );
    }
}

impl qobject::MediaList {
    fn refresh(mut self: Pin<&mut Self>) {
        let mut new: Vec<PlayerView> = core_host::host().hub.read(|s| s.media.clone());
        new.extend(media::local_views());
        let root = QModelIndex::default();
        let edits = diff(&self.rows, &new, |r| (r.device, r.player.id.clone()));
        let has_edits = !edits.is_empty();
        if has_edits {
            self.as_mut().set_updating(true);
        }
        for edit in edits {
            match edit {
                Edit::Remove(row) => {
                    let r = row as i32;
                    // SAFETY: row exists; begin/end are balanced.
                    unsafe {
                        self.as_mut().begin_remove_rows(&root, r, r);
                        self.as_mut().rust_mut().rows.remove(row);
                        self.as_mut().end_remove_rows();
                    }
                }
                Edit::Insert(row) => {
                    let r = row as i32;
                    // SAFETY: row <= len; begin/end are balanced.
                    unsafe {
                        self.as_mut().begin_insert_rows(&root, r, r);
                        self.as_mut().rust_mut().rows.insert(row, new[row].clone());
                        self.as_mut().end_insert_rows();
                    }
                }
                Edit::Change(row) => {
                    self.as_mut().rust_mut().rows[row] = new[row].clone();
                    let index = self.index(row as i32, 0, &root);
                    self.as_mut().data_changed(&index, &index, &QList::default());
                }
            }
        }
        let count = self.rows.len() as i32;
        self.as_mut().set_count(count);
        let (art_url, colors_json) = match media::active_artwork() {
            Some((path, colors)) => {
                let url = QUrl::from_local_file(&QString::from(&*path.to_string_lossy())).to_qstring();
                (url, QString::from(&colors))
            }
            None => (QString::default(), QString::default()),
        };
        if *self.active_art() != art_url {
            self.as_mut().set_active_art(art_url);
        }
        if *self.active_colors() != colors_json {
            self.as_mut().set_active_colors(colors_json);
        }
        let phone = QString::from(crate::play_on_phone::phone().map(|(_, name)| name).unwrap_or_default());
        if *self.play_on_phone_name() != phone {
            self.as_mut().set_play_on_phone_name(phone);
        }
        let can = !self.play_on_phone_name().is_empty() && crate::play_on_phone::watchable().is_some();
        if self.can_play_on_phone != can {
            self.as_mut().set_can_play_on_phone(can);
        }
        let watch = QString::from(crate::play_on_phone::state());
        if *self.play_on_phone_state() != watch {
            self.as_mut().set_play_on_phone_state(watch);
        }
        let remembered = QString::from(&remembered_key(media::remembered().as_ref()));
        if *self.remembered() != remembered {
            self.as_mut().set_remembered(remembered);
        }
        let revision = self.revision.wrapping_add(1);
        self.as_mut().set_revision(revision);
        if has_edits {
            self.set_updating(false);
        }
    }

    pub fn set_play_on_phone(&self, on: bool) {
        crate::play_on_phone::set_on(on);
    }

    pub fn set_phone_sound(&self, device: &QString, on: bool) {
        if let Some(device) = super::parse_device(device) {
            crate::phone_sound::set_on(device, on);
        }
    }

    pub fn phone_sound_state(&self, device: &QString) -> QString {
        QString::from(super::parse_device(device).map_or("off", |id| crate::phone_sound::state(&id)))
    }

    pub fn phone_sound_volume(&self) -> i32 {
        i32::from(crate::settings::phone_sound_volume())
    }

    pub fn set_phone_sound_volume(&self, level: i32, done: bool) {
        crate::phone_sound::set_volume(
            crate::settings::within(level, &crate::settings::PHONE_SOUND_VOLUMES),
            done,
        );
    }

    pub fn first_for(&self, device: &QString) -> i32 {
        let device = String::from(device);
        self.rows
            .iter()
            .position(|r| of_device(r, &device) && r.player.playing)
            .or_else(|| self.rows.iter().position(|r| of_device(r, &device)))
            .map_or(-1, |row| row as i32)
    }

    pub fn players_for(&self, device: &QString) -> QString {
        let device = String::from(device);
        let json = if device == "local" {
            players_json(&self.rows, &device, |_| None)
        } else {
            core_host::host().hub.read(|s| players_json(&self.rows, &device, |id| s.name_of(id)))
        };
        QString::from(&json)
    }

    pub fn row_of(&self, device: &QString, player: &QString) -> i32 {
        let (device, player) = (String::from(device), String::from(player));
        self.rows
            .iter()
            .position(|r| of_device(r, &device) && r.player.id == player)
            .map_or(-1, |row| row as i32)
    }

    pub fn is_playing(&self, row: i32) -> bool {
        usize::try_from(row).ok().and_then(|r| self.rows.get(r)).is_some_and(|r| r.player.playing)
    }

    pub fn remember(&self, device: &QString, player: &QString) {
        let device = if String::from(device) == "local" {
            Some(media::LOCAL_DEVICE)
        } else {
            super::parse_device(device)
        };
        let player = String::from(player);
        if let Some(device) = device
            && !player.is_empty()
        {
            media::choose(device, &player);
        }
    }

    pub fn data(&self, index: &QModelIndex, role: i32) -> QVariant {
        let row = usize::try_from(index.row()).ok();
        let role = usize::try_from(role - USER_ROLE).ok().and_then(|r| ROLES.get(r));
        match (row.and_then(|r| self.rows.get(r)), role) {
            (Some(row), Some(role)) => role_value(row, role),
            _ => QVariant::default(),
        }
    }

    pub fn role_names(&self) -> QHash<QHashPair_i32_QByteArray> {
        let mut roles = QHash::<QHashPair_i32_QByteArray>::default();
        for (i, name) in ROLES.iter().enumerate() {
            roles.insert(USER_ROLE + i as i32, QByteArray::from(*name));
        }
        roles
    }

    pub fn row_count(&self, _parent: &QModelIndex) -> i32 {
        self.rows.len() as i32
    }

    pub fn command(&self, device: &QString, player: &QString, action: &QString, position_ms: f64) {
        let device_str = String::from(device);
        let action_str = String::from(action);
        let resolved_device =
            if device_str == "local" { Some(media::LOCAL_DEVICE) } else { super::parse_device(device) };
        let Some(device) = resolved_device else { return };
        if action_str == "play_on_phone" {
            if device == media::LOCAL_DEVICE {
                crate::play_on_phone::play(String::from(player));
            }
            return;
        }
        if action_str == "open_app" {
            if device == media::LOCAL_DEVICE {
                let player = String::from(player);
                let title = self
                    .rows
                    .iter()
                    .find(|r| r.device == media::LOCAL_DEVICE && r.player.id == player)
                    .and_then(|r| r.player.title.clone())
                    .unwrap_or_default();
                media::open_app(device, player, title);
            }
            return;
        }
        if action_str == "volume" {
            media::set_volume(device, (position_ms.round() as i32).clamp(0, 100) as u8);
            return;
        }
        if action_str == "mute" {
            if device == media::LOCAL_DEVICE {
                let _ = crate::platform::audio::toggle_speaker_mute();
                crate::deck::broadcast_live_state();
            } else if let Some(node) = core_host::node() {
                let target = if position_ms > 0.0 { 0u8 } else { 50u8 };
                core_host::host().hub.update(|s| {
                    let Some(mut next) = s.toggles.get(&device).cloned() else { return Changes::NONE };
                    next.volume = target;
                    s.set_toggles(device, Some(next))
                });
                core_host::spawn(async move {
                    let _ = node
                        .set_phone_toggle(
                            device,
                            "volume".into(),
                            nectarlink_core::PhoneToggleValue::Level(target),
                        )
                        .await;
                });
            }
            return;
        }
        let Some(action) = MediaAction::parse(&action_str) else { return };
        let position = (action == MediaAction::Seek).then(|| position_ms.max(0.0) as u64);
        media::command(device, String::from(player), action, position);
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use nectarlink_core::MediaPlayer;

    use super::*;

    fn player(device: DeviceId, id: &str, app: &str, playing: bool) -> PlayerView {
        PlayerView {
            device,
            player: MediaPlayer {
                id: id.into(),
                app: app.into(),
                title: None,
                artist: None,
                album: None,
                playing,
                duration: None,
                position: None,
                actions: Vec::new(),
                art_key: None,
                art: None,
            },
            art: None,
            at: UNIX_EPOCH,
        }
    }

    #[test]
    fn a_devices_players_are_listed_in_row_order() {
        let phone = DeviceId([4; 32]);
        let rows = vec![
            player(phone, "com.music", "Music", true),
            player(media::LOCAL_DEVICE, "spotify", "Spotify", false),
            player(media::LOCAL_DEVICE, "aimp", "AIMP", true),
        ];
        let names = |id: &DeviceId| (*id == phone).then(|| "Pixel".to_owned());
        let parse = |device: &str| -> serde_json::Value {
            serde_json::from_str(&players_json(&rows, device, names)).unwrap()
        };
        let ids = |json: &serde_json::Value| -> Vec<String> {
            json.as_array().unwrap().iter().map(|p| p["id"].as_str().unwrap().to_owned()).collect()
        };
        let local = parse("local");
        assert_eq!(ids(&local), ["spotify", "aimp"]);
        assert_eq!(local[0]["app"], "Spotify");
        assert_eq!(local[0]["playing"], false);
        assert_eq!(local[1]["playing"], true);
        assert_eq!(local[0]["device"], "local");
        assert_eq!(local[0]["deviceName"], "", "this PC goes unnamed; QML says This PC");
        assert_eq!(ids(&parse(&phone.to_string())), ["com.music"]);
        let phones = parse("phone");
        assert_eq!(ids(&phones), ["com.music"]);
        assert_eq!(phones[0]["device"], phone.to_string());
        assert_eq!(phones[0]["deviceName"], "Pixel");
        assert_eq!(players_json(&rows, "nobody", names), "[]");
    }

    #[test]
    fn the_remembered_player_is_named_as_qml_names_rows() {
        let phone = DeviceId([4; 32]);
        assert_eq!(remembered_key(None), "");
        assert_eq!(
            remembered_key(Some(&(media::LOCAL_DEVICE, "spotify.exe".to_owned()))),
            "local|spotify.exe"
        );
        let key = remembered_key(Some(&(phone, "com.music".to_owned())));
        assert_eq!(key, format!("{phone}|com.music"));
        // QML splits at the first bar and looks the device up as it does a row's.
        let (device, player) = key.split_once('|').unwrap();
        assert_eq!(device, device_key(&player_row(phone)));
        assert_eq!(device.parse::<DeviceId>().ok(), Some(phone));
        assert_eq!(player, "com.music");
    }

    fn player_row(device: DeviceId) -> PlayerView {
        player(device, "com.music", "Music", false)
    }

    #[test]
    fn players_carry_what_a_list_row_shows() {
        let mut row = player(DeviceId([4; 32]), "com.music", "Music", true);
        row.player.title = Some("Song".into());
        row.player.artist = Some("Band".into());
        row.player.actions = vec!["pause".into()];
        let json: serde_json::Value = serde_json::from_str(&players_json(&[row], "phone", |_| None)).unwrap();
        let p = &json[0];
        assert_eq!(p["title"], "Song");
        assert_eq!(p["artist"], "Band");
        assert_eq!(p["art"], "");
        assert_eq!(p["canPause"], true);
        assert_eq!(p["canPlay"], false);
        assert_eq!(p["deviceName"], "", "an unknown phone has no name");
    }

    #[test]
    fn roles_describe_the_player() {
        let row = PlayerView {
            device: DeviceId([4; 32]),
            player: MediaPlayer {
                id: "com.music".into(),
                app: "Music".into(),
                title: Some("Song".into()),
                artist: None,
                album: None,
                playing: true,
                duration: Some(90_000),
                position: None,
                actions: vec!["pause".into(), "seek".into()],
                art_key: None,
                art: None,
            },
            art: Some(PathBuf::from(r"C:\data\cache\art\a.jpg")),
            at: UNIX_EPOCH + std::time::Duration::from_millis(1_500),
        };
        let get = |role| role_value(&row, role);
        assert_eq!(get("title").value::<QString>().map(|s| String::from(&s)), Some("Song".into()));
        assert_eq!(get("artist").value::<QString>().map(|s| String::from(&s)), Some(String::new()));
        assert_eq!(get("duration").value::<f64>(), Some(90_000.0));
        assert_eq!(get("position").value::<f64>(), Some(-1.0));
        assert_eq!(get("positionAt").value::<f64>(), Some(1_500.0));
        assert_eq!(get("canPause").value::<bool>(), Some(true));
        assert_eq!(get("canPlay").value::<bool>(), Some(false));
        #[cfg(windows)]
        let expected_art = "file:///C:/data/cache/art/a.jpg".to_string();
        #[cfg(not(windows))]
        let expected_art =
            String::from(&QUrl::from_local_file(&QString::from(r"C:\data\cache\art\a.jpg")).to_qstring());
        assert_eq!(get("art").value::<QString>().map(|s| String::from(&s)), Some(expected_art));
    }
}
