// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! The part of set-up that runs as administrator: a copy of NectarLink that's
//! started with one of two fixed words, does that one thing and ends. It takes
//! no address and no path. VB-Audio's package is only used if it's the very one
//! that was looked at (its SHA-256), from a new folder only administrators can
//! change, and its setup gets the PC's own environment, not the user's.

use std::{
    ffi::OsString,
    fs::File,
    io::{Read, Write},
    os::windows::ffi::OsStringExt,
    path::{Component, Path, Prefix},
};

use sha2::{Digest, Sha256};
use windows::Win32::System::{
    Environment::{CreateEnvironmentBlock, DestroyEnvironmentBlock},
    Registry::HKEY_LOCAL_MACHINE,
};

use super::{SERVICE, UNINSTALL, detect, registered};
use crate::platform::{admin_folder, elevated, http, shell};

const URL: &str = "https://download.vb-audio.com/Download_CABLE/VBCABLE_Driver_Pack46.zip";
const SETUP: &str = "VBCABLE_Setup_x64.exe";
pub(super) const INSTALL: &str = "--install-vb-cable";
pub(super) const REMOVE: &str = "--remove-vb-cable";
// Pack 46 and its signed x64 setup program. Review both before changing either digest.
const ZIP_SHA: &str = "bc44e8974191a5a2427d6c979e2dab08dbb09925f3f435dfa2f0ba3e45b6eb90";
const EXE_SHA: &str = "734c35dfa6d98f48782a451633ceb471166ec70d60482fd89a1123d0ee3c4f41";

/// Windows' "it worked, restart to finish".
const RESTART_NEEDED: i32 = 3010;
/// [`Failed::Setup`]'s codes start here; the lower half is what the setup said.
const SETUP_SAID: u32 = 0x1_0000;

/// Why the helper didn't do it. Its exit code says which to the app, which logs
/// it: the helper has no log of its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Failed {
    /// Started without administrator rights, or with something more to do.
    Refused,
    /// No folder that only administrators can change.
    Folder,
    /// Nothing came from VB-Audio.
    Download,
    /// VB-Audio's server answered, but not with a file: the package is gone.
    NoPackage,
    /// The package, or the setup program that's installed, isn't the known one.
    Changed,
    /// It couldn't be written to the folder.
    Write,
    /// There's a cable already.
    AlreadyThere,
    /// Nothing to remove, or not where VB-Audio's setup puts it.
    NotInstalled,
    /// VB-Audio's setup didn't start.
    Start,
    /// VB-Audio's setup ended with this code (its lower 16 bits).
    Setup(u16),
    /// The helper itself ended some other way.
    Other(u32),
}

impl Failed {
    const NAMED: [(Failed, u32); 9] = [
        (Failed::Refused, 10),
        (Failed::Folder, 11),
        (Failed::Download, 12),
        (Failed::NoPackage, 13),
        (Failed::Changed, 14),
        (Failed::Write, 15),
        (Failed::AlreadyThere, 16),
        (Failed::NotInstalled, 17),
        (Failed::Start, 18),
    ];

    fn code(self) -> u32 {
        match self {
            Failed::Setup(said) => SETUP_SAID | u32::from(said),
            Failed::Other(code) => code,
            named => Self::NAMED.iter().find(|(failed, _)| *failed == named).map_or(1, |(_, code)| *code),
        }
    }

    pub(super) fn from_code(code: u32) -> Failed {
        if code & !0xFFFF == SETUP_SAID {
            return Failed::Setup((code & 0xFFFF) as u16);
        }
        Self::NAMED.iter().find(|(_, c)| *c == code).map_or(Failed::Other(code), |(failed, _)| *failed)
    }

    /// What Settings says to an install that ended like this.
    pub(super) fn result(self) -> &'static str {
        match self {
            Failed::Download | Failed::NoPackage => "download",
            Failed::Changed => "changed",
            // Settings looks again and shows the cable that's there.
            Failed::AlreadyThere => "",
            _ => "failed",
        }
    }
}

fn checked(bytes: &[u8], expected: &str) -> Result<(), Failed> {
    if data_encoding::HEXLOWER.encode(&Sha256::digest(bytes)) == expected {
        Ok(())
    } else {
        Err(Failed::Changed)
    }
}

fn write_new(file: &Path, bytes: &[u8]) -> Result<(), Failed> {
    File::create_new(file).and_then(|mut f| f.write_all(bytes)).map_err(|_| Failed::Write)
}

fn unpack(bytes: &[u8], dir: &Path) -> Result<(), Failed> {
    checked(bytes, ZIP_SHA)?;
    for (name, content) in crate::phone_install::unzip(bytes, |_| true).map_err(|_| Failed::Changed)? {
        if Path::new(&name).file_name() != Some(name.as_ref()) || name.contains(':') {
            return Err(Failed::Changed);
        }
        write_new(&dir.join(name), &content)?;
    }
    Ok(())
}

fn read_setup(path: &Path) -> Result<Vec<u8>, Failed> {
    let mut bytes = Vec::new();
    File::open(path)
        .and_then(|f| f.take(2_000_000).read_to_end(&mut bytes))
        .map_err(|_| Failed::NotInstalled)?;
    checked(&bytes, EXE_SHA)?;
    Ok(bytes)
}

fn run_driver(dir: &Path, remove: bool) -> Result<(), Failed> {
    let setup = dir.join(SETUP);
    if remove {
        // Use the installed copy offline. Never execute a registry command or
        // run from a folder that another user could populate with DLLs.
        if !registered(SERVICE) || !registered(UNINSTALL) {
            return Err(Failed::NotInstalled);
        }
        let installed = shell::read_reg_sz(HKEY_LOCAL_MACHINE, UNINSTALL, "UninstallString")
            .ok_or(Failed::NotInstalled)?;
        let path = Path::new(installed.trim_matches('"'));
        let on_a_drive = matches!(path.components().next(), Some(Component::Prefix(p)) if matches!(p.kind(), Prefix::Disk(_)));
        if !on_a_drive || !path.is_absolute() || path.file_name() != setup.file_name() {
            return Err(Failed::NotInstalled);
        }
        write_new(&setup, &read_setup(path)?)?;
    } else {
        // It has no driver we know to work there: Settings sends people to VB-Audio.
        if super::by_hand() {
            return Err(Failed::Refused);
        }
        let bytes = http::get(URL, 2_000_000)
            .map_err(|e| if e.starts_with("HTTP ") { Failed::NoPackage } else { Failed::Download })?;
        unpack(&bytes, dir)?;
        read_setup(&setup)?;
        if detect().present {
            return Err(Failed::AlreadyThere);
        }
    }
    let status = std::process::Command::new(setup)
        .current_dir(dir)
        .env_clear()
        .envs(clean_environment(dir).ok_or(Failed::Start)?)
        .args([if remove { "-u" } else { "-i" }, "-h"])
        .status()
        .map_err(|_| Failed::Start)?;
    match status.code() {
        Some(0 | RESTART_NEEDED) => Ok(()),
        code => Err(Failed::Setup((code.unwrap_or(1) & 0xFFFF) as u16)),
    }
}

/// The variables every user of this PC has, from Windows, with the folders a
/// program looks for its own files in from Windows too. What the user set for
/// themselves isn't in it: an elevated program gets that otherwise.
fn clean_environment(temp: &Path) -> Option<Vec<(OsString, OsString)>> {
    let windows = admin_folder::windows_dir()?;
    let system = windows.join("System32");
    let mut block = std::ptr::null_mut();
    // SAFETY: gives a block this frees below, or fails.
    unsafe { CreateEnvironmentBlock(&mut block, None, false) }.ok()?;
    let mut variables = Vec::new();
    let mut at = block.cast::<u16>().cast_const();
    // SAFETY: the block is `name=value` texts, each ended by a zero, and an
    // empty one ends it. It's read up to there and freed once.
    unsafe {
        while *at != 0 {
            let length = (0..).take_while(|&i| *at.add(i) != 0).count();
            variables.extend(name_and_value(std::slice::from_raw_parts(at, length)));
            at = at.add(length + 1);
        }
        let _ = DestroyEnvironmentBlock(block);
    }
    let drive = windows.components().next()?.as_os_str().to_owned();
    let mut path = system.clone().into_os_string();
    path.push(";");
    path.push(&windows);
    // Later ones win.
    variables.extend([
        ("SystemRoot".into(), windows.clone().into_os_string()),
        ("windir".into(), windows.into_os_string()),
        ("SystemDrive".into(), drive),
        ("ComSpec".into(), system.join("cmd.exe").into_os_string()),
        ("PATH".into(), path),
        ("TEMP".into(), temp.as_os_str().to_owned()),
        ("TMP".into(), temp.as_os_str().to_owned()),
    ]);
    Some(variables)
}

fn name_and_value(text: &[u16]) -> Option<(OsString, OsString)> {
    // A name can start with `=` (`=C:`), but those aren't for others.
    let at = text.iter().position(|&c| c == u16::from(b'=')).filter(|&at| at > 0)?;
    Some((OsString::from_wide(&text[..at]), OsString::from_wide(&text[at + 1..])))
}

/// Does what this copy was started for, if that's set-up's part: the exit code.
/// It accepts exactly one fixed word and nothing beside it.
pub fn handle_setup() -> Option<u32> {
    let mut args = std::env::args_os().skip(1);
    let remove = match args.next()?.to_str()? {
        INSTALL => false,
        REMOVE => true,
        _ => return None,
    };
    if args.next().is_some() || !elevated::is_elevated() {
        return Some(Failed::Refused.code());
    }
    Some(in_new_folder(remove).map_or_else(Failed::code, |()| 0))
}

fn in_new_folder(remove: bool) -> Result<(), Failed> {
    let windows = admin_folder::windows_dir().ok_or(Failed::Folder)?;
    let name = format!("NectarLink-Mic-{:032x}", rand::random::<u128>());
    let dir = admin_folder::create(&windows, &name).map_err(|_| Failed::Folder)?;
    let result = run_driver(&dir, remove);
    let _ = std::fs::remove_dir_all(dir);
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_failure_has_a_code_of_its_own() {
        let mut seen = std::collections::HashSet::from([0]);
        for (failed, _) in Failed::NAMED {
            assert!(seen.insert(failed.code()), "{failed:?}");
            assert_eq!(Failed::from_code(failed.code()), failed);
        }
        for said in [1, 5, 1603, u16::MAX] {
            assert!(seen.insert(Failed::Setup(said).code()));
            assert_eq!(Failed::from_code(Failed::Setup(said).code()), Failed::Setup(said));
        }
        // The helper crashed.
        assert_eq!(Failed::from_code(0xC000_0005), Failed::Other(0xC000_0005));
        assert_eq!(Failed::from_code(0xC000_0005).result(), "failed");
        assert_eq!(Failed::NoPackage.result(), "download");
        assert_eq!(Failed::Changed.result(), "changed");
    }

    #[test]
    fn a_substituted_setup_package_is_never_opened() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(unpack(b"wrong file", dir.path()), Err(Failed::Changed));
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
        let setup = dir.path().join(SETUP);
        std::fs::write(&setup, b"wrong file").unwrap();
        assert_eq!(read_setup(&setup), Err(Failed::Changed));
    }

    #[test]
    fn the_setup_gets_the_pcs_environment_and_not_the_users() {
        let temp = Path::new(r"C:\Windows\NectarLink-Mic-test");
        let all = clean_environment(temp).unwrap();
        // As Command keeps them: the last one of a name counts, in any case.
        let get = |name: &str| {
            all.iter().rev().find(|(n, _)| n.eq_ignore_ascii_case(name)).map(|(_, value)| value.clone())
        };
        let windows = admin_folder::windows_dir().unwrap();
        assert_eq!(get("SystemRoot").unwrap(), windows);
        assert_eq!(get("TEMP").unwrap(), temp);
        assert_eq!(get("TMP").unwrap(), temp);
        assert!(get("PATH").unwrap().to_string_lossy().starts_with(&*windows.to_string_lossy()));
        assert!(get("ProgramFiles").is_some(), "where VB-Audio's setup installs to");
        // Only this account, or only this process, has these.
        for name in ["APPDATA", "LOCALAPPDATA", "CARGO_MANIFEST_DIR"] {
            assert_eq!(get(name), None, "{name}");
        }
        // Windows names its own there.
        assert_ne!(get("USERPROFILE"), std::env::var_os("USERPROFILE"));
    }

    #[test]
    fn variables_are_read_as_name_and_value() {
        let read = |text: &str| name_and_value(&text.encode_utf16().collect::<Vec<_>>());
        assert_eq!(read("A=b=c"), Some(("A".into(), "b=c".into())));
        assert_eq!(read("A="), Some(("A".into(), "".into())));
        assert_eq!(read("=C:=C:\\"), None);
        assert_eq!(read("nothing"), None);
    }

    #[test]
    #[ignore = "requires the separately distributed VB-Audio package"]
    fn reviewed_package_extracts_without_running_the_installer() {
        let dir = tempfile::tempdir().unwrap();
        let package = std::env::var_os("NECTARLINK_MIC_PACKAGE").unwrap();
        let bytes = std::fs::read(Path::new(&package).join("VB-CABLE/VBCABLE_Driver_Pack46.zip")).unwrap();
        unpack(&bytes, dir.path()).unwrap();
        assert!(read_setup(&dir.path().join(SETUP)).is_ok());
        assert!(read_setup(&dir.path().join("VBCABLE_Setup.exe")).is_err());
        assert!(dir.path().join("vbaudio_cable64_win10.cat").is_file());
    }
}
