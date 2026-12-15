pub mod crypto;
pub mod registry;
pub mod schemas;
pub mod zip_guard;

use semver::{Version, VersionReq};
use serde::{Deserialize, Serialize};
use thiserror::Error;

pub const EXTENSION_SPEC_VERSION: u32 = 1;
pub const SUPPORTED_PLUGIN_ABIS: &[u32] = &[1];

#[derive(Debug, Error)]
pub enum SpecError {
    #[error("invalid extension manifest: {0}")]
    InvalidManifest(String),
    #[error("invalid extension package: {0}")]
    InvalidPackage(String),
    #[error("extension security check failed: {0}")]
    Security(String),
    #[error("extension integrity error: {0}")]
    Integrity(String),
    #[error("extension cryptographic error: {0}")]
    Crypto(String),
    #[error("extension compatibility error: {0}")]
    Incompatible(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ExtensionKind {
    Theme,
    Plugin,
}

impl ExtensionKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Theme => "theme",
            Self::Plugin => "plugin",
        }
    }

    pub fn parse(raw: &str) -> Result<Self, SpecError> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "theme" => Ok(Self::Theme),
            "plugin" => Ok(Self::Plugin),
            other => Err(SpecError::InvalidManifest(format!(
                "invalid extension kind '{other}'; expected 'theme' or 'plugin'"
            ))),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CompatibilitySpec {
    #[serde(default = "default_spec_version")]
    pub spec: u32,
    #[serde(default)]
    pub cms: String,
    #[serde(default)]
    pub abi: String,
}

const fn default_spec_version() -> u32 {
    EXTENSION_SPEC_VERSION
}

impl Default for CompatibilitySpec {
    fn default() -> Self {
        Self {
            spec: EXTENSION_SPEC_VERSION,
            cms: String::new(),
            abi: String::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DependencySpec {
    pub id: String,
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub optional: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CompatibilityReport {
    pub compatible: bool,
    pub cms_compatible: bool,
    pub abi_compatible: bool,
    pub spec_compatible: bool,
    pub issues: Vec<String>,
    pub warnings: Vec<String>,
}

/// Validates canonical Spec v1 extension ID in `author.name` format:
/// `^[a-z0-9][a-z0-9-]{1,31}\.[a-z0-9][a-z0-9_-]{1,47}$` (max 80 chars).
pub fn validate_extension_id(raw: &str) -> Result<String, SpecError> {
    let s = raw.trim().to_ascii_lowercase();
    if s.is_empty() || s.len() > 80 {
        return Err(SpecError::InvalidManifest(
            "extension id must be 1..=80 characters in 'author.name' format".to_string(),
        ));
    }
    let Some((author, name)) = s.split_once('.') else {
        return Err(SpecError::InvalidManifest(format!(
            "extension id '{raw}' must be in 'author.name' format (e.g. 'studio.nordic-journal')"
        )));
    };
    if name.contains('.') {
        return Err(SpecError::InvalidManifest(format!(
            "extension id '{raw}' may contain only a single '.' separating author and name"
        )));
    }
    let author_ok = author.len() >= 2
        && author.len() <= 32
        && author
            .chars()
            .next()
            .map(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
            .unwrap_or(false)
        && !author.ends_with('-')
        && author
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-');
    let name_ok = name.len() >= 2
        && name.len() <= 48
        && name
            .chars()
            .next()
            .map(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
            .unwrap_or(false)
        && !name.ends_with('-')
        && name
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '-' | '_'));
    if !author_ok || !name_ok {
        return Err(SpecError::InvalidManifest(format!(
            "invalid extension id '{raw}'; author must be 2..=32 [a-z0-9-] and name 2..=48 [a-z0-9_-]"
        )));
    }
    Ok(s)
}

/// Validates a URL-safe slug (`1..=64` chars `[a-z0-9_-]`, cannot start/end with `-`).
pub fn validate_extension_slug(raw: &str) -> Result<String, SpecError> {
    let s = raw.trim().to_ascii_lowercase();
    if s.is_empty()
        || s.len() > 64
        || s.starts_with('-')
        || s.ends_with('-')
        || !s
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '-' | '_'))
    {
        return Err(SpecError::InvalidManifest(format!(
            "invalid extension slug '{raw}'; use 1..=64 chars of [a-z0-9_-]"
        )));
    }
    Ok(s)
}

/// Derives a safe URL slug from a validated canonical `author.name` ID (max 64 chars).
pub fn derive_slug_from_id(id: &str) -> Result<String, SpecError> {
    let clean_id = validate_extension_id(id)?;
    let candidate: String = clean_id.replace('.', "-").chars().take(64).collect();
    let trimmed = candidate.trim_end_matches('-');
    validate_extension_slug(trimmed)
}

/// Resolves `(canonical_id, slug)` supporting BOTH Spec v1 (`id = "author.name"`, optional `slug`)
/// AND legacy v0 manifests (`slug = "ferrous-press"`, omitted `id`) for 100% backward compatibility.
pub fn resolve_id_and_slug(
    raw_id: &str,
    raw_slug: &str,
    default_legacy_namespace: &str,
) -> Result<(String, String), SpecError> {
    let has_id = !raw_id.trim().is_empty();
    let has_slug = !raw_slug.trim().is_empty();
    match (has_id, has_slug) {
        (true, true) => Ok((
            validate_extension_id(raw_id)?,
            validate_extension_slug(raw_slug)?,
        )),
        (true, false) => {
            let id = validate_extension_id(raw_id)?;
            let slug = derive_slug_from_id(&id)?;
            Ok((id, slug))
        }
        (false, true) => {
            let slug = validate_extension_slug(raw_slug)?;
            let ns = default_legacy_namespace.trim().to_ascii_lowercase();
            let id = validate_extension_id(&format!("{ns}.{slug}"))?;
            Ok((id, slug))
        }
        (false, false) => Err(SpecError::InvalidManifest(
            "manifest must specify 'id' (author.name) or legacy 'slug'".to_string(),
        )),
    }
}

/// Strictly parses a SemVer 2.0.0 version string.
pub fn validate_semver(raw: &str) -> Result<Version, SpecError> {
    Version::parse(raw.trim())
        .map_err(|e| SpecError::InvalidManifest(format!("invalid SemVer version '{raw}': {e}")))
}

/// Parses a SemVer version requirement range (e.g. `>=0.1.0, <1.0.0` or `^1.0`).
pub fn parse_semver_req(raw: &str) -> Result<VersionReq, SpecError> {
    VersionReq::parse(raw.trim())
        .map_err(|e| SpecError::InvalidManifest(format!("invalid SemVer range '{raw}': {e}")))
}

/// Evaluates CMS version, ABI version, and Spec version compatibility.
pub fn evaluate_compatibility(
    kind: ExtensionKind,
    spec_version: u32,
    compat: &CompatibilitySpec,
    plugin_api_version: Option<u32>,
    current_cms_version: &str,
) -> CompatibilityReport {
    let mut issues = Vec::new();
    let mut warnings = Vec::new();

    let spec_compatible =
        spec_version == EXTENSION_SPEC_VERSION && compat.spec == EXTENSION_SPEC_VERSION;
    if !spec_compatible {
        issues.push(format!(
            "unsupported extension spec_version {spec_version}/{}; host supports {EXTENSION_SPEC_VERSION}",
            compat.spec
        ));
    }

    let mut cms_compatible = true;
    if !compat.cms.trim().is_empty() {
        match (
            Version::parse(current_cms_version.trim()),
            parse_semver_req(&compat.cms),
        ) {
            (Ok(cur), Ok(req)) => {
                if !req.matches(&cur) {
                    cms_compatible = false;
                    issues.push(format!(
                        "requires FerrousCMS '{}' but running '{}'",
                        compat.cms, current_cms_version
                    ));
                }
            }
            (_, Err(e)) => {
                cms_compatible = false;
                issues.push(e.to_string());
            }
            (Err(_), _) => {
                warnings.push(format!(
                    "could not parse host CMS version '{current_cms_version}'"
                ));
            }
        }
    } else {
        warnings.push("manifest omits [compatibility].cms version range".to_string());
    }

    let mut abi_compatible = true;
    if kind == ExtensionKind::Plugin {
        if let Some(api_v) = plugin_api_version {
            if !SUPPORTED_PLUGIN_ABIS.contains(&api_v) {
                abi_compatible = false;
                issues.push(format!(
                    "plugin api_version {api_v} is unsupported; host supports {:?}",
                    SUPPORTED_PLUGIN_ABIS
                ));
            }
        }
        if !compat.abi.trim().is_empty() {
            match parse_semver_req(&compat.abi) {
                Ok(req) => {
                    let any_match = SUPPORTED_PLUGIN_ABIS
                        .iter()
                        .any(|major| req.matches(&Version::new(u64::from(*major), 0, 0)));
                    if !any_match {
                        abi_compatible = false;
                        issues.push(format!(
                            "requires plugin ABI '{}' which does not match supported host ABIs {:?}",
                            compat.abi, SUPPORTED_PLUGIN_ABIS
                        ));
                    }
                }
                Err(e) => {
                    abi_compatible = false;
                    issues.push(e.to_string());
                }
            }
        }
    }

    let compatible = spec_compatible && cms_compatible && abi_compatible;
    CompatibilityReport {
        compatible,
        cms_compatible,
        abi_compatible,
        spec_compatible,
        issues,
        warnings,
    }
}

/// Validates a `[[dependencies]]` list syntax.
pub fn validate_dependencies_syntax(deps: &[DependencySpec]) -> Result<(), SpecError> {
    if deps.len() > 16 {
        return Err(SpecError::InvalidManifest(
            "extension may declare at most 16 dependencies".to_string(),
        ));
    }
    for d in deps {
        validate_extension_id(&d.id)?;
        if !d.version.trim().is_empty() {
            parse_semver_req(&d.version)?;
        }
    }
    Ok(())
}

/// Validates an optional HTTPS homepage/repository URL (blocks non-HTTP(S) schemes like `javascript:`).
pub fn validate_optional_info_url(raw: &str, label: &str) -> Result<(), SpecError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(());
    }
    if trimmed.len() > 256 {
        return Err(SpecError::InvalidManifest(format!(
            "{label} exceeds 256 characters"
        )));
    }
    let parsed = url::Url::parse(trimmed)
        .map_err(|_| SpecError::InvalidManifest(format!("invalid {label} URL")))?;
    if !matches!(parsed.scheme(), "https" | "http") {
        return Err(SpecError::Security(format!(
            "{label} URL must use https:// or http://"
        )));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::crypto::{
        generate_ed25519_keypair, sign_package_files, verify_package_integrity, SignatureStatus,
        TrustedSigningKey, CHECKSUMS_FILENAME, SIGNATURE_FILENAME,
    };
    use crate::schemas::{get_json_schema, SCHEMA_NAMES};
    use crate::zip_guard::{extract_zip_safely, plugin_zip_limits};
    use std::collections::BTreeMap;
    use std::io::{Cursor, Write as _};
    use zip::write::SimpleFileOptions;

    #[test]
    fn extension_id_and_legacy_fallback_work() -> Result<(), SpecError> {
        assert_eq!(
            validate_extension_id("Studio-VN.Nordic_Journal")?,
            "studio-vn.nordic_journal"
        );
        assert!(validate_extension_id("no_dot_id").is_err());
        assert!(validate_extension_id("a.b.c").is_err());
        assert!(validate_extension_id("../evil.pkg").is_err());

        // Legacy manifest (slug only) stays 100% compatible
        let (id, slug) = resolve_id_and_slug("", "ferrous-press", "ferrous")?;
        assert_eq!(id, "ferrous.ferrous-press");
        assert_eq!(slug, "ferrous-press");

        // Spec v1 manifest (id only) derives safe slug
        let (id2, slug2) = resolve_id_and_slug("acme.editorial-pro", "", "legacy")?;
        assert_eq!(id2, "acme.editorial-pro");
        assert_eq!(slug2, "acme-editorial-pro");
        Ok(())
    }

    #[test]
    fn ed25519_sign_verify_trust_and_tamper_detection() -> Result<(), SpecError> {
        let kp = generate_ed25519_keypair();
        let mut files = BTreeMap::new();
        files.insert("plugin.toml".to_string(), b"id = \"acme.hello\"\n".to_vec());
        files.insert("hello.wasm".to_string(), b"\0asm\x01\x00\x00\x00".to_vec());
        files.insert("README.md".to_string(), b"# Hello\n".to_vec());
        files.insert("LICENSE".to_string(), b"MIT\n".to_vec());

        // Unsigned check
        let unsigned = verify_package_integrity(
            ExtensionKind::Plugin,
            "acme.hello",
            "1.0.0",
            &files,
            None,
            None,
            &[],
        );
        assert_eq!(unsigned.status, SignatureStatus::Unsigned);

        // Sign package
        let (checksums_txt, detached) = sign_package_files(
            ExtensionKind::Plugin,
            "acme.hello",
            "1.0.0",
            &files,
            &kp.secret_key_b64,
        )?;
        let mut signed_files = files.clone();
        signed_files.insert(CHECKSUMS_FILENAME.to_string(), checksums_txt.into_bytes());
        signed_files.insert(
            SIGNATURE_FILENAME.to_string(),
            serde_json::to_vec_pretty(&detached)
                .map_err(|e| SpecError::Integrity(e.to_string()))?,
        );

        // Verified but untrusted key
        let untrusted = verify_package_integrity(
            ExtensionKind::Plugin,
            "acme.hello",
            "1.0.0",
            &signed_files,
            None,
            None,
            &[],
        );
        assert_eq!(untrusted.status, SignatureStatus::VerifiedUntrustedKey);
        assert_eq!(untrusted.key_id, kp.key_id);

        // Verified against trusted keyring
        let trusted_keys = vec![TrustedSigningKey {
            key_id: kp.key_id.clone(),
            label: "Acme Official".to_string(),
            public_key: kp.public_key_b64.clone(),
        }];
        let trusted = verify_package_integrity(
            ExtensionKind::Plugin,
            "acme.hello",
            "1.0.0",
            &signed_files,
            None,
            None,
            &trusted_keys,
        );
        assert_eq!(trusted.status, SignatureStatus::VerifiedTrusted);
        assert_eq!(trusted.trusted_label, "Acme Official");
        assert_eq!(trusted.file_count_verified, 4);

        // Tamper 1 byte in wasm -> HARD INVALID!
        let mut tampered = signed_files.clone();
        tampered.insert("hello.wasm".to_string(), b"\0asm\x01\x00\x00\x01".to_vec());
        let bad = verify_package_integrity(
            ExtensionKind::Plugin,
            "acme.hello",
            "1.0.0",
            &tampered,
            None,
            None,
            &trusted_keys,
        );
        assert_eq!(bad.status, SignatureStatus::Invalid);

        // Smuggle an extra unlisted file -> HARD INVALID!
        let mut smuggled = signed_files;
        smuggled.insert("sneaky.txt".to_string(), b"extra".to_vec());
        let bad2 = verify_package_integrity(
            ExtensionKind::Plugin,
            "acme.hello",
            "1.0.0",
            &smuggled,
            None,
            None,
            &trusted_keys,
        );
        assert_eq!(bad2.status, SignatureStatus::Invalid);
        Ok(())
    }

    #[test]
    fn zip_guard_blocks_zip_bomb_compression_ratio_and_slip() -> Result<(), SpecError> {
        // Highly compressible 1 MiB of zeros (compression ratio >> 100:1)
        let zeros = vec![0u8; 1024 * 1024];
        let mut cursor = Cursor::new(Vec::new());
        {
            let mut zw = zip::ZipWriter::new(&mut cursor);
            let opts =
                SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
            zw.start_file("bomb.txt", opts)
                .map_err(|e| SpecError::InvalidPackage(e.to_string()))?;
            zw.write_all(&zeros)
                .map_err(|e| SpecError::InvalidPackage(e.to_string()))?;
            zw.finish()
                .map_err(|e| SpecError::InvalidPackage(e.to_string()))?;
        }
        let bomb_bytes = cursor.into_inner();
        let err = extract_zip_safely(&bomb_bytes, "plugin.toml", &plugin_zip_limits());
        assert!(
            matches!(err, Err(SpecError::Security(_))),
            "high compression ratio zip bomb must be rejected"
        );
        Ok(())
    }

    #[test]
    fn all_embedded_json_schemas_are_valid_json() -> Result<(), SpecError> {
        assert_eq!(SCHEMA_NAMES.len(), 5);
        for name in SCHEMA_NAMES {
            let raw = get_json_schema(name)
                .ok_or_else(|| SpecError::InvalidPackage(format!("missing schema {name}")))?;
            let parsed: serde_json::Value = serde_json::from_str(raw)
                .map_err(|e| SpecError::InvalidPackage(format!("invalid JSON in {name}: {e}")))?;
            assert_eq!(
                parsed.get("$schema").and_then(|v| v.as_str()),
                Some("https://json-schema.org/draft/2020-12/schema")
            );
        }
        Ok(())
    }
}
