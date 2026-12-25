// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! The iPhone app's part of `tokens`: `Tokens.swift` for its design package,
//! and the bundled fonts it shows Graphite's titles and labels in (a Swift
//! package can only bundle files inside its own folder, so they're copied there
//! from `assets/fonts`, the only place to change them).

use std::{fs, path::Path};

use anyhow::{Context, Result, bail};
use serde_json::Value;

use crate::ROLES;

/// The generated Swift, from the repository's root.
pub const TOKENS_OUT: &str = "ios/Packages/NectarlinkDesign/Sources/NectarlinkDesign/Tokens.swift";

/// The fonts the package bundles, in both places.
const FONTS_FROM: &str = "assets/fonts";
const FONTS_TO: &str = "ios/Packages/NectarlinkDesign/Sources/NectarlinkDesign/Fonts";
const FONTS: &[&str] = &[
    "InstrumentSerif-Regular.ttf",
    "SpaceMono-Regular.ttf",
    "SpaceMono-Bold.ttf",
    "OFL-InstrumentSerif.txt",
    "OFL-SpaceMono.txt",
];

/// Copies the fonts into the package, or with `check` returns the ones that differ.
pub fn fonts(root: &Path, check: bool) -> Result<Vec<String>> {
    let mut stale = Vec::new();
    for name in FONTS {
        let from = format!("{FONTS_FROM}/{name}");
        let to = format!("{FONTS_TO}/{name}");
        let source = fs::read(root.join(&from)).with_context(|| format!("reading {from}"))?;
        let out = root.join(&to);
        if fs::read(&out).is_ok_and(|copy| copy == source) {
            continue;
        }
        if check {
            stale.push(to);
        } else {
            fs::create_dir_all(root.join(FONTS_TO))?;
            fs::write(&out, source).with_context(|| format!("writing {to}"))?;
            println!("wrote {to}");
        }
    }
    Ok(stale)
}

/// `#RRGGBB` as a Swift literal: `0x8A5100`.
fn hex(value: Option<&Value>, what: &str) -> Result<String> {
    let color = value.and_then(Value::as_str).with_context(|| format!("missing {what}"))?;
    if !crate::is_hex_color(color) {
        bail!("{what}: {color:?} is not a #RRGGBB color");
    }
    Ok(format!("0x{}", color[1..].to_ascii_uppercase()))
}

/// A `Palette(...)` expression; `status` holds its warning and error colors.
fn palette(colors: &Value, status: &Value, indent: usize) -> Result<String> {
    let pad = " ".repeat(indent);
    let mut lines = vec!["Palette(".to_owned()];
    for role in ROLES {
        lines.push(format!("{pad}    {role}: {},", hex(colors.get(*role), role)?));
    }
    for role in ["warning", "error"] {
        lines.push(format!("{pad}    {role}: {},", hex(status.get(role), role)?));
    }
    lines.push(format!("{pad}    onError: {}", hex(status.get("onError"), "onError")?));
    lines.push(format!("{pad})"));
    Ok(lines.join("\n"))
}

pub fn tokens(tokens: &Value) -> Result<String> {
    let at = |path: &str| tokens.pointer(path).with_context(|| format!("missing {path}"));
    let number = |path: &str| at(path)?.as_f64().with_context(|| format!("{path} is not a number"));
    let bloom = at("/themes/bloom")?;
    let seeds = bloom.get("seeds").and_then(Value::as_object).context("missing seeds")?;
    let default_seed = bloom.get("defaultSeed").and_then(Value::as_str).context("missing defaultSeed")?;
    if !seeds.contains_key(default_seed) {
        bail!("defaultSeed {default_seed:?} is not one of the seeds");
    }

    let mut out: Vec<String> = vec![
        "// SPDX-License-Identifier: GPL-3.0-or-later".into(),
        "// Generated from docs/design/tokens.json by `cargo xtask tokens`. Do not edit.".into(),
        String::new(),
        "/// A color preset for Bloom.".into(),
        "public enum NLSeed: String, CaseIterable, Codable, Sendable, Identifiable {".into(),
    ];
    out.extend(seeds.keys().map(|name| format!("    case {name}")));
    out.extend([
        String::new(),
        format!("    public static let standard = NLSeed.{default_seed}"),
        String::new(),
        "    public var id: String { rawValue }".into(),
        "}".into(),
        String::new(),
        "/// One theme variant's colors, as 0xRRGGBB.".into(),
        "struct Palette: Equatable, Sendable {".into(),
    ]);
    out.extend(ROLES.iter().chain(&["warning", "error", "onError"]).map(|r| format!("    var {r}: UInt32")));
    out.extend([
        "}".into(),
        String::new(),
        "/// A look's corner radii.".into(),
        "struct ShapeScale: Equatable, Sendable {".into(),
    ]);
    const SHAPES: [&str; 6] = ["xs", "sm", "md", "lg", "xl", "full"];
    out.extend(SHAPES.iter().map(|s| format!("    var {s}: Double")));
    out.extend([
        "}".into(),
        String::new(),
        "struct SpringValues: Equatable, Sendable {".into(),
        "    var stiffness: Double".into(),
        "    var damping: Double".into(),
        "}".into(),
        String::new(),
        "enum Tokens {".into(),
        "    static func seedColor(_ seed: NLSeed) -> UInt32 {".into(),
        "        switch seed {".into(),
    ]);
    for (name, def) in seeds {
        out.push(format!("        case .{name}: {}", hex(def.get("seed"), name)?));
    }
    out.extend(["        }".into(), "    }".into()]);

    for mode in ["light", "dark"] {
        let status = bloom.pointer(&format!("/status/{mode}")).context("missing bloom status")?;
        out.push(String::new());
        out.push(format!("    static func bloom{}(_ seed: NLSeed) -> Palette {{", capitalized(mode)));
        out.push("        switch seed {".into());
        for (name, def) in seeds {
            let colors = def.get(mode).with_context(|| format!("missing {name}.{mode}"))?;
            out.push(format!("        case .{name}: {}", palette(colors, status, 8)?));
        }
        out.extend(["        }".into(), "    }".into()]);
    }
    for variant in ["paper", "slate"] {
        let colors = at(&format!("/themes/graphite/variants/{variant}"))?;
        out.push(String::new());
        out.push(format!(
            "    static let graphite{} = {}",
            capitalized(variant),
            palette(colors, colors, 4)?
        ));
    }

    out.push(String::new());
    for theme in ["bloom", "graphite"] {
        let corners = SHAPES
            .iter()
            .map(|s| Ok(format!("{s}: {}", number(&format!("/themes/{theme}/shape/{s}"))?)))
            .collect::<Result<Vec<_>>>()?;
        out.push(format!("    static let {theme}Shape = ShapeScale({})", corners.join(", ")));
    }

    // The sizes are Apple's own text styles, which grow with the text size chosen in iOS.
    out.extend([String::new(), "    // Spacing between letters, in em (typography).".into()]);
    for (name, path) in [
        ("display", "/typography/displaySmall/tracking"),
        ("title", "/typography/headline/tracking"),
        ("code", "/typography/code/tracking"),
        ("graphiteLabel", "/themes/graphite/label/tracking"),
    ] {
        out.push(format!("    static let {name}Tracking: Double = {}", number(path)?));
    }

    out.extend([String::new(), "    // Layout.".into()]);
    out.push(format!("    static let screenPadding: Double = {}", number("/layout/phone/screenPadding")?));
    out.push(format!("    static let gutter: Double = {}", number("/layout/phone/gutter")?));

    out.extend([
        String::new(),
        "    // Motion: springs for movement, durations (in seconds) only for fades.".into(),
    ]);
    for spring in ["gentle", "standard", "snappy"] {
        out.push(format!(
            "    static let spring{} = SpringValues(stiffness: {}, damping: {})",
            capitalized(spring),
            number(&format!("/motion/spring/{spring}/stiffness"))?,
            number(&format!("/motion/spring/{spring}/damping"))?,
        ));
    }
    for fade in ["fast", "normal"] {
        let seconds = number(&format!("/motion/fade/{fade}"))? / 1000.0;
        out.push(format!("    static let fade{}: Double = {seconds}", capitalized(fade)));
    }
    out.push(format!("    static let pressScale: Double = {}", number("/motion/pressScale")?));

    out.extend([String::new(), "    // Icon sizes.".into()]);
    for (size, name) in [("xs", "Small"), ("md", "Medium"), ("lg", "Large"), ("2xl", "Huge")] {
        out.push(format!("    static let icon{name}: Double = {}", number(&format!("/icons/sizes/{size}"))?));
    }

    out.extend([String::new(), "    // The NectarLink mark: honey on any theme.".into()]);
    for mode in ["Light", "Dark"] {
        let color = at(&format!("/brand/mark{mode}"))?;
        out.push(format!("    static let mark{mode}: UInt32 = {}", hex(Some(color), "brand mark")?));
    }
    out.push("}".into());
    out.push(String::new());
    Ok(out.join("\n"))
}

fn capitalized(name: &str) -> String {
    let mut name = name.to_owned();
    name[..1].make_ascii_uppercase();
    name
}

#[cfg(test)]
mod tests {
    use super::*;

    fn checked_in() -> Value {
        serde_json::from_str(&fs::read_to_string(crate::repo_root().join(crate::TOKENS)).unwrap()).unwrap()
    }

    #[test]
    fn has_every_seed_in_both_modes_and_graphites_variants() {
        let json = checked_in();
        let swift = tokens(&json).unwrap();
        for seed in json.pointer("/themes/bloom/seeds").unwrap().as_object().unwrap().keys() {
            assert!(swift.contains(&format!("    case {seed}\n")), "{seed}");
            assert_eq!(swift.matches(&format!("case .{seed}: Palette(")).count(), 2, "{seed}");
        }
        assert!(swift.contains("primary: 0x8A5100,"));
        assert!(swift.contains("static let graphitePaper = Palette("));
        assert!(swift.contains("static let graphiteSlate = Palette("));
        assert!(swift.contains("static let fadeFast: Double = 0.12\n"));
        assert!(swift.ends_with("}\n"));
    }

    #[test]
    fn a_missing_or_malformed_color_fails() {
        let mut json = checked_in();
        *json.pointer_mut("/themes/graphite/variants/slate/error").unwrap() = "red".into();
        assert!(tokens(&json).unwrap_err().to_string().contains("error"));
        let mut json = checked_in();
        json.pointer_mut("/themes/bloom").unwrap()["defaultSeed"] = "mint".into();
        assert!(tokens(&json).is_err());
    }

    /// The package's copies are the repository's fonts, byte for byte.
    #[test]
    fn the_packages_fonts_are_current() {
        assert_eq!(fonts(&crate::repo_root(), true).unwrap(), Vec::<String>::new());
    }
}
