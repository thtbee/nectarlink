// SPDX-License-Identifier: MPL-2.0
//! The TLS crypto every connection uses: the device link, the USB tunnel check
//! and LocalSend. Key exchange offers the hybrid post-quantum group
//! (X25519MLKEM768) first, so what's recorded today can't be decrypted later
//! with a quantum computer, and keeps the classical groups after it for peers
//! and servers that don't have it yet: a NectarLink from before 0.1.7, other
//! LocalSend apps, most relays.

use std::{
    fmt,
    net::Ipv4Addr,
    sync::{Arc, LazyLock},
    time::{SystemTime, UNIX_EPOCH},
};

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
use zeroize::Zeroizing;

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

/// A self-signed ECDSA P-256 server certificate and key configuration.
pub(crate) struct SelfSignedServerTls {
    pub config: Arc<ServerConfig>,
    pub fingerprint: String,
}

/// Raw DER certificate and zeroized PKCS#8 private key for persisting or
/// rebuilding a self-signed server TLS config. `Debug` redacts the private key.
#[derive(Clone)]
pub(crate) struct SelfSignedCertMaterial {
    pub cert_der: Vec<u8>,
    pub key_pkcs8: Zeroizing<Vec<u8>>,
    pub fingerprint: String,
    pub not_after_unix: u64,
    pub san_ips: Vec<Ipv4Addr>,
}

impl fmt::Debug for SelfSignedCertMaterial {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SelfSignedCertMaterial")
            .field("cert_bytes", &self.cert_der.len())
            .field("fingerprint", &self.fingerprint)
            .finish_non_exhaustive()
    }
}

/// Generates a fresh ECDSA P-256 self-signed X.509 v3 certificate with
/// `BasicConstraints(CA:FALSE)`, `KeyUsage(digitalSignature)`,
/// `ExtendedKeyUsage(serverAuth)`, and `SubjectAlternativeName` (including any
/// `san_ips`). Validity runs from 5 minutes ago for 5 years so file managers
/// can pin the install's certificate without frequent spurious trust warnings.
pub(crate) fn generate_self_signed_cert_material(
    common_name: &str,
    san_ips: &[Ipv4Addr],
) -> Result<SelfSignedCertMaterial> {
    let rng = SystemRandom::new();
    let pkcs8_doc = EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_ASN1_SIGNING, &rng)
        .map_err(|_| Error::Internal("can't generate ECDSA key".into()))?;
    let key_pkcs8 = Zeroizing::new(pkcs8_doc.as_ref().to_vec());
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

    // Validity: now - 5 min to now + 5 years (fallback if system clock is invalid).
    let now_secs = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let (not_before, not_after, not_after_unix) = if now_secs >= 1_577_836_800 {
        // >= 2020-01-01
        let start = now_secs.saturating_sub(5 * 60);
        let end = now_secs.saturating_add(5 * 365 * 86_400 + 86_400);
        (der_time(start), der_time(end), end)
    } else {
        // Fallback: 2024-01-01T00:00:00Z .. 2036-01-01T00:00:00Z
        (der_tlv(0x17, b"240101000000Z"), der_tlv(0x17, b"360101000000Z"), 2_082_758_400)
    };
    let validity = der_seq(&[not_before, not_after]);

    // SubjectPublicKeyInfo: id-ecPublicKey (1.2.840.10045.2.1) + prime256v1 (1.2.840.10045.3.1.7)
    let spki_alg = der_seq(&[
        der_tlv(0x06, &[0x2A, 0x86, 0x48, 0xCE, 0x3D, 0x02, 0x01]),
        der_tlv(0x06, &[0x2A, 0x86, 0x48, 0xCE, 0x3D, 0x03, 0x01, 0x07]),
    ]);
    let spki = der_seq(&[spki_alg, der_bit_string(key_pair.public_key().as_ref())]);

    // X.509 v3 Extensions:
    // 1. BasicConstraints (2.5.29.19), critical = TRUE, cA = FALSE (empty SEQUENCE)
    let ext_basic_constraints =
        der_seq(&[der_tlv(0x06, &[0x55, 0x1D, 0x13]), der_tlv(0x01, &[0xFF]), der_tlv(0x04, &der_seq(&[]))]);
    // 2. KeyUsage (2.5.29.15), critical = TRUE, digitalSignature (bit 0 -> 0x80, 7 unused bits)
    let ext_key_usage = der_seq(&[
        der_tlv(0x06, &[0x55, 0x1D, 0x0F]),
        der_tlv(0x01, &[0xFF]),
        der_tlv(0x04, &der_tlv(0x03, &[0x07, 0x80])),
    ]);
    // 3. ExtendedKeyUsage (2.5.29.37), id-kp-serverAuth (1.3.6.1.5.5.7.3.1)
    let eku_val = der_seq(&[der_tlv(0x06, &[0x2B, 0x06, 0x01, 0x05, 0x05, 0x07, 0x03, 0x01])]);
    let ext_eku = der_seq(&[der_tlv(0x06, &[0x55, 0x1D, 0x25]), der_tlv(0x04, &eku_val)]);
    // 4. SubjectAlternativeName (2.5.29.17): dNSName "nectarlink.local" + bound IPv4 SANs
    let mut san_entries = Vec::with_capacity(1 + san_ips.len());
    san_entries.push(der_tlv(0x82, b"nectarlink.local"));
    let mut seen_ips = Vec::with_capacity(san_ips.len());
    for &ip in san_ips {
        if !seen_ips.contains(&ip) {
            seen_ips.push(ip);
            san_entries.push(der_tlv(0x87, &ip.octets()));
        }
    }
    let ext_san = der_seq(&[der_tlv(0x06, &[0x55, 0x1D, 0x11]), der_tlv(0x04, &der_seq(&san_entries))]);
    let extensions = der_tlv(0xA3, &der_seq(&[ext_basic_constraints, ext_key_usage, ext_eku, ext_san]));

    let version = der_tlv(0xA0, &der_tlv(0x02, &[0x02]));
    let tbs = der_seq(&[
        version,
        der_tlv(0x02, &serial),
        sig_alg.clone(),
        name.clone(),
        validity,
        name,
        spki,
        extensions,
    ]);

    let signature =
        key_pair.sign(&rng, &tbs).map_err(|_| Error::Internal("can't sign certificate".into()))?;
    let cert_der = der_seq(&[tbs, sig_alg, der_bit_string(signature.as_ref())]);
    let fingerprint = data_encoding::HEXLOWER.encode(&Sha256::digest(&cert_der));

    Ok(SelfSignedCertMaterial { cert_der, key_pkcs8, fingerprint, not_after_unix, san_ips: seen_ips })
}

/// Builds a `rustls::ServerConfig` from DER certificate + zeroized PKCS#8 key
/// bytes using [`provider`], with TLS session tickets configured for FTPS
/// data-channel session resumption.
pub(crate) fn build_self_signed_server_tls(
    cert_der: Vec<u8>,
    key_pkcs8: Zeroizing<Vec<u8>>,
) -> Result<SelfSignedServerTls> {
    let fingerprint = data_encoding::HEXLOWER.encode(&Sha256::digest(&cert_der));
    let cert = CertificateDer::from(cert_der);
    let key = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(key_pkcs8.as_slice().to_vec()));
    let mut config = ServerConfig::builder_with_provider(provider())
        .with_safe_default_protocol_versions()
        .map_err(|e| Error::Internal(e.to_string()))?
        .with_no_client_auth()
        .with_single_cert(vec![cert], key)
        .map_err(|e| Error::Internal(e.to_string()))?;
    // Issue 16 TLS 1.3 tickets per handshake so long bursts of sequential
    // write-only STOR uploads don't exhaust a single-use ticket pool before
    // the next LIST/RETR replenishes it, while staying comfortably below
    // BoringSSL/Conscrypt's 32 consecutive post-handshake record cap (~3 KiB).
    config.send_tls13_tickets = 16;

    Ok(SelfSignedServerTls { config: Arc::new(config), fingerprint })
}

/// Generates a fresh in-memory ECDSA P-256 self-signed X.509 v3 certificate
/// with Common Name `common_name` and builds a `rustls::ServerConfig` using
/// [`provider`]. Callers that need per-install persistence use
/// [`generate_self_signed_cert_material`] and [`build_self_signed_server_tls`].
#[allow(dead_code)]
pub(crate) fn generate_self_signed_server_tls(common_name: &str) -> Result<SelfSignedServerTls> {
    let mat = generate_self_signed_cert_material(common_name, &[])?;
    build_self_signed_server_tls(mat.cert_der, mat.key_pkcs8)
}

/// Encodes a Unix timestamp (seconds) as DER UTCTime (1950..=2049) or
/// GeneralizedTime (2050+).
fn der_time(unix_secs: u64) -> Vec<u8> {
    let days = (unix_secs / 86_400) as i64;
    let rem = (unix_secs % 86_400) as u32;
    let hour = rem / 3600;
    let min = (rem % 3600) / 60;
    let sec = rem % 60;

    // Howard Hinnant's civil_from_days algorithm.
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u32;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = i64::from(yoe) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = y + i64::from(month <= 2);

    if (1950..=2049).contains(&year) {
        let yy = (year % 100).unsigned_abs();
        let text = format!("{yy:02}{month:02}{day:02}{hour:02}{min:02}{sec:02}Z");
        der_tlv(0x17, text.as_bytes())
    } else {
        let text = format!("{year:04}{month:02}{day:02}{hour:02}{min:02}{sec:02}Z");
        der_tlv(0x18, text.as_bytes())
    }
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

    #[test]
    fn self_signed_cert_includes_x509_extensions_san_and_builds_server_config() {
        let ip = Ipv4Addr::new(192, 168, 1, 42);
        let mat = generate_self_signed_cert_material("NectarLink FTP", &[ip, ip]).unwrap();
        assert_eq!(mat.fingerprint.len(), 64);
        assert!(mat.fingerprint.bytes().all(|b| b.is_ascii_hexdigit()));
        // BasicConstraints (2.5.29.19), KeyUsage (2.5.29.15), EKU serverAuth, SAN IP.
        assert!(mat.cert_der.windows(3).any(|w| w == [0x55, 0x1D, 0x13]));
        assert!(mat.cert_der.windows(3).any(|w| w == [0x55, 0x1D, 0x0F]));
        assert!(mat.cert_der.windows(8).any(|w| w == [0x2B, 0x06, 0x01, 0x05, 0x05, 0x07, 0x03, 0x01]));
        assert!(mat.cert_der.windows(6).any(|w| w == [0x87, 0x04, 192, 168, 1, 42]));

        assert_eq!(mat.san_ips, vec![ip]);
        assert!(mat.not_after_unix > 1_577_836_800);

        let built = build_self_signed_server_tls(mat.cert_der, mat.key_pkcs8).unwrap();
        assert_eq!(built.fingerprint, mat.fingerprint);
        assert_eq!(built.config.send_tls13_tickets, 16);
    }

    #[test]
    fn der_time_encodes_utc_and_generalized_time() {
        // 2024-01-01T00:00:00Z = 1704067200
        let utc = der_time(1_704_067_200);
        assert_eq!(utc[0], 0x17);
        assert_eq!(&utc[2..], b"240101000000Z");

        // 2050-01-01T00:00:00Z = 2524608000
        let generalized = der_time(2_524_608_000);
        assert_eq!(generalized[0], 0x18);
        assert_eq!(&generalized[2..], b"20500101000000Z");
    }
}
