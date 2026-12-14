// SPDX-License-Identifier: MPL-2.0
//! A shared folder as one ZIP file, made as it's sent (#1351).
//!
//! A phone's browser takes one file far better than a hundred: one tap, one
//! download, and the phone's Files app opens the ZIP. The files are stored,
//! not compressed (photos and videos don't shrink, and the ZIP's length is
//! known before its first byte, so the browser shows how far along it is).
//! Each file's CRC-32 is worked out as it goes and written after it, in a
//! data descriptor; ZIP64 records are added only where a size or an offset
//! needs them.
//!
//! Symbolic links and junctions aren't followed, so nothing outside the
//! folder goes, and a file that can't be opened is left out.

use std::{
    io,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

use tokio::io::{AsyncWrite, AsyncWriteExt};

use super::{STALL_TIMEOUT, copy_inspected};

/// Files and folders one folder may hold to be offered; past this it would
/// take long to walk and longer to unpack on a phone.
pub(super) const MAX_ENTRIES: usize = 100_000;
const U32_MAX: u64 = 0xFFFF_FFFF;
const U16_MAX: u64 = 0xFFFF;
const FLAG_DESCRIPTOR: u16 = 1 << 3;
const FLAG_UTF8: u16 = 1 << 11;
/// MS-DOS's directory attribute, in the external attributes.
const DOS_DIRECTORY: u32 = 0x10;
const VERSION: u16 = 20;
const VERSION_ZIP64: u16 = 45;
/// What an OS leaves in folders for itself.
const SKIPPED: [&str; 3] = ["desktop.ini", "Thumbs.db", ".DS_Store"];

/// Why a folder can't be sent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum PlanError {
    /// It's gone, or can't be read.
    Gone,
    /// It holds more than [`MAX_ENTRIES`].
    TooMany,
}

/// One file or folder in the ZIP.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Entry {
    /// Its path inside the ZIP, `/` between parts; a folder's ends with `/`.
    pub name: String,
    /// The file on disk; `None` for a folder.
    pub path: Option<PathBuf>,
    pub size: u64,
    /// MS-DOS time and date.
    pub time: u16,
    pub date: u16,
}

impl Entry {
    fn is_file(&self) -> bool {
        self.path.is_some()
    }

    /// Its size doesn't fit in 32 bits.
    fn big(&self) -> bool {
        self.size >= U32_MAX
    }
}

/// A folder's ZIP, laid out before it's sent.
#[derive(Debug)]
pub(super) struct Plan {
    pub entries: Vec<Entry>,
    /// Where each entry's local header starts.
    offsets: Vec<u64>,
    cd_offset: u64,
    cd_size: u64,
    /// The whole ZIP's length in bytes.
    pub len: u64,
}

impl Plan {
    pub(super) fn new(entries: Vec<Entry>) -> Self {
        let mut offsets = Vec::with_capacity(entries.len());
        let mut at = 0u64;
        for entry in &entries {
            offsets.push(at);
            at += local_len(entry) + entry.size + descriptor_len(entry);
        }
        let cd_offset = at;
        let cd_size = entries.iter().zip(&offsets).map(|(e, o)| central_len(e, *o)).sum::<u64>();
        let len = cd_offset + cd_size + end_len(entries.len() as u64, cd_offset, cd_size);
        Self { entries, offsets, cd_offset, cd_size, len }
    }

    /// The files in it, and their bytes together.
    pub(super) fn totals(&self) -> (u64, u64) {
        self.entries.iter().filter(|e| e.is_file()).fold((0, 0), |(n, bytes), e| (n + 1, bytes + e.size))
    }
}

/// Walks `folder` for a ZIP whose entries sit under `top/`. With `check`,
/// each file is opened once, and one that can't be is left out. Blocking.
pub(super) fn plan(folder: &Path, top: &str, check: bool) -> Result<Plan, PlanError> {
    let meta = std::fs::metadata(folder).map_err(|_| PlanError::Gone)?;
    if !meta.is_dir() {
        return Err(PlanError::Gone);
    }
    let top = entry_name(top);
    let top = if top.is_empty() { "folder".to_owned() } else { top };
    let (time, date) = dos_time(meta.modified().ok());
    let mut entries = vec![Entry { name: format!("{top}/"), path: None, size: 0, time, date }];
    let mut pending = vec![(folder.to_path_buf(), format!("{top}/"))];
    let mut first = true;
    while let Some((dir, prefix)) = pending.pop() {
        let listed = match std::fs::read_dir(&dir) {
            Ok(listed) => listed,
            // The folder itself must be readable; one inside it that isn't is left out.
            Err(_) if first => return Err(PlanError::Gone),
            Err(_) => continue,
        };
        first = false;
        let mut children: Vec<std::fs::DirEntry> = listed.flatten().collect();
        children.sort_by_key(std::fs::DirEntry::file_name);
        for child in children {
            let Ok(kind) = child.file_type() else { continue };
            if kind.is_symlink() {
                continue;
            }
            let name = entry_name(&child.file_name().to_string_lossy());
            if name.is_empty() || SKIPPED.iter().any(|s| s.eq_ignore_ascii_case(&name)) {
                continue;
            }
            let Ok(meta) = child.metadata() else { continue };
            let (time, date) = dos_time(meta.modified().ok());
            let inside = format!("{prefix}{name}");
            if kind.is_dir() {
                entries.push(Entry { name: format!("{inside}/"), path: None, size: 0, time, date });
                pending.push((child.path(), format!("{inside}/")));
            } else if kind.is_file() {
                if check && std::fs::File::open(child.path()).is_err() {
                    continue;
                }
                entries.push(Entry { name: inside, path: Some(child.path()), size: meta.len(), time, date });
            }
            if entries.len() > MAX_ENTRIES {
                return Err(PlanError::TooMany);
            }
        }
    }
    Ok(Plan::new(entries))
}

/// A name as an entry takes it: one part, with no `/` or `\` (a `\` is a
/// folder break to Windows' unzip) and no control characters.
fn entry_name(name: &str) -> String {
    name.chars().map(|c| if c == '/' || c == '\\' || c.is_control() { '_' } else { c }).collect()
}

/// Sends the ZIP `plan` lays out, reporting the bytes sent so far.
pub(super) async fn send<W: AsyncWrite + Unpin>(
    plan: &Plan,
    out: &mut W,
    mut on_progress: impl FnMut(u64),
) -> io::Result<()> {
    let mut done = 0u64;
    let mut crcs = Vec::with_capacity(plan.entries.len());
    for entry in &plan.entries {
        let header = local_header(entry);
        write_timed(out, &header).await?;
        done += header.len() as u64;
        let Some(path) = &entry.path else {
            crcs.push(0);
            on_progress(done);
            continue;
        };
        let mut file = tokio::fs::File::open(path).await?;
        let mut crc = Crc32::start();
        let base = done;
        copy_inspected(&mut file, out, entry.size, |chunk| crc.update(chunk), |n| on_progress(base + n))
            .await?;
        done += entry.size;
        let crc = crc.finish();
        let descriptor = descriptor(entry, crc);
        write_timed(out, &descriptor).await?;
        done += descriptor.len() as u64;
        crcs.push(crc);
    }
    let mut tail = central_directory(plan, &crcs);
    tail.extend_from_slice(&end_records(plan));
    write_timed(out, &tail).await?;
    on_progress(done + tail.len() as u64);
    tokio::time::timeout(STALL_TIMEOUT, out.flush())
        .await
        .map_err(|_| io::Error::from(io::ErrorKind::TimedOut))?
}

async fn write_timed<W: AsyncWrite + Unpin>(out: &mut W, bytes: &[u8]) -> io::Result<()> {
    tokio::time::timeout(STALL_TIMEOUT, out.write_all(bytes))
        .await
        .map_err(|_| io::Error::from(io::ErrorKind::TimedOut))?
}

// ---- Layout ----

fn local_len(entry: &Entry) -> u64 {
    30 + entry.name.len() as u64
}

fn descriptor_len(entry: &Entry) -> u64 {
    match (entry.is_file(), entry.big()) {
        (false, _) => 0,
        (true, false) => 16,
        (true, true) => 24,
    }
}

/// The ZIP64 extra field's data length in a central header: the sizes when
/// they don't fit, then the offset when it doesn't.
fn zip64_extra_len(entry: &Entry, offset: u64) -> u64 {
    let fields = if entry.big() { 2 } else { 0 } + u64::from(offset >= U32_MAX);
    fields * 8
}

fn central_len(entry: &Entry, offset: u64) -> u64 {
    let extra = zip64_extra_len(entry, offset);
    46 + entry.name.len() as u64 + if extra > 0 { 4 + extra } else { 0 }
}

/// The end records need ZIP64 when a count or a place doesn't fit.
fn end_needs_zip64(count: u64, cd_offset: u64, cd_size: u64) -> bool {
    count >= U16_MAX || cd_offset >= U32_MAX || cd_size >= U32_MAX
}

fn end_len(count: u64, cd_offset: u64, cd_size: u64) -> u64 {
    22 + if end_needs_zip64(count, cd_offset, cd_size) { 56 + 20 } else { 0 }
}

fn flags(entry: &Entry) -> u16 {
    if entry.is_file() { FLAG_UTF8 | FLAG_DESCRIPTOR } else { FLAG_UTF8 }
}

fn needed(entry: &Entry, offset: u64) -> u16 {
    if entry.big() || offset >= U32_MAX { VERSION_ZIP64 } else { VERSION }
}

fn u16_of(n: u64) -> u16 {
    u16::try_from(n).unwrap_or(u16::MAX)
}

fn u32_of(n: u64) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}

/// A local header: the CRC and sizes come after the file, in its descriptor.
fn local_header(entry: &Entry) -> Vec<u8> {
    let mut b = Vec::with_capacity(local_len(entry) as usize);
    b.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
    b.extend_from_slice(&needed(entry, 0).to_le_bytes());
    b.extend_from_slice(&flags(entry).to_le_bytes());
    b.extend_from_slice(&0u16.to_le_bytes()); // stored
    b.extend_from_slice(&entry.time.to_le_bytes());
    b.extend_from_slice(&entry.date.to_le_bytes());
    b.extend_from_slice(&[0; 12]); // CRC, compressed and uncompressed size
    b.extend_from_slice(&u16_of(entry.name.len() as u64).to_le_bytes());
    b.extend_from_slice(&0u16.to_le_bytes());
    b.extend_from_slice(entry.name.as_bytes());
    b
}

fn descriptor(entry: &Entry, crc: u32) -> Vec<u8> {
    let mut b = Vec::with_capacity(24);
    b.extend_from_slice(&0x0807_4b50u32.to_le_bytes());
    b.extend_from_slice(&crc.to_le_bytes());
    if entry.big() {
        b.extend_from_slice(&entry.size.to_le_bytes());
        b.extend_from_slice(&entry.size.to_le_bytes());
    } else {
        b.extend_from_slice(&u32_of(entry.size).to_le_bytes());
        b.extend_from_slice(&u32_of(entry.size).to_le_bytes());
    }
    b
}

fn central_directory(plan: &Plan, crcs: &[u32]) -> Vec<u8> {
    let mut b = Vec::with_capacity(usize::try_from(plan.cd_size).unwrap_or(0));
    for ((entry, offset), crc) in plan.entries.iter().zip(&plan.offsets).zip(crcs) {
        let offset = *offset;
        let version = needed(entry, offset);
        let size = if entry.big() { u32::MAX } else { u32_of(entry.size) };
        let extra = zip64_extra_len(entry, offset);
        b.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
        b.extend_from_slice(&version.to_le_bytes()); // made by MS-DOS, at this version
        b.extend_from_slice(&version.to_le_bytes());
        b.extend_from_slice(&flags(entry).to_le_bytes());
        b.extend_from_slice(&0u16.to_le_bytes());
        b.extend_from_slice(&entry.time.to_le_bytes());
        b.extend_from_slice(&entry.date.to_le_bytes());
        b.extend_from_slice(&crc.to_le_bytes());
        b.extend_from_slice(&size.to_le_bytes());
        b.extend_from_slice(&size.to_le_bytes());
        b.extend_from_slice(&u16_of(entry.name.len() as u64).to_le_bytes());
        b.extend_from_slice(&u16_of(if extra > 0 { 4 + extra } else { 0 }).to_le_bytes());
        b.extend_from_slice(&0u16.to_le_bytes()); // comment
        b.extend_from_slice(&0u16.to_le_bytes()); // disk
        b.extend_from_slice(&0u16.to_le_bytes()); // internal attributes
        b.extend_from_slice(&(if entry.is_file() { 0 } else { DOS_DIRECTORY }).to_le_bytes());
        b.extend_from_slice(&(if offset >= U32_MAX { u32::MAX } else { u32_of(offset) }).to_le_bytes());
        b.extend_from_slice(entry.name.as_bytes());
        if extra > 0 {
            b.extend_from_slice(&1u16.to_le_bytes());
            b.extend_from_slice(&u16_of(extra).to_le_bytes());
            if entry.big() {
                b.extend_from_slice(&entry.size.to_le_bytes());
                b.extend_from_slice(&entry.size.to_le_bytes());
            }
            if offset >= U32_MAX {
                b.extend_from_slice(&offset.to_le_bytes());
            }
        }
    }
    b
}

fn end_records(plan: &Plan) -> Vec<u8> {
    let count = plan.entries.len() as u64;
    let mut b = Vec::with_capacity(98);
    if end_needs_zip64(count, plan.cd_offset, plan.cd_size) {
        b.extend_from_slice(&0x0606_4b50u32.to_le_bytes());
        b.extend_from_slice(&44u64.to_le_bytes());
        b.extend_from_slice(&VERSION_ZIP64.to_le_bytes());
        b.extend_from_slice(&VERSION_ZIP64.to_le_bytes());
        b.extend_from_slice(&0u32.to_le_bytes());
        b.extend_from_slice(&0u32.to_le_bytes());
        b.extend_from_slice(&count.to_le_bytes());
        b.extend_from_slice(&count.to_le_bytes());
        b.extend_from_slice(&plan.cd_size.to_le_bytes());
        b.extend_from_slice(&plan.cd_offset.to_le_bytes());
        b.extend_from_slice(&0x0706_4b50u32.to_le_bytes());
        b.extend_from_slice(&0u32.to_le_bytes());
        b.extend_from_slice(&(plan.cd_offset + plan.cd_size).to_le_bytes());
        b.extend_from_slice(&1u32.to_le_bytes());
    }
    b.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
    b.extend_from_slice(&0u16.to_le_bytes());
    b.extend_from_slice(&0u16.to_le_bytes());
    b.extend_from_slice(&u16_of(count).to_le_bytes());
    b.extend_from_slice(&u16_of(count).to_le_bytes());
    b.extend_from_slice(&u32_of(plan.cd_size).to_le_bytes());
    b.extend_from_slice(&u32_of(plan.cd_offset).to_le_bytes());
    b.extend_from_slice(&0u16.to_le_bytes());
    b
}

// ---- Times and checksums ----

/// MS-DOS time and date (two-second steps, 1980 to 2107) for `at`, in UTC;
/// earlier than 1980 or unknown reads as its first day.
fn dos_time(at: Option<SystemTime>) -> (u16, u16) {
    const FIRST: (u16, u16) = (0, (1 << 5) | 1);
    let Some(secs) = at.and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map(|d| d.as_secs()) else {
        return FIRST;
    };
    let days = i64::try_from(secs / 86_400).unwrap_or(i64::MAX / 2);
    let rem = secs % 86_400;
    let (year, month, day) = civil_from_days(days);
    if year < 1980 {
        return FIRST;
    }
    if year > 2107 {
        return ((23 << 11) | (59 << 5) | 29, (127 << 9) | (12 << 5) | 31);
    }
    let (hour, minute, second) = (rem / 3600, rem % 3600 / 60, rem % 60);
    let time = (hour << 11) | (minute << 5) | (second / 2);
    let date = ((year as u64 - 1980) << 9) | (u64::from(month) << 5) | u64::from(day);
    (u16_of(time), u16_of(date))
}

/// The calendar date `days` after 1970-01-01 (Howard Hinnant's algorithm).
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = u32::try_from(doy - (153 * mp + 2) / 5 + 1).unwrap_or(1);
    let month = u32::try_from(if mp < 10 { mp + 3 } else { mp - 9 }).unwrap_or(1);
    let year = yoe + era * 400 + i64::from(month <= 2);
    (year, month, day)
}

const CRC_TABLE: [u32; 256] = {
    let mut table = [0u32; 256];
    let mut i = 0;
    while i < 256 {
        let mut c = i as u32;
        let mut k = 0;
        while k < 8 {
            c = if c & 1 != 0 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 };
            k += 1;
        }
        table[i] = c;
        i += 1;
    }
    table
};

/// The CRC-32 ZIP uses (IEEE 802.3).
#[derive(Debug, Clone, Copy)]
pub(super) struct Crc32(u32);

impl Crc32 {
    pub(super) fn start() -> Self {
        Self(!0)
    }

    pub(super) fn update(&mut self, bytes: &[u8]) {
        let mut c = self.0;
        for &b in bytes {
            c = CRC_TABLE[((c ^ u32::from(b)) & 0xFF) as usize] ^ (c >> 8);
        }
        self.0 = c;
    }

    pub(super) fn finish(self) -> u32 {
        !self.0
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    fn crc_of(bytes: &[u8]) -> u32 {
        let mut crc = Crc32::start();
        crc.update(bytes);
        crc.finish()
    }

    fn u16_at(b: &[u8], at: usize) -> u16 {
        u16::from_le_bytes([b[at], b[at + 1]])
    }

    fn u32_at(b: &[u8], at: usize) -> u32 {
        u32::from_le_bytes(b[at..at + 4].try_into().unwrap())
    }

    /// Reads a ZIP the way unzip tools do, from its central directory, and
    /// checks each local header and CRC on the way: (name, contents) pairs.
    fn unzip(zip: &[u8]) -> Vec<(String, Vec<u8>)> {
        let end = zip.len() - 22;
        assert_eq!(u32_at(zip, end), 0x0605_4b50, "the end record closes the file");
        let count = usize::from(u16_at(zip, end + 10));
        let cd_size = u32_at(zip, end + 12) as usize;
        let cd_offset = u32_at(zip, end + 16) as usize;
        assert_eq!(cd_offset + cd_size, end, "the central directory runs up to the end record");
        let mut out = Vec::new();
        let mut at = cd_offset;
        for _ in 0..count {
            assert_eq!(u32_at(zip, at), 0x0201_4b50);
            let flags = u16_at(zip, at + 8);
            assert_eq!(u16_at(zip, at + 10), 0, "stored");
            let crc = u32_at(zip, at + 16);
            let size = u32_at(zip, at + 24) as usize;
            let name_len = usize::from(u16_at(zip, at + 28));
            let extra_len = usize::from(u16_at(zip, at + 30));
            let offset = u32_at(zip, at + 42) as usize;
            let name = String::from_utf8(zip[at + 46..at + 46 + name_len].to_vec()).unwrap();
            assert_ne!(flags & FLAG_UTF8, 0, "names are UTF-8");
            assert_eq!(u32_at(zip, offset), 0x0403_4b50, "{name}: its local header");
            assert_eq!(u16_at(zip, offset + 26) as usize, name_len);
            assert_eq!(&zip[offset + 30..offset + 30 + name_len], name.as_bytes());
            let data_at = offset + 30 + name_len;
            let data = zip[data_at..data_at + size].to_vec();
            assert_eq!(crc_of(&data), crc, "{name}: its CRC");
            if name.ends_with('/') {
                assert_eq!(size, 0);
                assert_eq!(flags & FLAG_DESCRIPTOR, 0);
            } else {
                let d = data_at + size;
                assert_eq!(u32_at(zip, d), 0x0807_4b50, "{name}: its descriptor");
                assert_eq!(u32_at(zip, d + 4), crc);
                assert_eq!(u32_at(zip, d + 12) as usize, size);
            }
            out.push((name, data));
            at += 46 + name_len + extra_len;
        }
        out
    }

    #[test]
    fn the_checksum_is_zips() {
        assert_eq!(crc_of(b"123456789"), 0xCBF4_3926);
        assert_eq!(crc_of(b""), 0);
        let mut split = Crc32::start();
        split.update(b"1234");
        split.update(b"56789");
        assert_eq!(split.finish(), 0xCBF4_3926, "in pieces as in one go");
    }

    #[test]
    fn times_read_as_ms_dos_does() {
        // 2026-12-14 12:34:56 UTC.
        let at = UNIX_EPOCH + Duration::from_secs(1_797_251_696);
        let (time, date) = dos_time(Some(at));
        assert_eq!((time >> 11, (time >> 5) & 63, (time & 31) * 2), (12, 34, 56));
        assert_eq!(((date >> 9) + 1980, (date >> 5) & 15, date & 31), (2026, 12, 14));
        assert_eq!(dos_time(Some(UNIX_EPOCH)), (0, 33), "before 1980 is its first day");
        assert_eq!(dos_time(None), (0, 33));
        assert_eq!(civil_from_days(0), (1970, 1, 1));
        assert_eq!(civil_from_days(11_016), (2000, 2, 29));
    }

    #[tokio::test]
    async fn a_folder_unzips_to_what_it_holds() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("Trip");
        std::fs::create_dir_all(root.join("day 1/empty")).unwrap();
        std::fs::write(root.join("notes.txt"), b"hello").unwrap();
        std::fs::write(root.join("day 1/café.jpg"), vec![7u8; 300_000]).unwrap();
        std::fs::write(root.join("Thumbs.db"), b"windows' own").unwrap();
        let plan = plan(&root, "Trip", true).unwrap();
        assert_eq!(plan.totals(), (2, 300_005));

        let mut zip = Vec::new();
        let mut seen = 0;
        send(&plan, &mut zip, |n| seen = n).await.unwrap();
        assert_eq!(zip.len() as u64, plan.len, "the length told before is the length sent");
        assert_eq!(seen, plan.len);

        let mut got = unzip(&zip);
        got.sort();
        let names: Vec<&str> = got.iter().map(|(n, _)| n.as_str()).collect();
        assert_eq!(
            names,
            ["Trip/", "Trip/day 1/", "Trip/day 1/café.jpg", "Trip/day 1/empty/", "Trip/notes.txt"]
        );
        assert_eq!(got[2].1, vec![7u8; 300_000]);
        assert_eq!(got[4].1, b"hello");
    }

    #[cfg(unix)]
    #[test]
    fn links_out_of_the_folder_arent_followed() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("shared");
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(dir.path().join("secret.txt"), b"keep out").unwrap();
        std::os::unix::fs::symlink(dir.path().join("secret.txt"), root.join("link.txt")).unwrap();
        std::os::unix::fs::symlink(dir.path(), root.join("up")).unwrap();
        let plan = plan(&root, "shared", true).unwrap();
        assert_eq!(plan.entries.len(), 1, "only the folder itself");
    }

    #[test]
    fn a_missing_folder_or_a_file_isnt_planned() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(plan(&dir.path().join("gone"), "gone", true).unwrap_err(), PlanError::Gone);
        let file = dir.path().join("a.txt");
        std::fs::write(&file, b"x").unwrap();
        assert_eq!(plan(&file, "a", true).unwrap_err(), PlanError::Gone);
    }

    #[test]
    fn names_stay_one_part_each() {
        assert_eq!(entry_name("a\\b/c\u{1}"), "a_b_c_");
        let dir = tempfile::tempdir().unwrap();
        let plan = plan(dir.path(), "", true).unwrap();
        assert_eq!(plan.entries[0].name, "folder/", "a folder with no name gets one");
    }

    fn file(name: &str, size: u64) -> Entry {
        Entry { name: name.into(), path: Some(PathBuf::from(name)), size, time: 0, date: 33 }
    }

    #[test]
    fn big_files_and_late_offsets_get_zip64() {
        let big = 5 * 1024 * 1024 * 1024u64;
        let plan = Plan::new(vec![file("a.bin", big), file("b.txt", 3)]);
        // a.bin: header 35, data, a 24-byte descriptor. b.txt starts past 4 GiB.
        assert_eq!(plan.offsets, [0, 35 + big + 24]);
        assert_eq!(zip64_extra_len(&plan.entries[0], 0), 16, "both sizes");
        assert_eq!(zip64_extra_len(&plan.entries[1], plan.offsets[1]), 8, "the offset");
        let cd = central_directory(&plan, &[1, 2]);
        assert_eq!(cd.len() as u64, plan.cd_size);
        assert_eq!(u32_at(&cd, 20), u32::MAX, "a.bin's size is in its ZIP64 field");
        let second = 46 + 5 + 20;
        assert_eq!(u32_at(&cd, second + 42), u32::MAX, "b.txt's offset is in its ZIP64 field");
        assert_eq!(
            u64::from_le_bytes(cd[second + 46 + 5 + 4..second + 46 + 5 + 12].try_into().unwrap()),
            plan.offsets[1]
        );
        let end = end_records(&plan);
        assert_eq!(end.len(), 56 + 20 + 22, "the central directory starts past 4 GiB");
        assert_eq!(u32_at(&end, 0), 0x0606_4b50);
        assert_eq!(u32_at(&end, 56), 0x0706_4b50);
        assert_eq!(u32_at(&end, 76), 0x0605_4b50);
        assert_eq!(u32_at(&end, 76 + 16), u32::MAX);
        assert_eq!(plan.len, plan.cd_offset + plan.cd_size + 98);
        assert_eq!(descriptor(&plan.entries[0], 9).len(), 24);
        assert_eq!(descriptor(&plan.entries[1], 9).len(), 16);
    }

    #[test]
    fn small_zips_have_no_zip64() {
        let plan = Plan::new(vec![file("a.txt", 10)]);
        assert_eq!(end_records(&plan).len(), 22);
        assert_eq!(central_directory(&plan, &[0]).len(), 46 + 5);
        assert_eq!(plan.len, 30 + 5 + 10 + 16 + 46 + 5 + 22);
    }
}
