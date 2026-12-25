// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! A key mapping profile (#739): which keys become which fingers, for one
//! game, in one orientation. Saved and shared as a small JSON file (format
//! 1, docs/guide/mirroring.md):
//!
//! ```json
//! { "format": 1, "name": "Wild Rift", "app": "com.riotgames.league.wildrift",
//!   "orientation": "landscape", "switch_key": "Backquote",
//!   "items": [
//!     { "type": "tap", "key": "KeyE", "x": 0.82, "y": 0.64 },
//!     { "type": "joystick", "x": 0.15, "y": 0.72, "r": 0.08,
//!       "keys": { "up": "KeyW", "left": "KeyA", "down": "KeyS", "right": "KeyD" } } ] }
//! ```
//!
//! Positions are fractions of the phone's screen (or the app window's) in
//! that orientation, so they hold at any size. A file is data only, and is
//! checked whole before it's used: one bad number and it's refused.

use serde::{Deserialize, Serialize};

use super::keys;

/// The only format there is so far.
pub const FORMAT: u32 = 1;
/// Items in one profile, at most.
pub const MAX_ITEMS: usize = 64;
/// A profile's file, at most.
pub const MAX_FILE_BYTES: usize = 64 * 1024;
/// A profile's name, at most (characters).
pub const MAX_NAME_CHARS: usize = 64;
/// The key that turns mapping on and off, unless a profile says otherwise:
/// rarely used in games, and QtScrcpy's habit.
pub const DEFAULT_SWITCH_KEY: &str = "Backquote";
/// A joystick's reach, at most: half the screen's width.
pub const MAX_RADIUS: f32 = 0.5;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Orientation {
    Landscape,
    Portrait,
}

impl Orientation {
    pub fn of(landscape: bool) -> Self {
        if landscape { Orientation::Landscape } else { Orientation::Portrait }
    }

    pub fn name(self) -> &'static str {
        match self {
            Orientation::Landscape => "landscape",
            Orientation::Portrait => "portrait",
        }
    }
}

/// The four keys of a joystick. Empty: not set yet.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StickKeys {
    #[serde(default)]
    pub up: String,
    #[serde(default)]
    pub left: String,
    #[serde(default)]
    pub down: String,
    #[serde(default)]
    pub right: String,
}

impl Default for StickKeys {
    /// W, A, S and D, where they sit on a US keyboard.
    fn default() -> Self {
        StickKeys { up: "KeyW".into(), left: "KeyA".into(), down: "KeyS".into(), right: "KeyD".into() }
    }
}

impl StickKeys {
    /// Up, left, down, right.
    pub fn all(&self) -> [&str; 4] {
        [self.up.as_str(), self.left.as_str(), self.down.as_str(), self.right.as_str()]
    }
}

/// One thing on the picture a key drives. A key left empty isn't set yet.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum Item {
    /// The key holds a finger on the spot while it's down.
    Tap {
        #[serde(default)]
        key: String,
        x: f32,
        y: f32,
    },
    /// Four keys move a finger around a stick centred on (`x`, `y`), `r`
    /// of the screen's width away at most.
    Joystick {
        x: f32,
        y: f32,
        r: f32,
        #[serde(default)]
        keys: StickKeys,
    },
}

impl Item {
    /// The keys it listens to that are set.
    pub fn keys(&self) -> Vec<&str> {
        let all = match self {
            Item::Tap { key, .. } => vec![key.as_str()],
            Item::Joystick { keys, .. } => keys.all().to_vec(),
        };
        all.into_iter().filter(|k| !k.is_empty()).collect()
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Profile {
    pub format: u32,
    pub name: String,
    /// The app it's for (package name): picked when that app opens in a
    /// window of its own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub app: Option<String>,
    /// The phone's orientation when it was made; it works only in that one.
    pub orientation: Orientation,
    #[serde(default = "default_switch_key")]
    pub switch_key: String,
    #[serde(default)]
    pub items: Vec<Item>,
}

fn default_switch_key() -> String {
    DEFAULT_SWITCH_KEY.to_owned()
}

/// Why a file isn't a profile. The user only reads that it can't be read;
/// the reason goes to the log.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Invalid {
    TooBig,
    NotJson(String),
    Format(u32),
    Name,
    App,
    SwitchKey,
    TooManyItems,
    Position(usize),
    Key(usize),
}

impl std::fmt::Display for Invalid {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Invalid::TooBig => write!(f, "bigger than {MAX_FILE_BYTES} bytes"),
            Invalid::NotJson(e) => write!(f, "not a profile: {e}"),
            Invalid::Format(n) => write!(f, "format {n}"),
            Invalid::Name => f.write_str("bad name"),
            Invalid::App => f.write_str("bad app"),
            Invalid::SwitchKey => f.write_str("bad switch key"),
            Invalid::TooManyItems => write!(f, "more than {MAX_ITEMS} items"),
            Invalid::Position(i) => write!(f, "item {i} is off the screen"),
            Invalid::Key(i) => write!(f, "item {i} has an unknown key"),
        }
    }
}

impl Profile {
    /// A new, empty profile.
    pub fn new(name: &str, app: Option<String>, orientation: Orientation) -> Self {
        Profile {
            format: FORMAT,
            name: clean_name(name),
            app,
            orientation,
            switch_key: default_switch_key(),
            items: Vec::new(),
        }
    }

    /// Reads and checks a profile file's bytes.
    pub fn parse(bytes: &[u8]) -> Result<Self, Invalid> {
        if bytes.len() > MAX_FILE_BYTES {
            return Err(Invalid::TooBig);
        }
        let profile: Profile = serde_json::from_slice(bytes).map_err(|e| Invalid::NotJson(e.to_string()))?;
        profile.check()?;
        Ok(profile)
    }

    /// The file's bytes: readable JSON, as people share it.
    pub fn to_json(&self) -> Vec<u8> {
        let mut out = serde_json::to_vec_pretty(self).unwrap_or_default();
        out.push(b'\n');
        out
    }

    /// Whether it's a profile this version can use.
    pub fn check(&self) -> Result<(), Invalid> {
        if self.format != FORMAT {
            return Err(Invalid::Format(self.format));
        }
        let name = self.name.trim();
        if name.is_empty() || name.chars().count() > MAX_NAME_CHARS || name.chars().any(char::is_control) {
            return Err(Invalid::Name);
        }
        if self.app.as_deref().is_some_and(|app| !nectarlink_core::is_package_name(app)) {
            return Err(Invalid::App);
        }
        if keys::is_button(&self.switch_key) || !keys::is_known(&self.switch_key) {
            return Err(Invalid::SwitchKey);
        }
        if self.items.len() > MAX_ITEMS {
            return Err(Invalid::TooManyItems);
        }
        let on_screen = |v: f32| v.is_finite() && (0.0..=1.0).contains(&v);
        for (i, item) in self.items.iter().enumerate() {
            let placed = match item {
                Item::Tap { x, y, .. } => on_screen(*x) && on_screen(*y),
                Item::Joystick { x, y, r, .. } => {
                    on_screen(*x) && on_screen(*y) && r.is_finite() && *r > 0.0 && *r <= MAX_RADIUS
                }
            };
            if !placed {
                return Err(Invalid::Position(i));
            }
            if item.keys().iter().any(|k| !keys::is_known(k) || *k == self.switch_key) {
                return Err(Invalid::Key(i));
            }
        }
        Ok(())
    }
}

/// A name as a profile keeps it: trimmed, without control characters, at
/// most [`MAX_NAME_CHARS`] characters.
pub fn clean_name(name: &str) -> String {
    name.chars().filter(|c| !c.is_control()).collect::<String>().trim().chars().take(MAX_NAME_CHARS).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const WILD: &str = r#"{
        "format": 1,
        "name": "Wild Rift",
        "app": "com.riotgames.league.wildrift",
        "orientation": "landscape",
        "switch_key": "Backquote",
        "items": [
            { "type": "tap", "key": "KeyE", "x": 0.82, "y": 0.64 },
            { "type": "joystick", "x": 0.15, "y": 0.72, "r": 0.08,
              "keys": { "up": "KeyW", "left": "KeyA", "down": "KeyS", "right": "KeyD" } },
            { "type": "tap", "key": "MouseMiddle", "x": 0.9, "y": 0.55 }
        ]
    }"#;

    fn with(edit: impl FnOnce(&mut serde_json::Value)) -> Vec<u8> {
        let mut v: serde_json::Value = serde_json::from_str(WILD).unwrap();
        edit(&mut v);
        serde_json::to_vec(&v).unwrap()
    }

    #[test]
    fn a_shared_profile_reads_and_writes_back_the_same() {
        let p = Profile::parse(WILD.as_bytes()).unwrap();
        assert_eq!(p.name, "Wild Rift");
        assert_eq!(p.app.as_deref(), Some("com.riotgames.league.wildrift"));
        assert_eq!(p.orientation, Orientation::Landscape);
        assert_eq!(p.items.len(), 3);
        assert_eq!(p.items[0], Item::Tap { key: "KeyE".into(), x: 0.82, y: 0.64 });
        assert_eq!(p.items[1].keys(), vec!["KeyW", "KeyA", "KeyS", "KeyD"]);
        assert_eq!(Profile::parse(&p.to_json()).unwrap(), p);
    }

    #[test]
    fn what_a_file_may_leave_out_has_its_default() {
        let p = Profile::parse(
            br#"{ "format": 1, "name": "Mine", "orientation": "portrait",
                  "items": [ { "type": "tap", "x": 0.5, "y": 0.5 },
                             { "type": "joystick", "x": 0.2, "y": 0.8, "r": 0.1 } ],
                  "something_newer": true }"#,
        )
        .unwrap();
        assert_eq!(p.switch_key, DEFAULT_SWITCH_KEY);
        assert_eq!(p.app, None);
        // A tap whose key isn't set yet listens to nothing; a joystick starts on WASD.
        assert!(p.items[0].keys().is_empty());
        assert_eq!(p.items[1], Item::Joystick { x: 0.2, y: 0.8, r: 0.1, keys: StickKeys::default() });
        // An app left out stays out of the file.
        assert!(!String::from_utf8(p.to_json()).unwrap().contains("\"app\""));
    }

    #[test]
    fn a_bad_file_is_refused_whole() {
        let refused = |bytes: Vec<u8>| Profile::parse(&bytes).unwrap_err();
        assert_eq!(refused(with(|v| v["format"] = 2.into())), Invalid::Format(2));
        assert_eq!(refused(with(|v| v["name"] = "   ".into())), Invalid::Name);
        assert_eq!(refused(with(|v| v["name"] = "a".repeat(65).into())), Invalid::Name);
        assert_eq!(refused(with(|v| v["name"] = "two\nlines".into())), Invalid::Name);
        assert_eq!(refused(with(|v| v["app"] = "not a package".into())), Invalid::App);
        assert_eq!(refused(with(|v| v["switch_key"] = "KeyÄ".into())), Invalid::SwitchKey);
        assert_eq!(refused(with(|v| v["switch_key"] = "MouseRight".into())), Invalid::SwitchKey);
        assert_eq!(refused(with(|v| v["items"][0]["x"] = 1.5.into())), Invalid::Position(0));
        assert_eq!(refused(with(|v| v["items"][0]["y"] = (-0.1).into())), Invalid::Position(0));
        assert_eq!(refused(with(|v| v["items"][1]["r"] = 0.0.into())), Invalid::Position(1));
        assert_eq!(refused(with(|v| v["items"][1]["r"] = 0.6.into())), Invalid::Position(1));
        assert_eq!(refused(with(|v| v["items"][0]["key"] = "KeyÄ".into())), Invalid::Key(0));
        assert_eq!(refused(with(|v| v["items"][1]["keys"]["up"] = "Up".into())), Invalid::Key(1));
        // The switch key can't also be a finger.
        assert_eq!(refused(with(|v| v["items"][0]["key"] = "Backquote".into())), Invalid::Key(0));
        assert!(matches!(refused(with(|v| v["items"][0]["type"] = "macro".into())), Invalid::NotJson(_)));
        assert!(matches!(refused(with(|v| v["items"][0]["x"] = "left".into())), Invalid::NotJson(_)));
        assert!(matches!(refused(b"[1, 2, 3]".to_vec()), Invalid::NotJson(_)));
        assert!(matches!(refused(b"\xff\xfe".to_vec()), Invalid::NotJson(_)));

        let many = with(|v| {
            let tap = v["items"][0].clone();
            v["items"] = serde_json::Value::Array(vec![tap; MAX_ITEMS + 1]);
        });
        assert_eq!(refused(many), Invalid::TooManyItems);
        let mut big = WILD.as_bytes().to_vec();
        big.resize(MAX_FILE_BYTES + 1, b' ');
        assert_eq!(refused(big), Invalid::TooBig);
        // Up to the limits is fine.
        let enough = with(|v| {
            let tap = v["items"][0].clone();
            v["items"] = serde_json::Value::Array(vec![tap; MAX_ITEMS]);
        });
        assert!(Profile::parse(&enough).is_ok());
    }

    #[test]
    fn names_are_kept_tidy() {
        assert_eq!(clean_name("  Wild\tRift \n"), "WildRift");
        assert_eq!(clean_name(&"é".repeat(80)).chars().count(), MAX_NAME_CHARS);
        assert_eq!(Profile::new(" Game ", None, Orientation::Portrait).name, "Game");
    }
}
