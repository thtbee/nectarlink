// SPDX-License-Identifier: MPL-2.0

use super::*;

impl ClipboardHistoryStore {
    /// Records an image clip that went between devices. Returns `false` if
    /// history is disabled, the image is too large to keep, or it cannot be
    /// encrypted to disk.
    pub fn record_image(&self, mime: &str, bytes: &[u8], device_name: &str, incoming: bool) -> bool {
        self.record_image_with_id(mime, bytes, device_name, incoming).is_some()
    }

    /// Records an image clip and returns `(clip_id, evicted_ids)` if kept.
    pub fn record_image_with_id(
        &self,
        mime: &str,
        bytes: &[u8],
        device_name: &str,
        incoming: bool,
    ) -> Option<(String, Vec<String>)> {
        self.record_image_from(mime, bytes, (device_name, None), incoming, self.began())
    }

    /// Records an image clip received from `device` and returns
    /// `(clip_id, evicted_ids)` if kept.
    pub fn record_received_image(
        &self,
        mime: &str,
        bytes: &[u8],
        device_name: &str,
        device: DeviceId,
    ) -> Option<(String, Vec<String>)> {
        self.record_image_from(mime, bytes, (device_name, Some(device)), true, self.began())
    }

    pub(crate) fn record_image_from(
        &self,
        mime: &str,
        bytes: &[u8],
        (device_name, device): (&str, Option<DeviceId>),
        incoming: bool,
        began: Began,
    ) -> Option<(String, Vec<String>)> {
        if bytes.is_empty() || bytes.len() > MAX_IMAGE_BYTES {
            return None;
        }
        let hash = fnv1a(bytes);
        let now = began.at;
        // Keep the index and image file together with respect to clear and delete.
        let mut s = self.lock_state();
        if !s.enabled || s.incognito || self.cleared_since(began) {
            return None;
        }
        if let Some(pos) = s.items.iter().position(|i| {
            i.entry.kind == ClipboardItemKind::Image
                && i.image_hash == Some(hash)
                && (i.size == 0 || i.size == bytes.len() as u64)
        }) {
            let existing_id = s.items[pos].entry.id.clone();
            if !self.image_path(&existing_id).is_file() {
                self.write_encrypted_image(&existing_id, bytes).ok()?;
            }
            if s.items[pos].size == 0 {
                s.items[pos].size = bytes.len() as u64;
            }
            let move_to_top = s.move_to_top;
            let pinned = s.items[pos].entry.pinned;
            s.items[pos].entry.device_name =
                merged_device_name(&s.items[pos].entry, device_name, incoming, now);
            if incoming {
                s.items[pos].entry.device_id = device;
            }
            s.items[pos].entry.incoming = incoming;
            if move_to_top && !pinned && s.items[pos].entry.timestamp <= now {
                let seq = alloc_seq(&mut s.next_seq);
                s.items[pos].entry.timestamp = now;
                s.items[pos].seq = seq;
                sort_items(&mut s.items);
            }
            let evicted = self.save_recorded_clip(&mut s);
            return Some((existing_id, evicted));
        }

        let target_id = alloc_id(&mut s.next_id);
        let seq = alloc_seq(&mut s.next_seq);
        self.write_encrypted_image(&target_id, bytes).ok()?;
        s.items.push(StoredEntry {
            entry: ClipboardHistoryEntry {
                id: target_id.clone(),
                kind: ClipboardItemKind::Image,
                text: String::new(),
                mime: Some(mime.to_owned()),
                device_name: device_name.to_owned(),
                device_id: device,
                incoming,
                timestamp: now,
                pinned: false,
            },
            pin_order: None,
            image_hash: Some(hash),
            size: bytes.len() as u64,
            seq,
        });
        sort_items(&mut s.items);
        let evicted = self.save_recorded_clip(&mut s);
        Some((target_id, evicted))
    }

    /// Decrypts and returns `(mime, bytes)` for an image entry.
    pub fn image_bytes(&self, id: &str) -> Option<(String, Vec<u8>)> {
        let mime = {
            let s = self.lock_state();
            let item = s.items.iter().find(|i| i.entry.id == id)?;
            if item.entry.kind != ClipboardItemKind::Image {
                return None;
            }
            item.entry.mime.clone().unwrap_or_else(|| "image/png".to_owned())
        };
        let sealed = fs::read(self.image_path(id)).ok()?;
        let plain = self.protector.unprotect(&sealed).ok()?;
        Some((mime, plain))
    }

    pub(super) fn remove_images(&self, removed: Vec<StoredEntry>) -> Vec<String> {
        removed
            .into_iter()
            .map(|item| {
                if item.entry.kind == ClipboardItemKind::Image {
                    let _ = fs::remove_file(self.image_path(&item.entry.id));
                }
                item.entry.id
            })
            .collect()
    }

    pub(super) fn image_path(&self, id: &str) -> PathBuf {
        let safe: String = id.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '_').collect();
        self.data_dir.join(IMAGES_DIR).join(format!("{safe}.enc"))
    }

    fn write_encrypted_image(&self, id: &str, bytes: &[u8]) -> Result<(), Error> {
        let sealed = self.protector.protect(bytes)?;
        let dir = self.data_dir.join(IMAGES_DIR);
        fs::create_dir_all(&dir)?;
        let path = self.image_path(id);
        let tmp = path.with_extension("enc.tmp");
        fs::write(&tmp, &sealed)?;
        fs::rename(&tmp, &path)?;
        Ok(())
    }

    /// Backfills missing `image_hash` / `size` on legacy image entries so
    /// re-copied images match them instead of creating duplicates (#1293).
    pub(super) fn backfill_image_hashes_locked(&self, s: &mut StoredState) -> bool {
        let mut changed = false;
        for item in &mut s.items {
            if item.entry.kind == ClipboardItemKind::Image
                && item.image_hash.is_none()
                && let Ok(sealed) = fs::read(self.image_path(&item.entry.id))
                && let Ok(plain) = self.protector.unprotect(&sealed)
            {
                item.image_hash = Some(fnv1a(&plain));
                if item.size == 0 {
                    item.size = plain.len() as u64;
                }
                changed = true;
            }
        }
        changed
    }
}
