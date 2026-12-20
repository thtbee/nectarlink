// SPDX-License-Identifier: MPL-2.0
//! The backup written out as one JSON file the user keeps (docs/protocol/backup.md §4):
//!
//! ```json
//! { "format": "nectarlink.backup", "version": 1, "phone": "Pixel 8", "exported": 1734000000000,
//!   "sms":   [ { "cols": { "address": "...", "body": "...", "date": "...", ... } } ],
//!   "mms":   [ { "cols": { ... }, "addrs": [ { ... } ], "parts": [ { "cols": { ... }, "data": "<base64>" } ] } ],
//!   "calls": [ { "cols": { "number": "...", "date": "...", "duration": "...", ... } } ] }
//! ```
//!
//! Each row keeps every column Android had for it, as text. The file isn't
//! encrypted: it is for the user to keep where they choose.

use std::{
    io::{BufWriter, Write},
    path::{Path, PathBuf},
};

use data_encoding::BASE64;
use serde::Serialize;

use super::{BackupColumns, BackupSet, Counts, Vault, VaultError};

pub const EXPORT_FORMAT: &str = "nectarlink.backup";
pub const EXPORT_VERSION: u32 = 1;

#[derive(Serialize)]
struct ExportItem {
    cols: BackupColumns,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    addrs: Vec<BackupColumns>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    parts: Vec<ExportPart>,
}

#[derive(Serialize)]
struct ExportPart {
    cols: BackupColumns,
    /// The part's bytes, in base64, when the backup has them.
    #[serde(skip_serializing_if = "Option::is_none")]
    data: Option<String>,
}

/// Writes all of `vault` to `path` (replacing a file there) as one JSON file,
/// named for `phone` inside and dated `exported_ms`. What it wrote, by set.
/// The file appears only once it's whole.
pub fn export(vault: &Vault, phone: &str, exported_ms: i64, path: &Path) -> Result<Counts, VaultError> {
    let temp = export_part_path(path);
    let written = write_to(vault, phone, exported_ms, &temp);
    match written {
        Ok(counts) => {
            std::fs::rename(&temp, path).inspect_err(|_| {
                let _ = std::fs::remove_file(&temp);
            })?;
            Ok(counts)
        }
        Err(e) => {
            let _ = std::fs::remove_file(&temp);
            Err(e)
        }
    }
}

/// Where [`export`] writes `path` until it's whole: `path` with `.part` added.
/// Removed when the export fails; one left by a crash is the caller's to sweep.
pub fn export_part_path(path: &Path) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(".part");
    PathBuf::from(name)
}

fn create_export_file(path: &Path) -> std::io::Result<std::fs::File> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
        // Never write through a link left at the `.part` name to some other file.
        let file = std::fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o600)
            .custom_flags(libc::O_NOFOLLOW)
            .open(path)?;
        file.set_permissions(std::fs::Permissions::from_mode(0o600))?;
        Ok(file)
    }
    #[cfg(not(unix))]
    {
        std::fs::File::create(path)
    }
}

fn write_to(vault: &Vault, phone: &str, exported_ms: i64, path: &Path) -> Result<Counts, VaultError> {
    let mut out = BufWriter::new(create_export_file(path)?);
    write!(
        out,
        "{{\"format\":{},\"version\":{EXPORT_VERSION},\"phone\":{},\"exported\":{exported_ms}",
        json_string(EXPORT_FORMAT)?,
        json_string(phone)?,
    )?;
    let mut counts = Counts::default();
    for set in BackupSet::ALL {
        write!(out, ",\"{}\":[", set.as_str())?;
        let mut first = true;
        vault.for_each(set, |id, item| {
            let mut parts = Vec::with_capacity(item.parts.len());
            for (index, part) in item.parts.into_iter().enumerate() {
                let data =
                    if part.data { vault.part(id, index)?.map(|bytes| BASE64.encode(&bytes)) } else { None };
                parts.push(ExportPart { cols: part.cols, data });
            }
            let entry = ExportItem { cols: item.cols, addrs: item.addrs, parts };
            if !first {
                out.write_all(b",")?;
            }
            first = false;
            serde_json::to_writer(&mut out, &entry).map_err(std::io::Error::other)?;
            counts.add(set, 1);
            Ok(())
        })?;
        out.write_all(b"]")?;
    }
    out.write_all(b"}\n")?;
    out.into_inner().map_err(|e| e.into_error())?.sync_all()?;
    Ok(counts)
}

/// A string as a JSON string, quotes and escapes included.
fn json_string(text: &str) -> std::io::Result<String> {
    serde_json::to_string(text).map_err(std::io::Error::other)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        backup::{BackupPartRow, BackupRow, StoredItem},
        identity::PlainKeyProtector,
    };

    fn cols(pairs: &[(&str, &str)]) -> BackupColumns {
        pairs.iter().map(|(k, v)| ((*k).to_owned(), (*v).to_owned())).collect()
    }

    #[test]
    fn the_export_holds_every_row_and_attachment_as_plain_json() {
        let mut vault = Vault::in_memory(&PlainKeyProtector).unwrap();
        let add = |vault: &mut Vault, set, row: BackupRow, parts: &[(usize, Vec<u8>)]| {
            let item = StoredItem::from_row(set, &row);
            let id = vault.identity(set, &item);
            vault.add(set, &id, &item, parts).unwrap();
        };
        for (i, body) in ["first \"quoted\"", "second"].iter().enumerate() {
            let row = BackupRow {
                id: i as i64 + 1,
                cols: cols(&[("address", "+15550100"), ("body", body), ("date", &i.to_string())]),
                addrs: Vec::new(),
                parts: Vec::new(),
            };
            add(&mut vault, BackupSet::Sms, row, &[]);
        }
        let picture = BackupRow {
            id: 9,
            cols: cols(&[("date", "1700000000"), ("msg_box", "1")]),
            addrs: vec![cols(&[("address", "+15550100"), ("type", "137")])],
            parts: vec![
                BackupPartRow { id: 1, cols: cols(&[("ct", "text/plain"), ("text", "look")]) },
                BackupPartRow { id: 2, cols: cols(&[("ct", "image/png"), ("_data", "/x/PART_2")]) },
            ],
        };
        add(&mut vault, BackupSet::Mms, picture, &[(1, vec![0x89, b'P', b'N', b'G'])]);

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("Pixel – backup.json");
        let counts = export(&vault, "Pixel \"8\"", 1_734_000_000_000, &path).unwrap();
        assert_eq!(counts, Counts { sms: 2, mms: 1, calls: 0 });
        assert!(!dir.path().join("Pixel – backup.json.part").exists());

        let file: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(file["format"], EXPORT_FORMAT);
        assert_eq!(file["version"], EXPORT_VERSION);
        assert_eq!(file["phone"], "Pixel \"8\"");
        assert_eq!(file["exported"], 1_734_000_000_000i64);
        assert_eq!(file["sms"].as_array().unwrap().len(), 2);
        assert_eq!(file["sms"][0]["cols"]["body"], "first \"quoted\"");
        assert!(file["sms"][0].get("parts").is_none());
        assert_eq!(file["calls"], serde_json::json!([]));
        let mms = &file["mms"][0];
        assert_eq!(mms["addrs"][0]["type"], "137");
        assert_eq!(mms["parts"][0]["cols"]["text"], "look");
        assert!(mms["parts"][0].get("data").is_none());
        let png = BASE64.decode(mms["parts"][1]["data"].as_str().unwrap().as_bytes()).unwrap();
        assert_eq!(png, vec![0x89, b'P', b'N', b'G']);
    }

    #[test]
    fn a_failed_export_leaves_nothing_behind() {
        let vault = Vault::in_memory(&PlainKeyProtector).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("missing folder").join("backup.json");
        assert!(export(&vault, "Pixel", 1, &path).is_err());
        assert!(!path.exists());
    }

    #[cfg(unix)]
    #[test]
    fn exported_file_uses_owner_only_permissions() {
        use std::os::unix::fs::PermissionsExt;

        let vault = Vault::in_memory(&PlainKeyProtector).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("backup.json");
        let leftover = export_part_path(&path);
        std::fs::write(&leftover, "old").unwrap();
        std::fs::set_permissions(&leftover, std::fs::Permissions::from_mode(0o644)).unwrap();
        export(&vault, "Pixel", 1_734_000_000_000, &path).unwrap();
        let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
    }

    #[cfg(unix)]
    #[test]
    fn a_link_at_the_part_name_is_never_written_through() {
        let vault = Vault::in_memory(&PlainKeyProtector).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let other = dir.path().join("other.txt");
        std::fs::write(&other, "keep me").unwrap();
        let path = dir.path().join("backup.json");
        std::os::unix::fs::symlink(&other, export_part_path(&path)).unwrap();
        assert!(export(&vault, "Pixel", 1, &path).is_err());
        assert_eq!(std::fs::read_to_string(&other).unwrap(), "keep me");
        assert!(!path.exists());
    }
}
