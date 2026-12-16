// SPDX-License-Identifier: MPL-2.0
//! The TLS crypto every connection uses: the device link, the USB tunnel check
//! and LocalSend. Key exchange offers the hybrid post-quantum group
//! (X25519MLKEM768) first, so what's recorded today can't be decrypted later
//! with a quantum computer, and keeps the classical groups after it for peers
//! and servers that don't have it yet: a NectarLink from before 0.1.7, other
//! LocalSend apps, most relays.

use std::sync::{Arc, LazyLock};

use ring::{
    rand::{SecureRandom, SystemRandom},
    signature::{ECDSA_P256_SHA256_ASN1_SIGNING, EcdsaKeyPair, KeyPair},
};
use rustls::{
    ServerConfig,
    crypto::{
        CryptoProvider,
        aws_lc_rs::{self, kx_group},
    },
};
use rustls_pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};
use sha2::{Digest, Sha256};

use crate::{Error, Result};

static PROVIDER: LazyLock<Arc<CryptoProvider>> = LazyLock::new(|| {
    let mut provider = aws_lc_rs::default_provider();
    // In the order offered; the other side takes the first it also has.
    provider.kx_groups =
        vec![kx_group::X25519MLKEM768, kx_group::X25519, kx_group::SECP256R1, kx_group::SECP384R1];
    Arc::new(provider)
});

/// The crypto provider for every TLS connection this device makes or takes.
pub(crate) fn provider() -> Arc<CryptoProvider> {
    PROVIDER.clone()
}

/// An ephemeral in-memory self-signed ECDSA P-256 server certificate and key.
pub(crate) struct SelfSignedServerTls {
    pub config: Arc<ServerConfig>,
    pub fingerprint: String,
}

/// Generates a fresh in-memory ECDSA P-256 self-signed X.509 v3 certificate
/// with Common Name `common_name` and builds a `rustls::ServerConfig` using
/// [`provider`]. Private key material never touches disk.
pub(crate) fn generate_self_signed_server_tls(common_name: &str) -> Result<SelfSignedServerTls> {
    let rng = SystemRandom::new();
    let pkcs8_doc = EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_ASN1_SIGNING, &rng)
        .map_err(|_| Error::Internal("can't generate ECDSA key".into()))?;
    let key_pkcs8 = pkcs8_doc.as_ref().to_vec();
    let key_pair = EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_ASN1_SIGNING, &key_pkcs8, &rng)
        .map_err(|_| Error::Internal("can't parse generated ECDSA key".into()))?;

    let mut serial = [0u8; 16];
    rng.fill(&mut serial).map_err(|_| Error::Internal("RNG failure".into()))?;
    serial[0] &= 0x7F;
    if serial[0] == 0 {
        serial[0] = 1;
    }

    // ecdsa-with-SHA256 (1.2.840.10045.4.3.2)
    let sig_alg = der_seq(&[der_tlv(0x06, &[0x2A, 0x86, 0x48, 0xCE, 0x3D, 0x04, 0x03, 0x02])]);
    // CN = common_name (2.5.4.3)
    let cn_attr = der_seq(&[der_tlv(0x06, &[0x55, 0x04, 0x03]), der_tlv(0x0C, common_name.as_bytes())]);
    let name = der_seq(&[der_tlv(0x31, &cn_attr)]);
    // Validity: 2024-01-01 to 2036-01-01
    let validity = der_seq(&[der_tlv(0x17, b"240101000000Z"), der_tlv(0x17, b"360101000000Z")]);
    // SubjectPublicKeyInfo: id-ecPublicKey (1.2.840.10045.2.1) + prime256v1 (1.2.840.10045.3.1.7)
    let spki_alg = der_seq(&[
        der_tlv(0x06, &[0x2A, 0x86, 0x48, 0xCE, 0x3D, 0x02, 0x01]),
        der_tlv(0x06, &[0x2A, 0x86, 0x48, 0xCE, 0x3D, 0x03, 0x01, 0x07]),
    ]);
    let spki = der_seq(&[spki_alg, der_bit_string(key_pair.public_key().as_ref())]);

    let version = der_tlv(0xA0, &der_tlv(0x02, &[0x02]));
    let tbs =
        der_seq(&[version, der_tlv(0x02, &serial), sig_alg.clone(), name.clone(), validity, name, spki]);

    let signature =
        key_pair.sign(&rng, &tbs).map_err(|_| Error::Internal("can't sign certificate".into()))?;
    let cert_der = der_seq(&[tbs, sig_alg, der_bit_string(signature.as_ref())]);
    let fingerprint = data_encoding::HEXLOWER.encode(&Sha256::digest(&cert_der));

    let cert = CertificateDer::from(cert_der);
    let key = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(key_pkcs8));
    let config = ServerConfig::builder_with_provider(provider())
        .with_safe_default_protocol_versions()
        .map_err(|e| Error::Internal(e.to_string()))?
        .with_no_client_auth()
        .with_single_cert(vec![cert], key)
        .map_err(|e| Error::Internal(e.to_string()))?;

    Ok(SelfSignedServerTls { config: Arc::new(config), fingerprint })
}

fn der_tlv(tag: u8, body: &[u8]) -> Vec<u8> {
    let len = body.len();
    let mut out = Vec::with_capacity(4 + len);
    out.push(tag);
    if len < 128 {
        out.push(len as u8);
    } else if len <= 0xFF {
        out.push(0x81);
        out.push(len as u8);
    } else {
        out.push(0x82);
        out.push((len >> 8) as u8);
        out.push((len & 0xFF) as u8);
    }
    out.extend_from_slice(body);
    out
}

fn der_seq(items: &[Vec<u8>]) -> Vec<u8> {
    let total: usize = items.iter().map(Vec::len).sum();
    let mut body = Vec::with_capacity(total);
    for item in items {
        body.extend_from_slice(item);
    }
    der_tlv(0x30, &body)
}

fn der_bit_string(bytes: &[u8]) -> Vec<u8> {
    let mut body = Vec::with_capacity(1 + bytes.len());
    body.push(0x00);
    body.extend_from_slice(bytes);
    der_tlv(0x03, &body)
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
