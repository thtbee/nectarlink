// SPDX-License-Identifier: GPL-3.0-or-later
//! The TLS crypto every connection uses: the device link, the USB tunnel check
//! and LocalSend. Key exchange offers the hybrid post-quantum group
//! (X25519MLKEM768) first, so what's recorded today can't be decrypted later
//! with a quantum computer, and keeps the classical groups after it for peers
//! and servers that don't have it yet: a NectarLink from before 0.1.7, other
//! LocalSend apps, most relays.

use std::sync::{Arc, LazyLock};

use rustls::crypto::{
    CryptoProvider,
    aws_lc_rs::{self, kx_group},
};

static PROVIDER: LazyLock<Arc<CryptoProvider>> = LazyLock::new(|| {
    let mut provider = aws_lc_rs::default_provider();
    // In the order offered; the other side takes the first it also has.
    provider.kx_groups = vec![kx_group::X25519MLKEM768, kx_group::X25519, kx_group::SECP256R1, kx_group::SECP384R1];
    Arc::new(provider)
});

/// The crypto provider for every TLS connection this device makes or takes.
pub(crate) fn provider() -> Arc<CryptoProvider> {
    PROVIDER.clone()
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustls::NamedGroup;

    #[test]
    fn the_hybrid_group_is_offered_first_and_the_classical_ones_stay() {
        let groups: Vec<NamedGroup> = provider().kx_groups.iter().map(|g| g.name()).collect();
        assert_eq!(
            groups,
            [NamedGroup::X25519MLKEM768, NamedGroup::X25519, NamedGroup::secp256r1, NamedGroup::secp384r1]
        );
    }
}
