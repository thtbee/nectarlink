// SPDX-License-Identifier: MPL-2.0

use nectarlink_core as core;

use crate::{NectarlinkError, Result};

/// One pointer or key action on an armed consent-prompt session. No text and
/// no modifiers: a consent prompt needs neither.
#[derive(Debug, Clone, PartialEq, uniffi::Enum)]
pub enum SecureDesktopInputEvent {
    MoveRel {
        dx: f32,
        dy: f32,
    },
    MoveAbs {
        x: f32,
        y: f32,
    },
    /// `button` is `left`, `right` or `middle`; `action` is `down`, `up` or `click`.
    Button {
        button: String,
        action: String,
    },
    Scroll {
        dx: f32,
        dy: f32,
    },
    /// A tap at `x`, `y` (`0.0..=1.0`): the move and the click in one record.
    Tap {
        x: f32,
        y: f32,
        button: String,
    },
    /// A scroll at `x`, `y`, in one record.
    ScrollAt {
        x: f32,
        y: f32,
        dx: f32,
        dy: f32,
    },
    /// `tab`, `enter`, `escape`, `space`, `left`, `right`, `up` or `down`.
    Key {
        key: String,
    },
}

fn prompt_button(name: &str) -> Option<core::MouseButton> {
    match name {
        "left" => Some(core::MouseButton::Left),
        "right" => Some(core::MouseButton::Right),
        "middle" => Some(core::MouseButton::Middle),
        _ => None,
    }
}

impl SecureDesktopInputEvent {
    pub(crate) fn try_into_core(self) -> Result<core::SdInput> {
        let invalid =
            |what: &str| NectarlinkError::Internal { reason: format!("invalid secure-desktop {what}") };
        let input = match self {
            SecureDesktopInputEvent::MoveRel { dx, dy } => core::SdInput::MoveRel { dx, dy },
            SecureDesktopInputEvent::MoveAbs { x, y } => core::SdInput::MoveAbs { x, y },
            SecureDesktopInputEvent::Button { button, action } => {
                let button = prompt_button(&button).ok_or_else(|| invalid("mouse button"))?;
                let action = match action.as_str() {
                    "down" => core::ButtonAction::Down,
                    "up" => core::ButtonAction::Up,
                    "click" => core::ButtonAction::Click,
                    _ => return Err(invalid("button action")),
                };
                core::SdInput::Button { button, action }
            }
            SecureDesktopInputEvent::Scroll { dx, dy } => core::SdInput::Scroll { dx, dy },
            SecureDesktopInputEvent::Tap { x, y, button } => core::SdInput::Tap {
                x,
                y,
                button: prompt_button(&button).ok_or_else(|| invalid("mouse button"))?,
            },
            SecureDesktopInputEvent::ScrollAt { x, y, dx, dy } => core::SdInput::ScrollAt { x, y, dx, dy },
            SecureDesktopInputEvent::Key { key } => core::SdInput::Key { key },
        };
        if input.is_valid() { Ok(input) } else { Err(invalid("input")) }
    }
}
