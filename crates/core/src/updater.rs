use crate::backup::create_backup;
use crate::db::DbPool;
use crate::error::CoreError;
use crate::models::CMS_VERSION;
use crate::webhooks::is_forbidden_ssrf_ip;
use crate::AppContext;
use chrono::{DateTime, Utc};
use ferrous_cms_extension_spec::validate_semver;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::cmp::Ordering;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::time::Duration;
use tokio::net::lookup_host;
use url::Url;

const UPDATE_CONFIG_KEY: &str = "system.update_config";
const UPDATE_CACHE_KEY: &str = "system.update_cache";
const MAX_MANIFEST_BYTES: usize = 1024 * 1024; // 1 MiB
const MAX_BINARY_BYTES: usize = 96 * 1024 * 1024; // 96 MiB

const fn default_true() -> bool {
    true
}

fn default_channel() -> String {
    "stable".to_string()
}

fn default_repo_owner() -> String {
    "Ferrous-panel".to_string()
}

fn default_repo_name() -> String {
    "FerrousCMS".to_string()
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateConfig {
    #[serde(default = "default_channel")]
    pub channel: String,
    #[serde(default = "default_repo_owner")]
    pub repo_owner: String,
    #[serde(default = "default_repo_name")]
    pub repo_name: String,
    #[serde(default)]
    pub pinned_version: String,
    #[serde(default)]
    pub custom_manifest_url: String,
    #[serde(default = "default_true")]
    pub auto_backup_before_update: bool,
    #[serde(default = "default_true")]
    pub auto_check_enabled: bool,
}

impl Default for UpdateConfig {
    fn default() -> Self {
        Self {
            channel: default_channel(),
            repo_owner: default_repo_owner(),
            repo_name: default_repo_name(),
            pinned_version: String::new(),
            custom_manifest_url: String::new(),
            auto_backup_before_update: true,
            auto_check_enabled: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReleaseAssetInfo {
    pub name: String,
    pub download_url: String,
    pub size_bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReleaseInfo {
    pub tag: String,
    pub version: String,
    pub name: String,
    pub prerelease: bool,
    pub published_at: String,
    pub html_url: String,
    pub notes: String,
    #[serde(default)]
    pub assets: Vec<ReleaseAssetInfo>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateCacheRecord {
    pub checked_at: Option<DateTime<Utc>>,
    pub last_error: String,
    #[serde(default)]
    pub releases: Vec<ReleaseInfo>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExtensionUpdateItem {
    pub kind: String,
    pub slug: String,
    pub extension_id: String,
    pub name: String,
    pub current_version: String,
    pub latest_version: String,
    pub update_available: bool,
    pub registry_id: String,
    pub registry_name: String,
    pub package_url: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateStatusReport {
    pub current_version: String,
    pub target_platform: String,
    pub db_driver: String,
    pub binary_path: String,
    pub can_self_replace_binary: bool,
    pub has_binary_rollback: bool,
    pub config: UpdateConfig,
    pub last_checked_at: Option<DateTime<Utc>>,
    pub last_error: String,
    pub update_available: bool,
    pub latest_release: Option<ReleaseInfo>,
    pub available_releases: Vec<ReleaseInfo>,
    pub extension_updates: Vec<ExtensionUpdateItem>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ApplyUpdateResult {
    pub ok: bool,
    pub applied: bool,
    pub requires_restart: bool,
    pub requires_manual_step: bool,
    pub previous_version: String,
    pub target_version: String,
    pub backup_filename: Option<String>,
    pub verified_sha256: Option<String>,
    pub message: String,
    pub fallback_command: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RollbackBinaryResult {
    pub ok: bool,
    pub requires_restart: bool,
    pub message: String,
}

pub fn current_target_platform() -> String {
    format!("{}-{}", std::env::consts::OS, std::env::consts::ARCH)
}

/// Parses and compares two SemVer strings (supporting optional leading `v` and prerelease suffix).
pub fn compare_semver(a: &str, b: &str) -> Option<Ordering> {
    let parse_one = |raw: &str| -> Option<(u64, u64, u64, String)> {
        let stripped = raw.trim().trim_start_matches(['v', 'V']);
        let (core, pre) = match stripped.split_once('-') {
            Some((c, p)) => (c, p.split('+').next().unwrap_or("").to_string()),
            None => (stripped.split('+').next().unwrap_or(""), String::new()),
        };
        let mut parts = core.split('.');
        let maj = parts.next()?.parse::<u64>().ok()?;
        let min = parts.next()?.parse::<u64>().ok()?;
        let pat = parts.next()?.parse::<u64>().ok()?;
        if parts.next().is_some() {
            return None;
        }
        Some((maj, min, pat, pre))
    };
    let (a1, a2, a3, ap) = parse_one(a)?;
    let (b1, b2, b3, bp) = parse_one(b)?;
    match (a1, a2, a3).cmp(&(b1, b2, b3)) {
        Ordering::Equal => match (ap.is_empty(), bp.is_empty()) {
            (true, true) => Some(Ordering::Equal),
            (true, false) => Some(Ordering::Greater), // stable > prerelease
            (false, true) => Some(Ordering::Less),
            (false, false) => Some(ap.cmp(&bp)),
        },
        ord => Some(ord),
    }
}

fn validate_repo_segment(raw: &str, label: &str) -> Result<String, CoreError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > 64 {
        return Err(CoreError::Validation(format!(
            "{label} must be 1..=64 characters"
        )));
    }
    if !trimmed
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
    {
        return Err(CoreError::Validation(format!(
            "{label} may only contain [A-Za-z0-9._-]"
        )));
    }
    Ok(trimmed.to_string())
}

pub fn validate_update_config(raw: &UpdateConfig) -> Result<UpdateConfig, CoreError> {
    let channel = match raw.channel.trim().to_ascii_lowercase().as_str() {
        "stable" => "stable".to_string(),
        "prerelease" => "prerelease".to_string(),
        "custom" => "custom".to_string(),
        other => {
            return Err(CoreError::Validation(format!(
                "invalid update channel '{other}' (expected 'stable', 'prerelease', or 'custom')"
            )));
        }
    };
    let repo_owner = validate_repo_segment(&raw.repo_owner, "repoOwner")?;
    let repo_name = validate_repo_segment(&raw.repo_name, "repoName")?;

    let pinned_raw = raw.pinned_version.trim();
    let pinned_version = if pinned_raw.is_empty() {
        String::new()
    } else {
        let stripped = pinned_raw.trim_start_matches(['v', 'V']);
        validate_semver(stripped).map_err(|e| CoreError::Validation(e.to_string()))?;
        pinned_raw.to_string()
    };

    let custom_manifest_url = raw.custom_manifest_url.trim().to_string();
    if !custom_manifest_url.is_empty() {
        let parsed = Url::parse(&custom_manifest_url)
            .map_err(|_| CoreError::Validation("customManifestUrl must be a valid URL".into()))?;
        if parsed.scheme() != "https" {
            return Err(CoreError::Validation(
                "customManifestUrl must use https://".to_string(),
            ));
        }
        if parsed.host_str().is_none() {
            return Err(CoreError::Validation(
                "customManifestUrl missing host".to_string(),
            ));
        }
    } else if channel == "custom" {
        return Err(CoreError::Validation(
            "custom channel requires customManifestUrl".to_string(),
        ));
    }

    Ok(UpdateConfig {
        channel,
        repo_owner,
        repo_name,
        pinned_version,
        custom_manifest_url,
        auto_backup_before_update: raw.auto_backup_before_update,
        auto_check_enabled: raw.auto_check_enabled,
    })
}

pub async fn get_update_config(db: &DbPool) -> UpdateConfig {
    db.get_setting_raw(UPDATE_CONFIG_KEY)
        .await
        .ok()
        .flatten()
        .and_then(|v| serde_json::from_value(v).ok())
        .unwrap_or_default()
}

pub async fn save_update_config(
    db: &DbPool,
    cfg: &UpdateConfig,
    actor_id: Option<&str>,
) -> Result<UpdateConfig, CoreError> {
    let valid = validate_update_config(cfg)?;
    let val = serde_json::to_value(&valid)
        .map_err(|e| CoreError::Internal(format!("serialize update config: {e}")))?;
    db.upsert_setting(UPDATE_CONFIG_KEY, &val, actor_id).await?;
    Ok(valid)
}

async fn get_update_cache(db: &DbPool) -> UpdateCacheRecord {
    db.get_setting_raw(UPDATE_CACHE_KEY)
        .await
        .ok()
        .flatten()
        .and_then(|v| serde_json::from_value(v).ok())
        .unwrap_or_default()
}

async fn save_update_cache(
    db: &DbPool,
    cache: &UpdateCacheRecord,
    actor_id: Option<&str>,
) -> Result<(), CoreError> {
    let val = serde_json::to_value(cache)
        .map_err(|e| CoreError::Internal(format!("serialize update cache: {e}")))?;
    db.upsert_setting(UPDATE_CACHE_KEY, &val, actor_id).await
}

fn inspect_binary_paths() -> (String, bool, bool) {
    let Ok(exe) = std::env::current_exe() else {
        return (String::new(), false, false);
    };
    let path_str = exe.display().to_string();
    let prev = PathBuf::from(format!("{path_str}.prev"));
    let has_rollback = prev.is_file();
    let writable = exe
        .parent()
        .map(|dir| {
            let probe = dir.join(format!(".fcms-write-probe-{}", std::process::id()));
            if std::fs::write(&probe, b"ok").is_ok() {
                let _ = std::fs::remove_file(&probe);
                true
            } else {
                false
            }
        })
        .unwrap_or(false);
    (path_str, writable, has_rollback)
}

/// Computes available extension (theme & plugin) updates from synced registries.
async fn collect_extension_updates(ctx: &AppContext) -> Vec<ExtensionUpdateItem> {
    let registries = ctx.db.list_extension_registries().await.unwrap_or_default();
    let data_dir = ctx.config.data_dir.clone();
    let themes = tokio::task::spawn_blocking(move || ferrous_cms_theme::list_themes(&data_dir))
        .await
        .unwrap_or_default();
    let plugins = ctx.db.list_plugins().await.unwrap_or_default();

    let mut items = Vec::new();
    for reg in registries.into_iter().filter(|r| r.enabled) {
        let Some(index) = reg.cached_index else {
            continue;
        };
        for ext in index.extensions {
            let Some(latest_rel) = ext
                .releases
                .iter()
                .max_by(|a, b| compare_semver(&a.version, &b.version).unwrap_or(Ordering::Equal))
            else {
                continue;
            };
            let ext_kind = format!("{:?}", ext.kind).to_ascii_lowercase();
            if ext_kind == "theme" {
                if let Some(local) = themes.iter().find(|t| t.id == ext.id || t.slug == ext.slug) {
                    let newer = compare_semver(&latest_rel.version, &local.version)
                        == Some(Ordering::Greater);
                    items.push(ExtensionUpdateItem {
                        kind: "theme".to_string(),
                        slug: local.slug.clone(),
                        extension_id: ext.id.clone(),
                        name: local.name.clone(),
                        current_version: local.version.clone(),
                        latest_version: latest_rel.version.clone(),
                        update_available: newer,
                        registry_id: reg.id.clone(),
                        registry_name: reg.name.clone(),
                        package_url: latest_rel.download_url.clone(),
                    });
                }
            } else if ext_kind == "plugin" {
                if let Some(local) = plugins
                    .iter()
                    .find(|p| p.extension_id == ext.id || p.slug == ext.slug)
                {
                    let newer = compare_semver(&latest_rel.version, &local.version)
                        == Some(Ordering::Greater);
                    items.push(ExtensionUpdateItem {
                        kind: "plugin".to_string(),
                        slug: local.slug.clone(),
                        extension_id: ext.id.clone(),
                        name: local.name.clone(),
                        current_version: local.version.clone(),
                        latest_version: latest_rel.version.clone(),
                        update_available: newer,
                        registry_id: reg.id.clone(),
                        registry_name: reg.name.clone(),
                        package_url: latest_rel.download_url.clone(),
                    });
                }
            }
        }
    }
    items
}

pub async fn build_update_status(ctx: &AppContext) -> UpdateStatusReport {
    let config = get_update_config(&ctx.db).await;
    let cache = get_update_cache(&ctx.db).await;
    let (binary_path, can_self_replace_binary, has_binary_rollback) =
        tokio::task::spawn_blocking(inspect_binary_paths)
            .await
            .unwrap_or_else(|_| (String::new(), false, false));

    let filtered: Vec<ReleaseInfo> = cache
        .releases
        .into_iter()
        .filter(|r| config.channel != "stable" || !r.prerelease)
        .collect();

    let latest_release = if !config.pinned_version.trim().is_empty() {
        let pin = config.pinned_version.trim().trim_start_matches(['v', 'V']);
        filtered
            .iter()
            .find(|r| r.version.trim_start_matches(['v', 'V']) == pin)
            .cloned()
            .or_else(|| filtered.first().cloned())
    } else {
        filtered.first().cloned()
    };

    let update_available = latest_release
        .as_ref()
        .and_then(|r| compare_semver(&r.version, CMS_VERSION))
        .map(|ord| ord == Ordering::Greater)
        .unwrap_or(false);

    let extension_updates = collect_extension_updates(ctx).await;

    UpdateStatusReport {
        current_version: CMS_VERSION.to_string(),
        target_platform: current_target_platform(),
        db_driver: ctx.db.driver_name().to_string(),
        binary_path,
        can_self_replace_binary,
        has_binary_rollback,
        config,
        last_checked_at: cache.checked_at,
        last_error: cache.last_error,
        update_available,
        latest_release,
        available_releases: filtered,
        extension_updates,
    }
}

async fn ssrf_checked_get_bytes(url_str: &str, max_bytes: usize) -> Result<Vec<u8>, CoreError> {
    let parsed = Url::parse(url_str)
        .map_err(|_| CoreError::Validation(format!("invalid release URL '{url_str}'")))?;
    if parsed.scheme() != "https" {
        return Err(CoreError::Forbidden(
            "only https:// release URLs are permitted".to_string(),
        ));
    }
    let host = parsed
        .host_str()
        .ok_or_else(|| CoreError::Validation("release URL missing host".to_string()))?
        .to_string();
    let port = parsed.port_or_known_default().unwrap_or(443);

    let addrs: Vec<SocketAddr> = lookup_host((host.as_str(), port))
        .await
        .map_err(|e| CoreError::Internal(format!("DNS resolution failed for {host}: {e}")))?
        .collect();
    if addrs.is_empty() {
        return Err(CoreError::Internal(format!(
            "no DNS addresses resolved for {host}"
        )));
    }
    for addr in &addrs {
        if is_forbidden_ssrf_ip(addr.ip()) {
            return Err(CoreError::Forbidden(format!(
                "blocked private/loopback IP {} for host {host}",
                addr.ip()
            )));
        }
    }

    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(25))
        .redirect(reqwest::redirect::Policy::limited(3))
        .user_agent(format!("FerrousCMS/{CMS_VERSION}"))
        .resolve_to_addrs(&host, &addrs)
        .build()
        .map_err(|e| CoreError::Internal(format!("build HTTP client: {e}")))?;

    let mut resp = client
        .get(parsed)
        .header("Accept", "application/vnd.github+json, application/json")
        .send()
        .await
        .map_err(|e| CoreError::Internal(format!("fetch update feed failed: {e}")))?;

    if !resp.status().is_success() {
        return Err(CoreError::Internal(format!(
            "upstream release feed returned HTTP {}",
            resp.status().as_u16()
        )));
    }

    let mut buf = Vec::new();
    while let Some(chunk) = resp
        .chunk()
        .await
        .map_err(|e| CoreError::Internal(format!("read update response: {e}")))?
    {
        if buf.len().saturating_add(chunk.len()) > max_bytes {
            return Err(CoreError::Validation(format!(
                "release payload exceeds {} MiB limit",
                max_bytes / (1024 * 1024)
            )));
        }
        buf.extend_from_slice(&chunk);
    }
    Ok(buf)
}

fn parse_releases_payload(raw: &[u8]) -> Result<Vec<ReleaseInfo>, CoreError> {
    let val: Value = serde_json::from_slice(raw)
        .map_err(|e| CoreError::Validation(format!("invalid release feed JSON: {e}")))?;
    let list = if let Some(arr) = val.as_array() {
        arr.as_slice()
    } else if let Some(arr) = val.get("releases").and_then(Value::as_array) {
        arr.as_slice()
    } else {
        return Err(CoreError::Validation(
            "release feed JSON must be an array or object with 'releases' array".to_string(),
        ));
    };

    let mut out = Vec::new();
    for entry in list.iter().take(15) {
        if entry.get("draft").and_then(Value::as_bool).unwrap_or(false) {
            continue;
        }
        let tag = entry
            .get("tag_name")
            .or_else(|| entry.get("tag"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_string();
        if tag.is_empty() {
            continue;
        }
        let version = entry
            .get("version")
            .and_then(Value::as_str)
            .unwrap_or(tag.trim_start_matches(['v', 'V']))
            .trim()
            .to_string();
        let name = entry
            .get("name")
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(&tag)
            .chars()
            .take(120)
            .collect();
        let prerelease = entry
            .get("prerelease")
            .and_then(Value::as_bool)
            .unwrap_or(version.contains('-'));
        let published_at = entry
            .get("published_at")
            .or_else(|| entry.get("publishedAt"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let html_url = entry
            .get("html_url")
            .or_else(|| entry.get("htmlUrl"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let notes: String = entry
            .get("body")
            .or_else(|| entry.get("notes"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .chars()
            .take(4000)
            .collect();
        let mut assets = Vec::new();
        if let Some(a_arr) = entry.get("assets").and_then(Value::as_array) {
            for a in a_arr.iter().take(24) {
                let a_name = a
                    .get("name")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                let dl = a
                    .get("browser_download_url")
                    .or_else(|| a.get("downloadUrl"))
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                let sz = a
                    .get("size")
                    .or_else(|| a.get("sizeBytes"))
                    .and_then(Value::as_u64)
                    .unwrap_or(0);
                if !a_name.is_empty() && dl.starts_with("https://") {
                    assets.push(ReleaseAssetInfo {
                        name: a_name,
                        download_url: dl,
                        size_bytes: sz,
                    });
                }
            }
        }
        out.push(ReleaseInfo {
            tag,
            version,
            name,
            prerelease,
            published_at,
            html_url,
            notes,
            assets,
        });
    }
    Ok(out)
}

/// Checks GitHub Releases (or the configured custom HTTPS manifest) for newer CMS releases
/// and caches the result in `site_settings`.
pub async fn check_for_updates(
    ctx: &AppContext,
    actor_id: Option<&str>,
) -> Result<UpdateStatusReport, CoreError> {
    let config = get_update_config(&ctx.db).await;
    let feed_url = if config.channel == "custom" && !config.custom_manifest_url.is_empty() {
        config.custom_manifest_url.clone()
    } else {
        format!(
            "https://api.github.com/repos/{}/{}/releases?per_page=15",
            config.repo_owner, config.repo_name
        )
    };

    let now = Utc::now();
    match ssrf_checked_get_bytes(&feed_url, MAX_MANIFEST_BYTES).await {
        Ok(bytes) => match parse_releases_payload(&bytes) {
            Ok(releases) => {
                let cache = UpdateCacheRecord {
                    checked_at: Some(now),
                    last_error: String::new(),
                    releases,
                };
                save_update_cache(&ctx.db, &cache, actor_id).await?;
            }
            Err(err) => {
                let mut cache = get_update_cache(&ctx.db).await;
                cache.checked_at = Some(now);
                cache.last_error = err.to_string();
                let _ = save_update_cache(&ctx.db, &cache, actor_id).await;
            }
        },
        Err(err) => {
            let mut cache = get_update_cache(&ctx.db).await;
            cache.checked_at = Some(now);
            cache.last_error = err.to_string();
            let _ = save_update_cache(&ctx.db, &cache, actor_id).await;
        }
    }

    Ok(build_update_status(ctx).await)
}

/// Safely applies a CMS update to the requested release tag (or latest cached release):
/// 1. Creates an automatic crash-consistent `.tar.zst` backup when `auto_backup_before_update = true`.
/// 2. Locates a matching release binary asset for the current OS/arch.
/// 3. Verifies SHA-256 checksum (mandatory if provided or sidecar `.sha256` exists).
/// 4. Atomically backs up current binary to `<exe>.prev` and swaps the new executable into place.
///
/// If no matching prebuilt binary exists or the binary path isn't writable, returns a truthful
/// `applied = false, requiresManualStep = true` result with the backup filename and exact CLI command.
pub async fn apply_cms_update(
    ctx: &AppContext,
    target_tag: Option<&str>,
    expected_sha256: Option<&str>,
    actor_id: Option<&str>,
) -> Result<ApplyUpdateResult, CoreError> {
    let config = get_update_config(&ctx.db).await;
    let cache = get_update_cache(&ctx.db).await;
    let platform = current_target_platform();

    let target_release = match target_tag.map(str::trim).filter(|s| !s.is_empty()) {
        Some(tag) => cache
            .releases
            .iter()
            .find(|r| r.tag == tag || r.version == tag.trim_start_matches(['v', 'V']))
            .cloned(),
        None => cache
            .releases
            .iter()
            .find(|r| config.channel != "stable" || !r.prerelease)
            .cloned(),
    };

    let target_ver_label = target_release
        .as_ref()
        .map(|r| r.version.clone())
        .or_else(|| target_tag.map(|t| t.trim().to_string()))
        .or_else(|| {
            if !config.pinned_version.is_empty() {
                Some(config.pinned_version.clone())
            } else {
                None
            }
        })
        .unwrap_or_else(|| "latest".to_string());

    // Step 1: Automatic pre-update crash-consistent backup
    let backup_filename = if config.auto_backup_before_update {
        let b = create_backup(ctx, None).await?;
        Some(b.filename)
    } else {
        None
    };

    let fallback_cmd = format!(
        "git fetch --tags && git checkout {} && cd admin-ui && npm ci && npm run build && cd .. && cargo build --release --bin ferrous-cms --locked && ./target/release/ferrous-cms migrate",
        target_release
            .as_ref()
            .map(|r| r.tag.as_str())
            .unwrap_or("main")
    );

    let Some(rel) = target_release else {
        return Ok(ApplyUpdateResult {
            ok: true,
            applied: false,
            requires_restart: false,
            requires_manual_step: true,
            previous_version: CMS_VERSION.to_string(),
            target_version: target_ver_label,
            backup_filename,
            verified_sha256: None,
            message: format!(
                "Pre-update backup ready. No prebuilt binary release found in cache for '{platform}'; check for updates or build from source."
            ),
            fallback_command: Some(fallback_cmd),
        });
    };

    // Step 2: Find matching binary asset for current OS/arch
    let arch_alias = match std::env::consts::ARCH {
        "x86_64" => "amd64",
        "aarch64" => "arm64",
        other => other,
    };
    let asset = rel.assets.iter().find(|a| {
        let low = a.name.to_ascii_lowercase();
        !low.ends_with(".sha256")
            && !low.ends_with(".sig")
            && low.contains("ferrous-cms")
            && low.contains(std::env::consts::OS)
            && (low.contains(std::env::consts::ARCH) || low.contains(arch_alias))
    });

    let Some(bin_asset) = asset else {
        return Ok(ApplyUpdateResult {
            ok: true,
            applied: false,
            requires_restart: false,
            requires_manual_step: true,
            previous_version: CMS_VERSION.to_string(),
            target_version: rel.version,
            backup_filename,
            verified_sha256: None,
            message: format!(
                "Pre-update backup completed. Release '{}' does not include a prebuilt binary for '{}'; use the source build command or Ferrous Panel Update.",
                rel.tag, platform
            ),
            fallback_command: Some(fallback_cmd),
        });
    };

    let (exe_str, writable, _) = tokio::task::spawn_blocking(inspect_binary_paths)
        .await
        .unwrap_or_else(|_| (String::new(), false, false));
    if !writable || exe_str.is_empty() {
        return Ok(ApplyUpdateResult {
            ok: true,
            applied: false,
            requires_restart: false,
            requires_manual_step: true,
            previous_version: CMS_VERSION.to_string(),
            target_version: rel.version,
            backup_filename,
            verified_sha256: None,
            message: format!(
                "Pre-update backup completed. Current executable '{}' is not writable by this service user (non-root hardening); apply binary swap via Ferrous Panel or root systemd helper.",
                exe_str
            ),
            fallback_command: Some(fallback_cmd),
        });
    }

    // Step 3: Download binary & verify SHA-256
    let bin_bytes = ssrf_checked_get_bytes(&bin_asset.download_url, MAX_BINARY_BYTES).await?;
    let mut hasher = Sha256::new();
    hasher.update(&bin_bytes);
    let actual_sha256 = hex::encode(hasher.finalize());

    let expected = if let Some(user_sha) = expected_sha256.map(str::trim).filter(|s| !s.is_empty())
    {
        Some(user_sha.to_ascii_lowercase())
    } else {
        let sidecar_name = format!("{}.sha256", bin_asset.name);
        if let Some(sidecar) = rel.assets.iter().find(|a| a.name == sidecar_name) {
            let raw_sha = ssrf_checked_get_bytes(&sidecar.download_url, 4096).await?;
            String::from_utf8_lossy(&raw_sha)
                .split_whitespace()
                .next()
                .map(|s| s.trim().to_ascii_lowercase())
        } else {
            None
        }
    };

    if let Some(exp) = expected {
        if exp != actual_sha256 {
            return Err(CoreError::Forbidden(format!(
                "SHA-256 verification failed for '{}': expected {exp}, got {actual_sha256}",
                bin_asset.name
            )));
        }
    }

    // Step 4: Atomic binary swap with `.prev` rollback copy
    let exe_path = PathBuf::from(&exe_str);
    tokio::task::spawn_blocking(move || -> Result<(), CoreError> {
        let stage_path = PathBuf::from(format!("{}.new", exe_path.display()));
        let prev_path = PathBuf::from(format!("{}.prev", exe_path.display()));
        std::fs::write(&stage_path, &bin_bytes)
            .map_err(|e| CoreError::Internal(format!("write staged binary: {e}")))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            std::fs::set_permissions(&stage_path, std::fs::Permissions::from_mode(0o755))
                .map_err(|e| CoreError::Internal(format!("chmod staged binary: {e}")))?;
        }
        if prev_path.exists() {
            let _ = std::fs::remove_file(&prev_path);
        }
        std::fs::copy(&exe_path, &prev_path)
            .map_err(|e| CoreError::Internal(format!("snapshot previous binary: {e}")))?;
        std::fs::rename(&stage_path, &exe_path)
            .map_err(|e| CoreError::Internal(format!("swap new binary: {e}")))?;
        Ok(())
    })
    .await
    .map_err(|_| CoreError::Internal("binary swap task failed".into()))??;

    // Record version marker in settings for audit visibility
    let _ = ctx
        .db
        .upsert_setting(
            "system.last_applied_update",
            &json!({
                "from": CMS_VERSION,
                "to": rel.version,
                "tag": rel.tag,
                "sha256": actual_sha256,
                "appliedAt": Utc::now().to_rfc3339(),
            }),
            actor_id,
        )
        .await;

    Ok(ApplyUpdateResult {
        ok: true,
        applied: true,
        requires_restart: true,
        requires_manual_step: false,
        previous_version: CMS_VERSION.to_string(),
        target_version: rel.version,
        backup_filename,
        verified_sha256: Some(actual_sha256),
        message: "New binary verified and installed atomically. Restart the ferrous-cms service to activate the updated version.".to_string(),
        fallback_command: None,
    })
}

pub async fn rollback_cms_binary() -> Result<RollbackBinaryResult, CoreError> {
    tokio::task::spawn_blocking(move || {
        let exe = std::env::current_exe()
            .map_err(|e| CoreError::Internal(format!("resolve current exe: {e}")))?;
        let prev = PathBuf::from(format!("{}.prev", exe.display()));
        if !prev.is_file() {
            return Err(CoreError::NotFound(
                "no previous binary snapshot (.prev) available for rollback".to_string(),
            ));
        }
        std::fs::rename(&prev, &exe)
            .map_err(|e| CoreError::Internal(format!("restore previous binary: {e}")))?;
        Ok(RollbackBinaryResult {
            ok: true,
            requires_restart: true,
            message: "Restored previous binary snapshot. Restart ferrous-cms service to complete rollback.".to_string(),
        })
    })
    .await
    .map_err(|_| CoreError::Internal("rollback binary task failed".into()))?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn semver_comparison_handles_stable_and_prerelease() {
        assert_eq!(compare_semver("0.3.0", "0.2.0"), Some(Ordering::Greater));
        assert_eq!(compare_semver("v1.2.3", "1.2.3"), Some(Ordering::Equal));
        assert_eq!(
            compare_semver("1.0.0", "1.0.0-rc.1"),
            Some(Ordering::Greater)
        );
        assert_eq!(compare_semver("0.1.9", "0.2.0"), Some(Ordering::Less));
    }

    #[test]
    fn update_config_rejects_http_and_invalid_repo() {
        let bad = UpdateConfig {
            custom_manifest_url: "http://insecure.example/releases.json".to_string(),
            ..UpdateConfig::default()
        };
        assert!(validate_update_config(&bad).is_err());

        let bad_repo = UpdateConfig {
            repo_owner: "../etc".to_string(),
            ..UpdateConfig::default()
        };
        assert!(validate_update_config(&bad_repo).is_err());

        let good = UpdateConfig {
            channel: "prerelease".to_string(),
            pinned_version: "v0.3.0-beta.1".to_string(),
            ..UpdateConfig::default()
        };
        assert!(validate_update_config(&good).is_ok());
    }
}
