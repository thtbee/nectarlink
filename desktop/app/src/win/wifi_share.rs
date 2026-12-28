// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Sharing a Wi-Fi network on Windows (crate::wifi_share): the saved ones, one's password, and
//! adding one. Through the Native Wifi API, never `netsh`, whose use for passwords security
//! programs take for theft.
//!
//! By default Windows gives a saved password to administrators only. So this program starts
//! itself as one for a single read (Windows asks the user), and gets the password over a pipe
//! made for it: never through a file, the command line or an exit code. That program reads the
//! one network it's told, only for this very program, and ends.

#![allow(unsafe_code)]

use std::{
    io::{Read, Write},
    os::windows::{fs::OpenOptionsExt, io::AsRawHandle},
    path::PathBuf,
    sync::Mutex,
    time::{Duration, Instant},
};

use nectarlink_core::{WifiNetwork, WifiSecurity, Zeroizing};
use nectarlink_desktop_logic::wifi_profile::{self, Here, Kind, NoNetwork};
use windows::{
    Foundation::IAsyncOperation,
    Security::Credentials::UI::{
        UserConsentVerificationResult, UserConsentVerifier, UserConsentVerifierAvailability,
    },
    Win32::{
        Foundation::{
            CloseHandle, ERROR_ACCESS_DENIED, ERROR_ALREADY_EXISTS, ERROR_PIPE_CONNECTED, ERROR_SUCCESS,
            HANDLE, HLOCAL, LocalFree,
        },
        NetworkManagement::WiFi::{
            WLAN_PROFILE_GET_PLAINTEXT_KEY, WLAN_PROFILE_GROUP_POLICY, WLAN_PROFILE_USER, WlanFreeMemory,
            WlanGetProfile, WlanSetProfile,
        },
        Security::{
            Authorization::{ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1},
            PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES,
        },
        Storage::FileSystem::{
            FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_ACCESS_DUPLEX, ReadFile, SECURITY_IDENTIFICATION, WriteFile,
        },
        System::{
            Pipes::{
                ConnectNamedPipe, CreateNamedPipeW, GetNamedPipeClientProcessId, GetNamedPipeServerProcessId,
                PIPE_NOWAIT, PIPE_READMODE_MESSAGE, PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_MESSAGE, PIPE_WAIT,
                PeekNamedPipe, SetNamedPipeHandleState,
            },
            Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_DWORD, RegGetValueW},
            Threading::{
                OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
                QueryFullProcessImageNameW,
            },
            WinRT::IUserConsentVerifierInterop,
        },
        UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId},
    },
    core::{GUID, HSTRING, PCWSTR, PWSTR, factory, w},
};

use super::{elevated, wifi::Client};
use crate::wifi_share::{AddError, ReadError, Saved};

/// Starts this program for one read, with the number of the pipe to answer on.
pub const READ_ARG: &str = "--read-wifi-password";
/// How long the user's yes counts for the next network.
const CONFIRMED_FOR: Duration = Duration::from_secs(60);
/// How long the program that reads has, once Windows started it.
const READ_WITHIN: Duration = Duration::from_secs(20);
const LOOK_EVERY: Duration = Duration::from_millis(30);
const JOIN_WITHIN: Duration = Duration::from_secs(30);

// ---- What Windows has saved ----

/// A profile's XML, with its password if Windows gives it (`secret`), and its flags.
fn profile_xml(client: &Client, guid: &GUID, name: &str, secret: bool) -> Option<(Zeroizing<String>, u32)> {
    let mut xml = PWSTR::null();
    let mut flags = if secret { WLAN_PROFILE_GET_PLAINTEXT_KEY } else { 0 };
    // SAFETY: a valid handle and adapter GUID, and out pointers to locals; freed below.
    let rc = unsafe {
        WlanGetProfile(client.handle(), guid, &HSTRING::from(name), None, &mut xml, Some(&mut flags), None)
    };
    if rc != ERROR_SUCCESS.0 || xml.is_null() {
        return None;
    }
    // SAFETY: a string WlanGetProfile allocated, wiped and freed once after it's copied.
    unsafe {
        let text = xml.to_string().ok().map(Zeroizing::new);
        let len = xml.len();
        for at in 0..len {
            xml.0.add(at).write_volatile(0);
        }
        WlanFreeMemory(xml.0.cast_const().cast());
        text.map(|text| (text, flags))
    }
}

/// Every saved network with where it's kept: the adapter and its profile's name.
fn saved(client: &Client) -> Vec<(GUID, Saved)> {
    let mut all: Vec<(GUID, Saved)> = Vec::new();
    for guid in client.interfaces() {
        for id in client.profiles(&guid) {
            let Some((xml, flags)) = profile_xml(client, &guid, &id, false) else { continue };
            let Some(profile) = wifi_profile::read(&xml) else { continue };
            // What the company put here isn't this person's to give.
            let kind = if flags & WLAN_PROFILE_GROUP_POLICY != 0 { Kind::Work } else { profile.kind };
            if all.iter().any(|(_, s)| s.id == id) {
                continue;
            }
            let network = Saved { id, ssid: profile.ssid, kind, hidden: profile.hidden, connected: false };
            all.push((guid, network));
        }
    }
    all
}

/// The networks saved on this PC, the one it's on first where Windows says so. None where
/// their passwords can't be read here ([`reads_safely`]): the user types one.
pub fn networks() -> Vec<Saved> {
    if !reads_safely() {
        return Vec::new();
    }
    let Some(client) = Client::open() else { return Vec::new() };
    let connected = super::wifi::connected_profiles(&client);
    let mut all: Vec<Saved> = saved(&client)
        .into_iter()
        .map(|(_, network)| Saved { connected: connected.contains(&network.id), ..network })
        .collect();
    all.sort_by_key(|n| (!n.connected, n.id.to_lowercase()));
    all
}

// ---- One password ----

/// Whether this program may start as an administrator to read one: only from a folder that
/// other programs of this user can't change, since what's in it gets those rights too.
fn reads_safely() -> bool {
    elevated::is_elevated() || std::env::current_exe().is_ok_and(|exe| super::unlock::protected(&exe))
}

/// Reads `network` with its password, once the person at the PC agreed: to Windows' question
/// for an administrator, or with Windows Hello where that wouldn't come up.
pub fn read(network: &Saved, reason: &str) -> Result<WifiNetwork, ReadError> {
    let Kind::Shared(security) = network.kind else { return Err(ReadError::Failed) };
    let asks = !elevated::is_elevated() && windows_asks_for_an_administrator();
    if !asks {
        confirm(reason)?;
    }
    let key = match key_here(&network.id) {
        Ok(key) => {
            // This PC gives it to anyone who asks.
            if asks {
                confirm(reason)?;
            }
            key
        }
        Err(NoKey::NotAllowed) => key_as_administrator(&network.id)?,
        Err(NoKey::Gone) => return Err(ReadError::Failed),
    };
    WifiNetwork::new(network.ssid.clone(), security, network.hidden, Some(key)).map_err(|_| ReadError::Failed)
}

enum NoKey {
    /// Windows keeps it from this program.
    NotAllowed,
    Gone,
}

fn key_here(id: &str) -> Result<Zeroizing<String>, NoKey> {
    let client = Client::open().ok_or(NoKey::Gone)?;
    let (guid, _) = saved(&client).into_iter().find(|(_, n)| n.id == id).ok_or(NoKey::Gone)?;
    let (xml, _) = profile_xml(&client, &guid, id, true).ok_or(NoKey::NotAllowed)?;
    match wifi_profile::network(&xml) {
        Ok(network) => network.key().map(|key| Zeroizing::new(key.to_owned())).ok_or(NoKey::Gone),
        // Not refused, but encrypted: taken for the password, it would go out as gibberish.
        Err(NoNetwork::Protected) => Err(NoKey::NotAllowed),
        Err(NoNetwork::Refused(_)) => Err(NoKey::Gone),
    }
}

/// Whether Windows shows its question before it gives a program administrator rights.
fn windows_asks_for_an_administrator() -> bool {
    let setting = |name: PCWSTR| {
        let mut value = 0u32;
        let mut len = size_of::<u32>() as u32;
        // SAFETY: `value` is the size passed, and the strings are constants.
        let read = unsafe {
            RegGetValueW(
                HKEY_LOCAL_MACHINE,
                w!(r"SOFTWARE\Microsoft\Windows\CurrentVersion\Policies\System"),
                name,
                RRF_RT_REG_DWORD,
                None,
                Some(std::ptr::from_mut(&mut value).cast()),
                Some(&mut len),
            )
        };
        (read == ERROR_SUCCESS).then_some(value)
    };
    setting(w!("EnableLUA")) != Some(0) && setting(w!("ConsentPromptBehaviorAdmin")) != Some(0)
}

/// When Windows Hello last said yes.
static CONFIRMED: Mutex<Option<Instant>> = Mutex::new(None);

/// Asks for the person's fingerprint, face or PIN.
fn confirm(reason: &str) -> Result<(), ReadError> {
    let mut confirmed = CONFIRMED.lock().unwrap_or_else(|e| e.into_inner());
    if confirmed.is_some_and(|at| at.elapsed() < CONFIRMED_FOR) {
        return Ok(());
    }
    let available = UserConsentVerifier::CheckAvailabilityAsync().and_then(|op| op.join());
    if available != Ok(UserConsentVerifierAvailability::Available) {
        // Nothing here can tell who's asking, so the network is typed instead.
        return Err(ReadError::Failed);
    }
    let asked = || -> windows::core::Result<UserConsentVerificationResult> {
        let reason = HSTRING::from(reason);
        let mut pid = 0u32;
        // SAFETY: plain window queries.
        let front = unsafe { GetForegroundWindow() };
        // SAFETY: as above; a missing window gives no process.
        unsafe { GetWindowThreadProcessId(front, Some(&mut pid)) };
        if pid != std::process::id() {
            return UserConsentVerifier::RequestVerificationAsync(&reason)?.join();
        }
        let interop = factory::<UserConsentVerifier, IUserConsentVerifierInterop>()?;
        // SAFETY: a window of this process, on screen now.
        let op: IAsyncOperation<UserConsentVerificationResult> =
            unsafe { interop.RequestVerificationForWindowAsync(front, &reason) }?;
        op.join()
    };
    match asked() {
        Ok(UserConsentVerificationResult::Verified) => {
            *confirmed = Some(Instant::now());
            Ok(())
        }
        Ok(UserConsentVerificationResult::Canceled) => Err(ReadError::Declined),
        _ => Err(ReadError::Failed),
    }
}

// ---- Reading as an administrator: this side ----

/// Its answer starts with one of these; after `GIVEN` comes the password.
const GIVEN: u8 = 1;
const NOT_GIVEN: u8 = 0;

struct Pipe(HANDLE);

impl Drop for Pipe {
    fn drop(&mut self) {
        // SAFETY: owned here, closed once.
        let _ = unsafe { CloseHandle(self.0) };
    }
}

fn pipe_name(instance: &str) -> String {
    format!(r"\\.\pipe\NectarLink.Wifi.{instance}")
}

fn make_pipe(instance: &str) -> Option<Pipe> {
    // This user's programs and administrators, on this PC. Who connects is checked too.
    let user = super::unlock::current_user_sid()?;
    let sddl = HSTRING::from(format!("D:P(A;;GRGW;;;BA)(A;;GRGW;;;{user})"));
    let mut descriptor = PSECURITY_DESCRIPTOR::default();
    // SAFETY: `descriptor` is freed with LocalFree below.
    unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(&sddl, SDDL_REVISION_1, &mut descriptor, None)
    }
    .ok()?;
    let attributes = SECURITY_ATTRIBUTES {
        nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: descriptor.0,
        bInheritHandle: false.into(),
    };
    // Without waiting, so a program that never comes doesn't keep this one.
    // SAFETY: the name and `attributes` outlive the call; the handle is owned by `Pipe`.
    let pipe = unsafe {
        CreateNamedPipeW(
            &HSTRING::from(pipe_name(instance)),
            PIPE_ACCESS_DUPLEX | FILE_FLAG_FIRST_PIPE_INSTANCE,
            PIPE_TYPE_MESSAGE | PIPE_READMODE_MESSAGE | PIPE_NOWAIT | PIPE_REJECT_REMOTE_CLIENTS,
            1,
            1024,
            1024,
            0,
            Some(&attributes),
        )
    };
    // SAFETY: allocated by ConvertStringSecurityDescriptorToSecurityDescriptorW.
    unsafe { LocalFree(Some(HLOCAL(descriptor.0))) };
    (!pipe.is_invalid()).then_some(Pipe(pipe))
}

fn key_as_administrator(id: &str) -> Result<Zeroizing<String>, ReadError> {
    let failed = |what: &str| {
        tracing::warn!(what, "couldn't read a Wi-Fi password as an administrator");
        ReadError::Failed
    };
    if !reads_safely() {
        return Err(failed("its folder can be changed without an administrator"));
    }
    let instance = format!("{:032x}", rand::random::<u128>());
    let pipe = make_pipe(&instance).ok_or_else(|| failed("no pipe"))?;
    let exe = std::env::current_exe().map_err(|_| failed("no program"))?;
    let reader = match elevated::start(&exe, &format!("{READ_ARG} {instance}")) {
        Ok(reader) => reader,
        Err(elevated::Error::Declined) => return Err(ReadError::Declined),
        Err(elevated::Error::Other(_)) => return Err(failed("Windows didn't start it")),
    };
    let until = Instant::now() + READ_WITHIN;
    let wait = |what: &str| {
        if Instant::now() > until {
            return Err(failed(what));
        }
        std::thread::sleep(LOOK_EVERY);
        Ok(())
    };
    // SAFETY: a valid server handle that doesn't wait.
    while let Err(e) = unsafe { ConnectNamedPipe(pipe.0, None) } {
        if e.code() == ERROR_PIPE_CONNECTED.to_hresult() {
            break;
        }
        if reader.exit_code().is_some() {
            return Err(failed("it ended early"));
        }
        wait("it never connected")?;
    }
    let mut client = 0u32;
    // SAFETY: a connected server handle and an out pointer.
    let known = unsafe { GetNamedPipeClientProcessId(pipe.0, &mut client) }.is_ok();
    if !known || client == 0 || Some(client) != reader.id() {
        return Err(failed("another program connected"));
    }
    let mode = PIPE_READMODE_MESSAGE | PIPE_WAIT;
    // SAFETY: a valid pipe and a mode that outlives the call.
    unsafe { SetNamedPipeHandleState(pipe.0, Some(&mode), None, None) }.map_err(|_| failed("the pipe"))?;
    let mut written = 0u32;
    // SAFETY: the bytes outlive the call.
    unsafe { WriteFile(pipe.0, Some(id.as_bytes()), Some(&mut written), None) }
        .map_err(|_| failed("asking"))?;
    loop {
        let mut there = 0u32;
        // SAFETY: a valid pipe and an out pointer; nothing is read.
        unsafe { PeekNamedPipe(pipe.0, None, 0, None, Some(&mut there), None) }
            .map_err(|_| failed("it left"))?;
        if there > 0 {
            break;
        }
        wait("no answer")?;
    }
    let mut answer = Zeroizing::new([0u8; 128]);
    let mut len = 0u32;
    // SAFETY: `answer` is a valid buffer.
    unsafe { ReadFile(pipe.0, Some(answer.as_mut_slice()), Some(&mut len), None) }
        .map_err(|_| failed("its answer"))?;
    match answer[..len as usize].split_first() {
        Some((&GIVEN, key)) => {
            let key = std::str::from_utf8(key).map_err(|_| failed("its answer"))?;
            Ok(Zeroizing::new(key.to_owned()))
        }
        // Another person's administrator account doesn't see a network saved for this one only.
        _ => Err(failed("it isn't given")),
    }
}

// ---- Reading as an administrator: the program that reads ----

/// Answers one question for a password on the pipe `instance`, for this very program only.
pub fn answer_one(instance: &str) -> bool {
    let well_formed = instance.len() == 32 && instance.bytes().all(|b| b.is_ascii_hexdigit());
    if !well_formed || !elevated::is_elevated() {
        return false;
    }
    let pipe = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        // Whoever made the pipe may learn who this is, not act as it.
        .security_qos_flags(SECURITY_IDENTIFICATION.0)
        .open(pipe_name(instance));
    let Ok(mut pipe) = pipe else { return false };
    let mut server = 0u32;
    // SAFETY: a pipe opened above and an out pointer.
    let known = unsafe { GetNamedPipeServerProcessId(HANDLE(pipe.as_raw_handle()), &mut server) }.is_ok();
    let own = std::env::current_exe().ok();
    if !known || own.is_none() || program_of(server).map(lowercase) != own.map(lowercase) {
        return false;
    }
    let mut asked = [0u8; 1024];
    let Ok(len) = pipe.read(&mut asked) else { return false };
    let key = std::str::from_utf8(&asked[..len]).ok().and_then(|id| key_here(id).ok());
    let mut answer = Zeroizing::new(vec![if key.is_some() { GIVEN } else { NOT_GIVEN }]);
    if let Some(key) = &key {
        answer.extend_from_slice(key.as_bytes());
    }
    // Waits until it's been read: closing the pipe would throw it away.
    pipe.write_all(&answer).is_ok() && pipe.sync_all().is_ok() && key.is_some()
}

fn lowercase(path: PathBuf) -> String {
    path.to_string_lossy().trim_start_matches(r"\\?\").to_lowercase()
}

fn program_of(pid: u32) -> Option<PathBuf> {
    let mut buffer = [0u16; 1024];
    let mut len = buffer.len() as u32;
    // SAFETY: plain process queries; the handle is closed once.
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let named =
            QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, PWSTR(buffer.as_mut_ptr()), &mut len);
        let _ = CloseHandle(process);
        named.ok()?;
    }
    Some(PathBuf::from(String::from_utf16_lossy(&buffer[..len as usize])))
}

// ---- Adding one ----

/// Every saved profile's name and XML, whatever it's for.
fn every_profile(client: &Client) -> Vec<(String, Option<Zeroizing<String>>)> {
    let mut all = Vec::new();
    for guid in client.interfaces() {
        for name in client.profiles(&guid) {
            let xml = profile_xml(client, &guid, &name, false).map(|(xml, _)| xml);
            all.push((name, xml));
        }
    }
    all
}

/// Whether a network is here already: `Ok` when it isn't.
pub fn check(ssid: &[u8], security: WifiSecurity) -> Result<(), AddError> {
    let client = Client::open().ok_or(AddError::NotHere)?;
    check_in(&every_profile(&client), ssid, security)
}

fn check_in(
    here: &[(String, Option<Zeroizing<String>>)],
    ssid: &[u8],
    security: WifiSecurity,
) -> Result<(), AddError> {
    let profiles = here.iter().map(|(name, xml)| (name.as_str(), xml.as_ref().map(|xml| xml.as_str())));
    match wifi_profile::here(profiles, ssid, security) {
        Here::Nothing => Ok(()),
        Here::Same => Err(AddError::Exists),
        Here::Other => Err(AddError::OtherSecurity),
    }
}

/// A profile name nothing here has yet.
fn free_name(here: &[(String, Option<Zeroizing<String>>)], name: &str) -> String {
    let taken = |name: &str| here.iter().any(|(here, _)| here.eq_ignore_ascii_case(name));
    let numbered = (2..).map(|n| format!("{name} {n}"));
    std::iter::once(name.to_owned()).chain(numbered).find(|name| !taken(name)).unwrap_or_default()
}

/// Saves `network` and gives its profile's name. Never over one that's there.
pub fn add(network: &WifiNetwork) -> Result<String, AddError> {
    let client = Client::open().ok_or(AddError::NotHere)?;
    let guid = client.interfaces().into_iter().next().ok_or(AddError::NotHere)?;
    let here = every_profile(&client);
    check_in(&here, network.ssid(), network.security())?;
    let name = free_name(&here, &network.shown_name());
    let xml = wifi_profile::write(network, &name);
    let wide = Zeroizing::new(xml.encode_utf16().chain(std::iter::once(0)).collect::<Vec<u16>>());
    let set = |flags: u32| {
        let mut reason = 0u32;
        // SAFETY: a valid handle and adapter GUID, and a string that outlives the call.
        unsafe {
            WlanSetProfile(
                client.handle(),
                &guid,
                flags,
                PCWSTR(wide.as_ptr()),
                PCWSTR::null(),
                false,
                None,
                &mut reason,
            )
        }
    };
    // For everyone on this PC, as Windows' own list does, so it's online before signing in;
    // for this user where that isn't allowed.
    let mut rc = set(0);
    if rc == ERROR_ACCESS_DENIED.0 {
        rc = set(WLAN_PROFILE_USER);
    }
    match rc {
        rc if rc == ERROR_SUCCESS.0 => Ok(name),
        rc if rc == ERROR_ALREADY_EXISTS.0 => Err(AddError::Exists),
        rc if rc == ERROR_ACCESS_DENIED.0 => Err(AddError::NotAllowed),
        _ if network.security() == WifiSecurity::Sae => Err(AddError::NoWpa3),
        rc => Err(AddError::Failed(format!("WlanSetProfile gave {rc}"))),
    }
}

/// Joins a network [`add`] saved, and waits for the end of it.
pub fn join(profile: &str) -> Result<(), String> {
    super::wifi::connect_unseen(profile, JOIN_WITHIN)
}

pub fn open_settings() {
    if let Err(error) = super::shell::open_url("ms-settings:network-wifi") {
        tracing::warn!(%error, "can't open the Wi-Fi settings");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_network_thats_here_is_left_as_it_is() {
        let psk =
            WifiNetwork::new(b"Home".to_vec(), WifiSecurity::Psk, false, Some("12345678".to_owned().into()));
        let here = [
            ("Home".to_owned(), Some(wifi_profile::write(&psk.unwrap(), "Home"))),
            ("Office 2".to_owned(), None),
        ];
        assert_eq!(check_in(&here, b"Cafe", WifiSecurity::Psk), Ok(()));
        assert_eq!(check_in(&here, b"Home", WifiSecurity::Psk), Err(AddError::Exists));
        assert_eq!(check_in(&here, b"Home", WifiSecurity::Open), Err(AddError::OtherSecurity));
        assert_eq!(check_in(&here, b"Office 2", WifiSecurity::Psk), Err(AddError::OtherSecurity));
        assert_eq!(free_name(&here, "Office"), "Office");
        assert_eq!(free_name(&here, "home"), "home 2");
    }

    /// A test runs from a folder its user can write to, as some installs do.
    #[test]
    fn nothing_is_read_from_a_folder_the_user_can_change() {
        if elevated::is_elevated() {
            return;
        }
        assert!(!reads_safely());
        assert!(networks().is_empty());
        assert_eq!(key_as_administrator("Home").err(), Some(ReadError::Failed));
    }

    #[test]
    fn a_program_that_isnt_an_administrators_answers_nothing() {
        if elevated::is_elevated() {
            return;
        }
        assert!(!answer_one(&"0".repeat(32)));
        assert!(!answer_one("nothing"));
    }

    #[test]
    fn it_knows_its_own_program() {
        let own = std::env::current_exe().unwrap();
        assert_eq!(program_of(std::process::id()).map(lowercase), Some(lowercase(own)));
    }
}
