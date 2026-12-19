// SPDX-License-Identifier: MPL-2.0

use super::*;

// ---- Self-signed X.509 v3 DER certificate & TLS configuration ----

pub(super) fn decode_stored_identity(stored: &StoredLocalSendState) -> Option<LocalSendIdentity> {
    if stored.cert_der_hex.is_empty() || stored.key_pkcs8_hex.is_empty() {
        return None;
    }
    let cert_der = data_encoding::HEXLOWER.decode(stored.cert_der_hex.as_bytes()).ok()?;
    let key_pkcs8 = data_encoding::HEXLOWER.decode(stored.key_pkcs8_hex.as_bytes()).ok()?;
    if cert_der.is_empty() || key_pkcs8.is_empty() {
        return None;
    }
    let fingerprint = cert_fingerprint(&cert_der);
    let id = LocalSendIdentity { cert_der, key_pkcs8, fingerprint };
    // Verify the stored key/cert builds a valid rustls ServerConfig.
    build_server_tls_config(&id).ok()?;
    Some(id)
}

pub(super) fn save_stored_state(
    data_dir: &Path,
    protector: &dyn KeyProtector,
    state: &StoredLocalSendState,
) -> Result<()> {
    fs::create_dir_all(data_dir)?;
    let plain = serde_json::to_vec(state).map_err(|e| Error::Internal(e.to_string()))?;
    let sealed = protector.protect(&plain)?;
    let path = data_dir.join(STATE_FILE);
    let tmp = path.with_extension("enc.tmp");
    fs::write(&tmp, &sealed)?;
    fs::rename(&tmp, &path)?;
    Ok(())
}

/// Generates an ECDSA P-256 PKCS#8 keypair and a self-signed X.509 v3 DER certificate
/// (`CN=LocalSend User`) using `ring`, returning the DER bytes and SHA-256 hex fingerprint.
pub(crate) fn generate_self_signed_identity() -> Result<LocalSendIdentity> {
    let rng = SystemRandom::new();
    let pkcs8_doc = EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_ASN1_SIGNING, &rng)
        .map_err(|_| Error::Internal("can't generate LocalSend ECDSA key".into()))?;
    let key_pkcs8 = pkcs8_doc.as_ref().to_vec();
    let key_pair = EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_ASN1_SIGNING, &key_pkcs8, &rng)
        .map_err(|_| Error::Internal("can't parse generated LocalSend ECDSA key".into()))?;

    let mut serial = [0u8; 16];
    rng.fill(&mut serial).map_err(|_| Error::Internal("RNG failure".into()))?;
    serial[0] &= 0x7F;
    if serial[0] == 0 {
        serial[0] = 1;
    }

    // ecdsa-with-SHA256 (1.2.840.10045.4.3.2)
    let sig_alg = der_seq(&[der_tlv(0x06, &[0x2A, 0x86, 0x48, 0xCE, 0x3D, 0x04, 0x03, 0x02])]);
    // CN = LocalSend User (2.5.4.3)
    let cn_attr = der_seq(&[der_tlv(0x06, &[0x55, 0x04, 0x03]), der_tlv(0x0C, b"LocalSend User")]);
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
        key_pair.sign(&rng, &tbs).map_err(|_| Error::Internal("can't sign LocalSend certificate".into()))?;
    let cert_der = der_seq(&[tbs, sig_alg, der_bit_string(signature.as_ref())]);
    let fingerprint = cert_fingerprint(&cert_der);

    Ok(LocalSendIdentity { cert_der, key_pkcs8, fingerprint })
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
    body.push(0x00); // 0 unused bits
    body.extend_from_slice(bytes);
    der_tlv(0x03, &body)
}

pub(super) fn build_server_tls_config(identity: &LocalSendIdentity) -> Result<ServerConfig> {
    let provider = crate::tls::provider();
    let cert = CertificateDer::from(identity.cert_der.clone());
    let key = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(identity.key_pkcs8.clone()));
    ServerConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .map_err(|e| Error::Internal(e.to_string()))?
        .with_no_client_auth()
        .with_single_cert(vec![cert], key)
        .map_err(|e| Error::Internal(e.to_string()))
}

pub(super) fn build_client_tls_config() -> Result<ClientConfig> {
    let provider = crate::tls::provider();
    let verifier = Arc::new(LocalSendCertVerifier(provider.clone()));
    let config = ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .map_err(|e| Error::Internal(e.to_string()))?
        .dangerous()
        .with_custom_certificate_verifier(verifier)
        .with_no_client_auth();
    Ok(config)
}

/// Accepts self-signed X.509 certificates presented by LocalSend peers on the LAN
/// while still verifying the TLS 1.2 / 1.3 handshake signature with `ring`.
#[derive(Debug)]
pub(super) struct LocalSendCertVerifier(pub(super) Arc<CryptoProvider>);

impl ServerCertVerifier for LocalSendCertVerifier {
    fn verify_server_cert(
        &self,
        _end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp_response: &[u8],
        _now: UnixTime,
    ) -> std::result::Result<ServerCertVerified, rustls::Error> {
        Ok(ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> std::result::Result<HandshakeSignatureValid, rustls::Error> {
        verify_tls12_signature(message, cert, dss, &self.0.signature_verification_algorithms)
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> std::result::Result<HandshakeSignatureValid, rustls::Error> {
        verify_tls13_signature(message, cert, dss, &self.0.signature_verification_algorithms)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.0.signature_verification_algorithms.supported_schemes()
    }
}
