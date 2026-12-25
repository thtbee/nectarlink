// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! The third-party code inside the Qt a package ships, from Qt's own software
//! bill of materials: the SPDX documents a Qt install keeps in
//! `<Qt>/sbom/*.spdx.json` (Qt 6.8 and later, one per Qt repository).
//!
//! Each document lists the files Qt installs, the package (library, plugin,
//! tool) that contains each one, what each package depends on, and the
//! third-party code Qt builds in (from its `qt_attribution.json` files), with
//! copyright lines and an SPDX license expression. A package ships a Qt file
//! when a file of the same name is in it; the third-party code is everything
//! those files' packages depend on, directly or not.

use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    fs,
    path::Path,
};

use anyhow::{Context, Result, bail};
use serde_json::Value;

/// One piece of third-party code inside Qt.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Component {
    pub name: String,
    /// Empty when Qt doesn't know it.
    pub version: String,
    /// The SPDX license expression, as Qt gives it.
    pub license: String,
    pub copyright: String,
    /// What Qt uses it for, from its attribution file.
    pub usage: String,
    /// Where it comes from: its homepage or download link.
    pub url: String,
}

/// Qt's SBOM documents, read.
#[derive(Debug)]
pub struct Sbom {
    /// The Qt version (from the qtbase document's name).
    pub version: Option<String>,
    packages: BTreeMap<String, Value>,
    /// The packages containing a file of each name.
    contains: BTreeMap<String, BTreeSet<String>>,
    depends_on: BTreeMap<String, BTreeSet<String>>,
    /// The texts of the `LicenseRef-` licenses the documents define.
    pub license_texts: BTreeMap<String, String>,
}

/// An element reference without the document it's in: Qt's ids carry a
/// per-document hash, so they're unique across the documents read together.
fn local_id(id: &str) -> &str {
    match id.split_once(':') {
        Some((doc, rest)) if doc.starts_with("DocumentRef-") => rest,
        _ => id,
    }
}

fn file_name(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}

/// A value Qt fills in when it knows nothing.
fn known(value: Option<&str>) -> Option<&str> {
    value.map(str::trim).filter(|v| !v.is_empty() && !matches!(*v, "NOASSERTION" | "NONE" | "unknown"))
}

impl Sbom {
    /// The `*.spdx.json` documents in `<qt>/sbom`.
    pub fn read(qt: &Path) -> Result<Self> {
        let dir = qt.join("sbom");
        let mut paths: Vec<_> = fs::read_dir(&dir)
            .with_context(|| {
                format!(
                    "{} has no software bill of materials ({}): the notices need Qt 6.8 or later \
                     as Qt ships it, with its sbom folder",
                    qt.display(),
                    dir.display()
                )
            })?
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| p.to_string_lossy().ends_with(".spdx.json"))
            .collect();
        paths.sort();
        if paths.is_empty() {
            bail!("{} has no .spdx.json documents", dir.display());
        }
        let docs = paths
            .iter()
            .map(|p| {
                let text = fs::read_to_string(p).with_context(|| format!("reading {}", p.display()))?;
                serde_json::from_str(&text).with_context(|| format!("parsing {}", p.display()))
            })
            .collect::<Result<Vec<Value>>>()?;
        Ok(Self::from_documents(&docs))
    }

    pub fn from_documents(docs: &[Value]) -> Self {
        let mut sbom = Sbom {
            version: None,
            packages: BTreeMap::new(),
            contains: BTreeMap::new(),
            depends_on: BTreeMap::new(),
            license_texts: BTreeMap::new(),
        };
        for doc in docs {
            if let Some(version) = doc["name"].as_str().and_then(|n| n.strip_prefix("qtbase-")) {
                sbom.version = Some(version.to_owned());
            }
            for package in doc["packages"].as_array().into_iter().flatten() {
                if let Some(id) = package["SPDXID"].as_str() {
                    sbom.packages.insert(id.to_owned(), package.clone());
                }
            }
            let files: BTreeMap<&str, &str> = doc["files"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|f| Some((f["SPDXID"].as_str()?, file_name(f["fileName"].as_str()?))))
                .collect();
            for rel in doc["relationships"].as_array().into_iter().flatten() {
                let (Some(from), Some(to)) = (
                    rel["spdxElementId"].as_str().map(local_id),
                    rel["relatedSpdxElement"].as_str().map(local_id),
                ) else {
                    continue;
                };
                match rel["relationshipType"].as_str() {
                    Some("CONTAINS") => {
                        if let Some(name) = files.get(to) {
                            sbom.contains.entry((*name).to_owned()).or_default().insert(from.to_owned());
                        }
                    }
                    Some("DEPENDS_ON") => {
                        sbom.depends_on.entry(from.to_owned()).or_default().insert(to.to_owned());
                    }
                    _ => {}
                }
            }
            for info in doc["hasExtractedLicensingInfos"].as_array().into_iter().flatten() {
                if let (Some(id), Some(text)) = (info["licenseId"].as_str(), info["extractedText"].as_str()) {
                    sbom.license_texts.insert(id.to_owned(), text.to_owned());
                }
            }
        }
        sbom
    }

    /// The third-party code in the Qt files named `shipped` (file names, as in
    /// the package), each once, and how many of those names are Qt's.
    pub fn components(&self, shipped: &BTreeSet<String>) -> (Vec<Component>, usize) {
        let mut matched = 0;
        let mut seen = BTreeSet::new();
        let mut queue = VecDeque::new();
        for name in shipped {
            if let Some(packages) = self.contains.get(name) {
                matched += 1;
                for id in packages {
                    if seen.insert(id.as_str()) {
                        queue.push_back(id.as_str());
                    }
                }
            }
        }
        while let Some(id) = queue.pop_front() {
            for dep in self.depends_on.get(id).into_iter().flatten() {
                if seen.insert(dep.as_str()) {
                    queue.push_back(dep.as_str());
                }
            }
        }
        // The same code can be several packages (zlib is in Qt Core, Qt GUI and
        // Qt Network, FreeType a static library and its private module): one
        // entry for each name, version, license and copyright.
        let mut unique: BTreeMap<(String, String, String, String), Component> = BTreeMap::new();
        for c in seen.into_iter().filter_map(|id| self.packages.get(id)).filter_map(third_party) {
            let key = (c.name.clone(), c.version.clone(), c.license.clone(), c.copyright.clone());
            unique.entry(key).or_insert(c);
        }
        let mut components: Vec<Component> = unique.into_values().collect();
        components.sort_by_cached_key(|c| (c.name.to_lowercase(), c.version.clone()));
        (components, matched)
    }
}

/// A package of third-party code Qt builds in. Qt's own modules, tools and
/// plugins, and libraries it only finds on the system (which bring their own
/// notices, or aren't in the package), aren't.
fn third_party(package: &Value) -> Option<Component> {
    let id = package["SPDXID"].as_str()?;
    if !id.contains("-qt-3rdparty-") && !id.contains("-qt-bundled-3rdparty-") {
        return None;
    }
    let license = known(package["licenseConcluded"].as_str())?.to_owned();
    let comment = package["comment"].as_str().unwrap_or_default();
    // Qt copies its attribution file's entry into the comment.
    let field = |key: &str| {
        comment.lines().find_map(|line| line.trim().strip_prefix(key)).map(|v| v.trim().to_owned())
    };
    let url = [package["homepage"].as_str(), package["downloadLocation"].as_str()]
        .into_iter()
        .filter_map(known)
        .find(|u| u.starts_with("http"))
        .unwrap_or_default()
        .to_owned();
    Some(Component {
        name: field("Name:")
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| package["name"].as_str().unwrap_or(id).to_owned()),
        version: known(package["versionInfo"].as_str()).unwrap_or_default().to_owned(),
        license,
        copyright: known(package["copyrightText"].as_str()).unwrap_or_default().to_owned(),
        usage: field("Qt usage:").unwrap_or_default(),
        url,
    })
}

/// The licenses a component is used under, from its SPDX expression: every
/// one an `AND` joins, and of alternatives (`OR`) the first, as Qt orders
/// them (FreeType's FTL before the GPL). An exception (`WITH`) is a text of
/// its own. An expression with parentheses keeps every license it names.
pub fn chosen_licenses(expression: &str) -> Vec<String> {
    let chosen = if expression.contains('(') {
        expression
    } else {
        expression.split(" OR ").next().unwrap_or(expression)
    };
    let mut seen = BTreeSet::new();
    chosen
        .split(|c: char| c.is_whitespace() || c == '(' || c == ')')
        .filter(|t| !t.is_empty() && !matches!(*t, "AND" | "OR" | "WITH") && seen.insert(*t))
        .map(str::to_owned)
        .collect()
}

/// Every file name in `dir` and the folders inside it (links too, which
/// aren't followed): what the package ships.
pub fn file_names(dir: &Path) -> Result<BTreeSet<String>> {
    let mut names = BTreeSet::new();
    let mut dirs = vec![dir.to_path_buf()];
    while let Some(dir) = dirs.pop() {
        for entry in fs::read_dir(&dir).with_context(|| format!("reading {}", dir.display()))? {
            let entry = entry?;
            if entry.file_type()?.is_dir() {
                dirs.push(entry.path());
            } else {
                names.insert(entry.file_name().to_string_lossy().into_owned());
            }
        }
    }
    Ok(names)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    /// Two documents shaped as Qt writes them: qtbase with Core (which builds
    /// in zlib and PCRE2) and Gui (zlib again, and libpng), and a second
    /// document whose Quick refers back to Core.
    fn documents() -> Vec<Value> {
        let attribution = |id: &str, name: &str, version: &str, license: &str, copyright: &str| {
            json!({
                "SPDXID": format!("SPDXRef-Package-qtbase-qt-3rdparty-sources-{id}-aaaa"),
                "name": id,
                "versionInfo": version,
                "licenseConcluded": license,
                "copyrightText": copyright,
                "downloadLocation": "https://example.org/download",
                "comment": format!(
                    "\nCMake target name: {id}\n    Information extracted from:\n     qt_attribution.json\n    \
                     Name: {name}\n    Qt usage: Used in Qt for {name}.\n"
                ),
            })
        };
        let base = json!({
            "name": "qtbase-6.12.0",
            "packages": [
                {"SPDXID": "SPDXRef-Package-qtbase-qt-module-Core-aaaa", "name": "Core",
                 "licenseConcluded": "LGPL-3.0-only"},
                {"SPDXID": "SPDXRef-Package-qtbase-qt-module-Gui-aaaa", "name": "Gui",
                 "licenseConcluded": "LGPL-3.0-only"},
                {"SPDXID": "SPDXRef-Package-qtbase-qt-module-Sql-aaaa", "name": "Sql",
                 "licenseConcluded": "LGPL-3.0-only"},
                attribution("Core-Attribution-zlib", "zlib", "1.3.2", "Zlib", "(C) Jean-loup Gailly and Mark Adler"),
                attribution("Gui-Attribution-zlib", "zlib", "1.3.2", "Zlib", "(C) Jean-loup Gailly and Mark Adler"),
                {"SPDXID": "SPDXRef-Package-qtbase-qt-bundled-3rdparty-module-BundledPcre2-aaaa",
                 "name": "BundledPcre2", "versionInfo": "10.48",
                 "licenseConcluded": "LicenseRef-PCRE2", "copyrightText": "Copyright (c) Philip Hazel",
                 "homepage": "NOASSERTION", "downloadLocation": "https://pcre2.example/pcre2.tar.bz2",
                 "comment": "\n    Name: PCRE2\n    Qt usage: Used in Qt Core (QRegularExpression).\n"},
                attribution("Gui-Attribution-libpng", "LibPNG", "unknown", "Libpng AND libpng-2.0", "Copyright PNG authors"),
                attribution("Sql-Attribution-sqlite", "SQLite", "3.53", "blessing", "NOASSERTION"),
                {"SPDXID": "SPDXRef-Package-qtbase-system-3rdparty-WrapAtomic-aaaa", "name": "WrapAtomic",
                 "licenseConcluded": "NOASSERTION"},
            ],
            "files": [
                {"SPDXID": "SPDXRef-File-core", "fileName": "./lib/libQt6Core.so.6.12.0"},
                {"SPDXID": "SPDXRef-File-gui", "fileName": "./lib/libQt6Gui.so.6.12.0"},
                {"SPDXID": "SPDXRef-File-sql", "fileName": "./lib/libQt6Sql.so.6.12.0"},
            ],
            "relationships": [
                {"spdxElementId": "SPDXRef-Package-qtbase-qt-module-Core-aaaa", "relationshipType": "CONTAINS",
                 "relatedSpdxElement": "SPDXRef-File-core"},
                {"spdxElementId": "SPDXRef-Package-qtbase-qt-module-Gui-aaaa", "relationshipType": "CONTAINS",
                 "relatedSpdxElement": "SPDXRef-File-gui"},
                {"spdxElementId": "SPDXRef-Package-qtbase-qt-module-Sql-aaaa", "relationshipType": "CONTAINS",
                 "relatedSpdxElement": "SPDXRef-File-sql"},
                {"spdxElementId": "SPDXRef-Package-qtbase-qt-module-Core-aaaa", "relationshipType": "DEPENDS_ON",
                 "relatedSpdxElement": "SPDXRef-Package-qtbase-qt-3rdparty-sources-Core-Attribution-zlib-aaaa"},
                {"spdxElementId": "SPDXRef-Package-qtbase-qt-module-Core-aaaa", "relationshipType": "DEPENDS_ON",
                 "relatedSpdxElement": "SPDXRef-Package-qtbase-qt-bundled-3rdparty-module-BundledPcre2-aaaa"},
                {"spdxElementId": "SPDXRef-Package-qtbase-qt-module-Core-aaaa", "relationshipType": "DEPENDS_ON",
                 "relatedSpdxElement": "SPDXRef-Package-qtbase-system-3rdparty-WrapAtomic-aaaa"},
                {"spdxElementId": "SPDXRef-Package-qtbase-qt-module-Gui-aaaa", "relationshipType": "DEPENDS_ON",
                 "relatedSpdxElement": "SPDXRef-Package-qtbase-qt-module-Core-aaaa"},
                {"spdxElementId": "SPDXRef-Package-qtbase-qt-module-Gui-aaaa", "relationshipType": "DEPENDS_ON",
                 "relatedSpdxElement": "SPDXRef-Package-qtbase-qt-3rdparty-sources-Gui-Attribution-zlib-aaaa"},
                {"spdxElementId": "SPDXRef-Package-qtbase-qt-module-Gui-aaaa", "relationshipType": "DEPENDS_ON",
                 "relatedSpdxElement": "SPDXRef-Package-qtbase-qt-3rdparty-sources-Gui-Attribution-libpng-aaaa"},
                {"spdxElementId": "SPDXRef-Package-qtbase-qt-module-Sql-aaaa", "relationshipType": "DEPENDS_ON",
                 "relatedSpdxElement": "SPDXRef-Package-qtbase-qt-3rdparty-sources-Sql-Attribution-sqlite-aaaa"},
            ],
            "hasExtractedLicensingInfos": [
                {"licenseId": "LicenseRef-PCRE2", "extractedText": "PCRE2's terms"},
            ],
        });
        let declarative = json!({
            "name": "qtdeclarative-6.12.0",
            "packages": [
                {"SPDXID": "SPDXRef-Package-qtdeclarative-qt-module-Quick-bbbb", "name": "Quick",
                 "licenseConcluded": "LGPL-3.0-only"},
            ],
            "files": [{"SPDXID": "SPDXRef-File-quick", "fileName": "./bin/Qt6Quick.dll"}],
            "relationships": [
                {"spdxElementId": "SPDXRef-Package-qtdeclarative-qt-module-Quick-bbbb",
                 "relationshipType": "CONTAINS", "relatedSpdxElement": "SPDXRef-File-quick"},
                {"spdxElementId": "SPDXRef-Package-qtdeclarative-qt-module-Quick-bbbb",
                 "relationshipType": "DEPENDS_ON",
                 "relatedSpdxElement": "DocumentRef-qtbase-aaaa:SPDXRef-Package-qtbase-qt-module-Core-aaaa"},
            ],
        });
        vec![base, declarative]
    }

    fn names(shipped: &[&str]) -> BTreeSet<String> {
        shipped.iter().map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn reads_the_version_and_license_texts() {
        let sbom = Sbom::from_documents(&documents());
        assert_eq!(sbom.version.as_deref(), Some("6.12.0"));
        assert_eq!(sbom.license_texts["LicenseRef-PCRE2"], "PCRE2's terms");
    }

    #[test]
    fn a_module_brings_its_own_code_and_what_it_depends_on() {
        let sbom = Sbom::from_documents(&documents());
        // Qt Quick, in the other document, depends on Core: zlib and PCRE2,
        // not Gui's libpng, nor the system's atomics.
        let (components, matched) = sbom.components(&names(&["Qt6Quick.dll", "nectarlink-desktop.exe"]));
        assert_eq!(matched, 1);
        let listed: Vec<&str> = components.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(listed, ["PCRE2", "zlib"]);
        let pcre2 = &components[0];
        assert_eq!(pcre2.version, "10.48");
        assert_eq!(pcre2.license, "LicenseRef-PCRE2");
        assert_eq!(pcre2.copyright, "Copyright (c) Philip Hazel");
        assert_eq!(pcre2.usage, "Used in Qt Core (QRegularExpression).");
        assert_eq!(pcre2.url, "https://pcre2.example/pcre2.tar.bz2");
    }

    #[test]
    fn code_several_modules_build_in_is_listed_once() {
        let sbom = Sbom::from_documents(&documents());
        let (components, matched) =
            sbom.components(&names(&["libQt6Core.so.6.12.0", "libQt6Gui.so.6.12.0", "libQt6Gui.so.6"]));
        assert_eq!(matched, 2);
        let listed: Vec<&str> = components.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(listed, ["LibPNG", "PCRE2", "zlib"]);
        // Qt's "unknown" version is left blank.
        assert_eq!(components[0].version, "");
    }

    #[test]
    fn modules_left_out_bring_nothing() {
        let sbom = Sbom::from_documents(&documents());
        let (with_sql, _) = sbom.components(&names(&["libQt6Core.so.6.12.0", "libQt6Sql.so.6.12.0"]));
        assert!(with_sql.iter().any(|c| c.name == "SQLite"));
        // A blank copyright stays blank rather than reading NOASSERTION.
        assert!(with_sql.iter().any(|c| c.name == "SQLite" && c.copyright.is_empty()));
        let (without, _) = sbom.components(&names(&["libQt6Core.so.6.12.0"]));
        assert!(!without.iter().any(|c| c.name == "SQLite"));
        let (nothing, matched) = sbom.components(&names(&["libfoo.so"]));
        assert!(nothing.is_empty());
        assert_eq!(matched, 0);
    }

    #[test]
    fn picks_the_licenses_a_component_is_used_under() {
        assert_eq!(chosen_licenses("Zlib"), ["Zlib"]);
        assert_eq!(chosen_licenses("Libpng AND libpng-2.0"), ["Libpng", "libpng-2.0"]);
        assert_eq!(chosen_licenses("FTL OR GPL-2.0-only"), ["FTL"]);
        assert_eq!(chosen_licenses("CC0-1.0 OR Apache-2.0"), ["CC0-1.0"]);
        assert_eq!(
            chosen_licenses("GPL-2.0-only WITH Linux-syscall-note"),
            ["GPL-2.0-only", "Linux-syscall-note"]
        );
        assert_eq!(
            chosen_licenses("(MIT OR Apache-2.0) AND BSD-3-Clause"),
            ["MIT", "Apache-2.0", "BSD-3-Clause"]
        );
    }

    #[test]
    fn strips_document_references() {
        assert_eq!(local_id("DocumentRef-qtbase-aaaa:SPDXRef-Package-x"), "SPDXRef-Package-x");
        assert_eq!(local_id("SPDXRef-Package-x"), "SPDXRef-Package-x");
        assert_eq!(file_name("./plugins/imageformats/qjpeg.dll"), "qjpeg.dll");
        assert_eq!(file_name("./lib/QtCore.framework/Versions/A/QtCore"), "QtCore");
    }
}
