// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Ctrl+V in Chat (#1828): copied files and a copied picture are shown first, and go to
//! the device once the user says so, the way "Send files" sends them.
//!
//! A picture isn't a file yet. It becomes one in [`FOLDER`] when it's sent, so that it waits,
//! goes on after a restart and shows in the chat like any other, and it stays as long as the
//! chat or the send queue has it.

use std::{
    collections::HashSet,
    io,
    path::{Path, PathBuf},
    sync::{
        Mutex, MutexGuard,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};

use data_encoding::BASE64;
use nectarlink_core::{DeviceId, FileSource, Node, TimelineQuery};
use serde_json::json;

use crate::{
    bridge::{app, timeline},
    core_host,
    platform::{
        clipboard::{self, Image},
        image,
    },
    transfers,
    worker::Latest,
};

/// Where sent pictures are, in the data folder.
const FOLDER: &str = "pasted";
/// How many names are listed.
const NAMES: usize = 3;
/// The longest side of a picture's preview, in pixels.
const PREVIEW: u32 = 880;
/// A picture this new may be on its way into the send queue.
const NEW: Duration = Duration::from_secs(10 * 60);

/// What's copied and can be sent from Chat.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Copied {
    Files(Vec<PathBuf>),
    Picture(Image),
}

/// Whether the text copied together with `files`, or with a picture (no files), is what the
/// user means. File managers copy the files' names or paths as text beside them.
pub fn text_wins(text: &str, files: &[PathBuf]) -> bool {
    let mut lines = text.split(['\n', '\r', '\0']).map(str::trim).filter(|line| !line.is_empty()).peekable();
    if lines.peek().is_none() {
        return false;
    }
    if files.is_empty() {
        return true;
    }
    let mut known = HashSet::from(["copy".to_owned(), "cut".into(), "x-special/nautilus-clipboard".into()]);
    for file in files {
        known.insert(file.to_string_lossy().into_owned());
        // A Mac can hide the ending, and shows a `:` in a name as `/`.
        for name in [file.file_name(), file.file_stem()].into_iter().flatten() {
            let name = name.to_string_lossy();
            known.insert(name.replace(':', "/"));
            known.insert(name.into_owned());
        }
    }
    let path_of = |line: &str| crate::messages::url_to_path(line).to_string_lossy().into_owned();
    !lines.all(|line| {
        let line = line.trim_matches('"');
        known.contains(line) || (line.starts_with("file://") && known.contains(&path_of(line)))
    })
}

/// What goes to the device after a yes.
enum Payload {
    Files(Vec<PathBuf>),
    Png(Vec<u8>),
}

struct Pending {
    id: u64,
    /// Once it was looked at, and can be sent.
    payload: Option<Payload>,
}

static PENDING: Mutex<Option<Pending>> = Mutex::new(None);

fn pending() -> MutexGuard<'static, Option<Pending>> {
    PENDING.lock().unwrap_or_else(|e| e.into_inner())
}

/// What the question shows, as JSON for `ChatPasteSheet`.
#[derive(Debug, Default, PartialEq, Eq)]
struct Shown {
    picture: bool,
    names: Vec<String>,
    /// How many more there are than `names`.
    more: usize,
    /// How many files and how large, in words.
    summary: String,
    /// A URL.
    preview: String,
    /// Why it can't be sent.
    problem: String,
    ready: bool,
}

impl Shown {
    fn new(copied: &Copied) -> Self {
        let Copied::Files(paths) = copied else { return Self { picture: true, ..Self::default() } };
        let name =
            |path: &PathBuf| path.file_name().unwrap_or(path.as_os_str()).to_string_lossy().into_owned();
        Self {
            names: paths.iter().take(NAMES).map(name).collect(),
            more: paths.len().saturating_sub(NAMES),
            ..Self::default()
        }
    }

    fn json(&self) -> String {
        json!({
            "picture": self.picture,
            "names": self.names,
            "more": self.more,
            "summary": self.summary,
            "preview": self.preview,
            "problem": self.problem,
            "ready": self.ready,
        })
        .to_string()
    }
}

/// Takes the files or the picture that's copied, to ask about it. Gives what to show now, or
/// `None` when a paste means text (or nothing). `looked` gets it again, on another thread,
/// once the files are counted or the picture is read.
pub fn offer(looked: impl FnOnce(String) + Send + 'static) -> Option<String> {
    static LOOKS: Latest = Latest::new("chat-paste");
    static NEXT: AtomicU64 = AtomicU64::new(1);
    let copied = clipboard::read_for_chat()?;
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    *pending() = Some(Pending { id, payload: None });
    let first = Shown::new(&copied);
    let json = first.json();
    LOOKS.ask(
        move || look_at(copied, first),
        move |(shown, payload)| {
            {
                let mut pending = pending();
                let Some(asked) = pending.as_mut().filter(|p| p.id == id) else { return };
                asked.payload = payload;
            }
            looked(shown.json());
        },
    );
    Some(json)
}

fn look_at(copied: Copied, mut shown: Shown) -> (Shown, Option<Payload>) {
    let looked = match copied {
        Copied::Files(paths) => count(&paths, &mut shown).map(|()| Payload::Files(paths)),
        Copied::Picture(picture) => read(&picture, &mut shown).map(Payload::Png),
    };
    match looked {
        Ok(payload) => {
            shown.ready = true;
            (shown, Some(payload))
        }
        Err(problem) => {
            shown.problem = problem;
            (shown, None)
        }
    }
}

/// Counts what's in `paths`, folders with all that's in them, as sending them does.
fn count(paths: &[PathBuf], shown: &mut Shown) -> Result<(), String> {
    let files = transfers::outgoing(paths)?;
    let size_of = |source: &FileSource| match source {
        FileSource::Path(path) => std::fs::metadata(path).map_or(0, |m| m.len()),
        _ => 0,
    };
    let size = timeline::format_bytes(files.iter().map(|f| size_of(&f.source)).sum());
    shown.summary =
        if files.len() > 1 { format!("{} · {size}", transfers::file_count(files.len())) } else { size };
    if let [one] = paths
        && timeline::media_kind(&one.to_string_lossy()) == "image"
    {
        shown.preview = crate::icons::picture_url(one);
    }
    Ok(())
}

fn read(picture: &Image, shown: &mut Shown) -> Result<Vec<u8>, String> {
    let png = picture.to_png().map_err(|_| crate::clipboard::unreadable_image())?;
    let bitmap = image::decode(&png).map_err(|_| crate::clipboard::unreadable_image())?;
    shown.summary = timeline::format_bytes(png.len() as u64);
    if let Ok(small) = image::encode_png(&image::scale_to(&bitmap, PREVIEW)) {
        shown.preview = format!("data:image/png;base64,{}", BASE64.encode(&small));
    }
    Ok(png)
}

/// Sends what was asked about to `device`.
pub fn send(device: DeviceId) {
    let asked = pending().take();
    match asked.and_then(|p| p.payload) {
        Some(Payload::Files(paths)) => transfers::send(device, paths),
        Some(Payload::Png(png)) => {
            nectarlink_core::threads::spawn("chat-paste-keep", move || {
                match keep(&folder(&core_host::host().data_dir), &png) {
                    Ok(path) => transfers::send(device, vec![path]),
                    Err(e) => app::show_message(app::describe(&e.into())),
                }
                sweep(NEW);
            });
        }
        None => {}
    }
}

/// The answer was no.
pub fn forget() {
    *pending() = None;
}

fn folder(data_dir: &Path) -> PathBuf {
    data_dir.join(FOLDER)
}

fn keep(folder: &Path, png: &[u8]) -> io::Result<PathBuf> {
    std::fs::create_dir_all(folder)?;
    let name = crate::platform::mp4::local_timestamp_filename("Picture", "png");
    let path = crate::photos::free_path(folder, &name);
    if let Err(e) = std::fs::write(&path, png) {
        let _ = std::fs::remove_file(&path);
        return Err(e);
    }
    Ok(path)
}

/// Whether the timeline, which the chat shows, or the send queue has the picture at `path`.
/// Yes when that can't be told.
fn in_use(node: &Node, path: &Path) -> bool {
    let Ok(queue) = node.send_queue(None) else { return true };
    if queue.iter().flat_map(|item| &item.files).any(|file| file.path == path) {
        return true;
    }
    let query = TimelineQuery {
        kind: None,
        device: None,
        search: path.file_name().map(|name| name.to_string_lossy().into_owned()),
        offset: 0,
        limit: nectarlink_core::MAX_TIMELINE_PAGE_LIMIT,
    };
    let named = path.to_string_lossy();
    node.timeline_page(&query).map_or(true, |page| {
        page.has_more || page.entries.iter().any(|e| e.target.lines().any(|l| l == named))
    })
}

/// Deletes the pictures sent from here that neither the chat nor the send queue has any more,
/// but none newer than `age`. Reads the disk and the database.
pub fn sweep(age: Duration) {
    if let (Some(node), Some(data_dir)) = (core_host::node(), core_host::try_data_dir()) {
        sweep_in(&folder(data_dir), age, |path| in_use(&node, path));
    }
}

fn sweep_in(folder: &Path, age: Duration, in_use: impl Fn(&Path) -> bool) {
    for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        let made = entry.metadata().and_then(|m| m.modified());
        let old = made.is_ok_and(|at| at.elapsed().unwrap_or_default() >= age);
        if old && !in_use(&entry.path()) {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

/// `path` was taken out of the chat: a picture sent from here goes with its last entry.
pub fn removed(path: &str) {
    let path = PathBuf::from(path);
    let ours = core_host::try_data_dir().is_some_and(|dir| path.parent() == Some(&folder(dir)));
    if ours {
        nectarlink_core::threads::spawn("chat-paste-removed", move || {
            if core_host::node().is_some_and(|node| !in_use(&node, &path)) {
                let _ = std::fs::remove_file(&path);
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn paths(names: &[&str]) -> Vec<PathBuf> {
        names.iter().map(PathBuf::from).collect()
    }

    #[test]
    fn text_wins_over_a_picture_unless_its_blank() {
        assert!(text_wins("A1\tB1", &[]));
        assert!(!text_wins(" \r\n\0", &[]));
        assert!(!text_wins("", &[]));
    }

    #[test]
    fn the_names_of_copied_files_are_no_text() {
        let files = paths(&["/home/bee/a b.pdf", "/home/bee/notes: old.txt"]);
        for text in [
            "",
            "/home/bee/a b.pdf\n/home/bee/notes: old.txt",
            "file:///home/bee/a%20b.pdf\r\nfile:///home/bee/notes:%20old.txt",
            "x-special/nautilus-clipboard\ncopy\nfile:///home/bee/a%20b.pdf\n",
            "a b.pdf\rnotes/ old.txt",
            "a b",
            "\"/home/bee/a b.pdf\"",
        ] {
            assert!(!text_wins(text, &files), "{text:?}");
        }
        assert!(text_wins("See a b.pdf", &files));
        assert!(text_wins("a b.pdf\nand more", &files));
    }

    #[test]
    fn files_are_counted_with_what_folders_hold() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("trip");
        std::fs::create_dir_all(folder.join("day 1")).unwrap();
        std::fs::write(folder.join("day 1").join("a.txt"), [0; 1024]).unwrap();
        std::fs::write(folder.join("b.txt"), [0; 1024]).unwrap();
        let one = dir.path().join("c.txt");
        std::fs::write(&one, [0; 2048]).unwrap();

        let look = |paths: Vec<PathBuf>| {
            let copied = Copied::Files(paths);
            let first = Shown::new(&copied);
            assert!(!first.ready);
            look_at(copied, first)
        };
        let (shown, payload) = look(vec![folder.clone(), one.clone()]);
        assert_eq!((shown.names, shown.more), (vec!["trip".to_owned(), "c.txt".into()], 0));
        assert_eq!(shown.summary, "3 files · 4 KB");
        assert!(shown.ready && matches!(payload, Some(Payload::Files(paths)) if paths.len() == 2));

        let (shown, _) = look(vec![one.clone()]);
        assert_eq!(shown.summary, "2 KB");
        let (shown, _) = look(vec![one; 5]);
        assert_eq!((shown.names.len(), shown.more), (3, 2));
    }

    #[test]
    fn what_cant_be_sent_says_what_send_files_says() {
        let dir = tempfile::tempdir().unwrap();
        let empty = Copied::Files(vec![dir.path().to_owned()]);
        let (shown, payload) = look_at(empty, Shown::default());
        assert!(!shown.ready && payload.is_none());
        assert_eq!(shown.problem, "There's nothing to send in there.");

        let file = dir.path().join("a");
        std::fs::write(&file, b"x").unwrap();
        let many = Copied::Files(vec![file; 5001]);
        let (shown, payload) = look_at(many, Shown::default());
        assert!(!shown.ready && payload.is_none());
        assert_eq!(shown.problem, "That's too many files to send at once.");
    }

    #[test]
    fn a_picture_is_shown_small_and_sent_as_it_is() {
        let bitmap = image::Bitmap { width: 1200, height: 2, bgra: vec![200; 1200 * 2 * 4] };
        let png = image::encode_png(&bitmap).unwrap();
        let (shown, payload) = look_at(Copied::Picture(Image::Png(png.clone())), Shown::default());
        assert!(shown.ready && shown.problem.is_empty());
        let small = BASE64.decode(shown.preview.strip_prefix("data:image/png;base64,").unwrap().as_bytes());
        assert_eq!(image::decode(&small.unwrap()).unwrap().width, PREVIEW);
        assert!(matches!(payload, Some(Payload::Png(sent)) if sent == png));

        let (shown, payload) = look_at(Copied::Picture(Image::Png(b"no".to_vec())), Shown::default());
        assert!(!shown.ready && !shown.problem.is_empty() && payload.is_none());
    }

    #[test]
    fn a_sent_picture_stays_while_its_used() {
        let dir = tempfile::tempdir().unwrap();
        let folder = folder(dir.path());
        let (one, two) = (keep(&folder, b"1").unwrap(), keep(&folder, b"2").unwrap());
        assert_ne!(one, two, "two in one second");
        sweep_in(&folder, NEW, |_| false);
        assert!(one.exists() && two.exists(), "they may be on their way into the queue");
        sweep_in(&folder, Duration::ZERO, |path| path == one);
        assert!(one.exists() && !two.exists());
    }
}
