// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Accents typed with a dead key (the Greek tone, ´ ` ^ ¨ ~ on many layouts)
//! while the PC's mouse is on another device: the key itself types nothing,
//! and the letter after it carries the accent (#1450). The keyboard layout
//! does the composing; [`Accents`] keeps the keys it has to see together.

/// A key press, with what was held.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Stroke {
    pub code: u16,
    pub scan: u16,
    pub shift: bool,
    pub ctrl: bool,
    pub alt: bool,
    pub caps: bool,
}

/// What the last of some keys, pressed one after the other, does on a layout.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Typed {
    /// It types nothing on this layout, and an accent before it still waits.
    Nothing,
    /// An accent that waits for the next key.
    Waits,
    /// This text, with the accents before it.
    Text(String),
}

/// No layout stacks more accents than this on a letter.
const MOST: usize = 4;

/// The dead keys that wait for the key they go on.
#[derive(Debug, Default)]
pub struct Accents {
    waiting: Vec<Stroke>,
    /// The layout they were pressed on, as the platform numbers it.
    layout: isize,
}

impl Accents {
    /// `stroke` on `layout`: the text to type now, if any. `type_on` says what
    /// the last of the keys it's given does, pressed after the others.
    pub fn key(
        &mut self,
        layout: isize,
        stroke: Stroke,
        type_on: impl FnOnce(&[Stroke]) -> Typed,
    ) -> Option<String> {
        if self.layout != layout {
            self.layout = layout;
            self.waiting.clear();
        }
        self.waiting.push(stroke);
        match type_on(&self.waiting) {
            Typed::Waits => {
                if self.waiting.len() > MOST {
                    self.waiting.clear();
                }
                None
            }
            Typed::Nothing => {
                self.waiting.pop();
                // With Ctrl or Alt it was a shortcut.
                if stroke.ctrl || stroke.alt {
                    self.waiting.clear();
                }
                None
            }
            Typed::Text(text) => {
                self.waiting.clear();
                (!text.is_empty() && !text.chars().any(char::is_control)).then_some(text)
            }
        }
    }

    /// Something else came in between (Esc, Backspace, an arrow, a shortcut):
    /// an accent that waits is dropped.
    pub fn forget(&mut self) {
        self.waiting.clear();
    }

    /// Whether an accent waits for its letter.
    pub fn any_waiting(&self) -> bool {
        !self.waiting.is_empty()
    }
}
