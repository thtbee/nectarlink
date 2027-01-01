// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Wi-Fi through the Native Wifi API (`wlanapi.dll`): the networks Windows has
//! saved, whether one is in range, and joining one with its saved profile.
//! Joining uses the profile Windows keeps, so no Wi-Fi password is seen here. Only sharing one
//! network that the user picks reads or saves one (`wifi_share.rs`).

#![allow(unsafe_code)]

use std::{ffi::c_void, sync::mpsc, time::Duration};

use windows::{
    Win32::{
        Foundation::{ERROR_ACCESS_DENIED, ERROR_SUCCESS, HANDLE},
        NetworkManagement::WiFi::{
            L2_NOTIFICATION_DATA, WLAN_API_VERSION_2_0, WLAN_AVAILABLE_NETWORK,
            WLAN_AVAILABLE_NETWORK_CONNECTED, WLAN_AVAILABLE_NETWORK_INCLUDE_ALL_MANUAL_HIDDEN_PROFILES,
            WLAN_AVAILABLE_NETWORK_LIST, WLAN_CONNECTION_NOTIFICATION_DATA, WLAN_CONNECTION_PARAMETERS,
            WLAN_INTERFACE_INFO, WLAN_INTERFACE_INFO_LIST, WLAN_NOTIFICATION_SOURCE_ACM, WLAN_PROFILE_INFO,
            WLAN_PROFILE_INFO_LIST, WLAN_REASON_CODE_SUCCESS, WlanCloseHandle, WlanConnect,
            WlanEnumInterfaces, WlanFreeMemory, WlanGetAvailableNetworkList, WlanGetProfileList,
            WlanOpenHandle, WlanRegisterNotification, WlanScan, dot11_BSS_type_infrastructure,
            wlan_connection_mode_profile, wlan_notification_acm_connection_attempt_fail,
            wlan_notification_acm_connection_complete,
        },
    },
    core::{GUID, PCWSTR},
};

/// A network in range, as Windows lists it for a Wi-Fi adapter.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InRange {
    /// The saved profile it matches ("" when Windows has none for it).
    pub profile: String,
    pub connectable: bool,
    pub connected: bool,
}

/// An open WLAN client handle, closed when dropped.
pub(super) struct Client(HANDLE);

impl Client {
    pub(super) fn open() -> Option<Client> {
        let mut negotiated = 0u32;
        let mut handle = HANDLE::default();
        // SAFETY: out pointers to locals; the handle is closed in Drop.
        let rc = unsafe { WlanOpenHandle(WLAN_API_VERSION_2_0, None, &mut negotiated, &mut handle) };
        (rc == ERROR_SUCCESS.0).then_some(Client(handle))
    }

    pub(super) fn handle(&self) -> HANDLE {
        self.0
    }

    /// The Wi-Fi adapters' GUIDs.
    pub(super) fn interfaces(&self) -> Vec<GUID> {
        let mut list: *mut WLAN_INTERFACE_INFO_LIST = std::ptr::null_mut();
        // SAFETY: a valid client handle and an out pointer; the list is freed below.
        if unsafe { WlanEnumInterfaces(self.0, None, &mut list) } != ERROR_SUCCESS.0 || list.is_null() {
            return Vec::new();
        }
        // SAFETY: `list` points to a WLAN_INTERFACE_INFO_LIST with `dwNumberOfItems`
        // entries laid out from `InterfaceInfo`, valid until WlanFreeMemory.
        let guids = unsafe {
            let count = (*list).dwNumberOfItems as usize;
            let first = std::ptr::addr_of!((*list).InterfaceInfo).cast::<WLAN_INTERFACE_INFO>();
            (0..count).map(|i| (*first.add(i)).InterfaceGuid).collect()
        };
        // SAFETY: memory WlanEnumInterfaces allocated.
        unsafe { WlanFreeMemory(list.cast()) };
        guids
    }

    /// The networks saved for one adapter, by profile name.
    pub(super) fn profiles(&self, guid: &GUID) -> Vec<String> {
        let mut list: *mut WLAN_PROFILE_INFO_LIST = std::ptr::null_mut();
        // SAFETY: a valid handle and adapter GUID; the list is freed below.
        if unsafe { WlanGetProfileList(self.0, guid, None, &mut list) } != ERROR_SUCCESS.0 || list.is_null() {
            return Vec::new();
        }
        // SAFETY: as in `interfaces`, for WLAN_PROFILE_INFO_LIST.
        unsafe {
            let count = (*list).dwNumberOfItems as usize;
            let first = std::ptr::addr_of!((*list).ProfileInfo).cast::<WLAN_PROFILE_INFO>();
            let names = (0..count).map(|i| wide_to_string(&(*first.add(i)).strProfileName)).collect();
            WlanFreeMemory(list.cast());
            names
        }
    }

    /// Starts joining `profile` on the adapter that has it saved.
    fn connect(&self, profile: &str) -> Result<(), String> {
        let saved_for = |guid: &GUID| self.profiles(guid).iter().any(|name| name == profile);
        let guid = self.interfaces().into_iter().find(saved_for).ok_or("no Wi-Fi adapter has it saved")?;
        let wide: Vec<u16> = profile.encode_utf16().chain(std::iter::once(0)).collect();
        let params = WLAN_CONNECTION_PARAMETERS {
            wlanConnectionMode: wlan_connection_mode_profile,
            strProfile: PCWSTR(wide.as_ptr()),
            pDot11Ssid: std::ptr::null_mut(),
            pDesiredBssidList: std::ptr::null_mut(),
            dot11BssType: dot11_BSS_type_infrastructure,
            dwFlags: 0,
        };
        // SAFETY: valid handle and GUID; `params` and the profile name outlive the call.
        let rc = unsafe { WlanConnect(self.0, &guid, &params, None) };
        if rc == ERROR_SUCCESS.0 { Ok(()) } else { Err(format!("WlanConnect failed ({rc})")) }
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        // SAFETY: the handle WlanOpenHandle returned, closed once.
        unsafe { WlanCloseHandle(self.0, None) };
    }
}

fn wide_to_string(wide: &[u16]) -> String {
    let len = wide.iter().position(|&c| c == 0).unwrap_or(wide.len());
    String::from_utf16_lossy(&wide[..len])
}

/// The Wi-Fi networks Windows has saved, by profile name, sorted, without repeats.
pub fn saved_networks() -> Vec<String> {
    let Some(client) = Client::open() else { return Vec::new() };
    tidy(client.interfaces().iter().flat_map(|guid| client.profiles(guid)).collect())
}

/// Sorted case-insensitively, empty names and repeats left out.
fn tidy(mut names: Vec<String>) -> Vec<String> {
    names.retain(|n| !n.trim().is_empty());
    names.sort_by(|a, b| a.to_lowercase().cmp(&b.to_lowercase()).then_with(|| a.cmp(b)));
    names.dedup();
    names
}

/// Asks every Wi-Fi adapter to look for networks again (results come within a few seconds).
pub fn scan() {
    let Some(client) = Client::open() else { return };
    for guid in client.interfaces() {
        // SAFETY: a valid handle and adapter GUID; no SSID or IE data.
        unsafe { WlanScan(client.0, &guid, None, None, None) };
    }
}

/// What an adapter answered when asked for the networks in range.
#[derive(Debug, PartialEq, Eq)]
enum Look {
    Networks(Vec<InRange>),
    /// Windows 11 tells an app which networks are in range only while it may
    /// use the PC's location.
    Refused,
    Failed,
}

/// Asks every adapter for the networks in range.
fn look(client: &Client) -> Vec<Look> {
    let ask = |guid: GUID| {
        let mut list: *mut WLAN_AVAILABLE_NETWORK_LIST = std::ptr::null_mut();
        let flags = WLAN_AVAILABLE_NETWORK_INCLUDE_ALL_MANUAL_HIDDEN_PROFILES;
        // SAFETY: a valid handle and adapter GUID; the list is freed below.
        let rc = unsafe { WlanGetAvailableNetworkList(client.0, &guid, flags, None, &mut list) };
        if rc == ERROR_ACCESS_DENIED.0 {
            return Look::Refused;
        }
        if rc != ERROR_SUCCESS.0 || list.is_null() {
            return Look::Failed;
        }
        // SAFETY: as in Client::interfaces, for WLAN_AVAILABLE_NETWORK_LIST.
        let networks: Vec<InRange> = unsafe {
            let count = (*list).dwNumberOfItems as usize;
            let first = std::ptr::addr_of!((*list).Network).cast::<WLAN_AVAILABLE_NETWORK>();
            let items = (0..count)
                .map(|i| {
                    let n = &*first.add(i);
                    InRange {
                        profile: wide_to_string(&n.strProfileName),
                        connectable: n.bNetworkConnectable.as_bool(),
                        connected: n.dwFlags & WLAN_AVAILABLE_NETWORK_CONNECTED != 0,
                    }
                })
                .collect();
            WlanFreeMemory(list.cast());
            items
        };
        Look::Networks(networks)
    };
    client.interfaces().into_iter().map(ask).collect()
}

/// The saved networks this PC is on, as far as Windows says without the location permission.
pub(super) fn connected_profiles(client: &Client) -> Vec<String> {
    let networks = look(client).into_iter().filter_map(|look| match look {
        Look::Networks(networks) => Some(networks),
        Look::Refused | Look::Failed => None,
    });
    networks.flatten().filter(|n| n.connected && !n.profile.is_empty()).map(|n| n.profile).collect()
}

/// Where a saved network stands right now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reach {
    NotInRange,
    InRange,
    Connected,
    /// Windows doesn't say, because apps may not use the PC's location.
    NotAllowed,
}

pub fn reach(profile: &str) -> Reach {
    let Some(client) = Client::open() else { return Reach::NotInRange };
    reach_from(look(&client), profile)
}

fn reach_from(looks: Vec<Look>, profile: &str) -> Reach {
    let refused = looks.contains(&Look::Refused);
    let networks: Vec<InRange> = looks
        .into_iter()
        .filter_map(|look| if let Look::Networks(networks) = look { Some(networks) } else { None })
        .flatten()
        .collect();
    match reach_in(&networks, profile) {
        Reach::NotInRange if refused => Reach::NotAllowed,
        reach => reach,
    }
}

fn reach_in(networks: &[InRange], profile: &str) -> Reach {
    let mine = networks.iter().filter(|n| n.profile == profile);
    if mine.clone().any(|n| n.connected) {
        Reach::Connected
    } else if mine.clone().any(|n| n.connectable) {
        Reach::InRange
    } else {
        Reach::NotInRange
    }
}

/// Joins the saved network `profile` (Windows uses its stored settings and password).
/// Returns once Windows has started connecting; check [`reach`] for the result.
pub fn connect(profile: &str) -> Result<(), String> {
    Client::open().ok_or("Wi-Fi isn't available")?.connect(profile)
}

/// Whose joining `on_wifi_change` waits for, and where it says how it ended.
struct Joining {
    profile: String,
    ended: mpsc::Sender<u32>,
}

/// Joins the saved network `profile` without knowing whether it's in range, and
/// waits for Windows to say how that went: it does so without the location
/// permission that [`reach`] needs.
pub fn connect_unseen(profile: &str, within: Duration) -> Result<(), String> {
    let (ended, result) = mpsc::channel();
    // Declared before the client, so it's dropped after it: closing the handle
    // waits for a callback that's running.
    let joining = Box::new(Joining { profile: profile.to_owned(), ended });
    let client = Client::open().ok_or("Wi-Fi isn't available")?;
    let context: *const Joining = &*joining;
    // SAFETY: a valid handle; `context` points to `joining`, which outlives the
    // handle and with it every callback.
    let rc = unsafe {
        WlanRegisterNotification(
            client.0,
            WLAN_NOTIFICATION_SOURCE_ACM,
            false,
            Some(on_wifi_change),
            Some(context.cast()),
            None,
            None,
        )
    };
    if rc != ERROR_SUCCESS.0 {
        return Err(format!("WlanRegisterNotification failed ({rc})"));
    }
    client.connect(profile)?;
    match result.recv_timeout(within) {
        Ok(WLAN_REASON_CODE_SUCCESS) => Ok(()),
        Ok(reason) => Err(format!("Windows couldn't join it (reason {reason})")),
        Err(_) => Err("Windows didn't finish joining".into()),
    }
}

/// Windows calls this, on a thread of its own, when something about Wi-Fi changed.
unsafe extern "system" fn on_wifi_change(data: *mut L2_NOTIFICATION_DATA, context: *mut c_void) {
    if data.is_null() || context.is_null() {
        return;
    }
    // SAFETY: Windows' notification, valid during the call, and the context
    // `connect_unseen` registered, which outlives the registration.
    let (data, joining) = unsafe { (&*data, &*context.cast::<Joining>()) };
    let code = data.NotificationCode as i32;
    let ended = code == wlan_notification_acm_connection_complete.0
        || code == wlan_notification_acm_connection_attempt_fail.0;
    if data.NotificationSource != WLAN_NOTIFICATION_SOURCE_ACM
        || !ended
        || data.pData.is_null()
        || (data.dwDataSize as usize) < std::mem::offset_of!(WLAN_CONNECTION_NOTIFICATION_DATA, strProfileXml)
    {
        return;
    }
    let connection = data.pData.cast::<WLAN_CONNECTION_NOTIFICATION_DATA>();
    // SAFETY: these two carry a WLAN_CONNECTION_NOTIFICATION_DATA, checked to be
    // there up to its last field; read unaligned, as nothing promises that.
    let (profile, reason) = unsafe {
        (
            std::ptr::addr_of!((*connection).strProfileName).read_unaligned(),
            std::ptr::addr_of!((*connection).wlanReasonCode).read_unaligned(),
        )
    };
    if wide_to_string(&profile) == joining.profile {
        let _ = joining.ended.send(reason);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn net(profile: &str, connectable: bool, connected: bool) -> InRange {
        InRange { profile: profile.into(), connectable, connected }
    }

    #[test]
    fn saved_network_names_are_tidied() {
        let names =
            vec!["home".into(), "Pixel 9".into(), "".into(), "Home".into(), "home".into(), "  ".into()];
        assert_eq!(tidy(names), ["Home", "home", "Pixel 9"]);
    }

    #[test]
    fn a_saved_network_is_connected_in_range_or_not() {
        // Windows lists a network once per profile and once without: only the profile counts.
        let list = [net("Home", true, true), net("", true, false), net("Pixel 9", true, false)];
        assert_eq!(reach_in(&list, "Home"), Reach::Connected);
        assert_eq!(reach_in(&list, "Pixel 9"), Reach::InRange);
        assert_eq!(reach_in(&list, "Office"), Reach::NotInRange);
        assert_eq!(
            reach_in(&[net("Pixel 9", false, false)], "Pixel 9"),
            Reach::NotInRange,
            "seen, can't connect"
        );
    }

    #[test]
    fn a_refused_look_is_not_taken_for_a_hotspot_that_is_off() {
        assert_eq!(reach_from(vec![Look::Refused], "Pixel 9"), Reach::NotAllowed);
        assert_eq!(reach_from(vec![Look::Failed], "Pixel 9"), Reach::NotInRange);
        let seen = || Look::Networks(vec![net("Pixel 9", true, false)]);
        assert_eq!(reach_from(vec![Look::Refused, seen()], "Pixel 9"), Reach::InRange);
        assert_eq!(reach_from(vec![Look::Failed, seen()], "Pixel 9"), Reach::InRange, "on any adapter");
    }

    #[test]
    fn hears_how_joining_its_own_network_ended() {
        let (ended, result) = mpsc::channel();
        let joining = Joining { profile: "Pixel 9".into(), ended };
        let say = |code: i32, profile: &str, reason: u32| {
            // SAFETY: plain data, for which zeros are valid.
            let mut connection: WLAN_CONNECTION_NOTIFICATION_DATA = unsafe { std::mem::zeroed() };
            for (slot, unit) in connection.strProfileName.iter_mut().zip(profile.encode_utf16()) {
                *slot = unit;
            }
            connection.wlanReasonCode = reason;
            let mut data = L2_NOTIFICATION_DATA {
                NotificationSource: WLAN_NOTIFICATION_SOURCE_ACM,
                NotificationCode: code as u32,
                dwDataSize: std::mem::size_of_val(&connection) as u32,
                pData: std::ptr::from_mut(&mut connection).cast(),
                ..Default::default()
            };
            // SAFETY: both pointers are to locals that outlive the call.
            unsafe { on_wifi_change(&mut data, std::ptr::from_ref(&joining).cast_mut().cast()) };
        };
        say(wlan_notification_acm_connection_complete.0, "Home", 0);
        say(9, "Pixel 9", 0);
        assert!(result.try_recv().is_err(), "another network, or not the end of it");
        say(wlan_notification_acm_connection_attempt_fail.0, "Pixel 9", 7);
        say(wlan_notification_acm_connection_complete.0, "Pixel 9", 0);
        assert_eq!(result.try_iter().collect::<Vec<_>>(), [7, 0]);
    }

    /// Reads the real saved networks: nothing changes on this PC.
    #[test]
    fn lists_saved_networks_without_failing() {
        let names = saved_networks();
        assert!(names.iter().all(|n| !n.trim().is_empty()));
    }
}
