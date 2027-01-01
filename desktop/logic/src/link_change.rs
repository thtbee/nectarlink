// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! What a core `LinkChanged` means to the app.
//!
//! The core says `LinkChanged` whenever a device's link differs in any way,
//! its round-trip time included: a move of 5 ms or more between two
//! heartbeat samples is enough, which on Wi-Fi with power saving is often.
//! Most of the app wants to know when a phone came online, so it can ask for
//! what it missed; a new round-trip time on the same connection is not that.
//! [`LinkTracker`] keeps what the app last saw of each device and sorts each
//! change, so the hub still gets every number and nothing else redoes its
//! work for one.

use std::collections::HashMap;

use nectarlink_core::{DeviceId, LinkState, NodeEvent, PairedDevice};

/// What a device's `LinkChanged` is, against what the app saw before.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinkChange {
    /// A new round-trip time on the same session and path: only the number
    /// shown in Devices and the Doctor changes.
    RoundTrip,
    /// Came online: from offline, seen for the first time, or on a new session
    /// after the app fell behind events (it may have been offline meanwhile).
    Connected,
    /// Still online on the same path, through a new session: the phone's app
    /// restarted and dialed again, and its new session replaced the old one
    /// with no "offline" between. Pages ask again; it never was gone.
    Replaced,
    /// Still connected, now another way (Wi-Fi, cable, Bluetooth, internet),
    /// or again after the app fell behind events and can't tell what it
    /// missed. Pages may refresh; it isn't a new connection.
    Moved,
    /// Went offline.
    Disconnected,
    /// Was offline and still is (a new last-seen time).
    StillOffline,
}

impl LinkChange {
    /// Whether pages should ask the phone again for what they show (its
    /// texts, calls, Home): it came online, came back on a new session by
    /// whatever path (its app restarted, and may have missed telling us
    /// things), or the app fell behind events (`replayed`) and can't tell
    /// what it missed. Another path or round-trip time on the same session
    /// isn't news: the phone still sends what changes, and on a link that
    /// flips between Wi-Fi and the relay, asking each time read the same
    /// texts and calls again every few seconds.
    pub fn asks_again(self, new_session: bool, replayed: bool) -> bool {
        match self {
            LinkChange::Connected | LinkChange::Replaced => true,
            LinkChange::Moved => new_session || replayed,
            LinkChange::RoundTrip | LinkChange::Disconnected | LinkChange::StillOffline => false,
        }
    }
}

/// What the app last saw of each device's link, and the session it was on.
#[derive(Debug, Default)]
pub struct LinkTracker {
    seen: HashMap<DeviceId, (LinkState, Option<u64>)>,
}

impl LinkTracker {
    /// Sorts a `LinkChanged` for `device` and remembers it. `session` is
    /// [`nectarlink_core::Node::session_epoch`] for the device now (`None`
    /// when it's offline or unknown). A `replayed` link, given again after
    /// the app fell behind events, is never taken for a new round-trip time:
    /// whatever happened in between, pages get to refresh.
    pub fn observe(
        &mut self,
        device: DeviceId,
        link: &LinkState,
        session: Option<u64>,
        replayed: bool,
    ) -> LinkChange {
        let before = self.seen.get(&device);
        let session_before = before.and_then(|(_, s)| *s);
        let change = match (before.map(|(l, _)| l), link) {
            (Some(LinkState::Online { path: was, .. }), LinkState::Online { path, .. }) if was != path => {
                LinkChange::Moved
            }
            (Some(LinkState::Online { .. }), LinkState::Online { .. }) => {
                let new_session = matches!((session_before, session), (Some(a), Some(b)) if a != b);
                if new_session {
                    if replayed { LinkChange::Connected } else { LinkChange::Replaced }
                } else if replayed {
                    LinkChange::Moved
                } else {
                    LinkChange::RoundTrip
                }
            }
            (_, LinkState::Online { .. }) => LinkChange::Connected,
            (Some(LinkState::Online { .. }), _) => LinkChange::Disconnected,
            _ => LinkChange::StillOffline,
        };
        // A link read after its session already ended says nothing about
        // sessions: keep the last one known, to compare the next with.
        self.seen.insert(device, (link.clone(), session.or(session_before)));
        change
    }

    /// The session the app last saw `device` on, if any.
    pub fn session(&self, device: &DeviceId) -> Option<u64> {
        self.seen.get(device).and_then(|(_, session)| *session)
    }

    /// The device was unpaired.
    pub fn forget(&mut self, device: &DeviceId) {
        self.seen.remove(device);
    }

    /// After the app fell behind events: the links to give it again, from
    /// the devices as read back now. Every online device's (an offline then
    /// online that both fell in the gap looks the same as nothing, unless its
    /// session changed; and pages may have missed more than the link), and
    /// those that went offline meanwhile. Unpaired ones are forgotten.
    pub fn missed(&mut self, devices: &[PairedDevice]) -> Vec<NodeEvent> {
        self.seen.retain(|id, _| devices.iter().any(|d| d.id == *id));
        devices
            .iter()
            .filter(|d| {
                matches!(d.link, LinkState::Online { .. })
                    || self.seen.get(&d.id).is_some_and(|(l, _)| matches!(l, LinkState::Online { .. }))
            })
            .map(|d| NodeEvent::LinkChanged { device: d.id, link: d.link.clone() })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nectarlink_core::{ConnectionPath, DeviceInfo, DeviceKind};

    const PHONE: DeviceId = DeviceId([1; 32]);

    fn online(path: ConnectionPath, rtt_ms: u32) -> LinkState {
        LinkState::Online { path, rtt_ms }
    }

    fn offline() -> LinkState {
        LinkState::Offline { last_seen: Some(1) }
    }

    fn paired(id: DeviceId, link: LinkState) -> PairedDevice {
        PairedDevice {
            id,
            info: DeviceInfo {
                name: "Pixel".into(),
                kind: DeviceKind::Phone,
                os: "android".into(),
                os_ver: "16".into(),
                model: None,
                accent: None,
                screen: None,
                install_id: None,
                app: None,
            },
            paired_at: 0,
            link,
            can_wake: false,
            reconnect: true,
            removed_by_peer: false,
            bluetooth_only: false,
            bluetooth_only_there: false,
            can_be_bluetooth_only: false,
            sleeps: false,
            asleep: false,
            too_old: false,
        }
    }

    /// Observes a link the way the app does, with whether pages ask again.
    fn observe(
        links: &mut LinkTracker,
        link: &LinkState,
        session: Option<u64>,
        replayed: bool,
    ) -> (LinkChange, bool) {
        let before = links.session(&PHONE);
        let change = links.observe(PHONE, link, session, replayed);
        let new_session = matches!((before, session), (Some(a), Some(b)) if a != b);
        (change, change.asks_again(new_session, replayed))
    }

    #[test]
    fn only_a_new_connection_or_session_asks_the_phone_again() {
        let mut links = LinkTracker::default();
        let relay = || online(ConnectionPath::Relay, 80);
        let lan = || online(ConnectionPath::Lan, 10);
        assert_eq!(observe(&mut links, &lan(), Some(3), false), (LinkChange::Connected, true));
        // A link that flips between Wi-Fi and the relay on one session.
        for _ in 0..3 {
            assert_eq!(observe(&mut links, &relay(), Some(3), false), (LinkChange::Moved, false));
            assert_eq!(observe(&mut links, &lan(), Some(3), false), (LinkChange::Moved, false));
        }
        assert!(!observe(&mut links, &lan(), Some(3), false).1, "a round-trip time");
        // Its app restarted and came back another way, with no offline between.
        assert_eq!(observe(&mut links, &relay(), Some(4), false), (LinkChange::Moved, true));
        // Fell behind events: whatever was missed, pages ask again.
        assert_eq!(observe(&mut links, &relay(), Some(4), true), (LinkChange::Moved, true));
        assert_eq!(observe(&mut links, &offline(), None, false), (LinkChange::Disconnected, false));
        assert_eq!(observe(&mut links, &relay(), Some(5), false), (LinkChange::Connected, true));
    }

    #[test]
    fn a_new_round_trip_time_is_not_a_reconnect() {
        let mut links = LinkTracker::default();
        assert_eq!(
            links.observe(PHONE, &online(ConnectionPath::Lan, 10), Some(3), false),
            LinkChange::Connected
        );
        // Jitter as the heartbeat samples it: each moves 5 ms or more.
        for rtt in [40, 12, 30, 9] {
            assert_eq!(
                links.observe(PHONE, &online(ConnectionPath::Lan, rtt), Some(3), false),
                LinkChange::RoundTrip
            );
        }
    }

    #[test]
    fn coming_back_online_is_a_connect_once() {
        let mut links = LinkTracker::default();
        links.observe(PHONE, &online(ConnectionPath::Lan, 10), Some(3), false);
        assert_eq!(links.observe(PHONE, &offline(), None, false), LinkChange::Disconnected);
        assert_eq!(
            links.observe(PHONE, &LinkState::Offline { last_seen: Some(2) }, None, false),
            LinkChange::StillOffline
        );
        assert_eq!(
            links.observe(PHONE, &online(ConnectionPath::Lan, 10), Some(4), false),
            LinkChange::Connected
        );
        assert_eq!(
            links.observe(PHONE, &online(ConnectionPath::Lan, 30), Some(4), false),
            LinkChange::RoundTrip
        );
    }

    #[test]
    fn a_replaced_session_on_the_same_path_asks_again_but_is_no_connect() {
        let mut links = LinkTracker::default();
        links.observe(PHONE, &online(ConnectionPath::Lan, 10), Some(3), false);
        // The phone's app restarted and dialed again: no "offline" between.
        assert_eq!(
            links.observe(PHONE, &online(ConnectionPath::Lan, 18), Some(7), false),
            LinkChange::Replaced
        );
        assert!(LinkChange::Replaced.asks_again(true, false));
        assert_eq!(
            links.observe(PHONE, &online(ConnectionPath::Lan, 40), Some(7), false),
            LinkChange::RoundTrip
        );
    }

    #[test]
    fn a_link_read_after_its_session_ended_keeps_the_last_session() {
        let mut links = LinkTracker::default();
        links.observe(PHONE, &online(ConnectionPath::Lan, 10), Some(3), false);
        // Handled late: the session is already gone, so there's no number.
        assert_eq!(
            links.observe(PHONE, &online(ConnectionPath::Lan, 20), None, false),
            LinkChange::RoundTrip
        );
        assert_eq!(
            links.observe(PHONE, &online(ConnectionPath::Lan, 20), Some(5), false),
            LinkChange::Replaced
        );
    }

    #[test]
    fn a_path_change_is_a_move() {
        let mut links = LinkTracker::default();
        links.observe(PHONE, &online(ConnectionPath::Lan, 10), Some(3), false);
        assert_eq!(
            links.observe(PHONE, &online(ConnectionPath::Relay, 90), Some(3), false),
            LinkChange::Moved
        );
        assert_eq!(
            links.observe(PHONE, &online(ConnectionPath::Relay, 60), Some(3), false),
            LinkChange::RoundTrip
        );
        assert_eq!(links.observe(PHONE, &online(ConnectionPath::Usb, 1), Some(3), false), LinkChange::Moved);
    }

    #[test]
    fn first_sighting_online_is_a_connect_and_offline_is_nothing() {
        let mut links = LinkTracker::default();
        assert_eq!(links.observe(PHONE, &offline(), None, false), LinkChange::StillOffline);
        let other = DeviceId([2; 32]);
        assert_eq!(
            links.observe(other, &online(ConnectionPath::Relay, 80), None, false),
            LinkChange::Connected
        );
    }

    #[test]
    fn a_replayed_link_is_never_a_round_trip() {
        let mut links = LinkTracker::default();
        links.observe(PHONE, &online(ConnectionPath::Lan, 10), Some(3), false);
        assert_eq!(links.observe(PHONE, &online(ConnectionPath::Lan, 10), Some(3), true), LinkChange::Moved);
        // An offline then online that both fell in the gap: a new session.
        assert_eq!(
            links.observe(PHONE, &online(ConnectionPath::Lan, 10), Some(9), true),
            LinkChange::Connected
        );
    }

    #[test]
    fn a_connect_lost_in_a_lag_is_still_a_connect() {
        let mut links = LinkTracker::default();
        let (came, came_back) = (DeviceId([1; 32]), DeviceId([2; 32]));
        links.observe(came, &offline(), None, false);
        links.observe(came_back, &online(ConnectionPath::Lan, 10), Some(1), false);
        // Lost in the gap: `came` came online; `came_back` went offline and
        // came back on the same path, so its link reads the same as before.
        let devices = [
            paired(came, online(ConnectionPath::Lan, 10)),
            paired(came_back, online(ConnectionPath::Lan, 10)),
        ];
        let sessions = HashMap::from([(came, 5), (came_back, 6)]);
        let changes: Vec<LinkChange> = links
            .missed(&devices)
            .iter()
            .map(|e| match e {
                NodeEvent::LinkChanged { device, link } => {
                    links.observe(*device, link, sessions.get(device).copied(), true)
                }
                other => panic!("only links: {other:?}"),
            })
            .collect();
        assert_eq!(changes, [LinkChange::Connected, LinkChange::Connected]);
    }

    #[test]
    fn after_a_lag_online_devices_and_new_offlines_are_given_again() {
        let mut links = LinkTracker::default();
        let (stays, leaves, was_off, gone) =
            (DeviceId([1; 32]), DeviceId([2; 32]), DeviceId([3; 32]), DeviceId([4; 32]));
        links.observe(stays, &online(ConnectionPath::Lan, 10), Some(1), false);
        links.observe(leaves, &online(ConnectionPath::Lan, 10), Some(2), false);
        links.observe(was_off, &offline(), None, false);
        links.observe(gone, &online(ConnectionPath::Lan, 10), Some(4), false);
        let comes = DeviceId([5; 32]);
        // Read back after the lag: `gone` was unpaired, `comes` paired.
        let devices = [
            paired(stays, online(ConnectionPath::Lan, 30)),
            paired(leaves, offline()),
            paired(was_off, offline()),
            paired(comes, online(ConnectionPath::Relay, 70)),
        ];
        let missed = links.missed(&devices);
        let ids: Vec<DeviceId> = missed
            .iter()
            .map(|e| match e {
                NodeEvent::LinkChanged { device, .. } => *device,
                other => panic!("only links: {other:?}"),
            })
            .collect();
        assert_eq!(ids, [stays, leaves, comes]);
        assert!(!links.seen.contains_key(&gone), "an unpaired device is forgotten");
    }
}
