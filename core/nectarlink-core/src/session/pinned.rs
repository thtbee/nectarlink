// SPDX-License-Identifier: MPL-2.0
//! What each message type may do, kept as text in `tests/message-rules.txt`, so a change to
//! it shows up in a diff. After a change on purpose, or for a new type, write it anew and
//! read what changed before it's committed:
//!
//! `NECTARLINK_BLESS=1 cargo test -p nectarlink-core --lib session::pinned`

use std::time::Instant;

use nectarlink_protocol::messages::proximity;

use super::{
    asks_when_unsure, is_background_rpc, is_live, is_storage_rpc,
    rules::{Runs, rules_of, runs},
};
use crate::{
    features::{Role, takes_message},
    node::visit_takes,
    traffic::{REPEAT_LIMIT, RepeatGuard},
};

/// The types that aren't in the protocol's `types`.
const MORE: [&str; 5] =
    [proximity::STATE, proximity::WATCH, proximity::BEACON_STATE, proximity::ASK, crate::beacon::KEY_MSG];

/// The constants of the protocol's `types` and what each says, in their order, from the source:
/// nothing else lists them all.
fn constants() -> Vec<(String, String)> {
    let source = include_str!("../../../nectarlink-protocol/src/messages/core_types.rs");
    let code: String = source
        .lines()
        .filter(|line| !line.trim_start().starts_with("//"))
        .map(|line| line.to_owned() + "\n")
        .collect();
    let (_, types) = code.split_once("pub mod types {\n").expect("the list of types");
    let (types, _) = types.split_once("\n}").expect("the end of the list");
    types
        .split("pub const ")
        .skip(1)
        .map(|constant| {
            let (name, rest) = constant.split_once(": &str").expect("a constant with a text");
            (name.to_owned(), rest.split('"').nth(1).expect("its text").to_owned())
        })
        .collect()
}

/// Every message type.
fn message_types() -> Vec<String> {
    constants().into_iter().map(|(_, t)| t).chain(MORE.map(str::to_owned)).collect()
}

/// Whether copies of message `t` are left out once enough have gone.
fn is_state(t: &str) -> bool {
    let mut guard = RepeatGuard::default();
    let now = Instant::now();
    !(0..=REPEAT_LIMIT).all(|_| guard.allow(t, false, b"same", now))
}

/// The line for `t`: each function's answer in a column of its own.
fn line(t: &str) -> String {
    let word = |yes: bool, word: &str| if yes { word.to_owned() } else { "-".to_owned() };
    let kinds = [(Some(Role::Phone), "phone"), (Some(Role::Desktop), "pc"), (None, "?")];
    let from = |here: usize| {
        let (role, name) = kinds[here];
        // The PC first: it's what most are from.
        let takes: Vec<&str> = [kinds[1], kinds[0], kinds[2]]
            .into_iter()
            .filter(|(peer, _)| takes_message(role, *peer, t))
            .map(|(_, name)| name)
            .collect();
        format!("{name}<{}", takes.join(","))
    };
    let queued = matches!(runs(t), Runs::Queued(_));
    let cells = [
        (t.to_owned(), 28),
        (if queued { "queued".to_owned() } else { word(is_background_rpc(t), "beside") }, 7),
        (word(asks_when_unsure(t), "asks"), 5),
        (word(is_storage_rpc(t), "folders"), 8),
        (word(is_live(t), "live"), 5),
        (word(crate::bluetooth::allows(t), "bluetooth"), 10),
        (word(is_state(t), "state"), 6),
        (word(visit_takes(t, false), "visit-pc"), 9),
        (word(visit_takes(t, true), "visit-iphone"), 13),
        (from(0), 17),
        (from(1), 14),
        (from(2), 0),
    ];
    let cells: Vec<String> = cells.into_iter().map(|(cell, width)| format!("{cell:<width$}")).collect();
    cells.join(" ").trim_end().to_owned()
}

/// What differs between the lines of the file and the ones of now, by type.
fn differences(file: &[&str], now: &[String]) -> String {
    let name = |line: &str| line.split_whitespace().next().unwrap_or_default().to_owned();
    let mut out = String::new();
    for new in now.iter().filter(|new| !file.contains(&new.as_str())) {
        for old in file.iter().filter(|old| name(old) == name(new)) {
            out += &format!("- {old}\n");
        }
        out += &format!("+ {new}\n");
    }
    for old in file.iter().filter(|old| !now.iter().any(|new| name(new) == name(old))) {
        out += &format!("- {old}\n");
    }
    if out.is_empty() { "only the order, or a line twice\n".to_owned() } else { out }
}

#[test]
fn every_message_type_may_do_what_it_did() {
    let now: Vec<String> = message_types().iter().map(|t| line(t)).collect();
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/message-rules.txt");
    let text = std::fs::read_to_string(&path).unwrap();
    if std::env::var_os("NECTARLINK_BLESS").is_some() {
        let mut new: String =
            text.lines().filter(|line| line.starts_with('#')).map(|line| line.to_owned() + "\n").collect();
        new.extend(now.iter().map(|line| line.to_owned() + "\n"));
        std::fs::write(&path, new).unwrap();
        return;
    }
    let file: Vec<&str> = text.lines().filter(|line| !line.starts_with('#')).collect();
    assert!(
        file == now,
        "what a message may do changed (- the file, + the code):\n{}\
         If that's meant, src/session/pinned.rs says how to write the file anew.",
        differences(&file, &now)
    );
}

#[test]
fn every_message_type_has_a_row() {
    let missing: Vec<String> = constants()
        .into_iter()
        .filter(|(_, t)| rules_of(t).is_none())
        .map(|(name, t)| format!("{name} ({t})"))
        .chain(MORE.iter().filter(|t| rules_of(t).is_none()).map(|t| (*t).to_owned()))
        .collect();
    assert!(missing.is_empty(), "say in session/rules.rs what these may do: {missing:?}");
}

#[test]
fn a_type_without_a_row_is_taken_from_nobody() {
    for t in ["sms.something_new", "not.a.message", ""] {
        assert!(rules_of(t).is_none() && !crate::bluetooth::allows(t), "{t}");
        assert!(!takes_message(Some(Role::Phone), Some(Role::Desktop), t), "{t}");
        assert!(!visit_takes(t, true) && !visit_takes(t, false), "{t}");
    }
}

#[test]
fn every_constant_is_read_from_the_source() {
    let constants = constants();
    assert!(constants.len() > 200, "{}", constants.len());
    let has = |name: &str, t: &str| constants.iter().any(|(n, text)| n == name && text == t);
    // The first, one with a comment above it, and the last.
    assert!(has("HELLO", "hello") && has("PERM_ASK", "perm.ask") && has("SD_ENROLL_END", "sd.enroll.end"));
    let mut types = message_types();
    let all = types.len();
    types.sort();
    types.dedup();
    assert_eq!(types.len(), all, "two constants say the same");
}

#[test]
fn a_difference_names_the_type_and_both_answers() {
    let file = ["a.one  -", "a.gone -", "a.same -"];
    let now = ["a.one  beside", "a.same -", "a.new  -"].map(str::to_owned);
    assert_eq!(differences(&file, &now), "- a.one  -\n+ a.one  beside\n+ a.new  -\n- a.gone -\n");
}
