// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Gives `nectarlink_credprov.dll` its version information and a Windows
//! `RT_MESSAGETABLE` resource for Event ID 1000 (`%1`), so Event Viewer shows
//! "NectarLink Unlock" entries verbatim without the "description cannot be
//! found" prefix.

use std::path::{Path, PathBuf};

/// Matches `trace::EVENT_ID` in `src/trace.rs`.
const EVENT_ID: u32 = 1000;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-env-changed=CARGO_PKG_VERSION");
    if std::env::var("CARGO_CFG_WINDOWS").is_err() {
        return;
    }

    let out = PathBuf::from(std::env::var_os("OUT_DIR").expect("OUT_DIR"));
    let version = std::env::var("CARGO_PKG_VERSION").expect("version");
    let numbers: Vec<&str> = version.split(['.', '-', '+']).take(3).collect();
    let numeric = format!("{},0", numbers.join(","));

    let msg_path = out.join("event_messages.bin");
    write_if_changed(&msg_path, &message_table(EVENT_ID, "%1"));

    // No #include: numeric constants keep rc.exe off the SDK headers.
    // 0x40004 is VOS_NT_WINDOWS32, 0x2 is VFT_DLL, 11 is RT_MESSAGETABLE.
    // The message table is embedded under both LANG_NEUTRAL (0x0000, checked
    // first by FormatMessageW with dwLanguageId = 0 on every Windows locale)
    // and en-US (0x0409, checked when a caller asks for US English explicitly).
    let msg = msg_path.display().to_string().replace('\\', "/");
    let rc = format!(
        r#"LANGUAGE 0x9, 0x1
1 VERSIONINFO
FILEVERSION {numeric}
PRODUCTVERSION {numeric}
FILEOS 0x40004
FILETYPE 0x2
BEGIN
  BLOCK "StringFileInfo"
  BEGIN
    BLOCK "040904B0"
    BEGIN
      VALUE "CompanyName", "The NectarLink contributors"
      VALUE "FileDescription", "NectarLink unlock credential provider"
      VALUE "FileVersion", "{version}"
      VALUE "InternalName", "nectarlink_credprov"
      VALUE "LegalCopyright", "GPL-3.0-or-later"
      VALUE "OriginalFilename", "nectarlink_credprov.dll"
      VALUE "ProductName", "NectarLink"
      VALUE "ProductVersion", "{version}"
    END
  END
  BLOCK "VarFileInfo"
  BEGIN
    VALUE "Translation", 0x409, 1200
  END
END

LANGUAGE 0x0, 0x0
1 11 "{msg}"

LANGUAGE 0x9, 0x1
1 11 "{msg}"
"#
    );

    let rc_path = out.join("nectarlink_credprov.rc");
    write_if_changed(&rc_path, rc.as_bytes());

    // Every target of this crate: the DLL, and the unit-test binary whose
    // test reads the message table back (the crate has no integration tests,
    // so `compile_for_tests` would be refused).
    embed_resource::compile_for_everything(&rc_path, embed_resource::NONE)
        .manifest_required()
        .expect("compile resources");
}

/// Builds a binary `MESSAGE_RESOURCE_DATA` (`RT_MESSAGETABLE`, `winnt.h`)
/// holding one Unicode (`MESSAGE_RESOURCE_UNICODE = 0x0001`) entry for
/// `event_id`.
fn message_table(event_id: u32, template: &str) -> Vec<u8> {
    let utf16: Vec<u16> = template.encode_utf16().chain(std::iter::once(0)).collect();
    // 4-byte MESSAGE_RESOURCE_ENTRY header (WORD Length + WORD Flags) + UTF-16LE bytes,
    // padded with zero bytes to a 4-byte boundary as Windows requires.
    let raw_entry_len = 4 + utf16.len() * 2;
    let entry_len = (raw_entry_len + 3) & !3;
    let entry_len_u16 = u16::try_from(entry_len).expect("message entry fits in u16");

    let mut out = Vec::with_capacity(16 + entry_len);
    // MESSAGE_RESOURCE_DATA header + one MESSAGE_RESOURCE_BLOCK (16 bytes total).
    out.extend_from_slice(&1u32.to_le_bytes()); // NumberOfBlocks
    out.extend_from_slice(&event_id.to_le_bytes()); // LowId
    out.extend_from_slice(&event_id.to_le_bytes()); // HighId
    out.extend_from_slice(&16u32.to_le_bytes()); // OffsetToEntries
    // MESSAGE_RESOURCE_ENTRY at offset 16.
    out.extend_from_slice(&entry_len_u16.to_le_bytes()); // Length
    out.extend_from_slice(&1u16.to_le_bytes()); // Flags = MESSAGE_RESOURCE_UNICODE
    for unit in utf16 {
        out.extend_from_slice(&unit.to_le_bytes());
    }
    out.resize(16 + entry_len, 0);
    out
}

fn write_if_changed(path: &Path, contents: &[u8]) {
    if std::fs::read(path).ok().as_deref() != Some(contents) {
        std::fs::write(path, contents).expect("write generated resource file");
    }
}
