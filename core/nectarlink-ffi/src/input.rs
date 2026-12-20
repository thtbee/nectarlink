// SPDX-License-Identifier: MPL-2.0

use nectarlink_core as core;

/// Input from a paired phone using this device as its touchpad and keyboard
/// target (#651): the part of `remote.input` an Android device takes.
#[derive(Clone, PartialEq, uniffi::Enum)]
pub enum DeviceInput {
    /// Relative pointer motion in logical pixels (`dx` right, `dy` down).
    Move { dx: f32, dy: f32 },
    /// `button`: "left", "right" or "middle"; `action`: "down", "up" or "click".
    Button { button: String, action: String },
    /// Wheel notches (`dx` right, `dy` vertical, positive down).
    Scroll { dx: f32, dy: f32 },
    /// Typed Unicode text.
    Text { text: String },
    /// A named key (`remote_keys`) with modifiers ("ctrl", "alt", "shift", "win").
    Key { key: String, mods: Vec<String> },
}

/// Never prints typed text (protocol v0 §11).
impl std::fmt::Debug for DeviceInput {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            DeviceInput::Move { .. } => f.write_str("Move"),
            DeviceInput::Button { button, action } => write!(f, "Button({button} {action})"),
            DeviceInput::Scroll { .. } => f.write_str("Scroll"),
            DeviceInput::Text { text } => write!(f, "Text({} bytes)", text.len()),
            DeviceInput::Key { key, mods } => write!(f, "Key({key} {mods:?})"),
        }
    }
}

impl DeviceInput {
    /// The FFI form of `input`, or `None` for what only a PC takes (slides,
    /// the laser, a game controller, touchpad gestures).
    pub(super) fn from_core(input: core::RemoteInput) -> Option<Self> {
        Some(match input {
            core::RemoteInput::Move { dx, dy } => DeviceInput::Move { dx, dy },
            core::RemoteInput::Button { button, action } => DeviceInput::Button {
                button: match button {
                    core::MouseButton::Left => "left",
                    core::MouseButton::Right => "right",
                    core::MouseButton::Middle => "middle",
                }
                .into(),
                action: match action {
                    core::ButtonAction::Down => "down",
                    core::ButtonAction::Up => "up",
                    core::ButtonAction::Click => "click",
                }
                .into(),
            },
            core::RemoteInput::Scroll { dx, dy } => DeviceInput::Scroll { dx, dy },
            core::RemoteInput::Text { text } => DeviceInput::Text { text },
            core::RemoteInput::Key { key, mods } => DeviceInput::Key {
                key,
                mods: mods
                    .into_iter()
                    .map(|m| {
                        match m {
                            core::KeyMod::Ctrl => "ctrl",
                            core::KeyMod::Alt => "alt",
                            core::KeyMod::Shift => "shift",
                            core::KeyMod::Win => "win",
                        }
                        .to_owned()
                    })
                    .collect(),
            },
            _ => return None,
        })
    }
}
