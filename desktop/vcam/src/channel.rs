// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Names and access rules for one Windows virtual camera's shared memory.
//!
//! The app that creates the camera picks a random secret and passes its own
//! account SID and that secret to the media source as two attributes on the
//! camera. The source runs in the Frame Server service as LocalService and
//! creates the camera's frame and GPU mappings under names hashed from both.
//! Only that account, LocalService and SYSTEM can open them. Other accounts
//! signed in to the same PC can see that the names exist, but they can't open
//! them, and the name doesn't reveal the secret. Each camera, and so each
//! account, gets its own channel.

use sha2::{Digest, Sha256};

/// Camera attribute (string) holding the SID of the account that created the
/// camera. Set by the app on its `IMFVirtualCamera` before `Start`; Frame
/// Server hands it to the media source's activation object.
#[cfg(windows)]
pub const OWNER_SID_ATTRIBUTE: windows::core::GUID =
    windows::core::GUID::from_u128(0x7579b97f_6ce7_451a_9a8d_76c51670e80c);

/// Camera attribute (string) holding the camera's random secret, 32 lowercase
/// hex digits.
#[cfg(windows)]
pub const SECRET_ATTRIBUTE: windows::core::GUID =
    windows::core::GUID::from_u128(0x2ae6ee7f_8767_4e42_aa0e_91eeca515d6a);

/// Length of the secret in hex digits (128 bits).
const SECRET_HEX_LEN: usize = 32;
/// Most sub-authorities a SID can hold (`SID_MAX_SUB_AUTHORITIES`).
const MAX_SUB_AUTHORITIES: usize = 15;
/// Largest identifier authority a SID can hold (48 bits).
const MAX_AUTHORITY: u64 = (1 << 48) - 1;
/// Keeps these hashes apart from any other use of the same inputs.
const ID_DOMAIN: &[u8] = b"nectarlink-vcam-channel-v1";

/// One camera's private channel: who owns it and the names of its mappings.
#[derive(Clone, PartialEq, Eq)]
pub struct CameraChannel {
    owner_sid: String,
    secret: String,
    id: String,
}

impl std::fmt::Debug for CameraChannel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // The secret stays out of logs; the id is already visible as a name.
        f.debug_struct("CameraChannel").field("id", &self.id).finish_non_exhaustive()
    }
}

impl CameraChannel {
    /// The channel for `owner_sid` (a SID in its usual `S-1-...` text form)
    /// and `secret`, or `None` when either is malformed. The media source
    /// calls this with the camera's attributes, so nothing here trusts them:
    /// the SID ends up in an access list and must be digits and dashes only.
    pub fn new(owner_sid: &str, secret: &str) -> Option<Self> {
        if !is_plain_sid(owner_sid) || !is_secret(secret) {
            return None;
        }
        Some(Self {
            id: channel_id(owner_sid, secret),
            owner_sid: owner_sid.to_owned(),
            secret: secret.to_owned(),
        })
    }

    /// A new channel for `owner_sid` with `random` as its secret.
    pub fn with_random_secret(owner_sid: &str, random: [u8; 16]) -> Option<Self> {
        Self::new(owner_sid, &hex(&random))
    }

    pub fn owner_sid(&self) -> &str {
        &self.owner_sid
    }

    pub fn secret(&self) -> &str {
        &self.secret
    }

    /// 32 hex digits that name this channel's objects.
    pub fn id(&self) -> &str {
        &self.id
    }

    /// The frame mapping, created by the media source in the Frame Server.
    pub fn frame_name(&self) -> String {
        format!("Global\\NectarlinkVcamFrame_v3_{}", self.id)
    }

    /// The frame mapping when the media source runs in the app's own session
    /// (in-process, as in tests) and may not create global objects.
    pub fn local_frame_name(&self) -> String {
        format!("Local\\NectarlinkVcamFrame_v3_{}", self.id)
    }

    /// The GPU descriptor mapping, created by the media source.
    pub fn gpu_name(&self) -> String {
        format!("Global\\NectarlinkVcamGpu_v2_{}", self.id)
    }

    /// The GPU descriptor mapping in the app's own session.
    pub fn local_gpu_name(&self) -> String {
        format!("Local\\NectarlinkVcamGpu_v2_{}", self.id)
    }

    /// The event the camera sets while an app uses it, created by the app
    /// ([`crate::in_use`]). Unlike a mapping, a global event takes no privilege.
    pub fn in_use_name(&self) -> String {
        format!("Global\\NectarlinkVcamInUse_v1_{}", self.id)
    }

    /// Access list for that event: the system and the owning account fully,
    /// LocalService only to set it (and wait on it), nobody else.
    pub fn in_use_sddl(&self) -> String {
        format!("D:P(A;;GA;;;SY)(A;;0x100002;;;LS)(A;;GA;;;{})", self.owner_sid)
    }

    /// Access list for the channel's mappings and shared textures: the system
    /// and LocalService (the Frame Server's account) fully, the owning account
    /// read and write, nobody else. Protected, so nothing is inherited.
    pub fn access_sddl(&self) -> String {
        format!("D:P(A;;GA;;;SY)(A;;GA;;;LS)(A;;GRGW;;;{})", self.owner_sid)
    }
}

/// A SID in the text form `ConvertSidToStringSidW` writes for accounts:
/// `S-1-<authority>-<sub>[-<sub>...]`, decimal numbers without leading zeros,
/// one to 15 sub-authorities. Hex authorities (only used above 32 bits, never
/// by accounts) are refused.
fn is_plain_sid(sid: &str) -> bool {
    let Some(rest) = sid.strip_prefix("S-1-") else { return false };
    let mut parts = rest.split('-');
    let authority_ok = parts.next().is_some_and(|authority| decimal_at_most(authority, MAX_AUTHORITY));
    let mut subs = 0usize;
    for sub in parts {
        subs += 1;
        if subs > MAX_SUB_AUTHORITIES || !decimal_at_most(sub, u64::from(u32::MAX)) {
            return false;
        }
    }
    authority_ok && subs > 0
}

/// `text` is a canonical ASCII decimal number no larger than `max`.
fn decimal_at_most(text: &str, max: u64) -> bool {
    !text.is_empty()
        && text.len() <= 20
        && text.bytes().all(|b| b.is_ascii_digit())
        && (text == "0" || !text.starts_with('0'))
        && text.parse::<u64>().is_ok_and(|value| value <= max)
}

fn is_secret(secret: &str) -> bool {
    secret.len() == SECRET_HEX_LEN && secret.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// First 16 bytes of SHA-256 over the owner and the secret, in hex. Binding
/// the owner in means the same secret with another SID names another channel.
fn channel_id(owner_sid: &str, secret: &str) -> String {
    let digest = Sha256::new()
        .chain_update(ID_DOMAIN)
        .chain_update([0u8])
        .chain_update(owner_sid.as_bytes())
        .chain_update([0u8])
        .chain_update(secret.as_bytes())
        .finalize();
    hex(&digest.as_slice()[..16])
}

fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    bytes.iter().fold(String::with_capacity(bytes.len() * 2), |mut out, b| {
        let _ = write!(out, "{b:02x}");
        out
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALICE: &str = "S-1-5-21-3623811015-3361044348-30300820-1013";
    const BOB: &str = "S-1-5-21-3623811015-3361044348-30300820-1014";
    const SECRET: &str = "00112233445566778899aabbccddeeff";

    #[test]
    fn account_sids_get_a_channel() {
        for sid in [ALICE, "S-1-12-1-1234567890-1234567890-1234567890-1234567890", "S-1-5-18", "S-1-0-0"] {
            assert!(CameraChannel::new(sid, SECRET).is_some(), "{sid}");
        }
        let max_subs = format!("S-1-5{}", "-4294967295".repeat(MAX_SUB_AUTHORITIES));
        assert!(CameraChannel::new(&max_subs, SECRET).is_some());
        assert!(CameraChannel::new("S-1-281474976710655-1", SECRET).is_some());
    }

    #[test]
    fn owner_must_be_a_plain_sid() {
        let too_many_subs = format!("S-1-5{}", "-1".repeat(MAX_SUB_AUTHORITIES + 1));
        for sid in [
            "",
            "S-1",
            "S-1-",
            "S-1-5",
            "S-1-5-",
            "S-1-5--21",
            "s-1-5-21-1",
            "S-2-5-21-1",
            "S-1-5-21-1)(A;;GA;;;WD)",
            "S-1-5-21-1 ",
            " S-1-5-21-1",
            "S-1-5-21-+1",
            "S-1-5-021-1",
            "S-1-5-21-4294967296",
            "S-1-281474976710656-1",
            "S-1-0x5-21",
            "S-1-5-21-\u{0661}",
            "WD",
            "IU",
            too_many_subs.as_str(),
        ] {
            assert!(CameraChannel::new(sid, SECRET).is_none(), "{sid:?}");
        }
    }

    #[test]
    fn secret_must_be_32_lowercase_hex_digits() {
        for secret in [
            "",
            "00112233445566778899aabbccddeef",
            "00112233445566778899aabbccddeeff0",
            "00112233445566778899AABBCCDDEEFF",
            "00112233445566778899aabbccddeefg",
            "00112233445566778899aabbccddee)f",
        ] {
            assert!(CameraChannel::new(ALICE, secret).is_none(), "{secret:?}");
        }
    }

    #[test]
    fn names_depend_on_both_the_owner_and_the_secret() {
        let alice = CameraChannel::new(ALICE, SECRET).unwrap();
        assert_eq!(alice, CameraChannel::new(ALICE, SECRET).unwrap());
        let bob = CameraChannel::new(BOB, SECRET).unwrap();
        let other_secret = CameraChannel::new(ALICE, "ffeeddccbbaa99887766554433221100").unwrap();
        assert_ne!(alice.id(), bob.id());
        assert_ne!(alice.id(), other_secret.id());
        assert_ne!(bob.id(), other_secret.id());

        assert_eq!(alice.id().len(), 32);
        assert!(alice.id().bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')));
        assert!(!alice.id().contains(SECRET), "the name must not carry the secret");
        assert!(!alice.frame_name().contains("3623811015"), "the name must not carry the SID");
        assert_eq!(alice.frame_name(), format!("Global\\NectarlinkVcamFrame_v3_{}", alice.id()));
        assert_eq!(alice.local_frame_name(), format!("Local\\NectarlinkVcamFrame_v3_{}", alice.id()));
        assert_eq!(alice.gpu_name(), format!("Global\\NectarlinkVcamGpu_v2_{}", alice.id()));
        assert_eq!(alice.local_gpu_name(), format!("Local\\NectarlinkVcamGpu_v2_{}", alice.id()));
        assert_eq!(alice.in_use_name(), format!("Global\\NectarlinkVcamInUse_v1_{}", alice.id()));
        for name in [
            alice.frame_name(),
            alice.local_frame_name(),
            alice.gpu_name(),
            alice.local_gpu_name(),
            alice.in_use_name(),
        ] {
            // One namespace prefix, then a single object name within MAX_PATH.
            assert_eq!(name.matches('\\').count(), 1, "{name}");
            assert!(name.len() < 260, "{name}");
        }
    }

    #[test]
    fn the_id_is_a_stable_hash() {
        // Pins the derivation: the app and an installed media source of the
        // same version must always agree on the names.
        let channel = CameraChannel::new(ALICE, SECRET).unwrap();
        let mut input = Vec::new();
        input.extend_from_slice(b"nectarlink-vcam-channel-v1\0");
        input.extend_from_slice(ALICE.as_bytes());
        input.push(0);
        input.extend_from_slice(SECRET.as_bytes());
        assert_eq!(channel.id(), hex(&Sha256::digest(&input).as_slice()[..16]));
    }

    #[test]
    fn access_list_names_only_the_owner_the_camera_service_and_the_system() {
        let channel = CameraChannel::new(ALICE, SECRET).unwrap();
        assert_eq!(channel.access_sddl(), format!("D:P(A;;GA;;;SY)(A;;GA;;;LS)(A;;GRGW;;;{ALICE})"));
        assert_eq!(channel.in_use_sddl(), format!("D:P(A;;GA;;;SY)(A;;0x100002;;;LS)(A;;GA;;;{ALICE})"));
        for group in [";IU)", ";BA)", ";WD)", ";AU)", ";BU)"] {
            assert!(!channel.access_sddl().contains(group), "{group}");
            assert!(!channel.in_use_sddl().contains(group), "{group}");
        }
    }

    #[test]
    fn a_random_secret_is_written_as_hex() {
        let channel = CameraChannel::with_random_secret(ALICE, [0xab; 16]).unwrap();
        assert_eq!(channel.secret(), "ab".repeat(16));
        assert_eq!(channel.owner_sid(), ALICE);
        assert!(CameraChannel::with_random_secret("nobody", [0; 16]).is_none());
    }

    #[test]
    fn debug_output_leaves_out_the_secret_and_the_owner() {
        let channel = CameraChannel::new(ALICE, SECRET).unwrap();
        let shown = format!("{channel:?}");
        assert!(shown.contains(channel.id()));
        assert!(!shown.contains(SECRET));
        assert!(!shown.contains(ALICE));
    }
}
