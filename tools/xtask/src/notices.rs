// SPDX-License-Identifier: GPL-3.0-or-later
//! `cargo xtask notices <out> [--target <triple>]`: the third-party notices
//! shipped with the desktop app, for the OS the target triple names (Windows
//! by default, Linux or macOS). Every crate compiled into the programs a
//! package ships (normal dependencies for that target; not build or dev ones)
//! with its license and the license files it ships, then Qt, what else the
//! package bundles, the fonts and the icons.
//!
//! A license file several crates ship word for word (Apache-2.0's terms, a
//! project's shared MIT notice) is printed once, at the end, and each crate
//! names it there: every crate, every copyright line and every distinct text
//! stays, only exact copies go.

use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    fmt::Write as _,
    fs,
    path::{Path, PathBuf},
    process::Command,
};

use anyhow::{Context, Result, bail};
use serde_json::Value;

const DEFAULT_TARGET: &str = "x86_64-pc-windows-msvc";

/// License-ish files a crate ships.
fn is_license_file(name: &str) -> bool {
    let upper = name.to_uppercase();
    ["LICENSE", "LICENCE", "COPYING", "NOTICE", "UNLICENSE"].iter().any(|p| upper.starts_with(p))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Os {
    Windows,
    Linux,
    Mac,
}

impl Os {
    fn from_target(target: &str) -> Result<Self> {
        if target.contains("-windows-") {
            Ok(Os::Windows)
        } else if target.contains("-linux-") && !target.contains("android") {
            Ok(Os::Linux)
        } else if target.contains("-apple-darwin") {
            Ok(Os::Mac)
        } else {
            bail!("no notices for {target}: the desktop app ships for Windows, Linux and macOS")
        }
    }

    fn name(self) -> &'static str {
        match self {
            Os::Windows => "Windows",
            Os::Linux => "Linux",
            Os::Mac => "macOS",
        }
    }

    /// The workspace crates whose programs the package ships: the app, the
    /// agent (`nectarlink-agent`, from nectarlink-mcp) and, on Windows, the
    /// add-on DLLs installed beside them.
    fn shipped_packages(self) -> &'static [&'static str] {
        match self {
            Os::Windows => &[
                "nectarlink-desktop",
                "nectarlink-mcp",
                "nectarlink-vcam",
                "nectarlink-credprov",
                "nectarlink-shellmenu",
            ],
            Os::Linux | Os::Mac => &["nectarlink-desktop", "nectarlink-mcp"],
        }
    }
}

struct Crate {
    name: String,
    version: String,
    license: String,
    repository: String,
    files: Vec<(String, String)>,
}

/// The output file and the targets from `<out> [--target <triple>]...`: one
/// package can hold several architectures (the macOS app is universal).
fn parse_args<'a>(args: &[&'a str]) -> Result<(&'a str, Vec<&'a str>)> {
    let usage = "usage: cargo xtask notices <out file> [--target <triple>]...";
    let [out, rest @ ..] = args else { bail!(usage) };
    let mut targets = Vec::new();
    for pair in rest.chunks(2) {
        match pair {
            ["--target", target] => targets.push(*target),
            _ => bail!(usage),
        }
    }
    if targets.is_empty() {
        targets.push(DEFAULT_TARGET);
    }
    Ok((*out, targets))
}

pub fn run(args: &[&str]) -> Result<()> {
    let (out, targets) = parse_args(args)?;
    let os = Os::from_target(targets[0])?;
    for &target in &targets {
        if Os::from_target(target)? != os {
            bail!("{target} isn't for {}, as {} is: one package is for one OS", os.name(), targets[0]);
        }
    }
    let root = crate::repo_root();
    // Every crate any of the targets builds in, once.
    let mut by_name: BTreeMap<(String, String), Crate> = BTreeMap::new();
    for &target in &targets {
        let output = Command::new(env_cargo())
            .args(["metadata", "--format-version", "1", "--locked", "--filter-platform", target])
            .current_dir(&root)
            .output()
            .context("running cargo metadata")?;
        if !output.status.success() {
            bail!("cargo metadata failed: {}", String::from_utf8_lossy(&output.stderr));
        }
        let metadata: Value = serde_json::from_slice(&output.stdout).context("parsing cargo metadata")?;
        for c in shipped_crates(&metadata, os.shipped_packages())? {
            by_name.entry((c.name.clone(), c.version.clone())).or_insert(c);
        }
    }
    let crates: Vec<Crate> = by_name.into_values().collect();

    let mut text = String::new();
    let title = format!("NectarLink for {}: third-party notices", os.name());
    writeln!(text, "{title}\n{}", "=".repeat(title.chars().count()))?;
    writeln!(
        text,
        "\nNectarLink is free software under the GNU General Public License, version 3\n\
         or later ({}). It includes the software below, under these terms.\n",
        match os {
            Os::Windows => "LICENSE.txt",
            Os::Linux | Os::Mac => "LICENSE",
        }
    )?;
    write_qt(&mut text, &root, os)?;
    if os == Os::Linux {
        write_icu(&mut text, &root)?;
        write_ffmpeg(&mut text, &root)?;
    }
    write_fonts(&mut text, &root)?;
    write_icons(&mut text, &root)?;
    write_crates(&mut text, &crates)?;
    let out = PathBuf::from(out);
    if let Some(dir) = out.parent() {
        fs::create_dir_all(dir)?;
    }
    fs::write(&out, text).with_context(|| format!("writing {}", out.display()))?;
    println!("wrote {} ({} crates, {})", out.display(), crates.len(), os.name());
    Ok(())
}

fn env_cargo() -> String {
    std::env::var("CARGO").unwrap_or_else(|_| "cargo".into())
}

/// The crates in the normal dependency graphs of `roots`, workspace crates
/// left out (they're NectarLink's own).
fn shipped_crates(metadata: &Value, roots: &[&str]) -> Result<Vec<Crate>> {
    let packages: BTreeMap<&str, &Value> = metadata["packages"]
        .as_array()
        .context("no packages")?
        .iter()
        .filter_map(|p| Some((p["id"].as_str()?, p)))
        .collect();
    let workspace: BTreeSet<&str> = metadata["workspace_members"]
        .as_array()
        .context("no members")?
        .iter()
        .filter_map(Value::as_str)
        .collect();
    let nodes: BTreeMap<&str, &Value> = metadata["resolve"]["nodes"]
        .as_array()
        .context("no resolve graph")?
        .iter()
        .filter_map(|n| Some((n["id"].as_str()?, n)))
        .collect();

    let mut seen = BTreeSet::new();
    let mut queue = VecDeque::new();
    for root in roots {
        let start = packages
            .iter()
            .find(|(id, p)| p["name"] == *root && workspace.contains(*id))
            .map(|(id, _)| *id)
            .with_context(|| format!("{root} isn't in the workspace"))?;
        if seen.insert(start) {
            queue.push_back(start);
        }
    }
    while let Some(id) = queue.pop_front() {
        let Some(node) = nodes.get(id) else { continue };
        for dep in node["deps"].as_array().into_iter().flatten() {
            // Only what's linked into the programs: not build scripts or tests.
            let normal = dep["dep_kinds"].as_array().into_iter().flatten().any(|k| k["kind"].is_null());
            if let Some(dep_id) = dep["pkg"].as_str()
                && normal
                && seen.insert(dep_id)
            {
                queue.push_back(dep_id);
            }
        }
    }

    let mut crates: Vec<Crate> = seen
        .into_iter()
        .filter(|id| !workspace.contains(id))
        .filter_map(|id| packages.get(id))
        .map(|p| {
            let dir =
                Path::new(p["manifest_path"].as_str().unwrap_or_default()).parent().map(Path::to_path_buf);
            let mut files: Vec<(String, String)> = dir
                .as_ref()
                .and_then(|d| fs::read_dir(d).ok())
                .into_iter()
                .flatten()
                .filter_map(|e| e.ok())
                .filter(|e| e.path().is_file() && is_license_file(&e.file_name().to_string_lossy()))
                .filter_map(|e| {
                    Some((e.file_name().to_string_lossy().into_owned(), fs::read_to_string(e.path()).ok()?))
                })
                .collect();
            // A license kept elsewhere in the crate, as its `license-file` says.
            if let (Some(dir), Some(named)) = (dir.as_ref(), p["license_file"].as_str()) {
                let path = dir.join(named);
                let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                if !files.iter().any(|(have, _)| *have == name)
                    && let Ok(text) = fs::read_to_string(&path)
                {
                    files.push((name, text));
                }
            }
            files.sort();
            Crate {
                name: p["name"].as_str().unwrap_or_default().to_owned(),
                version: p["version"].as_str().unwrap_or_default().to_owned(),
                license: p["license"].as_str().unwrap_or("see its files").to_owned(),
                repository: p["repository"].as_str().unwrap_or_default().to_owned(),
                files,
            }
        })
        .collect();
    crates.sort_by(|a, b| (&a.name, &a.version).cmp(&(&b.name, &b.version)));
    Ok(crates)
}

/// A license file's text as printed: Windows line ends and trailing blank
/// space dropped, nothing else touched.
fn normalized(body: &str) -> String {
    body.replace("\r\n", "\n").trim_end().to_owned()
}

/// The crates, each with its license files. A text more than one file has
/// word for word is printed once in a last section, numbered, and the crates
/// point to it by number.
fn write_crates(text: &mut String, crates: &[Crate]) -> Result<()> {
    let mut uses: BTreeMap<String, usize> = BTreeMap::new();
    for c in crates {
        for (_, body) in &c.files {
            *uses.entry(normalized(body)).or_default() += 1;
        }
    }
    // Numbered in the order crates first use them, so the list reads top down.
    let mut shared: Vec<String> = Vec::new();
    let mut number: BTreeMap<String, usize> = BTreeMap::new();
    for c in crates {
        for (_, body) in &c.files {
            let body = normalized(body);
            if uses[&body] > 1 && !number.contains_key(&body) {
                shared.push(body.clone());
                number.insert(body, shared.len());
            }
        }
    }

    writeln!(text, "\nRust crates ({} in this build)\n{}", crates.len(), "-".repeat(30))?;
    for c in crates {
        writeln!(text, "\n{} {}  ·  {}", c.name, c.version, c.license)?;
        if !c.repository.is_empty() {
            writeln!(text, "{}", c.repository)?;
        }
        for (file, body) in &c.files {
            let body = normalized(body);
            match number.get(&body) {
                Some(n) => writeln!(text, "--- {} ({file}): license text {n}, below ---", c.name)?,
                None => writeln!(text, "\n--- {} ({file}) ---\n{body}", c.name)?,
            }
        }
    }
    if !shared.is_empty() {
        writeln!(
            text,
            "\nLicense texts several crates ship word for word\n{}\n\
             Each is printed once; the crates above name the ones they ship.",
            "-".repeat(47)
        )?;
        for (i, body) in shared.iter().enumerate() {
            writeln!(text, "\n--- License text {} ---\n{body}", i + 1)?;
        }
    }
    Ok(())
}

fn write_qt(text: &mut String, root: &Path, os: Os) -> Result<()> {
    writeln!(text, "Qt\n--")?;
    let where_qt_is = match os {
        Os::Windows => {
            "Qt's libraries are the\n\
             separate Qt6*.dll files and plugins in this folder; you may replace them with\n\
             your own builds of the same version."
        }
        Os::Linux => {
            "Qt's libraries are the\n\
             separate libQt6*.so files, plugins and QML modules in the app's lib, plugins\n\
             and qml folders (or your distribution's Qt, for a package built against it);\n\
             you may replace them with your own builds of the same version."
        }
        Os::Mac => {
            "Qt's libraries are the\n\
             separate Qt*.framework bundles and plugins inside NectarLink.app\n\
             (Contents/Frameworks, Contents/PlugIns); you may replace them with your own\n\
             builds of the same version."
        }
    };
    writeln!(
        text,
        "This app uses the Qt framework (https://www.qt.io), version 6, under the GNU\n\
         Lesser General Public License version 3 (below). {where_qt_is} Qt's source code is\n\
         available from https://download.qt.io/official_releases/qt/ and\n\
         https://code.qt.io.\n"
    )?;
    let lgpl = fs::read_to_string(root.join("LICENSES/LGPL-3.0-only.txt")).context("reading the LGPL")?;
    writeln!(text, "{}\n", lgpl.trim_end())?;
    Ok(())
}

/// Qt on Linux uses ICU, which the packages bundle with it.
fn write_icu(text: &mut String, root: &Path) -> Result<()> {
    writeln!(text, "\nICU\n---")?;
    writeln!(
        text,
        "Qt on Linux uses ICU, International Components for Unicode\n\
         (https://icu.unicode.org), version 73: the separate libicu*.so files in the\n\
         app's lib folder, under the license below. ICU's source code is available\n\
         from https://github.com/unicode-org/icu/releases.\n"
    )?;
    let icu = fs::read_to_string(root.join("LICENSES/ICU-73.txt")).context("reading ICU's license")?;
    writeln!(text, "{}\n", icu.trim_end())?;
    Ok(())
}

/// The Linux video adapters are built against FFmpeg's headers.
fn write_ffmpeg(text: &mut String, root: &Path) -> Result<()> {
    writeln!(text, "\nFFmpeg\n------")?;
    writeln!(
        text,
        "The video adapters (libnectarlink-video-ffmpeg*.so) are built against the\n\
         headers of FFmpeg (https://ffmpeg.org) and use the FFmpeg libraries installed\n\
         on your system, when there are any. FFmpeg is under the GNU Lesser General\n\
         Public License version 2.1 or later (below); its source code is available\n\
         from https://ffmpeg.org/download.html.\n"
    )?;
    let lgpl =
        fs::read_to_string(root.join("LICENSES/LGPL-2.1-or-later.txt")).context("reading the LGPL 2.1")?;
    writeln!(text, "{}\n", lgpl.trim_end())?;
    Ok(())
}

fn write_fonts(text: &mut String, root: &Path) -> Result<()> {
    writeln!(text, "\nFonts\n-----")?;
    writeln!(text, "Figtree, Instrument Serif and Space Mono, under the SIL Open Font License 1.1:")?;
    let mut ofl: Vec<PathBuf> = fs::read_dir(root.join("assets/fonts"))?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.file_name().is_some_and(|n| n.to_string_lossy().starts_with("OFL-")))
        .collect();
    ofl.sort();
    for path in ofl {
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        writeln!(text, "\n--- {name} ---\n{}", fs::read_to_string(&path)?.trim_end())?;
    }
    Ok(())
}

fn write_icons(text: &mut String, root: &Path) -> Result<()> {
    writeln!(text, "\nIcons\n-----")?;
    writeln!(
        text,
        "The app's icons are Material Symbols Rounded by Google, cut down to the glyphs\n\
         it uses (MaterialSymbolsRounded-NL.ttf, compiled into the app), under the\n\
         Apache License, version 2.0 (below). Settings still draws some icons from\n\
         Lucide, under the ISC License (below). The Discord, X and GitHub marks are from\n\
         Simple Icons (CC0 1.0) and belong to their owners."
    )?;
    let apache =
        fs::read_to_string(root.join("LICENSES/Apache-2.0.txt")).context("reading the Apache license")?;
    writeln!(text, "\n--- Material Symbols (Apache-2.0) ---\n{}", apache.trim_end())?;
    let lucide =
        fs::read_to_string(root.join("LICENSES/Lucide-ISC.txt")).context("reading Lucide's license")?;
    writeln!(text, "\n--- Lucide (ISC) ---\n{}", lucide.trim_end())?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn krate(name: &str, files: &[(&str, &str)]) -> Crate {
        Crate {
            name: name.into(),
            version: "1.0.0".into(),
            license: "MIT OR Apache-2.0".into(),
            repository: format!("https://example.org/{name}"),
            files: files.iter().map(|(f, b)| ((*f).into(), (*b).into())).collect(),
        }
    }

    #[test]
    fn the_icon_licenses_are_in_the_notices() {
        let mut text = String::new();
        write_icons(&mut text, &crate::repo_root()).unwrap();
        assert!(text.contains("Material Symbols") && text.contains("Apache License"));
        assert!(text.contains("Lucide") && text.contains("ISC License"));
    }

    #[test]
    fn linux_notices_carry_icu_and_ffmpeg() {
        let root = crate::repo_root();
        let mut text = String::new();
        write_icu(&mut text, &root).unwrap();
        write_ffmpeg(&mut text, &root).unwrap();
        assert!(text.contains("libicu*.so") && text.contains("UNICODE, INC. LICENSE AGREEMENT"));
        assert!(text.contains("ICU License - ICU 1.8.1 to ICU 57.1"));
        assert!(text.contains("libnectarlink-video-ffmpeg") && text.contains("Version 2.1, February 1999"));
    }

    #[test]
    fn qt_wording_follows_the_os() {
        let root = crate::repo_root();
        for (os, files) in [(Os::Windows, "Qt6*.dll"), (Os::Linux, "libQt6*.so"), (Os::Mac, "Qt*.framework")]
        {
            let mut text = String::new();
            write_qt(&mut text, &root, os).unwrap();
            assert!(text.contains(files), "{os:?}");
            assert!(text.contains("GNU LESSER GENERAL PUBLIC LICENSE"), "{os:?}");
        }
    }

    #[test]
    fn takes_one_target_several_or_none() {
        assert_eq!(parse_args(&["out.txt"]).unwrap(), ("out.txt", vec![DEFAULT_TARGET]));
        assert_eq!(
            parse_args(&["out.txt", "--target", "x86_64-unknown-linux-gnu"]).unwrap(),
            ("out.txt", vec!["x86_64-unknown-linux-gnu"])
        );
        assert_eq!(
            parse_args(&["n.txt", "--target", "aarch64-apple-darwin", "--target", "x86_64-apple-darwin"])
                .unwrap(),
            ("n.txt", vec!["aarch64-apple-darwin", "x86_64-apple-darwin"])
        );
        assert!(parse_args(&[]).is_err());
        assert!(parse_args(&["out.txt", "--target"]).is_err());
        assert!(parse_args(&["out.txt", "--os", "linux"]).is_err());
    }

    #[test]
    fn targets_name_their_os() {
        assert_eq!(Os::from_target("x86_64-pc-windows-msvc").unwrap(), Os::Windows);
        assert_eq!(Os::from_target("aarch64-pc-windows-msvc").unwrap(), Os::Windows);
        assert_eq!(Os::from_target("x86_64-unknown-linux-gnu").unwrap(), Os::Linux);
        assert_eq!(Os::from_target("aarch64-apple-darwin").unwrap(), Os::Mac);
        assert!(Os::from_target("aarch64-linux-android").is_err());
    }

    #[test]
    fn exact_copies_print_once_and_every_crate_keeps_its_own() {
        let apache = "Apache License\nVersion 2.0, January 2004\n";
        let apache_crlf = apache.replace('\n', "\r\n");
        let crates = [
            krate(
                "alpha",
                &[("LICENSE-APACHE", apache), ("LICENSE-MIT", "Copyright (c) Alpha\n\nMIT terms")],
            ),
            krate(
                "beta",
                &[
                    ("LICENSE-APACHE", apache_crlf.as_str()),
                    ("LICENSE-MIT", "Copyright (c) Beta\n\nMIT terms"),
                ],
            ),
            krate("gamma", &[("LICENSE", "Copyright (c) Alpha\n\nMIT terms\n\n")]),
        ];
        let mut text = String::new();
        write_crates(&mut text, &crates).unwrap();

        for c in &crates {
            assert!(text.contains(&format!("{} {}", c.name, c.version)), "{}", c.name);
        }
        // Apache's terms (one copy with Windows line ends) and Alpha's MIT
        // notice, which gamma ships too, are shared; Beta's is its own.
        assert_eq!(text.matches("Version 2.0, January 2004").count(), 1);
        assert_eq!(text.matches("Copyright (c) Alpha").count(), 1);
        assert_eq!(text.matches("Copyright (c) Beta").count(), 1);
        assert!(text.contains("--- alpha (LICENSE-APACHE): license text 1, below ---"));
        assert!(text.contains("--- beta (LICENSE-APACHE): license text 1, below ---"));
        assert!(text.contains("--- alpha (LICENSE-MIT): license text 2, below ---"));
        assert!(text.contains("--- gamma (LICENSE): license text 2, below ---"));
        assert!(text.contains("--- beta (LICENSE-MIT) ---\nCopyright (c) Beta"));
        assert!(text.contains("--- License text 1 ---\nApache License\nVersion 2.0, January 2004"));
        assert!(text.contains("--- License text 2 ---\nCopyright (c) Alpha\n\nMIT terms"));
    }

    #[test]
    fn a_text_only_one_crate_ships_stays_with_it() {
        let crates = [krate("solo", &[("LICENSE", "Copyright (c) Solo\n")])];
        let mut text = String::new();
        write_crates(&mut text, &crates).unwrap();
        assert!(text.contains("--- solo (LICENSE) ---\nCopyright (c) Solo"));
        assert!(!text.contains("License texts several crates ship"));
    }

    #[test]
    fn recognizes_license_files() {
        for name in ["LICENSE", "LICENSE-MIT", "license-apache", "COPYING", "NOTICE.md", "UNLICENSE"] {
            assert!(is_license_file(name), "{name}");
        }
        for name in ["README.md", "Cargo.toml", "src"] {
            assert!(!is_license_file(name), "{name}");
        }
    }
}
