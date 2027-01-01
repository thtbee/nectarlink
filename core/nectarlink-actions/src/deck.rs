// SPDX-License-Identifier: MPL-2.0
//! What pressing one of the user's Deck tiles would do, so the gateway can
//! treat the tiles that run commands or turn the PC off the way it treats
//! those things on their own: asked about every time, behind the same
//! permissions as on the phone.

use nectarlink_core::DeckAction;

use crate::untrusted;

/// One of this PC's Deck tiles, as the gateway checks it before an agent
/// presses it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeckTile {
    /// The name the user gave it.
    pub label: String,
    pub action: DeckAction,
}

/// What a tile does that the gateway asks about every time.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TileEffects {
    /// It runs a command, on its own or as a step of a macro or toggle.
    pub runs_command: bool,
    pub shuts_down: bool,
    pub restarts: bool,
    /// It types a text the user keeps in it, into whatever has the cursor.
    pub types_text: bool,
}

/// What a tile does, as far as the confirmation window says so.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Does {
    ShutsDown,
    RunsCommand,
    /// A macro or toggle with a command among its steps.
    RunsSteps,
    TypesText,
    /// A group of a phone's apps, in windows on this PC.
    OpensPhoneApps,
    /// A program or an address.
    Opens(String),
    /// Keys, like `Ctrl+Alt+K`.
    Presses(String),
}

impl TileEffects {
    pub fn of(action: &DeckAction) -> TileEffects {
        // Macros and toggles can't hold a restart or shut down today
        // (`DeckAction::fits_in_macro`); looking inside them anyway keeps a
        // hand-edited deck.json from changing what is asked.
        let all = flatten(action);
        TileEffects {
            runs_command: action.requires_commands_toggle(),
            shuts_down: all.iter().any(|a| matches!(a, DeckAction::ShutDownPc)),
            restarts: all.iter().any(|a| matches!(a, DeckAction::RestartPc)),
            types_text: all.iter().any(|a| matches!(a, DeckAction::TypeText { .. })),
        }
    }

    /// Whether the user is asked each time, whatever "Always allow" says.
    pub fn always_ask(self) -> bool {
        self.runs_command || self.shuts_down || self.restarts || self.types_text
    }
}

/// The commands a tile runs, in order, from its macro steps or toggle sides too.
pub fn commands(action: &DeckAction) -> Vec<&str> {
    flatten(action)
        .into_iter()
        .filter_map(|a| match a {
            DeckAction::RunCommand { command } => Some(command.as_str()),
            _ => None,
        })
        .collect()
}

/// What the window says `action` does, each thing once: everything that reaches beyond this
/// PC's sound, media and windows.
pub fn does(action: &DeckAction) -> Vec<Does> {
    let effects = TileEffects::of(action);
    let mut out = Vec::new();
    if effects.shuts_down {
        out.push(Does::ShutsDown);
    } else if effects.runs_command {
        let alone = matches!(action, DeckAction::RunCommand { .. });
        out.push(if alone { Does::RunsCommand } else { Does::RunsSteps });
    }
    for step in flatten(action) {
        let does = match step {
            DeckAction::TypeText { .. } => Does::TypesText,
            DeckAction::AppGroup { .. } => Does::OpensPhoneApps,
            DeckAction::LaunchApp { path } => Does::Opens(untrusted::spelled_out(path)),
            DeckAction::OpenUrl { url } => Does::Opens(untrusted::spelled_out(url)),
            DeckAction::Shortcut { key, mods } => {
                let keys = mods.iter().map(|m| format!("{m:?}")).chain([untrusted::clean(key, 40)]);
                Does::Presses(keys.collect::<Vec<_>>().join("+"))
            }
            _ => continue,
        };
        if !out.contains(&does) {
            out.push(does);
        }
    }
    out
}

/// The confirmation window's lines for pressing `tile`, in English: its name,
/// what it does ([`does`]), and the commands it runs. The desktop app shows
/// its own translation of the same lines.
pub fn details(tile: &DeckTile) -> Vec<(String, String)> {
    let mut lines = vec![("Tile".to_owned(), shown_label(&tile.label))];
    for does in does(&tile.action) {
        let does = match does {
            Does::ShutsDown => "Shuts down the PC".to_owned(),
            Does::RunsCommand => "Runs a command".to_owned(),
            Does::RunsSteps => "Runs steps that include a command".to_owned(),
            Does::TypesText => "Types text".to_owned(),
            Does::OpensPhoneApps => "Opens apps from the phone".to_owned(),
            Does::Opens(what) => format!("Opens {what}"),
            Does::Presses(keys) => format!("Presses {keys}"),
        };
        lines.push(("Does".to_owned(), does));
    }
    if let Some(commands) = shown_commands(&tile.action) {
        lines.push(("Command".to_owned(), commands));
    }
    lines
}

/// The tile's name as the window shows it.
pub fn shown_label(label: &str) -> String {
    untrusted::clean(label, 80)
}

/// The tile's commands as the window shows them, one per line, if it runs any.
pub fn shown_commands(action: &DeckAction) -> Option<String> {
    let commands = commands(action);
    (!commands.is_empty())
        .then(|| commands.iter().map(|c| untrusted::clean(c, 2_000)).collect::<Vec<_>>().join("\n"))
}

/// `action` and every action inside it, in order.
fn flatten(action: &DeckAction) -> Vec<&DeckAction> {
    let mut out = vec![action];
    match action {
        DeckAction::Macro { steps } => out.extend(steps.iter().flat_map(|s| flatten(&s.action))),
        DeckAction::Toggle { on, off } => {
            out.extend(flatten(on));
            out.extend(flatten(off));
        }
        _ => {}
    }
    out
}

#[cfg(test)]
mod tests {
    use nectarlink_core::MacroStep;

    use super::*;

    fn command(c: &str) -> DeckAction {
        DeckAction::RunCommand { command: c.into() }
    }

    fn tile(label: &str, action: DeckAction) -> DeckTile {
        DeckTile { label: label.into(), action }
    }

    #[test]
    fn plain_tiles_are_not_asked_about_every_time() {
        for action in [
            DeckAction::MediaPlayPause,
            DeckAction::VolumeUp,
            DeckAction::LockPc,
            DeckAction::OpenUrl { url: "https://example.com".into() },
            DeckAction::Toggle {
                on: Box::new(DeckAction::VolumeMute),
                off: Box::new(DeckAction::VolumeMute),
            },
        ] {
            assert_eq!(TileEffects::of(&action), TileEffects::default());
            assert!(!TileEffects::of(&action).always_ask());
        }
    }

    #[test]
    fn commands_shut_down_and_restart_are_asked_about_every_time() {
        let run = TileEffects::of(&command("backup.bat"));
        assert!(run.runs_command && run.always_ask());
        let off = TileEffects::of(&DeckAction::ShutDownPc);
        assert!(off.shuts_down && !off.runs_command && off.always_ask());
        let restart = TileEffects::of(&DeckAction::RestartPc);
        assert!(restart.restarts && restart.always_ask());
    }

    #[test]
    fn a_command_inside_a_macro_or_toggle_counts() {
        let steps = vec![
            MacroStep { action: DeckAction::VolumeMute, delay_ms: 0 },
            MacroStep { action: command("first"), delay_ms: 100 },
            MacroStep { action: command("second"), delay_ms: 0 },
        ];
        let mac = DeckAction::Macro { steps };
        assert!(TileEffects::of(&mac).runs_command);
        assert_eq!(commands(&mac), ["first", "second"]);
        let toggle = DeckAction::Toggle { on: Box::new(DeckAction::MicMute), off: Box::new(command("off")) };
        assert!(TileEffects::of(&toggle).runs_command);
        assert_eq!(commands(&toggle), ["off"]);
        // Not a valid deck.json, but it would still be asked about.
        let odd =
            DeckAction::Macro { steps: vec![MacroStep { action: DeckAction::ShutDownPc, delay_ms: 0 }] };
        assert!(TileEffects::of(&odd).shuts_down);
    }

    #[test]
    fn the_window_shows_the_name_what_it_does_and_the_command() {
        assert_eq!(
            details(&tile("Back up", command("robocopy C:\\a D:\\a"))),
            [
                ("Tile".to_owned(), "Back up".to_owned()),
                ("Does".to_owned(), "Runs a command".to_owned()),
                ("Command".to_owned(), "robocopy C:\\a D:\\a".to_owned()),
            ]
        );
        assert_eq!(
            details(&tile("Night", DeckAction::ShutDownPc)),
            [("Tile".to_owned(), "Night".to_owned()), ("Does".to_owned(), "Shuts down the PC".to_owned())]
        );
        let toggle =
            DeckAction::Toggle { on: Box::new(command("vpn up")), off: Box::new(command("vpn down")) };
        assert_eq!(
            details(&tile("VPN", toggle)),
            [
                ("Tile".to_owned(), "VPN".to_owned()),
                ("Does".to_owned(), "Runs steps that include a command".to_owned()),
                ("Command".to_owned(), "vpn up\nvpn down".to_owned()),
            ]
        );
        let steps = vec![
            MacroStep { action: DeckAction::LaunchApp { path: "C:\\a.exe".into() }, delay_ms: 0 },
            MacroStep { action: DeckAction::TypeText { text: "secret".into() }, delay_ms: 0 },
        ];
        let typing = tile("Sign in", DeckAction::Macro { steps });
        let shown = |does: &str| ("Does".to_owned(), does.to_owned());
        assert_eq!(details(&typing)[1..], [shown("Opens C:\\a.exe"), shown("Types text")]);
        assert!(TileEffects::of(&typing.action).always_ask(), "what it types can be read by the agent");
        assert_eq!(
            details(&tile("Updates", DeckAction::AppGroup { group: "g-1".into() }))[1..],
            [shown("Opens apps from the phone")]
        );
        assert_eq!(
            details(&tile("Play\u{202E}", DeckAction::MediaPlayPause)),
            [("Tile".to_owned(), "Play".to_owned())],
            "a plain tile shows its cleaned name only"
        );
    }
}
