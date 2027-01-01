// SPDX-License-Identifier: MPL-2.0
//! The phone's signature on its answer to a PC's probe over adb
//! (`docs/protocol/elevated-usb.md` §5). The answer comes through a shell the PC can't
//! trust: any device in its adb can print another phone's ID. Only that phone has the key
//! its ID is the public half of.

use data_encoding::HEXLOWER;
use iroh::{SecretKey, Signature};

use super::*;

/// What the key signs here starts with this, so it's never taken for anything else it signs.
const LABEL: &[u8] = b"nectarlink-adb-phone-v0";

/// `LABEL || pc || nonce`: this PC's question and no other.
fn message(pc: &DeviceId, nonce: &[u8; NONCE_BYTES]) -> Vec<u8> {
    [LABEL, &pc.as_bytes()[..], &nonce[..]].concat()
}

/// The phone's side: its signature for `pc` and `nonce`, as lowercase hex. `None` when
/// `nonce` isn't one.
pub(crate) fn sign_probe(key: &SecretKey, pc: &DeviceId, nonce: &str) -> Option<String> {
    let nonce = parse_nonce(nonce)?;
    Some(HEXLOWER.encode(&key.sign(&message(pc, &nonce)).to_bytes()))
}

/// The PC's side: whether `signature` is `phone`'s own, for `pc` and `nonce`.
pub(super) fn signed_by(phone: &DeviceId, signature: &str, pc: &DeviceId, nonce: &str) -> bool {
    let check = || {
        let nonce = parse_nonce(nonce)?;
        let signature = HEXLOWER.decode(signature.as_bytes()).ok()?;
        let signature = Signature::try_from(signature.as_slice()).ok()?;
        crate::public_key(phone).ok()?.verify(&message(pc, &nonce), &signature).ok()
    };
    check().is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    const NONCE: &str = "00112233445566778899aabbccddeeff";
    const PC: DeviceId = DeviceId([3; 32]);

    #[test]
    fn a_signature_is_good_for_one_phone_one_pc_and_one_code() {
        let key = SecretKey::from_bytes(&[7; 32]);
        let phone = crate::device_id(&key.public());
        let other = crate::device_id(&SecretKey::from_bytes(&[8; 32]).public());
        let signature = sign_probe(&key, &PC, NONCE).unwrap();
        assert!(signed_by(&phone, &signature, &PC, NONCE));

        assert!(!signed_by(&other, &signature, &PC, NONCE), "another phone's name");
        assert!(!signed_by(&phone, &signature, &DeviceId([4; 32]), NONCE), "another PC's question");
        assert!(!signed_by(&phone, &signature, &PC, &NONCE.replace("ff", "fe")), "an earlier question");
        let changed = signature.replace(|c: char| c.is_ascii_digit(), "0");
        for broken in ["", "00", &signature[2..], changed.as_str()] {
            assert!(!signed_by(&phone, broken, &PC, NONCE), "{broken}");
        }
        assert_eq!(sign_probe(&key, &PC, "not a code"), None);
    }

    /// The bytes the protocol document gives, which another implementation signs too.
    #[test]
    fn what_is_signed_is_what_the_protocol_says() {
        let key = SecretKey::from_bytes(&[7; 32]);
        let mut bytes = b"nectarlink-adb-phone-v0".to_vec();
        bytes.extend([3; 32]);
        bytes.extend([
            0x00, 0x11, 0x22, 0x33, 0x44, 0x55, 0x66, 0x77, 0x88, 0x99, 0xaa, 0xbb, 0xcc, 0xdd, 0xee, 0xff,
        ]);
        let expected = HEXLOWER.encode(&key.sign(&bytes).to_bytes());
        assert_eq!(sign_probe(&key, &PC, NONCE), Some(expected));
        // Without the label it's worth nothing.
        let bare = HEXLOWER.encode(&key.sign(&bytes[23..]).to_bytes());
        assert!(!signed_by(&crate::device_id(&key.public()), &bare, &PC, NONCE));
    }
}
