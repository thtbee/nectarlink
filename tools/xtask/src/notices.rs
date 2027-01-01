// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! `cargo xtask notices [--cli] <out> [--target <triple>]... [--qt <dir> --shipped <dir>]`:
//! the third-party notices shipped with the desktop app (or, with `--cli`, the
//! command-line program alone), for the OS the target triple names (Windows by
//! default, Linux or macOS), or with the iPhone app (`aarch64-apple-ios`). Every crate compiled into
//! the programs a package ships (normal dependencies for that target; not
//! build or dev ones) with its license and the license files it ships, then
//! Qt, what else the package bundles, the fonts and the icons.
//!
//! A package that bundles Qt passes the Qt install it came from (`--qt`) and
//! the folder it ships (`--shipped`): the notices then list the third-party
//! code inside the Qt libraries and plugins in that folder (libjpeg-turbo,
//! libpng, HarfBuzz, FreeType, PCRE2, zlib, ...), from Qt's own software bill
//! of materials (`qt_sbom.rs`), with their license texts.
//!
//! A license file several crates ship word for word (Apache-2.0's terms, a
//! project's shared MIT notice) is printed once, at the end, and each crate
//! names it there: every crate, every copyright line and every distinct text
//! stays, only exact copies go.
//!
//! `cargo xtask notices --android <out.json> [--target <triple>]...` lists the
//! phone app's part of the same, for its Licenses page (`android.rs`).
//!
//! Some crates are published without their license files. For those the text
//! comes from `LICENSES/`, and one offered under nothing there stops the build.

use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    fmt::Write as _,
    fs,
    path::{Path, PathBuf},
    process::Command,
};

use anyhow::{Context, Result, bail};
use serde_json::Value;

use crate::qt_sbom;

mod android;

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
    Ios,
}

impl Os {
    fn from_target(target: &str) -> Result<Self> {
        if target.contains("-windows-") {
            Ok(Os::Windows)
        } else if target.contains("-linux-") && !target.contains("android") {
            Ok(Os::Linux)
        } else if target.contains("-apple-darwin") {
            Ok(Os::Mac)
        } else if target.contains("-apple-ios") {
            Ok(Os::Ios)
        } else {
            bail!("no notices for {target}: they're for Windows, Linux, macOS and iOS")
        }
    }

    fn name(self) -> &'static str {
        match self {
            Os::Windows => "Windows",
            Os::Linux => "Linux",
            Os::Mac => "macOS",
            Os::Ios => "iPhone",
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
                "nectarlink-thumbprov",
                "nectarlink-update",
            ],
            Os::Linux => &["nectarlink-desktop", "nectarlink-mcp", "nectarlink-cli"],
            Os::Mac => &["nectarlink-desktop", "nectarlink-mcp"],
            Os::Ios => &["nectarlink-ffi"],
        }
    }
}

struct Crate {
    name: String,
    version: String,
    license: String,
    repository: String,
    authors: Vec<String>,
    files: Vec<(String, String)>,
}

#[derive(Debug, PartialEq, Eq)]
struct Args<'a> {
    out: &'a str,
    /// One package can hold several architectures (the macOS app is universal).
    targets: Vec<&'a str>,
    /// The Qt install the package bundles, and the folder the package ships.
    qt: Option<(&'a str, &'a str)>,
}

/// `<out> [--target <triple>]... [--qt <dir> --shipped <dir>]`.
fn parse_args<'a>(args: &[&'a str]) -> Result<Args<'a>> {
    let usage = "usage: cargo xtask notices [--cli] <out file> [--target <triple>]... [--qt <Qt folder> --shipped <folder>]";
    let [out, rest @ ..] = args else { bail!(usage) };
    let mut targets = Vec::new();
    let (mut qt, mut shipped) = (None, None);
    for pair in rest.chunks(2) {
        match pair {
            ["--target", target] => targets.push(*target),
            ["--qt", dir] if qt.is_none() => qt = Some(*dir),
            ["--shipped", dir] if shipped.is_none() => shipped = Some(*dir),
            _ => bail!(usage),
        }
    }
    if targets.is_empty() {
        targets.push(DEFAULT_TARGET);
    }
    let qt = match (qt, shipped) {
        (Some(qt), Some(shipped)) => Some((qt, shipped)),
        (None, None) => None,
        _ => bail!("--qt and --shipped go together: the Qt the package bundles, and the folder it ships"),
    };
    Ok(Args { out, targets, qt })
}

pub fn run(args: &[&str]) -> Result<()> {
    if let Some((&"--android", rest)) = args.split_first() {
        return android::run(rest);
    }
    let cli = args.first() == Some(&"--cli");
    let Args { out, targets, qt } = parse_args(if cli { &args[1..] } else { args })?;
    let os = Os::from_target(targets[0])?;
    for &target in &targets {
        if Os::from_target(target)? != os {
            bail!("{target} isn't for {}, as {} is: one package is for one OS", os.name(), targets[0]);
        }
    }
    let root = crate::repo_root();
    let packages = if cli { &["nectarlink-cli"][..] } else { os.shipped_packages() };
    let crates = crates_for(&targets, packages, &root)?;
    if cli {
        let mut text = String::from("NectarLink CLI: third-party notices\n");
        write_crates(&mut text, &crates)?;
        return fs::write(out, text).with_context(|| format!("writing {out}"));
    }
    let qt_code = match qt {
        Some((qt, shipped)) => Some(qt_third_party(Path::new(qt), Path::new(shipped))?),
        None => None,
    };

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
            Os::Ios => "with an additional permission for app stores",
        }
    )?;
    if os == Os::Ios {
        // SwiftUI and Apple's own symbols: no Qt, no icon font.
        write_fonts(&mut text, &root, &["Instrument Serif", "Space Mono"])?;
        write_crates(&mut text, &crates)?;
        return write_out(out, &text, crates.len(), os, "");
    }
    write_qt(&mut text, &root, os)?;
    if let Some(qt_code) = &qt_code {
        write_qt_third_party(&mut text, &root, qt_code)?;
    }
    if os == Os::Linux {
        write_icu(&mut text, &root)?;
        write_ffmpeg(&mut text, &root)?;
        if let Some((_, shipped)) = qt
            && ships_layer_shell(&qt_sbom::file_names(Path::new(shipped))?)
        {
            write_layer_shell(&mut text, &root)?;
        }
        for (title, protocol) in [
            (
                "Hyprland focus-grab protocol (BSD-3-Clause)",
                include_str!("../../../desktop/app/cpp/protocols/hyprland-focus-grab-v1.xml"),
            ),
            (
                "wlr virtual-pointer protocol (MIT)",
                include_str!("../../../desktop/app/cpp/protocols/wlr-virtual-pointer-unstable-v1.xml"),
            ),
        ] {
            let (_, copyright) =
                protocol.split_once("<copyright>").with_context(|| format!("no license: {title}"))?;
            let (copyright, _) =
                copyright.split_once("</copyright>").with_context(|| format!("no license: {title}"))?;
            writeln!(text, "\n{title}\n{}", "-".repeat(title.len()))?;
            for line in copyright.trim().lines() {
                writeln!(text, "{}", line.trim_start())?;
            }
        }
    }
    write_libopus(&mut text)?;
    write_fonts(&mut text, &root, &["Figtree", "Instrument Serif", "Space Mono"])?;
    write_icons(&mut text, &root)?;
    if os == Os::Windows {
        // The virtual camera DLL's Windows 10 filter is built on these (#816).
        let directshow = include_str!("../../../third_party/directshow-baseclasses/LICENSE");
        writeln!(text, "\nMicrosoft DirectShow Base Classes\n\n{}", directshow.trim_end())?;
    }
    write_crates(&mut text, &crates)?;
    let qt_summary = match &qt_code {
        Some(q) => format!(
            ", Qt {}: {} components inside the {} Qt files shipped",
            q.version,
            q.components.len(),
            q.matched
        ),
        None => String::new(),
    };
    write_out(out, &text, crates.len(), os, &qt_summary)
}

fn write_out(out: &str, text: &str, crates: usize, os: Os, more: &str) -> Result<()> {
    let out = PathBuf::from(out);
    if let Some(dir) = out.parent() {
        fs::create_dir_all(dir)?;
    }
    fs::write(&out, text).with_context(|| format!("writing {}", out.display()))?;
    println!("wrote {} ({crates} crates, {}{more})", out.display(), os.name());
    Ok(())
}

/// The crates (name, version) in the core as scripts/build-ios-core.sh builds it: without
/// the features only the other apps turn on.
fn built_for_iphone(target: &str, root: &Path) -> Result<BTreeSet<(String, String)>> {
    let output = Command::new(env_cargo())
        .args(["tree", "--locked", "-p", "nectarlink-ffi", "--no-default-features", "--target", target])
        .args(["-e", "normal", "--prefix", "none", "-f", "{p}"])
        .current_dir(root)
        .output()
        .context("running cargo tree")?;
    if !output.status.success() {
        bail!("cargo tree failed: {}", String::from_utf8_lossy(&output.stderr));
    }
    Ok(tree_crates(&String::from_utf8_lossy(&output.stdout)))
}

/// `serde v1.0.230 (*)` on each line: the name and the version.
fn tree_crates(tree: &str) -> BTreeSet<(String, String)> {
    tree.lines()
        .filter_map(|line| {
            let mut words = line.split_whitespace();
            Some((words.next()?.to_owned(), words.next()?.strip_prefix('v')?.to_owned()))
        })
        .collect()
}

/// Every crate any of `targets` builds into `packages`, once, each with its
/// license texts.
fn crates_for(targets: &[&str], packages: &[&str], root: &Path) -> Result<Vec<Crate>> {
    let mut by_name: BTreeMap<(String, String), Crate> = BTreeMap::new();
    for &target in targets {
        let output = Command::new(env_cargo())
            .args(["metadata", "--format-version", "1", "--locked", "--filter-platform", target])
            .current_dir(root)
            .output()
            .context("running cargo metadata")?;
        if !output.status.success() {
            bail!("cargo metadata failed: {}", String::from_utf8_lossy(&output.stderr));
        }
        let metadata: Value = serde_json::from_slice(&output.stdout).context("parsing cargo metadata")?;
        let mut shipped = shipped_crates(&metadata, packages)?;
        if matches!(Os::from_target(target), Ok(Os::Ios)) {
            // The metadata has every feature any part of the project turns on.
            let built = built_for_iphone(target, root)?;
            shipped.retain(|c| built.contains(&(c.name.clone(), c.version.clone())));
        }
        for c in shipped {
            by_name.entry((c.name.clone(), c.version.clone())).or_insert(c);
        }
    }
    let mut crates: Vec<Crate> = by_name.into_values().collect();
    add_missing_licenses(&mut crates, root)?;
    Ok(crates)
}

/// The third-party code inside the Qt a package ships.
struct QtCode {
    version: String,
    components: Vec<qt_sbom::Component>,
    /// How many of the package's files are Qt's.
    matched: usize,
    /// The texts of the `LicenseRef-` licenses Qt's documents define.
    license_texts: BTreeMap<String, String>,
}

fn qt_third_party(qt: &Path, shipped: &Path) -> Result<QtCode> {
    let sbom = qt_sbom::Sbom::read(qt)?;
    let names = qt_sbom::file_names(shipped)?;
    let (components, matched) = sbom.components(&names);
    if matched == 0 {
        bail!(
            "none of the files in {} are in the Qt at {}: --shipped names the folder the package ships, \
             --qt the Qt it bundles",
            shipped.display(),
            qt.display()
        );
    }
    Ok(QtCode {
        version: sbom.version.clone().unwrap_or_else(|| "6".into()),
        components,
        matched,
        license_texts: sbom.license_texts,
    })
}

/// A standard license's text, as REUSE keeps it: `LICENSES/<SPDX id>.txt`.
fn license_file(root: &Path, id: &str) -> PathBuf {
    root.join("LICENSES").join(format!("{id}.txt"))
}

/// Qt's third-party code, each piece with its copyright lines, then each
/// license they're used under once. A license Qt's documents define
/// (`LicenseRef-...`) comes from them; a standard one from `LICENSES/`, and
/// one missing there stops the build, so a Qt update that brings a new license
/// can't ship without its text.
fn write_qt_third_party(text: &mut String, root: &Path, qt: &QtCode) -> Result<()> {
    let mut used: BTreeSet<String> = BTreeSet::new();
    for c in &qt.components {
        used.extend(qt_sbom::chosen_licenses(&c.license));
    }
    let mut texts = Vec::new();
    let mut missing = Vec::new();
    for id in &used {
        let body = match qt.license_texts.get(id) {
            Some(body) => Some(body.clone()),
            None => fs::read_to_string(license_file(root, id)).ok(),
        };
        match body {
            Some(body) => texts.push((id, normalized(&body))),
            None => missing.push(id.as_str()),
        }
    }
    if !missing.is_empty() {
        bail!(
            "Qt {}'s third-party code is under licenses LICENSES/ has no text for: {}. Add each as \
             LICENSES/<id>.txt from https://github.com/spdx/license-list-data/tree/main/text",
            qt.version,
            missing.join(", ")
        );
    }

    let title = "Third-party code inside Qt";
    writeln!(text, "\n{title}\n{}", "-".repeat(title.len()))?;
    writeln!(
        text,
        "Qt's libraries and plugins in this package build in the code below, as Qt\n\
         {}'s own software bill of materials lists it. Where Qt offers a choice of\n\
         licenses, the first is the one it's used under here. The license texts follow\n\
         the list.",
        qt.version
    )?;
    for c in &qt.components {
        let version = if c.version.is_empty() { String::new() } else { format!(" {}", c.version) };
        writeln!(text, "\n{}{version}  ·  {}", c.name, c.license)?;
        for line in [&c.url, &c.usage, &c.copyright] {
            if !line.is_empty() {
                writeln!(text, "{}", normalized(line))?;
            }
        }
    }
    writeln!(text, "\nLicenses of the code inside Qt\n{}", "-".repeat(30))?;
    for (id, body) in texts {
        writeln!(text, "\n--- {id} ---\n{body}")?;
    }
    writeln!(text)?;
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
            let mut files = dir.as_deref().map(license_files).unwrap_or_default();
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
                authors: p["authors"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|a| Some(a.as_str()?.split('<').next()?.trim().to_owned()))
                    .filter(|a| !a.is_empty())
                    .collect(),
                files,
            }
        })
        .collect();
    crates.sort_by(|a, b| (&a.name, &a.version).cmp(&(&b.name, &b.version)));
    Ok(crates)
}

/// The license files in a crate's folder, and all of a `LICENSES` folder in it.
fn license_files(dir: &Path) -> Vec<(String, String)> {
    let read = |dir: &Path, wanted: fn(&str) -> bool| -> Vec<(String, String)> {
        fs::read_dir(dir)
            .into_iter()
            .flatten()
            .filter_map(|e| e.ok())
            .filter(|e| e.path().is_file() && wanted(&e.file_name().to_string_lossy()))
            .filter_map(|e| {
                Some((e.file_name().to_string_lossy().into_owned(), fs::read_to_string(e.path()).ok()?))
            })
            .collect()
    };
    let mut files = read(dir, is_license_file);
    files.extend(read(&dir.join("LICENSES"), |_| true));
    files
}

/// Gives each crate that ships no license file the text of one it's offered
/// under, from `LICENSES/`: Apache-2.0 or MPL-2.0 when it can be, which name no
/// one, and otherwise MIT with the crate's authors in it.
fn add_missing_licenses(crates: &mut [Crate], root: &Path) -> Result<()> {
    let mut missing = Vec::new();
    for c in crates.iter_mut().filter(|c| c.files.is_empty()) {
        // "MIT OR Apache-2.0", or "MIT/Apache-2.0" in older crates.
        let offered: Vec<&str> = c.license.split(" OR ").flat_map(|l| l.split('/')).map(str::trim).collect();
        let Some(id) = ["Apache-2.0", "MPL-2.0", "MIT"].into_iter().find(|id| offered.contains(id)) else {
            missing.push(format!("{} {} ({})", c.name, c.version, c.license));
            continue;
        };
        let path = license_file(root, id);
        let text = fs::read_to_string(&path).with_context(|| format!("reading {}", path.display()))?;
        let holders =
            if c.authors.is_empty() { format!("the {} authors", c.name) } else { c.authors.join(", ") };
        let text = text.replace("<year> <copyright holders>", &holders);
        c.files.push((format!("used under {id}"), text));
    }
    if !missing.is_empty() {
        bail!(
            "these crates ship no license text, and aren't offered under Apache-2.0, MPL-2.0 or MIT: {}. \
             Find each one's text and add it here",
            missing.join(", ")
        );
    }
    Ok(())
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
             builds of the same version. In a signed copy that breaks the signature, so\n\
             sign the app again afterwards, or build it from source."
        }
        Os::Ios => bail!("the iPhone app has no Qt"),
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

/// Whether a package has LayerShellQt, which build-layer-shell-qt.sh puts with
/// the bundled Qt.
fn ships_layer_shell(files: &BTreeSet<String>) -> bool {
    files.iter().any(|f| f.starts_with("libLayerShellQtInterface.so"))
}

/// LayerShellQt places the overlays on Wayland (#1051). Its library builds in
/// code generated from three Wayland protocols, each with its own notice.
fn write_layer_shell(text: &mut String, root: &Path) -> Result<()> {
    let version = include_str!("../../../desktop/packaging/linux/build-layer-shell-qt.sh")
        .lines()
        .find_map(|line| line.strip_prefix("VERSION="))
        .context("no VERSION in build-layer-shell-qt.sh")?;
    writeln!(text, "\nLayerShellQt\n------------")?;
    writeln!(
        text,
        "On Wayland desktops with layer-shell, the app places its overlays with\n\
         LayerShellQt (https://invent.kde.org/plasma/layer-shell-qt), version {version}:\n\
         the separate libLayerShellQtInterface.so files in the app's lib folder and\n\
         liblayer-shell.so in its plugins/wayland-shell-integration folder; you may\n\
         replace them with your own builds.\n\
         Copyright 2021 Aleix Pol Gonzalez <aleixpol@blue-systems.com>\n\
         Copyright 2018 Drew DeVault <sir@cmpwn.com>\n\
         Copyright 2023 Aleix Pol Gonzalez <aleix.pol_gonzalez@mercedes-benz.com>\n\
         It is used under the GNU Lesser General Public License version 3, printed\n\
         under Qt above. Its source code is available from\n\
         https://download.kde.org/stable/plasma/{version}/ and, once KDE has moved it,\n\
         https://download.kde.org/Attic/plasma/{version}/."
    )?;
    writeln!(
        text,
        "\nIt builds in the wlr-layer-shell protocol:\n\n{}",
        normalized(include_str!("../../../LICENSES/HPND-sell-variant-wlr-layer-shell.txt"))
    )?;
    let mit = fs::read_to_string(license_file(root, "MIT")).context("reading the MIT license")?;
    writeln!(
        text,
        "\nand the xdg-shell and xdg-activation protocols, under the MIT license:\n\n\
         Copyright © 2008-2013 Kristian Høgsberg\n\
         Copyright © 2013 Rafael Antognolli\n\
         Copyright © 2013 Jasper St. Pierre\n\
         Copyright © 2010-2013 Intel Corporation\n\
         Copyright © 2015-2017 Samsung Electronics Co., Ltd\n\
         Copyright © 2015-2017 Red Hat Inc.\n\
         Copyright © 2020 Aleix Pol Gonzalez <aleixpol@kde.org>\n\
         Copyright © 2020 Carlos Garnacho <carlosg@gnome.org>\n\n{}\n",
        normalized(&mit)
    )?;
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

/// The phone's sound is decoded with libopus (#1043), which the
/// opusic-sys crate builds from its own copy of the source and links into
/// the app: the crate's license files don't carry libopus' own, so it's here.
fn write_libopus(text: &mut String) -> Result<()> {
    let copying = include_str!("../../../third_party/libopus/COPYING");
    writeln!(text, "\nlibopus\n-------")?;
    writeln!(
        text,
        "The phone's sound is decoded with libopus (https://opus-codec.org), version\n\
         1.6.1, built into the app, under the license below.\n"
    )?;
    writeln!(text, "{}\n", normalized(copying))?;
    Ok(())
}

/// The bundled fonts, by name, each with its license from `assets/fonts`.
fn write_fonts(text: &mut String, root: &Path, fonts: &[&str]) -> Result<()> {
    writeln!(text, "\nFonts\n-----")?;
    let (last, others) = fonts.split_last().context("no fonts")?;
    writeln!(text, "{} and {last}, under the SIL Open Font License 1.1:", others.join(", "))?;
    for font in fonts {
        let name = format!("OFL-{}.txt", font.replace(' ', ""));
        let path = root.join("assets/fonts").join(&name);
        let ofl = fs::read_to_string(&path).with_context(|| format!("reading {}", path.display()))?;
        writeln!(text, "\n--- {name} ---\n{}", ofl.trim_end())?;
    }
    Ok(())
}

fn write_icons(text: &mut String, root: &Path) -> Result<()> {
    writeln!(text, "\nIcons\n-----")?;
    writeln!(
        text,
        "The app's icons are Material Symbols Rounded by Google, cut down to the glyphs\n\
         it uses (MaterialSymbolsRounded-NL.ttf, compiled into the app), under the\n\
         Apache License, version 2.0 (below). Settings and the sidebar draw some\n\
         icons from Lucide, under the ISC License (below). The Discord, X and GitHub marks are from\n\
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
            authors: vec!["Ann Example".into()],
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
    fn a_crate_without_a_license_file_gets_the_text_it_offers() {
        let root = crate::repo_root();
        let mut crates = vec![
            krate("own", &[("LICENSE", "own text")]),
            krate("both", &[]),
            krate("mit", &[]),
            krate("mpl", &[]),
        ];
        crates[2].license = "MIT".into();
        // UniFFI, in the phone app, is published like this.
        crates[3].license = "MPL-2.0".into();
        add_missing_licenses(&mut crates, &root).unwrap();
        assert_eq!(crates[0].files.len(), 1);
        assert_eq!(crates[1].files[0].0, "used under Apache-2.0");
        assert!(crates[1].files[0].1.contains("Version 2.0, January 2004"));
        assert_eq!(crates[2].files[0].0, "used under MIT");
        assert!(crates[2].files[0].1.contains("Copyright (c) Ann Example"));
        assert_eq!(crates[3].files[0].0, "used under MPL-2.0");
        assert!(crates[3].files[0].1.contains("Mozilla Public License Version 2.0"));

        let mut other = vec![krate("other", &[])];
        other[0].license = "Unusual-1.0".into();
        assert!(add_missing_licenses(&mut other, &root).unwrap_err().to_string().contains("other 1.0.0"));
    }

    #[test]
    fn a_licenses_folder_in_a_crate_is_read_too() {
        let dir = std::env::temp_dir().join(format!("nectarlink-notices-{}", std::process::id()));
        fs::create_dir_all(dir.join("LICENSES")).unwrap();
        for (file, text) in [("LICENSE-MIT", "a"), ("README.md", "b"), ("LICENSES/Apache-2.0.txt", "c")] {
            fs::write(dir.join(file), text).unwrap();
        }
        let mut found: Vec<String> = license_files(&dir).into_iter().map(|(_, text)| text).collect();
        found.sort();
        fs::remove_dir_all(&dir).unwrap();
        assert_eq!(found, ["a", "c"]);
    }

    #[test]
    fn the_iphone_apps_crates_come_from_its_own_build() {
        assert_eq!(Os::from_target("aarch64-apple-ios").unwrap(), Os::Ios);
        let found = tree_crates("serde v1.0.1 (*)\n\nnetwatch v0.19.3 (/x/third_party/netwatch)\n");
        let of = |name: &str, version: &str| (name.to_owned(), version.to_owned());
        assert_eq!(found, BTreeSet::from([of("serde", "1.0.1"), of("netwatch", "0.19.3")]));
    }

    #[test]
    fn only_the_fonts_a_package_ships_are_listed() {
        let mut text = String::new();
        write_fonts(&mut text, &crate::repo_root(), &["Instrument Serif", "Space Mono"]).unwrap();
        assert!(text.contains("Instrument Serif and Space Mono, under"));
        assert!(text.contains("OFL-SpaceMono.txt") && !text.contains("Figtree"));
    }

    #[test]
    fn linux_packages_include_the_command_line_program() {
        assert!(Os::Linux.shipped_packages().contains(&"nectarlink-cli"));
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
    fn linux_packages_with_layer_shell_carry_its_notices() {
        let files = |names: &[&str]| names.iter().map(|n| (*n).to_owned()).collect::<BTreeSet<_>>();
        assert!(ships_layer_shell(&files(&["libQt6Core.so.6", "libLayerShellQtInterface.so.6"])));
        assert!(!ships_layer_shell(&files(&["libQt6Core.so.6", "libxdg-shell.so"])));
        let mut text = String::new();
        write_layer_shell(&mut text, &crate::repo_root()).unwrap();
        // The packages' checks look for this heading.
        assert!(text.contains("\nLayerShellQt\n---"));
        assert!(text.contains("download.kde.org/stable/plasma/6."), "the version from the build script");
        assert!(text.contains("Drew DeVault") && text.contains("Carlos Garnacho"));
        assert!(text.contains("Permission is hereby granted, free of charge"));
    }

    #[test]
    fn every_package_carries_the_libopus_license() {
        let mut text = String::new();
        write_libopus(&mut text).unwrap();
        assert!(text.contains("libopus") && text.contains("Xiph.Org, Skype Limited"));
        assert!(text.contains("Redistributions in binary form must reproduce the above copyright"));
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
            assert_eq!(text.contains("sign the app again"), os == Os::Mac, "{os:?}");
        }
    }

    #[test]
    fn takes_one_target_several_or_none() {
        assert_eq!(
            parse_args(&["out.txt"]).unwrap(),
            Args { out: "out.txt", targets: vec![DEFAULT_TARGET], qt: None }
        );
        assert_eq!(
            parse_args(&["out.txt", "--target", "x86_64-unknown-linux-gnu"]).unwrap(),
            Args { out: "out.txt", targets: vec!["x86_64-unknown-linux-gnu"], qt: None }
        );
        assert_eq!(
            parse_args(&["n.txt", "--target", "aarch64-apple-darwin", "--target", "x86_64-apple-darwin"])
                .unwrap(),
            Args { out: "n.txt", targets: vec!["aarch64-apple-darwin", "x86_64-apple-darwin"], qt: None }
        );
        assert!(parse_args(&[]).is_err());
        assert!(parse_args(&["out.txt", "--target"]).is_err());
        assert!(parse_args(&["out.txt", "--os", "linux"]).is_err());
    }

    #[test]
    fn takes_the_qt_and_the_shipped_folder_together() {
        assert_eq!(
            parse_args(&[
                "n.txt",
                "--qt",
                "/qt/6.12.0/gcc_64",
                "--target",
                "x86_64-unknown-linux-gnu",
                "--shipped",
                "pkg"
            ])
            .unwrap(),
            Args {
                out: "n.txt",
                targets: vec!["x86_64-unknown-linux-gnu"],
                qt: Some(("/qt/6.12.0/gcc_64", "pkg"))
            }
        );
        assert!(parse_args(&["n.txt", "--qt", "/qt"]).is_err());
        assert!(parse_args(&["n.txt", "--shipped", "pkg"]).is_err());
        assert!(parse_args(&["n.txt", "--qt", "/a", "--qt", "/b", "--shipped", "pkg"]).is_err());
    }

    fn component(name: &str, version: &str, license: &str, copyright: &str) -> qt_sbom::Component {
        qt_sbom::Component {
            name: name.into(),
            version: version.into(),
            license: license.into(),
            copyright: copyright.into(),
            usage: format!("Used in Qt for {name}."),
            url: format!("https://example.org/{name}"),
        }
    }

    fn qt_code(components: Vec<qt_sbom::Component>) -> QtCode {
        QtCode {
            version: "6.12.0".into(),
            components,
            matched: 3,
            license_texts: BTreeMap::from([("LicenseRef-PCRE2".to_owned(), "PCRE2's terms\r\n".to_owned())]),
        }
    }

    #[test]
    fn qt_code_prints_each_license_text_once() {
        let qt = qt_code(vec![
            component("FreeType", "2.14.3", "FTL OR GPL-2.0-only", "Copyright David Turner"),
            component("PCRE2", "10.48", "LicenseRef-PCRE2", "Copyright Philip Hazel"),
            component("zlib", "1.3.2", "Zlib", "(C) Jean-loup Gailly and Mark Adler"),
            component("md4c", "", "MIT", "Copyright Martin Mitáš"),
            component("HarfBuzz", "14.5.0", "MIT", "Copyright Google"),
        ]);
        let mut text = String::new();
        write_qt_third_party(&mut text, &crate::repo_root(), &qt).unwrap();

        for c in &qt.components {
            assert!(text.contains(&c.copyright), "{}", c.name);
            assert!(text.contains(&c.usage), "{}", c.name);
        }
        assert!(text.contains("\nFreeType 2.14.3  ·  FTL OR GPL-2.0-only\nhttps://example.org/FreeType\n"));
        assert!(text.contains("\nmd4c  ·  MIT\n"));
        assert!(text.contains("Qt\n6.12.0's own software bill of materials"));
        // FreeType is used under its own license, not the GPL; MIT's text
        // once for both, and PCRE2's from Qt's documents.
        assert_eq!(text.matches("--- FTL ---").count(), 1);
        assert!(!text.contains("--- GPL-2.0-only ---"));
        assert_eq!(text.matches("--- MIT ---").count(), 1);
        assert_eq!(text.matches("Permission is hereby granted, free of charge").count(), 1);
        assert!(text.contains("--- LicenseRef-PCRE2 ---\nPCRE2's terms\n"));
        assert!(text.contains("--- Zlib ---\n"));
    }

    #[test]
    fn a_license_without_its_text_stops_the_notices() {
        let qt =
            qt_code(vec![component("Mystery", "1.0", "MIT AND LicenseRef-Unknown AND No-Such-License", "")]);
        let err = write_qt_third_party(&mut String::new(), &crate::repo_root(), &qt).unwrap_err().to_string();
        assert!(err.contains("LicenseRef-Unknown, No-Such-License"), "{err}");
        assert!(!err.contains("MIT,"), "{err}");
    }

    #[test]
    fn the_licenses_qt_6_12_uses_have_their_texts() {
        // Every standard license Qt 6.12's third-party code in the shipped
        // modules names (Windows, Linux and macOS), so a package build finds
        // its text.
        for id in [
            "AFL-2.1",
            "Apache-2.0",
            "BSD-2-Clause",
            "BSD-3-Clause",
            "CC0-1.0",
            "FTL",
            "HPND",
            "HPND-sell-variant",
            "IJG",
            "Imlib2",
            "Libpng",
            "libpng-2.0",
            "MIT",
            "MIT-open-group",
            "MPL-2.0",
            "Unicode-3.0",
            "X11",
            "Zlib",
        ] {
            let path = license_file(&crate::repo_root(), id);
            assert!(fs::read_to_string(&path).is_ok_and(|t| !t.trim().is_empty()), "{}", path.display());
        }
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
