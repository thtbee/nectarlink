// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Keeps letters typed on the PC in order on the phone (#1645). A plain letter
//! is a key press there; anything else goes through the phone's clipboard and
//! a paste, which is slower. An input method that rewrites a syllable
//! (Vietnamese Telex) sends Backspaces and several accented letters within a
//! few milliseconds: a second paste could replace the clipboard before the app
//! had read the first, and a plain letter could overtake it. So accented text
//! waits a moment for what comes with it and goes as one piece. It waits in
//! the one queue all input goes through, so a click, a key or another window
//! sends it first and nothing passes it. Works with phone apps from before it.

use super::*;
use nectarlink_core::{MIRROR_MAX_TEXT_BYTES, MirrorInput};

/// How long accented text waits, from its first letter.
const HOLD: Duration = Duration::from_millis(30);
/// How long after accented text a plain letter still waits for what follows,
/// as the phone may be pasting.
const SETTLE: Duration = Duration::from_millis(120);
/// More than this at once wasn't typed: it's a paste, and goes as it is.
const TYPED_BYTES: usize = 64;

#[derive(Default)]
pub(super) struct Typed {
    /// Text waiting for more: its window, the text, and when it goes.
    held: Option<(Window, String, Instant)>,
    /// Where accented text went last, and when.
    sent: Option<(Window, Instant)>,
}

impl Typed {
    /// When the text waiting has to go, if there is any.
    pub(super) fn due(&self) -> Option<Instant> {
        self.held.as_ref().map(|(_, _, due)| *due)
    }

    /// The text waiting, which goes now.
    pub(super) fn flush(&mut self, now: Instant) -> Option<(Window, MirrorInput)> {
        let (window, text, _) = self.held.take()?;
        self.sent = Some((window, now));
        Some((window, MirrorInput::Text { text }))
    }

    /// Takes `input` for `window`; what goes to the phone now, in order.
    pub(super) fn take(
        &mut self,
        window: Window,
        input: MirrorInput,
        now: Instant,
    ) -> Vec<(Window, MirrorInput)> {
        let text = match input {
            MirrorInput::Text { text } if is_typed(&text) => text,
            other => return self.flush(now).into_iter().chain([(window, other)]).collect(),
        };
        if let Some((held_for, held, _)) = &mut self.held
            && *held_for == window
            && held.len() + text.len() <= MIRROR_MAX_TEXT_BYTES
        {
            held.push_str(&text);
            return Vec::new();
        }
        let mut out: Vec<_> = self.flush(now).into_iter().collect();
        let settling =
            self.sent.is_some_and(|(at, when)| at == window && now.saturating_duration_since(when) < SETTLE);
        if settling || !text.is_ascii() {
            self.held = Some((window, text, now + HOLD));
        } else {
            out.push((window, MirrorInput::Text { text }));
        }
        out
    }
}

/// Whether `text` was typed, by a key or an input method: a few letters, and no
/// line break, which is a key of its own on the phone.
fn is_typed(text: &str) -> bool {
    !text.is_empty() && text.len() <= TYPED_BYTES && !text.contains(char::is_control)
}

#[cfg(test)]
mod tests {
    use super::*;
    use nectarlink_core::TouchAction;

    fn window(session: u32) -> Window {
        Window { device: DeviceId([7; 32]), session }
    }

    fn text(text: &str) -> MirrorInput {
        MirrorInput::Text { text: text.into() }
    }

    fn key(key: &str) -> MirrorInput {
        MirrorInput::Key { key: key.into() }
    }

    fn down() -> MirrorInput {
        MirrorInput::Touch { action: TouchAction::Down, x: 0.5, y: 0.5, pointer: 0 }
    }

    /// Plays `steps` (milliseconds, window, input) the way the queue does;
    /// what went to the phone, and when.
    fn play(steps: &[(u64, u32, MirrorInput)]) -> Vec<(u64, u32, MirrorInput)> {
        let start = Instant::now();
        let ms = |at: Instant| at.duration_since(start).as_millis() as u64;
        let mut typed = Typed::default();
        let mut out = Vec::new();
        for (at, session, input) in steps {
            let now = start + Duration::from_millis(*at);
            if let Some(due) = typed.due().filter(|due| *due <= now) {
                out.extend(typed.flush(due).map(|(w, i)| (ms(due), w.session, i)));
            }
            out.extend(
                typed
                    .take(window(*session), input.clone(), now)
                    .into_iter()
                    .map(|(w, i)| (*at, w.session, i)),
            );
        }
        if let Some(due) = typed.due() {
            out.extend(typed.flush(due).map(|(w, i)| (ms(due), w.session, i)));
        }
        out
    }

    #[test]
    fn plain_typing_never_waits() {
        let steps: Vec<_> =
            "hello".chars().zip(0u64..).map(|(c, i)| (i * 5, 1, text(&c.to_string()))).collect();
        assert_eq!(play(&steps), steps);
    }

    #[test]
    fn a_rewritten_syllable_goes_in_one_piece_after_its_backspaces() {
        // Telex: "luow" becomes "lươ", then "n" and "g", and "j" rewrites it to "lượng".
        let out = play(&[
            (0, 1, text("l")),
            (90, 1, text("u")),
            (180, 1, text("o")),
            (270, 1, key("backspace")),
            (271, 1, key("backspace")),
            (272, 1, text("ư")),
            (274, 1, text("ơ")),
            (290, 1, text("n")),
            (380, 1, text("g")),
            (500, 1, key("backspace")),
            (501, 1, key("backspace")),
            (502, 1, key("backspace")),
            (503, 1, text("ợ")),
            (504, 1, text("n")),
            (505, 1, text("g")),
        ]);
        assert_eq!(
            out[3..],
            [
                (270, 1, key("backspace")),
                (271, 1, key("backspace")),
                (302, 1, text("ươn")),
                (410, 1, text("g")),
                (500, 1, key("backspace")),
                (501, 1, key("backspace")),
                (502, 1, key("backspace")),
                (533, 1, text("ợng")),
            ]
        );
    }

    #[test]
    fn nothing_overtakes_the_text_waiting() {
        let long = "ê".repeat(TYPED_BYTES);
        for next in [down(), key("send"), key("backspace"), text("\n"), text(&long)] {
            let out = play(&[(0, 1, text("đ")), (5, 1, next.clone())]);
            assert_eq!(out, [(5, 1, text("đ")), (5, 1, next)]);
        }
        // Nor does another window's input.
        assert_eq!(
            play(&[(0, 1, text("đ")), (5, 2, text("ò")), (6, 2, down())]),
            [(5, 1, text("đ")), (6, 2, text("ò")), (6, 2, down())]
        );
    }

    #[test]
    fn a_word_from_an_input_method_joins_what_waits() {
        assert_eq!(play(&[(0, 1, text("đ")), (10, 1, text("你好"))]), [(30, 1, text("đ你好"))]);
    }

    #[test]
    fn letters_that_keep_coming_dont_make_it_wait_longer() {
        let steps: Vec<_> = (0..10).map(|n| (n * 10, 1, text("é"))).collect();
        let out = play(&steps);
        assert_eq!(out[0], (30, 1, text("ééé")));
        let all: String = out
            .iter()
            .map(|(_, _, input)| match input {
                MirrorInput::Text { text } => text.as_str(),
                other => panic!("{other:?}"),
            })
            .collect();
        assert_eq!(all, "é".repeat(10));
    }

    #[test]
    fn plain_letters_go_at_once_again_a_moment_later() {
        let out = play(&[(0, 1, text("é")), (149, 1, text("a")), (400, 1, text("b"))]);
        assert_eq!(out, [(30, 1, text("é")), (179, 1, text("a")), (400, 1, text("b"))]);
    }
}
