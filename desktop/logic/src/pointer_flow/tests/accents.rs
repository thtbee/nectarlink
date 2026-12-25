// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
use super::super::*;

const GREEK: isize = 0x0408;
const FRENCH: isize = 0x040C;
const TONE: u16 = 0xBA;
const F5: u16 = 0x74;

fn stroke(code: u16) -> Stroke {
    Stroke { code, ..Stroke::default() }
}

/// A small Greek layout, composing as Windows does: `;` is the tone, and
/// Shift+`;` the two dots, which the tone can go on.
fn greek(strokes: &[Stroke]) -> Typed {
    let mut accent: Option<char> = None;
    let mut typed = Typed::Nothing;
    for s in strokes {
        let (ch, dead) = match (s.code, s.shift ^ (s.caps && s.code != TONE)) {
            (TONE, false) => ('΄', true),
            (TONE, true) => ('¨', true),
            (vk::SPACE, _) => (' ', false),
            (0x49, false) => ('ι', false),
            (0x49, true) => ('Ι', false),
            (0x53, _) => ('σ', false),
            _ => {
                typed = Typed::Nothing;
                continue;
            }
        };
        typed = match (accent.take(), dead) {
            (None, true) => {
                accent = Some(ch);
                Typed::Waits
            }
            (None, false) => Typed::Text(ch.into()),
            (Some('΄'), _) if ch == '¨' => {
                accent = Some('΅');
                Typed::Waits
            }
            (Some(on), _) => Typed::Text(match (on, ch) {
                (on, ' ') => on.into(),
                ('΄', 'ι') => "ί".into(),
                ('΄', 'Ι') => "Ί".into(),
                ('΅', 'ι') => "ΐ".into(),
                (on, ch) => format!("{on}{ch}"),
            }),
        };
    }
    typed
}

fn press(accents: &mut Accents, stroke: Stroke) -> Option<String> {
    accents.key(GREEK, stroke, greek)
}

#[test]
fn an_accent_goes_on_the_next_letter() {
    let mut accents = Accents::default();
    assert_eq!(press(&mut accents, stroke(TONE)), None);
    assert!(accents.any_waiting());
    assert_eq!(press(&mut accents, stroke(0x49)).as_deref(), Some("ί"));
    // Once only.
    assert_eq!(press(&mut accents, stroke(0x49)).as_deref(), Some("ι"));
}

#[test]
fn an_accent_before_space_itself_or_a_letter_without_one() {
    let mut accents = Accents::default();
    for (second, types) in [(vk::SPACE, "΄"), (TONE, "΄΄"), (0x53, "΄σ")] {
        assert_eq!(press(&mut accents, stroke(TONE)), None);
        assert_eq!(press(&mut accents, stroke(second)).as_deref(), Some(types));
        assert!(!accents.any_waiting());
    }
}

#[test]
fn shift_and_caps_lock_count_on_either_key() {
    let mut accents = Accents::default();
    press(&mut accents, stroke(TONE));
    let shifted = Stroke { shift: true, ..stroke(0x49) };
    assert_eq!(press(&mut accents, shifted).as_deref(), Some("Ί"));
    press(&mut accents, Stroke { caps: true, ..stroke(TONE) });
    let caps = Stroke { caps: true, ..stroke(0x49) };
    assert_eq!(press(&mut accents, caps).as_deref(), Some("Ί"));
    // Two accents on one letter.
    press(&mut accents, stroke(TONE));
    assert_eq!(press(&mut accents, Stroke { shift: true, ..stroke(TONE) }), None);
    assert_eq!(press(&mut accents, stroke(0x49)).as_deref(), Some("ΐ"));
}

#[test]
fn another_key_or_a_shortcut_in_between_drops_the_accent() {
    let mut accents = Accents::default();
    press(&mut accents, stroke(TONE));
    accents.forget();
    assert_eq!(press(&mut accents, stroke(0x49)).as_deref(), Some("ι"));
    press(&mut accents, stroke(TONE));
    let shortcut = Stroke { ctrl: true, alt: true, ..stroke(0x54) };
    assert_eq!(press(&mut accents, shortcut), None);
    assert_eq!(press(&mut accents, stroke(0x49)).as_deref(), Some("ι"));
    // A key that does nothing on the layout leaves it waiting, as in any app.
    press(&mut accents, stroke(TONE));
    assert_eq!(press(&mut accents, stroke(F5)), None);
    assert_eq!(press(&mut accents, stroke(0x49)).as_deref(), Some("ί"));
}

#[test]
fn another_layout_in_between_drops_the_accent() {
    let mut accents = Accents::default();
    press(&mut accents, stroke(TONE));
    let seen = std::cell::Cell::new(0);
    let typed = accents.key(FRENCH, stroke(0x49), |strokes| {
        seen.set(strokes.len());
        Typed::Text("i".into())
    });
    assert_eq!((typed.as_deref(), seen.get()), (Some("i"), 1));
}

#[test]
fn control_characters_are_not_text() {
    let mut accents = Accents::default();
    assert_eq!(accents.key(GREEK, stroke(0x49), |_| Typed::Text("\u{1b}".into())), None);
    // Nor does a layout that never finishes keep every key.
    let mut most = 0;
    for _ in 0..20 {
        let typed = accents.key(GREEK, stroke(TONE), |strokes| {
            most = most.max(strokes.len());
            Typed::Waits
        });
        assert_eq!(typed, None);
    }
    assert!(most <= 5);
}
