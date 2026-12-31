// SPDX-License-Identifier: MPL-2.0
//! The doorbell's setup (docs/protocol/doorbell.md). `doorbell.setup` and
//! `doorbell.forget` have no body.

use serde::{Deserialize, Serialize};

/// `doorbell.offer`: the key a PC and an iPhone make and check rings with.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DoorbellOffer {
    /// 32 bytes.
    #[serde(with = "serde_bytes")]
    pub key: Vec<u8>,
}

/// Never prints the key.
impl std::fmt::Debug for DoorbellOffer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DoorbellOffer").finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Envelope, messages::types};

    #[test]
    fn the_key_goes_as_bytes_and_never_into_a_log() {
        let offer = DoorbellOffer { key: vec![0xAB; 32] };
        let env = Envelope::new(types::DOORBELL_OFFER, &offer).unwrap();
        assert_eq!(env.body::<DoorbellOffer>().unwrap(), offer);
        assert!(!format!("{offer:?}").contains("171"));
    }
}
