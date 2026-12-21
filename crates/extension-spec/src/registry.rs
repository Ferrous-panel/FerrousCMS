use serde::{Deserialize, Serialize};

use crate::crypto::{parse_ed25519_public_key, sha256_hex, sign_raw_message, verify_raw_message};
use crate::{
    validate_extension_id, validate_semver, ExtensionKind, SpecError, EXTENSION_SPEC_VERSION,
};

const REGISTRY_SIG_DOMAIN: &str = "FERROUS-REGISTRY-INDEX-V1";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RegistrySignature {
    pub algorithm: String,
    pub key_id: String,
    pub public_key: String,
    pub sig: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RegistryReleaseEntry {
    pub version: String,
    #[serde(default)]
    pub cms_compatibility: String,
    #[serde(default)]
    pub abi_compatibility: String,
    pub download_url: String,
    pub sha256: String,
    #[serde(default)]
    pub signed: bool,
    #[serde(default)]
    pub key_id: String,
    #[serde(default)]
    pub published_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RegistryExtensionEntry {
    pub id: String,
    #[serde(default)]
    pub slug: String,
    pub kind: ExtensionKind,
    pub name: String,
    #[serde(default)]
    pub summary: String,
    pub author: String,
    pub license: String,
    #[serde(default)]
    pub homepage: String,
    #[serde(default)]
    pub preview_image: String,
    pub releases: Vec<RegistryReleaseEntry>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RegistryIndex {
    pub spec_version: u32,
    pub registry_name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub homepage: String,
    pub generated_at: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub signature: Option<RegistrySignature>,
    pub extensions: Vec<RegistryExtensionEntry>,
}

/// Validates a parsed external Registry `index.json` against Spec v1 constraints (`https://` required).
pub fn validate_registry_index(index: &RegistryIndex) -> Result<(), SpecError> {
    validate_registry_index_with_options(index, false)
}

/// Validates a Registry `index.json`; `allow_http_for_test` MUST always be `false` in production.
pub fn validate_registry_index_with_options(
    index: &RegistryIndex,
    allow_http_for_test: bool,
) -> Result<(), SpecError> {
    if index.spec_version != EXTENSION_SPEC_VERSION {
        return Err(SpecError::InvalidManifest(format!(
            "unsupported registry specVersion {}; expected {EXTENSION_SPEC_VERSION}",
            index.spec_version
        )));
    }
    if index.registry_name.trim().is_empty() || index.registry_name.len() > 120 {
        return Err(SpecError::InvalidManifest(
            "registryName must be 1..=120 chars".to_string(),
        ));
    }
    if index.extensions.len() > 500 {
        return Err(SpecError::InvalidManifest(
            "registry index cannot list more than 500 extensions".to_string(),
        ));
    }
    for ext in &index.extensions {
        validate_extension_id(&ext.id)?;
        if ext.releases.is_empty() || ext.releases.len() > 50 {
            return Err(SpecError::InvalidManifest(format!(
                "registry entry '{}' must provide 1..=50 releases",
                ext.id
            )));
        }
        for rel in &ext.releases {
            validate_semver(&rel.version)?;
            let scheme_ok = rel.download_url.starts_with("https://")
                || (allow_http_for_test && rel.download_url.starts_with("http://127.0.0.1:"));
            if !scheme_ok {
                return Err(SpecError::Security(format!(
                    "registry release '{}@{}' downloadUrl must use https://",
                    ext.id, rel.version
                )));
            }
            let h = rel.sha256.trim();
            if h.len() != 64 || !h.chars().all(|c| c.is_ascii_hexdigit()) {
                return Err(SpecError::Integrity(format!(
                    "registry release '{}@{}' has invalid sha256",
                    ext.id, rel.version
                )));
            }
        }
    }
    Ok(())
}

/// Canonical signing payload for a `RegistryIndex` (serializes the index with `signature: None`).
pub fn registry_index_signing_message(index: &RegistryIndex) -> Result<Vec<u8>, SpecError> {
    let mut unsigned = index.clone();
    unsigned.signature = None;
    let body = serde_json::to_vec(&unsigned)
        .map_err(|e| SpecError::Integrity(format!("serialize registry index: {e}")))?;
    let digest = sha256_hex(&body);
    Ok(format!("{REGISTRY_SIG_DOMAIN}\n{digest}\n").into_bytes())
}

/// Signs a `RegistryIndex` with an Ed25519 secret key (producing a `RegistrySignature`).
pub fn sign_registry_index(
    index: &RegistryIndex,
    secret_key_raw: &str,
) -> Result<RegistrySignature, SpecError> {
    let msg = registry_index_signing_message(index)?;
    let (key_id, public_key, sig) = sign_raw_message(&msg, secret_key_raw)?;
    Ok(RegistrySignature {
        algorithm: "ed25519".to_string(),
        key_id,
        public_key,
        sig,
    })
}

/// Verifies a signed `RegistryIndex` against an expected Ed25519 public key configured on the registry.
pub fn verify_registry_index_signature(
    index: &RegistryIndex,
    expected_public_key: &str,
) -> Result<(), SpecError> {
    let sig = index.signature.as_ref().ok_or_else(|| {
        SpecError::Crypto(
            "registry requires signature verification but index is unsigned".to_string(),
        )
    })?;
    if !sig.algorithm.eq_ignore_ascii_case("ed25519") {
        return Err(SpecError::Crypto(format!(
            "unsupported registry signature algorithm '{}'",
            sig.algorithm
        )));
    }
    let (expected_kid, expected_pub_b64) = parse_ed25519_public_key(expected_public_key)?;
    let msg = registry_index_signing_message(index)?;
    let (actual_kid, actual_pub_b64) = verify_raw_message(&msg, &sig.public_key, &sig.sig)?;
    if actual_kid != expected_kid || actual_pub_b64 != expected_pub_b64 {
        return Err(SpecError::Crypto(format!(
            "registry index signed by key '{actual_kid}', expected pinned key '{expected_kid}'"
        )));
    }
    Ok(())
}
