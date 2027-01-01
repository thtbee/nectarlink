// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! What the bridge's QML singletons give QML, read from their source, for
//! the tests that check it. `qml_names.rs` checks the names QML uses.

/// The Rust files at `paths` (a file, or every `.rs` file under a
/// folder), relative to the crate, joined. Paths that don't exist are
/// left out.
pub(super) fn sources(paths: &[&str]) -> String {
    fn read(path: &std::path::Path, out: &mut String) {
        if path.is_dir() {
            let mut entries: Vec<_> = std::fs::read_dir(path).unwrap().flatten().map(|e| e.path()).collect();
            entries.sort();
            for entry in entries {
                read(&entry, out);
            }
        } else if path.is_file() && path.extension().is_some_and(|e| e == "rs") {
            out.push_str(&std::fs::read_to_string(path).unwrap());
            out.push('\n');
        }
    }
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut out = String::new();
    for path in paths {
        read(&root.join(path), &mut out);
    }
    assert!(!out.is_empty(), "nothing read from {paths:?}");
    out
}

/// `snake_case` as `#[auto_cxx_name]` names it for QML.
pub(super) fn camel(snake: &str) -> String {
    let mut out = String::new();
    let mut up = false;
    for c in snake.chars() {
        if c == '_' {
            up = true;
        } else if up {
            out.extend(c.to_uppercase());
            up = false;
        } else {
            out.push(c);
        }
    }
    out
}

pub(super) fn cxx_name(attributes: &[&str]) -> Option<String> {
    let attribute = attributes.iter().find(|a| a.contains("cxx_name"))?;
    Some(attribute.split('"').nth(1)?.to_owned())
}

/// `text` split at the commas outside brackets.
pub(super) fn split_top_level(text: &str) -> Vec<String> {
    let (mut parts, mut depth, mut current) = (Vec::new(), 0, String::new());
    for c in text.chars() {
        match c {
            '<' | '(' | '[' => depth += 1,
            '>' | ')' | ']' => depth -= 1,
            _ => {}
        }
        if c == ',' && depth == 0 {
            parts.push(std::mem::take(&mut current));
        } else {
            current.push(c);
        }
    }
    parts.push(current);
    parts.into_iter().map(|p| p.trim().to_owned()).filter(|p| !p.is_empty()).collect()
}

/// `fn name(self: ..., a: A, b: B) -> R;` as QML calls it: `name(A, B) -> R`.
pub(super) fn qml_signature(declaration: &str, attributes: &[&str], auto: bool) -> String {
    let rest = declaration.strip_prefix("fn ").unwrap();
    let open = rest.find('(').unwrap();
    let rust = &rest[..open];
    let name = cxx_name(attributes).unwrap_or_else(|| if auto { camel(rust) } else { rust.to_owned() });
    let mut depth = 0;
    let (close, _) = rest
        .char_indices()
        .skip_while(|&(i, _)| i < open)
        .find(|&(_, c)| {
            match c {
                '(' => depth += 1,
                ')' => depth -= 1,
                _ => {}
            }
            depth == 0
        })
        .unwrap();
    let types: Vec<String> = split_top_level(&rest[open + 1..close])
        .iter()
        .skip(1) // self
        .map(|p| p.split_once(':').unwrap().1.trim().to_owned())
        .collect();
    let mut signature = format!("{name}({})", types.join(", "));
    if let Some(ret) = rest[close + 1..].trim().trim_end_matches(';').trim().strip_prefix("->") {
        signature = format!("{signature} -> {}", ret.trim());
    }
    signature
}

/// What the `unsafe extern "RustQt"` blocks in `source` give QML, by the
/// names QML uses.
#[derive(Debug, Default)]
pub(super) struct Members {
    /// `name: Type`, plus any flag other than `cxx_name` in brackets.
    pub(super) properties: Vec<String>,
    pub(super) invokables: Vec<String>,
    pub(super) signals: Vec<String>,
}

pub(super) fn bridge_members(source: &str) -> Members {
    let mut members = Members::default();
    let (mut in_block, mut auto, mut auto_next) = (false, false, false);
    let mut attributes: Vec<&str> = Vec::new();
    // A declaration over several lines: (invokable, text so far, its attributes).
    let mut pending: Option<(bool, String, Vec<&str>)> = None;
    for line in source.lines().map(str::trim) {
        if let Some((invokable, mut text, attrs)) = pending.take() {
            text.push(' ');
            text.push_str(line);
            if line.ends_with(';') {
                let signature = qml_signature(&text, &attrs, auto);
                if invokable { members.invokables.push(signature) } else { members.signals.push(signature) }
            } else {
                pending = Some((invokable, text, attrs));
            }
            continue;
        }
        if line == "#[auto_cxx_name]" {
            auto_next = true;
            continue;
        }
        if line.starts_with("unsafe extern \"RustQt\"") {
            in_block = true;
            auto = std::mem::take(&mut auto_next);
            continue;
        }
        if !in_block {
            continue;
        }
        if line == "}" {
            in_block = false;
            continue;
        }
        if let Some(rest) = line.strip_prefix("#[qproperty(") {
            let rest = &rest[..rest.rfind(")]").unwrap()];
            let parts: Vec<&str> = rest.split(',').map(str::trim).collect();
            let name =
                cxx_name(&[line]).unwrap_or_else(|| if auto { camel(parts[1]) } else { parts[1].to_owned() });
            let mut entry = format!("{name}: {}", parts[0]);
            let flags: Vec<&str> =
                parts[2..].iter().copied().filter(|p| !p.starts_with("cxx_name")).collect();
            if !flags.is_empty() {
                entry = format!("{entry} ({})", flags.join(", "));
            }
            members.properties.push(entry);
            attributes.clear();
        } else if line.starts_with("#[") {
            attributes.push(line);
        } else if line.starts_with("fn ") {
            let invokable = attributes.contains(&"#[qinvokable]");
            if invokable || attributes.contains(&"#[qsignal]") {
                if line.ends_with(';') {
                    let signature = qml_signature(line, &attributes, auto);
                    if invokable {
                        members.invokables.push(signature);
                    } else {
                        members.signals.push(signature);
                    }
                } else {
                    pending = Some((invokable, line.to_owned(), attributes.clone()));
                }
            }
            attributes.clear();
        } else if !line.starts_with("//") {
            attributes.clear();
        }
    }
    members
}

pub(super) fn sorted(mut items: Vec<String>) -> Vec<String> {
    items.sort();
    items
}

pub(super) fn owned(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| (*s).to_owned()).collect()
}

/// The body of the first `fn name(` after `anchor`, up to its closing
/// brace (found by rustfmt's indentation).
pub(super) fn fn_body(source: &str, anchor: &str, name: &str) -> String {
    let from = source.find(anchor).unwrap_or_else(|| panic!("no {anchor:?}"));
    let at = from + source[from..].find(&format!("fn {name}(")).unwrap_or_else(|| panic!("no fn {name}"));
    let line_start = source[..at].rfind('\n').map_or(0, |i| i + 1);
    // Only the spaces: a `pub` in front isn't in the closing line.
    let indent = at - line_start - source[line_start..at].trim_start().len();
    let close = format!("{}}}", " ".repeat(indent));
    let mut body = Vec::new();
    for line in source[line_start..].lines().skip(1) {
        if line == close {
            return body.join("\n");
        }
        body.push(line);
    }
    panic!("fn {name} has no end");
}

pub(super) fn parse(json: &str) -> serde_json::Value {
    serde_json::from_str(json).expect("valid JSON")
}

/// The JSON value's shape: each string, number, bool and null by its kind,
/// objects and arrays kept as they are.
pub(super) fn shape(value: &serde_json::Value) -> serde_json::Value {
    use serde_json::Value;
    match value {
        Value::Null => "null".into(),
        Value::Bool(_) => "bool".into(),
        Value::Number(_) => "number".into(),
        Value::String(_) => "string".into(),
        Value::Array(items) => Value::Array(items.iter().map(shape).collect()),
        Value::Object(map) => Value::Object(map.iter().map(|(k, v)| (k.clone(), shape(v))).collect()),
    }
}

/// The keys of each `json!({ ... })` object written in `body`, sorted, each
/// object once.
pub(super) fn json_object_keys(body: &str) -> std::collections::BTreeSet<Vec<String>> {
    let bytes = body.as_bytes();
    let mut objects = std::collections::BTreeSet::new();
    let mut from = 0;
    while let Some(at) = body[from..].find("json!({") {
        let start = from + at + "json!(".len();
        from = start;
        let (mut depth, mut keys, mut i) = (0, Vec::new(), start);
        loop {
            match bytes[i] {
                b'"' => {
                    let mut end = i + 1;
                    while bytes[end] != b'"' {
                        end += if bytes[end] == b'\\' { 2 } else { 1 };
                    }
                    let after = body[end + 1..].trim_start();
                    if depth == 1 && after.starts_with(':') && !after.starts_with("::") {
                        keys.push(body[i + 1..end].to_owned());
                    }
                    i = end;
                }
                b'{' | b'(' | b'[' => depth += 1,
                b'}' | b')' | b']' => {
                    depth -= 1;
                    if depth == 0 {
                        break;
                    }
                }
                _ => {}
            }
            i += 1;
        }
        keys.sort();
        objects.insert(keys);
    }
    objects
}

pub(super) fn key_sets(objects: &[&[&str]]) -> std::collections::BTreeSet<Vec<String>> {
    objects.iter().map(|keys| sorted(owned(keys))).collect()
}

/// What `initialize` in `impl cxx_qt::Initialize for qobject::<type_name>`
/// sets as QML first sees it: each `self.as_mut().set_<name>(<value>)`, as
/// `(name, value)` with the whitespace taken out, in order.
pub(super) fn initialize_sets(source: &str, type_name: &str) -> Vec<(String, String)> {
    let anchor = format!("impl cxx_qt::Initialize for qobject::{type_name}");
    let body = fn_body(source, &anchor, "initialize");
    let code: String = body.chars().filter(|c| !c.is_whitespace()).collect();
    let mut set = Vec::new();
    let mut rest = code.as_str();
    while let Some(at) = rest.find("self.as_mut().set_") {
        rest = &rest[at + "self.as_mut().set_".len()..];
        let open = rest.find('(').unwrap();
        let mut depth = 0;
        let (close, _) = rest
            .char_indices()
            .skip_while(|&(i, _)| i < open)
            .find(|&(_, c)| {
                match c {
                    '(' => depth += 1,
                    ')' => depth -= 1,
                    _ => {}
                }
                depth == 0
            })
            .unwrap();
        set.push((rest[..open].to_owned(), rest[open + 1..close].to_owned()));
        rest = &rest[close..];
    }
    set
}
