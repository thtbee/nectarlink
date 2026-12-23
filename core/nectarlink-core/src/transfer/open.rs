// SPDX-License-Identifier: MPL-2.0

use super::*;

/// A file of a transfer that's read from what another app opened, or `None` for one
/// that has a path or an address of its own.
pub(crate) type OpenSource = Option<Arc<std::fs::File>>;

/// Most open files a transfer is sent from; with more, they're copied first. Android
/// gives an app a thousand on older phones, for everything it does.
pub(super) const MAX_OPEN_SOURCES: usize = 100;

/// Files another app opened for this one (an Android share with an address that's only
/// good for now), kept open while they're sent: by transfer, each at its index there.
#[derive(Default)]
pub(crate) struct OpenSources(std::sync::Mutex<HashMap<String, Held>>);

struct Held {
    files: Vec<OpenSource>,
    /// Whether the transfer is being worked on, by a task that copies them itself
    /// when it has to wait. Gone with the files.
    sending: tokio::sync::watch::Sender<bool>,
    /// Held while they're copied: one copy at a time.
    copying: Arc<tokio::sync::Mutex<()>>,
}

/// Says that a transfer is being worked on, until it's dropped.
pub(super) struct Sending<'a>(&'a OpenSources, &'a str);

impl Drop for Sending<'_> {
    fn drop(&mut self) {
        self.0.set_sending(self.1, false);
    }
}

impl OpenSources {
    fn map(&self) -> std::sync::MutexGuard<'_, HashMap<String, Held>> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Keeps the files of transfer `id` open, if it has any.
    pub(crate) fn keep(&self, id: &str, files: Vec<OpenSource>) {
        if files.iter().any(Option::is_some) {
            let held =
                Held { files, sending: tokio::sync::watch::Sender::new(false), copying: Arc::default() };
            self.map().insert(id.to_owned(), held);
        }
    }

    pub(crate) fn has(&self, id: &str) -> bool {
        self.map().contains_key(id)
    }

    /// The open files of transfer `id`; empty when it has none (any more).
    pub(super) fn of(&self, id: &str) -> Vec<OpenSource> {
        self.map().get(id).map(|held| held.files.clone()).unwrap_or_default()
    }

    pub(super) fn sending<'a>(&'a self, id: &'a str) -> Sending<'a> {
        self.set_sending(id, true);
        Sending(self, id)
    }

    fn set_sending(&self, id: &str, sending: bool) {
        if let Some(held) = self.map().get(id) {
            held.sending.send_replace(sending);
        }
    }

    /// Whether transfer `id` is being worked on, as that changes.
    pub(crate) fn watch(&self, id: &str) -> Option<tokio::sync::watch::Receiver<bool>> {
        self.map().get(id).map(|held| held.sending.subscribe())
    }

    pub(super) fn copying(&self, id: &str) -> Option<Arc<tokio::sync::Mutex<()>>> {
        self.map().get(id).map(|held| held.copying.clone())
    }

    pub(super) fn close(&self, id: &str) {
        self.map().remove(id);
    }
}

/// Whether `file` can be read from any place in it, more than once, and says how long it
/// is: not a pipe.
pub(super) fn can_read_again(file: &std::fs::File) -> bool {
    use std::io::{Seek, SeekFrom};
    let Ok(meta) = file.metadata() else { return false };
    let mut file = file;
    meta.is_file() && file.seek(SeekFrom::End(0)).is_ok_and(|end| end == meta.len())
}

/// Copies each open file to where its spec says its copy goes, with the time the spec
/// has. Fails when there's no room, when one isn't what was queued any more, and when
/// told to stop; then no copy is left.
pub(super) fn copy_open(
    open: &[OpenSource],
    specs: &[crate::QueuedFileSpec],
    stop: &CancellationToken,
) -> std::io::Result<()> {
    let to_copy: u64 = open.iter().zip(specs).filter(|(f, _)| f.is_some()).map(|(_, s)| s.size).sum();
    let mut made: Vec<PathBuf> = Vec::new();
    let result = (|| {
        let mut buf = vec![0u8; HASH_READ];
        for (file, spec) in open.iter().zip(specs) {
            let Some(file) = file else { continue };
            if let Some(dir) = spec.path.parent() {
                std::fs::create_dir_all(dir)?;
                if made.is_empty() && !has_space_for_incoming(free_space(dir), None, true, to_copy) {
                    return Err(std::io::ErrorKind::StorageFull.into());
                }
            }
            // Under its own name only once it's whole: the app may end halfway.
            let unfinished = spec.path.with_added_extension("part");
            made.push(unfinished.clone());
            copy_one(file, spec, &unfinished, &mut buf, stop)?;
            made.push(spec.path.clone());
            std::fs::rename(&unfinished, &spec.path)?;
        }
        Ok(())
    })();
    if result.is_err() {
        for path in made {
            let _ = std::fs::remove_file(path);
        }
    }
    result
}

fn copy_one(
    file: &std::fs::File,
    spec: &crate::QueuedFileSpec,
    to: &Path,
    buf: &mut [u8],
    stop: &CancellationToken,
) -> std::io::Result<()> {
    use std::io::Write;
    let mut copy = std::fs::File::create(to)?;
    let mut hasher = blake3::Hasher::new();
    let mut at = 0;
    while at < spec.size {
        if stop.is_cancelled() {
            return Err(std::io::ErrorKind::Interrupted.into());
        }
        let room = buf.len().min(usize::try_from(spec.size - at).unwrap_or(usize::MAX));
        let piece = &mut buf[..room];
        read_exact_at(file, piece, at)?;
        hasher.update(piece);
        copy.write_all(piece)?;
        at += room as u64;
    }
    if spec.blake3.as_ref().is_some_and(|known| *known != hasher.finalize().to_hex().to_string()) {
        return Err(std::io::Error::new(std::io::ErrorKind::InvalidData, "the file changed"));
    }
    let time = std::time::UNIX_EPOCH + Duration::from_millis(u64::try_from(spec.mtime_ms).unwrap_or(0));
    copy.set_modified(time)
}
