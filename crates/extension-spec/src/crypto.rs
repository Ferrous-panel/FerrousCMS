use base64::engine::general_purpose::STANDARD as B64;
use base64::Engine as _;
use chrono::Utc;
use ed25519_dalek::{Signature, Signer as _, SigningKey, VerifyingKey};
use rand::rngs::OsRng;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use zeroize::Zeroizing;

use crate::{ExtensionKind, SpecError, EXTENSION_SPEC_VERSION};

pub const CHECKSUMS_FILENAME: &str = "CHECKSUMS.sha256";
pub const SIGNATURE_FILENAME: &str = "SIGNATURE.json";
const SIGNING_DOMAIN_PREFIX: &str = "FERROUS-EXT-SIG-V1";

#[derive(Clone)]
pub struct GeneratedKeypair {
    pub key_id: String,
    pub public_key_b64: String,
    pub secret_key_b64: Zeroizing<String>,
}

impl std::fmt::Debug for GeneratedKeypair {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GeneratedKeypair")
            .field("key_id", &self.key_id)
            .field("public_key_b64", &self.public_key_b64)
            .field("secret_key_b64", &"[REDACTED]")
            .finish()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IntegritySpec {
    #[serde(default = "default_sha256")]
    pub algorithm: String,
    #[serde(default = "default_checksums_file", alias = "checksums_file")]
    pub checksums_file: String,
    #[serde(default)]
    pub files: BTreeMap<String, String>,
}

fn default_sha256() -> String {
    "sha256".to_string()
}

fn default_checksums_file() -> String {
    CHECKSUMS_FILENAME.to_string()
}

impl Default for IntegritySpec {
    fn default() -> Self {
        Self {
            algorithm: default_sha256(),
            checksums_file: default_checksums_file(),
            files: BTreeMap::new(),
        }
    }
}

/// Optional inline `[signature]` table inside `theme.toml` or `plugin.toml`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SignatureBlock {
    pub algorithm: String,
    #[serde(alias = "key_id")]
    pub key_id: String,
    #[serde(alias = "public_key")]
    pub public_key: String,
    #[serde(default, alias = "signed_at")]
    pub signed_at: String,
    pub sig: String,
}

/// Detached `SIGNATURE.json` file placed inside a signed Spec v1 `.zip` package.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DetachedSignatureFile {
    #[serde(default = "default_spec_v1")]
    pub spec_version: u32,
    pub kind: ExtensionKind,
    pub id: String,
    pub version: String,
    pub algorithm: String,
    pub key_id: String,
    pub public_key: String,
    pub signed_at: String,
    pub checksums_sha256: String,
    pub signature: String,
}

const fn default_spec_v1() -> u32 {
    EXTENSION_SPEC_VERSION
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TrustedSigningKey {
    pub key_id: String,
    pub label: String,
    pub public_key: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SignatureStatus {
    VerifiedTrusted,
    VerifiedUntrustedKey,
    Unsigned,
    Invalid,
}

impl SignatureStatus {
    pub const fn as_str(&self) -> &'static str {
        match self {
            Self::VerifiedTrusted => "verified_trusted",
            Self::VerifiedUntrustedKey => "verified_untrusted_key",
            Self::Unsigned => "unsigned",
            Self::Invalid => "invalid",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SignatureVerificationReport {
    pub status: SignatureStatus,
    pub key_id: String,
    pub public_key: String,
    pub trusted_label: String,
    pub signed_at: String,
    pub checksums_sha256: String,
    pub file_count_verified: usize,
    pub message: String,
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    hex::encode(hasher.finalize())
}

pub fn compute_key_id(public_key_bytes: &[u8; 32]) -> String {
    let full = sha256_hex(public_key_bytes);
    let short = full.get(..16).unwrap_or(&full);
    format!("sha256:{short}")
}

/// Generates a fresh Ed25519 signing keypair using the OS CSPRNG.
pub fn generate_ed25519_keypair() -> GeneratedKeypair {
    let signing = SigningKey::generate(&mut OsRng);
    let verifying = signing.verifying_key();
    let pub_bytes = verifying.to_bytes();
    let sec_bytes = Zeroizing::new(signing.to_bytes());
    let key_id = compute_key_id(&pub_bytes);
    let public_key_b64 = B64.encode(pub_bytes);
    let secret_key_b64 = Zeroizing::new(B64.encode(*sec_bytes));
    GeneratedKeypair {
        key_id,
        public_key_b64,
        secret_key_b64,
    }
}

pub fn decode_key_32(raw: &str) -> Result<[u8; 32], SpecError> {
    let trimmed = raw.trim();
    let bytes = if trimmed.len() == 64 && trimmed.chars().all(|c| c.is_ascii_hexdigit()) {
        hex::decode(trimmed).map_err(|e| SpecError::Crypto(format!("invalid hex key: {e}")))?
    } else {
        B64.decode(trimmed)
            .map_err(|e| SpecError::Crypto(format!("invalid base64 key: {e}")))?
    };
    let arr: [u8; 32] = bytes
        .try_into()
        .map_err(|_| SpecError::Crypto("Ed25519 key must be exactly 32 bytes".to_string()))?;
    Ok(arr)
}

pub fn decode_sig_64(raw: &str) -> Result<[u8; 64], SpecError> {
    let trimmed = raw.trim();
    let bytes = if trimmed.len() == 128 && trimmed.chars().all(|c| c.is_ascii_hexdigit()) {
        hex::decode(trimmed)
            .map_err(|e| SpecError::Crypto(format!("invalid hex signature: {e}")))?
    } else {
        B64.decode(trimmed)
            .map_err(|e| SpecError::Crypto(format!("invalid base64 signature: {e}")))?
    };
    let arr: [u8; 64] = bytes
        .try_into()
        .map_err(|_| SpecError::Crypto("Ed25519 signature must be exactly 64 bytes".to_string()))?;
    Ok(arr)
}

/// Validates and normalizes an Ed25519 public key into `(key_id, canonical_base64)`.
pub fn parse_ed25519_public_key(raw: &str) -> Result<(String, String), SpecError> {
    let bytes = decode_key_32(raw)?;
    let vk = VerifyingKey::from_bytes(&bytes)
        .map_err(|e| SpecError::Crypto(format!("invalid Ed25519 public key: {e}")))?;
    let canon = vk.to_bytes();
    Ok((compute_key_id(&canon), B64.encode(canon)))
}

/// Computes canonical `CHECKSUMS.sha256` content for all package payload files
/// (excluding `CHECKSUMS.sha256` and `SIGNATURE.json`, sorted lexicographically by POSIX path).
pub fn build_canonical_checksums(files: &BTreeMap<String, Vec<u8>>) -> String {
    let mut lines = Vec::new();
    for (rel_path, content) in files {
        if rel_path == CHECKSUMS_FILENAME || rel_path == SIGNATURE_FILENAME {
            continue;
        }
        let digest = sha256_hex(content);
        lines.push(format!("{digest}  {rel_path}"));
    }
    if lines.is_empty() {
        String::new()
    } else {
        format!("{}\n", lines.join("\n"))
    }
}

/// Parses a `CHECKSUMS.sha256` file into a map of `rel_path -> sha256_hex`.
pub fn parse_checksums_file(raw: &str) -> Result<BTreeMap<String, String>, SpecError> {
    let mut out = BTreeMap::new();
    for (idx, line) in raw.lines().enumerate() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let (digest, path_raw) = trimmed.split_once("  ").ok_or_else(|| {
            SpecError::Integrity(format!(
                "malformed checksum line {} (expected '<64-hex>  <path>')",
                idx.saturating_add(1)
            ))
        })?;
        let d = digest.trim().to_ascii_lowercase();
        if d.len() != 64 || !d.chars().all(|c| c.is_ascii_hexdigit()) {
            return Err(SpecError::Integrity(format!(
                "invalid SHA-256 hex digest on line {}",
                idx.saturating_add(1)
            )));
        }
        let rel = path_raw.trim().replace('\\', "/");
        if rel.is_empty() || rel.starts_with('/') || rel.contains("..") {
            return Err(SpecError::Integrity(format!(
                "unsafe path '{rel}' in CHECKSUMS.sha256"
            )));
        }
        if out.insert(rel.clone(), d).is_some() {
            return Err(SpecError::Integrity(format!(
                "duplicate path '{rel}' in CHECKSUMS.sha256"
            )));
        }
    }
    Ok(out)
}

/// Canonical domain-separated message signed by Ed25519 for Spec v1 packages.
pub fn canonical_signing_message(
    kind: ExtensionKind,
    id: &str,
    version: &str,
    checksums_sha256: &str,
) -> Vec<u8> {
    format!(
        "{SIGNING_DOMAIN_PREFIX}\nkind={}\nid={id}\nversion={version}\nchecksums_sha256={checksums_sha256}\n",
        kind.as_str()
    )
    .into_bytes()
}

/// Signs raw bytes with an Ed25519 secret key (base64 or hex), returning `(key_id, public_key_b64, sig_b64)`.
pub fn sign_raw_message(
    message: &[u8],
    secret_key_raw: &str,
) -> Result<(String, String, String), SpecError> {
    let sec_bytes = Zeroizing::new(decode_key_32(secret_key_raw)?);
    let signing_key = SigningKey::from_bytes(&sec_bytes);
    let pub_bytes = signing_key.verifying_key().to_bytes();
    let key_id = compute_key_id(&pub_bytes);
    let sig = signing_key.sign(message);
    Ok((key_id, B64.encode(pub_bytes), B64.encode(sig.to_bytes())))
}

/// Verifies an Ed25519 signature strictly (`verify_strict`) against `public_key_raw`.
pub fn verify_raw_message(
    message: &[u8],
    public_key_raw: &str,
    sig_raw: &str,
) -> Result<(String, String), SpecError> {
    let pub_bytes = decode_key_32(public_key_raw)?;
    let sig_bytes = decode_sig_64(sig_raw)?;
    let verifying_key = VerifyingKey::from_bytes(&pub_bytes)
        .map_err(|e| SpecError::Crypto(format!("invalid Ed25519 public key: {e}")))?;
    let sig = Signature::from_bytes(&sig_bytes);
    verifying_key
        .verify_strict(message, &sig)
        .map_err(|_| SpecError::Crypto("Ed25519 signature verification failed".to_string()))?;
    let canon_pub = verifying_key.to_bytes();
    Ok((compute_key_id(&canon_pub), B64.encode(canon_pub)))
}

/// Generates `CHECKSUMS.sha256` and a signed `DetachedSignatureFile` (`SIGNATURE.json`) for a package.
pub fn sign_package_files(
    kind: ExtensionKind,
    id: &str,
    version: &str,
    files: &BTreeMap<String, Vec<u8>>,
    secret_key_raw: &str,
) -> Result<(String, DetachedSignatureFile), SpecError> {
    let checksums_txt = build_canonical_checksums(files);
    let checksums_sha256 = sha256_hex(checksums_txt.as_bytes());
    let msg = canonical_signing_message(kind, id, version, &checksums_sha256);
    let (key_id, public_key, signature) = sign_raw_message(&msg, secret_key_raw)?;
    let detached = DetachedSignatureFile {
        spec_version: EXTENSION_SPEC_VERSION,
        kind,
        id: id.to_string(),
        version: version.to_string(),
        algorithm: "ed25519".to_string(),
        key_id,
        public_key,
        signed_at: Utc::now().to_rfc3339(),
        checksums_sha256,
        signature,
    };
    Ok((checksums_txt, detached))
}

/// Verifies package file integrity (`CHECKSUMS.sha256` + optional inline `[integrity]`) and
/// cryptographic signature (`SIGNATURE.json` or inline `[signature]`) against `trusted_keys`.
///
/// Security semantics:
/// - Tampered file or bad signature -> `SignatureStatus::Invalid` (caller MUST hard-reject!).
/// - Valid signature + matching checksums + key in `trusted_keys` -> `VerifiedTrusted`.
/// - Valid signature + matching checksums + unknown key -> `VerifiedUntrustedKey`.
/// - No signature present (and any present checksums match) -> `Unsigned`.
pub fn verify_package_integrity(
    kind: ExtensionKind,
    id: &str,
    version: &str,
    files: &BTreeMap<String, Vec<u8>>,
    inline_integrity: Option<&IntegritySpec>,
    inline_sig: Option<&SignatureBlock>,
    trusted_keys: &[TrustedSigningKey],
) -> SignatureVerificationReport {
    let actual_checksums_txt = build_canonical_checksums(files);
    let actual_checksums_sha256 = sha256_hex(actual_checksums_txt.as_bytes());
    let payload_file_count = files
        .keys()
        .filter(|k| k.as_str() != CHECKSUMS_FILENAME && k.as_str() != SIGNATURE_FILENAME)
        .count();

    // 1. If inline `[integrity].files` is declared, every declared file MUST match SHA-256.
    if let Some(integ) = inline_integrity {
        for (rel, expected) in &integ.files {
            let Some(bytes) = files.get(rel) else {
                return invalid_report(
                    &actual_checksums_sha256,
                    format!("manifest integrity lists missing file '{rel}'"),
                );
            };
            let actual = sha256_hex(bytes);
            if !actual.eq_ignore_ascii_case(expected.trim()) {
                return invalid_report(
                    &actual_checksums_sha256,
                    format!("SHA-256 mismatch for file '{rel}'"),
                );
            }
        }
    }

    // 2. If `CHECKSUMS.sha256` exists, verify EVERY payload file is covered and matches exactly.
    let declared_checksums_bytes = files.get(CHECKSUMS_FILENAME);
    let mut verified_checksums_sha256 = actual_checksums_sha256.clone();
    if let Some(raw_bytes) = declared_checksums_bytes {
        let Ok(raw_str) = std::str::from_utf8(raw_bytes) else {
            return invalid_report(
                &actual_checksums_sha256,
                "CHECKSUMS.sha256 is not valid UTF-8".to_string(),
            );
        };
        let parsed = match parse_checksums_file(raw_str) {
            Ok(p) => p,
            Err(e) => return invalid_report(&actual_checksums_sha256, e.to_string()),
        };
        // Every payload file in the archive MUST appear in CHECKSUMS.sha256 (blocks smuggled files)
        for (rel, bytes) in files {
            if rel == CHECKSUMS_FILENAME || rel == SIGNATURE_FILENAME {
                continue;
            }
            let Some(expected) = parsed.get(rel) else {
                return invalid_report(
                    &actual_checksums_sha256,
                    format!("file '{rel}' in archive is missing from CHECKSUMS.sha256"),
                );
            };
            let actual = sha256_hex(bytes);
            if actual != *expected {
                return invalid_report(
                    &actual_checksums_sha256,
                    format!("SHA-256 mismatch for '{rel}' in CHECKSUMS.sha256"),
                );
            }
        }
        // Every entry in CHECKSUMS.sha256 MUST exist in the archive (blocks deleted files)
        for rel in parsed.keys() {
            if !files.contains_key(rel) {
                return invalid_report(
                    &actual_checksums_sha256,
                    format!("CHECKSUMS.sha256 references missing file '{rel}'"),
                );
            }
        }
        verified_checksums_sha256 = sha256_hex(raw_bytes);
    }

    // 3. Check detached `SIGNATURE.json` first (preferred Spec v1), else inline `[signature]`.
    if let Some(sig_bytes) = files.get(SIGNATURE_FILENAME) {
        let detached: DetachedSignatureFile = match serde_json::from_slice(sig_bytes) {
            Ok(d) => d,
            Err(e) => {
                return invalid_report(
                    &verified_checksums_sha256,
                    format!("corrupt SIGNATURE.json: {e}"),
                );
            }
        };
        if !detached.algorithm.eq_ignore_ascii_case("ed25519") {
            return invalid_report(
                &verified_checksums_sha256,
                format!("unsupported signature algorithm '{}'", detached.algorithm),
            );
        }
        if detached.kind != kind || detached.id != id || detached.version != version {
            return invalid_report(
                &verified_checksums_sha256,
                "SIGNATURE.json metadata (kind/id/version) does not match manifest".to_string(),
            );
        }
        if declared_checksums_bytes.is_none() {
            return invalid_report(
                &verified_checksums_sha256,
                "SIGNATURE.json present without CHECKSUMS.sha256".to_string(),
            );
        }
        if !detached
            .checksums_sha256
            .eq_ignore_ascii_case(&verified_checksums_sha256)
        {
            return invalid_report(
                &verified_checksums_sha256,
                "SIGNATURE.json checksumsSha256 does not match CHECKSUMS.sha256".to_string(),
            );
        }
        let msg = canonical_signing_message(kind, id, version, &verified_checksums_sha256);
        return finalize_ed25519_verification(
            &msg,
            &detached.public_key,
            &detached.key_id,
            &detached.signature,
            &detached.signed_at,
            &verified_checksums_sha256,
            payload_file_count,
            trusted_keys,
        );
    }

    if let Some(sig_block) = inline_sig {
        if !sig_block.algorithm.eq_ignore_ascii_case("ed25519") {
            return invalid_report(
                &verified_checksums_sha256,
                format!(
                    "unsupported inline signature algorithm '{}'",
                    sig_block.algorithm
                ),
            );
        }
        if declared_checksums_bytes.is_none() {
            return invalid_report(
                &verified_checksums_sha256,
                "manifest [signature] requires CHECKSUMS.sha256 in package".to_string(),
            );
        }
        let msg = canonical_signing_message(kind, id, version, &verified_checksums_sha256);
        return finalize_ed25519_verification(
            &msg,
            &sig_block.public_key,
            &sig_block.key_id,
            &sig_block.sig,
            &sig_block.signed_at,
            &verified_checksums_sha256,
            payload_file_count,
            trusted_keys,
        );
    }

    SignatureVerificationReport {
        status: SignatureStatus::Unsigned,
        key_id: String::new(),
        public_key: String::new(),
        trusted_label: String::new(),
        signed_at: String::new(),
        checksums_sha256: verified_checksums_sha256,
        file_count_verified: payload_file_count,
        message:
            "Package is NOT cryptographically signed (unsigned). Verify source before installing."
                .to_string(),
    }
}

#[allow(clippy::too_many_arguments)]
fn finalize_ed25519_verification(
    msg: &[u8],
    public_key_raw: &str,
    declared_key_id: &str,
    sig_raw: &str,
    signed_at: &str,
    checksums_sha256: &str,
    file_count_verified: usize,
    trusted_keys: &[TrustedSigningKey],
) -> SignatureVerificationReport {
    let (computed_key_id, canon_pub_b64) = match verify_raw_message(msg, public_key_raw, sig_raw) {
        Ok(pair) => pair,
        Err(e) => return invalid_report(checksums_sha256, e.to_string()),
    };
    if !declared_key_id.trim().is_empty() && declared_key_id.trim() != computed_key_id {
        return invalid_report(
            checksums_sha256,
            format!(
                "declared key_id '{declared_key_id}' does not match public key fingerprint '{computed_key_id}'"
            ),
        );
    }

    if let Some(trusted) = trusted_keys.iter().find(|k| {
        parse_ed25519_public_key(&k.public_key)
            .map(|(kid, pub_b64)| kid == computed_key_id && pub_b64 == canon_pub_b64)
            .unwrap_or(false)
    }) {
        SignatureVerificationReport {
            status: SignatureStatus::VerifiedTrusted,
            key_id: computed_key_id,
            public_key: canon_pub_b64,
            trusted_label: trusted.label.clone(),
            signed_at: signed_at.to_string(),
            checksums_sha256: checksums_sha256.to_string(),
            file_count_verified,
            message: format!(
                "Ed25519 signature verified against trusted publisher '{}'",
                trusted.label
            ),
        }
    } else {
        SignatureVerificationReport {
            status: SignatureStatus::VerifiedUntrustedKey,
            key_id: computed_key_id.clone(),
            public_key: canon_pub_b64,
            trusted_label: String::new(),
            signed_at: signed_at.to_string(),
            checksums_sha256: checksums_sha256.to_string(),
            file_count_verified,
            message: format!(
                "Ed25519 signature is mathematically valid ({computed_key_id}), but this publisher key is not yet in your Trusted Keys."
            ),
        }
    }
}

fn invalid_report(checksums_sha256: &str, reason: String) -> SignatureVerificationReport {
    SignatureVerificationReport {
        status: SignatureStatus::Invalid,
        key_id: String::new(),
        public_key: String::new(),
        trusted_label: String::new(),
        signed_at: String::new(),
        checksums_sha256: checksums_sha256.to_string(),
        file_count_verified: 0,
        message: reason,
    }
}
