// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::*;

/// A clipboard held open, as [`clear_secret`] holds the real one.
struct FakeClipboard {
    sequence: u64,
    text: Option<String>,
    emptied: bool,
}

impl FakeClipboard {
    /// Our automatic copy of `code`, at sequence number `sequence`.
    fn with_our_copy(code: &str, sequence: u64) -> Self {
        Self { sequence, text: Some(code.to_owned()), emptied: false }
    }

    /// Another app copies `text`, which moves the sequence number.
    fn copied_elsewhere(&mut self, text: &str) {
        self.sequence += 1;
        self.text = Some(text.to_owned());
    }
}

impl HeldClipboard for FakeClipboard {
    fn sequence(&self) -> u64 {
        self.sequence
    }
    fn text(&self) -> Option<String> {
        self.text.clone()
    }
    fn empty(&mut self) -> bool {
        self.text = None;
        self.emptied = true;
        true
    }
}

#[test]
fn a_code_nothing_was_copied_over_is_cleared() {
    let mut clipboard = FakeClipboard::with_our_copy("482913", 7);
    assert!(clear_if_unchanged(&mut clipboard, "482913", Some(7)));
    assert!(clipboard.emptied);
}

#[test]
fn a_copy_made_since_stays() {
    let mut clipboard = FakeClipboard::with_our_copy("482913", 7);
    clipboard.copied_elsewhere("meeting notes");
    assert!(!clear_if_unchanged(&mut clipboard, "482913", Some(7)));
    assert!(!clipboard.emptied);
    assert_eq!(clipboard.text.as_deref(), Some("meeting notes"));
}

#[test]
fn the_same_code_copied_again_elsewhere_stays() {
    let mut clipboard = FakeClipboard::with_our_copy("482913", 7);
    // The user copies the same digits again from the SMS app.
    clipboard.copied_elsewhere("482913");
    assert!(!clear_if_unchanged(&mut clipboard, "482913", Some(7)));
    assert!(!clipboard.emptied, "the user's own copy of the code stays");
}

#[test]
fn a_password_is_cleared_whatever_the_mark_unless_something_else_was_copied() {
    let mut clipboard = FakeClipboard::with_our_copy("hunter2\r\n", 7);
    assert!(clear_if_unchanged(&mut clipboard, "hunter2\n", None));
    let mut clipboard = FakeClipboard::with_our_copy("hunter2", 7);
    clipboard.copied_elsewhere("meeting notes");
    assert!(!clear_if_unchanged(&mut clipboard, "hunter2", None));
    assert_eq!(clipboard.text.as_deref(), Some("meeting notes"));
}

#[test]
fn the_same_text_copied_again_later_is_a_copy_of_its_own() {
    let text = |t: &str| fingerprint(&Clip::Text { text: t.into(), html: None, rtf: None }).unwrap();
    let at = Instant::now();
    let last = Some((text("address"), at));
    // An app writing one copy in steps.
    assert!(same_copy(text("address"), last, at + Duration::from_millis(500)));
    assert!(!same_copy(text("other"), last, at + Duration::from_millis(500)));
    // Copied again by hand: the phone may hold something else by now.
    assert!(!same_copy(text("address"), last, at + SAME_COPY));
    assert!(!same_copy(text("address"), None, at));
}

#[test]
fn cf_html_and_rtf_round_trip() {
    let frag = "<p><b>Hello</b> <i>NectarLink</i> 🐝</p>";
    let encoded = encode_cf_html(frag);
    assert_eq!(decode_cf_html(&encoded).as_deref(), Some(frag));

    let marker_only = b"Version:0.9\r\n<html><body><!--StartFragment--><span>Fallback</span><!--EndFragment--></body></html>\0";
    assert_eq!(decode_cf_html(marker_only).as_deref(), Some("<span>Fallback</span>"));

    let rtf = r"{\rtf1\ansi\deff0 {\b Hello} world}";
    let rtf_bytes = encode_cf_rtf(rtf);
    assert_eq!(decode_cf_rtf(&rtf_bytes).as_deref(), Some(rtf));
    assert_eq!(decode_cf_rtf(b"not rtf\0"), None);
}

#[test]
fn dropfiles_payload_round_trips_multiple_paths() {
    let paths = vec![
        PathBuf::from(r"C:\Users\Alice\Documents\report.pdf"),
        PathBuf::from(r"D:\Photos\Summer 2026\beach_🐝.jpg"),
    ];
    let payload = build_dropfiles_payload(&paths);
    assert!(payload.len() > 20);
    let parsed = parse_dropfiles_payload(&payload).expect("valid DROPFILES payload");
    assert_eq!(parsed, paths);
    assert!(parse_dropfiles_payload(&[0u8; 8]).is_none());
}

#[test]
fn current_process_path_matches_exclusion_case_insensitively() {
    let path = process_image_path(std::process::id()).expect("own process image path");
    let exe = crate::settings::executable_name(&path).expect("exe file name");
    assert!(crate::settings::is_excluded_owner(Some(&path), &[exe.to_ascii_uppercase()]));
    assert!(crate::settings::is_excluded_owner(Some(&path), &[exe.to_ascii_lowercase()]));
    assert!(!crate::settings::is_excluded_owner(None, &[exe.to_owned()]));
    assert!(!crate::settings::is_excluded_owner(Some(&path), &[]));
}
