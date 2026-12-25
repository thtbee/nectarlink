// SPDX-License-Identifier: MPL-2.0

use super::*;

impl Node {
    // ---- Unlock the PC with the phone (ADR 0009, docs/protocol/unlock.md) ----

    /// PC side: lets `phone` unlock this PC's locked session for the Windows
    /// user `user` (a security identifier; `user_name` is what the phone
    /// shows). The phone's owner agrees with a strong biometric. `password`
    /// is kept only sealed under a key the phone holds. Needs the `unlock`
    /// toggle on at both ends and a direct local connection.
    pub async fn unlock_enroll(
        &self,
        phone: DeviceId,
        user: &str,
        user_name: &str,
        password: crate::unlock::Secret,
    ) -> Result<()> {
        let session = self.connected(&phone)?;
        crate::unlock::enroll(&self.shared, &session, user, user_name, &password).await
    }

    /// Phone side: asks the paired PC to start a fresh biometric prompt. A Linux
    /// PC takes it while its lock screen waits for the phone
    /// ([`crate::linux_unlock::FROM_PHONE`]). `PcUnlockRefused` says why not, also once
    /// a Linux PC doesn't offer it any more because unlocking is off there.
    pub async fn unlock_from_phone(&self, pc: DeviceId) -> Result<()> {
        let session = self.connected(&pc)?;
        if self.shared.offers(&pc, crate::linux_unlock::PC)? {
            return crate::linux_unlock::request_from_phone(&self.shared, &session).await;
        }
        crate::unlock::request_from_phone(&self.shared, &session).await
    }

    /// PC side: asks `phone` to release `user`'s password for one unlock. The
    /// phone's owner confirms with their biometric. `Denied` when declined or
    /// locked out after repeated failures (a decline, no answer in time or a
    /// key that doesn't open the password count toward it); `Unsupported`
    /// when unlocking is off on either side or the phone stopped asking for a
    /// while; `Offline` when either side doesn't see the connection as local;
    /// `Declined` when the phone's prompt closed without its owner's answer
    /// (its system cancelled it, #929); `NotFound` when `user` isn't enrolled,
    /// the enrollment changed meanwhile, or the phone's key is gone (enroll
    /// again). None but `Denied` and `Timeout` count toward the lockout.
    pub async fn unlock_password(&self, phone: DeviceId, user: &str) -> Result<crate::unlock::Secret> {
        let session = self.connected(&phone)?;
        crate::unlock::password(&self.shared, &session, user).await
    }

    /// PC side: whether unlocking with a phone is locked out after repeated failures,
    /// so the lock screen can say so rather than "not confirmed".
    pub fn unlock_locked_out(&self) -> bool {
        lock(&self.shared.unlock_requests).locked_out(std::time::Instant::now()).is_some()
    }

    /// PC side: the Bluetooth beacon frame to broadcast now, or `None` when
    /// no paired phone needs one (`crate::beacon`). It changes every
    /// [`crate::beacon::WINDOW_SECS`]; call again at least that often.
    pub fn beacon_frame(&self) -> Option<[u8; crate::beacon::FRAME_LEN]> {
        let peers = self.shared.store.list_peers().ok()?;
        let for_proximity = self.shared.proximity_beacon_wanted(false);
        if !crate::beacon::wanted(peers.iter().map(|p| (p.info.kind, &p.caps)), for_proximity, false) {
            return None;
        }
        let key = self.shared.beacon_key().ok()?;
        Some(crate::beacon::frame(&key, crate::beacon::current_window()))
    }

    /// PC side: the beacon as a service UUID, for a PC that can't broadcast
    /// manufacturer data (macOS), or `None` when no paired phone that
    /// recognises that form needs it. Like [`Node::beacon_frame`], it changes
    /// every [`crate::beacon::WINDOW_SECS`].
    pub fn beacon_uuid(&self) -> Option<[u8; crate::beacon::UUID_LEN]> {
        let peers = self.shared.store.list_peers().ok()?;
        let for_proximity = self.shared.proximity_beacon_wanted(true);
        if !crate::beacon::wanted(peers.iter().map(|p| (p.info.kind, &p.caps)), for_proximity, true) {
            return None;
        }
        let key = self.shared.beacon_key().ok()?;
        Some(crate::beacon::uuid(&key, crate::beacon::current_window()))
    }

    /// Phone side: the service UUIDs `pc`'s beacon may show around now, for
    /// a PC that broadcasts that form (macOS); empty until `pc` has given its
    /// secret, or when it doesn't offer that form.
    pub fn peer_beacon_uuids(&self, pc: DeviceId) -> Vec<[u8; crate::beacon::UUID_LEN]> {
        if !self.shared.offers(&pc, crate::proximity::BEACON_UUID_CAP).unwrap_or(false) {
            return Vec::new();
        }
        match self.shared.store.peer_beacon_key(&pc) {
            Ok(Some(key)) => crate::beacon::uuids_around(&key, crate::beacon::current_window()),
            _ => Vec::new(),
        }
    }

    /// Phone side: this phone's proximity settings for PC `pc` (#862).
    pub fn proximity_settings(&self, pc: DeviceId) -> crate::proximity::Settings {
        self.shared.proximity_settings(&pc)
    }

    /// Phone side: changes this phone's proximity settings for PC `pc`. The
    /// PC hears the new limits with the next verdict.
    pub fn set_proximity_settings(&self, pc: DeviceId, settings: crate::proximity::Settings) -> Result<()> {
        if !self.shared.store.is_paired(&pc)? {
            return Err(Error::NotPaired);
        }
        self.shared.set_proximity_settings(pc, settings)
    }

    /// Phone side: whether this phone can listen for beacons (Bluetooth on,
    /// Nearby devices allowed, Android 12 or newer).
    pub fn set_proximity_radio(&self, radio: crate::proximity::Radio) {
        self.shared.set_proximity_radio(radio);
    }

    /// Phone side: "I'm at <PC>": counts as near PC `pc` for an hour, or
    /// cancels that.
    pub fn set_proximity_override(&self, pc: DeviceId, on: bool) {
        self.shared.set_proximity_override(pc, on);
    }

    /// Phone side: the app's scanner heard a beacon: the manufacturer data
    /// for company `0xFFFF` (13 bytes), or a 16-byte service UUID, at `rssi`
    /// dBm. Returns the paired PC it belongs to, if any.
    pub fn proximity_heard(&self, data: &[u8], rssi: i16) -> Option<DeviceId> {
        self.shared.proximity_heard(data, rssi)
    }

    /// Phone side: the PCs to listen for now, with the frames and UUIDs to
    /// filter on. It changes with each [`NodeEvent::Proximity`] and every
    /// [`crate::beacon::WINDOW_SECS`].
    pub fn proximity_scan_targets(&self) -> Vec<crate::proximity::ScanTarget> {
        self.shared.proximity_scan_targets()
    }

    /// Proximity with `peer`: on a phone, its verdict for PC `peer`; on a PC,
    /// what phone `peer` last said while connected.
    pub fn proximity(&self, peer: DeviceId) -> Option<crate::proximity::View> {
        self.shared.proximity_view(&peer).or_else(|| self.shared.proximity_report(&peer))
    }

    /// Phone side: the smoothed reading of PC `pc`'s beacon now, for
    /// "Measure where I sit" ([`crate::proximity::Thresholds::desk`]).
    pub fn proximity_median(&self, pc: DeviceId) -> Option<i16> {
        self.shared.proximity_median(&pc)
    }

    /// Whether automatic clipboard sync with `peer` is paused because the
    /// phone is away from the PC ("Clipboard sync only while I'm near").
    /// Sending it yourself still works.
    pub fn proximity_pauses_clipboard(&self, peer: DeviceId) -> bool {
        self.shared.proximity_pauses_clipboard(&peer)
    }

    /// PC side: whether this PC can broadcast its beacon, for phones that
    /// judge nearness by it (`pc.beacon_state`).
    pub async fn set_beacon_state(&self, beacon: crate::proximity::PcBeacon) {
        self.shared.set_own_beacon(beacon).await;
    }

    /// PC side: whether `phone` can show its proximity settings when asked
    /// ("Ask on phone"), while it's connected.
    pub fn can_ask_proximity_on_phone(&self, phone: DeviceId) -> bool {
        self.shared.offers(&phone, crate::proximity::ASK_CAP).unwrap_or(false)
    }

    /// PC side: asks `phone` to show its limits for this PC. False when it
    /// can't (not connected, or a version without it).
    pub async fn ask_proximity_on_phone(&self, phone: DeviceId) -> bool {
        self.shared.ask_proximity_on_phone(&phone).await
    }

    /// PC side: whether this PC has a "When phone moves away" or "When phone
    /// comes back" rule, and which phone its Settings show the reading of
    /// ("At the desk"), so phones judge nearness even with their limits off.
    pub async fn set_proximity_watch(&self, walk_away: bool, calibrating: Option<DeviceId>) {
        self.shared.set_proximity_watch(walk_away, calibrating).await;
    }

    /// Phone side: the frames `pc`'s beacon may show around now, to look for
    /// it; empty until `pc` has given its secret.
    pub fn peer_beacon_frames(&self, pc: DeviceId) -> Vec<[u8; crate::beacon::FRAME_LEN]> {
        match self.shared.store.peer_beacon_key(&pc) {
            Ok(Some(key)) => crate::beacon::frames_around(&key, crate::beacon::current_window()),
            _ => Vec::new(),
        }
    }

    /// Whether paired device `peer` offers `capability` (as last heard).
    pub fn peer_offers(&self, peer: DeviceId, capability: &str) -> bool {
        self.shared.offers(&peer, capability).unwrap_or(false)
    }

    /// PC side: the Windows users enrolled to unlock with `phone`, as
    /// `(security identifier, name)`.
    pub fn unlock_users(&self, phone: DeviceId) -> Result<Vec<(String, String)>> {
        Ok(self.shared.store.unlock_entries(&phone)?.into_iter().map(|e| (e.user, e.user_name)).collect())
    }

    /// PC side: stops `user` (or everyone) unlocking with `phone`. The phone
    /// is told now, or at its next connection.
    pub async fn unlock_forget(&self, phone: DeviceId, user: Option<&str>) -> Result<()> {
        crate::unlock::forget(&self.shared, &phone, user).await
    }

    /// Unlock forgets waiting for `peer`'s next connection, as (kind, user;
    /// `None` for everyone). Tests.
    #[doc(hidden)]
    pub fn debug_unlock_forgets_owed(&self, peer: &DeviceId) -> Vec<(String, Option<String>)> {
        let owed = self.shared.store.unlock_forget_pending(peer).unwrap_or_default();
        let mut owed: Vec<_> = owed.into_iter().map(|o| (o.kind, o.user)).collect();
        owed.sort();
        owed
    }

    /// Forgets as if telling `peer` failed (`kind` is [`crate::unlock::FORGET_UNLOCK`]
    /// or [`crate::unlock::FORGET_LINUX`]), or with `owed` false drops every
    /// forget owed to it, as an app that never sends them would. Tests.
    #[doc(hidden)]
    pub fn debug_unlock_forget_unsent(
        &self,
        peer: &DeviceId,
        kind: &str,
        user: Option<&str>,
        owed: bool,
    ) -> Result<()> {
        if owed {
            crate::unlock::record_forget(&self.shared, peer, kind, user)
        } else {
            self.shared.store.clear_unlock_forget_pending(peer)
        }
    }

    /// Enrolls a paired Android phone for this Linux account and returns its public key.
    /// The administrator's PAM enrollment tool decides whether to trust the key.
    pub async fn linux_unlock_enroll(&self, phone: DeviceId, uid: u32, user_name: &str) -> Result<Vec<u8>> {
        let session = self.connected(&phone)?;
        crate::linux_unlock::enroll(&self.shared, &session, uid, user_name).await
    }

    /// Why this PC refuses a Linux phone unlock with `phone` right now: its
    /// switch for the phone is off, or the connection isn't direct. `None`
    /// when this PC's own checks pass, so an [`Error::Denied`] came from the
    /// phone. For explaining a denial after the fact; the checks themselves
    /// run on every request.
    pub fn linux_unlock_refusal(&self, phone: DeviceId) -> Result<Option<crate::linux_unlock::Refusal>> {
        let session = self.connected(&phone)?;
        Ok(crate::linux_unlock::refusal(&self.shared, &session))
    }

    /// Asks the enrolled phone to sign one challenge. PAM independently verifies the signature.
    pub async fn linux_unlock_sign(
        &self,
        challenge: nectarlink_protocol::LinuxUnlockChallenge,
    ) -> Result<Vec<u8>> {
        if challenge.pc != self.shared.id {
            return Err(Error::Denied);
        }
        let session = self.connected(&challenge.phone)?;
        crate::linux_unlock::sign(&self.shared, &session, challenge).await
    }

    /// [`Self::linux_unlock_sign`] for a lock screen that asked to wait for a phone
    /// that's asleep ([`Self::is_asleep`]): it's asked as soon as its app is opened,
    /// within [`crate::linux_unlock::REQUEST_TTL`]. [`Error::Timeout`] when it
    /// wasn't. The same as `linux_unlock_sign` for any other phone.
    pub async fn linux_unlock_sign_when_awake(
        &self,
        challenge: nectarlink_protocol::LinuxUnlockChallenge,
    ) -> Result<Vec<u8>> {
        if challenge.pc != self.shared.id {
            return Err(Error::Denied);
        }
        if !self.shared.store.is_paired(&challenge.phone)? {
            return Err(Error::NotPaired);
        }
        crate::linux_unlock::sign_when_awake(&self.shared, challenge).await
    }

    /// Requests deletion of the phone's key. The PAM trust record is managed separately.
    /// Ok once the phone has dropped it or, when the phone can't be reached
    /// now, once it's noted for the phone's next connection.
    pub async fn linux_unlock_forget(&self, phone: DeviceId, uid: u32) -> Result<()> {
        if !self.shared.store.is_paired(&phone)? {
            return Err(Error::NotPaired);
        }
        if !self.shared.we_offer(crate::linux_unlock::PC) {
            return Err(Error::Unsupported);
        }
        let _cleanup = self.shared.linux_unlock_activity.begin_cleanup(phone);
        crate::unlock::record_forget(
            &self.shared,
            &phone,
            crate::unlock::FORGET_LINUX,
            Some(&uid.to_string()),
        )?;
        match crate::unlock::deliver_now(&self.shared, &phone).await {
            Err(error) if crate::unlock::retry_later(&error) => Ok(()),
            other => other,
        }
    }
}
