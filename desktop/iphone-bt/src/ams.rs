// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! The Apple Media Service's bytes: what the iPhone's player shows
//! ([`update`]), which commands it takes ([`commands`]), and what to write to
//! follow it ([`WATCH`]) and to steer it.

/// What can be told to a player.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[repr(u8)]
pub enum Command {
    Play = 0,
    Pause = 1,
    PlayPause = 2,
    Next = 3,
    Previous = 4,
    VolumeUp = 5,
    VolumeDown = 6,
    SkipForward = 9,
    SkipBackward = 10,
}

impl Command {
    const ALL: [Command; 9] = [
        Command::Play,
        Command::Pause,
        Command::PlayPause,
        Command::Next,
        Command::Previous,
        Command::VolumeUp,
        Command::VolumeDown,
        Command::SkipForward,
        Command::SkipBackward,
    ];
}

/// The commands in a Remote Command value; ones this has no use for (repeat,
/// shuffle, like) are left out: what they changed can't be read back.
pub fn commands(value: &[u8]) -> Vec<Command> {
    Command::ALL.into_iter().filter(|c| value.contains(&(*c as u8))).collect()
}

/// A value the iPhone keeps this PC posted on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Field {
    App,
    Playback,
    Volume,
    Artist,
    Album,
    Title,
    Duration,
}

impl Field {
    /// Its entity and attribute numbers.
    pub const fn ids(self) -> [u8; 2] {
        match self {
            Field::App => [0, 0],
            Field::Playback => [0, 1],
            Field::Volume => [0, 2],
            Field::Artist => [2, 0],
            Field::Album => [2, 1],
            Field::Title => [2, 2],
            Field::Duration => [2, 3],
        }
    }

    fn from_ids(entity: u8, attribute: u8) -> Option<Field> {
        const ALL: [Field; 7] = [
            Field::App,
            Field::Playback,
            Field::Volume,
            Field::Artist,
            Field::Album,
            Field::Title,
            Field::Duration,
        ];
        ALL.into_iter().find(|f| f.ids() == [entity, attribute])
    }
}

/// What to write to Entity Update to follow every [`Field`]: the player's,
/// then the track's.
pub const WATCH: [&[u8]; 2] = [&[0, 0, 1, 2], &[2, 0, 1, 2, 3]];

/// One Entity Update value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Update {
    pub field: Field,
    /// Only its beginning fit: the rest can be read from Entity Attribute.
    pub truncated: bool,
    pub value: String,
}

/// Reads an Entity Update value. `None` for one that is too short or about
/// something nobody asked for.
pub fn update(value: &[u8]) -> Option<Update> {
    let [entity, attribute, flags, rest @ ..] = value else { return None };
    let field = Field::from_ids(*entity, *attribute)?;
    Some(Update { field, truncated: flags & 1 != 0, value: crate::text(rest) })
}

/// How it plays: `state,rate,elapsed`.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Playback {
    pub playing: bool,
    pub rate: f64,
    /// Seconds into the track when the iPhone sent it.
    pub elapsed: Option<f64>,
}

/// Reads a [`Field::Playback`] value. An iPhone whose numbers have a comma
/// (`1,1,0,63,5`) is understood too.
pub fn playback(value: &str) -> Option<Playback> {
    let parts: Vec<&str> = value.split(',').map(str::trim).collect();
    let state: u8 = parts.first()?.parse().ok()?;
    let (rate, elapsed) = match parts[1..] {
        [] => (None, None),
        [rate] => (number(rate), None),
        [rate, elapsed] => (number(rate), number(elapsed)),
        [rate, elapsed, part] => (number(rate), number(&format!("{elapsed}.{part}"))),
        [rate, part, elapsed, elapsed_part, ..] => {
            (number(&format!("{rate}.{part}")), number(&format!("{elapsed}.{elapsed_part}")))
        }
    };
    // Rewinding and fast forwarding move on as well.
    let playing = matches!(state, 1..=3);
    Some(Playback { playing, rate: rate.unwrap_or(if playing { 1.0 } else { 0.0 }), elapsed })
}

/// A number an iPhone wrote: finite and not negative, or none.
pub fn number(text: &str) -> Option<f64> {
    text.trim().replace(',', ".").parse::<f64>().ok().filter(|n| n.is_finite() && *n >= 0.0)
}

/// The errors AMS answers with.
pub mod error {
    /// Written before listening to Entity Update.
    pub const INVALID_STATE: u8 = 0xA0;
    pub const INVALID_COMMAND: u8 = 0xA1;
    /// There's nothing in it.
    pub const ABSENT_ATTRIBUTE: u8 = 0xA2;
}
