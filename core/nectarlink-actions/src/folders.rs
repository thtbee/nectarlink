// SPDX-License-Identifier: MPL-2.0
//! The folders the user lets agents, and tools that use the local automation API, send
//! files from ([`Store::send_folders`]).
//! A file in one of them goes without a question; for any other the user is
//! asked each time, and may add its folder from there.
//!
//! Both sides are compared as the system resolves them: links and `..` followed,
//! short names and other spellings of the same name turned into the one on disk.
//! A folder's path is resolved once, when it's added, so a link put in its place
//! later doesn't lead anywhere else.

use std::path::{Component, Path, PathBuf, Prefix};

use nectarlink_core::{FileSource, OutgoingFile};
use serde_json::Value;

use crate::{
    ask::Line,
    error::ActionError,
    paths,
    store::{Store, StoreError},
    untrusted::spelled_out,
};

/// The actions that send files from this PC.
pub const SENDS: [&str; 2] = ["files.send", "storage.upload"];

/// What the window says in place of a file's name when a whole folder goes.
pub const WHOLE_FOLDER: &str = "Everything in this folder";

/// Why a folder can't be one of them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refused {
    /// It isn't there, or isn't a folder.
    NotAFolder,
    /// On another computer, where others may put files in it.
    Network,
    /// It holds keys or logins.
    Private,
    /// A whole drive, or the user's own folder with everything in it.
    TooWide,
}

/// What a call would send from this PC.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Sending {
    /// The files and folders, resolved, in the order asked for, each one [`once`].
    pub paths: Vec<PathBuf>,
    /// Whether any of them is outside the folders the user chose.
    pub outside: bool,
}

/// What action `id` would send with `args`, or `None` when it sends no files.
pub(crate) fn sending(id: &str, args: &Value, store: &Store) -> Result<Option<Sending>, ActionError> {
    let raw: Vec<&str> = match id {
        "files.send" => args
            .get("paths")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .collect(),
        "storage.upload" => args.get("source").and_then(Value::as_str).into_iter().collect(),
        _ => return Ok(None),
    };
    let paths = once(raw.into_iter().map(paths::checked).collect::<Result<Vec<_>, _>>()?);
    // Without the list nothing is in it, and the user is asked.
    let chosen = store.send_folders().unwrap_or_else(|e| {
        tracing::warn!(error = %e, "can't read the folders agents may send from");
        Vec::new()
    });
    let outside = !paths.iter().all(|path| chosen.iter().any(|folder| path.starts_with(folder)));
    Ok(Some(Sending { paths, outside }))
}

/// Resolved `paths`, each one once: not the same one again, nor what's in a folder
/// that goes whole anyway. This is what's sent and what the
/// window speaks of.
pub(crate) fn once(paths: Vec<PathBuf>) -> Vec<PathBuf> {
    let mut kept: Vec<PathBuf> = Vec::with_capacity(paths.len());
    for path in &paths {
        let in_another = paths.iter().any(|other| other != path && path.starts_with(other));
        if !in_another && !kept.contains(path) {
            kept.push(path.clone());
        }
    }
    kept
}

/// The files behind `paths`, resolved before and let through by the gateway, ready to send.
/// Walks folders file by file: not on the runtime's own threads.
pub fn outgoing(paths: &[PathBuf]) -> Result<Vec<OutgoingFile>, ActionError> {
    let files = nectarlink_core::outgoing_paths(paths)?;
    paths::check_contents(&files)?;
    if files.is_empty() {
        return Err(ActionError::invalid("Nothing to send there."));
    }
    // They may wait long for the device: only these files go then, not what a link leads to.
    Ok(files
        .into_iter()
        .map(|f| match f.source {
            FileSource::Path(path) => {
                OutgoingFile { source: FileSource::Resolved(path), name: f.name, folder: f.folder }
            }
            source => OutgoingFile { source, name: f.name, folder: f.folder },
        })
        .collect())
}

/// The most whole folders the window names in the part that's always in view.
const FOLDERS_IN_VIEW: usize = 3;

impl Sending {
    /// The one folder everything is in, if it's one: a file's own, or the folder
    /// that goes whole.
    fn folder(&self) -> Option<PathBuf> {
        let mut folders = self.paths.iter().map(|path| {
            if path.is_dir() { Some(path.clone()) } else { path.parent().map(Path::to_path_buf) }
        });
        let first = folders.next()??;
        folders.all(|folder| folder.as_ref() == Some(&first)).then_some(first)
    }

    /// The folder "Always from this folder" adds. Only when the window names it,
    /// and it's one the user could add in Settings.
    pub fn offer(&self) -> Option<PathBuf> {
        self.folder().filter(|folder| self.outside && may_be_chosen(folder).is_ok())
    }

    /// The window's lines about the files: which ones, and the folder they're in.
    /// First what's always in view, then the rest. The same ones whether or not
    /// the folder is chosen by now.
    pub fn lines(&self) -> (Vec<Line>, Vec<Line>) {
        let line = |label: &str, value: String| (label.to_owned(), value);
        let mut target = Vec::new();
        let mut rest = Vec::new();
        match self.paths.as_slice() {
            [one] if one.is_dir() => target.push(line("files", WHOLE_FOLDER.into())),
            [one] => {
                let name = one.file_name().map_or_else(|| shown(one), |n| n.to_string_lossy().into_owned());
                target.push(line("file", spelled_out(&name)));
            }
            all => {
                let (folders, files): (Vec<&PathBuf>, Vec<&PathBuf>) = all.iter().partition(|p| p.is_dir());
                if folders.len() > FOLDERS_IN_VIEW {
                    // Files and folders, by how many of both.
                    target.push(line("paths", all.len().to_string()));
                } else {
                    // The files first: under a folder, their number would read as what's in it.
                    if !files.is_empty() {
                        target.push(line("files", files.len().to_string()));
                    }
                    // Then each folder as when it goes alone.
                    for folder in &folders {
                        target.push(line("files", WHOLE_FOLDER.into()));
                        target.push(line("folder", shown(folder)));
                    }
                }
                let path = |p: &PathBuf| {
                    let mut text = shown(p);
                    // The separator at its end tells a folder from a file. A drive has one.
                    if folders.contains(&p) && !text.ends_with(std::path::MAIN_SEPARATOR) {
                        text.push(std::path::MAIN_SEPARATOR);
                    }
                    text
                };
                rest.push(line("paths", all.iter().map(path).collect::<Vec<_>>().join("\n")));
            }
        }
        if let Some(folder) = self.folder() {
            target.push(line("folder", shown(&folder)));
        }
        (target, rest)
    }
}

/// A resolved path as people write it, with nothing hidden in it.
pub fn shown(path: &Path) -> String {
    let text = path.to_string_lossy();
    let plain = match text.strip_prefix(r"\\?\UNC\") {
        Some(share) => format!(r"\\{share}"),
        None => text.strip_prefix(r"\\?\").unwrap_or(&text).to_owned(),
    };
    spelled_out(&plain)
}

/// `folder`, resolved, if agents may be allowed to send from it.
pub fn choose(folder: &Path) -> Result<PathBuf, Refused> {
    let resolved = folder.canonicalize().map_err(|_| Refused::NotAFolder)?;
    may_be_chosen(&resolved)?;
    Ok(resolved)
}

fn may_be_chosen(resolved: &Path) -> Result<(), Refused> {
    let home = std::env::home_dir().and_then(|home| home.canonicalize().ok());
    check(resolved, home.as_deref())
}

fn check(resolved: &Path, home: Option<&Path>) -> Result<(), Refused> {
    if let Some(Component::Prefix(prefix)) = resolved.components().next()
        && !matches!(prefix.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_))
    {
        return Err(Refused::Network);
    }
    if !resolved.is_dir() {
        return Err(Refused::NotAFolder);
    }
    if resolved.parent().is_none() || home.is_some_and(|home| home.starts_with(resolved)) {
        return Err(Refused::TooWide);
    }
    if paths::is_private(resolved) {
        return Err(Refused::Private);
    }
    Ok(())
}

/// Lets agents send from `folder` ([`choose`]d before) from now on.
pub fn add(store: &Store, folder: &Path) -> Result<(), StoreError> {
    if store.send_folders()?.iter().any(|chosen| folder.starts_with(chosen)) {
        return Ok(());
    }
    store.add_send_folder(folder)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    struct Place {
        _dir: tempfile::TempDir,
        chosen: PathBuf,
        other: PathBuf,
        store: Store,
    }

    /// `chosen`, in the list, and `other` beside it, with a file in each.
    fn place() -> Place {
        let dir = tempfile::tempdir().unwrap();
        let folder = |name: &str| {
            let folder = dir.path().join(name);
            std::fs::create_dir(&folder).unwrap();
            std::fs::write(folder.join("report.pdf"), "x").unwrap();
            folder
        };
        let (chosen, other) = (folder("Chosen"), folder("Other"));
        let store = Store::in_memory().unwrap();
        add(&store, &choose(&chosen).unwrap()).unwrap();
        Place { _dir: dir, chosen, other, store }
    }

    fn send(place: &Place, paths: &[PathBuf]) -> Sending {
        let paths: Vec<_> = paths.iter().map(|p| p.to_string_lossy()).collect();
        sending("files.send", &json!({ "paths": paths }), &place.store).unwrap().unwrap()
    }

    #[test]
    fn only_whats_in_a_chosen_folder_goes_unasked() {
        let p = place();
        std::fs::create_dir(p.chosen.join("Deep")).unwrap();
        std::fs::write(p.chosen.join("Deep").join("a.txt"), "x").unwrap();
        assert!(!send(&p, &[p.chosen.join("report.pdf")]).outside);
        assert!(!send(&p, &[p.chosen.join("Deep").join("a.txt")]).outside);
        assert!(!send(&p, std::slice::from_ref(&p.chosen)).outside, "the folder itself");
        assert!(send(&p, &[p.other.join("report.pdf")]).outside);
        assert!(send(&p, &[p.chosen.parent().unwrap().to_owned()]).outside, "the folder above it");
        assert!(
            send(&p, &[p.chosen.join("report.pdf"), p.other.join("report.pdf")]).outside,
            "one is enough"
        );
        // Neither a folder whose name starts the same.
        let alike = p.chosen.with_file_name("Chosen2");
        std::fs::create_dir(&alike).unwrap();
        std::fs::write(alike.join("a.txt"), "x").unwrap();
        assert!(send(&p, &[alike.join("a.txt")]).outside);
        let upload = json!({ "source": p.other.join("report.pdf").to_string_lossy(), "path": "Download" });
        assert!(sending("storage.upload", &upload, &p.store).unwrap().unwrap().outside);
        assert!(sending("link.open", &json!({}), &p.store).unwrap().is_none());
    }

    #[test]
    fn dots_and_other_spellings_lead_to_the_same_place() {
        let p = place();
        let around = p.chosen.join("..").join("Other").join("report.pdf");
        let sent = send(&p, &[around]);
        assert!(sent.outside);
        assert_eq!(sent.paths, [p.other.join("report.pdf").canonicalize().unwrap()]);
        assert!(!send(&p, &[p.other.join("..").join("Chosen").join("report.pdf")]).outside);
        #[cfg(windows)]
        {
            let shouted = PathBuf::from(p.chosen.join("report.pdf").to_string_lossy().to_uppercase());
            assert!(!send(&p, &[shouted]).outside);
        }
    }

    /// A link to `to` at `link`: a junction on Windows, which needs no rights.
    fn link_folder(to: &Path, link: &Path) {
        #[cfg(unix)]
        std::os::unix::fs::symlink(to, link).unwrap();
        #[cfg(windows)]
        {
            let made = std::process::Command::new("cmd")
                .args(["/C", "mklink", "/J"])
                .arg(link)
                .arg(to)
                .stdout(std::process::Stdio::null())
                .status()
                .unwrap();
            assert!(made.success());
        }
    }

    #[test]
    fn a_link_out_of_a_chosen_folder_is_outside() {
        let p = place();
        link_folder(&p.other, &p.chosen.join("Out"));
        let sent = send(&p, &[p.chosen.join("Out").join("report.pdf")]);
        assert!(sent.outside);
        assert_eq!(sent.lines().0[1], ("folder".to_owned(), shown(&p.other.canonicalize().unwrap())));
        // And one into it is inside: what counts is where the file is.
        link_folder(&p.chosen, &p.other.join("In"));
        assert!(!send(&p, &[p.other.join("In").join("report.pdf")]).outside);
    }

    #[test]
    fn a_link_put_in_a_chosen_folders_place_leads_nowhere_else() {
        let p = place();
        std::fs::remove_dir_all(&p.chosen).unwrap();
        link_folder(&p.other, &p.chosen);
        assert!(send(&p, &[p.chosen.join("report.pdf")]).outside);
    }

    #[test]
    fn the_window_names_the_file_and_its_folder() {
        let p = place();
        let label = |s: &Sending| s.lines().0.into_iter().map(|(label, _)| label).collect::<Vec<_>>();
        let one = send(&p, &[p.other.join("report.pdf")]);
        assert_eq!(one.lines().0[0], ("file".to_owned(), "report.pdf".to_owned()));
        assert_eq!(label(&one), ["file", "folder"]);
        assert_eq!(one.offer(), Some(p.other.canonicalize().unwrap()));
        let whole = send(&p, std::slice::from_ref(&p.other));
        assert_eq!(whole.lines().0[0], ("files".to_owned(), WHOLE_FOLDER.to_owned()));
        assert_eq!(whole.offer(), one.offer());
        // From two folders: every path, and nothing to allow for good.
        let two = send(&p, &[p.chosen.join("report.pdf"), p.other.join("report.pdf")]);
        assert_eq!(label(&two), ["files"]);
        assert_eq!(two.lines().1[0].1.lines().count(), 2);
        assert_eq!(two.offer(), None);
        // In a chosen folder there's nothing to add.
        assert_eq!(send(&p, &[p.chosen.join("report.pdf")]).offer(), None);
    }

    #[test]
    fn each_file_and_folder_counts_once() {
        let p = place();
        let report = p.other.join("report.pdf");
        let real = |path: &Path| path.canonicalize().unwrap();
        assert_eq!(send(&p, &[report.clone(), report.clone()]).paths, [real(&report)]);
        // The same folder twice, or with a file of its own, is that folder.
        let alone = send(&p, std::slice::from_ref(&p.other));
        let around = p.chosen.join("..").join("Other");
        for paths in [vec![p.other.clone(), around], vec![report.clone(), p.other.clone(), report.clone()]] {
            let sent = send(&p, &paths);
            assert_eq!(sent, alone);
            assert_eq!(sent.lines(), alone.lines());
            assert_eq!(sent.offer(), alone.offer());
        }
        // A name that only starts the same is another folder.
        let alike = p.other.with_file_name("Other2");
        std::fs::create_dir(&alike).unwrap();
        assert_eq!(send(&p, &[p.other.clone(), alike.clone()]).paths, [real(&p.other), real(&alike)]);
    }

    #[test]
    fn a_folder_among_others_is_named_and_not_counted_as_a_file() {
        let p = place();
        let whole = |folder: &Path| {
            let folder = shown(&folder.canonicalize().unwrap());
            [("files".to_owned(), WHOLE_FOLDER.to_owned()), ("folder".to_owned(), folder)]
        };
        let sent = send(&p, &[p.other.clone(), p.chosen.join("report.pdf")]);
        let (target, rest) = sent.lines();
        assert_eq!(target[0], ("files".to_owned(), "1".to_owned()), "the file beside it");
        assert_eq!(target[1..], whole(&p.other));
        let paths: Vec<_> = rest[0].1.lines().collect();
        assert!(
            paths[0].ends_with(std::path::MAIN_SEPARATOR) && paths[1].ends_with("report.pdf"),
            "{paths:?}"
        );
        assert_eq!(sent.offer(), None);
        // Two folders and nothing else: no number at all.
        let (target, _) = send(&p, &[p.other.clone(), p.chosen.clone()]).lines();
        assert_eq!(target, [whole(&p.other), whole(&p.chosen)].concat());
        // Too many to keep in view: how many of both, and the paths below.
        let many: Vec<PathBuf> = (0..4).map(|n| p.other.with_file_name(format!("Many{n}"))).collect();
        many.iter().for_each(|folder| std::fs::create_dir(folder).unwrap());
        let (target, rest) = send(&p, &many).lines();
        assert_eq!(target, [("paths".to_owned(), "4".to_owned())]);
        assert_eq!(rest[0].1.lines().filter(|path| path.ends_with(std::path::MAIN_SEPARATOR)).count(), 4);
    }

    #[test]
    fn folders_that_are_too_much_cant_be_chosen() {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().canonicalize().unwrap();
        for name in ["Documents", ".ssh"] {
            std::fs::create_dir(home.join(name)).unwrap();
        }
        std::fs::write(home.join("a.txt"), "x").unwrap();
        assert_eq!(check(&home.join("Documents"), Some(&home)), Ok(()));
        assert_eq!(check(&home, Some(&home)), Err(Refused::TooWide));
        assert_eq!(check(home.parent().unwrap(), Some(&home)), Err(Refused::TooWide));
        assert_eq!(check(home.ancestors().last().unwrap(), None), Err(Refused::TooWide), "a whole drive");
        assert_eq!(check(&home.join(".ssh"), Some(&home)), Err(Refused::Private));
        assert_eq!(check(&home.join("a.txt"), Some(&home)), Err(Refused::NotAFolder));
        assert_eq!(choose(&home.join("gone")), Err(Refused::NotAFolder));
        #[cfg(windows)]
        for share in [r"\\server\share\x", r"\\?\UNC\server\share\x"] {
            assert_eq!(check(Path::new(share), None), Err(Refused::Network), "{share}");
        }
    }

    #[test]
    fn a_folder_in_a_chosen_one_isnt_added_again() {
        let p = place();
        std::fs::create_dir(p.chosen.join("Deep")).unwrap();
        add(&p.store, &choose(&p.chosen.join("Deep")).unwrap()).unwrap();
        assert_eq!(p.store.send_folders().unwrap(), [p.chosen.canonicalize().unwrap()]);
    }

    #[test]
    fn paths_are_shown_as_people_write_them() {
        assert_eq!(shown(Path::new(r"\\?\C:\Users\bee\Docs")), r"C:\Users\bee\Docs");
        assert_eq!(shown(Path::new(r"\\?\UNC\nas\media")), r"\\nas\media");
        assert_eq!(shown(Path::new("/home/bee/Docs")), "/home/bee/Docs");
        assert_eq!(shown(Path::new("/home/bee/a\u{202E}b")), "/home/bee/a[U+202E]b");
    }
}
