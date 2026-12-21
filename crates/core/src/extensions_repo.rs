use crate::db::DbPool;
use crate::error::CoreError;
use crate::models::CMS_VERSION;
use crate::plugins_repo::{PluginInstallMeta, PluginRecord};
use crate::repo::new_id;
use crate::webhooks::is_forbidden_ssrf_ip;
use crate::AppContext;
use chrono::{DateTime, Duration, Utc};
use ferrous_cms_extension_spec::crypto::{
    parse_ed25519_public_key, sha256_hex, SignatureStatus, SignatureVerificationReport,
    TrustedSigningKey,
};
use ferrous_cms_extension_spec::registry::{
    validate_registry_index_with_options, verify_registry_index_signature, RegistryIndex,
};
use ferrous_cms_extension_spec::zip_guard::validate_safe_archive_rel_path;
use ferrous_cms_extension_spec::{CompatibilityReport, ExtensionKind};
use ferrous_cms_plugin_host::{inspect_plugin_zip, ExtractedPluginPackage};
use ferrous_cms_plugin_sdk::PluginPermissions;
use ferrous_cms_theme::{
    commit_inspected_theme, inspect_theme_zip, load_theme, themes_dir, ThemeSummary,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sqlx::Row;
use std::net::{IpAddr, SocketAddr};
use std::path::{Path, PathBuf};
use tokio::net::lookup_host;
use url::Url;

pub const MAX_EXTERNAL_PACKAGE_BYTES: usize = 12 * 1024 * 1024; // 12 MiB
pub const MAX_REGISTRY_INDEX_BYTES: usize = 2 * 1024 * 1024; // 2 MiB
const MAX_REDIRECT_HOPS: usize = 3;
const MAX_RETAINED_VERSIONS: usize = 5;

const GITHUB_ALLOWED_HOSTS: &[&str] = &[
    "api.github.com",
    "github.com",
    "objects.githubusercontent.com",
    "release-assets.githubusercontent.com",
    "codeload.github.com",
];

fn parse_dt(raw: &str) -> DateTime<Utc> {
    DateTime::parse_from_rfc3339(raw)
        .map(|d| d.with_timezone(&Utc))
        .unwrap_or_else(|_| Utc::now())
}

fn parse_opt_dt(raw: Option<String>) -> Option<DateTime<Utc>> {
    raw.and_then(|s| {
        DateTime::parse_from_rfc3339(&s)
            .ok()
            .map(|d| d.with_timezone(&Utc))
    })
}

// ============================================================================
// Data Models
// ============================================================================

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExtensionPolicy {
    #[serde(default)]
    pub require_signed_extensions: bool,
    #[serde(default = "default_breaker_threshold")]
    pub circuit_breaker_threshold: i64,
}

const fn default_breaker_threshold() -> i64 {
    5
}

impl Default for ExtensionPolicy {
    fn default() -> Self {
        Self {
            require_signed_extensions: false,
            circuit_breaker_threshold: default_breaker_threshold(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TrustedSigningKeyRecord {
    pub id: String,
    pub key_id: String,
    pub label: String,
    pub public_key: String,
    pub added_by: Option<String>,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExtensionRegistryRecord {
    pub id: String,
    pub name: String,
    pub url: String,
    pub public_key: String,
    pub enabled: bool,
    pub last_synced_at: Option<DateTime<Utc>>,
    pub last_error: String,
    pub cached_index: Option<RegistryIndex>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExtensionVersionRecord {
    pub id: String,
    pub kind: String,
    pub slug: String,
    pub extension_id: String,
    pub version: String,
    pub checksum_sha256: String,
    pub signature_status: String,
    pub signer_key_id: String,
    pub snapshot_path: String,
    pub is_current: bool,
    pub installed_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExtensionInspectReport {
    pub stage_id: String,
    pub kind: ExtensionKind,
    pub extension_id: String,
    pub slug: String,
    pub name: String,
    pub version: String,
    pub author: String,
    pub license: String,
    pub description: String,
    pub homepage: String,
    pub repository: String,
    pub source_type: String,
    pub source_ref: String,
    pub package_sha256: String,
    pub total_uncompressed_bytes: u64,
    pub readme_md: String,
    pub license_text: String,
    pub locales: Vec<String>,
    pub preview_urls: Vec<String>,
    pub compatibility: CompatibilityReport,
    pub missing_dependencies: Vec<String>,
    pub signature: SignatureVerificationReport,
    pub dev_only: bool,
    pub existing_version: Option<String>,
    pub risk_level: String,
    pub requested_permissions: Option<PluginPermissions>,
    pub permission_diff: Vec<String>,
    pub requires_unsigned_ack: bool,
    pub blocked_by_signed_policy: bool,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CommitExtensionParams {
    #[serde(default)]
    pub acknowledge_unsigned: bool,
    #[serde(default)]
    pub trust_signer_key: bool,
    #[serde(default)]
    pub trust_key_label: String,
    #[serde(default)]
    pub confirm_dev_only: bool,
    #[serde(default)]
    pub approved_permissions: Option<PluginPermissions>,
    #[serde(default)]
    pub activate_immediately: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CommitExtensionResult {
    pub kind: ExtensionKind,
    pub slug: String,
    pub extension_id: String,
    pub version: String,
    pub previous_version: String,
    pub status: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub plugin: Option<PluginRecord>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub theme: Option<ThemeSummary>,
}

// ============================================================================
// SSRF-Safe External Fetcher (HTTPS + DNS-Pinning + Manual Redirect Check)
// ============================================================================

/// Validates external extension URL syntax, enforcing `https://` and blocking private/local hosts.
pub fn validate_external_https_url(
    raw: &str,
    allow_loopback_for_test: bool,
) -> Result<Url, CoreError> {
    let parsed = Url::parse(raw.trim())
        .map_err(|_| CoreError::Validation("invalid external extension URL".to_string()))?;

    let scheme_ok = if allow_loopback_for_test {
        matches!(parsed.scheme(), "https" | "http")
    } else {
        parsed.scheme() == "https"
    };
    if !scheme_ok {
        return Err(CoreError::Forbidden(
            "external extension URL must use https:// (SSRF & transport guard)".to_string(),
        ));
    }
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return Err(CoreError::Validation(
            "external URL must not embed credentials".to_string(),
        ));
    }
    let host = parsed
        .host_str()
        .ok_or_else(|| CoreError::Validation("external URL missing host".to_string()))?
        .to_ascii_lowercase();

    if !allow_loopback_for_test {
        if host == "localhost"
            || host.ends_with(".localhost")
            || host.ends_with(".local")
            || host.ends_with(".internal")
        {
            return Err(CoreError::Forbidden(
                "external URL cannot target localhost or internal hostnames (SSRF guard)"
                    .to_string(),
            ));
        }
        if let Ok(ip) = host
            .trim_matches(|c| c == '[' || c == ']')
            .parse::<IpAddr>()
        {
            if is_forbidden_ssrf_ip(ip) {
                return Err(CoreError::Forbidden(
                    "external URL cannot target private, loopback, CGNAT, or link-local IPs (SSRF guard)"
                        .to_string(),
                ));
            }
        }
    }

    Ok(parsed)
}

async fn resolve_and_pin_addrs(
    url: &Url,
    allow_loopback_for_test: bool,
) -> Result<(String, Vec<SocketAddr>), CoreError> {
    let host = url
        .host_str()
        .ok_or_else(|| CoreError::Validation("missing host".to_string()))?
        .to_string();
    let port = url.port_or_known_default().unwrap_or(443);
    let addrs: Vec<SocketAddr> = lookup_host((host.as_str(), port))
        .await
        .map_err(|_| CoreError::Validation(format!("failed to resolve host '{host}'")))?
        .collect();
    if addrs.is_empty() {
        return Err(CoreError::Validation(format!(
            "DNS returned no addresses for '{host}'"
        )));
    }
    if !allow_loopback_for_test {
        for addr in &addrs {
            if is_forbidden_ssrf_ip(addr.ip()) {
                return Err(CoreError::Forbidden(format!(
                    "host '{host}' resolved to blocked non-public IP (SSRF guard)"
                )));
            }
        }
    }
    Ok((host, addrs))
}

/// Downloads bytes from an external HTTPS URL with DNS-pinned SSRF protection on every redirect
/// hop (max 3 redirects), optional host allowlist, strict byte cap, and timeouts.
pub async fn ssrf_fetch_bytes(
    raw_url: &str,
    max_bytes: usize,
    allow_loopback_for_test: bool,
    allowed_hosts: Option<&[&str]>,
) -> Result<(Vec<u8>, String), CoreError> {
    let mut current_url = validate_external_https_url(raw_url, allow_loopback_for_test)?;

    for hop in 0..=MAX_REDIRECT_HOPS {
        let host_lower = current_url
            .host_str()
            .unwrap_or_default()
            .to_ascii_lowercase();
        if let Some(allowlist) = allowed_hosts {
            if !allow_loopback_for_test && !allowlist.iter().any(|h| *h == host_lower) {
                return Err(CoreError::Forbidden(format!(
                    "host '{host_lower}' is not in the allowed host list"
                )));
            }
        }

        let (host, pinned) = resolve_and_pin_addrs(&current_url, allow_loopback_for_test).await?;
        let client = reqwest::Client::builder()
            .connect_timeout(std::time::Duration::from_secs(10))
            .timeout(std::time::Duration::from_secs(30))
            .redirect(reqwest::redirect::Policy::none())
            .resolve_to_addrs(&host, &pinned)
            .build()
            .map_err(|e| CoreError::Internal(format!("build http client: {e}")))?;

        let mut resp = client
            .get(current_url.as_str())
            .header("User-Agent", format!("FerrousCMS/{CMS_VERSION}"))
            .header(
                "Accept",
                "application/json, application/zip, application/octet-stream, */*",
            )
            .send()
            .await
            .map_err(|e| CoreError::Validation(format!("external download failed: {e}")))?;

        if resp.status().is_redirection() {
            if hop >= MAX_REDIRECT_HOPS {
                return Err(CoreError::Validation(
                    "external URL exceeded maximum redirect hops (3)".to_string(),
                ));
            }
            let loc = resp
                .headers()
                .get(reqwest::header::LOCATION)
                .and_then(|v| v.to_str().ok())
                .ok_or_else(|| {
                    CoreError::Validation("redirect response missing Location header".to_string())
                })?;
            let next_url = current_url
                .join(loc)
                .map_err(|_| CoreError::Validation("invalid redirect Location URL".to_string()))?;
            current_url = validate_external_https_url(next_url.as_str(), allow_loopback_for_test)?;
            continue;
        }

        if !resp.status().is_success() {
            return Err(CoreError::Validation(format!(
                "external server returned HTTP {}",
                resp.status().as_u16()
            )));
        }

        let mut out = Vec::new();
        while let Some(chunk) = resp
            .chunk()
            .await
            .map_err(|e| CoreError::Validation(format!("stream read error: {e}")))?
        {
            if out.len().saturating_add(chunk.len()) > max_bytes {
                return Err(CoreError::Validation(format!(
                    "remote payload exceeds maximum allowed size of {max_bytes} bytes"
                )));
            }
            out.extend_from_slice(&chunk);
        }
        return Ok((out, current_url.to_string()));
    }

    Err(CoreError::Validation(
        "external download aborted after redirect limit".to_string(),
    ))
}

fn validate_github_repo_slug(raw: &str) -> Result<(String, String), CoreError> {
    let trimmed = raw
        .trim()
        .trim_start_matches("https://github.com/")
        .trim_end_matches('/')
        .trim_end_matches(".git");
    let Some((owner, repo)) = trimmed.split_once('/') else {
        return Err(CoreError::Validation(
            "githubRepo must be in 'owner/repo' format".to_string(),
        ));
    };
    let valid_part = |p: &str| {
        !p.is_empty()
            && p.len() <= 100
            && !p.contains("..")
            && p.chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
    };
    if !valid_part(owner) || !valid_part(repo) || repo.contains('/') {
        return Err(CoreError::Validation(
            "invalid GitHub 'owner/repo' identifier".to_string(),
        ));
    }
    Ok((owner.to_string(), repo.to_string()))
}

/// Fetches a `.zip` release asset from GitHub Releases (`owner/repo`, optional `tag`).
pub async fn fetch_github_release_zip(
    github_repo: &str,
    tag_opt: Option<&str>,
    allow_loopback_for_test: bool,
) -> Result<(Vec<u8>, String), CoreError> {
    let (owner, repo) = validate_github_repo_slug(github_repo)?;
    let api_url = match tag_opt.map(str::trim).filter(|t| !t.is_empty()) {
        Some(tag) => {
            if tag.len() > 80
                || tag.contains("..")
                || !tag
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | '+'))
            {
                return Err(CoreError::Validation(
                    "invalid GitHub release tag".to_string(),
                ));
            }
            format!("https://api.github.com/repos/{owner}/{repo}/releases/tags/{tag}")
        }
        None => format!("https://api.github.com/repos/{owner}/{repo}/releases/latest"),
    };

    let (meta_bytes, _) = ssrf_fetch_bytes(
        &api_url,
        MAX_REGISTRY_INDEX_BYTES,
        allow_loopback_for_test,
        Some(GITHUB_ALLOWED_HOSTS),
    )
    .await?;
    let release: Value = serde_json::from_slice(&meta_bytes)
        .map_err(|e| CoreError::Validation(format!("invalid GitHub release JSON: {e}")))?;

    let tag_name = release
        .get("tag_name")
        .and_then(Value::as_str)
        .unwrap_or("latest");
    let assets = release
        .get("assets")
        .and_then(Value::as_array)
        .ok_or_else(|| {
            CoreError::Validation(format!(
                "GitHub release '{owner}/{repo}@{tag_name}' has no assets"
            ))
        })?;

    let zip_asset_url = assets
        .iter()
        .find_map(|a| {
            let name = a.get("name").and_then(Value::as_str)?;
            if name.to_ascii_lowercase().ends_with(".zip") {
                a.get("browser_download_url")
                    .and_then(Value::as_str)
                    .map(String::from)
            } else {
                None
            }
        })
        .ok_or_else(|| {
            CoreError::Validation(format!(
                "GitHub release '{owner}/{repo}@{tag_name}' does not attach a .zip package"
            ))
        })?;

    let (zip_bytes, _) = ssrf_fetch_bytes(
        &zip_asset_url,
        MAX_EXTERNAL_PACKAGE_BYTES,
        allow_loopback_for_test,
        Some(GITHUB_ALLOWED_HOSTS),
    )
    .await?;

    Ok((zip_bytes, format!("{owner}/{repo}@{tag_name}")))
}

// ============================================================================
// Database Repositories: Policy, Trusted Keys, Registries, Versions, Staging
// ============================================================================

impl DbPool {
    pub async fn get_extension_policy(&self) -> ExtensionPolicy {
        if let Ok(Some(val)) = self.get_setting_raw("extensions.policy").await {
            if let Ok(mut parsed) = serde_json::from_value::<ExtensionPolicy>(val) {
                parsed.circuit_breaker_threshold = parsed.circuit_breaker_threshold.clamp(1, 20);
                return parsed;
            }
        }
        ExtensionPolicy::default()
    }

    pub async fn save_extension_policy(
        &self,
        mut policy: ExtensionPolicy,
        actor_id: Option<&str>,
    ) -> Result<ExtensionPolicy, CoreError> {
        policy.circuit_breaker_threshold = policy.circuit_breaker_threshold.clamp(1, 20);
        let val = serde_json::to_value(&policy)
            .map_err(|e| CoreError::Internal(format!("serialize extension policy: {e}")))?;
        self.upsert_setting("extensions.policy", &val, actor_id)
            .await?;
        Ok(policy)
    }

    // --- Trusted Ed25519 Signing Keys ---

    pub async fn list_trusted_signing_keys(
        &self,
    ) -> Result<Vec<TrustedSigningKeyRecord>, CoreError> {
        match self {
            Self::Sqlite(pool) => {
                let rows = sqlx::query(
                    "SELECT id, key_id, label, public_key, added_by, created_at
                     FROM trusted_signing_keys ORDER BY created_at DESC",
                )
                .fetch_all(pool)
                .await?;
                Ok(rows
                    .into_iter()
                    .map(|r| TrustedSigningKeyRecord {
                        id: r.try_get("id").unwrap_or_default(),
                        key_id: r.try_get("key_id").unwrap_or_default(),
                        label: r.try_get("label").unwrap_or_default(),
                        public_key: r.try_get("public_key").unwrap_or_default(),
                        added_by: r.try_get("added_by").ok().flatten(),
                        created_at: parse_dt(
                            &r.try_get::<String, _>("created_at").unwrap_or_default(),
                        ),
                    })
                    .collect())
            }
            Self::Postgres(pool) => {
                let rows = sqlx::query(
                    "SELECT id, key_id, label, public_key, added_by, created_at
                     FROM trusted_signing_keys ORDER BY created_at DESC",
                )
                .fetch_all(pool)
                .await?;
                Ok(rows
                    .into_iter()
                    .map(|r| TrustedSigningKeyRecord {
                        id: r.try_get("id").unwrap_or_default(),
                        key_id: r.try_get("key_id").unwrap_or_default(),
                        label: r.try_get("label").unwrap_or_default(),
                        public_key: r.try_get("public_key").unwrap_or_default(),
                        added_by: r.try_get("added_by").ok().flatten(),
                        created_at: r.try_get("created_at").unwrap_or_else(|_| Utc::now()),
                    })
                    .collect())
            }
        }
    }

    pub async fn add_trusted_signing_key(
        &self,
        label: &str,
        raw_public_key: &str,
        added_by: Option<&str>,
    ) -> Result<TrustedSigningKeyRecord, CoreError> {
        let clean_label = label.trim();
        if clean_label.is_empty() || clean_label.len() > 100 {
            return Err(CoreError::Validation(
                "signing key label must be 1..=100 characters".to_string(),
            ));
        }
        let (key_id, canon_pub) = parse_ed25519_public_key(raw_public_key)
            .map_err(|e| CoreError::Validation(e.to_string()))?;
        let id = new_id();
        let now = Utc::now();

        match self {
            Self::Sqlite(pool) => {
                let now_str = now.to_rfc3339();
                sqlx::query(
                    "INSERT INTO trusted_signing_keys (id, key_id, label, public_key, added_by, created_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6)
                     ON CONFLICT(key_id) DO UPDATE SET label = excluded.label, public_key = excluded.public_key",
                )
                .bind(&id)
                .bind(&key_id)
                .bind(clean_label)
                .bind(&canon_pub)
                .bind(added_by)
                .bind(&now_str)
                .execute(pool)
                .await?;
            }
            Self::Postgres(pool) => {
                sqlx::query(
                    "INSERT INTO trusted_signing_keys (id, key_id, label, public_key, added_by, created_at)
                     VALUES ($1, $2, $3, $4, $5, $6)
                     ON CONFLICT(key_id) DO UPDATE SET label = EXCLUDED.label, public_key = EXCLUDED.public_key",
                )
                .bind(&id)
                .bind(&key_id)
                .bind(clean_label)
                .bind(&canon_pub)
                .bind(added_by)
                .bind(now)
                .execute(pool)
                .await?;
            }
        }

        let keys = self.list_trusted_signing_keys().await?;
        keys.into_iter()
            .find(|k| k.key_id == key_id)
            .ok_or_else(|| CoreError::Internal("trusted key missing after upsert".to_string()))
    }

    pub async fn delete_trusted_signing_key(&self, id: &str) -> Result<bool, CoreError> {
        let affected = match self {
            Self::Sqlite(pool) => sqlx::query("DELETE FROM trusted_signing_keys WHERE id = ?1")
                .bind(id)
                .execute(pool)
                .await?
                .rows_affected(),
            Self::Postgres(pool) => sqlx::query("DELETE FROM trusted_signing_keys WHERE id = $1")
                .bind(id)
                .execute(pool)
                .await?
                .rows_affected(),
        };
        Ok(affected > 0)
    }

    // --- External Extension Registries ---

    pub async fn list_extension_registries(
        &self,
    ) -> Result<Vec<ExtensionRegistryRecord>, CoreError> {
        match self {
            Self::Sqlite(pool) => {
                let rows = sqlx::query(
                    "SELECT id, name, url, public_key, enabled, last_synced_at, last_error,
                            cached_index_json, created_at, updated_at
                     FROM extension_registries ORDER BY created_at DESC",
                )
                .fetch_all(pool)
                .await?;
                Ok(rows
                    .into_iter()
                    .map(|r| {
                        let cached_raw: Option<String> =
                            r.try_get("cached_index_json").ok().flatten();
                        let cached_index =
                            cached_raw.and_then(|s| serde_json::from_str::<RegistryIndex>(&s).ok());
                        ExtensionRegistryRecord {
                            id: r.try_get("id").unwrap_or_default(),
                            name: r.try_get("name").unwrap_or_default(),
                            url: r.try_get("url").unwrap_or_default(),
                            public_key: r.try_get("public_key").unwrap_or_default(),
                            enabled: r.try_get::<i64, _>("enabled").unwrap_or(1) != 0,
                            last_synced_at: parse_opt_dt(
                                r.try_get("last_synced_at").ok().flatten(),
                            ),
                            last_error: r.try_get("last_error").unwrap_or_default(),
                            cached_index,
                            created_at: parse_dt(
                                &r.try_get::<String, _>("created_at").unwrap_or_default(),
                            ),
                            updated_at: parse_dt(
                                &r.try_get::<String, _>("updated_at").unwrap_or_default(),
                            ),
                        }
                    })
                    .collect())
            }
            Self::Postgres(pool) => {
                let rows = sqlx::query(
                    "SELECT id, name, url, public_key, enabled, last_synced_at, last_error,
                            cached_index_json, created_at, updated_at
                     FROM extension_registries ORDER BY created_at DESC",
                )
                .fetch_all(pool)
                .await?;
                Ok(rows
                    .into_iter()
                    .map(|r| {
                        let cached_val: Option<Value> =
                            r.try_get("cached_index_json").ok().flatten();
                        let cached_index = cached_val
                            .and_then(|v| serde_json::from_value::<RegistryIndex>(v).ok());
                        ExtensionRegistryRecord {
                            id: r.try_get("id").unwrap_or_default(),
                            name: r.try_get("name").unwrap_or_default(),
                            url: r.try_get("url").unwrap_or_default(),
                            public_key: r.try_get("public_key").unwrap_or_default(),
                            enabled: r.try_get::<bool, _>("enabled").unwrap_or(true),
                            last_synced_at: r.try_get("last_synced_at").ok().flatten(),
                            last_error: r.try_get("last_error").unwrap_or_default(),
                            cached_index,
                            created_at: r.try_get("created_at").unwrap_or_else(|_| Utc::now()),
                            updated_at: r.try_get("updated_at").unwrap_or_else(|_| Utc::now()),
                        }
                    })
                    .collect())
            }
        }
    }

    pub async fn get_extension_registry(
        &self,
        id: &str,
    ) -> Result<Option<ExtensionRegistryRecord>, CoreError> {
        let all = self.list_extension_registries().await?;
        Ok(all.into_iter().find(|r| r.id == id))
    }

    pub async fn create_extension_registry(
        &self,
        name: &str,
        raw_url: &str,
        raw_public_key: &str,
        allow_loopback_for_test: bool,
    ) -> Result<ExtensionRegistryRecord, CoreError> {
        let clean_name = name.trim();
        if clean_name.is_empty() || clean_name.len() > 100 {
            return Err(CoreError::Validation(
                "registry name must be 1..=100 characters".to_string(),
            ));
        }
        let parsed_url = validate_external_https_url(raw_url, allow_loopback_for_test)?;
        let clean_pub = if raw_public_key.trim().is_empty() {
            String::new()
        } else {
            let (_, canon) = parse_ed25519_public_key(raw_public_key)
                .map_err(|e| CoreError::Validation(e.to_string()))?;
            canon
        };

        let id = new_id();
        let now = Utc::now();
        match self {
            Self::Sqlite(pool) => {
                let now_str = now.to_rfc3339();
                sqlx::query(
                    "INSERT INTO extension_registries
                        (id, name, url, public_key, enabled, last_synced_at, last_error, cached_index_json, created_at, updated_at)
                     VALUES (?1, ?2, ?3, ?4, 1, NULL, '', NULL, ?5, ?5)",
                )
                .bind(&id)
                .bind(clean_name)
                .bind(parsed_url.as_str())
                .bind(&clean_pub)
                .bind(&now_str)
                .execute(pool)
                .await
                .map_err(|e| CoreError::Conflict(format!("registry URL already exists or DB error: {e}")))?;
            }
            Self::Postgres(pool) => {
                sqlx::query(
                    "INSERT INTO extension_registries
                        (id, name, url, public_key, enabled, last_synced_at, last_error, cached_index_json, created_at, updated_at)
                     VALUES ($1, $2, $3, $4, TRUE, NULL, '', NULL, $5, $5)",
                )
                .bind(&id)
                .bind(clean_name)
                .bind(parsed_url.as_str())
                .bind(&clean_pub)
                .bind(now)
                .execute(pool)
                .await
                .map_err(|e| CoreError::Conflict(format!("registry URL already exists or DB error: {e}")))?;
            }
        }

        self.get_extension_registry(&id)
            .await?
            .ok_or_else(|| CoreError::Internal("registry missing after insert".to_string()))
    }

    pub async fn update_registry_sync_state(
        &self,
        id: &str,
        index_opt: Option<&RegistryIndex>,
        error_msg: &str,
    ) -> Result<ExtensionRegistryRecord, CoreError> {
        let now = Utc::now();
        let truncated_err: String = error_msg.chars().take(400).collect();
        match self {
            Self::Sqlite(pool) => {
                let now_str = now.to_rfc3339();
                let cached_str = index_opt
                    .map(|idx| {
                        serde_json::to_string(idx).map_err(|e| CoreError::Internal(e.to_string()))
                    })
                    .transpose()?;
                if cached_str.is_some() {
                    sqlx::query(
                        "UPDATE extension_registries
                         SET last_synced_at = ?1, last_error = ?2, cached_index_json = ?3, updated_at = ?1
                         WHERE id = ?4",
                    )
                    .bind(&now_str)
                    .bind(&truncated_err)
                    .bind(&cached_str)
                    .bind(id)
                    .execute(pool)
                    .await?;
                } else {
                    sqlx::query(
                        "UPDATE extension_registries SET last_error = ?1, updated_at = ?2 WHERE id = ?3",
                    )
                    .bind(&truncated_err)
                    .bind(&now_str)
                    .bind(id)
                    .execute(pool)
                    .await?;
                }
            }
            Self::Postgres(pool) => {
                let cached_val = index_opt
                    .map(|idx| {
                        serde_json::to_value(idx).map_err(|e| CoreError::Internal(e.to_string()))
                    })
                    .transpose()?;
                if let Some(val) = cached_val {
                    sqlx::query(
                        "UPDATE extension_registries
                         SET last_synced_at = $1, last_error = $2, cached_index_json = $3, updated_at = $1
                         WHERE id = $4",
                    )
                    .bind(now)
                    .bind(&truncated_err)
                    .bind(&val)
                    .bind(id)
                    .execute(pool)
                    .await?;
                } else {
                    sqlx::query(
                        "UPDATE extension_registries SET last_error = $1, updated_at = $2 WHERE id = $3",
                    )
                    .bind(&truncated_err)
                    .bind(now)
                    .bind(id)
                    .execute(pool)
                    .await?;
                }
            }
        }
        self.get_extension_registry(id)
            .await?
            .ok_or_else(|| CoreError::NotFound(format!("registry '{id}' not found")))
    }

    pub async fn delete_extension_registry(&self, id: &str) -> Result<bool, CoreError> {
        let affected = match self {
            Self::Sqlite(pool) => sqlx::query("DELETE FROM extension_registries WHERE id = ?1")
                .bind(id)
                .execute(pool)
                .await?
                .rows_affected(),
            Self::Postgres(pool) => sqlx::query("DELETE FROM extension_registries WHERE id = $1")
                .bind(id)
                .execute(pool)
                .await?
                .rows_affected(),
        };
        Ok(affected > 0)
    }

    // --- Installed Themes Metadata & Extension Versions (Rollback) ---

    #[allow(clippy::too_many_arguments)]
    pub async fn upsert_installed_theme_meta(
        &self,
        slug: &str,
        extension_id: &str,
        name: &str,
        version: &str,
        parent_slug: &str,
        source_type: &str,
        source_ref: &str,
        signature_status: &str,
        signer_key_id: &str,
        checksum_sha256: &str,
        previous_version: &str,
        manifest_val: &Value,
        status: &str,
    ) -> Result<(), CoreError> {
        let now = Utc::now();
        match self {
            Self::Sqlite(pool) => {
                let now_str = now.to_rfc3339();
                let manifest_str = serde_json::to_string(manifest_val)
                    .map_err(|e| CoreError::Internal(e.to_string()))?;
                sqlx::query(
                    "INSERT INTO installed_themes
                        (slug, extension_id, name, version, parent_slug, source_type, source_ref,
                         signature_status, signer_key_id, checksum_sha256, previous_version,
                         manifest_json, status, installed_at, updated_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?14)
                     ON CONFLICT(slug) DO UPDATE SET
                        extension_id = excluded.extension_id,
                        name = excluded.name,
                        version = excluded.version,
                        parent_slug = excluded.parent_slug,
                        source_type = excluded.source_type,
                        source_ref = excluded.source_ref,
                        signature_status = excluded.signature_status,
                        signer_key_id = excluded.signer_key_id,
                        checksum_sha256 = excluded.checksum_sha256,
                        previous_version = excluded.previous_version,
                        manifest_json = excluded.manifest_json,
                        status = excluded.status,
                        updated_at = excluded.updated_at",
                )
                .bind(slug)
                .bind(extension_id)
                .bind(name)
                .bind(version)
                .bind(parent_slug)
                .bind(source_type)
                .bind(source_ref)
                .bind(signature_status)
                .bind(signer_key_id)
                .bind(checksum_sha256)
                .bind(previous_version)
                .bind(&manifest_str)
                .bind(status)
                .bind(&now_str)
                .execute(pool)
                .await?;
            }
            Self::Postgres(pool) => {
                sqlx::query(
                    "INSERT INTO installed_themes
                        (slug, extension_id, name, version, parent_slug, source_type, source_ref,
                         signature_status, signer_key_id, checksum_sha256, previous_version,
                         manifest_json, status, installed_at, updated_at)
                     VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $14)
                     ON CONFLICT(slug) DO UPDATE SET
                        extension_id = EXCLUDED.extension_id,
                        name = EXCLUDED.name,
                        version = EXCLUDED.version,
                        parent_slug = EXCLUDED.parent_slug,
                        source_type = EXCLUDED.source_type,
                        source_ref = EXCLUDED.source_ref,
                        signature_status = EXCLUDED.signature_status,
                        signer_key_id = EXCLUDED.signer_key_id,
                        checksum_sha256 = EXCLUDED.checksum_sha256,
                        previous_version = EXCLUDED.previous_version,
                        manifest_json = EXCLUDED.manifest_json,
                        status = EXCLUDED.status,
                        updated_at = EXCLUDED.updated_at",
                )
                .bind(slug)
                .bind(extension_id)
                .bind(name)
                .bind(version)
                .bind(parent_slug)
                .bind(source_type)
                .bind(source_ref)
                .bind(signature_status)
                .bind(signer_key_id)
                .bind(checksum_sha256)
                .bind(previous_version)
                .bind(manifest_val)
                .bind(status)
                .bind(now)
                .execute(pool)
                .await?;
            }
        }
        Ok(())
    }

    pub async fn mark_theme_uninstalled(
        &self,
        slug: &str,
        purge_data: bool,
    ) -> Result<(), CoreError> {
        let now = Utc::now();
        match self {
            Self::Sqlite(pool) => {
                if purge_data {
                    sqlx::query("DELETE FROM installed_themes WHERE slug = ?1")
                        .bind(slug)
                        .execute(pool)
                        .await?;
                } else {
                    sqlx::query(
                        "UPDATE installed_themes SET status = 'uninstalled_preserved', updated_at = ?1 WHERE slug = ?2",
                    )
                    .bind(now.to_rfc3339())
                    .bind(slug)
                    .execute(pool)
                    .await?;
                }
            }
            Self::Postgres(pool) => {
                if purge_data {
                    sqlx::query("DELETE FROM installed_themes WHERE slug = $1")
                        .bind(slug)
                        .execute(pool)
                        .await?;
                } else {
                    sqlx::query(
                        "UPDATE installed_themes SET status = 'uninstalled_preserved', updated_at = $1 WHERE slug = $2",
                    )
                    .bind(now)
                    .bind(slug)
                    .execute(pool)
                    .await?;
                }
            }
        }
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn record_extension_version(
        &self,
        kind: &str,
        slug: &str,
        extension_id: &str,
        version: &str,
        checksum_sha256: &str,
        signature_status: &str,
        signer_key_id: &str,
        manifest_val: &Value,
        snapshot_path: &str,
        is_current: bool,
    ) -> Result<ExtensionVersionRecord, CoreError> {
        let id = new_id();
        let now = Utc::now();
        match self {
            Self::Sqlite(pool) => {
                let now_str = now.to_rfc3339();
                let manifest_str = serde_json::to_string(manifest_val)
                    .map_err(|e| CoreError::Internal(e.to_string()))?;
                if is_current {
                    sqlx::query(
                        "UPDATE extension_versions SET is_current = 0 WHERE kind = ?1 AND slug = ?2",
                    )
                    .bind(kind)
                    .bind(slug)
                    .execute(pool)
                    .await?;
                }
                sqlx::query(
                    "INSERT INTO extension_versions
                        (id, kind, slug, extension_id, version, checksum_sha256, signature_status,
                         signer_key_id, manifest_json, snapshot_path, is_current, installed_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
                )
                .bind(&id)
                .bind(kind)
                .bind(slug)
                .bind(extension_id)
                .bind(version)
                .bind(checksum_sha256)
                .bind(signature_status)
                .bind(signer_key_id)
                .bind(&manifest_str)
                .bind(snapshot_path)
                .bind(if is_current { 1_i64 } else { 0_i64 })
                .bind(&now_str)
                .execute(pool)
                .await?;
            }
            Self::Postgres(pool) => {
                if is_current {
                    sqlx::query(
                        "UPDATE extension_versions SET is_current = FALSE WHERE kind = $1 AND slug = $2",
                    )
                    .bind(kind)
                    .bind(slug)
                    .execute(pool)
                    .await?;
                }
                sqlx::query(
                    "INSERT INTO extension_versions
                        (id, kind, slug, extension_id, version, checksum_sha256, signature_status,
                         signer_key_id, manifest_json, snapshot_path, is_current, installed_at)
                     VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12)",
                )
                .bind(&id)
                .bind(kind)
                .bind(slug)
                .bind(extension_id)
                .bind(version)
                .bind(checksum_sha256)
                .bind(signature_status)
                .bind(signer_key_id)
                .bind(manifest_val)
                .bind(snapshot_path)
                .bind(is_current)
                .bind(now)
                .execute(pool)
                .await?;
            }
        }
        Ok(ExtensionVersionRecord {
            id,
            kind: kind.to_string(),
            slug: slug.to_string(),
            extension_id: extension_id.to_string(),
            version: version.to_string(),
            checksum_sha256: checksum_sha256.to_string(),
            signature_status: signature_status.to_string(),
            signer_key_id: signer_key_id.to_string(),
            snapshot_path: snapshot_path.to_string(),
            is_current,
            installed_at: now,
        })
    }

    pub async fn update_version_snapshot_path(
        &self,
        kind: &str,
        slug: &str,
        version: &str,
        snapshot_path: &str,
    ) -> Result<(), CoreError> {
        match self {
            Self::Sqlite(pool) => {
                sqlx::query(
                    "UPDATE extension_versions SET snapshot_path = ?1, is_current = 0
                     WHERE kind = ?2 AND slug = ?3 AND version = ?4",
                )
                .bind(snapshot_path)
                .bind(kind)
                .bind(slug)
                .bind(version)
                .execute(pool)
                .await?;
            }
            Self::Postgres(pool) => {
                sqlx::query(
                    "UPDATE extension_versions SET snapshot_path = $1, is_current = FALSE
                     WHERE kind = $2 AND slug = $3 AND version = $4",
                )
                .bind(snapshot_path)
                .bind(kind)
                .bind(slug)
                .bind(version)
                .execute(pool)
                .await?;
            }
        }
        Ok(())
    }

    pub async fn list_extension_versions(
        &self,
        kind: &str,
        slug: &str,
    ) -> Result<Vec<ExtensionVersionRecord>, CoreError> {
        match self {
            Self::Sqlite(pool) => {
                let rows = sqlx::query(
                    "SELECT id, kind, slug, extension_id, version, checksum_sha256, signature_status,
                            signer_key_id, snapshot_path, is_current, installed_at
                     FROM extension_versions
                     WHERE kind = ?1 AND slug = ?2
                     ORDER BY installed_at DESC LIMIT 20",
                )
                .bind(kind)
                .bind(slug)
                .fetch_all(pool)
                .await?;
                Ok(rows
                    .into_iter()
                    .map(|r| ExtensionVersionRecord {
                        id: r.try_get("id").unwrap_or_default(),
                        kind: r.try_get("kind").unwrap_or_default(),
                        slug: r.try_get("slug").unwrap_or_default(),
                        extension_id: r.try_get("extension_id").unwrap_or_default(),
                        version: r.try_get("version").unwrap_or_default(),
                        checksum_sha256: r.try_get("checksum_sha256").unwrap_or_default(),
                        signature_status: r.try_get("signature_status").unwrap_or_default(),
                        signer_key_id: r.try_get("signer_key_id").unwrap_or_default(),
                        snapshot_path: r.try_get("snapshot_path").unwrap_or_default(),
                        is_current: r.try_get::<i64, _>("is_current").unwrap_or(0) != 0,
                        installed_at: parse_dt(
                            &r.try_get::<String, _>("installed_at").unwrap_or_default(),
                        ),
                    })
                    .collect())
            }
            Self::Postgres(pool) => {
                let rows = sqlx::query(
                    "SELECT id, kind, slug, extension_id, version, checksum_sha256, signature_status,
                            signer_key_id, snapshot_path, is_current, installed_at
                     FROM extension_versions
                     WHERE kind = $1 AND slug = $2
                     ORDER BY installed_at DESC LIMIT 20",
                )
                .bind(kind)
                .bind(slug)
                .fetch_all(pool)
                .await?;
                Ok(rows
                    .into_iter()
                    .map(|r| ExtensionVersionRecord {
                        id: r.try_get("id").unwrap_or_default(),
                        kind: r.try_get("kind").unwrap_or_default(),
                        slug: r.try_get("slug").unwrap_or_default(),
                        extension_id: r.try_get("extension_id").unwrap_or_default(),
                        version: r.try_get("version").unwrap_or_default(),
                        checksum_sha256: r.try_get("checksum_sha256").unwrap_or_default(),
                        signature_status: r.try_get("signature_status").unwrap_or_default(),
                        signer_key_id: r.try_get("signer_key_id").unwrap_or_default(),
                        snapshot_path: r.try_get("snapshot_path").unwrap_or_default(),
                        is_current: r.try_get::<bool, _>("is_current").unwrap_or(false),
                        installed_at: r.try_get("installed_at").unwrap_or_else(|_| Utc::now()),
                    })
                    .collect())
            }
        }
    }

    pub async fn clear_version_snapshot_path(&self, id: &str) -> Result<(), CoreError> {
        match self {
            Self::Sqlite(pool) => {
                sqlx::query("UPDATE extension_versions SET snapshot_path = '' WHERE id = ?1")
                    .bind(id)
                    .execute(pool)
                    .await?;
            }
            Self::Postgres(pool) => {
                sqlx::query("UPDATE extension_versions SET snapshot_path = '' WHERE id = $1")
                    .bind(id)
                    .execute(pool)
                    .await?;
            }
        }
        Ok(())
    }

    pub async fn delete_extension_versions(&self, kind: &str, slug: &str) -> Result<(), CoreError> {
        match self {
            Self::Sqlite(pool) => {
                sqlx::query("DELETE FROM extension_versions WHERE kind = ?1 AND slug = ?2")
                    .bind(kind)
                    .bind(slug)
                    .execute(pool)
                    .await?;
            }
            Self::Postgres(pool) => {
                sqlx::query("DELETE FROM extension_versions WHERE kind = $1 AND slug = $2")
                    .bind(kind)
                    .bind(slug)
                    .execute(pool)
                    .await?;
            }
        }
        Ok(())
    }

    // --- Staging Storage ---

    /// Deletes expired staging rows and returns their relative `zip_path` entries so the caller
    /// can remove the corresponding `.zip` files from disk and prevent staging disk exhaustion.
    pub async fn prune_expired_staged_extensions(&self) -> Result<Vec<String>, CoreError> {
        let now = Utc::now();
        match self {
            Self::Sqlite(pool) => {
                let now_str = now.to_rfc3339();
                let rows =
                    sqlx::query("SELECT zip_path FROM extension_staging WHERE expires_at < ?1")
                        .bind(&now_str)
                        .fetch_all(pool)
                        .await?;
                let paths: Vec<String> = rows
                    .into_iter()
                    .filter_map(|r| r.try_get::<String, _>("zip_path").ok())
                    .filter(|p| !p.is_empty())
                    .collect();
                sqlx::query("DELETE FROM extension_staging WHERE expires_at < ?1")
                    .bind(&now_str)
                    .execute(pool)
                    .await?;
                Ok(paths)
            }
            Self::Postgres(pool) => {
                let rows =
                    sqlx::query("SELECT zip_path FROM extension_staging WHERE expires_at < $1")
                        .bind(now)
                        .fetch_all(pool)
                        .await?;
                let paths: Vec<String> = rows
                    .into_iter()
                    .filter_map(|r| r.try_get::<String, _>("zip_path").ok())
                    .filter(|p| !p.is_empty())
                    .collect();
                sqlx::query("DELETE FROM extension_staging WHERE expires_at < $1")
                    .bind(now)
                    .execute(pool)
                    .await?;
                Ok(paths)
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn save_staged_extension(
        &self,
        report: &ExtensionInspectReport,
        zip_path: &str,
        created_by: Option<&str>,
    ) -> Result<(), CoreError> {
        let now = Utc::now();
        let expires = now + Duration::minutes(30);
        let report_val =
            serde_json::to_value(report).map_err(|e| CoreError::Internal(e.to_string()))?;

        match self {
            Self::Sqlite(pool) => {
                let now_str = now.to_rfc3339();
                let exp_str = expires.to_rfc3339();
                let rep_str = serde_json::to_string(&report_val)
                    .map_err(|e| CoreError::Internal(e.to_string()))?;
                sqlx::query(
                    "INSERT INTO extension_staging
                        (stage_id, kind, slug, extension_id, version, source_type, source_ref,
                         zip_path, package_sha256, report_json, created_by, created_at, expires_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)",
                )
                .bind(&report.stage_id)
                .bind(report.kind.as_str())
                .bind(&report.slug)
                .bind(&report.extension_id)
                .bind(&report.version)
                .bind(&report.source_type)
                .bind(&report.source_ref)
                .bind(zip_path)
                .bind(&report.package_sha256)
                .bind(&rep_str)
                .bind(created_by)
                .bind(&now_str)
                .bind(&exp_str)
                .execute(pool)
                .await?;
            }
            Self::Postgres(pool) => {
                sqlx::query(
                    "INSERT INTO extension_staging
                        (stage_id, kind, slug, extension_id, version, source_type, source_ref,
                         zip_path, package_sha256, report_json, created_by, created_at, expires_at)
                     VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13)",
                )
                .bind(&report.stage_id)
                .bind(report.kind.as_str())
                .bind(&report.slug)
                .bind(&report.extension_id)
                .bind(&report.version)
                .bind(&report.source_type)
                .bind(&report.source_ref)
                .bind(zip_path)
                .bind(&report.package_sha256)
                .bind(&report_val)
                .bind(created_by)
                .bind(now)
                .bind(expires)
                .execute(pool)
                .await?;
            }
        }
        Ok(())
    }

    pub async fn load_staged_extension(
        &self,
        stage_id: &str,
    ) -> Result<Option<(ExtensionInspectReport, String)>, CoreError> {
        let now = Utc::now();
        match self {
            Self::Sqlite(pool) => {
                let row = sqlx::query(
                    "SELECT zip_path, report_json, expires_at FROM extension_staging WHERE stage_id = ?1 LIMIT 1",
                )
                .bind(stage_id)
                .fetch_optional(pool)
                .await?;
                let Some(r) = row else {
                    return Ok(None);
                };
                let exp = parse_dt(&r.try_get::<String, _>("expires_at").unwrap_or_default());
                if exp < now {
                    return Ok(None);
                }
                let zip_path: String = r.try_get("zip_path").unwrap_or_default();
                let raw: String = r.try_get("report_json").unwrap_or_default();
                let report: ExtensionInspectReport = serde_json::from_str(&raw)
                    .map_err(|e| CoreError::Internal(format!("corrupt staging report: {e}")))?;
                Ok(Some((report, zip_path)))
            }
            Self::Postgres(pool) => {
                let row = sqlx::query(
                    "SELECT zip_path, report_json, expires_at FROM extension_staging WHERE stage_id = $1 LIMIT 1",
                )
                .bind(stage_id)
                .fetch_optional(pool)
                .await?;
                let Some(r) = row else {
                    return Ok(None);
                };
                let exp: DateTime<Utc> = r.try_get("expires_at").unwrap_or(now);
                if exp < now {
                    return Ok(None);
                }
                let zip_path: String = r.try_get("zip_path").unwrap_or_default();
                let val: Value = r.try_get("report_json").unwrap_or(Value::Null);
                let report: ExtensionInspectReport = serde_json::from_value(val)
                    .map_err(|e| CoreError::Internal(format!("corrupt staging report: {e}")))?;
                Ok(Some((report, zip_path)))
            }
        }
    }

    pub async fn delete_staged_extension(&self, stage_id: &str) -> Result<(), CoreError> {
        match self {
            Self::Sqlite(pool) => {
                sqlx::query("DELETE FROM extension_staging WHERE stage_id = ?1")
                    .bind(stage_id)
                    .execute(pool)
                    .await?;
            }
            Self::Postgres(pool) => {
                sqlx::query("DELETE FROM extension_staging WHERE stage_id = $1")
                    .bind(stage_id)
                    .execute(pool)
                    .await?;
            }
        }
        Ok(())
    }
}

// ============================================================================
// High-Level External Inspection, Commit & Rollback on AppContext
// ============================================================================

fn compute_plugin_risk_level(perms: &PluginPermissions) -> &'static str {
    if perms.admin_iframe
        || perms.fs_data
        || !perms.http_outbound.is_empty()
        || perms.hooks.iter().any(|h| h.starts_with("payment:"))
    {
        "high"
    } else if perms.kv_storage
        || !perms.routes.is_empty()
        || !perms.api_routes.is_empty()
        || !perms.cron_jobs.is_empty()
        || perms.hooks.iter().any(|h| h.starts_with("shipping:"))
    {
        "medium"
    } else {
        "low"
    }
}

fn compute_permission_diff(old: &PluginPermissions, new: &PluginPermissions) -> Vec<String> {
    let mut diff = Vec::new();
    if !old.kv_storage && new.kv_storage {
        diff.push("+ kv_storage".to_string());
    }
    if !old.fs_data && new.fs_data {
        diff.push("+ fs_data".to_string());
    }
    if !old.admin_iframe && new.admin_iframe {
        diff.push("+ admin_iframe (HIGH RISK)".to_string());
    }
    for h in &new.hooks {
        if !old.hooks.contains(h) {
            diff.push(format!("+ hook:{h}"));
        }
    }
    for r in &new.routes {
        if !old.routes.contains(r) {
            diff.push(format!("+ route:{r}"));
        }
    }
    for ar in &new.api_routes {
        if !old.api_routes.iter().any(|x| x.path == ar.path) {
            diff.push(format!("+ api:{} ({})", ar.path, ar.auth));
        }
    }
    for host in &new.http_outbound {
        if !old.http_outbound.contains(host) {
            diff.push(format!("+ http_outbound:{host}"));
        }
    }
    for cj in &new.cron_jobs {
        if !old.cron_jobs.iter().any(|x| x.name == cj.name) {
            diff.push(format!("+ cron:{} ({}s)", cj.name, cj.interval_seconds));
        }
    }
    diff
}

fn copy_dir_recursive(src: &Path, dst: &Path) -> Result<(), CoreError> {
    std::fs::create_dir_all(dst)?;
    for entry in std::fs::read_dir(src)? {
        let entry = entry?;
        let path = entry.path();
        let meta = std::fs::symlink_metadata(&path)?;
        if meta.file_type().is_symlink() {
            continue;
        }
        let target = dst.join(entry.file_name());
        if meta.is_dir() {
            copy_dir_recursive(&path, &target)?;
        } else if meta.is_file() {
            std::fs::copy(&path, &target)?;
        }
    }
    Ok(())
}

impl AppContext {
    fn staging_dir(&self) -> PathBuf {
        self.config.data_dir.join("staging")
    }

    async fn load_spec_trusted_keys(&self) -> Result<Vec<TrustedSigningKey>, CoreError> {
        let rows = self.db.list_trusted_signing_keys().await?;
        Ok(rows
            .into_iter()
            .map(|r| TrustedSigningKey {
                key_id: r.key_id,
                label: r.label,
                public_key: r.public_key,
            })
            .collect())
    }

    async fn check_missing_dependencies(
        &self,
        deps: &[ferrous_cms_extension_spec::DependencySpec],
    ) -> Result<Vec<String>, CoreError> {
        if deps.is_empty() {
            return Ok(Vec::new());
        }
        let settings = self.db.get_site_settings(&self.config.public_url).await?;
        let plugins = self.db.list_plugins().await?;
        let data_dir = self.config.data_dir.clone();
        let themes = tokio::task::spawn_blocking(move || ferrous_cms_theme::list_themes(&data_dir))
            .await
            .unwrap_or_default();
        let mut missing = Vec::new();
        for dep in deps {
            if dep.optional {
                continue;
            }
            if let Some(mod_name) = dep.id.strip_prefix("cms.") {
                if !settings.active_modules.iter().any(|m| m == mod_name) {
                    missing.push(format!("Core module '{}' must be enabled", mod_name));
                }
                continue;
            }
            if let Some(p) = plugins
                .iter()
                .find(|p| p.status == "active" && (p.extension_id == dep.id || p.slug == dep.id))
            {
                if !dep.version.trim().is_empty() {
                    if let (Ok(req), Ok(ver)) = (
                        ferrous_cms_extension_spec::parse_semver_req(&dep.version),
                        ferrous_cms_extension_spec::validate_semver(&p.version),
                    ) {
                        if !req.matches(&ver) {
                            missing.push(format!(
                                "Plugin '{}' version {} does not match required '{}'",
                                dep.id, p.version, dep.version
                            ));
                        }
                    }
                }
                continue;
            }
            if let Some(th) = themes.iter().find(|t| t.id == dep.id || t.slug == dep.id) {
                if !dep.version.trim().is_empty() {
                    if let (Ok(req), Ok(ver)) = (
                        ferrous_cms_extension_spec::parse_semver_req(&dep.version),
                        ferrous_cms_extension_spec::validate_semver(&th.version),
                    ) {
                        if !req.matches(&ver) {
                            missing.push(format!(
                                "Theme '{}' version {} does not match required '{}'",
                                dep.id, th.version, dep.version
                            ));
                        }
                    }
                }
                continue;
            }
            missing.push(format!("Required dependency '{}' is not active", dep.id));
        }
        Ok(missing)
    }

    async fn prune_expired_staging_files(&self) {
        let expired_rels = self
            .db
            .prune_expired_staged_extensions()
            .await
            .unwrap_or_default();
        let staging_root = self.staging_dir();
        let _ = tokio::task::spawn_blocking(move || {
            for rel in expired_rels {
                if !rel.contains('/') && !rel.contains('\\') && !rel.contains("..") {
                    let _ = std::fs::remove_file(staging_root.join(rel));
                }
            }
            // Opportunistically sweep any orphan `.zip` files older than 35 minutes.
            if let Ok(rd) = std::fs::read_dir(&staging_root) {
                let cutoff = std::time::SystemTime::now()
                    .checked_sub(std::time::Duration::from_secs(35 * 60));
                if let Some(cutoff_ts) = cutoff {
                    for ent in rd.flatten() {
                        let p = ent.path();
                        if p.extension().and_then(|e| e.to_str()) == Some("zip") {
                            if let Ok(meta) = std::fs::symlink_metadata(&p) {
                                if meta.is_file() && meta.modified().is_ok_and(|m| m < cutoff_ts) {
                                    let _ = std::fs::remove_file(p);
                                }
                            }
                        }
                    }
                }
            }
        })
        .await;
    }

    /// Syncs an external HTTPS Registry (`index.json`), validating schema + optional Ed25519 signature.
    pub async fn sync_extension_registry(
        &self,
        registry_id: &str,
    ) -> Result<ExtensionRegistryRecord, CoreError> {
        let reg = self
            .db
            .get_extension_registry(registry_id)
            .await?
            .ok_or_else(|| CoreError::NotFound(format!("registry '{registry_id}' not found")))?;

        let fetch_res = ssrf_fetch_bytes(
            &reg.url,
            MAX_REGISTRY_INDEX_BYTES,
            self.config.allow_loopback_extension_urls_for_test,
            None,
        )
        .await;

        let bytes = match fetch_res {
            Ok((b, _)) => b,
            Err(err) => {
                let _ = self
                    .db
                    .update_registry_sync_state(&reg.id, None, &err.to_string())
                    .await;
                return Err(err);
            }
        };

        let index: RegistryIndex = match serde_json::from_slice(&bytes) {
            Ok(idx) => idx,
            Err(e) => {
                let msg = format!("invalid registry index JSON: {e}");
                let _ = self
                    .db
                    .update_registry_sync_state(&reg.id, None, &msg)
                    .await;
                return Err(CoreError::Validation(msg));
            }
        };

        if let Err(e) = validate_registry_index_with_options(
            &index,
            self.config.allow_loopback_extension_urls_for_test,
        ) {
            let msg = e.to_string();
            let _ = self
                .db
                .update_registry_sync_state(&reg.id, None, &msg)
                .await;
            return Err(CoreError::Validation(msg));
        }

        if !reg.public_key.trim().is_empty() {
            if let Err(e) = verify_registry_index_signature(&index, &reg.public_key) {
                let msg = e.to_string();
                let _ = self
                    .db
                    .update_registry_sync_state(&reg.id, None, &msg)
                    .await;
                return Err(CoreError::Forbidden(msg));
            }
        }

        self.db
            .update_registry_sync_state(&reg.id, Some(&index), "")
            .await
    }

    /// Stage 1 of External Install: inspects a `.zip` package (theme or plugin) without touching
    /// live files, returning compatibility, Ed25519 signature status, README, previews, and permissions.
    pub async fn inspect_extension_zip(
        &self,
        kind: ExtensionKind,
        zip_bytes: Vec<u8>,
        source_type: &str,
        source_ref: &str,
        actor_id: Option<&str>,
    ) -> Result<ExtensionInspectReport, CoreError> {
        let package_sha256 = sha256_hex(&zip_bytes);
        let trusted_keys = self.load_spec_trusted_keys().await?;
        let policy = self.db.get_extension_policy().await;
        let stage_id = new_id();

        let report = match kind {
            ExtensionKind::Theme => {
                let data_dir = self.config.data_dir.clone();
                let zip_for_inspect = zip_bytes.clone();
                let keys_c = trusted_keys.clone();
                let inspected = tokio::task::spawn_blocking(move || {
                    inspect_theme_zip(&data_dir, &zip_for_inspect, CMS_VERSION, &keys_c)
                })
                .await
                .map_err(|_| CoreError::Internal("theme inspect worker failed".to_string()))?
                .map_err(|e| match e {
                    ferrous_cms_theme::ThemeError::Security(m) => CoreError::Forbidden(m),
                    other => CoreError::Validation(other.to_string()),
                })?;

                let missing_dependencies = self
                    .check_missing_dependencies(&inspected.manifest.dependencies)
                    .await?;
                let data_dir_chk = self.config.data_dir.clone();
                let slug_chk = inspected.manifest.slug.clone();
                let existing_version = tokio::task::spawn_blocking(move || {
                    load_theme(&data_dir_chk, &slug_chk)
                        .ok()
                        .map(|t| t.manifest.version)
                })
                .await
                .unwrap_or(None);

                let preview_urls: Vec<String> = inspected
                    .preview_files
                    .keys()
                    .map(|rel| format!("/api/v1/extensions/staging/{stage_id}/preview/{rel}"))
                    .collect();
                let locales: Vec<String> = inspected.locales.keys().cloned().collect();
                let requires_unsigned_ack = matches!(
                    inspected.signature.status,
                    SignatureStatus::Unsigned | SignatureStatus::VerifiedUntrustedKey
                );
                let blocked_by_signed_policy = policy.require_signed_extensions
                    && inspected.signature.status == SignatureStatus::Unsigned;

                ExtensionInspectReport {
                    stage_id: stage_id.clone(),
                    kind: ExtensionKind::Theme,
                    extension_id: inspected.manifest.id.clone(),
                    slug: inspected.manifest.slug.clone(),
                    name: inspected.manifest.name.clone(),
                    version: inspected.manifest.version.clone(),
                    author: inspected.manifest.author.clone(),
                    license: inspected.manifest.license.clone(),
                    description: if !inspected.manifest.description_vi.is_empty() {
                        inspected.manifest.description_vi.clone()
                    } else {
                        inspected.manifest.description_en.clone()
                    },
                    homepage: inspected.manifest.homepage.clone(),
                    repository: inspected.manifest.repository.clone(),
                    source_type: source_type.to_string(),
                    source_ref: source_ref.to_string(),
                    package_sha256,
                    total_uncompressed_bytes: inspected.total_uncompressed_bytes,
                    readme_md: inspected.readme_md,
                    license_text: inspected.license_text,
                    locales,
                    preview_urls,
                    compatibility: inspected.compatibility,
                    missing_dependencies,
                    signature: inspected.signature,
                    dev_only: false,
                    existing_version,
                    risk_level: "low".to_string(),
                    requested_permissions: None,
                    permission_diff: Vec::new(),
                    requires_unsigned_ack,
                    blocked_by_signed_policy,
                }
            }
            ExtensionKind::Plugin => {
                let runtime = self.plugin_runtime.clone();
                let zip_for_inspect = zip_bytes.clone();
                let keys_c = trusted_keys.clone();
                let inspected: ExtractedPluginPackage = tokio::task::spawn_blocking(move || {
                    inspect_plugin_zip(&runtime, &zip_for_inspect, CMS_VERSION, &keys_c)
                })
                .await
                .map_err(|_| CoreError::Internal("plugin inspect worker failed".to_string()))?
                .map_err(|e| match e {
                    ferrous_cms_plugin_host::PluginHostError::PermissionDenied(m) => {
                        CoreError::Forbidden(m)
                    }
                    other => CoreError::Validation(other.to_string()),
                })?;

                let deps_spec: Vec<ferrous_cms_extension_spec::DependencySpec> = inspected
                    .manifest
                    .dependencies
                    .iter()
                    .map(|d| ferrous_cms_extension_spec::DependencySpec {
                        id: d.id.clone(),
                        version: d.version.clone(),
                        optional: d.optional,
                    })
                    .collect();
                let missing_dependencies = self.check_missing_dependencies(&deps_spec).await?;

                let existing = self.db.get_plugin_by_slug(&inspected.manifest.slug).await?;
                let existing_version = existing
                    .as_ref()
                    .filter(|p| p.status != "uninstalled_preserved")
                    .map(|p| p.version.clone());
                let permission_diff = existing
                    .as_ref()
                    .map(|old| {
                        compute_permission_diff(
                            &old.approved_permissions,
                            &inspected.manifest.permissions,
                        )
                    })
                    .unwrap_or_default();

                let preview_urls: Vec<String> = inspected
                    .preview_files
                    .keys()
                    .map(|rel| format!("/api/v1/extensions/staging/{stage_id}/preview/{rel}"))
                    .collect();
                let locales: Vec<String> = inspected.locales.keys().cloned().collect();
                let total_uncompressed_bytes: u64 = inspected
                    .files
                    .values()
                    .map(|v| u64::try_from(v.len()).unwrap_or(0))
                    .sum();
                let risk_level =
                    compute_plugin_risk_level(&inspected.manifest.permissions).to_string();
                let requires_unsigned_ack = matches!(
                    inspected.signature.status,
                    SignatureStatus::Unsigned | SignatureStatus::VerifiedUntrustedKey
                );
                let blocked_by_signed_policy = policy.require_signed_extensions
                    && inspected.signature.status == SignatureStatus::Unsigned;

                ExtensionInspectReport {
                    stage_id: stage_id.clone(),
                    kind: ExtensionKind::Plugin,
                    extension_id: inspected.manifest.id.clone(),
                    slug: inspected.manifest.slug.clone(),
                    name: inspected.manifest.name.clone(),
                    version: inspected.manifest.version.clone(),
                    author: inspected.manifest.author.clone(),
                    license: inspected.manifest.license.clone(),
                    description: inspected.manifest.description.clone(),
                    homepage: inspected.manifest.homepage.clone(),
                    repository: inspected.manifest.repository.clone(),
                    source_type: source_type.to_string(),
                    source_ref: source_ref.to_string(),
                    package_sha256,
                    total_uncompressed_bytes,
                    readme_md: inspected.readme_md,
                    license_text: inspected.license_text,
                    locales,
                    preview_urls,
                    compatibility: inspected.compatibility,
                    missing_dependencies,
                    signature: inspected.signature,
                    dev_only: inspected.manifest.dev_only,
                    existing_version,
                    risk_level,
                    requested_permissions: Some(inspected.manifest.permissions.clone()),
                    permission_diff,
                    requires_unsigned_ack,
                    blocked_by_signed_policy,
                }
            }
        };

        // Prune expired staging rows & files on disk before persisting the new staged archive
        self.prune_expired_staging_files().await;

        // Persist staged ZIP safely on disk for commit step
        let staging_root = self.staging_dir();
        let zip_rel = format!("{stage_id}.zip");
        let zip_disk = staging_root.join(&zip_rel);
        tokio::task::spawn_blocking(move || -> Result<(), CoreError> {
            std::fs::create_dir_all(&staging_root)?;
            std::fs::write(&zip_disk, &zip_bytes)?;
            Ok(())
        })
        .await
        .map_err(|_| CoreError::Internal("staging write failed".to_string()))??;

        self.db
            .save_staged_extension(&report, &zip_rel, actor_id)
            .await?;
        Ok(report)
    }

    /// Serves a validated preview image out of a staged extension `.zip` archive.
    pub async fn read_staged_preview_asset(
        &self,
        stage_id: &str,
        rel_path: &str,
    ) -> Result<(Vec<u8>, &'static str), CoreError> {
        let clean_rel = validate_safe_archive_rel_path(rel_path)
            .map_err(|e| CoreError::Forbidden(e.to_string()))?;
        let Some((report, zip_rel)) = self.db.load_staged_extension(stage_id).await? else {
            return Err(CoreError::NotFound(
                "staged extension expired or not found".to_string(),
            ));
        };
        let zip_path = self.staging_dir().join(&zip_rel);
        let kind = report.kind;
        let data_dir = self.config.data_dir.clone();
        let runtime = self.plugin_runtime.clone();
        let rel_c = clean_rel.clone();

        let bytes = tokio::task::spawn_blocking(move || -> Result<Vec<u8>, CoreError> {
            let raw = std::fs::read(&zip_path)?;
            let preview_map = match kind {
                ExtensionKind::Theme => {
                    inspect_theme_zip(&data_dir, &raw, CMS_VERSION, &[])
                        .map_err(|e| CoreError::Validation(e.to_string()))?
                        .preview_files
                }
                ExtensionKind::Plugin => {
                    inspect_plugin_zip(&runtime, &raw, CMS_VERSION, &[])
                        .map_err(|e| CoreError::Validation(e.to_string()))?
                        .preview_files
                }
            };
            preview_map
                .get(&rel_c)
                .cloned()
                .ok_or_else(|| CoreError::NotFound("preview image not found".to_string()))
        })
        .await
        .map_err(|_| CoreError::Internal("preview read task failed".to_string()))??;

        let mime = match Path::new(&clean_rel)
            .extension()
            .and_then(|s| s.to_str())
            .map(str::to_ascii_lowercase)
            .as_deref()
        {
            Some("png") => "image/png",
            Some("jpg" | "jpeg") => "image/jpeg",
            Some("webp") => "image/webp",
            Some("avif") => "image/avif",
            Some("svg") => "image/svg+xml",
            _ => "application/octet-stream",
        };
        Ok((bytes, mime))
    }

    /// Stage 2 of External Install: validates admin approval, signature policy, optional key trust,
    /// snapshots previous version for rollback, and atomically installs the staged package.
    pub async fn commit_staged_extension(
        &self,
        stage_id: &str,
        params: CommitExtensionParams,
        actor_id: Option<&str>,
    ) -> Result<CommitExtensionResult, CoreError> {
        let Some((report, zip_rel)) = self.db.load_staged_extension(stage_id).await? else {
            return Err(CoreError::NotFound(
                "staged extension expired or not found; please re-inspect".to_string(),
            ));
        };

        if !report.compatibility.compatible {
            return Err(CoreError::Validation(format!(
                "extension is incompatible: {}",
                report.compatibility.issues.join("; ")
            )));
        }
        if !report.missing_dependencies.is_empty() {
            return Err(CoreError::Validation(format!(
                "missing required dependencies: {}",
                report.missing_dependencies.join("; ")
            )));
        }
        if report.signature.status == SignatureStatus::Invalid {
            return Err(CoreError::Forbidden(
                "cannot install extension with invalid signature or checksum".to_string(),
            ));
        }

        let policy = self.db.get_extension_policy().await;
        if policy.require_signed_extensions && report.signature.status == SignatureStatus::Unsigned
        {
            return Err(CoreError::Forbidden(
                "site security policy requires signed extensions (requireSignedExtensions=true)"
                    .to_string(),
            ));
        }

        // Optionally trust signer key before re-verifying
        if params.trust_signer_key && !report.signature.public_key.trim().is_empty() {
            let label = if params.trust_key_label.trim().is_empty() {
                if !report.author.trim().is_empty() {
                    report.author.clone()
                } else {
                    report.signature.key_id.clone()
                }
            } else {
                params.trust_key_label.trim().to_string()
            };
            self.db
                .add_trusted_signing_key(&label, &report.signature.public_key, actor_id)
                .await?;
        } else if policy.require_signed_extensions
            && report.signature.status == SignatureStatus::VerifiedUntrustedKey
        {
            return Err(CoreError::Forbidden(
                "site policy requires a trusted signing key; add/trust the signer key first"
                    .to_string(),
            ));
        } else if report.requires_unsigned_ack && !params.acknowledge_unsigned {
            return Err(CoreError::Validation(
                "extension is unsigned or signed by an untrusted key; set acknowledgeUnsigned=true to proceed"
                    .to_string(),
            ));
        }

        if report.dev_only && params.activate_immediately && !params.confirm_dev_only {
            return Err(CoreError::Validation(
                "dev_only plugin requires confirmDevOnly=true to activate".to_string(),
            ));
        }

        let zip_disk = self.staging_dir().join(&zip_rel);
        let zip_disk_read = zip_disk.clone();
        let zip_bytes = tokio::task::spawn_blocking(move || std::fs::read(&zip_disk_read))
            .await
            .map_err(|_| CoreError::Internal("read staged zip failed".to_string()))??;

        // Anti-TOCTOU integrity check: ensure the staged archive on disk matches the exact inspected SHA-256.
        let disk_sha256 = sha256_hex(&zip_bytes);
        if !crate::security::ct_eq_str(&disk_sha256, &report.package_sha256) {
            return Err(CoreError::Forbidden(
                "staged extension archive changed on disk since inspection (SHA-256 mismatch)"
                    .to_string(),
            ));
        }

        let trusted_keys = self.load_spec_trusted_keys().await?;

        let result = match report.kind {
            ExtensionKind::Theme => {
                let data_dir = self.config.data_dir.clone();
                let inspected = tokio::task::spawn_blocking(move || {
                    inspect_theme_zip(&data_dir, &zip_bytes, CMS_VERSION, &trusted_keys)
                })
                .await
                .map_err(|_| CoreError::Internal("theme re-inspect failed".to_string()))?
                .map_err(|e| CoreError::Validation(e.to_string()))?;

                if inspected.signature.status == SignatureStatus::Invalid {
                    return Err(CoreError::Forbidden(
                        "staged theme failed signature verification during commit".to_string(),
                    ));
                }
                if policy.require_signed_extensions
                    && inspected.signature.status != SignatureStatus::VerifiedTrusted
                {
                    return Err(CoreError::Forbidden(
                        "site policy requires a trusted Ed25519 signed theme".to_string(),
                    ));
                }

                let slug = inspected.manifest.slug.clone();
                let prev_ver = report.existing_version.clone().unwrap_or_default();
                let snap_rel = if !prev_ver.is_empty() {
                    let s = format!(".history/{slug}/{prev_ver}-{}", new_id());
                    Some(s)
                } else {
                    None
                };
                let snap_disk = snap_rel
                    .as_ref()
                    .map(|r| themes_dir(&self.config.data_dir).join(r));

                let data_dir_c = self.config.data_dir.clone();
                let inspected_c = inspected.clone();
                let snap_disk_c = snap_disk.clone();
                let summary = tokio::task::spawn_blocking(move || {
                    commit_inspected_theme(&data_dir_c, &inspected_c, snap_disk_c.as_deref())
                })
                .await
                .map_err(|_| CoreError::Internal("theme commit failed".to_string()))?
                .map_err(|e| CoreError::Validation(e.to_string()))?;

                if let Some(ref srel) = snap_rel {
                    let _ = self
                        .db
                        .update_version_snapshot_path("theme", &slug, &prev_ver, srel)
                        .await;
                }
                let manifest_val =
                    serde_json::to_value(&inspected.manifest).unwrap_or_else(|_| json!({}));
                self.db
                    .upsert_installed_theme_meta(
                        &slug,
                        &inspected.manifest.id,
                        &inspected.manifest.name,
                        &inspected.manifest.version,
                        &inspected.manifest.parent,
                        &report.source_type,
                        &report.source_ref,
                        inspected.signature.status.as_str(),
                        &inspected.signature.key_id,
                        &inspected.signature.checksums_sha256,
                        &prev_ver,
                        &manifest_val,
                        "installed",
                    )
                    .await?;
                self.db
                    .record_extension_version(
                        "theme",
                        &slug,
                        &inspected.manifest.id,
                        &inspected.manifest.version,
                        &inspected.signature.checksums_sha256,
                        inspected.signature.status.as_str(),
                        &inspected.signature.key_id,
                        &manifest_val,
                        "",
                        true,
                    )
                    .await?;
                self.prune_old_snapshots("theme", &slug).await;

                CommitExtensionResult {
                    kind: ExtensionKind::Theme,
                    slug: summary.slug.clone(),
                    extension_id: summary.id.clone(),
                    version: summary.version.clone(),
                    previous_version: prev_ver,
                    status: "installed".to_string(),
                    plugin: None,
                    theme: Some(summary),
                }
            }
            ExtensionKind::Plugin => {
                let runtime = self.plugin_runtime.clone();
                let pkg = tokio::task::spawn_blocking(move || {
                    inspect_plugin_zip(&runtime, &zip_bytes, CMS_VERSION, &trusted_keys)
                })
                .await
                .map_err(|_| CoreError::Internal("plugin re-inspect failed".to_string()))?
                .map_err(|e| CoreError::Validation(e.to_string()))?;

                if pkg.signature.status == SignatureStatus::Invalid {
                    return Err(CoreError::Forbidden(
                        "staged plugin failed signature verification during commit".to_string(),
                    ));
                }
                if policy.require_signed_extensions
                    && pkg.signature.status != SignatureStatus::VerifiedTrusted
                {
                    return Err(CoreError::Forbidden(
                        "site policy requires a trusted Ed25519 signed plugin".to_string(),
                    ));
                }

                let slug = pkg.manifest.slug.clone();
                let prev_ver = report.existing_version.clone().unwrap_or_default();
                let snap_rel = if !prev_ver.is_empty() {
                    Some(format!(".history/{slug}/{prev_ver}-{}", new_id()))
                } else {
                    None
                };
                let snap_disk = snap_rel.as_ref().map(|r| self.plugins_store_dir().join(r));

                let meta = PluginInstallMeta {
                    source_type: report.source_type.clone(),
                    source_ref: report.source_ref.clone(),
                    signature_status: pkg.signature.status.as_str().to_string(),
                    signer_key_id: pkg.signature.key_id.clone(),
                    checksum_sha256: pkg.signature.checksums_sha256.clone(),
                };
                let manifest_val =
                    serde_json::to_value(&pkg.manifest).unwrap_or_else(|_| json!({}));

                let mut rec = self
                    .install_extracted_plugin_with_meta(
                        pkg.clone(),
                        meta,
                        snap_disk,
                        Some(prev_ver.clone()),
                    )
                    .await?;

                if let Some(ref srel) = snap_rel {
                    let _ = self
                        .db
                        .update_version_snapshot_path("plugin", &slug, &prev_ver, srel)
                        .await;
                }
                self.db
                    .record_extension_version(
                        "plugin",
                        &slug,
                        &pkg.manifest.id,
                        &pkg.manifest.version,
                        &pkg.signature.checksums_sha256,
                        pkg.signature.status.as_str(),
                        &pkg.signature.key_id,
                        &manifest_val,
                        "",
                        true,
                    )
                    .await?;
                self.prune_old_snapshots("plugin", &slug).await;

                if params.activate_immediately {
                    rec = self
                        .approve_and_activate_plugin(&slug, params.approved_permissions)
                        .await?;
                }

                CommitExtensionResult {
                    kind: ExtensionKind::Plugin,
                    slug: rec.slug.clone(),
                    extension_id: rec.extension_id.clone(),
                    version: rec.version.clone(),
                    previous_version: prev_ver,
                    status: rec.status.clone(),
                    plugin: Some(rec),
                    theme: None,
                }
            }
        };

        // Clean up staging file & row after successful commit
        let _ = self.db.delete_staged_extension(stage_id).await;
        let _ = tokio::task::spawn_blocking(move || {
            let _ = std::fs::remove_file(zip_disk);
        })
        .await;

        Ok(result)
    }

    async fn prune_old_snapshots(&self, kind: &str, slug: &str) {
        let Ok(versions) = self.db.list_extension_versions(kind, slug).await else {
            return;
        };
        if versions.len() <= MAX_RETAINED_VERSIONS {
            return;
        }
        let base = if kind == "theme" {
            themes_dir(&self.config.data_dir)
        } else {
            self.plugins_store_dir()
        };
        for old in versions.into_iter().skip(MAX_RETAINED_VERSIONS) {
            if !old.snapshot_path.is_empty() {
                let p = base.join(&old.snapshot_path);
                let _ = tokio::task::spawn_blocking(move || {
                    let _ = std::fs::remove_dir_all(p);
                })
                .await;
                let _ = self.db.clear_version_snapshot_path(&old.id).await;
            }
        }
    }

    /// Rolls back a theme or plugin to a previously snapshotted version atomically, preserving
    /// user settings and plugin KV storage intact.
    pub async fn rollback_extension(
        &self,
        kind: ExtensionKind,
        slug: &str,
        target_version: Option<&str>,
    ) -> Result<CommitExtensionResult, CoreError> {
        if slug.is_empty()
            || slug.len() > 64
            || !slug
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '-' | '_'))
        {
            return Err(CoreError::Validation(
                "invalid extension slug for rollback".to_string(),
            ));
        }

        let versions = self.db.list_extension_versions(kind.as_str(), slug).await?;
        let current_ver_before = versions
            .iter()
            .find(|v| v.is_current)
            .map(|v| v.version.clone())
            .unwrap_or_default();
        let candidate = versions
            .into_iter()
            .find(|v| {
                !v.is_current
                    && !v.snapshot_path.is_empty()
                    && target_version
                        .map(|tv| v.version == tv.trim())
                        .unwrap_or(true)
            })
            .ok_or_else(|| {
                CoreError::NotFound(format!(
                    "no rollback snapshot available for {} '{slug}'",
                    kind.as_str()
                ))
            })?;

        let expected_prefix = format!(".history/{slug}/");
        if !candidate.snapshot_path.starts_with(&expected_prefix)
            || candidate.snapshot_path.contains("..")
            || candidate.snapshot_path.contains('\\')
            || candidate.snapshot_path.contains('\0')
        {
            return Err(CoreError::Forbidden(
                "rollback snapshot path is outside extension history directory".to_string(),
            ));
        }

        let base_dir = match kind {
            ExtensionKind::Theme => themes_dir(&self.config.data_dir),
            ExtensionKind::Plugin => self.plugins_store_dir(),
        };
        let snap_dir = base_dir.join(&candidate.snapshot_path);
        let live_dir = base_dir.join(slug);
        let swap_backup = base_dir.join(format!(".history/{slug}/rollback-prev-{}", new_id()));
        let rollback_stage = base_dir.join(format!(".rollback-stage-{slug}-{}", new_id()));

        let snap_c = snap_dir.clone();
        let live_c = live_dir.clone();
        let swap_c = swap_backup.clone();
        let stage_c = rollback_stage.clone();
        tokio::task::spawn_blocking(move || -> Result<(), CoreError> {
            if !snap_c.is_dir() {
                return Err(CoreError::NotFound(
                    "rollback snapshot directory is missing on disk".to_string(),
                ));
            }
            if stage_c.exists() {
                let _ = std::fs::remove_dir_all(&stage_c);
            }
            copy_dir_recursive(&snap_c, &stage_c)?;
            if live_c.exists() {
                if let Some(p) = swap_c.parent() {
                    std::fs::create_dir_all(p)?;
                }
                std::fs::rename(&live_c, &swap_c)?;
            }
            std::fs::rename(&stage_c, &live_c)?;
            Ok(())
        })
        .await
        .map_err(|_| CoreError::Internal("rollback worker failed".to_string()))??;

        let swap_rel = swap_backup
            .strip_prefix(&base_dir)
            .ok()
            .map(|p| p.to_string_lossy().replace('\\', "/"))
            .unwrap_or_default();

        match kind {
            ExtensionKind::Theme => {
                let data_dir = self.config.data_dir.clone();
                let slug_c = slug.to_string();
                let loaded = tokio::task::spawn_blocking(move || load_theme(&data_dir, &slug_c))
                    .await
                    .map_err(|_| CoreError::Internal("load rolled-back theme failed".to_string()))?
                    .map_err(|e| CoreError::Internal(e.to_string()))?;
                let summary = loaded.to_summary();
                let manifest_val =
                    serde_json::to_value(&loaded.manifest).unwrap_or_else(|_| json!({}));
                if !swap_rel.is_empty() && !current_ver_before.is_empty() {
                    let _ = self
                        .db
                        .update_version_snapshot_path("theme", slug, &current_ver_before, &swap_rel)
                        .await;
                }
                self.db
                    .upsert_installed_theme_meta(
                        slug,
                        &summary.id,
                        &summary.name,
                        &summary.version,
                        &summary.parent,
                        "rollback",
                        &candidate.version,
                        &candidate.signature_status,
                        &candidate.signer_key_id,
                        &candidate.checksum_sha256,
                        &current_ver_before,
                        &manifest_val,
                        "installed",
                    )
                    .await?;
                self.db
                    .record_extension_version(
                        "theme",
                        slug,
                        &summary.id,
                        &summary.version,
                        &candidate.checksum_sha256,
                        &candidate.signature_status,
                        &candidate.signer_key_id,
                        &manifest_val,
                        "",
                        true,
                    )
                    .await?;
                Ok(CommitExtensionResult {
                    kind: ExtensionKind::Theme,
                    slug: summary.slug.clone(),
                    extension_id: summary.id.clone(),
                    version: summary.version.clone(),
                    previous_version: current_ver_before,
                    status: "installed".to_string(),
                    plugin: None,
                    theme: Some(summary),
                })
            }
            ExtensionKind::Plugin => {
                let old_rec = self.db.get_plugin_by_slug(slug).await?;
                let prev_ver = old_rec
                    .as_ref()
                    .map(|p| p.version.clone())
                    .unwrap_or_default();
                let prev_approved = old_rec
                    .as_ref()
                    .map(|p| p.approved_permissions.clone())
                    .unwrap_or_default();
                let was_active = old_rec
                    .as_ref()
                    .map(|p| p.status == "active" || p.status == "auto_disabled")
                    .unwrap_or(false);

                let toml_path = live_dir.join("plugin.toml");
                let raw_toml =
                    tokio::task::spawn_blocking(move || std::fs::read_to_string(toml_path))
                        .await
                        .map_err(|_| {
                            CoreError::Internal("read rolled-back plugin.toml failed".to_string())
                        })??;
                let manifest = ferrous_cms_plugin_host::parse_and_validate_manifest(&raw_toml)
                    .map_err(|e| CoreError::Internal(e.to_string()))?;
                let wasm_path = live_dir.join(&manifest.wasm_file);
                let wasm_bytes = tokio::task::spawn_blocking(move || std::fs::read(wasm_path))
                    .await
                    .map_err(|_| {
                        CoreError::Internal("read rolled-back wasm failed".to_string())
                    })??;
                let wasm_sha256 = sha256_hex(&wasm_bytes);

                let meta = PluginInstallMeta {
                    source_type: "rollback".to_string(),
                    source_ref: candidate.version.clone(),
                    signature_status: candidate.signature_status.clone(),
                    signer_key_id: candidate.signer_key_id.clone(),
                    checksum_sha256: candidate.checksum_sha256.clone(),
                };
                let rel_wasm = format!("{slug}/{}", manifest.wasm_file);
                let mut rec = self
                    .db
                    .upsert_installed_plugin_with_meta(
                        &manifest,
                        &rel_wasm,
                        &wasm_sha256,
                        &meta,
                        Some(&prev_ver),
                    )
                    .await?;
                if !swap_rel.is_empty() && !prev_ver.is_empty() {
                    let _ = self
                        .db
                        .update_version_snapshot_path("plugin", slug, &prev_ver, &swap_rel)
                        .await;
                }
                let manifest_val = serde_json::to_value(&manifest).unwrap_or_else(|_| json!({}));
                self.db
                    .record_extension_version(
                        "plugin",
                        slug,
                        &manifest.id,
                        &manifest.version,
                        &candidate.checksum_sha256,
                        &candidate.signature_status,
                        &candidate.signer_key_id,
                        &manifest_val,
                        "",
                        true,
                    )
                    .await?;

                // Restore previously approved subset strictly from the rolled-back authoritative manifest
                if was_active {
                    let admin_iframe =
                        manifest.permissions.admin_iframe && prev_approved.admin_iframe;
                    let restored_perms = PluginPermissions {
                        kv_storage: manifest.permissions.kv_storage && prev_approved.kv_storage,
                        routes: manifest
                            .permissions
                            .routes
                            .iter()
                            .filter(|r| prev_approved.routes.contains(*r))
                            .cloned()
                            .collect(),
                        api_routes: manifest
                            .permissions
                            .api_routes
                            .iter()
                            .filter(|m| prev_approved.api_routes.iter().any(|ar| ar.path == m.path))
                            .cloned()
                            .collect(),
                        hooks: manifest
                            .permissions
                            .hooks
                            .iter()
                            .filter(|h| prev_approved.hooks.contains(*h))
                            .cloned()
                            .collect(),
                        blocks: manifest
                            .permissions
                            .blocks
                            .iter()
                            .filter(|b| prev_approved.blocks.contains(*b))
                            .cloned()
                            .collect(),
                        block_defs: manifest
                            .permissions
                            .block_defs
                            .iter()
                            .filter(|m| prev_approved.block_defs.iter().any(|bd| bd.key == m.key))
                            .cloned()
                            .collect(),
                        content_types: manifest
                            .permissions
                            .content_types
                            .iter()
                            .filter(|m| {
                                prev_approved
                                    .content_types
                                    .iter()
                                    .any(|ct| ct.slug == m.slug)
                            })
                            .cloned()
                            .collect(),
                        field_types: manifest
                            .permissions
                            .field_types
                            .iter()
                            .filter(|m| prev_approved.field_types.iter().any(|ft| ft.key == m.key))
                            .cloned()
                            .collect(),
                        admin_pages: manifest
                            .permissions
                            .admin_pages
                            .iter()
                            .filter(|m| {
                                prev_approved.admin_pages.iter().any(|p| p.slug == m.slug)
                                    && (m.ui_mode != "sandbox_iframe" || admin_iframe)
                            })
                            .cloned()
                            .collect(),
                        dashboard_widgets: manifest
                            .permissions
                            .dashboard_widgets
                            .iter()
                            .filter(|m| {
                                prev_approved
                                    .dashboard_widgets
                                    .iter()
                                    .any(|w| w.key == m.key)
                            })
                            .cloned()
                            .collect(),
                        cron_jobs: manifest
                            .permissions
                            .cron_jobs
                            .iter()
                            .filter(|m| prev_approved.cron_jobs.iter().any(|c| c.name == m.name))
                            .cloned()
                            .collect(),
                        http_outbound: manifest
                            .permissions
                            .http_outbound
                            .iter()
                            .filter(|h| prev_approved.http_outbound.contains(*h))
                            .cloned()
                            .collect(),
                        fs_data: manifest.permissions.fs_data && prev_approved.fs_data,
                        admin_iframe,
                    };
                    rec = self
                        .db
                        .set_plugin_approval_and_status(slug, &restored_perms, "active")
                        .await?;
                }

                Ok(CommitExtensionResult {
                    kind: ExtensionKind::Plugin,
                    slug: rec.slug.clone(),
                    extension_id: rec.extension_id.clone(),
                    version: rec.version.clone(),
                    previous_version: prev_ver,
                    status: rec.status.clone(),
                    plugin: Some(rec),
                    theme: None,
                })
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn external_url_ssrf_guard_enforces_https_and_blocks_private_hosts() {
        for bad in [
            "http://example.com/pkg.zip",
            "https://127.0.0.1/pkg.zip",
            "https://localhost/pkg.zip",
            "https://169.254.169.254/latest/meta-data/",
            "https://10.0.0.5/pkg.zip",
            "https://192.168.1.1/pkg.zip",
            "https://172.16.0.1/pkg.zip",
            "https://100.64.0.1/pkg.zip",
            "https://[::1]/pkg.zip",
            "https://[::ffff:127.0.0.1]/pkg.zip",
            "https://user:pass@example.com/pkg.zip",
            "file:///etc/passwd",
        ] {
            assert!(
                validate_external_https_url(bad, false).is_err(),
                "expected SSRF guard to reject {bad}"
            );
        }
        assert!(validate_external_https_url("https://releases.example.org/ext.zip", false).is_ok());
    }
}
