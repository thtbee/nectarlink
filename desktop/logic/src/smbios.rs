// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! The computer's own ID in its firmware's tables (SMBIOS), which a copy of the disk
//! doesn't take along to another computer.

/// What Windows puts before the tables (`RawSMBIOSData`): four bytes, then their length.
const HEADER: usize = 8;
/// "System Information", the structure with the UUID.
const SYSTEM: u8 = 1;
const END: u8 = 127;
/// Where the UUID is in it, and how long it is.
const UUID_AT: usize = 8;
const UUID_LEN: usize = 16;

/// The computer's UUID in `raw`, the SMBIOS tables as Windows gives them, as hex.
/// `None` when the maker left it out.
pub fn system_uuid(raw: &[u8]) -> Option<String> {
    let said = u32::from_le_bytes(raw.get(4..HEADER)?.try_into().ok()?);
    let mut left = raw.get(HEADER..)?;
    left = &left[..left.len().min(usize::try_from(said).ok()?)];
    loop {
        // Its type, its length without the texts that follow, and a handle.
        let (&kind, &len) = (left.first()?, left.get(1)?);
        let fields = left.get(..usize::from(len)).filter(|f| f.len() >= 4)?;
        if kind == SYSTEM {
            let uuid = fields.get(UUID_AT..UUID_AT + UUID_LEN)?;
            // All zeros: not set. All ones: not there.
            let real = !uuid.iter().all(|&b| b == 0) && !uuid.iter().all(|&b| b == 0xff);
            return real.then(|| uuid.iter().map(|b| format!("{b:02x}")).collect());
        }
        if kind == END {
            return None;
        }
        // The texts end with two zeros, also when there are none.
        let texts = &left[fields.len()..];
        left = &texts[texts.windows(2).position(|two| two == [0, 0])? + 2..];
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn structure(kind: u8, fields: &[u8], texts: &[u8]) -> Vec<u8> {
        let mut out = vec![kind, u8::try_from(fields.len() + 4).unwrap(), 0, 0];
        out.extend_from_slice(fields);
        out.extend_from_slice(texts);
        out.extend_from_slice(if texts.is_empty() { &[0, 0] } else { &[0] });
        out
    }

    fn raw(structures: &[Vec<u8>]) -> Vec<u8> {
        let tables = structures.concat();
        let mut out = vec![0, 3, 4, 0];
        out.extend_from_slice(&u32::try_from(tables.len()).unwrap().to_le_bytes());
        out.extend_from_slice(&tables);
        out
    }

    fn system(uuid: [u8; 16]) -> Vec<u8> {
        let mut fields = vec![1, 2, 3, 4];
        fields.extend_from_slice(&uuid);
        fields.extend_from_slice(&[6, 0, 0]);
        structure(SYSTEM, &fields, b"Maker\0Laptop\0")
    }

    #[test]
    fn the_uuid_is_found_behind_other_structures() {
        let mut uuid = [0u8; 16];
        uuid[0] = 0x4c;
        uuid[15] = 0x0a;
        let bios = structure(0, &[1, 2, 0, 0xf0, 3], b"Maker\x001.23\0");
        let bare = structure(126, &[0, 0, 0], b"");
        let tables = raw(&[bios, bare, system(uuid), structure(END, &[], b"")]);
        assert_eq!(system_uuid(&tables).as_deref(), Some("4c00000000000000000000000000000a"));
    }

    #[test]
    fn a_uuid_the_maker_left_out_is_none() {
        for blank in [[0u8; 16], [0xff; 16]] {
            assert_eq!(system_uuid(&raw(&[system(blank)])), None);
        }
        // Too old to have one, and no such structure at all.
        assert_eq!(system_uuid(&raw(&[structure(SYSTEM, &[1, 2, 3, 4], b"Maker\0")])), None);
        assert_eq!(system_uuid(&raw(&[structure(END, &[], b"")])), None);
    }

    #[test]
    fn broken_tables_are_none() {
        let whole = raw(&[structure(0, &[1], b"Maker\0"), system([7; 16])]);
        assert!(system_uuid(&whole).is_some());
        // Cut anywhere before the UUID's end.
        let end = whole.len() - b"Maker\0Laptop\0\0".len() - 3;
        for len in 0..end {
            assert_eq!(system_uuid(&whole[..len]), None, "{len}");
        }
        // A length that leads nowhere.
        assert_eq!(system_uuid(&raw(&[vec![0, 0, 0, 0, 0, 0]])), None);
    }
}
