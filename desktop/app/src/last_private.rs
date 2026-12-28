// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! The last password or code NectarLink put on the clipboard. A tool that pastes something
//! puts what was there before back afterwards, without its mark: that isn't a copy to send,
//! however much was copied in between.

use std::{
    hash::{DefaultHasher, Hash, Hasher},
    sync::Mutex,
};

/// Its hash. The text itself isn't kept.
static LAST: Mutex<Option<u64>> = Mutex::new(None);

/// NectarLink puts `text` on the clipboard, marked private. An empty one is how it's
/// cleared, and says nothing.
pub fn note(text: &str) {
    if !text.is_empty() {
        *LAST.lock().unwrap_or_else(|e| e.into_inner()) = Some(print(text));
    }
}

/// Whether `text` is the last one.
pub fn is(text: &str) -> bool {
    is_same(*LAST.lock().unwrap_or_else(|e| e.into_inner()), text)
}

fn is_same(last: Option<u64>, text: &str) -> bool {
    last == Some(print(text))
}

fn print(text: &str) -> u64 {
    let mut hasher = DefaultHasher::new();
    // Windows apps write their own line ends.
    text.replace("\r\n", "\n").hash(&mut hasher);
    hasher.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_password_put_back_by_another_app_is_known_whatever_its_line_ends() {
        let last = Some(print("hunter2\n"));
        assert!(is_same(last, "hunter2\r\n"));
        assert!(!is_same(last, "hunter3\n"));
        assert!(!is_same(None, ""), "nothing was written yet");
    }
}
