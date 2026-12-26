// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! `capabilities`: the capability IDs devices announce, from
//! `docs/protocol/capabilities.json`, the single list of them. It writes one
//! constant per ID for the core (`core/nectarlink-protocol/src/capabilities.rs`),
//! for the Android app (`android/.../core/CapabilityIds.kt`) and for the iPhone
//! app (`ios/Packages/NectarlinkShared/.../CapabilityID.swift`).
//!
//! Before writing, the list is held against what the apps pin: every ID the
//! core announces for each kind of device (`features/tests.rs`), the desktop
//! app's (`core_host.rs`), the Android app's (`CapabilityListPinTest.kt`) and
//! the server's (`nectarlink daemon`). An ID one of them sends that the list
//! doesn't give to that kind of device, or the other way round, fails. Which
//! features need each ID is checked by the core's own tests.
//!
//! `--check` fails when a generated file is out of date.

use std::{collections::BTreeSet, fs, path::Path};

use anyhow::{Context, Result, bail};
use serde_json::{Map, Value};

const SOURCE: &str = "docs/protocol/capabilities.json";
const RUST_OUT: &str = "core/nectarlink-protocol/src/capabilities.rs";
const KOTLIN_OUT: &str = "android/app/src/main/kotlin/app/nectarlink/android/core/CapabilityIds.kt";
const SWIFT_OUT: &str = "ios/Packages/NectarlinkShared/Sources/NectarlinkShared/CapabilityID.swift";

const CORE_PINS: &str = "core/nectarlink-core/src/features/tests.rs";
const DESKTOP_PINS: &str = "desktop/app/src/core_host.rs";
const ANDROID_PINS: &str = "android/app/src/test/kotlin/app/nectarlink/android/core/CapabilityListPinTest.kt";
const DAEMON: &str = "core/nectarlink-cli/src/daemon/mod.rs";

/// Who sends an ID, in the order the list gives them.
const SENDERS: [&str; 6] = ["phone/android", "phone/ios", "pc/windows", "pc/linux", "pc/macos", "server"];
const PHONE: &str = "phone/android";
const SERVER: &str = "server";
/// The side of a pair a feature asks an ID of (`Requirement` in the core).
const SIDES: [&str; 5] = ["phone", "desktop", "peer", "here", "server"];
/// Most bytes in an ID (`docs/protocol/capabilities.md`).
const MAX_ID_LEN: usize = 64;

pub fn run(check: bool) -> Result<()> {
    let root = crate::repo_root();
    let registry = Registry::parse(&read(&root, SOURCE)?).with_context(|| format!("in {SOURCE}"))?;
    let pins = Pins::read(&root)?;
    registry.matches(&pins)?;
    let outputs = [
        (RUST_OUT, render_rust(&registry)),
        (KOTLIN_OUT, render_kotlin(&registry)),
        (SWIFT_OUT, render_swift(&registry)),
    ];

    let mut stale = Vec::new();
    for (path, content) in outputs {
        let out = root.join(path);
        if check {
            if fs::read_to_string(&out).unwrap_or_default() != content {
                stale.push(path);
            }
        } else {
            if let Some(dir) = out.parent() {
                fs::create_dir_all(dir)?;
            }
            fs::write(&out, content).with_context(|| format!("writing {path}"))?;
            println!("wrote {path}");
        }
    }
    if !stale.is_empty() {
        bail!("out of date: {}; run `cargo xtask capabilities`", stale.join(", "));
    }
    if check {
        println!("generated capability IDs are up to date ({} IDs)", registry.caps.len());
    }
    Ok(())
}

fn read(root: &Path, path: &str) -> Result<String> {
    fs::read_to_string(root.join(path)).with_context(|| format!("reading {path}"))
}

#[derive(Debug)]
struct Capability {
    id: String,
    doc: String,
    sent_by: Vec<String>,
    needed_by: Vec<String>,
    permission: Option<String>,
}

#[derive(Debug)]
struct Registry {
    caps: Vec<Capability>,
}

impl Registry {
    fn parse(source: &str) -> Result<Self> {
        let json: Value = serde_json::from_str(source).context("not JSON")?;
        let top = json.as_object().context("the top level is not an object")?;
        only_keys(top, &["$comment", "senders", "capabilities"], "the top level")?;
        let senders = top.get("senders").and_then(Value::as_object).context("missing \"senders\"")?;
        let named: Vec<&str> = senders.keys().map(String::as_str).collect();
        let mut expected = SENDERS.to_vec();
        expected.sort_unstable();
        if named != expected {
            bail!("\"senders\" must describe exactly {SENDERS:?}, not {named:?}");
        }
        let list = top.get("capabilities").and_then(Value::as_array).context("missing \"capabilities\"")?;
        let mut caps: Vec<Capability> = Vec::new();
        let mut names = BTreeSet::new();
        let mut swift_names = BTreeSet::new();
        for entry in list {
            let cap = Capability::parse(entry)?;
            if let Some(last) = caps.last()
                && last.id >= cap.id
            {
                bail!("{:?} comes after {:?}: keep the IDs sorted, each once", cap.id, last.id);
            }
            let name = const_name(&cap.id);
            if !names.insert(name.clone()) {
                bail!("{:?}: another ID also makes the constant {name}", cap.id);
            }
            let name = swift_name(&cap.id);
            if !swift_names.insert(name.clone()) {
                bail!("{:?}: another ID also makes the Swift constant {name}", cap.id);
            }
            caps.push(cap);
        }
        if caps.is_empty() {
            bail!("no capabilities");
        }
        Ok(Self { caps })
    }

    /// The IDs `sender` sends.
    fn sent_by(&self, sender: impl Fn(&str) -> bool) -> BTreeSet<&str> {
        self.caps.iter().filter(|c| c.sent_by.iter().any(|s| sender(s))).map(|c| c.id.as_str()).collect()
    }

    /// Fails unless each kind of device sends exactly the IDs the list gives it.
    fn matches(&self, pins: &Pins) -> Result<()> {
        let known: BTreeSet<&str> = self.caps.iter().map(|c| c.id.as_str()).collect();
        let mut problems = Vec::new();
        let mut compare = |who: &str, listed: BTreeSet<&str>, pinned: BTreeSet<&str>, from: &str| {
            for id in pinned.difference(&listed) {
                if known.contains(id) {
                    problems.push(format!("{id}: {from} sends it, but the list doesn't give it to {who}"));
                } else {
                    problems.push(format!("{id}: {from} sends it, but it isn't in the list"));
                }
            }
            for id in listed.difference(&pinned) {
                problems.push(format!("{id}: the list gives it to {who}, but {from} doesn't send it"));
            }
        };
        let phone: BTreeSet<&str> = pins.android.iter().chain(&pins.core_phone).map(String::as_str).collect();
        compare("phone/android", self.sent_by(|s| s == PHONE), phone, "the Android app or the core");
        let pc: BTreeSet<&str> = pins.desktop.iter().chain(&pins.core_pc).map(String::as_str).collect();
        compare("pc/*", self.sent_by(|s| s.starts_with("pc/")), pc, "the desktop app or the core");
        let server: BTreeSet<&str> =
            pins.daemon.iter().chain(&pins.core_server).map(String::as_str).collect();
        compare("server", self.sent_by(|s| s == SERVER), server, "the daemon or the core");
        if !problems.is_empty() {
            bail!("{SOURCE} and the pinned lists disagree:\n  {}", problems.join("\n  "));
        }
        Ok(())
    }
}

impl Capability {
    fn parse(entry: &Value) -> Result<Self> {
        let map = entry.as_object().context("a capability is not an object")?;
        let id = map.get("id").and_then(Value::as_str).context("a capability has no \"id\"")?.to_owned();
        let what = || format!("{id:?}");
        only_keys(map, &["id", "doc", "sent_by", "needed_by", "permission"], &what())?;
        if !is_id(&id) {
            bail!("{}: an ID is lowercase dotted `[a-z0-9._-]`, at most {MAX_ID_LEN} bytes", what());
        }
        let doc = map.get("doc").and_then(Value::as_str).unwrap_or_default().to_owned();
        if doc.trim().is_empty() || doc.trim() != doc || doc.contains('\n') {
            bail!("{}: \"doc\" must be one line of text", what());
        }
        // The Kotlin and Rust comments it goes into.
        if doc.contains("*/") || doc.contains("/*") {
            bail!("{}: \"doc\" can't hold a comment marker", what());
        }
        let sent_by = strings(map.get("sent_by"), "sent_by").with_context(what)?;
        let order: Vec<usize> = sent_by
            .iter()
            .map(|s| {
                SENDERS
                    .iter()
                    .position(|k| k == s)
                    .with_context(|| format!("{}: unknown sender {s:?}", what()))
            })
            .collect::<Result<_>>()?;
        if !order.is_sorted_by(|a, b| a < b) {
            bail!("{}: list \"sent_by\" once each, in the order {SENDERS:?}", what());
        }
        let needed_by = match map.get("needed_by") {
            None => Vec::new(),
            Some(v) => strings(Some(v), "needed_by").with_context(what)?,
        };
        if map.contains_key("needed_by") && needed_by.is_empty() {
            bail!("{}: leave out an empty \"needed_by\"", what());
        }
        for need in &needed_by {
            let well_formed = need.split_once(": ").is_some_and(|(feature, side)| {
                SIDES.contains(&side)
                    && !feature.is_empty()
                    && feature.bytes().all(|b| matches!(b, b'a'..=b'z' | b'0'..=b'9' | b'.' | b'_' | b' '))
            });
            if !well_formed {
                bail!("{}: {need:?} is not \"<feature>: <side>\" with a side in {SIDES:?}", what());
            }
        }
        if needed_by.iter().collect::<BTreeSet<_>>().len() != needed_by.len() {
            bail!("{}: a feature is in \"needed_by\" twice", what());
        }
        let permission = match map.get("permission") {
            None => None,
            Some(v) => {
                let p = v.as_str().with_context(|| format!("{}: \"permission\" is not a string", what()))?;
                if p.is_empty() || !p.bytes().all(|b| matches!(b, b'a'..=b'z' | b'_')) {
                    bail!("{}: {p:?} is not a permission name", what());
                }
                Some(p.to_owned())
            }
        };
        Ok(Self { id, doc, sent_by, needed_by, permission })
    }

    /// The comment over its constant.
    fn comment(&self) -> String {
        let senders = if self.sent_by.is_empty() { "nobody yet".to_owned() } else { self.sent_by.join(", ") };
        let mut text = format!("{} Sent by {senders}.", sentence(&self.doc));
        if !self.needed_by.is_empty() {
            text.push_str(&format!(" Needed by {}.", self.needed_by.join(", ")));
        }
        if let Some(p) = &self.permission {
            text.push_str(&format!(" Comes with the {p} permission."));
        }
        text
    }
}

fn only_keys(map: &Map<String, Value>, allowed: &[&str], what: &str) -> Result<()> {
    if let Some(key) = map.keys().find(|k| !allowed.contains(&k.as_str())) {
        bail!("{what}: unknown key {key:?} (allowed: {allowed:?})");
    }
    Ok(())
}

fn strings(value: Option<&Value>, key: &str) -> Result<Vec<String>> {
    let items = value.and_then(Value::as_array).with_context(|| format!("\"{key}\" is not a list"))?;
    items
        .iter()
        .map(|v| v.as_str().map(str::to_owned).with_context(|| format!("\"{key}\" holds a non-string")))
        .collect()
}

/// A well-formed capability ID: lowercase dotted words.
fn is_id(s: &str) -> bool {
    s.len() <= MAX_ID_LEN
        && s.split('.').all(|word| {
            word.bytes().next().is_some_and(|b| b.is_ascii_lowercase())
                && word.bytes().all(|b| matches!(b, b'a'..=b'z' | b'0'..=b'9' | b'_' | b'-'))
        })
}

/// The constant an ID becomes: `pc.power.screen-off` -> `PC_POWER_SCREEN_OFF`.
fn const_name(id: &str) -> String {
    id.to_ascii_uppercase().replace(['.', '-'], "_")
}

/// The Swift constant an ID becomes: `pc.power.screen-off` -> `pcPowerScreenOff`.
fn swift_name(id: &str) -> String {
    let mut words = id.split(['.', '-', '_']);
    let mut name = words.next().unwrap_or_default().to_owned();
    for word in words {
        let mut chars = word.chars();
        name.extend(chars.next().map(|c| c.to_ascii_uppercase()));
        name.extend(chars);
    }
    name
}

fn sentence(doc: &str) -> String {
    if doc.ends_with(['.', '!', '?']) { doc.to_owned() } else { format!("{doc}.") }
}

/// `text` in lines of at most `width` characters (longer words stand alone).
fn wrap(text: &str, width: usize) -> Vec<String> {
    let mut lines = Vec::new();
    let mut line = String::new();
    for word in text.split_whitespace() {
        if !line.is_empty() && line.chars().count() + 1 + word.chars().count() > width {
            lines.push(std::mem::take(&mut line));
        }
        if !line.is_empty() {
            line.push(' ');
        }
        line.push_str(word);
    }
    if !line.is_empty() {
        lines.push(line);
    }
    lines
}

/// Longest comment line, so the files read well beside the 110-column code.
const COMMENT_WIDTH: usize = 96;

fn render_rust(registry: &Registry) -> String {
    let mut out = String::from(
        "// SPDX-License-Identifier: MPL-2.0\n\
         // Generated by `cargo xtask capabilities` from docs/protocol/capabilities.json. Do not edit.\n\
         //! The capability IDs a device may announce in `hello.caps` and\n\
         //! `hello.update` (docs/protocol/capabilities.md), one constant per ID.\n",
    );
    for cap in &registry.caps {
        out.push('\n');
        for line in wrap(&cap.comment(), COMMENT_WIDTH) {
            out.push_str(&format!("/// {line}\n"));
        }
        out.push_str(&format!("pub const {}: &str = {:?};\n", const_name(&cap.id), cap.id));
    }
    out.push_str("\n/// Every ID above, sorted.\npub const ALL: &[&str] = &[\n");
    for cap in &registry.caps {
        out.push_str(&format!("    {},\n", const_name(&cap.id)));
    }
    out.push_str("];\n");
    out
}

fn render_kotlin(registry: &Registry) -> String {
    let mut out = String::from(
        "// SPDX-License-Identifier: GPL-3.0-or-later\n\
         // Generated by `cargo xtask capabilities` from docs/protocol/capabilities.json. Do not edit.\n\
         package app.nectarlink.android.core\n\
         \n\
         /**\n \
         * The capability IDs a device may announce in `hello.caps` and\n \
         * `hello.update` (docs/protocol/capabilities.md), one constant per ID.\n \
         */\n\
         object CapabilityIds {\n",
    );
    for cap in &registry.caps {
        let lines = wrap(&cap.comment(), COMMENT_WIDTH - 4);
        if let [line] = lines.as_slice() {
            out.push_str(&format!("    /** {line} */\n"));
        } else {
            out.push_str("    /**\n");
            for line in lines {
                out.push_str(&format!("     * {line}\n"));
            }
            out.push_str("     */\n");
        }
        out.push_str(&format!("    const val {} = {:?}\n\n", const_name(&cap.id), cap.id));
    }
    out.push_str("    /** Every ID above, sorted. */\n    val ALL: List<String> = listOf(\n");
    for cap in &registry.caps {
        out.push_str(&format!("        {},\n", const_name(&cap.id)));
    }
    out.push_str("    )\n}\n");
    out
}

fn render_swift(registry: &Registry) -> String {
    let mut out = String::from(
        "// SPDX-License-Identifier: GPL-3.0-or-later\n\
         // Generated by `cargo xtask capabilities` from docs/protocol/capabilities.json. Do not edit.\n\
         \n\
         /// The capability IDs a device may announce in `hello.caps` and\n\
         /// `hello.update` (docs/protocol/capabilities.md), one constant per ID.\n\
         public enum CapabilityID {\n",
    );
    for cap in &registry.caps {
        for line in wrap(&cap.comment(), COMMENT_WIDTH - 4) {
            out.push_str(&format!("    /// {line}\n"));
        }
        out.push_str(&format!("    public static let {} = {:?}\n\n", swift_name(&cap.id), cap.id));
    }
    out.push_str("    /// Every ID above, sorted.\n    public static let all: [String] = [\n");
    for cap in &registry.caps {
        out.push_str(&format!("        {},\n", swift_name(&cap.id)));
    }
    out.push_str("    ]\n}\n");
    out
}

/// What the apps' and the core's pinned lists send, by kind of device.
#[derive(Debug, Default)]
struct Pins {
    /// The core's own, for a phone or tablet (whatever the app adds).
    core_phone: Vec<String>,
    /// The core's own, for a PC (with adb watched, and the extras its pin adds).
    core_pc: Vec<String>,
    /// The core's own, for a server.
    core_server: Vec<String>,
    /// The desktop app's, on any OS.
    desktop: Vec<String>,
    /// The Android app's, in any build.
    android: Vec<String>,
    /// What `nectarlink daemon` adds for a server.
    daemon: Vec<String>,
}

impl Pins {
    fn read(root: &Path) -> Result<Self> {
        let mut pins = Self::default();
        pins.core(&read(root, CORE_PINS)?).with_context(|| format!("in {CORE_PINS}"))?;
        pins.desktop =
            desktop_ids(&read(root, DESKTOP_PINS)?).with_context(|| format!("in {DESKTOP_PINS}"))?;
        pins.android =
            android_ids(&read(root, ANDROID_PINS)?).with_context(|| format!("in {ANDROID_PINS}"))?;
        pins.daemon = daemon_ids(&read(root, DAEMON)?).with_context(|| format!("in {DAEMON}"))?;
        Ok(pins)
    }

    /// `pinned_capabilities_each_kind_of_device_announces`: its `PHONE`, `PC`
    /// and `SERVER` lists, and the IDs its cases add to them (`with(PC, &[..])`).
    fn core(&mut self, source: &str) -> Result<()> {
        let body = between(
            source,
            "fn pinned_capabilities_each_kind_of_device_announces",
            Some("\n/// One line per feature"),
        )?;
        for (name, list) in
            [("PHONE", &mut self.core_phone), ("PC", &mut self.core_pc), ("SERVER", &mut self.core_server)]
        {
            // The list itself can be on the next line, where rustfmt puts a long one.
            let items = between(body, &format!("const {name}: &[&str] ="), Some("];"))?;
            let items = between(items, "&[", None)?;
            list.extend(ids_in(items, false));
            let mut rest = body;
            let opening = format!("with({name}, &[");
            while let Some(at) = rest.find(&opening) {
                rest = &rest[at + opening.len()..];
                let end = rest.find(']').context("an unclosed `with(..)`")?;
                list.extend(ids_in(&rest[..end], false));
            }
        }
        Ok(())
    }
}

/// The part of `source` after `start`, up to `end` if given.
fn between<'a>(source: &'a str, start: &str, end: Option<&str>) -> Result<&'a str> {
    let at = source.find(start).with_context(|| format!("{start:?} not found"))?;
    let rest = &source[at + start.len()..];
    Ok(match end {
        None => rest,
        Some(end) => &rest[..rest.find(end).with_context(|| format!("{end:?} not found after {start:?}"))?],
    })
}

/// The string literals in `source` that are capability IDs. With `dotted`,
/// only IDs of more than one word.
fn ids_in(source: &str, dotted: bool) -> Vec<String> {
    let mut found = Vec::new();
    let mut chars = source.chars();
    while let Some(c) = chars.next() {
        if c != '"' {
            continue;
        }
        let mut literal = String::new();
        while let Some(c) = chars.next() {
            match c {
                '"' => break,
                '\\' => {
                    if let Some(escaped) = chars.next() {
                        literal.push('\\');
                        literal.push(escaped);
                    }
                }
                c => literal.push(c),
            }
        }
        if is_id(&literal) && (!dotted || literal.contains('.')) {
            found.push(literal);
        }
    }
    found
}

/// Toggle names, not IDs, in the desktop pins.
const DESKTOP_NOT_IDS: &[&str] = &["pc_mirror"];

/// Every ID in `core_host.rs`'s `capability_tests`, outside attributes
/// (`#[cfg(target_os = "linux")]`).
fn desktop_ids(source: &str) -> Result<Vec<String>> {
    let tests = between(source, "mod capability_tests {", None)?;
    let code: Vec<&str> = tests.lines().filter(|line| !line.trim_start().starts_with("#[")).collect();
    Ok(ids_in(&code.join("\n"), false)
        .into_iter()
        .filter(|id| !DESKTOP_NOT_IDS.contains(&id.as_str()))
        .collect())
}

/// Every ID in `CapabilityListPinTest.kt` up to its old-PC test, except the
/// ones the phone checks a PC offers.
fn android_ids(source: &str) -> Result<Vec<String>> {
    let pins = between(source, "class CapabilityListPinTest", Some("// ---- A PC that sends no list"))?;
    let (sent, rest) = pins
        .split_once("// What this phone checks a PC offers.")
        .context("\"What this phone checks a PC offers.\" not found")?;
    // That block ends with its test.
    let after = rest.split_once("\n    }\n").context("the PC-offers block doesn't end")?.1;
    let mut ids = ids_in(sent, true);
    ids.extend(ids_in(after, true));
    Ok(ids)
}

/// What the daemon announces beyond the core's server list.
fn daemon_ids(source: &str) -> Result<Vec<String>> {
    Ok(ids_in(between(source, "node_config.capabilities = ", Some("};"))?, true))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn registry(caps: &str) -> Result<Registry> {
        let senders: Vec<String> = SENDERS.iter().map(|s| format!("{s:?}: \"x\"")).collect();
        Registry::parse(&format!(r#"{{"senders": {{{}}}, "capabilities": [{caps}]}}"#, senders.join(", ")))
    }

    const PING: &str =
        r#"{"id": "core.ping", "doc": "Answers `ping`", "sent_by": ["phone/android", "server"]}"#;

    /// The checked-in list, against the apps' and the core's pins, and the
    /// generated files, as `cargo xtask capabilities --check` holds them.
    #[test]
    fn the_checked_in_list_matches_the_pins_and_the_generated_files() {
        run(true).unwrap();
    }

    #[test]
    fn parses_a_well_formed_list() {
        let r = registry(&format!(
            r#"{PING}, {{"id": "pc.power.screen-off", "doc": "Turns its screens off.", "sent_by": [],
                "needed_by": ["device.pc_screen_off: desktop", "device.unlock on linux: phone"],
                "permission": "phone"}}"#
        ))
        .unwrap();
        assert_eq!(r.caps.len(), 2);
        assert_eq!(r.caps[1].needed_by.len(), 2);
        assert_eq!(r.caps[1].permission.as_deref(), Some("phone"));
    }

    #[test]
    fn rejects_mistakes() {
        let bad = [
            // Unsorted, or twice.
            format!(r#"{PING}, {{"id": "clip.write", "doc": "x", "sent_by": []}}"#),
            format!("{PING}, {PING}"),
            // Malformed IDs.
            r#"{"id": "Core.Ping", "doc": "x", "sent_by": []}"#.into(),
            r#"{"id": "core..ping", "doc": "x", "sent_by": []}"#.into(),
            format!(r#"{{"id": "a{}", "doc": "x", "sent_by": []}}"#, "b".repeat(64)),
            // Two IDs, one constant.
            r#"{"id": "a.b", "doc": "x", "sent_by": []}, {"id": "a.b-c", "doc": "x", "sent_by": []}, {"id": "a.b.c", "doc": "x", "sent_by": []}"#.into(),
            // Senders unknown, twice or out of order.
            r#"{"id": "a", "doc": "x", "sent_by": ["pc/bsd"]}"#.into(),
            r#"{"id": "a", "doc": "x", "sent_by": ["server", "phone/android"]}"#.into(),
            r#"{"id": "a", "doc": "x", "sent_by": ["server", "server"]}"#.into(),
            // Features, docs and keys.
            r#"{"id": "a", "doc": "x", "sent_by": [], "needed_by": ["files.send"]}"#.into(),
            r#"{"id": "a", "doc": "x", "sent_by": [], "needed_by": ["files.send: pc"]}"#.into(),
            r#"{"id": "a", "doc": "x", "sent_by": [], "needed_by": []}"#.into(),
            r#"{"id": "a", "doc": "", "sent_by": []}"#.into(),
            r#"{"id": "a", "doc": "a */ b", "sent_by": []}"#.into(),
            r#"{"id": "a", "doc": "x", "sent_by": [], "permission": "Phone"}"#.into(),
            r#"{"id": "a", "doc": "x", "sent_by": [], "since": "0.1.7"}"#.into(),
        ];
        for caps in bad {
            assert!(registry(&caps).is_err(), "accepted {caps}");
        }
        assert!(registry("").is_err(), "an empty list");
        assert!(Registry::parse(&format!(r#"{{"senders": {{}}, "capabilities": [{PING}]}}"#)).is_err());
    }

    #[test]
    fn constant_names() {
        assert_eq!(const_name("pc.power.screen-off"), "PC_POWER_SCREEN_OFF");
        assert_eq!(const_name("recorder"), "RECORDER");
        assert_eq!(const_name("toggles.pc_active.opt_in"), "TOGGLES_PC_ACTIVE_OPT_IN");
        assert_eq!(swift_name("pc.power.screen-off"), "pcPowerScreenOff");
        assert_eq!(swift_name("recorder"), "recorder");
        assert_eq!(swift_name("toggles.pc_active.opt_in"), "togglesPcActiveOptIn");
    }

    #[test]
    fn renders_rust_kotlin_and_swift() {
        let r = registry(&format!(
            r#"{PING}, {{"id": "files.browse", "doc": "Lets a phone browse its files", "sent_by": [],
                "needed_by": ["remote.pc_files: desktop"]}}"#
        ))
        .unwrap();
        let rust = render_rust(&r);
        assert!(rust.starts_with("// SPDX-License-Identifier: MPL-2.0\n"));
        assert!(rust.contains(
            "/// Answers `ping`. Sent by phone/android, server.\npub const CORE_PING: &str = \"core.ping\";\n"
        ));
        assert!(rust.contains(
            "/// Lets a phone browse its files. Sent by nobody yet. Needed by remote.pc_files: desktop.\n"
        ));
        assert!(rust.ends_with("pub const ALL: &[&str] = &[\n    CORE_PING,\n    FILES_BROWSE,\n];\n"));
        let kotlin = render_kotlin(&r);
        assert!(kotlin.starts_with("// SPDX-License-Identifier: GPL-3.0-or-later\n"));
        assert!(kotlin.contains("    /** Answers `ping`. Sent by phone/android, server. */\n    const val CORE_PING = \"core.ping\"\n"));
        assert!(kotlin.ends_with(
            "    val ALL: List<String> = listOf(\n        CORE_PING,\n        FILES_BROWSE,\n    )\n}\n"
        ));
        let swift = render_swift(&r);
        assert!(swift.starts_with("// SPDX-License-Identifier: GPL-3.0-or-later\n"));
        assert!(swift.contains("    /// Answers `ping`. Sent by phone/android, server.\n    public static let corePing = \"core.ping\"\n"));
        assert!(swift.ends_with(
            "    public static let all: [String] = [\n        corePing,\n        filesBrowse,\n    ]\n}\n"
        ));
    }

    #[test]
    fn long_comments_wrap() {
        let lines = wrap(&"word ".repeat(40), 20);
        assert!(lines.len() > 1 && lines.iter().all(|l| l.len() <= 20));
        assert_eq!(wrap("one", 20), ["one"]);
    }

    #[test]
    fn finds_ids_in_string_literals() {
        let source =
            r#"caps.push("mirror.camera"); let s = "two words"; x("recorder", "a\"b.c", "Mixed.Case")"#;
        assert_eq!(ids_in(source, false), ["mirror.camera", "recorder"]);
        assert_eq!(ids_in(source, true), ["mirror.camera"]);
    }

    #[test]
    fn compares_each_kind_of_device() {
        let r = registry(
            r#"{"id": "a.phone", "doc": "x", "sent_by": ["phone/android"]},
               {"id": "b.pc", "doc": "x", "sent_by": ["pc/linux"]},
               {"id": "c.server", "doc": "x", "sent_by": ["server"]}"#,
        )
        .unwrap();
        let pins = Pins {
            core_phone: vec!["a.phone".into()],
            desktop: vec!["b.pc".into()],
            daemon: vec!["c.server".into()],
            ..Pins::default()
        };
        r.matches(&pins).unwrap();

        let err = r
            .matches(&Pins { android: vec!["b.pc".into(), "z.new".into()], ..Pins::default() })
            .unwrap_err()
            .to_string();
        assert!(
            err.contains(
                "b.pc: the Android app or the core sends it, but the list doesn't give it to phone/android"
            ),
            "{err}"
        );
        assert!(
            err.contains("z.new: the Android app or the core sends it, but it isn't in the list"),
            "{err}"
        );
        assert!(
            err.contains("b.pc: the list gives it to pc/*, but the desktop app or the core doesn't send it"),
            "{err}"
        );
        assert!(err.contains("c.server: the list gives it to server"), "{err}");
    }

    #[test]
    fn reads_the_pins_by_their_markers() {
        let core = r#"
fn pinned_capabilities_each_kind_of_device_announces() {
    const PHONE: &[&str] = &["core.ping", "proximity"];
    const PC: &[&str] = &["core.ping"];
    const SERVER: &[&str] =
        &["core.ping"];
    ("pc watching adb", DeviceKind::Desktop, "windows", true, &[], with(PC, &["elevated.usb"])),
}

/// One line per feature
"#;
        let mut pins = Pins::default();
        pins.core(core).unwrap();
        assert_eq!(pins.core_phone, ["core.ping", "proximity"]);
        assert_eq!(pins.core_pc, ["core.ping", "elevated.usb"]);
        assert_eq!(pins.core_server, ["core.ping"]);

        let desktop = r#"fn x() { "not.this" }
mod capability_tests {
    const EVERY_OS: [&str; 2] = ["pc.power", "recorder"];
    #[cfg(target_os = "linux")]
    (nectarlink_core::PC_MIRROR_TOGGLE, "pc_mirror"),
}"#;
        assert_eq!(desktop_ids(desktop).unwrap(), ["pc.power", "recorder"]);

        let android = r#"class CapabilityListPinTest {
        assertEquals("perm.ask", PermissionAsks.CAPABILITY)
        // What this phone checks a PC offers.
        assertEquals("chat.messages", constant("CHAT_CAPABILITY"))
    }

    fun everyId() { listOf("media.watch", "app/x/Core.kt") }
    // ---- A PC that sends no list
    "files.send""#;
        assert_eq!(android_ids(android).unwrap(), ["perm.ask", "media.watch"]);
        assert!(android_ids("class CapabilityListPinTest {}").is_err());

        let daemon = r#"node_config.capabilities = match config.clipboard {
        ClipboardMode::Off => Vec::new(),
        _ => vec!["clip.write".into()],
    };"#;
        assert_eq!(daemon_ids(daemon).unwrap(), ["clip.write"]);
    }
}
