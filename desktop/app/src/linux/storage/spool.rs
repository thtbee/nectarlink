// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;

static STAGE_COUNTER: AtomicU64 = AtomicU64::new(1);

/// A file being written through the mount, kept on disk until it's uploaded:
/// a phone holds videos larger than this PC's memory.
#[derive(Debug)]
pub(super) struct Spool {
    file: fs::File,
    pub(super) path: PathBuf,
    pub(super) len: u64,
}

impl Spool {
    pub(super) fn create(dir: &Path) -> std::io::Result<Self> {
        fs::create_dir_all(dir)?;
        let seq = STAGE_COUNTER.fetch_add(1, Ordering::Relaxed);
        let path = dir.join(format!("upload-{}-{seq}.tmp", std::process::id()));
        let file = fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create_new(true)
            .mode(0o600)
            .custom_flags(libc::O_NOFOLLOW)
            .open(&path)?;
        Ok(Self { file, path, len: 0 })
    }

    pub(super) fn write_at(&mut self, offset: u64, bytes: &[u8]) -> std::io::Result<()> {
        self.file.write_all_at(bytes, offset)?;
        self.len = self.len.max(offset.saturating_add(bytes.len() as u64));
        Ok(())
    }

    /// Up to `want` bytes at `offset`; fewer at the end of the file.
    pub(super) fn read_at(&self, offset: u64, want: usize) -> std::io::Result<Vec<u8>> {
        let want = (want as u64).min(self.len.saturating_sub(offset)) as usize;
        let mut out = vec![0; want];
        self.file.read_exact_at(&mut out, offset)?;
        Ok(out)
    }

    pub(super) fn set_len(&mut self, len: u64) -> std::io::Result<()> {
        self.file.set_len(len)?;
        self.len = len;
        Ok(())
    }
}

impl Drop for Spool {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

pub(super) fn new_spool() -> Result<Spool, i32> {
    Spool::create(&core_host::host().data_dir.join("fuse-stage")).map_err(|e| io_errno(&e))
}

pub(super) fn upload_file(device: DeviceId, rel_path: &str, source: &Path) -> Result<(), i32> {
    let Some(node) = core_host::node() else {
        return Err(-libc::ENOTCONN);
    };
    let rel_owned = rel_path.to_owned();
    let source = source.to_owned();
    let res = core_host::host()
        .runtime
        .block_on(async move { node.storage_write(device, &rel_owned, &source).await });
    res.map(|_| ()).map_err(|e| storage_errno(&e))
}

/// The phone's copy of a file, on disk. A failed read is an error rather than an
/// empty file, which an upload would then save over the real one.
fn download_to_spool(device: DeviceId, rel_path: &str) -> Result<Spool, i32> {
    let Some(node) = core_host::node() else {
        return Err(-libc::ENOTCONN);
    };
    let mut spool = new_spool()?;
    let rel_owned = rel_path.to_owned();
    core_host::host().runtime.block_on(async {
        let (meta, mut recv) =
            node.storage_read_stream(device, &rel_owned, 0, None).await.map_err(|e| storage_errno(&e))?;
        loop {
            match recv.read_chunk(STREAM_READ_CHUNK_BYTES).await {
                Ok(Some(chunk)) if chunk.is_empty() => {}
                Ok(Some(chunk)) => spool.write_at(spool.len, &chunk).map_err(|e| io_errno(&e))?,
                Ok(None) => return all_arrived(spool.len, meta.length),
                Err(_) => return Err(-libc::EIO),
            }
        }
    })?;
    Ok(spool)
}

/// Gives an open file its spool, starting from the phone's copy, before the first
/// change that keeps what's already there.
pub(super) fn load_for_writing(state_arc: &Arc<Mutex<FuseState>>, fh: u64) -> Result<(), i32> {
    let (device, rel_path) = {
        let state = lock(state_arc);
        let Some(h) = state.handles.get(&fh) else {
            return Err(-libc::EBADF);
        };
        if h.spool.is_some() {
            return Ok(());
        }
        (state.device, h.rel_path.clone())
    };
    // Never trust the cached size here: the phone can fill an empty file after
    // the listing was taken. Starting empty then would save over those bytes.
    let spool = download_to_spool(device, &rel_path)?;
    let mut state = lock(state_arc);
    let Some(h) = state.handles.get_mut(&fh) else {
        return Err(-libc::EBADF);
    };
    h.spool = Some(spool);
    Ok(())
}

/// Resizes `ino`'s open handles or, with none open, the phone's file itself.
pub(super) fn truncate_file(
    state_arc: &Arc<Mutex<FuseState>>,
    ino: u64,
    rel_path: &str,
    size: u64,
) -> Result<(), i32> {
    let (device, handles) = {
        let state = lock(state_arc);
        let handles: Vec<u64> =
            state.handles.iter().filter(|(_, h)| h.nodeid == ino).map(|(fh, _)| *fh).collect();
        (state.device, handles)
    };
    if handles.is_empty() {
        let mut spool = if size == 0 { new_spool()? } else { download_to_spool(device, rel_path)? };
        spool.set_len(size).map_err(|e| io_errno(&e))?;
        upload_file(device, rel_path, &spool.path)?;
        let (parent_rel, _) = parent_and_name(rel_path);
        lock(state_arc).invalidate_dir(parent_rel);
        return Ok(());
    }
    for fh in handles {
        if size == 0 {
            let spool = new_spool()?;
            if let Some(h) = lock(state_arc).handles.get_mut(&fh) {
                h.spool = Some(spool);
            }
        } else {
            load_for_writing(state_arc, fh)?;
        }
        if let Some(h) = lock(state_arc).handles.get_mut(&fh)
            && let Some(spool) = h.spool.as_mut()
        {
            spool.set_len(size).map_err(|e| io_errno(&e))?;
            h.dirty = true;
        }
    }
    Ok(())
}
