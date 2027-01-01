// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Whether the Qt and C++ runtime files beside the app are still as they were
//! built, looked at after a crash outside Rust: a damaged file makes Qt crash
//! in places where nothing is wrong with the code (#1742). Each of them carries
//! a checksum of itself, from when it was signed, so nothing has to be kept or
//! fetched to compare with. NectarLink's own files have none.

use std::path::Path;

/// What the files with a checksum are called.
const CHECKED: [&str; 3] = ["qt6", "msvcp140", "vcruntime140"];

/// The names of those files in the app's folder that aren't as they were built.
/// `None` when there's none to look at.
pub fn damaged() -> Option<Vec<String>> {
    damaged_in(std::env::current_exe().ok()?.parent()?)
}

fn damaged_in(dir: &Path) -> Option<Vec<String>> {
    let mut looked = false;
    let mut damaged = Vec::new();
    for entry in std::fs::read_dir(dir).ok()?.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let lower = name.to_ascii_lowercase();
        if !lower.ends_with(".dll") || !CHECKED.iter().any(|start| lower.starts_with(start)) {
            continue;
        }
        looked = true;
        // One that can't be read, or isn't a program file any more, is damaged too.
        if !std::fs::read(entry.path()).is_ok_and(|bytes| is_whole(&bytes) == Some(true)) {
            damaged.push(name);
        }
    }
    damaged.sort();
    looked.then_some(damaged)
}

/// Whether a program file's contents give the checksum in its header. `None`
/// when it isn't a program file; one without a checksum counts as whole.
fn is_whole(file: &[u8]) -> Option<bool> {
    let number = |at: usize| Some(u32::from_le_bytes(file.get(at..at.checked_add(4)?)?.try_into().ok()?));
    if !file.starts_with(b"MZ") {
        return None;
    }
    let header = usize::try_from(number(0x3c)?).ok()?;
    // Always at an even place, which the sum counts on.
    if header % 2 != 0 || file.get(header..header.checked_add(4)?)? != b"PE\0\0" {
        return None;
    }
    // Past the signature and the file header, 64 bytes into the optional header.
    let at = header + 4 + 20 + 64;
    let expected = number(at)?;
    Some(expected == 0 || expected == checksum(file, at))
}

/// The checksum Windows defines for program files: the sum of their 16-bit words,
/// what's carried added back in, plus the length. The checksum itself, at `at`,
/// is left out.
fn checksum(file: &[u8], at: usize) -> u32 {
    let word = |pair: &[u8]| u64::from(pair[0]) | pair.get(1).map_or(0, |&high| u64::from(high) << 8);
    let all: u64 = file.chunks(2).map(word).sum();
    let itself: u64 = file[at..at + 4].chunks(2).map(word).sum();
    let mut sum = all - itself;
    while sum > 0xffff {
        sum = (sum & 0xffff) + (sum >> 16);
    }
    // The format has 32 bits for it.
    (sum + file.len() as u64) as u32
}

#[cfg(test)]
mod tests {
    use super::*;

    const AT: usize = 0x40 + 4 + 20 + 64;

    /// The least of a program file, with its checksum.
    fn program() -> Vec<u8> {
        let mut file: Vec<u8> = (0..1001u32).map(|i| (i * 7) as u8).collect();
        file[..2].copy_from_slice(b"MZ");
        file[0x3c..0x40].copy_from_slice(&0x40u32.to_le_bytes());
        file[0x40..0x44].copy_from_slice(b"PE\0\0");
        let sum = checksum(&file, AT);
        file[AT..AT + 4].copy_from_slice(&sum.to_le_bytes());
        file
    }

    #[test]
    fn one_changed_bit_shows() {
        let file = program();
        assert_eq!(is_whole(&file), Some(true));
        for at in [0x200, 0x201, file.len() - 1] {
            let mut changed = file.clone();
            changed[at] ^= 0x10;
            assert_eq!(is_whole(&changed), Some(false), "{at}");
        }
        assert_eq!(is_whole(&file[..900]), Some(false), "cut short");
        assert_eq!(is_whole(&file[..0x50]), None);
        assert_eq!(is_whole(b"not a program"), None);
        let mut without = file;
        without[AT..AT + 4].fill(0);
        assert_eq!(is_whole(&without), Some(true));
    }

    /// The sum is the one Microsoft's tools write: Windows' own files have it too.
    #[test]
    fn a_file_of_windows_is_whole() {
        let windows = crate::platform::admin_folder::windows_dir().unwrap();
        let file = std::fs::read(windows.join(r"System32\kernel32.dll")).unwrap();
        let header = u32::from_le_bytes(file[0x3c..0x40].try_into().unwrap()) as usize;
        assert_ne!(file[header + 88..header + 92], [0; 4], "it has a checksum");
        assert_eq!(is_whole(&file), Some(true));
    }

    #[test]
    fn only_qt_and_the_runtime_are_looked_at() {
        let dir = tempfile::tempdir().unwrap();
        let write = |name: &str, bytes: &[u8]| std::fs::write(dir.path().join(name), bytes).unwrap();
        write("nectarlink_vcam.dll", b"x");
        write("Qt6Qml.dll.1.old", b"x");
        assert_eq!(damaged_in(dir.path()), None);
        write("Qt6Core.dll", &program());
        write("msvcp140.dll", &program());
        assert_eq!(damaged_in(dir.path()), Some(vec![]));
        let mut changed = program();
        changed[0x300] ^= 1;
        write("Qt6Qml.dll", &changed);
        write("VCRUNTIME140.dll", b"");
        assert_eq!(
            damaged_in(dir.path()),
            Some(vec!["Qt6Qml.dll".to_owned(), "VCRUNTIME140.dll".to_owned()])
        );
    }
}
