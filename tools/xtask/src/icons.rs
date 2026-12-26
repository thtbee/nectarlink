// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! `cargo xtask icons [--check]`: the desktop app's icons, from
//! `docs/design/icons.json`.
//!
//! - cuts the vendored Material Symbols Rounded font down to the glyphs the
//!   app uses (`assets/icons/MaterialSymbolsRounded-NL.ttf`, through fontTools,
//!   `tools/xtask/subset_icons.py`), and records what it was cut from next to
//!   it (`…-NL.txt`);
//! - writes `desktop/app/qml/Icons.qml`: each glyph's code point, the glyphs
//!   that flip in right-to-left layouts, the stroke drawings the glyphs had
//!   before Material Symbols (which Icon draws instead), and the vector marks
//!   (the NectarLink mark from `desktop/app/src/mark.rs`, the brands from
//!   `icons.json`);
//! - writes the Linux symbolic icon from the same mark geometry.
//!
//! `--check` (CI) needs no Python: it fails if any of these is out of date,
//! with the font compared through its record of inputs and its hash.
//!
//! `cargo xtask hicolor <dir>`: the mark as the Linux packages' hicolor
//! icons, every size drawn from `mark.rs`.

use std::{
    collections::BTreeMap,
    fmt::Write as _,
    fs,
    path::{Path, PathBuf},
    process::Command,
};

use anyhow::{Context, Result, bail};
use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::mark;

const SPEC: &str = "docs/design/icons.json";
const QML_OUT: &str = "desktop/app/qml/Icons.qml";
const FONT_OUT: &str = "assets/icons/MaterialSymbolsRounded-NL.ttf";
const RECORD_OUT: &str = "assets/icons/MaterialSymbolsRounded-NL.txt";
const SYMBOLIC_OUT: &str = "desktop/packaging/linux/nectarlink-symbolic.svg";
const SUBSET_SCRIPT: &str = "tools/xtask/subset_icons.py";

/// The Linux packages' hicolor sizes.
const HICOLOR_SIZES: &[usize] = &[16, 22, 24, 32, 48, 64, 128, 256, 512];

/// The icon spec, read from `icons.json`.
#[derive(Debug)]
struct Spec {
    source: String,
    sha256: String,
    family: String,
    /// Axis tag → (min, max), in tag order.
    axes: BTreeMap<String, (f64, f64)>,
    fonttools: String,
    /// QML name → glyph.
    glyphs: BTreeMap<String, Glyph>,
    /// QML name → its stroke drawing from before Material Symbols, an SVG
    /// path on a 24×24 grid.
    strokes: BTreeMap<String, String>,
    /// QML name → SVG path on a 24×24 grid.
    paths: BTreeMap<String, String>,
}

#[derive(Debug)]
struct Glyph {
    material: String,
    mirror: bool,
    codepoint: u32,
}

pub fn run(check: bool) -> Result<()> {
    let root = crate::repo_root();
    let source = fs::read_to_string(root.join(SPEC)).with_context(|| format!("reading {SPEC}"))?;
    let json: Value = serde_json::from_str(&source).with_context(|| format!("parsing {SPEC}"))?;
    let codepoints_path = json
        .pointer("/font/codepoints")
        .and_then(Value::as_str)
        .context("icons.json: missing font.codepoints")?;
    let codepoints = fs::read_to_string(root.join(codepoints_path))
        .with_context(|| format!("reading {codepoints_path}"))?;
    let spec = parse_spec(&json, &parse_codepoints(&codepoints)?)?;

    let font_source =
        fs::read(root.join(&spec.source)).with_context(|| format!("reading {}", spec.source))?;
    let source_hash = sha256(&font_source);
    if source_hash != spec.sha256 {
        bail!("{} has sha256 {source_hash}, icons.json pins {}", spec.source, spec.sha256);
    }

    let qml = render_qml(&spec)?;
    let svg = mark::symbolic_svg();
    let record_head = record_head(&spec);

    if check {
        let mut stale = Vec::new();
        for (path, want) in [(QML_OUT, &qml), (SYMBOLIC_OUT, &svg)] {
            if read_text(&root.join(path)) != *want {
                stale.push(path.to_owned());
            }
        }
        let record = read_text(&root.join(RECORD_OUT));
        let font = fs::read(root.join(FONT_OUT)).unwrap_or_default();
        if !record_matches(&record, &record_head, &sha256(&font)) {
            stale.push(FONT_OUT.to_owned());
        }
        if !stale.is_empty() {
            bail!("out of date: {}; run `cargo xtask icons`", stale.join(", "));
        }
        println!("icons are up to date");
        return Ok(());
    }

    let font_out = root.join(FONT_OUT);
    if let Some(dir) = font_out.parent() {
        fs::create_dir_all(dir)?;
    }
    subset_font(&root, &spec, &font_out)?;
    let font = fs::read(&font_out).with_context(|| format!("reading {FONT_OUT}"))?;
    let record = format!("{record_head}output sha256={}\n", sha256(&font));
    for (path, content) in
        [(RECORD_OUT, record.as_str()), (QML_OUT, qml.as_str()), (SYMBOLIC_OUT, svg.as_str())]
    {
        fs::write(root.join(path), content).with_context(|| format!("writing {path}"))?;
        println!("wrote {path}");
    }
    println!("wrote {FONT_OUT} ({} glyphs, {} KB)", spec.glyphs.len(), font.len().div_ceil(1024));
    Ok(())
}

/// `cargo xtask hicolor <dir>`: `<dir>/<n>x<n>/apps/nectarlink.png` at every
/// hicolor size and `<dir>/symbolic/apps/nectarlink-symbolic.svg`.
pub fn hicolor(args: &[&str]) -> Result<()> {
    let [dir] = args else {
        bail!("usage: cargo xtask hicolor <icons/hicolor folder>");
    };
    let dir = PathBuf::from(dir);
    for &size in HICOLOR_SIZES {
        let apps = dir.join(format!("{size}x{size}/apps"));
        fs::create_dir_all(&apps).with_context(|| format!("creating {}", apps.display()))?;
        fs::write(apps.join("nectarlink.png"), mark::render_png(size))?;
    }
    let symbolic = dir.join("symbolic/apps");
    fs::create_dir_all(&symbolic)?;
    fs::write(symbolic.join("nectarlink-symbolic.svg"), mark::symbolic_svg())?;
    println!("wrote the hicolor icons to {}", dir.display());
    Ok(())
}

fn read_text(path: &Path) -> String {
    fs::read_to_string(path).unwrap_or_default().replace("\r\n", "\n")
}

fn sha256(bytes: &[u8]) -> String {
    Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}

/// `name codepoint` lines (the `.codepoints` file next to the font).
fn parse_codepoints(text: &str) -> Result<BTreeMap<String, u32>> {
    let mut map = BTreeMap::new();
    for line in text.lines().filter(|l| !l.trim().is_empty()) {
        let (name, hex) = line.split_once(' ').with_context(|| format!("bad codepoints line {line:?}"))?;
        let cp = u32::from_str_radix(hex.trim(), 16).with_context(|| format!("bad codepoint in {line:?}"))?;
        map.insert(name.to_owned(), cp);
    }
    Ok(map)
}

/// Icons.qml's own properties, which no glyph may be named.
const RESERVED: &[&str] = &["fontFamily", "mirrored", "strokes"];

/// Whether `name` can be a QML property: a lowercase first letter, then
/// letters and digits.
fn is_property_name(name: &str) -> bool {
    let mut chars = name.chars();
    chars.next().is_some_and(|c| c.is_ascii_lowercase()) && chars.all(|c| c.is_ascii_alphanumeric())
}

fn parse_spec(json: &Value, codepoints: &BTreeMap<String, u32>) -> Result<Spec> {
    let font = json.get("font").context("icons.json: missing font")?;
    let text = |key: &str| {
        font.get(key)
            .and_then(Value::as_str)
            .map(str::to_owned)
            .with_context(|| format!("icons.json: font.{key}"))
    };
    let mut axes = BTreeMap::new();
    for (tag, span) in font.get("axes").and_then(Value::as_object).context("icons.json: font.axes")? {
        let pair =
            span.as_array().filter(|a| a.len() == 2).with_context(|| format!("axis {tag}: [min, max]"))?;
        let (low, high) = (pair[0].as_f64(), pair[1].as_f64());
        let (Some(low), Some(high)) = (low, high) else { bail!("axis {tag}: numbers") };
        if low > high {
            bail!("axis {tag}: {low} > {high}");
        }
        axes.insert(tag.clone(), (low, high));
    }
    let mut glyphs = BTreeMap::new();
    for (name, value) in json.get("glyphs").and_then(Value::as_object).context("icons.json: glyphs")? {
        if !is_property_name(name) || RESERVED.contains(&name.as_str()) {
            bail!("icons.json: {name:?} can't be a QML property name");
        }
        let (material, mirror) = match value {
            Value::String(material) => (material.clone(), false),
            Value::Object(o) => (
                o.get("glyph").and_then(Value::as_str).with_context(|| format!("{name}: glyph"))?.to_owned(),
                o.get("mirror").and_then(Value::as_bool).unwrap_or(false),
            ),
            _ => bail!("icons.json: {name} is neither a glyph name nor {{glyph, mirror}}"),
        };
        let codepoint =
            *codepoints.get(&material).with_context(|| format!("{name}: no glyph {material:?}"))?;
        glyphs.insert(name.clone(), Glyph { material, mirror, codepoint });
    }
    let strokes = parse_strokes(json, &glyphs)?;
    let mut paths = BTreeMap::new();
    for (name, value) in json.get("paths").and_then(Value::as_object).context("icons.json: paths")? {
        if !is_property_name(name) || glyphs.contains_key(name) || name.starts_with("mark") {
            bail!("icons.json: path {name:?} clashes or can't be a QML property name");
        }
        let d = value.as_str().with_context(|| format!("{name}: an SVG path"))?;
        if d.contains('"') {
            bail!("icons.json: path {name} has a quote");
        }
        paths.insert(name.clone(), d.to_owned());
    }
    Ok(Spec {
        source: text("source")?,
        sha256: text("sha256")?,
        family: text("family")?,
        axes,
        fonttools: text("fonttools")?,
        glyphs,
        strokes,
        paths,
    })
}

/// `strokes`: name → SVG path, for names in `glyphs` (`$` keys are notes).
/// Icon looks a drawing up by glyph, so names that share a glyph must share
/// a drawing, or all have none.
fn parse_strokes(json: &Value, glyphs: &BTreeMap<String, Glyph>) -> Result<BTreeMap<String, String>> {
    let mut strokes = BTreeMap::new();
    let Some(value) = json.get("strokes") else { return Ok(strokes) };
    let object = value.as_object().context("icons.json: strokes is an object")?;
    for (name, value) in object.iter().filter(|(name, _)| !name.starts_with('$')) {
        if !glyphs.contains_key(name) {
            bail!("icons.json: stroke {name:?} has no glyph");
        }
        let d = value.as_str().with_context(|| format!("stroke {name}: an SVG path"))?;
        if d.is_empty() || d.contains('"') {
            bail!("icons.json: stroke {name} is empty or has a quote");
        }
        strokes.insert(name.clone(), d.to_owned());
    }
    let mut by_codepoint: BTreeMap<u32, Vec<&str>> = BTreeMap::new();
    for (name, glyph) in glyphs {
        by_codepoint.entry(glyph.codepoint).or_default().push(name);
    }
    for names in by_codepoint.values().filter(|names| names.len() > 1) {
        let drawings: Vec<Option<&String>> = names.iter().map(|n| strokes.get(*n)).collect();
        if drawings.iter().any(|d| *d != drawings[0]) {
            bail!("icons.json: {} share a glyph but not a stroke drawing", names.join(", "));
        }
    }
    Ok(strokes)
}

/// A code point as a QML string escape (a surrogate pair above the BMP).
fn escape(cp: u32) -> String {
    let c = char::from_u32(cp).unwrap_or(char::REPLACEMENT_CHARACTER);
    let mut units = [0u16; 2];
    c.encode_utf16(&mut units).iter().map(|u| format!("\\u{u:04x}")).collect()
}

/// The code points the font keeps, in order, without repeats.
fn codepoint_list(spec: &Spec) -> Vec<u32> {
    let mut list: Vec<u32> = spec.glyphs.values().map(|g| g.codepoint).collect();
    list.sort_unstable();
    list.dedup();
    list
}

/// The stroke drawings by code point, each with the names that use it.
fn stroke_list(spec: &Spec) -> BTreeMap<u32, (Vec<&str>, &str)> {
    let mut list: BTreeMap<u32, (Vec<&str>, &str)> = BTreeMap::new();
    for (name, d) in &spec.strokes {
        let entry = list.entry(spec.glyphs[name].codepoint).or_insert_with(|| (Vec::new(), d.as_str()));
        entry.0.push(name.as_str());
    }
    list
}

fn axes_arg(spec: &Spec) -> String {
    spec.axes.iter().map(|(tag, (low, high))| format!("{tag}={low}:{high}")).collect::<Vec<_>>().join(",")
}

/// Everything the font is cut from: if any of it changes, the font is stale.
fn record_head(spec: &Spec) -> String {
    let codepoints: Vec<String> = codepoint_list(spec).iter().map(|cp| format!("{cp:04x}")).collect();
    format!(
        "# What `cargo xtask icons` cut {FONT_OUT} from. Do not edit.\n\
         source {} sha256={}\n\
         fonttools {}\n\
         family {}\n\
         axes {}\n\
         codepoints {}\n",
        spec.source,
        spec.sha256,
        spec.fonttools,
        spec.family,
        axes_arg(spec),
        codepoints.join(" "),
    )
}

fn record_matches(record: &str, head: &str, font_hash: &str) -> bool {
    record.strip_prefix(head).is_some_and(|rest| rest.trim_end() == format!("output sha256={font_hash}"))
}

fn python() -> Result<String> {
    let candidates: Vec<String> = match std::env::var("PYTHON") {
        Ok(p) if !p.is_empty() => vec![p],
        _ => vec!["python3".into(), "python".into()],
    };
    for candidate in &candidates {
        let works = Command::new(candidate)
            .arg("--version")
            .output()
            .is_ok_and(|o| o.status.success() && !o.stdout.is_empty());
        if works {
            return Ok(candidate.clone());
        }
    }
    bail!("no Python found (tried {}); set PYTHON", candidates.join(", "))
}

fn subset_font(root: &Path, spec: &Spec, out: &Path) -> Result<()> {
    let codepoints: Vec<String> = codepoint_list(spec).iter().map(|cp| format!("{cp:04x}")).collect();
    let status = Command::new(python()?)
        .arg(root.join(SUBSET_SCRIPT))
        .arg("--source")
        .arg(root.join(&spec.source))
        .arg("--output")
        .arg(out)
        .args(["--family", spec.family.as_str(), "--fonttools", spec.fonttools.as_str()])
        .args(["--axes", axes_arg(spec).as_str(), "--codepoints", codepoints.join(",").as_str()])
        .current_dir(root)
        .status()
        .context("running the subset script")?;
    if !status.success() {
        bail!("cutting the icon font failed ({status})");
    }
    Ok(())
}

fn render_qml(spec: &Spec) -> Result<String> {
    let mut out = String::new();
    writeln!(out, "// SPDX-License-Identifier: GPL-3.0-or-later")?;
    writeln!(out, "// Generated from docs/design/icons.json by `cargo xtask icons`. Do not edit.")?;
    writeln!(out, "pragma Singleton")?;
    writeln!(out, "import QtQuick")?;
    writeln!(out)?;
    writeln!(out, "// The app's icons. Glyphs are Material Symbols Rounded code points, each a")?;
    writeln!(out, "// one-character string, for Icon's `name`; the marks are filled outlines on")?;
    writeln!(out, "// a 24×24 grid for PathIcon.")?;
    writeln!(out, "QtObject {{")?;
    writeln!(out, "    // The bundled icon font (assets/icons), renamed so an installed copy of")?;
    writeln!(out, "    // Material Symbols can't stand in for it.")?;
    writeln!(out, "    readonly property string fontFamily: \"{}\"", spec.family)?;
    writeln!(out, "    // Glyphs that point one way: Icon flips them in right-to-left layouts.")?;
    let mirrored: Vec<String> = {
        let mut cps: Vec<u32> = spec.glyphs.values().filter(|g| g.mirror).map(|g| g.codepoint).collect();
        cps.sort_unstable();
        cps.dedup();
        cps.iter().map(|&cp| format!("\"{}\": true", escape(cp))).collect()
    };
    writeln!(out, "    readonly property var mirrored: ({{ {} }})", mirrored.join(", "))?;
    writeln!(out, "    // The stroke drawings the glyphs had before Material Symbols, SVG paths on")?;
    writeln!(out, "    // a 24×24 grid (round caps and joins), by glyph: Icon draws these instead.")?;
    writeln!(out, "    // Glyphs added since have none and are drawn as glyphs.")?;
    writeln!(out, "    readonly property var strokes: ({{")?;
    for (codepoint, (names, d)) in stroke_list(spec) {
        writeln!(out, "        \"{}\": \"{d}\", // {}", escape(codepoint), names.join(", "))?;
    }
    writeln!(out, "    }})")?;
    writeln!(out)?;
    for (name, glyph) in &spec.glyphs {
        writeln!(
            out,
            "    readonly property string {name}: \"{}\" // {}",
            escape(glyph.codepoint),
            glyph.material
        )?;
    }
    writeln!(out)?;
    writeln!(out, "    // The NectarLink mark in one colour (desktop/app/src/mark.rs). PathIcon")?;
    writeln!(out, "    // draws `markLarge` from 32 device pixels up: a gap sets the drop apart")?;
    writeln!(out, "    // from the loops where there are enough pixels for it.")?;
    writeln!(
        out,
        "    readonly property string mark: \"{}\"",
        mark::svg_path(&mark::glyph_outlines(false), 24.0)
    )?;
    writeln!(
        out,
        "    readonly property string markLarge: \"{}\"",
        mark::svg_path(&mark::glyph_outlines(true), 24.0)
    )?;
    if !spec.paths.is_empty() {
        writeln!(out, "    // Brand marks, from Simple Icons (CC0).")?;
    }
    for (name, d) in &spec.paths {
        writeln!(out, "    readonly property string {name}: \"{d}\"")?;
    }
    writeln!(out, "}}")?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn checked_in_spec() -> Spec {
        let root = crate::repo_root();
        let json: Value = serde_json::from_str(&fs::read_to_string(root.join(SPEC)).unwrap()).unwrap();
        let codepoints = fs::read_to_string(root.join(json["font"]["codepoints"].as_str().unwrap())).unwrap();
        parse_spec(&json, &parse_codepoints(&codepoints).unwrap()).unwrap()
    }

    #[test]
    fn every_glyph_in_the_spec_is_in_the_font() {
        let spec = checked_in_spec();
        assert!(spec.glyphs.len() > 100);
        assert_eq!(spec.glyphs["home"].material, "home");
        assert!(spec.glyphs["back"].mirror && !spec.glyphs["home"].mirror);
        assert_eq!(spec.axes["wght"], (200.0, 400.0));
    }

    #[test]
    fn the_checked_in_icons_qml_is_current() {
        let spec = checked_in_spec();
        let want = render_qml(&spec).unwrap();
        assert_eq!(read_text(&crate::repo_root().join(QML_OUT)), want, "run `cargo xtask icons`");
    }

    #[test]
    fn escapes_code_points_for_qml() {
        assert_eq!(escape(0xe9b2), "\\ue9b2");
        assert_eq!(escape(0x1f600), "\\ud83d\\ude00");
    }

    #[test]
    fn rejects_unknown_glyphs_and_bad_names() {
        let codepoints = parse_codepoints("home e9b2\nsearch e8b6\n").unwrap();
        let spec = |glyphs: Value| {
            serde_json::json!({
                "font": {"source": "s", "sha256": "h", "codepoints": "c", "family": "F",
                         "axes": {"wght": [200, 400]}, "fonttools": "1"},
                "glyphs": glyphs, "paths": {}
            })
        };
        assert!(parse_spec(&spec(serde_json::json!({"home": "home"})), &codepoints).is_ok());
        assert!(parse_spec(&spec(serde_json::json!({"home": "nope"})), &codepoints).is_err());
        assert!(parse_spec(&spec(serde_json::json!({"Home": "home"})), &codepoints).is_err());
        assert!(parse_spec(&spec(serde_json::json!({"two-words": "home"})), &codepoints).is_err());
        assert!(parse_spec(&spec(serde_json::json!({"strokes": "home"})), &codepoints).is_err());
    }

    #[test]
    fn strokes_belong_to_glyphs_and_agree_where_glyphs_are_shared() {
        let codepoints = parse_codepoints("home e9b2\nvolume_up e050\n").unwrap();
        let spec = |strokes: Value| {
            serde_json::json!({
                "font": {"source": "s", "sha256": "h", "codepoints": "c", "family": "F",
                         "axes": {"wght": [200, 400]}, "fonttools": "1"},
                "glyphs": {"home": "home", "speaker": "volume_up", "volumeUp": "volume_up"},
                "strokes": strokes, "paths": {}
            })
        };
        let parsed = parse_spec(
            &spec(serde_json::json!({"$note": "n", "home": "M1 1", "speaker": "M2 2", "volumeUp": "M2 2"})),
            &codepoints,
        )
        .unwrap();
        assert_eq!(parsed.strokes.len(), 3, "notes are skipped");
        let list = stroke_list(&parsed);
        assert_eq!(list[&0xe050], (vec!["speaker", "volumeUp"], "M2 2"));
        assert_eq!(list[&0xe9b2], (vec!["home"], "M1 1"));
        let qml = render_qml(&parsed).unwrap();
        assert!(qml.contains("        \"\\ue050\": \"M2 2\", // speaker, volumeUp\n"));
        // A glyph without a stroke stays a glyph; no `strokes` at all is fine.
        assert!(parse_spec(&spec(serde_json::json!({"home": "M1 1"})), &codepoints).is_ok());
        let mut bare = spec(serde_json::json!({}));
        bare.as_object_mut().unwrap().remove("strokes");
        assert!(parse_spec(&bare, &codepoints).unwrap().strokes.is_empty());
        // A stroke for a name that isn't a glyph, a shared glyph drawn two
        // ways or only half drawn, an empty path.
        assert!(parse_spec(&spec(serde_json::json!({"nope": "M1 1"})), &codepoints).is_err());
        assert!(
            parse_spec(&spec(serde_json::json!({"speaker": "M2 2", "volumeUp": "M3 3"})), &codepoints)
                .is_err()
        );
        assert!(parse_spec(&spec(serde_json::json!({"speaker": "M2 2"})), &codepoints).is_err());
        assert!(parse_spec(&spec(serde_json::json!({"home": ""})), &codepoints).is_err());
    }

    #[test]
    fn every_glyph_from_before_material_symbols_keeps_its_stroke() {
        let spec = checked_in_spec();
        assert!(spec.strokes.len() > 100);
        assert!(spec.strokes["home"].starts_with("M3 10a2 2 0 0 1 .71-1.53"));
        assert_eq!(spec.strokes["volumeUp"], spec.strokes["speaker"]);
        // Added after Material Symbols, drawn like the old "open elsewhere".
        assert_eq!(spec.strokes["popOut"], spec.strokes["openExternal"]);
        assert!(!spec.strokes.contains_key("gamepad"), "added after Material Symbols: a glyph");
    }

    #[test]
    fn the_record_ties_the_font_to_its_inputs() {
        let spec = checked_in_spec();
        let head = record_head(&spec);
        assert!(head.contains("axes FILL=0:1,GRAD=-25:0,opsz=20:40,wght=200:400"));
        let record = format!("{head}output sha256=abc\n");
        assert!(record_matches(&record, &head, "abc"));
        assert!(!record_matches(&record, &head, "abd"));
        assert!(!record_matches(&record.replace("wght=200", "wght=300"), &head, "abc"));
    }
}
