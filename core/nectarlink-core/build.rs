// SPDX-License-Identifier: MPL-2.0
//! Writes the part of CHANGELOG.md that What's new shows (`src/whats_new.rs`): each
//! release, its sections, and of each entry its bold lead. The whole file is close to half
//! a megabyte in every app, and only that is ever read from it.

use std::{fmt::Write as _, path::Path};

fn main() {
    let changelog =
        Path::new(&std::env::var("CARGO_MANIFEST_DIR").expect("set by Cargo")).join("../../CHANGELOG.md");
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed={}", changelog.display());
    let text = std::fs::read_to_string(&changelog).expect("CHANGELOG.md is readable");
    let out = Path::new(&std::env::var("OUT_DIR").expect("set by Cargo")).join("whats_new.md");
    std::fs::write(out, shorten(&text)).expect("the output folder is writable");
}

/// The changelog with each entry cut to its lead. Reads lines as `whats_new::parse` does;
/// a test there checks that both forms give the same entries.
fn shorten(text: &str) -> String {
    let mut out = String::new();
    let (mut version, mut section) = (String::new(), None::<String>);
    let mut item: Option<String> = None;
    // Download tables and the thanks paragraph aren't changes.
    let mut skipped = false;
    let mut introduced = false;

    let finish = |out: &mut String, version: &str, section: &Option<String>, item: &mut Option<String>| {
        let (Some(text), Some(section)) = (item.take(), section) else { return };
        let id = entry_id(version, section, &text);
        let lead = text.strip_prefix("**").and_then(|rest| {
            let end = rest.find("**")?;
            (!rest[..end].trim().is_empty()).then(|| &text[..end + 4])
        });
        let _ = writeln!(out, "- {}\u{1}{id}", lead.unwrap_or(&text));
    };

    for line in text.lines() {
        if let Some(heading) = line.strip_prefix("## ") {
            finish(&mut out, &version, &section, &mut item);
            let heading = heading.trim();
            version = heading.rsplit_once(" (").map_or(heading, |(version, _)| version.trim()).to_owned();
            section = None;
            skipped = false;
            introduced = false;
            let _ = writeln!(out, "\n## {heading}");
        } else if let Some(title) = line.strip_prefix("### ") {
            finish(&mut out, &version, &section, &mut item);
            let title = title.trim();
            skipped = matches!(title, "Downloads" | "Thanks");
            if !skipped && !version.is_empty() {
                section = Some(title.to_owned());
                let _ = writeln!(out, "\n### {title}\n");
            }
        } else if version.is_empty() || skipped {
            // Nothing that is shown.
        } else if let Some(first) = line.strip_prefix("- ") {
            finish(&mut out, &version, &section, &mut item);
            item = Some(first.trim().to_owned());
        } else if let Some(text) = item.as_mut()
            && line.starts_with("  ")
            && !line.trim().is_empty()
        {
            text.push(' ');
            text.push_str(line.trim());
        } else if line.trim().is_empty() {
            finish(&mut out, &version, &section, &mut item);
        } else if section.is_none() && !introduced {
            finish(&mut out, &version, &section, &mut item);
            // That there is a paragraph is enough.
            introduced = true;
            let _ = writeln!(out, "\n{}", line.trim());
        }
    }
    finish(&mut out, &version, &section, &mut item);
    out
}

/// `whats_new::entry_id`: FNV-1a over the version, the section and the entry's whole text.
fn entry_id(version: &str, section: &str, text: &str) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in version.bytes().chain([0]).chain(section.bytes()).chain([0]).chain(text.bytes()) {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    format!("{hash:016x}")
}
