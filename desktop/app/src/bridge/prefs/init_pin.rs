// SPDX-License-Identifier: GPL-3.0-or-later
//! Pins what `Preferences::initialize` does, statement by statement: every
//! property it sets and the value it sets it to, in order, then every change
//! handler it connects, in order, with the handler's code. Read from the
//! source, because the object needs a running Qt to be built.
//!
//! The trace inlines the `project_*` and `connect_*` steps `initialize` calls
//! (by name, so their parameters must be named like the arguments passed), so
//! splitting it into steps keeps the trace the same. Whitespace, comments and
//! trailing commas don't count. After a deliberate change, run the test with
//! `NECTARLINK_BLESS=1` to rewrite `initialize_trace.txt`.

use std::path::{Path, PathBuf};

fn bridge_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("src/bridge")
}

/// `prefs.rs` first, then its child modules in name order.
fn sources() -> Vec<String> {
    let dir = bridge_dir();
    let mut sources = vec![std::fs::read_to_string(dir.join("prefs.rs")).unwrap()];
    let mut children: Vec<PathBuf> = std::fs::read_dir(dir.join("prefs"))
        .unwrap()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|e| e == "rs"))
        .collect();
    children.sort();
    sources.extend(children.iter().map(|path| std::fs::read_to_string(path).unwrap()));
    sources
}

fn is_word(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

/// One statement on one line: no whitespace except between two words, and no
/// trailing commas. String literals stay as written.
fn normalize(statement: &str) -> String {
    let mut out = String::new();
    let mut chars = statement.chars();
    let (mut space, mut in_string) = (false, false);
    while let Some(c) = chars.next() {
        if in_string {
            out.push(c);
            if c == '\\' {
                out.extend(chars.next());
            } else if c == '"' {
                in_string = false;
            }
        } else if c.is_whitespace() {
            space = true;
        } else {
            if space && out.ends_with(is_word) && is_word(c) {
                out.push(' ');
            }
            space = false;
            if matches!(c, ')' | ']' | '}') && out.ends_with(',') {
                out.pop();
            }
            in_string = c == '"';
            out.push(c);
        }
    }
    out
}

fn push(statements: &mut Vec<String>, current: &str) {
    let statement = normalize(current);
    if !statement.is_empty() {
        statements.push(statement);
    }
}

/// The top-level statements of a block, from just inside its `{` to its `}`.
fn block(src: &str) -> Vec<String> {
    let chars: Vec<char> = src.chars().collect();
    let mut statements = Vec::new();
    let mut current = String::new();
    let (mut depth, mut in_string, mut i) = (0usize, false, 0);
    while i < chars.len() {
        let c = chars[i];
        if in_string {
            current.push(c);
            if c == '\\' {
                current.push(chars[i + 1]);
                i += 1;
            } else if c == '"' {
                in_string = false;
            }
            i += 1;
            continue;
        }
        match c {
            '/' if chars.get(i + 1) == Some(&'/') => {
                while i < chars.len() && chars[i] != '\n' {
                    i += 1;
                }
                continue;
            }
            // A char literal is copied whole; any other quote is a lifetime or label.
            '\'' if chars.get(i + 1) == Some(&'\\') => {
                let end = (i + 3..chars.len()).find(|&j| chars[j] == '\'').expect("a closed char literal");
                current.extend(&chars[i..=end]);
                i = end + 1;
                continue;
            }
            '\'' if chars.get(i + 2) == Some(&'\'') => {
                current.extend(&chars[i..i + 3]);
                i += 3;
                continue;
            }
            '"' => in_string = true,
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' if depth == 0 => {
                assert_eq!(c, '}', "an unbalanced block");
                push(&mut statements, &current);
                return statements;
            }
            ')' | ']' | '}' => depth -= 1,
            ';' if depth == 0 => {
                push(&mut statements, &current);
                current.clear();
                i += 1;
                continue;
            }
            _ => {}
        }
        current.push(c);
        i += 1;
    }
    panic!("a block that never closes");
}

/// The statements of the one function called `name` in `sources`.
fn fn_body(sources: &[String], name: &str) -> Vec<String> {
    let needle = format!("fn {name}(");
    let mut found = sources.iter().filter_map(|source| source.find(&needle).map(|at| (source, at)));
    let (source, at) = found.next().unwrap_or_else(|| panic!("no `{needle}`"));
    assert!(found.next().is_none() && source.matches(&needle).count() == 1, "more than one `{needle}`");
    let open = at + source[at..].find('{').expect("a body");
    block(&source[open + 1..])
}

/// The step a statement calls, if it is `self.<step>(…)` or
/// `self.as_mut().<step>(…)` with a `project_` or `connect_` step.
fn step(statement: &str) -> Option<&str> {
    let rest = statement.strip_prefix("self.as_mut().").or_else(|| statement.strip_prefix("self."))?;
    let (name, _) = rest.split_once('(')?;
    let is_step = name.starts_with("project_") || name.starts_with("connect_");
    // The call is the whole statement: its `(` closes at the end.
    let args = rest.strip_prefix(name)?.strip_prefix('(')?.strip_suffix(')')?;
    let mut depth = 0i32;
    let closes_last = args.chars().all(|c| {
        depth += match c {
            '(' => 1,
            ')' => -1,
            _ => 0,
        };
        depth >= 0
    });
    (is_step && name.chars().all(is_word) && closes_last && depth == 0).then_some(name)
}

fn flatten(sources: &[String], statements: Vec<String>, trace: &mut Vec<String>) {
    for statement in statements {
        match step(&statement).map(str::to_owned) {
            Some(name) => flatten(sources, fn_body(sources, &name), trace),
            None => trace.push(statement),
        }
    }
}

#[test]
fn initialize_sets_and_connects_as_pinned() {
    let sources = sources();
    let mut trace = Vec::new();
    flatten(&sources, fn_body(&sources[..1], "initialize"), &mut trace);

    // Every value is set before the first handler is connected, so loading
    // them runs no handler and saves nothing.
    let first_handler =
        trace.iter().position(|s| s.starts_with("self.as_mut().on_")).expect("a connected handler");
    for (i, statement) in trace.iter().enumerate() {
        let sets =
            statement.starts_with("self.as_mut().set_") || statement.starts_with("self.as_mut().show_");
        assert!(!sets || i < first_handler, "set after a handler is connected: {statement}");
    }

    let path = bridge_dir().join("prefs/initialize_trace.txt");
    if std::env::var_os("NECTARLINK_BLESS").is_some() {
        std::fs::write(&path, trace.join("\n") + "\n").unwrap();
    }
    let golden = std::fs::read_to_string(&path).unwrap();
    let golden: Vec<&str> = golden.lines().collect();
    for (i, (now, golden)) in trace.iter().zip(&golden).enumerate() {
        assert_eq!(now.as_str(), *golden, "statement {} of initialize changed", i + 1);
    }
    assert_eq!(trace.len(), golden.len(), "initialize has a different number of statements");
}

#[test]
fn the_trace_ignores_layout_but_not_code() {
    let one = block("let a = f(x, y,\n    z,\n); // why\n self.as_mut().set_b(\"a  b\");\n}");
    assert_eq!(one, ["let a=f(x,y,z)", "self.as_mut().set_b(\"a  b\")"]);
    assert_eq!(block("let c = ';'; g('\\'', \"}\");}"), ["let c=';'", "g('\\'',\"}\")"]);
    assert_eq!(step("self.as_mut().connect_tray()"), Some("connect_tray"));
    assert_eq!(step("self.as_mut().project_settings(settings)"), Some("project_settings"));
    assert_eq!(step("self.as_mut().set_theme(x)"), None);
    assert_eq!(step("self.as_mut().connect_tray().release()"), None);
}
