// SPDX-License-Identifier: MPL-2.0
//! A shared folder as one ZIP file, made as it's sent (#1351).
//!
//! A phone's browser takes one file far better than a hundred: one tap, one
//! download, and the phone's Files app opens the ZIP. The files are stored,
//! not compressed (photos and videos don't shrink, and the ZIP's length is
//! known before its first byte, so the browser shows how far along it is).
//!
//! A folder of up to [`SMALL_FOLDER`] is read once before it's sent, for each
//! file's CRC-32, which then goes in its local header: every reader takes
//! that, `java.util.zip.ZipInputStream` (which many Android apps use)
//! included. A bigger folder isn't read twice: each file's CRC-32 is worked
//! out as it goes and written after it, in a data descriptor. ZIP64 records
//! are added only where a size or an offset needs them, in the local header
//! too for a file of 4 GiB or more.
//!
//! Symbolic links and junctions aren't followed, so nothing outside the
//! folder goes, and a file that can't be read is left out. A file that
//! changes while the ZIP is sent ends the download.

use std::{
    io::{self, Read},
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

use tokio::io::{AsyncWrite, AsyncWriteExt};

use super::{STALL_TIMEOUT, copy_inspected};

/// Files and folders one folder may hold to be offered; past this it would
/// take long to walk and longer to unpack on a phone. Fewer in tests, which
/// make a folder past it.
pub(super) const MAX_ENTRIES: usize = if cfg!(test) { 200 } else { 100_000 };
/// The most a folder holds, all files together, to be read for its CRCs
/// before it's sent.
pub(super) const SMALL_FOLDER: u64 = 1 << 30;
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
const READ_CHUNK: usize = 256 * 1024;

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
    /// When the file was changed, in seconds since 1970; none for a folder.
    pub changed: Option<i32>,
    /// Its CRC-32, when the plan read it ([`Plan::crcs_known`]).
    pub crc: u32,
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

/// A folder as walked, before anything in it is read: its entries, and each
/// file's date to the nanosecond, to tell later whether anything changed. A
/// folder's own date isn't kept: Windows can report it differently from one
/// look to the next, and its entries already show what came or went.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Walk {
    entries: Vec<Entry>,
    stamps: Vec<Option<SystemTime>>,
}

impl Walk {
    /// The files in it, and their bytes together.
    pub(super) fn totals(&self) -> (u64, u64) {
        totals(&self.entries)
    }
}

fn totals(entries: &[Entry]) -> (u64, u64) {
    entries.iter().filter(|e| e.is_file()).fold((0, 0), |(n, bytes), e| (n + 1, bytes + e.size))
}

/// A folder's ZIP, laid out before it's sent.
#[derive(Debug)]
pub(super) struct Plan {
    pub entries: Vec<Entry>,
    /// Each file's CRC-32 is in its entry, so it goes in the local header and
    /// no data descriptor follows the file.
    crcs_known: bool,
    /// Where each entry's local header starts.
    offsets: Vec<u64>,
    cd_offset: u64,
    cd_size: u64,
    /// The whole ZIP's length in bytes.
    pub len: u64,
}

impl Plan {
    pub(super) fn new(entries: Vec<Entry>, crcs_known: bool) -> Self {
        let mut offsets = Vec::with_capacity(entries.len());
        let mut at = 0u64;
        for entry in &entries {
            offsets.push(at);
            at += local_len(entry) + entry.size + descriptor_len(entry, crcs_known);
        }
        let cd_offset = at;
        let cd_size = entries.iter().zip(&offsets).map(|(e, o)| central_len(e, *o)).sum::<u64>();
        let len = cd_offset + cd_size + end_len(entries.len() as u64, cd_offset, cd_size);
        Self { entries, crcs_known, offsets, cd_offset, cd_size, len }
    }

    /// The files in it, and their bytes together.
    #[cfg(test)]
    pub(super) fn totals(&self) -> (u64, u64) {
        totals(&self.entries)
    }
}

/// Walks `folder` for a ZIP whose entries sit under `top/`, reading nothing
/// but the entries' details. Blocking.
pub(super) fn walk(folder: &Path, top: &str) -> Result<Walk, PlanError> {
    let meta = std::fs::metadata(folder).map_err(|_| PlanError::Gone)?;
    if !meta.is_dir() {
        return Err(PlanError::Gone);
    }
    let top = entry_name(top);
    let top = if top.is_empty() || !fits(&top, 1) { "folder".to_owned() } else { top };
    let (time, date) = dos_time(meta.modified().ok());
    let mut walk = Walk {
        entries: vec![Entry {
            name: format!("{top}/"),
            path: None,
            size: 0,
            time,
            date,
            changed: None,
            crc: 0,
        }],
        stamps: vec![None],
    };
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
            let inside = format!("{prefix}{name}");
            // A folder's name takes a `/` more.
            if !fits(&inside, usize::from(kind.is_dir())) {
                continue;
            }
            let Ok(meta) = child.metadata() else { continue };
            let stamp = meta.modified().ok();
            let (time, date) = dos_time(stamp);
            if kind.is_dir() {
                walk.entries.push(Entry {
                    name: format!("{inside}/"),
                    path: None,
                    size: 0,
                    time,
                    date,
                    changed: None,
                    crc: 0,
                });
                walk.stamps.push(None);
                pending.push((child.path(), format!("{inside}/")));
            } else if kind.is_file() {
                let entry = Entry {
                    name: inside,
                    path: Some(child.path()),
                    size: meta.len(),
                    time,
                    date,
                    changed: self::stamp(stamp),
                    crc: 0,
                };
                walk.entries.push(entry);
                walk.stamps.push(stamp);
            }
            if walk.entries.len() > MAX_ENTRIES {
                return Err(PlanError::TooMany);
            }
        }
    }
    Ok(walk)
}

/// Whether a name, with `more` bytes after it, fits a ZIP's 16-bit length.
fn fits(name: &str, more: usize) -> bool {
    (name.len() + more) as u64 <= U16_MAX
}

/// A name as an entry takes it: one part, with no `/` or `\` (a `\` is a
/// folder break to Windows' unzip) and no control characters.
fn entry_name(name: &str) -> String {
    name.chars().map(|c| if c == '/' || c == '\\' || c.is_control() { '_' } else { c }).collect()
}

/// Lays out the ZIP for `walk`, leaving out files that can't be read. Up to
/// [`SMALL_FOLDER`] each file is read for its CRC-32; past it each is only
/// opened. Blocking.
pub(super) fn plan(walk: Walk) -> Plan {
    plan_reading_up_to(walk, SMALL_FOLDER)
}

fn plan_reading_up_to(walk: Walk, small: u64) -> Plan {
    let crcs_known = walk.totals().1 <= small;
    let entries = walk
        .entries
        .into_iter()
        .filter_map(|mut entry| {
            let Some(path) = &entry.path else { return Some(entry) };
            if crcs_known {
                entry.crc = crc_of_file(path, entry.size).ok()?;
            } else {
                std::fs::File::open(path).ok()?;
            }
            Some(entry)
        })
        .collect();
    Plan::new(entries, crcs_known)
}

/// The CRC-32 of a file's first `size` bytes (all of it, unless it grew).
fn crc_of_file(path: &Path, size: u64) -> io::Result<u32> {
    let mut file = std::fs::File::open(path)?.take(size);
    let mut crc = Crc32::start();
    let mut buf = vec![0u8; READ_CHUNK];
    let mut read = 0u64;
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        crc.update(&buf[..n]);
        read += n as u64;
    }
    if read != size {
        return Err(io::ErrorKind::UnexpectedEof.into());
    }
    Ok(crc.finish())
}

/// Sends the ZIP `plan` lays out, reporting the bytes sent so far. A file
/// that changed since it was read for the plan ends it.
pub(super) async fn send<W: AsyncWrite + Unpin>(
    plan: &Plan,
    out: &mut W,
    mut on_progress: impl FnMut(u64),
) -> io::Result<()> {
    let mut done = 0u64;
    let mut crcs = Vec::with_capacity(plan.entries.len());
    for entry in &plan.entries {
        let header = local_header(entry, plan.crcs_known);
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
        if plan.crcs_known {
            if crc != entry.crc {
                return Err(io::Error::other("a file changed while its folder was sent"));
            }
        } else {
            let descriptor = descriptor(entry, crc);
            write_timed(out, &descriptor).await?;
            done += descriptor.len() as u64;
        }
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

/// A file of 4 GiB or more has a ZIP64 extra field in its local header
/// with both sizes, so a reader that streams knows its descriptor's sizes
/// are 8 bytes each (APPNOTE 4.3.9.2).
fn local_zip64_len(entry: &Entry) -> u64 {
    if entry.is_file() && entry.big() { 4 + 16 } else { 0 }
}

fn local_extra_len(entry: &Entry) -> u64 {
    local_zip64_len(entry) + stamp_len(entry)
}

/// The "extended timestamp" field: when the file was changed, in seconds since 1970. The
/// time in the header itself has no zone, and readers take it as their own.
fn stamp_len(entry: &Entry) -> u64 {
    if entry.changed.is_some() { 4 + 5 } else { 0 }
}

fn push_stamp(b: &mut Vec<u8>, entry: &Entry) {
    let Some(changed) = entry.changed else { return };
    b.extend_from_slice(&0x5455u16.to_le_bytes());
    b.extend_from_slice(&5u16.to_le_bytes());
    b.push(1); // only the time it was changed
    b.extend_from_slice(&changed.to_le_bytes());
}

/// `at` for [`push_stamp`], when it fits its 32 bits.
fn stamp(at: Option<SystemTime>) -> Option<i32> {
    i32::try_from(at?.duration_since(UNIX_EPOCH).ok()?.as_secs()).ok()
}

fn local_len(entry: &Entry) -> u64 {
    30 + entry.name.len() as u64 + local_extra_len(entry)
}

fn descriptor_len(entry: &Entry, crcs_known: bool) -> u64 {
    match (entry.is_file() && !crcs_known, entry.big()) {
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
    46 + entry.name.len() as u64 + stamp_len(entry) + if extra > 0 { 4 + extra } else { 0 }
}

/// The end records need ZIP64 when a count or a place doesn't fit.
fn end_needs_zip64(count: u64, cd_offset: u64, cd_size: u64) -> bool {
    count >= U16_MAX || cd_offset >= U32_MAX || cd_size >= U32_MAX
}

fn end_len(count: u64, cd_offset: u64, cd_size: u64) -> u64 {
    22 + if end_needs_zip64(count, cd_offset, cd_size) { 56 + 20 } else { 0 }
}

fn flags(entry: &Entry, crcs_known: bool) -> u16 {
    if entry.is_file() && !crcs_known { FLAG_UTF8 | FLAG_DESCRIPTOR } else { FLAG_UTF8 }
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

/// A local header: with the CRC and sizes when they're known, else with the
/// sizes in a ZIP64 extra field (4 GiB or more) or none, and the CRC and
/// sizes after the file, in its descriptor.
fn local_header(entry: &Entry, crcs_known: bool) -> Vec<u8> {
    let mut b = Vec::with_capacity(local_len(entry) as usize);
    b.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
    b.extend_from_slice(&needed(entry, 0).to_le_bytes());
    b.extend_from_slice(&flags(entry, crcs_known).to_le_bytes());
    b.extend_from_slice(&0u16.to_le_bytes()); // stored
    b.extend_from_slice(&entry.time.to_le_bytes());
    b.extend_from_slice(&entry.date.to_le_bytes());
    let zip64 = local_zip64_len(entry) > 0;
    if zip64 {
        b.extend_from_slice(&0u32.to_le_bytes()); // the CRC comes in the descriptor
        b.extend_from_slice(&u32::MAX.to_le_bytes());
        b.extend_from_slice(&u32::MAX.to_le_bytes());
    } else if crcs_known && entry.is_file() {
        b.extend_from_slice(&entry.crc.to_le_bytes());
        b.extend_from_slice(&u32_of(entry.size).to_le_bytes());
        b.extend_from_slice(&u32_of(entry.size).to_le_bytes());
    } else {
        b.extend_from_slice(&[0; 12]); // a folder, or a file whose descriptor has them
    }
    b.extend_from_slice(&u16_of(entry.name.len() as u64).to_le_bytes());
    b.extend_from_slice(&u16_of(local_extra_len(entry)).to_le_bytes());
    b.extend_from_slice(entry.name.as_bytes());
    push_stamp(&mut b, entry);
    if zip64 {
        b.extend_from_slice(&1u16.to_le_bytes());
        b.extend_from_slice(&16u16.to_le_bytes());
        b.extend_from_slice(&entry.size.to_le_bytes());
        b.extend_from_slice(&entry.size.to_le_bytes());
    }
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
        b.extend_from_slice(&flags(entry, plan.crcs_known).to_le_bytes());
        b.extend_from_slice(&0u16.to_le_bytes());
        b.extend_from_slice(&entry.time.to_le_bytes());
        b.extend_from_slice(&entry.date.to_le_bytes());
        b.extend_from_slice(&crc.to_le_bytes());
        b.extend_from_slice(&size.to_le_bytes());
        b.extend_from_slice(&size.to_le_bytes());
        b.extend_from_slice(&u16_of(entry.name.len() as u64).to_le_bytes());
        let extras = stamp_len(entry) + if extra > 0 { 4 + extra } else { 0 };
        b.extend_from_slice(&u16_of(extras).to_le_bytes());
        b.extend_from_slice(&0u16.to_le_bytes()); // comment
        b.extend_from_slice(&0u16.to_le_bytes()); // disk
        b.extend_from_slice(&0u16.to_le_bytes()); // internal attributes
        b.extend_from_slice(&(if entry.is_file() { 0 } else { DOS_DIRECTORY }).to_le_bytes());
        b.extend_from_slice(&(if offset >= U32_MAX { u32::MAX } else { u32_of(offset) }).to_le_bytes());
        b.extend_from_slice(entry.name.as_bytes());
        push_stamp(&mut b, entry);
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
    /// checks each local header, its CRC and its descriptor (when it has
    /// one) on the way: (name, contents, has a descriptor) for each.
    fn unzip(zip: &[u8]) -> Vec<(String, Vec<u8>, bool)> {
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
            assert_eq!(u16_at(zip, offset + 6), flags, "{name}: the same flags in both headers");
            assert_eq!(u16_at(zip, offset + 26) as usize, name_len);
            assert_eq!(&zip[offset + 30..offset + 30 + name_len], name.as_bytes());
            let data_at = offset + 30 + name_len + usize::from(u16_at(zip, offset + 28));
            let data = zip[data_at..data_at + size].to_vec();
            assert_eq!(crc_of(&data), crc, "{name}: its CRC");
            let described = flags & FLAG_DESCRIPTOR != 0;
            if described {
                let d = data_at + size;
                assert_eq!(u32_at(zip, d), 0x0807_4b50, "{name}: its descriptor");
                assert_eq!(u32_at(zip, d + 4), crc);
                assert_eq!(u32_at(zip, d + 12) as usize, size);
            } else {
                assert_eq!(u32_at(zip, offset + 14), crc, "{name}: the CRC in the local header");
                assert_eq!(u32_at(zip, offset + 18) as usize, size);
                assert_eq!(u32_at(zip, offset + 22) as usize, size);
            }
            out.push((name, data, described));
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

    fn trip(dir: &Path) -> PathBuf {
        let root = dir.join("Trip");
        std::fs::create_dir_all(root.join("day 1/empty")).unwrap();
        std::fs::write(root.join("notes.txt"), b"hello").unwrap();
        std::fs::write(root.join("day 1/café.jpg"), vec![7u8; 300_000]).unwrap();
        std::fs::write(root.join("Thumbs.db"), b"windows' own").unwrap();
        root
    }

    async fn zip_of(plan: &Plan) -> Vec<u8> {
        let mut zip = Vec::new();
        let mut seen = 0;
        send(plan, &mut zip, |n| seen = n).await.unwrap();
        assert_eq!(zip.len() as u64, plan.len, "the length told before is the length sent");
        assert_eq!(seen, plan.len);
        zip
    }

    fn check_trip(zip: &[u8], described: bool) {
        let mut got = unzip(zip);
        got.sort();
        let names: Vec<&str> = got.iter().map(|(n, _, _)| n.as_str()).collect();
        assert_eq!(
            names,
            ["Trip/", "Trip/day 1/", "Trip/day 1/café.jpg", "Trip/day 1/empty/", "Trip/notes.txt"]
        );
        assert_eq!(got[2].1, vec![7u8; 300_000]);
        assert_eq!(got[4].1, b"hello");
        assert!(got.iter().filter(|(n, _, _)| !n.ends_with('/')).all(|(_, _, d)| *d == described));
    }

    #[tokio::test]
    async fn a_small_folder_has_its_crcs_in_the_local_headers() {
        let dir = tempfile::tempdir().unwrap();
        let walk = walk(&trip(dir.path()), "Trip").unwrap();
        assert_eq!(walk.totals(), (2, 300_005));
        let plan = plan(walk);
        assert!(plan.crcs_known, "read for its CRCs: no descriptors, as ZipInputStream wants");
        assert_eq!(plan.totals(), (2, 300_005));
        check_trip(&zip_of(&plan).await, false);
    }

    #[tokio::test]
    async fn a_big_folder_sends_each_crc_after_its_file() {
        let dir = tempfile::tempdir().unwrap();
        let walk = walk(&trip(dir.path()), "Trip").unwrap();
        let plan = plan_reading_up_to(walk, 1000);
        assert!(!plan.crcs_known, "past the limit it isn't read twice");
        check_trip(&zip_of(&plan).await, true);
    }

    #[tokio::test]
    async fn a_file_that_changes_after_its_crc_was_read_ends_the_download() {
        let dir = tempfile::tempdir().unwrap();
        let root = trip(dir.path());
        let plan = plan(walk(&root, "Trip").unwrap());
        std::fs::write(root.join("notes.txt"), b"HELLO").unwrap();
        let mut zip = Vec::new();
        assert!(send(&plan, &mut zip, |_| {}).await.is_err());
    }

    #[test]
    fn the_walk_tells_what_changed() {
        let dir = tempfile::tempdir().unwrap();
        let root = trip(dir.path());
        let first = walk(&root, "Trip").unwrap();
        assert_eq!(walk(&root, "Trip").unwrap(), first, "nothing changed");
        std::fs::write(root.join("notes.txt"), b"hello, again").unwrap();
        assert_ne!(walk(&root, "Trip").unwrap(), first, "a size changed");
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
        let walk = walk(&root, "shared").unwrap();
        assert_eq!(walk.entries.len(), 1, "only the folder itself");
    }

    #[test]
    fn a_missing_folder_or_a_file_isnt_walked() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(walk(&dir.path().join("gone"), "gone").unwrap_err(), PlanError::Gone);
        let file = dir.path().join("a.txt");
        std::fs::write(&file, b"x").unwrap();
        assert_eq!(walk(&file, "a").unwrap_err(), PlanError::Gone);
    }

    #[test]
    fn names_stay_one_part_each_and_fit_a_header() {
        assert_eq!(entry_name("a\\b/c\u{1}"), "a_b_c_");
        let dir = tempfile::tempdir().unwrap();
        let walk = walk(dir.path(), "").unwrap();
        assert_eq!(walk.entries[0].name, "folder/", "a folder with no name gets one");
        let longest = "a".repeat(65_535);
        assert!(fits(&longest, 0));
        assert!(!fits(&longest, 1), "a folder's name takes its slash");
        assert!(!fits(&"a".repeat(65_536), 0), "longer names are left out, not cut");
    }

    fn file(name: &str, size: u64) -> Entry {
        Entry {
            name: name.into(),
            path: Some(PathBuf::from(name)),
            size,
            time: 0,
            date: 33,
            changed: None,
            crc: 0,
        }
    }

    #[test]
    fn big_files_and_late_offsets_get_zip64() {
        let big = 5 * 1024 * 1024 * 1024u64;
        let plan = Plan::new(vec![file("a.bin", big), file("b.txt", 3)], false);
        // a.bin: a header with its ZIP64 sizes (35 + 20), the data, a 24-byte
        // descriptor. b.txt starts past 4 GiB.
        assert_eq!(plan.offsets, [0, 35 + 20 + big + 24]);
        let header = local_header(&plan.entries[0], false);
        assert_eq!(header.len() as u64, local_len(&plan.entries[0]), "the header is as long as laid out");
        assert_eq!(u32_at(&header, 18), u32::MAX, "its sizes are in the extra field");
        assert_eq!(u16_at(&header, 28), 20);
        assert_eq!(u16_at(&header, 35), 1, "the ZIP64 extra field");
        assert_eq!(u64::from_le_bytes(header[39..47].try_into().unwrap()), big);
        assert_eq!(u64::from_le_bytes(header[47..55].try_into().unwrap()), big);
        assert_eq!(local_header(&plan.entries[1], false).len(), 35, "a small file has none");
        assert_eq!(zip64_extra_len(&plan.entries[0], 0), 16, "both sizes");
        assert_eq!(zip64_extra_len(&plan.entries[1], plan.offsets[1]), 8, "the offset");
        let cd = central_directory(&plan, &[1, 2]);
        assert_eq!(cd.len() as u64, plan.cd_size);
        assert_eq!(u32_at(&cd, 20), u32::MAX, "a.bin's size is in its ZIP64 field");
        let second = 46 + 5 + 20;
        assert_eq!(u32_at(&cd, second + 42), u32::MAX, "b.txt's offset is in its ZIP64 field");
        let at = second + 46 + 5 + 4;
        assert_eq!(u64::from_le_bytes(cd[at..at + 8].try_into().unwrap()), plan.offsets[1]);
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
    fn the_time_a_file_changed_is_in_both_headers() {
        let mut dated = file("a.txt", 10);
        dated.changed = Some(1_000_000_000);
        let plan = Plan::new(vec![dated], true);
        let (header, cd) = (local_header(&plan.entries[0], true), central_directory(&plan, &[0]));
        assert_eq!(header.len() as u64, local_len(&plan.entries[0]));
        assert_eq!(cd.len() as u64, plan.cd_size);
        let field = [&b"UT\x05\0\x01"[..], &1_000_000_000i32.to_le_bytes()].concat();
        assert!(header.ends_with(&field) && cd.ends_with(&field));
    }

    #[test]
    fn the_length_follows_whether_crcs_are_known() {
        let described = Plan::new(vec![file("a.txt", 10)], false);
        assert_eq!(end_records(&described).len(), 22);
        assert_eq!(central_directory(&described, &[0]).len(), 46 + 5);
        assert_eq!(described.len, 30 + 5 + 10 + 16 + 46 + 5 + 22);
        let known = Plan::new(vec![file("a.txt", 10)], true);
        assert_eq!(known.len, 30 + 5 + 10 + 46 + 5 + 22, "no descriptor");
        assert_eq!(local_header(&known.entries[0], true).len(), 35);
    }
}
