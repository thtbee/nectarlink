// SPDX-License-Identifier: MPL-2.0
//! How the app shows an agent's command that it's the app, before the command
//! sends its token: another program can hold the port after a crash. Both sides
//! know the token's hash, which never goes over the connection:
//!
//! 1. The command asks `GET /v2/hello` with [`who`] it is and a new nonce.
//! 2. The app answers with the [`proof`] for that nonce and its own port, so an
//!    answer fetched from the app by a program on another port doesn't fit.
//!
//! The widget command asks the local API the same with `GET /v1/hello`, which
//! answers with [`api_proof`]: words of its own, so neither proof fits the other.
//!
//! `nectarlink-mcp` has the other side (`client.rs`), with the same test values.

use hmac::{Hmac, KeyInit, Mac};
use sha2::Sha256;

fn keyed(token_hash: &str, message: &str) -> String {
    let mut mac =
        Hmac::<Sha256>::new_from_slice(token_hash.as_bytes()).expect("HMAC takes a key of any length");
    mac.update(message.as_bytes());
    data_encoding::HEXLOWER.encode(&mac.finalize().into_bytes())
}

/// What names an agent without giving its token away.
pub fn who(token_hash: &str) -> String {
    keyed(token_hash, "nectarlink agents who v1")
}

/// The app's answer to `nonce` on `port`; `None` for something that isn't a nonce.
pub fn proof(token_hash: &str, nonce: &str, port: u16) -> Option<String> {
    is_nonce(nonce).then(|| keyed(token_hash, &format!("nectarlink agents app v1|{nonce}|{port}")))
}

/// The local API's answer to `nonce` on `port`; `None` for something that isn't a nonce.
pub fn api_proof(token_hash: &str, nonce: &str, port: u16) -> Option<String> {
    is_nonce(nonce).then(|| keyed(token_hash, &format!("nectarlink local api v1|{nonce}|{port}")))
}

fn is_nonce(nonce: &str) -> bool {
    nonce.len() == 32 && nonce.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The same values as in `nectarlink-mcp`: the two sides must agree.
    #[test]
    fn the_proof_covers_the_token_the_nonce_and_the_port() {
        let hash = crate::store::token_hash(&"ab".repeat(32));
        assert_eq!(who(&hash), "016ab70d9d9c8a480e62b7664ae571809661865e57bb80dfa80a9527dec6bd81");
        let nonce = "00112233445566778899aabbccddeeff";
        assert_eq!(
            proof(&hash, nonce, 53321).as_deref(),
            Some("696ede28bd276db5b09f656405d3f78444902b41f33d2ec471380f5dbda428b8")
        );
        assert_eq!(
            api_proof(&hash, nonce, 53320).as_deref(),
            Some("9474eaae11d2522f2d7e9ee09b6e14d2d7d23ff4d371724dba4daf842e13c417")
        );
        assert_ne!(api_proof(&hash, nonce, 53321), proof(&hash, nonce, 53321));
        assert_ne!(proof(&hash, nonce, 53322), proof(&hash, nonce, 53321));
        assert_ne!(proof(&crate::store::token_hash("x"), nonce, 53321), proof(&hash, nonce, 53321));
        for bad in ["", "0011", "00112233445566778899AABBCCDDEEFF", "0011223344556677889|aabbccddeeff"] {
            assert_eq!(proof(&hash, bad, 53321), None, "{bad}");
            assert_eq!(api_proof(&hash, bad, 53320), None, "{bad}");
        }
    }
}
