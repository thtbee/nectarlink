// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Each account's "off" for updates that install by themselves.
//!
//! The update task installs for every account on the PC, so one account
//! turning automatic installs off keeps the task from installing for all of
//! them, until that account turns them on again or an administrator lifts
//! it. Each account says so with a subkey of its own under
//! `HKLM\Software\Nectarlink\UpdateOff`: a marker named `off-<random>`,
//! owned by that account, which only it, SYSTEM and administrators may
//! delete. The task installs nothing while any marker is there.
//!
//! The installer sets the key up (with [`SET_UP_ARG`]): owned by
//! administrators, and everyone else may only read it and add subkeys.
//! Deleting or renaming a subkey takes rights on that subkey itself, which
//! only its maker (and SYSTEM and administrators) get. Only administrators
//! can create keys under `HKLM\Software\Nectarlink`, so nobody can make this
//! one first. A key that isn't set up this way isn't trusted: markers
//! aren't written to it, and the task installs nothing (updates then ask for
//! an administrator, as they do without the task).

#![allow(unsafe_code)]

use windows::{
    Win32::{
        Foundation::{ERROR_NONE_MAPPED, ERROR_SUCCESS, HANDLE, HLOCAL, LocalFree},
        Security::{
            ACCESS_ALLOWED_ACE, ACE_HEADER, ACL,
            Authorization::{
                ConvertStringSecurityDescriptorToSecurityDescriptorW, ConvertStringSidToSidW,
                GetSecurityInfo, SDDL_REVISION_1, SE_REGISTRY_KEY,
            },
            DACL_SECURITY_INFORMATION, GetAce, LookupAccountSidW, OWNER_SECURITY_INFORMATION,
            PSECURITY_DESCRIPTOR, PSID, SECURITY_ATTRIBUTES, SID_NAME_USE,
        },
        System::Registry::{
            HKEY, HKEY_LOCAL_MACHINE, KEY_CREATE_SUB_KEY, KEY_READ, REG_CREATE_KEY_DISPOSITION,
            REG_CREATED_NEW_KEY, REG_OPENED_EXISTING_KEY, REG_OPTION_NON_VOLATILE, REG_SAM_FLAGS,
            RegCloseKey, RegCreateKeyExW, RegDeleteKeyW, RegEnumKeyExW, RegOpenKeyExW, RegSetKeySecurity,
        },
    },
    core::{HSTRING, PCWSTR, PWSTR},
};

use super::permissions::{Ace, sid_string};

/// The key, under `HKEY_LOCAL_MACHINE`.
pub const KEY: &str = r"Software\Nectarlink\UpdateOff";
/// What the installer runs, with administrator rights, to set up [`KEY`].
pub const SET_UP_ARG: &str = "--set-up-update-choices";

const PREFIX: &str = "off-";
/// Random hex digits after [`PREFIX`].
const NAME_DIGITS: usize = 16;

const READ_CONTROL: u32 = 0x0002_0000;
const WRITE_DAC: u32 = 0x0004_0000;
const WRITE_OWNER: u32 = 0x0008_0000;
/// All an account may do with [`KEY`] itself: read it and add a subkey.
/// Never set a value (which with adding a subkey would let it rename the
/// key), delete it, or change its permissions.
const USERS_MAY: u32 = KEY_READ.0 | KEY_CREATE_SUB_KEY.0;

const ACCESS_ALLOWED_ACE_TYPE: u8 = 0;
const ACCESS_DENIED_ACE_TYPE: u8 = 1;
const INHERIT_ONLY_ACE: u8 = 0x08;
const ADMINISTRATORS: &str = "S-1-5-32-544";
/// SYSTEM and Administrators.
const TRUSTED: [&str; 2] = ["S-1-5-18", ADMINISTRATORS];
/// Users, Authenticated Users and Interactive: one of them must be allowed to
/// add a subkey, or an account's "off" couldn't be recorded.
const EVERY_ACCOUNT: [&str; 3] = ["S-1-5-32-545", "S-1-5-11", "S-1-5-4"];

/// [`KEY`]'s permissions, owned by `owner` (`BA` when set up): SYSTEM and
/// administrators may do anything with it and what's in it, users may read
/// it and add subkeys, and a subkey's maker gets full control of it (each
/// marker also says so itself, [`marker_sddl`]). Nothing is inherited.
fn key_sddl(owner: &str) -> String {
    format!("O:{owner}D:P(A;CI;KA;;;SY)(A;CI;KA;;;BA)(A;;0x{USERS_MAY:x};;;BU)(A;CIIO;KA;;;CO)")
}

/// Whether `name` is a marker's name: `off-` and 16 lowercase hex digits.
pub fn is_marker_name(name: &str) -> bool {
    name.strip_prefix(PREFIX).is_some_and(|rest| {
        rest.len() == NAME_DIGITS && rest.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    })
}

/// Whether `sid` reads as a security identifier (`S-1-5-21-...`), so it can
/// go into a security descriptor string as it is.
pub fn is_sid(sid: &str) -> bool {
    sid.strip_prefix("S-1-").is_some_and(|rest| {
        !rest.is_empty()
            && rest
                .split('-')
                .all(|part| !part.is_empty() && part.len() <= 10 && part.bytes().all(|b| b.is_ascii_digit()))
    })
}

/// A marker's permissions: owned by `sid`; SYSTEM, administrators and `sid`
/// get full control, nobody else anything, and nothing is inherited.
pub fn marker_sddl(sid: &str) -> Option<String> {
    is_sid(sid).then(|| format!("O:{sid}D:P(A;;KA;;;SY)(A;;KA;;;BA)(A;;KA;;;{sid})"))
}

/// Whether a key with this owner and these permissions keeps every
/// account's marker until its maker or an administrator deletes it, and lets
/// every account add one: owned by SYSTEM or administrators, nobody else
/// allowed more than [`USERS_MAY`] on the key itself, and every account
/// allowed to add a subkey. Inherit-only entries only shape new subkeys,
/// which markers set for themselves; deny entries only take rights away.
/// Any other kind of entry counts against.
pub fn is_trusted_acl(owner: &str, aces: &[Ace]) -> bool {
    let applies = |ace: &Ace| ace.flags & INHERIT_ONLY_ACE == 0;
    TRUSTED.contains(&owner)
        && aces.iter().all(|ace| match ace.kind {
            ACCESS_DENIED_ACE_TYPE => true,
            _ if !applies(ace) => true,
            ACCESS_ALLOWED_ACE_TYPE => TRUSTED.contains(&ace.sid.as_str()) || ace.mask & !USERS_MAY == 0,
            _ => false,
        })
        && aces.iter().any(|ace| {
            ace.kind == ACCESS_ALLOWED_ACE_TYPE
                && applies(ace)
                && EVERY_ACCOUNT.contains(&ace.sid.as_str())
                && ace.mask & KEY_CREATE_SUB_KEY.0 != 0
        })
}

/// One marker, and its owner when it could be read (not for other
/// accounts' markers, whose permissions only they can read).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Marker {
    pub name: String,
    pub owner: Option<String>,
}

/// What an account's choice changes: which of its own markers to delete,
/// and whether to add one. Only ever its own: another account's marker
/// stays, whatever this account chose.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plan {
    pub add: bool,
    pub remove: Vec<String>,
}

/// The plan for account `me`: `off` keeps one marker of its own (adding one
/// when it has none); on deletes every one it owns.
pub fn plan(markers: &[Marker], me: &str, off: bool) -> Plan {
    let mine: Vec<String> =
        markers.iter().filter(|m| m.owner.as_deref() == Some(me)).map(|m| m.name.clone()).collect();
    if off { Plan { add: mine.is_empty(), remove: Vec::new() } } else { Plan { add: false, remove: mine } }
}

/// What the task goes by.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct State {
    /// [`KEY`] is there and set up as [`is_trusted_acl`] says.
    pub trusted: bool,
    /// Some account has a marker in it.
    pub anyone_off: bool,
}

/// [`State`] on this PC.
pub fn state() -> State {
    state_at(HKEY_LOCAL_MACHINE, KEY)
}

/// Records this account's choice on this PC: `off` adds its marker (once),
/// on deletes its own. Fails when [`KEY`] isn't there or isn't trusted.
pub fn set_mine(off: bool) -> std::io::Result<()> {
    let sid = super::current_user_sid().ok_or_else(|| std::io::Error::other("no account"))?;
    set_at(HKEY_LOCAL_MACHINE, KEY, &sid, off)
}

/// Whether [`KEY`] is there at all (the installer sets it up only where the
/// update task is). An account's own copy has no choice to share.
pub fn is_set_up() -> bool {
    !super::scope::only_me() && Key::open(HKEY_LOCAL_MACHINE, KEY, KEY_READ.0).is_some()
}

/// The installer's step ([`SET_UP_ARG`], with administrator rights): makes
/// [`KEY`] with its permissions, or gives an existing one them again, keeping
/// the markers in it, except those of accounts that are gone: nobody could
/// turn their updates on again.
pub fn set_up() -> Result<(), String> {
    set_up_key(KEY)
}

/// [`set_up`] for the key at `path`, which holds markers of the same kind.
pub(super) fn set_up_key(path: &str) -> Result<(), String> {
    set_up_at(HKEY_LOCAL_MACHINE, path, "BA")?;
    if let Some(key) = Key::open(HKEY_LOCAL_MACHINE, path, KEY_READ.0) {
        clear_gone(&key, account_is_gone);
    }
    Ok(())
}

/// Whether an account other than this one keeps updates from installing by
/// themselves here.
pub fn another_account_off() -> bool {
    if super::scope::only_me() {
        return false;
    }
    let Some(me) = super::current_user_sid() else { return false };
    Key::open(HKEY_LOCAL_MACHINE, KEY, KEY_READ.0).is_some_and(|key| has_others(&read_markers(&key), &me))
}

/// Whether an account other than `me` has a marker in the key at `path`. Not one that anybody could
/// have put there: a key that isn't set up says nothing.
pub(super) fn others_at(root: HKEY, path: &str, me: &str) -> bool {
    Key::open(root, path, KEY_READ.0)
        .is_some_and(|key| is_trusted_key(&key) && has_others(&read_markers(&key), me))
}

/// Whether the key at `path` is there at all.
pub(super) fn is_there(root: HKEY, path: &str) -> bool {
    Key::open(root, path, KEY_READ.0).is_some()
}

/// The names of the keys in the one at `path`.
pub(super) fn names_in(root: HKEY, path: &str) -> Vec<String> {
    Key::open(root, path, KEY_READ.0).map(|key| key.subkeys()).unwrap_or_default()
}

/// Adds a marker of the administrators' to the key at `path`: to every account it's another's.
/// With administrator rights.
pub(super) fn add_administrators_marker(root: HKEY, path: &str) -> Result<(), String> {
    let key = Key::open(root, path, KEY_READ.0 | KEY_CREATE_SUB_KEY.0)
        .ok_or_else(|| format!("{path} can't be opened"))?;
    create_marker(&key, ADMINISTRATORS).map(drop)
}

/// Whether a marker isn't `me`'s: one whose owner can't be read is another's.
fn has_others(markers: &[Marker], me: &str) -> bool {
    markers.iter().any(|marker| marker.owner.as_deref() != Some(me))
}

/// Whether Windows says no account has `sid` any more. Any other answer, such
/// as a domain that can't be reached, isn't one. A work account from the cloud
/// (`S-1-12-1-…`) is never taken for gone: its name may only be known online.
fn account_is_gone(sid: &str) -> bool {
    if sid.starts_with("S-1-12-") {
        return false;
    }
    let mut raw = PSID::default();
    // SAFETY: a valid wide string and out pointer; the SID is freed below.
    if unsafe { ConvertStringSidToSidW(&HSTRING::from(sid), &mut raw) }.is_err() {
        return false;
    }
    let (mut name, mut domain, mut kind) = (0u32, 0u32, SID_NAME_USE::default());
    // SAFETY: `raw` is a valid SID; with no buffers, only the sizes are written.
    let found =
        unsafe { LookupAccountSidW(PCWSTR::null(), raw, None, &mut name, None, &mut domain, &mut kind) };
    // SAFETY: allocated by ConvertStringSidToSidW with LocalAlloc.
    let _ = unsafe { LocalFree(Some(HLOCAL(raw.0))) };
    found.is_err_and(|e| e.code() == ERROR_NONE_MAPPED.to_hresult())
}

/// Deletes the markers whose owner is `gone`; one whose owner can't be read stays.
fn clear_gone(key: &Key, gone: impl Fn(&str) -> bool) {
    for marker in read_markers(key) {
        if marker.owner.as_deref().is_some_and(&gone) {
            // SAFETY: a live key and a valid wide string.
            let _ = unsafe { RegDeleteKeyW(key.0, &HSTRING::from(marker.name.as_str())) };
        }
    }
}

/// An open registry key, closed when dropped.
struct Key(HKEY);

impl Drop for Key {
    fn drop(&mut self) {
        // SAFETY: a key this program opened, closed once.
        let _ = unsafe { RegCloseKey(self.0) };
    }
}

impl Key {
    fn open(parent: HKEY, path: &str, access: u32) -> Option<Key> {
        let mut key = HKEY::default();
        // SAFETY: a valid out pointer; the key is owned by the result.
        let status =
            unsafe { RegOpenKeyExW(parent, &HSTRING::from(path), Some(0), REG_SAM_FLAGS(access), &mut key) };
        (status == ERROR_SUCCESS).then_some(Key(key))
    }

    /// Creates `path` under `parent` with the permissions in `sddl` (which
    /// apply only when it's new). Returns the key and whether it's new.
    fn create(parent: HKEY, path: &str, sddl: &str, access: u32) -> Result<(Key, bool), String> {
        let descriptor = Descriptor::from_sddl(sddl)?;
        let attributes = SECURITY_ATTRIBUTES {
            nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: descriptor.0.0,
            bInheritHandle: false.into(),
        };
        let mut key = HKEY::default();
        let mut disposition = REG_CREATE_KEY_DISPOSITION::default();
        // SAFETY: `attributes`, the descriptor and the path outlive the call;
        // the key is owned by the result.
        let status = unsafe {
            RegCreateKeyExW(
                parent,
                &HSTRING::from(path),
                Some(0),
                PCWSTR::null(),
                REG_OPTION_NON_VOLATILE,
                REG_SAM_FLAGS(access),
                Some(&attributes),
                &mut key,
                Some(&mut disposition),
            )
        };
        if status != ERROR_SUCCESS {
            return Err(format!("RegCreateKeyExW({path}): {}", status.0));
        }
        let key = Key(key);
        if disposition == REG_CREATED_NEW_KEY {
            Ok((key, true))
        } else if disposition == REG_OPENED_EXISTING_KEY {
            Ok((key, false))
        } else {
            Err(format!("RegCreateKeyExW({path}): unexpected result"))
        }
    }

    /// The key's owner and permissions, as SID strings. `None` when they
    /// can't be read, or there are no permissions at all (anyone may do
    /// anything).
    fn security(&self) -> Option<(String, Vec<Ace>)> {
        let mut owner = PSID::default();
        let mut dacl: *mut ACL = std::ptr::null_mut();
        let mut sd = PSECURITY_DESCRIPTOR::default();
        // SAFETY: the out-pointers live across the call; `sd` owns what the
        // others point into and is freed below.
        let status = unsafe {
            GetSecurityInfo(
                HANDLE(self.0.0),
                SE_REGISTRY_KEY,
                OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION,
                Some(&mut owner),
                None,
                Some(&mut dacl),
                None,
                Some(&mut sd),
            )
        };
        if status != ERROR_SUCCESS {
            return None;
        }
        let result = if dacl.is_null() { None } else { sid_string(owner).zip(read_aces(dacl)) };
        // SAFETY: allocated by GetSecurityInfo with LocalAlloc.
        let _ = unsafe { LocalFree(Some(HLOCAL(sd.0))) };
        result
    }

    /// The names of the subkeys.
    fn subkeys(&self) -> Vec<String> {
        let mut names = Vec::new();
        for index in 0u32.. {
            // Registry key names are at most 255 characters.
            let mut buf = [0u16; 256];
            let mut len = buf.len() as u32;
            // SAFETY: `buf` holds `len` characters.
            let status = unsafe {
                RegEnumKeyExW(self.0, index, Some(PWSTR(buf.as_mut_ptr())), &mut len, None, None, None, None)
            };
            // ERROR_NO_MORE_ITEMS at the end.
            if status != ERROR_SUCCESS {
                break;
            }
            names.push(String::from_utf16_lossy(&buf[..len as usize]));
        }
        names
    }

    fn markers(&self) -> impl Iterator<Item = String> {
        self.subkeys().into_iter().filter(|name| is_marker_name(name))
    }
}

/// A security descriptor from a string, freed when dropped.
struct Descriptor(PSECURITY_DESCRIPTOR);

impl Descriptor {
    fn from_sddl(sddl: &str) -> Result<Descriptor, String> {
        let mut descriptor = PSECURITY_DESCRIPTOR::default();
        // SAFETY: a valid out pointer; freed in Drop.
        unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                &HSTRING::from(sddl),
                SDDL_REVISION_1,
                &mut descriptor,
                None,
            )
        }
        .map_err(|e| e.message())?;
        Ok(Descriptor(descriptor))
    }
}

impl Drop for Descriptor {
    fn drop(&mut self) {
        // SAFETY: allocated by ConvertStringSecurityDescriptorToSecurityDescriptorW.
        let _ = unsafe { LocalFree(Some(HLOCAL(self.0.0))) };
    }
}

/// The entries of an access list. Allowed and denied entries keep their
/// SID; any other kind is kept without one (and is never trusted).
fn read_aces(dacl: *mut ACL) -> Option<Vec<Ace>> {
    // SAFETY: `dacl` points to a valid ACL.
    let count = unsafe { (*dacl).AceCount };
    let mut aces = Vec::with_capacity(usize::from(count));
    for index in 0..u32::from(count) {
        let mut raw = std::ptr::null_mut();
        // SAFETY: `index` is below the ACL's count; `raw` points into the ACL.
        unsafe { GetAce(dacl, index, &mut raw) }.ok()?;
        // SAFETY: every ACE starts with a header.
        let header = unsafe { *(raw as *const ACE_HEADER) };
        let ace = if matches!(header.AceType, ACCESS_ALLOWED_ACE_TYPE | ACCESS_DENIED_ACE_TYPE) {
            // Allowed and denied entries share this layout.
            let entry = raw as *const ACCESS_ALLOWED_ACE;
            // SAFETY: the type says it has this layout.
            let (mask, sid) =
                unsafe { ((*entry).Mask, PSID(std::ptr::addr_of!((*entry).SidStart) as *mut _)) };
            Ace { kind: header.AceType, flags: header.AceFlags, sid: sid_string(sid)?, mask }
        } else {
            Ace { kind: header.AceType, flags: header.AceFlags, sid: String::new(), mask: 0 }
        };
        aces.push(ace);
    }
    Some(aces)
}

fn is_trusted_key(key: &Key) -> bool {
    key.security().is_some_and(|(owner, aces)| is_trusted_acl(&owner, &aces))
}

fn state_at(root: HKEY, path: &str) -> State {
    match Key::open(root, path, KEY_READ.0) {
        Some(key) => State { trusted: is_trusted_key(&key), anyone_off: key.markers().next().is_some() },
        None => State { trusted: false, anyone_off: false },
    }
}

pub(super) fn set_at(root: HKEY, path: &str, sid: &str, off: bool) -> std::io::Result<()> {
    let key = Key::open(root, path, KEY_READ.0 | KEY_CREATE_SUB_KEY.0)
        .ok_or_else(|| std::io::Error::other("no key for update choices"))?;
    if !is_trusted_key(&key) {
        return Err(std::io::Error::other("the key for update choices isn't set up"));
    }
    apply(&key, sid, off)
}

/// The markers in `key`, each with its owner when that can be read.
fn read_markers(key: &Key) -> Vec<Marker> {
    key.markers()
        .map(|name| {
            let owner =
                Key::open(key.0, &name, READ_CONTROL).and_then(|m| m.security()).map(|(owner, _)| owner);
            Marker { name, owner }
        })
        .collect()
}

fn apply(key: &Key, sid: &str, off: bool) -> std::io::Result<()> {
    let plan = plan(&read_markers(key), sid, off);
    for name in &plan.remove {
        // SAFETY: a live key and a valid wide string.
        let status = unsafe { RegDeleteKeyW(key.0, &HSTRING::from(name.as_str())) };
        if status != ERROR_SUCCESS {
            return Err(std::io::Error::other(format!("RegDeleteKeyW({name}): {}", status.0)));
        }
    }
    if plan.add {
        create_marker(key, sid).map_err(std::io::Error::other)?;
    }
    Ok(())
}

/// Adds a new marker owned by `sid` ([`marker_sddl`]) under a random name,
/// never taking one already there, and checks its owner afterwards.
fn create_marker(parent: &Key, sid: &str) -> Result<String, String> {
    let sddl = marker_sddl(sid).ok_or("not an account")?;
    let mut random = [0u8; NAME_DIGITS / 2];
    if !super::secure_random(&mut random) {
        return Err("no secure random source".into());
    }
    let name = format!("{PREFIX}{}", random.iter().map(|b| format!("{b:02x}")).collect::<String>());
    let (marker, new) = Key::create(parent.0, &name, &sddl, KEY_READ.0)?;
    // One already there is someone else's, whatever it lets this account do.
    if !new {
        return Err(format!("{name} was already there"));
    }
    if marker.security().map(|(owner, _)| owner).as_deref() != Some(sid) {
        drop(marker);
        // SAFETY: a live key and a valid wide string.
        let _ = unsafe { RegDeleteKeyW(parent.0, &HSTRING::from(name.as_str())) };
        return Err(format!("{name} didn't get its owner"));
    }
    Ok(name)
}

fn set_up_at(root: HKEY, path: &str, owner: &str) -> Result<(), String> {
    let sddl = key_sddl(owner);
    let (_, new) = Key::create(root, path, &sddl, KEY_READ.0)?;
    if new {
        return Ok(());
    }
    let key =
        Key::open(root, path, WRITE_DAC | WRITE_OWNER).ok_or_else(|| format!("{path} can't be changed"))?;
    let descriptor = Descriptor::from_sddl(&sddl)?;
    // SAFETY: a live key opened with WRITE_DAC and WRITE_OWNER, and a valid descriptor.
    let status = unsafe {
        RegSetKeySecurity(key.0, OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION, descriptor.0)
    };
    if status != ERROR_SUCCESS {
        return Err(format!("RegSetKeySecurity({path}): {}", status.0));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::System::Registry::{HKEY_CURRENT_USER, RegDeleteTreeW};

    const ME: &str = "S-1-5-21-1-2-3-1001";
    const OTHER: &str = "S-1-5-21-1-2-3-1002";
    const SYSTEM: &str = "S-1-5-18";
    const ADMINS: &str = "S-1-5-32-544";
    const USERS: &str = "S-1-5-32-545";
    const CREATOR_OWNER: &str = "S-1-3-0";
    const CI: u8 = 0x02;
    const CI_IO: u8 = 0x0A;
    const INHERITED: u8 = 0x10;
    const KEY_ALL: u32 = 0x000F_003F;

    fn ace(sid: &str, flags: u8, mask: u32) -> Ace {
        Ace { kind: ACCESS_ALLOWED_ACE_TYPE, flags, sid: sid.into(), mask }
    }

    fn marker(name: &str, owner: Option<&str>) -> Marker {
        Marker { name: name.into(), owner: owner.map(Into::into) }
    }

    /// What [`key_sddl`] gives the key.
    fn set_up_key() -> Vec<Ace> {
        vec![
            ace(SYSTEM, CI, KEY_ALL),
            ace(ADMINS, CI, KEY_ALL),
            ace(USERS, 0, USERS_MAY),
            ace(CREATOR_OWNER, CI_IO, KEY_ALL),
        ]
    }

    fn me() -> String {
        crate::win::current_user_sid().expect("an account")
    }

    /// A key under HKCU for one test, deleted afterwards.
    struct TestKey(String);

    impl TestKey {
        fn new(test: &str) -> TestKey {
            let key = TestKey(format!(r"Software\NectarlinkTest_UpdateOff_{test}_{}", std::process::id()));
            key.delete();
            key
        }

        /// Gives this account full control again first (as its owner it
        /// may), since the key's own permissions don't let it delete it.
        fn delete(&self) {
            if let Some(key) = Key::open(HKEY_CURRENT_USER, &self.0, WRITE_DAC) {
                let mine = Descriptor::from_sddl(&format!("D:P(A;CI;KA;;;{})", me())).unwrap();
                // SAFETY: a live key opened with WRITE_DAC, and a valid descriptor.
                let _ = unsafe { RegSetKeySecurity(key.0, DACL_SECURITY_INFORMATION, mine.0) };
            }
            // SAFETY: a valid wide string.
            let _ = unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, &HSTRING::from(self.0.as_str())) };
        }
    }

    impl Drop for TestKey {
        fn drop(&mut self) {
            self.delete();
        }
    }

    #[test]
    fn only_marker_names_count() {
        assert!(is_marker_name("off-0123456789abcdef"));
        for name in [
            "off-",
            "off-0123456789ABCDEF",
            "off-0123456789abcde",
            "off-0123456789abcdef0",
            "off-0123456789abcdeg",
            "on-0123456789abcdef",
            "off-0123456789abcdef.x",
            "",
        ] {
            assert!(!is_marker_name(name), "{name}");
        }
    }

    #[test]
    fn only_account_sids_go_into_a_descriptor() {
        assert!(is_sid(ME));
        assert!(is_sid(SYSTEM));
        for text in ["", "S-1-", "S-1-5-", "S-1-5--21", "S-1-5-21)(A;;KA;;;WD", "s-1-5-18", "S-1-5-18 ", "WD"]
        {
            assert!(!is_sid(text), "{text}");
            assert_eq!(marker_sddl(text), None, "{text}");
        }
        assert_eq!(
            marker_sddl(ME).as_deref(),
            Some("O:S-1-5-21-1-2-3-1001D:P(A;;KA;;;SY)(A;;KA;;;BA)(A;;KA;;;S-1-5-21-1-2-3-1001)")
        );
        assert_eq!(key_sddl("BA"), "O:BAD:P(A;CI;KA;;;SY)(A;CI;KA;;;BA)(A;;0x2001d;;;BU)(A;CIIO;KA;;;CO)");
    }

    #[test]
    fn turning_off_adds_one_marker_of_ones_own() {
        assert_eq!(plan(&[], ME, true), Plan { add: true, remove: vec![] });
        // Another account's marker isn't this account's "off".
        let theirs = [marker("off-1111111111111111", Some(OTHER)), marker("off-2222222222222222", None)];
        assert_eq!(plan(&theirs, ME, true), Plan { add: true, remove: vec![] });
        let mine = [marker("off-1111111111111111", Some(OTHER)), marker("off-3333333333333333", Some(ME))];
        assert_eq!(plan(&mine, ME, true), Plan { add: false, remove: vec![] });
    }

    #[test]
    fn turning_on_deletes_only_ones_own_markers() {
        let markers = [
            marker("off-1111111111111111", Some(OTHER)),
            marker("off-2222222222222222", None),
            marker("off-3333333333333333", Some(ME)),
            marker("off-4444444444444444", Some(ME)),
            marker("off-5555555555555555", Some(ADMINS)),
        ];
        assert_eq!(
            plan(&markers, ME, false),
            Plan { add: false, remove: vec!["off-3333333333333333".into(), "off-4444444444444444".into()] }
        );
        assert_eq!(plan(&markers[..3], OTHER, false).remove, vec!["off-1111111111111111".to_owned()]);
    }

    #[test]
    fn the_set_up_key_is_trusted() {
        assert!(is_trusted_acl(ADMINS, &set_up_key()));
        assert!(is_trusted_acl(SYSTEM, &set_up_key()));
        // Read-only entries that came down from the key above don't matter.
        let mut inherited = set_up_key();
        inherited.push(ace(USERS, CI | INHERITED, KEY_READ.0));
        inherited.push(ace("S-1-15-2-1", CI | INHERITED, KEY_READ.0));
        assert!(is_trusted_acl(ADMINS, &inherited));
    }

    #[test]
    fn a_key_where_markers_could_go_or_not_be_made_is_not_trusted() {
        // Owned by an account: it could change the permissions.
        assert!(!is_trusted_acl(ME, &set_up_key()));
        for extra in [
            0x0001_0000, // delete
            WRITE_DAC,
            WRITE_OWNER,
            0x0000_0002, // set a value: with adding a subkey, rename the key
            0x0000_0020, // create a link
            0x1000_0000, // generic all
            0x4000_0000, // generic write
        ] {
            let mut more = set_up_key();
            more[2].mask |= extra;
            assert!(!is_trusted_acl(ADMINS, &more), "{extra:#x}");
        }
        // Creator owner applied to the key itself.
        let mut creator = set_up_key();
        creator[3].flags = CI;
        assert!(!is_trusted_acl(ADMINS, &creator));
        // Nobody may add a marker: an "off" couldn't be recorded.
        let mut read_only = set_up_key();
        read_only[2].mask = KEY_READ.0;
        assert!(!is_trusted_acl(ADMINS, &read_only));
        // Adding a subkey only below the key, not in it.
        let mut below = set_up_key();
        below[2].flags = CI_IO;
        assert!(!is_trusted_acl(ADMINS, &below));
        // An entry of a kind this doesn't read.
        let mut odd = set_up_key();
        odd.push(Ace { kind: 9, flags: 0, sid: String::new(), mask: 0 });
        assert!(!is_trusted_acl(ADMINS, &odd));
        // A deny entry is fine.
        let mut denied = set_up_key();
        denied.push(Ace { kind: ACCESS_DENIED_ACE_TYPE, flags: 0, sid: OTHER.into(), mask: KEY_ALL });
        assert!(is_trusted_acl(ADMINS, &denied));
    }

    /// The key's owner and entries, read back from the registry.
    fn read_back(path: &str) -> (String, Vec<(String, u8, u32)>) {
        let key = Key::open(HKEY_CURRENT_USER, path, KEY_READ.0).unwrap();
        let (owner, aces) = key.security().unwrap();
        (owner, aces.into_iter().map(|a| (a.sid, a.flags, a.mask)).collect())
    }

    #[test]
    fn set_up_gives_the_key_its_permissions_again() {
        let test = TestKey::new("setup");
        let me = me();
        // Owned by this account here: only an administrator can make
        // administrators the owner.
        set_up_at(HKEY_CURRENT_USER, &test.0, &me).unwrap();
        let expected = (
            me.clone(),
            vec![
                (SYSTEM.to_owned(), CI, KEY_ALL),
                (ADMINS.to_owned(), CI, KEY_ALL),
                (USERS.to_owned(), 0, USERS_MAY),
                (CREATOR_OWNER.to_owned(), CI_IO, KEY_ALL),
            ],
        );
        assert_eq!(read_back(&test.0), expected);
        let (_, aces) = Key::open(HKEY_CURRENT_USER, &test.0, KEY_READ.0).unwrap().security().unwrap();
        assert!(is_trusted_acl(ADMINS, &aces), "{aces:?}");
        // Changed, then set up again: as it was, with its markers kept.
        let key = Key::open(HKEY_CURRENT_USER, &test.0, KEY_READ.0 | KEY_CREATE_SUB_KEY.0).unwrap();
        let name = create_marker(&key, &me).unwrap();
        let loose = Descriptor::from_sddl("D:P(A;;KA;;;WD)").unwrap();
        let writable = Key::open(HKEY_CURRENT_USER, &test.0, WRITE_DAC).unwrap();
        // SAFETY: a live key opened with WRITE_DAC, and a valid descriptor.
        let status = unsafe { RegSetKeySecurity(writable.0, DACL_SECURITY_INFORMATION, loose.0) };
        assert_eq!(status, ERROR_SUCCESS);
        assert_ne!(read_back(&test.0), expected);
        set_up_at(HKEY_CURRENT_USER, &test.0, &me).unwrap();
        assert_eq!(read_back(&test.0), expected);
        assert_eq!(key.markers().collect::<Vec<_>>(), vec![name]);
    }

    #[test]
    fn a_marker_belongs_to_its_account_alone() {
        let test = TestKey::new("marker");
        let me = me();
        set_up_at(HKEY_CURRENT_USER, &test.0, &me).unwrap();
        let key = Key::open(HKEY_CURRENT_USER, &test.0, KEY_READ.0 | KEY_CREATE_SUB_KEY.0).unwrap();
        let name = create_marker(&key, &me).unwrap();
        assert!(is_marker_name(&name));
        let (owner, aces) = Key::open(key.0, &name, READ_CONTROL).unwrap().security().unwrap();
        assert_eq!(owner, me);
        // Exactly these three, set on the marker itself and none inherited.
        let mut granted: Vec<(String, u8, u32)> =
            aces.into_iter().map(|a| (a.sid, a.flags, a.mask)).collect();
        granted.sort();
        let mut expected =
            vec![(SYSTEM.to_owned(), 0, KEY_ALL), (ADMINS.to_owned(), 0, KEY_ALL), (me.clone(), 0, KEY_ALL)];
        expected.sort();
        assert_eq!(granted, expected);
    }

    #[test]
    fn off_then_on_adds_and_deletes_this_accounts_marker() {
        let test = TestKey::new("apply");
        let me = me();
        set_up_at(HKEY_CURRENT_USER, &test.0, &me).unwrap();
        let key = Key::open(HKEY_CURRENT_USER, &test.0, KEY_READ.0 | KEY_CREATE_SUB_KEY.0).unwrap();
        let state = || state_at(HKEY_CURRENT_USER, &test.0);
        // Owned by this account here, so not trusted, but it says what's in it.
        assert_eq!(state(), State { trusted: false, anyone_off: false });
        Key::create(key.0, "not-a-marker", &marker_sddl(&me).unwrap(), KEY_READ.0).unwrap();
        assert!(!state().anyone_off, "only subkeys with a marker's name count");
        apply(&key, &me, true).unwrap();
        apply(&key, &me, true).unwrap();
        assert_eq!(key.markers().count(), 1, "one marker, however often it's turned off");
        assert!(state().anyone_off);
        apply(&key, &me, false).unwrap();
        assert!(!state().anyone_off);
        assert_eq!(key.subkeys(), vec!["not-a-marker".to_owned()], "other subkeys stay");
    }

    #[test]
    fn only_markers_of_accounts_that_are_gone_are_cleared() {
        let test = TestKey::new("gone");
        let me = me();
        set_up_at(HKEY_CURRENT_USER, &test.0, &me).unwrap();
        let key = Key::open(HKEY_CURRENT_USER, &test.0, KEY_READ.0 | KEY_CREATE_SUB_KEY.0).unwrap();
        create_marker(&key, &me).unwrap();
        clear_gone(&key, |_| false);
        assert_eq!(key.markers().count(), 1);
        clear_gone(&key, |sid| sid == me);
        assert_eq!(key.markers().count(), 0);
        assert!(!account_is_gone(&me));
        assert!(!account_is_gone("not an account"));
        assert!(!account_is_gone("S-1-12-1-1-2-3-4"));
        // Of this PC's own accounts, one that was never made.
        let (machine, _) = me.rsplit_once('-').unwrap();
        assert!(account_is_gone(&format!("{machine}-4294967290")));
    }

    #[test]
    fn another_accounts_marker_is_told_apart_from_ones_own() {
        assert!(!has_others(&[], ME));
        assert!(!has_others(&[marker("off-1111111111111111", Some(ME))], ME));
        assert!(has_others(&[marker("off-1111111111111111", Some(OTHER))], ME));
        assert!(has_others(&[marker("off-1111111111111111", None)], ME));
        // The administrators' stays, whatever an account chooses.
        let theirs = [marker("off-1111111111111111", Some(ADMINISTRATORS))];
        assert!(has_others(&theirs, ME) && plan(&theirs, ME, false).remove.is_empty());
        assert!(!account_is_gone(ADMINISTRATORS));
    }

    #[test]
    fn markers_in_a_key_that_isnt_set_up_keep_nothing_for_others() {
        let test = TestKey::new("others");
        let me = me();
        assert!(!others_at(HKEY_CURRENT_USER, &test.0, OTHER));
        set_up_at(HKEY_CURRENT_USER, &test.0, &me).unwrap();
        let key = Key::open(HKEY_CURRENT_USER, &test.0, KEY_READ.0 | KEY_CREATE_SUB_KEY.0).unwrap();
        create_marker(&key, &me).unwrap();
        // It's another's for them, but this account owns the key here, not administrators.
        assert!(has_others(&read_markers(&key), OTHER));
        assert!(!others_at(HKEY_CURRENT_USER, &test.0, OTHER));
    }

    #[test]
    fn a_missing_or_untrusted_key_gets_no_marker() {
        let test = TestKey::new("untrusted");
        let me = me();
        assert_eq!(state_at(HKEY_CURRENT_USER, &test.0), State { trusted: false, anyone_off: false });
        assert!(set_at(HKEY_CURRENT_USER, &test.0, &me, true).is_err());
        // Owned by this account, not administrators.
        set_up_at(HKEY_CURRENT_USER, &test.0, &me).unwrap();
        assert!(set_at(HKEY_CURRENT_USER, &test.0, &me, true).is_err());
        assert!(!state_at(HKEY_CURRENT_USER, &test.0).anyone_off);
    }
}
