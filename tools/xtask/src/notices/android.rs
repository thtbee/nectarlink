// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! `cargo xtask notices --android <out.json> [--target <triple>]...`: the part
//! of the phone app's licenses that comes from this repository and Cargo:
//! NectarLink's own, the fonts and icons, and every crate linked into the Rust
//! core (`nectarlink-ffi`), under the same rules as a desktop package's. The
//! app's Gradle build (`BundleNotices` in `android/app/build.gradle.kts`) adds
//! the libraries on its classpath and packs both for Settings › Help and
//! about › Licenses.
//!
//! The file is one JSON object: `texts`, each license text once, and `entries`,
//! each with its `part` of the list, name, version, license, address and the
//! numbers of its texts.

use std::{collections::BTreeMap, fs, path::Path};

use anyhow::{Context, Result, bail};
use serde_json::{Value, json};

use super::{Crate, crates_for, license_file, normalized};

/// Every ABI an Android package ships, for a list without `--target`.
const TARGETS: &[&str] = &["aarch64-linux-android", "armv7-linux-androideabi", "x86_64-linux-android"];

const SOURCE: &str = "https://github.com/offhive/nectarlink";

/// The fonts in `assets/fonts` the app packages, and where each comes from.
const FONTS: &[(&str, &str, &str)] = &[
    ("Figtree", "OFL-Figtree.txt", "https://github.com/erikdkennedy/figtree"),
    ("Instrument Serif", "OFL-InstrumentSerif.txt", "https://github.com/Instrument/instrument-serif"),
    ("Space Mono", "OFL-SpaceMono.txt", "https://github.com/googlefonts/spacemono"),
    ("Vazirmatn", "OFL-Vazirmatn.txt", "https://github.com/rastikerdar/vazirmatn"),
];

/// Which list on the page an entry is in.
#[derive(Clone, Copy)]
enum Part {
    App,
    Asset,
    Crate,
}

impl Part {
    fn key(self) -> &'static str {
        match self {
            Part::App => "app",
            Part::Asset => "asset",
            Part::Crate => "crate",
        }
    }
}

/// What an entry says about itself, beside its texts.
struct About<'a> {
    name: &'a str,
    version: &'a str,
    license: &'a str,
    url: &'a str,
}

/// The entries and their texts, exact copies kept once.
#[derive(Default)]
struct Notices {
    entries: Vec<Value>,
    texts: Vec<String>,
    numbers: BTreeMap<String, usize>,
}

impl Notices {
    fn add(&mut self, part: Part, about: &About, texts: impl IntoIterator<Item = String>) {
        let mut numbers: Vec<usize> = Vec::new();
        for text in texts {
            let number = self.number(normalized(&text));
            if !numbers.contains(&number) {
                numbers.push(number);
            }
        }
        self.entries.push(json!({
            "part": part.key(),
            "name": about.name,
            "version": about.version,
            "license": about.license,
            "url": about.url,
            "texts": numbers,
        }));
    }

    fn number(&mut self, text: String) -> usize {
        if let Some(&number) = self.numbers.get(&text) {
            return number;
        }
        let number = self.texts.len();
        self.texts.push(text.clone());
        self.numbers.insert(text, number);
        number
    }

    fn json(&self) -> Value {
        json!({ "entries": self.entries, "texts": self.texts })
    }
}

pub(super) fn run(args: &[&str]) -> Result<()> {
    let (out, targets) = parse_args(args)?;
    let root = crate::repo_root();
    let crates = crates_for(&targets, &["nectarlink-ffi"], &root)?;
    let notices = notices(&root, &crates)?;
    let out = Path::new(out);
    if let Some(dir) = out.parent() {
        fs::create_dir_all(dir)?;
    }
    fs::write(out, serde_json::to_string(&notices.json())?)
        .with_context(|| format!("writing {}", out.display()))?;
    println!("wrote {} ({} crates, {} texts)", out.display(), crates.len(), notices.texts.len());
    Ok(())
}

/// `<out> [--target <triple>]...`, for Android targets only.
fn parse_args<'a>(args: &[&'a str]) -> Result<(&'a str, Vec<&'a str>)> {
    let usage = "usage: cargo xtask notices --android <out.json> [--target <triple>]...";
    let [out, rest @ ..] = args else { bail!(usage) };
    let mut targets = Vec::new();
    for pair in rest.chunks(2) {
        match pair {
            ["--target", target] if target.contains("-linux-android") => targets.push(*target),
            ["--target", target] => bail!("{target} isn't an Android target"),
            _ => bail!(usage),
        }
    }
    if targets.is_empty() {
        targets = TARGETS.to_vec();
    }
    Ok((*out, targets))
}

fn notices(root: &Path, crates: &[Crate]) -> Result<Notices> {
    let read = |path: &str| fs::read_to_string(root.join(path)).with_context(|| format!("reading {path}"));
    let license = |id: &str| {
        let path = license_file(root, id);
        fs::read_to_string(&path).with_context(|| format!("reading {}", path.display()))
    };
    let version = env!("CARGO_PKG_VERSION");
    let mut notices = Notices::default();

    let app = About {
        name: "NectarLink",
        version,
        license: "GPL-3.0-or-later, with an additional permission for app stores",
        url: SOURCE,
    };
    notices.add(Part::App, &app, [license("GPL-3.0-or-later")?, read("LICENSES/APP-STORE-EXCEPTION.md")?]);
    let core = About { name: "NectarLink core", version, license: "MPL-2.0", url: SOURCE };
    notices.add(Part::App, &core, [license("MPL-2.0")?]);

    for (name, file, url) in FONTS {
        let font = About { name, version: "", license: "OFL-1.1", url };
        notices.add(Part::Asset, &font, [read(&format!("assets/fonts/{file}"))?]);
    }
    let icons = About {
        name: "Material Symbols Rounded",
        version: "",
        license: "Apache-2.0",
        url: "https://github.com/google/material-design-icons",
    };
    notices.add(Part::Asset, &icons, [license("Apache-2.0")?]);
    // Only PCs decode Opus today. opusic-sys's own license files don't carry
    // libopus's, so a core that builds it in needs it here.
    if crates.iter().any(|c| c.name == "opusic-sys") {
        let opus = About {
            name: "libopus",
            version: "1.6.1",
            license: "BSD-3-Clause",
            url: "https://opus-codec.org",
        };
        notices.add(Part::Asset, &opus, [read("third_party/libopus/COPYING")?]);
    }

    for c in crates {
        let about = About { name: &c.name, version: &c.version, license: &c.license, url: &c.repository };
        notices.add(Part::Crate, &about, c.files.iter().map(|(_, text)| text.clone()));
    }
    Ok(notices)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn krate(name: &str, texts: &[&str]) -> Crate {
        Crate {
            name: name.into(),
            version: "1.0.0".into(),
            license: "MIT".into(),
            repository: format!("https://example.org/{name}"),
            authors: Vec::new(),
            files: texts.iter().enumerate().map(|(i, t)| (format!("LICENSE-{i}"), (*t).into())).collect(),
        }
    }

    /// The texts of the entry called `name`.
    fn texts_of(json: &Value, name: &str) -> Vec<String> {
        let entry = json["entries"].as_array().unwrap().iter().find(|e| e["name"] == name).unwrap();
        let numbers = entry["texts"].as_array().unwrap();
        numbers.iter().map(|n| json["texts"][n.as_u64().unwrap() as usize].as_str().unwrap().into()).collect()
    }

    #[test]
    fn our_own_licenses_fonts_and_icons_come_with_their_texts() {
        let json = notices(&crate::repo_root(), &[]).unwrap().json();
        let app = texts_of(&json, "NectarLink");
        assert!(app[0].contains("GNU GENERAL PUBLIC LICENSE") && app[0].contains("Version 3, 29 June 2007"));
        assert!(app[1].contains("Additional permission under GNU GPL version 3, section 7"));
        assert!(texts_of(&json, "NectarLink core")[0].contains("Mozilla Public License Version 2.0"));
        for (name, ..) in FONTS {
            assert!(texts_of(&json, name)[0].contains("SIL OPEN FONT LICENSE"), "{name}");
        }
        assert!(texts_of(&json, "Material Symbols Rounded")[0].contains("Apache License"));
    }

    #[test]
    fn libopus_is_listed_only_when_its_built_in() {
        let root = crate::repo_root();
        let without = notices(&root, &[krate("iroh", &["a"])]).unwrap().json();
        assert!(without["entries"].as_array().unwrap().iter().all(|e| e["name"] != "libopus"));
        let with = notices(&root, &[krate("opusic-sys", &["a"])]).unwrap().json();
        assert!(texts_of(&with, "libopus")[0].contains("Xiph.Org"));
    }

    #[test]
    fn a_text_several_entries_have_is_kept_once() {
        let crates = [krate("one", &["same\r\ntext\n", "own"]), krate("two", &["same\ntext", "same\ntext"])];
        let json = notices(&crate::repo_root(), &crates).unwrap().json();
        let texts = json["texts"].as_array().unwrap();
        assert_eq!(texts.iter().filter(|t| *t == "same\ntext").count(), 1);
        assert_eq!(texts_of(&json, "one"), ["same\ntext", "own"]);
        assert_eq!(texts_of(&json, "two"), ["same\ntext"]);
    }

    #[test]
    fn takes_android_targets_or_none() {
        assert_eq!(parse_args(&["n.json"]).unwrap(), ("n.json", TARGETS.to_vec()));
        assert_eq!(
            parse_args(&["n.json", "--target", "aarch64-linux-android"]).unwrap(),
            ("n.json", vec!["aarch64-linux-android"])
        );
        assert!(parse_args(&[]).is_err());
        assert!(parse_args(&["n.json", "--target"]).is_err());
        assert!(parse_args(&["n.json", "--target", "x86_64-unknown-linux-gnu"]).is_err());
    }
}
