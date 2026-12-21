use ferrous_cms_extension_spec::crypto::{
    verify_package_integrity, IntegritySpec, SignatureBlock, SignatureStatus,
    SignatureVerificationReport, TrustedSigningKey,
};
use ferrous_cms_extension_spec::zip_guard::{
    extract_and_validate_spec_docs, extract_zip_safely, plugin_zip_limits,
};
use ferrous_cms_extension_spec::{
    evaluate_compatibility, resolve_id_and_slug, validate_dependencies_syntax,
    validate_optional_info_url, validate_semver, CompatibilityReport, CompatibilitySpec,
    DependencySpec, ExtensionKind, SpecError,
};
use ferrous_cms_plugin_sdk::{
    PluginHttpRequest, PluginHttpResponse, PluginInvokeRequest, PluginInvokeResponse,
    PluginKvWrite, PluginLimits, PluginManifest, PluginPermissions, PLUGIN_API_VERSION,
};
use rust_embed::Embed;
use serde::Serialize;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::Duration;
use thiserror::Error;
use wasmtime::{
    Caller, Config, Engine, Linker, Module, OptLevel, Store, StoreLimits, StoreLimitsBuilder,
};

/// Embedded official sample WASM plugins built from `plugins/samples/`.
#[derive(Embed)]
#[folder = "../../plugins/bundled"]
struct BundledPlugins;

const MAX_PLUGIN_RESPONSE_BYTES: usize = 512 * 1024;
const MAX_PLUGIN_KV_VALUE_BYTES: usize = 64 * 1024;
const MAX_PLUGIN_FS_BYTES: usize = 256 * 1024;
const EPOCH_TICK_MS: u64 = 25;

pub const ALLOWED_HOOKS: &[&str] = &[
    // Filters
    "filter:seo.meta",
    "filter:content.render",
    "filter:menu.items",
    "filter:theme.context",
    "filter:shop.cart_totals",
    "filter:entry.before_save",
    "filter:head.inject",
    // Actions
    "action:entry.created",
    "action:entry.updated",
    "action:entry.published",
    "action:entry.deleted",
    "action:contact.submitted",
    "action:order.created",
    "action:order.status_changed",
    "action:user.login",
    "action:media.uploaded",
    "action:theme.activated",
    "action:plugin.installed",
    // Payment gateways
    "payment:charge",
    "payment:verify",
    "payment:refund",
    // Shipping providers
    "shipping:quote",
    "shipping:create_shipment",
];

#[derive(Debug, Error)]
pub enum PluginHostError {
    #[error("invalid plugin manifest: {0}")]
    InvalidManifest(String),
    #[error("unsupported plugin api_version {found}; host supports {expected}")]
    UnsupportedApiVersion { found: u32, expected: u32 },
    #[error("invalid plugin package: {0}")]
    InvalidPackage(String),
    #[error("plugin permission denied: {0}")]
    PermissionDenied(String),
    #[error("plugin compilation error: {0}")]
    CompileFailed(String),
    #[error("plugin execution trapped or timed out: {0}")]
    ExecutionFailed(String),
    #[error("plugin host I/O error: {0}")]
    Io(String),
}

impl From<SpecError> for PluginHostError {
    fn from(value: SpecError) -> Self {
        match value {
            SpecError::InvalidManifest(m) | SpecError::Incompatible(m) => Self::InvalidManifest(m),
            SpecError::InvalidPackage(m) => Self::InvalidPackage(m),
            SpecError::Security(m) | SpecError::Integrity(m) | SpecError::Crypto(m) => {
                Self::PermissionDenied(m)
            }
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BundledPluginSummary {
    pub id: String,
    pub slug: String,
    pub manifest: PluginManifest,
    pub wasm_size_bytes: usize,
    pub wasm_sha256: String,
}

#[derive(Debug, Clone)]
pub struct ExtractedPluginPackage {
    pub manifest: PluginManifest,
    pub raw_manifest_toml: String,
    pub wasm_bytes: Vec<u8>,
    pub wasm_sha256: String,
    /// Full normalized file tree from the package (including README, LICENSE, locales, preview, admin_ui).
    pub files: BTreeMap<String, Vec<u8>>,
    pub readme_md: String,
    pub license_text: String,
    pub locales: BTreeMap<String, Value>,
    pub preview_files: BTreeMap<String, Vec<u8>>,
    pub admin_ui_files: BTreeMap<String, Vec<u8>>,
    pub compatibility: CompatibilityReport,
    pub signature: SignatureVerificationReport,
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    hex::encode(hasher.finalize())
}

fn is_valid_ident(raw: &str, max_len: usize) -> bool {
    !raw.is_empty()
        && raw.len() <= max_len
        && raw
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '-' | '_'))
}

fn is_safe_filename(raw: &str) -> bool {
    !raw.is_empty()
        && raw.len() <= 120
        && !raw.contains('/')
        && !raw.contains('\\')
        && !raw.contains("..")
        && raw
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
}

fn is_allowed_outbound_host(raw: &str) -> bool {
    let h = raw.trim().to_ascii_lowercase();
    if h.is_empty() || h.len() > 200 || h.contains("://") || h.contains('/') || h.contains(':') {
        return false;
    }
    if h == "localhost"
        || h.ends_with(".localhost")
        || h.ends_with(".local")
        || h.ends_with(".internal")
        || h.parse::<std::net::IpAddr>().is_ok()
    {
        return false;
    }
    h.contains('.')
        && h.chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '.' | '-'))
}

fn convert_compat(c: &ferrous_cms_plugin_sdk::PluginCompatibility) -> CompatibilitySpec {
    CompatibilitySpec {
        spec: c.spec,
        cms: c.cms.clone(),
        abi: c.abi.clone(),
    }
}

fn convert_deps(deps: &[ferrous_cms_plugin_sdk::PluginDependency]) -> Vec<DependencySpec> {
    deps.iter()
        .map(|d| DependencySpec {
            id: d.id.clone(),
            version: d.version.clone(),
            optional: d.optional,
        })
        .collect()
}

fn convert_integrity(i: &ferrous_cms_plugin_sdk::PluginIntegrity) -> IntegritySpec {
    IntegritySpec {
        algorithm: i.algorithm.clone(),
        checksums_file: i.checksums_file.clone(),
        files: i.files.clone(),
    }
}

fn convert_sig(s: &ferrous_cms_plugin_sdk::PluginSignature) -> SignatureBlock {
    SignatureBlock {
        algorithm: s.algorithm.clone(),
        key_id: s.key_id.clone(),
        public_key: s.public_key.clone(),
        signed_at: s.signed_at.clone(),
        sig: s.sig.clone(),
    }
}

/// Parses and strictly validates a `plugin.toml` manifest (Spec v1 + backward-compatible ABI v1).
pub fn parse_and_validate_manifest(raw_toml: &str) -> Result<PluginManifest, PluginHostError> {
    let mut manifest: PluginManifest =
        toml::from_str(raw_toml).map_err(|e| PluginHostError::InvalidManifest(e.to_string()))?;

    if manifest.api_version != PLUGIN_API_VERSION {
        return Err(PluginHostError::UnsupportedApiVersion {
            found: manifest.api_version,
            expected: PLUGIN_API_VERSION,
        });
    }

    let (canonical_id, slug) = resolve_id_and_slug(&manifest.id, &manifest.slug, "ferrous")?;
    manifest.id = canonical_id;
    manifest.slug = slug;

    if manifest.name.trim().is_empty() || manifest.name.len() > 120 {
        return Err(PluginHostError::InvalidManifest(
            "name must be 1..=120 chars".to_string(),
        ));
    }
    validate_semver(&manifest.version)?;
    validate_optional_info_url(&manifest.homepage, "homepage")?;
    validate_optional_info_url(&manifest.repository, "repository")?;
    validate_dependencies_syntax(&convert_deps(&manifest.dependencies))?;

    if !is_safe_filename(&manifest.wasm_file) || !manifest.wasm_file.ends_with(".wasm") {
        return Err(PluginHostError::InvalidManifest(
            "wasm_file must be a plain filename ending in .wasm".to_string(),
        ));
    }
    if manifest.limits.max_memory_mb == 0 || manifest.limits.max_memory_mb > 64 {
        return Err(PluginHostError::InvalidManifest(
            "max_memory_mb must be between 1 and 64".to_string(),
        ));
    }
    if manifest.limits.max_execution_ms < 10 || manifest.limits.max_execution_ms > 2_000 {
        return Err(PluginHostError::InvalidManifest(
            "max_execution_ms must be between 10 and 2000".to_string(),
        ));
    }
    if manifest.limits.max_fuel < 10_000 || manifest.limits.max_fuel > 50_000_000 {
        return Err(PluginHostError::InvalidManifest(
            "max_fuel must be between 10,000 and 50,000,000".to_string(),
        ));
    }

    let route_prefix = format!("/ext/{}/", manifest.slug);
    if manifest.permissions.routes.len() > 16 {
        return Err(PluginHostError::InvalidManifest(
            "a plugin may declare at most 16 routes".to_string(),
        ));
    }
    for r in &manifest.permissions.routes {
        if !r.starts_with(&route_prefix) || r.contains("..") || r.contains('\\') || r.len() > 160 {
            return Err(PluginHostError::InvalidManifest(format!(
                "route '{r}' must start with '{route_prefix}' and contain no traversal segments"
            )));
        }
    }

    let api_prefix = format!("/api/v1/ext/{}/", manifest.slug);
    if manifest.permissions.api_routes.len() > 16 {
        return Err(PluginHostError::InvalidManifest(
            "a plugin may declare at most 16 api_routes".to_string(),
        ));
    }
    for ar in &manifest.permissions.api_routes {
        if !ar.path.starts_with(&api_prefix)
            || ar.path.contains("..")
            || ar.path.contains('\\')
            || ar.path.len() > 160
        {
            return Err(PluginHostError::InvalidManifest(format!(
                "api_route '{}' must start with '{api_prefix}'",
                ar.path
            )));
        }
        if ar.methods.is_empty() || ar.methods.len() > 4 {
            return Err(PluginHostError::InvalidManifest(format!(
                "api_route '{}' must declare 1..=4 HTTP methods",
                ar.path
            )));
        }
        for m in &ar.methods {
            if !matches!(m.as_str(), "GET" | "POST" | "PUT" | "DELETE") {
                return Err(PluginHostError::InvalidManifest(format!(
                    "unsupported HTTP method '{m}' in api_route '{}'",
                    ar.path
                )));
            }
        }
        let auth_ok = ar.auth == "public"
            || ar.auth == "authenticated"
            || ar
                .auth
                .strip_prefix("permission:")
                .map(|p| {
                    !p.is_empty()
                        && p.len() <= 64
                        && p.chars().all(|c| {
                            c.is_ascii_lowercase()
                                || c.is_ascii_digit()
                                || matches!(c, '.' | '_' | '-')
                        })
                })
                .unwrap_or(false);
        if !auth_ok {
            return Err(PluginHostError::InvalidManifest(format!(
                "invalid api_route auth '{}' (expected public | authenticated | permission:<perm>)",
                ar.auth
            )));
        }
    }

    for h in &manifest.permissions.hooks {
        if !ALLOWED_HOOKS.contains(&h.as_str()) {
            return Err(PluginHostError::InvalidManifest(format!(
                "unknown hook '{h}'; allowed: {}",
                ALLOWED_HOOKS.join(", ")
            )));
        }
    }
    for blk in &manifest.permissions.blocks {
        if !is_valid_ident(blk, 48) {
            return Err(PluginHostError::InvalidManifest(format!(
                "invalid block identifier '{blk}'"
            )));
        }
    }
    if manifest.permissions.block_defs.len() > 16 {
        return Err(PluginHostError::InvalidManifest(
            "a plugin may declare at most 16 block_defs".to_string(),
        ));
    }
    for bd in &manifest.permissions.block_defs {
        if !is_valid_ident(&bd.key, 48) {
            return Err(PluginHostError::InvalidManifest(format!(
                "invalid block_def key '{}'",
                bd.key
            )));
        }
        for prop in &bd.props_schema {
            if !is_valid_ident(&prop.key, 64) {
                return Err(PluginHostError::InvalidManifest(format!(
                    "invalid block_def prop key '{}'",
                    prop.key
                )));
            }
        }
        if !manifest.permissions.blocks.contains(&bd.key) {
            manifest.permissions.blocks.push(bd.key.clone());
        }
    }

    for ct in &manifest.permissions.content_types {
        if !is_valid_ident(&ct.slug, 48) {
            return Err(PluginHostError::InvalidManifest(format!(
                "invalid content type slug '{}'",
                ct.slug
            )));
        }
    }

    if manifest.permissions.field_types.len() > 8 {
        return Err(PluginHostError::InvalidManifest(
            "a plugin may declare at most 8 field_types".to_string(),
        ));
    }
    for ft in &manifest.permissions.field_types {
        if !is_valid_ident(&ft.key, 48) {
            return Err(PluginHostError::InvalidManifest(format!(
                "invalid field_type key '{}'",
                ft.key
            )));
        }
        if !matches!(ft.storage_type.as_str(), "string" | "number" | "json") {
            return Err(PluginHostError::InvalidManifest(format!(
                "invalid storage_type '{}' for field_type '{}'",
                ft.storage_type, ft.key
            )));
        }
    }

    if manifest.permissions.admin_pages.len() > 8 {
        return Err(PluginHostError::InvalidManifest(
            "a plugin may declare at most 8 admin_pages".to_string(),
        ));
    }
    for page in &manifest.permissions.admin_pages {
        if !is_valid_ident(&page.slug, 48) {
            return Err(PluginHostError::InvalidManifest(format!(
                "invalid admin_page slug '{}'",
                page.slug
            )));
        }
        if !matches!(page.ui_mode.as_str(), "schema" | "sandbox_iframe") {
            return Err(PluginHostError::InvalidManifest(format!(
                "invalid admin_page ui_mode '{}'; expected 'schema' or 'sandbox_iframe'",
                page.ui_mode
            )));
        }
        if page.ui_mode == "sandbox_iframe" && !manifest.permissions.admin_iframe {
            return Err(PluginHostError::InvalidManifest(format!(
                "admin_page '{}' uses ui_mode='sandbox_iframe' but permissions.admin_iframe is false",
                page.slug
            )));
        }
    }

    if manifest.permissions.dashboard_widgets.len() > 4 {
        return Err(PluginHostError::InvalidManifest(
            "a plugin may declare at most 4 dashboard_widgets".to_string(),
        ));
    }
    for w in &manifest.permissions.dashboard_widgets {
        if !is_valid_ident(&w.key, 48) {
            return Err(PluginHostError::InvalidManifest(format!(
                "invalid dashboard_widget key '{}'",
                w.key
            )));
        }
        if !matches!(w.size.as_str(), "sm" | "md" | "lg") {
            return Err(PluginHostError::InvalidManifest(format!(
                "invalid dashboard_widget size '{}'",
                w.size
            )));
        }
    }

    if manifest.permissions.cron_jobs.len() > 4 {
        return Err(PluginHostError::InvalidManifest(
            "a plugin may declare at most 4 cron_jobs".to_string(),
        ));
    }
    for cj in &manifest.permissions.cron_jobs {
        if !is_valid_ident(&cj.name, 48) {
            return Err(PluginHostError::InvalidManifest(format!(
                "invalid cron_job name '{}'",
                cj.name
            )));
        }
        if !(60..=86_400).contains(&cj.interval_seconds) {
            return Err(PluginHostError::InvalidManifest(format!(
                "cron_job '{}' interval_seconds must be between 60 and 86400",
                cj.name
            )));
        }
    }

    for host in &manifest.permissions.http_outbound {
        if !is_allowed_outbound_host(host) {
            return Err(PluginHostError::InvalidManifest(format!(
                "disallowed outbound HTTP host '{host}'"
            )));
        }
    }
    for field in &manifest.settings_schema {
        if !is_valid_ident(&field.key, 64) {
            return Err(PluginHostError::InvalidManifest(format!(
                "invalid settings_schema key '{}'",
                field.key
            )));
        }
    }

    Ok(manifest)
}

/// Lists all official sample WASM plugins bundled inside the binary via `rust-embed`.
pub fn list_bundled_plugins() -> Vec<BundledPluginSummary> {
    let mut slugs: Vec<String> = BundledPlugins::iter()
        .filter_map(|p| p.split('/').next().map(String::from))
        .collect();
    slugs.sort();
    slugs.dedup();

    let mut out = Vec::new();
    for slug in slugs {
        let toml_key = format!("{slug}/plugin.toml");
        let Some(toml_file) = BundledPlugins::get(&toml_key) else {
            continue;
        };
        let Ok(raw_toml) = std::str::from_utf8(toml_file.data.as_ref()) else {
            continue;
        };
        let Ok(manifest) = parse_and_validate_manifest(raw_toml) else {
            continue;
        };
        let wasm_key = format!("{slug}/{}", manifest.wasm_file);
        let Some(wasm_file) = BundledPlugins::get(&wasm_key) else {
            continue;
        };
        let wasm_bytes = wasm_file.data.as_ref();
        out.push(BundledPluginSummary {
            id: manifest.id.clone(),
            slug,
            manifest,
            wasm_size_bytes: wasm_bytes.len(),
            wasm_sha256: sha256_hex(wasm_bytes),
        });
    }
    out
}

/// Loads a bundled sample plugin's `plugin.toml` and `.wasm` bytes by slug.
pub fn load_bundled_plugin_package(slug: &str) -> Result<ExtractedPluginPackage, PluginHostError> {
    if !is_valid_ident(slug, 64) {
        return Err(PluginHostError::InvalidPackage(
            "invalid plugin slug".to_string(),
        ));
    }
    let toml_key = format!("{slug}/plugin.toml");
    let toml_file = BundledPlugins::get(&toml_key).ok_or_else(|| {
        PluginHostError::InvalidPackage(format!("bundled plugin '{slug}' not found"))
    })?;
    let raw_toml = std::str::from_utf8(toml_file.data.as_ref())
        .map_err(|_| {
            PluginHostError::InvalidManifest("plugin.toml is not valid UTF-8".to_string())
        })?
        .to_string();
    let manifest = parse_and_validate_manifest(&raw_toml)?;
    let wasm_key = format!("{slug}/{}", manifest.wasm_file);
    let wasm_file = BundledPlugins::get(&wasm_key).ok_or_else(|| {
        PluginHostError::InvalidPackage(format!(
            "bundled wasm file '{}' missing",
            manifest.wasm_file
        ))
    })?;
    let wasm_bytes = wasm_file.data.as_ref().to_vec();
    validate_wasm_magic(&wasm_bytes)?;
    let wasm_sha256 = sha256_hex(&wasm_bytes);

    let mut files = BTreeMap::new();
    files.insert("plugin.toml".to_string(), raw_toml.as_bytes().to_vec());
    files.insert(manifest.wasm_file.clone(), wasm_bytes.clone());

    let compatibility = evaluate_compatibility(
        ExtensionKind::Plugin,
        manifest.spec_version,
        &convert_compat(&manifest.compatibility),
        Some(manifest.api_version),
        env!("CARGO_PKG_VERSION"),
    );
    let signature = SignatureVerificationReport {
        status: SignatureStatus::VerifiedTrusted,
        key_id: "bundled:ferrous-cms".to_string(),
        public_key: String::new(),
        trusted_label: "FerrousCMS Bundled Official Sample".to_string(),
        signed_at: String::new(),
        checksums_sha256: wasm_sha256.clone(),
        file_count_verified: files.len(),
        message: "Official sample plugin embedded in the FerrousCMS binary.".to_string(),
    };

    Ok(ExtractedPluginPackage {
        manifest,
        raw_manifest_toml: raw_toml,
        wasm_bytes,
        wasm_sha256,
        files,
        readme_md: String::new(),
        license_text: "MIT OR Apache-2.0".to_string(),
        locales: BTreeMap::new(),
        preview_files: BTreeMap::new(),
        admin_ui_files: BTreeMap::new(),
        compatibility,
        signature,
    })
}

fn validate_wasm_magic(bytes: &[u8]) -> Result<(), PluginHostError> {
    if bytes.len() < 8 || bytes.get(..4) != Some(b"\0asm") {
        return Err(PluginHostError::InvalidPackage(
            "binary does not start with valid WebAssembly magic header (\\0asm)".to_string(),
        ));
    }
    Ok(())
}

/// Inspects and validates a plugin `.zip` archive (Extension Spec v1 + ABI v1):
/// blocks zip-slip, symlinks, zip-bombs (stream + compression ratio), invalid WASM bytecode,
/// tampered checksums or invalid Ed25519 signatures, and extracts README/LICENSE/locales/preview/admin_ui.
pub fn inspect_plugin_zip(
    runtime: &PluginRuntime,
    zip_bytes: &[u8],
    current_cms_version: &str,
    trusted_keys: &[TrustedSigningKey],
) -> Result<ExtractedPluginPackage, PluginHostError> {
    let extracted = extract_zip_safely(zip_bytes, "plugin.toml", &plugin_zip_limits())?;
    let files = extracted.files;

    let raw_toml_bytes = files
        .get("plugin.toml")
        .ok_or_else(|| PluginHostError::InvalidPackage("plugin.toml missing in zip".to_string()))?;
    let raw_manifest_toml = std::str::from_utf8(raw_toml_bytes)
        .map_err(|_| PluginHostError::InvalidManifest("plugin.toml is not UTF-8".to_string()))?
        .to_string();
    let manifest = parse_and_validate_manifest(&raw_manifest_toml)?;

    let wasm_bytes = files
        .get(&manifest.wasm_file)
        .ok_or_else(|| {
            PluginHostError::InvalidPackage(format!(
                "declared wasm_file '{}' missing in zip",
                manifest.wasm_file
            ))
        })?
        .clone();

    validate_wasm_magic(&wasm_bytes)?;
    runtime.validate_wasm(&wasm_bytes)?;
    let wasm_sha256 = sha256_hex(&wasm_bytes);

    let docs = extract_and_validate_spec_docs(&files, &manifest.preview_images)?;

    let mut admin_ui_files = BTreeMap::new();
    for (rel, bytes) in &files {
        if let Some(sub) = rel.strip_prefix("admin_ui/") {
            if !sub.is_empty() {
                admin_ui_files.insert(sub.to_string(), bytes.clone());
            }
        }
    }
    for page in &manifest.permissions.admin_pages {
        if page.ui_mode == "sandbox_iframe" {
            let entry = if page.iframe_entry.trim().is_empty() {
                "index.html"
            } else {
                page.iframe_entry.trim().trim_start_matches("admin_ui/")
            };
            if !admin_ui_files.contains_key(entry) {
                return Err(PluginHostError::InvalidPackage(format!(
                    "sandbox_iframe admin_page '{}' requires 'admin_ui/{entry}' inside ZIP",
                    page.slug
                )));
            }
        }
    }

    let inline_integ = manifest.integrity.as_ref().map(convert_integrity);
    let inline_sig = manifest.signature.as_ref().map(convert_sig);
    let signature = verify_package_integrity(
        ExtensionKind::Plugin,
        &manifest.id,
        &manifest.version,
        &files,
        inline_integ.as_ref(),
        inline_sig.as_ref(),
        trusted_keys,
    );
    if signature.status == SignatureStatus::Invalid {
        return Err(PluginHostError::PermissionDenied(format!(
            "plugin integrity/signature verification failed: {}",
            signature.message
        )));
    }

    let compatibility = evaluate_compatibility(
        ExtensionKind::Plugin,
        manifest.spec_version,
        &convert_compat(&manifest.compatibility),
        Some(manifest.api_version),
        current_cms_version,
    );

    Ok(ExtractedPluginPackage {
        manifest,
        raw_manifest_toml,
        wasm_bytes,
        wasm_sha256,
        files,
        readme_md: docs.readme_md,
        license_text: docs.license_text,
        locales: docs.locales,
        preview_files: docs.preview_files,
        admin_ui_files,
        compatibility,
        signature,
    })
}

/// Backward-compatible wrapper around [`inspect_plugin_zip`].
pub fn extract_and_validate_plugin_zip(
    runtime: &PluginRuntime,
    zip_bytes: &[u8],
) -> Result<ExtractedPluginPackage, PluginHostError> {
    inspect_plugin_zip(runtime, zip_bytes, env!("CARGO_PKG_VERSION"), &[])
}

/// Outbound HTTP executor injected by the CMS host (SSRF-guarded, DNS-pinned, HTTPS-only).
pub trait PluginHttpExecutor: Send + Sync {
    fn execute(
        &self,
        req: &PluginHttpRequest,
        allowlist: &[String],
    ) -> Result<PluginHttpResponse, String>;
}

pub const MAX_PLUGIN_HTTP_CALLS_PER_INVOKE: usize = 3;
pub const MAX_PLUGIN_HTTP_REQ_BODY_BYTES: usize = 64 * 1024;
pub const MAX_PLUGIN_HTTP_RESP_BODY_BYTES: usize = 256 * 1024;
pub const PLUGIN_HTTP_TIMEOUT_SECS: u64 = 5;

/// Strictly validates a guest plugin outbound HTTP request BEFORE any network or DNS operation:
/// - HTTPS only (`https://`)
/// - No embedded URL credentials
/// - Exact case-insensitive host match against the approved `http_outbound` allowlist (NO wildcards)
/// - Blocks localhost, `.local`, `.internal`, and raw IP literals
/// - Enforces allowed methods (`GET|POST|PUT|PATCH|DELETE|HEAD`), body <= 64 KiB, headers <= 16,
///   and strips/rejects hop-by-hop or host-spoofing headers.
pub fn validate_plugin_http_request(
    req: &PluginHttpRequest,
    allowlist: &[String],
) -> Result<url::Url, String> {
    if allowlist.is_empty() {
        return Err("plugin has no approved http_outbound hosts".to_string());
    }
    let method = req.method.trim().to_ascii_uppercase();
    if !matches!(
        method.as_str(),
        "GET" | "POST" | "PUT" | "PATCH" | "DELETE" | "HEAD"
    ) {
        return Err(format!("unsupported outbound HTTP method '{method}'"));
    }
    if req.body.len() > MAX_PLUGIN_HTTP_REQ_BODY_BYTES {
        return Err("outbound HTTP request body exceeds 64 KiB limit".to_string());
    }
    if req.headers.len() > 16 {
        return Err("outbound HTTP request may include at most 16 headers".to_string());
    }
    for (k, v) in &req.headers {
        let low = k.trim().to_ascii_lowercase();
        if low.is_empty()
            || low.len() > 64
            || v.len() > 2048
            || matches!(
                low.as_str(),
                "host"
                    | "content-length"
                    | "transfer-encoding"
                    | "connection"
                    | "proxy-authorization"
            )
            || k.chars().any(char::is_control)
            || v.chars().any(char::is_control)
        {
            return Err(format!("forbidden or invalid outbound HTTP header '{k}'"));
        }
    }
    let parsed =
        url::Url::parse(req.url.trim()).map_err(|_| "invalid outbound HTTP URL".to_string())?;
    if parsed.scheme() != "https" {
        return Err("plugin http_outbound strictly requires https://".to_string());
    }
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return Err("outbound HTTP URL must not embed credentials".to_string());
    }
    let host = parsed
        .host_str()
        .ok_or_else(|| "outbound HTTP URL missing host".to_string())?
        .trim()
        .to_ascii_lowercase();
    if !is_allowed_outbound_host(&host) {
        return Err(format!("disallowed outbound host '{host}' (SSRF guard)"));
    }
    let exact_match = allowlist
        .iter()
        .any(|h| h.trim().eq_ignore_ascii_case(&host));
    if !exact_match {
        return Err(format!(
            "outbound host '{host}' is not in approved http_outbound allowlist"
        ));
    }
    Ok(parsed)
}

/// Execution result returned by the Wasmtime sandbox (including staged KV writes).
#[derive(Debug, Clone)]
pub struct PluginExecutionOutput {
    pub response: PluginInvokeResponse,
    pub kv_writes: Vec<PluginKvWrite>,
    pub fuel_consumed: u64,
}

struct SandboxState {
    slug: String,
    limits: StoreLimits,
    approved: PluginPermissions,
    kv_snapshot: BTreeMap<String, Value>,
    staged_kv_writes: Vec<PluginKvWrite>,
    fs_root: Option<PathBuf>,
    http_executor: Option<Arc<dyn PluginHttpExecutor>>,
    http_count: usize,
    log_count: usize,
}

const MAX_CACHED_MODULES: usize = 64;
const MAX_PLUGIN_LOG_CALLS: usize = 32;
const MAX_PLUGIN_KV_WRITES_PER_INVOKE: usize = 64;
const MAX_PLUGIN_FS_FILES: usize = 64;
const MAX_PLUGIN_FS_TOTAL_BYTES: u64 = 16 * 1024 * 1024; // 16 MiB per-plugin quota

/// Shared Wasmtime engine with a lightweight 25ms epoch ticker for deterministic wall-clock interruption
/// and a bounded SHA-256 cache of compiled `wasmtime::Module` instances.
pub struct PluginRuntime {
    engine: Engine,
    stop_flag: Arc<AtomicBool>,
    module_cache: std::sync::Mutex<BTreeMap<String, Module>>,
}

impl fmt::Debug for PluginRuntime {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PluginRuntime")
            .field("epoch_tick_ms", &EPOCH_TICK_MS)
            .finish()
    }
}

impl Drop for PluginRuntime {
    fn drop(&mut self) {
        self.stop_flag.store(true, Ordering::Relaxed);
    }
}

impl PluginRuntime {
    pub fn new() -> Result<Self, PluginHostError> {
        let mut config = Config::new();
        config.consume_fuel(true);
        config.epoch_interruption(true);
        config.cranelift_opt_level(OptLevel::Speed);

        let engine =
            Engine::new(&config).map_err(|e| PluginHostError::CompileFailed(e.to_string()))?;

        let stop_flag = Arc::new(AtomicBool::new(false));
        let stop_clone = Arc::clone(&stop_flag);
        let weak_engine = engine.weak();

        let _ = thread::Builder::new()
            .name("fcms-wasm-epoch".to_string())
            .spawn(move || {
                while !stop_clone.load(Ordering::Relaxed) {
                    thread::sleep(Duration::from_millis(EPOCH_TICK_MS));
                    if let Some(eng) = weak_engine.upgrade() {
                        eng.increment_epoch();
                    } else {
                        break;
                    }
                }
            });

        Ok(Self {
            engine,
            stop_flag,
            module_cache: std::sync::Mutex::new(BTreeMap::new()),
        })
    }

    fn get_or_compile_module(&self, wasm_bytes: &[u8]) -> Result<Module, PluginHostError> {
        let key = sha256_hex(wasm_bytes);
        if let Ok(guard) = self.module_cache.lock() {
            if let Some(m) = guard.get(&key) {
                return Ok(m.clone());
            }
        }
        let compiled = Module::new(&self.engine, wasm_bytes)
            .map_err(|e| PluginHostError::CompileFailed(e.to_string()))?;
        if let Ok(mut guard) = self.module_cache.lock() {
            if guard.len() >= MAX_CACHED_MODULES {
                if let Some(first_key) = guard.keys().next().cloned() {
                    guard.remove(&first_key);
                }
            }
            guard.insert(key, compiled.clone());
        }
        Ok(compiled)
    }

    /// Validates raw WebAssembly bytecode (`.wasm`) without executing it.
    pub fn validate_wasm(&self, wasm_bytes: &[u8]) -> Result<(), PluginHostError> {
        Module::validate(&self.engine, wasm_bytes)
            .map_err(|e| PluginHostError::CompileFailed(format!("invalid wasm module: {e}")))
    }

    /// Compiles (or fetches cached) and executes a WASM plugin inside an isolated fresh Wasmtime `Store` enforcing:
    /// - Linear memory cap (`limits.max_memory_mb`)
    /// - Deterministic CPU fuel cap (`limits.max_fuel`)
    /// - Wall-clock epoch deadline (`limits.max_execution_ms`)
    /// - Explicit capability checks for every host import (`kv_storage`, `fs_data`, `http_outbound`)
    ///
    /// NOTE: Always call this from `tokio::task::spawn_blocking` when inside an async handler!
    #[allow(clippy::too_many_arguments)]
    pub fn execute_blocking(
        &self,
        slug: &str,
        wasm_bytes: &[u8],
        limits: &PluginLimits,
        approved: &PluginPermissions,
        kv_snapshot: BTreeMap<String, Value>,
        fs_root: Option<PathBuf>,
        request: &PluginInvokeRequest,
    ) -> Result<PluginExecutionOutput, PluginHostError> {
        self.execute_blocking_with_http(
            slug,
            wasm_bytes,
            limits,
            approved,
            kv_snapshot,
            fs_root,
            None,
            request,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn execute_blocking_with_http(
        &self,
        slug: &str,
        wasm_bytes: &[u8],
        limits: &PluginLimits,
        approved: &PluginPermissions,
        kv_snapshot: BTreeMap<String, Value>,
        fs_root: Option<PathBuf>,
        http_executor: Option<Arc<dyn PluginHttpExecutor>>,
        request: &PluginInvokeRequest,
    ) -> Result<PluginExecutionOutput, PluginHostError> {
        let module = self.get_or_compile_module(wasm_bytes)?;

        let max_mem_bytes = usize::try_from(limits.max_memory_mb)
            .unwrap_or(16)
            .clamp(1, 64)
            .saturating_mul(1024 * 1024);

        let store_limits = StoreLimitsBuilder::new()
            .memory_size(max_mem_bytes)
            .instances(1)
            .tables(4)
            .memories(1)
            .build();

        let state = SandboxState {
            slug: slug.to_string(),
            limits: store_limits,
            approved: approved.clone(),
            kv_snapshot,
            staged_kv_writes: Vec::new(),
            fs_root,
            http_executor,
            http_count: 0,
            log_count: 0,
        };

        let mut store = Store::new(&self.engine, state);
        store.limiter(|s| &mut s.limits);

        let fuel_budget = limits.max_fuel.clamp(10_000, 50_000_000);
        store
            .set_fuel(fuel_budget)
            .map_err(|e| PluginHostError::ExecutionFailed(e.to_string()))?;

        // When outbound HTTP is explicitly approved, allow up to 6s wall-clock to accommodate
        // bounded HTTPS requests (each capped at 5s), otherwise clamp tightly at 2s.
        let max_wall_ms = if approved.http_outbound.is_empty() {
            2_000
        } else {
            6_000
        };
        let deadline_ticks = limits
            .max_execution_ms
            .clamp(10, max_wall_ms)
            .div_ceil(EPOCH_TICK_MS)
            .max(1);
        store.set_epoch_deadline(deadline_ticks);

        let mut linker: Linker<SandboxState> = Linker::new(&self.engine);
        register_host_imports(&mut linker)?;

        let instance = linker
            .instantiate(&mut store, &module)
            .map_err(|e| PluginHostError::ExecutionFailed(format!("instantiate failed: {e}")))?;

        let memory = instance.get_memory(&mut store, "memory").ok_or_else(|| {
            PluginHostError::ExecutionFailed("plugin missing exported memory".to_string())
        })?;

        let alloc_fn = instance
            .get_typed_func::<i32, i32>(&mut store, "fcms_alloc")
            .map_err(|e| {
                PluginHostError::ExecutionFailed(format!("plugin missing fcms_alloc export: {e}"))
            })?;

        let invoke_fn = instance
            .get_typed_func::<(i32, i32), i64>(&mut store, "fcms_invoke")
            .map_err(|e| {
                PluginHostError::ExecutionFailed(format!("plugin missing fcms_invoke export: {e}"))
            })?;

        let req_bytes = serde_json::to_vec(request)
            .map_err(|e| PluginHostError::ExecutionFailed(e.to_string()))?;
        let req_len = i32::try_from(req_bytes.len()).map_err(|_| {
            PluginHostError::ExecutionFailed("request payload too large".to_string())
        })?;

        let req_ptr = alloc_fn
            .call(&mut store, req_len)
            .map_err(|e| PluginHostError::ExecutionFailed(format!("fcms_alloc trapped: {e}")))?;
        if req_ptr <= 0 && req_len > 0 {
            return Err(PluginHostError::ExecutionFailed(
                "fcms_alloc returned null pointer".to_string(),
            ));
        }

        let ptr_usize = usize::try_from(req_ptr)
            .map_err(|_| PluginHostError::ExecutionFailed("negative alloc pointer".to_string()))?;
        memory
            .write(&mut store, ptr_usize, &req_bytes)
            .map_err(|e| PluginHostError::ExecutionFailed(format!("memory write failed: {e}")))?;

        let packed = invoke_fn
            .call(&mut store, (req_ptr, req_len))
            .map_err(|e| PluginHostError::ExecutionFailed(format!("fcms_invoke trapped: {e}")))?;

        let packed_u64 = u64::from_ne_bytes(packed.to_ne_bytes());
        let res_ptr = usize::try_from(packed_u64 >> 32).unwrap_or(0);
        let res_len = usize::try_from(packed_u64 & 0xFFFF_FFFF).unwrap_or(0);

        if res_len == 0 || res_len > MAX_PLUGIN_RESPONSE_BYTES {
            return Err(PluginHostError::ExecutionFailed(format!(
                "invalid plugin response length: {res_len} bytes"
            )));
        }

        let mut res_buf = vec![0u8; res_len];
        memory
            .read(&store, res_ptr, &mut res_buf)
            .map_err(|e| PluginHostError::ExecutionFailed(format!("memory read failed: {e}")))?;

        let mut response: PluginInvokeResponse = serde_json::from_slice(&res_buf).map_err(|e| {
            PluginHostError::ExecutionFailed(format!("invalid JSON returned by plugin: {e}"))
        })?;

        // Enforce kv_storage capability & write count cap on declarative kv_writes
        let mut all_kv_writes = std::mem::take(&mut store.data_mut().staged_kv_writes);
        if !response.kv_writes.is_empty() {
            if !approved.kv_storage {
                return Err(PluginHostError::PermissionDenied(
                    "plugin attempted kv_writes without approved kv_storage permission".to_string(),
                ));
            }
            for w in response.kv_writes.drain(..) {
                if all_kv_writes.len() >= MAX_PLUGIN_KV_WRITES_PER_INVOKE {
                    return Err(PluginHostError::ExecutionFailed(
                        "plugin exceeded maximum kv_writes per invocation".to_string(),
                    ));
                }
                let encoded_len = serde_json::to_vec(&w.value).map(|v| v.len()).unwrap_or(0);
                if w.key.is_empty() || w.key.len() > 128 || encoded_len > MAX_PLUGIN_KV_VALUE_BYTES
                {
                    return Err(PluginHostError::ExecutionFailed(
                        "plugin kv_write key/value exceeds limits".to_string(),
                    ));
                }
                all_kv_writes.push(w);
            }
        }

        // Sanitize any HTML returned by custom plugin blocks via ammonia (anti-XSS)
        if request.kind == "block" {
            if let Some(raw_html) = response.payload.get("html").and_then(Value::as_str) {
                let clean = ammonia::clean(raw_html);
                if let Some(obj) = response.payload.as_object_mut() {
                    obj.insert("html".to_string(), Value::String(clean));
                }
            }
        }

        let remaining_fuel = store.get_fuel().unwrap_or(0);
        let fuel_consumed = fuel_budget.saturating_sub(remaining_fuel);

        Ok(PluginExecutionOutput {
            response,
            kv_writes: all_kv_writes,
            fuel_consumed,
        })
    }
}

fn read_guest_string(
    caller: &mut Caller<'_, SandboxState>,
    ptr: i32,
    len: i32,
    max_len: usize,
) -> Option<String> {
    if ptr < 0 || len < 0 {
        return None;
    }
    let len_u = usize::try_from(len).ok()?;
    if len_u > max_len {
        return None;
    }
    let ptr_u = usize::try_from(ptr).ok()?;
    let mem = caller.get_export("memory")?.into_memory()?;
    let mut buf = vec![0u8; len_u];
    mem.read(&*caller, ptr_u, &mut buf).ok()?;
    String::from_utf8(buf).ok()
}

fn write_guest_bytes(
    caller: &mut Caller<'_, SandboxState>,
    out_ptr: i32,
    out_cap: i32,
    bytes: &[u8],
) -> i32 {
    if out_ptr < 0 || out_cap <= 0 {
        return -3;
    }
    let cap_u = usize::try_from(out_cap).unwrap_or(0);
    if bytes.len() > cap_u {
        return -4;
    }
    let ptr_u = usize::try_from(out_ptr).unwrap_or(0);
    let Some(mem) = caller.get_export("memory").and_then(|e| e.into_memory()) else {
        return -3;
    };
    if mem.write(&mut *caller, ptr_u, bytes).is_err() {
        return -3;
    }
    i32::try_from(bytes.len()).unwrap_or(-4)
}

fn resolve_sandbox_file(fs_root: &Path, rel_name: &str) -> Option<PathBuf> {
    if !is_safe_filename(rel_name) {
        return None;
    }
    let _ = std::fs::create_dir_all(fs_root);
    let target = fs_root.join(rel_name);
    if let Ok(meta) = std::fs::symlink_metadata(&target) {
        if meta.file_type().is_symlink() {
            return None;
        }
    }
    Some(target)
}

fn register_host_imports(linker: &mut Linker<SandboxState>) -> Result<(), PluginHostError> {
    // 1. ferrous_host::log(level, ptr, len)
    linker
        .func_wrap(
            "ferrous_host",
            "log",
            |mut caller: Caller<'_, SandboxState>, level: i32, ptr: i32, len: i32| {
                if caller.data().log_count >= MAX_PLUGIN_LOG_CALLS {
                    return;
                }
                caller.data_mut().log_count = caller.data().log_count.saturating_add(1);
                if let Some(msg) = read_guest_string(&mut caller, ptr, len, 512) {
                    let slug = caller.data().slug.clone();
                    match level {
                        2 => tracing::warn!(plugin = %slug, "{msg}"),
                        3 => tracing::error!(plugin = %slug, "{msg}"),
                        _ => tracing::info!(plugin = %slug, "{msg}"),
                    }
                }
            },
        )
        .map_err(|e| PluginHostError::CompileFailed(e.to_string()))?;

    // 2. ferrous_host::kv_get(key_ptr, key_len, out_ptr, out_cap) -> i32
    //    Returns: -1 permission denied, -2 not found, -3/-4 buffer error, >=0 bytes written
    linker
        .func_wrap(
            "ferrous_host",
            "kv_get",
            |mut caller: Caller<'_, SandboxState>,
             key_ptr: i32,
             key_len: i32,
             out_ptr: i32,
             out_cap: i32|
             -> i32 {
                if !caller.data().approved.kv_storage {
                    return -1;
                }
                let Some(key) = read_guest_string(&mut caller, key_ptr, key_len, 128) else {
                    return -3;
                };
                let val_opt = caller.data().kv_snapshot.get(&key).cloned();
                let Some(val) = val_opt else {
                    return -2;
                };
                let Ok(bytes) = serde_json::to_vec(&val) else {
                    return -3;
                };
                write_guest_bytes(&mut caller, out_ptr, out_cap, &bytes)
            },
        )
        .map_err(|e| PluginHostError::CompileFailed(e.to_string()))?;

    // 3. ferrous_host::kv_set(key_ptr, key_len, val_ptr, val_len) -> i32
    linker
        .func_wrap(
            "ferrous_host",
            "kv_set",
            |mut caller: Caller<'_, SandboxState>,
             key_ptr: i32,
             key_len: i32,
             val_ptr: i32,
             val_len: i32|
             -> i32 {
                if !caller.data().approved.kv_storage {
                    return -1;
                }
                if caller.data().staged_kv_writes.len() >= MAX_PLUGIN_KV_WRITES_PER_INVOKE {
                    return -4;
                }
                let Some(key) = read_guest_string(&mut caller, key_ptr, key_len, 128) else {
                    return -3;
                };
                let Some(raw_val) =
                    read_guest_string(&mut caller, val_ptr, val_len, MAX_PLUGIN_KV_VALUE_BYTES)
                else {
                    return -3;
                };
                let Ok(parsed) = serde_json::from_str::<Value>(&raw_val) else {
                    return -3;
                };
                caller
                    .data_mut()
                    .kv_snapshot
                    .insert(key.clone(), parsed.clone());
                caller
                    .data_mut()
                    .staged_kv_writes
                    .push(PluginKvWrite { key, value: parsed });
                0
            },
        )
        .map_err(|e| PluginHostError::CompileFailed(e.to_string()))?;

    // 4. ferrous_host::fs_read(path_ptr, path_len, out_ptr, out_cap) -> i32
    linker
        .func_wrap(
            "ferrous_host",
            "fs_read",
            |mut caller: Caller<'_, SandboxState>,
             path_ptr: i32,
             path_len: i32,
             out_ptr: i32,
             out_cap: i32|
             -> i32 {
                if !caller.data().approved.fs_data {
                    return -1;
                }
                let Some(root) = caller.data().fs_root.clone() else {
                    return -1;
                };
                let Some(rel) = read_guest_string(&mut caller, path_ptr, path_len, 120) else {
                    return -3;
                };
                let Some(path) = resolve_sandbox_file(&root, &rel) else {
                    return -1;
                };
                let Ok(meta) = std::fs::metadata(&path) else {
                    return -2;
                };
                if meta.len() > MAX_PLUGIN_FS_BYTES as u64 {
                    return -4;
                }
                let Ok(bytes) = std::fs::read(&path) else {
                    return -2;
                };
                write_guest_bytes(&mut caller, out_ptr, out_cap, &bytes)
            },
        )
        .map_err(|e| PluginHostError::CompileFailed(e.to_string()))?;

    // 5. ferrous_host::fs_write(path_ptr, path_len, data_ptr, data_len) -> i32
    linker
        .func_wrap(
            "ferrous_host",
            "fs_write",
            |mut caller: Caller<'_, SandboxState>,
             path_ptr: i32,
             path_len: i32,
             data_ptr: i32,
             data_len: i32|
             -> i32 {
                if !caller.data().approved.fs_data {
                    return -1;
                }
                let Some(root) = caller.data().fs_root.clone() else {
                    return -1;
                };
                let Some(rel) = read_guest_string(&mut caller, path_ptr, path_len, 120) else {
                    return -3;
                };
                if data_ptr < 0 || data_len < 0 {
                    return -3;
                }
                let len_u = usize::try_from(data_len).unwrap_or(0);
                if len_u > MAX_PLUGIN_FS_BYTES {
                    return -4;
                }
                let ptr_u = usize::try_from(data_ptr).unwrap_or(0);
                let Some(mem) = caller.get_export("memory").and_then(|e| e.into_memory()) else {
                    return -3;
                };
                let mut buf = vec![0u8; len_u];
                if mem.read(&caller, ptr_u, &mut buf).is_err() {
                    return -3;
                }
                let Some(path) = resolve_sandbox_file(&root, &rel) else {
                    return -1;
                };
                // Enforce per-plugin directory file count & total disk quota (<= 64 files, <= 16 MiB).
                let existing_is_file = path.is_file();
                let existing_len = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
                let (mut file_count, mut dir_bytes) = (0usize, 0u64);
                if let Ok(rd) = std::fs::read_dir(&root) {
                    for ent in rd.flatten() {
                        if let Ok(meta) = std::fs::symlink_metadata(ent.path()) {
                            if meta.is_file() {
                                file_count = file_count.saturating_add(1);
                                dir_bytes = dir_bytes.saturating_add(meta.len());
                            }
                        }
                    }
                }
                if !existing_is_file && file_count >= MAX_PLUGIN_FS_FILES {
                    return -4;
                }
                let next_total = dir_bytes
                    .saturating_sub(existing_len)
                    .saturating_add(u64::try_from(buf.len()).unwrap_or(0));
                if next_total > MAX_PLUGIN_FS_TOTAL_BYTES {
                    return -4;
                }
                if std::fs::write(&path, &buf).is_err() {
                    return -3;
                }
                0
            },
        )
        .map_err(|e| PluginHostError::CompileFailed(e.to_string()))?;

    // 6. ferrous_host::http_request(req_ptr, req_len, out_ptr, out_cap) -> i32
    //    Input JSON: `PluginHttpRequest { method, url, headers, body }`
    //    Output JSON: `PluginHttpResponse { status, body }`
    //    Returns: -1 permission/SSRF denied, -2 network/upstream failure, -3 malformed request/memory,
    //             -4 rate/size/buffer limit exceeded, >=0 bytes written to `out_ptr`.
    linker
        .func_wrap(
            "ferrous_host",
            "http_request",
            |mut caller: Caller<'_, SandboxState>,
             req_ptr: i32,
             req_len: i32,
             out_ptr: i32,
             out_cap: i32|
             -> i32 {
                if caller.data().approved.http_outbound.is_empty() {
                    return -1;
                }
                if caller.data().http_count >= MAX_PLUGIN_HTTP_CALLS_PER_INVOKE {
                    return -4;
                }
                let Some(executor) = caller.data().http_executor.clone() else {
                    return -1;
                };
                let Some(raw_req) = read_guest_string(
                    &mut caller,
                    req_ptr,
                    req_len,
                    MAX_PLUGIN_HTTP_REQ_BODY_BYTES.saturating_add(8192),
                ) else {
                    return -3;
                };
                let Ok(parsed_req) = serde_json::from_str::<PluginHttpRequest>(&raw_req) else {
                    return -3;
                };
                let allowlist = caller.data().approved.http_outbound.clone();
                if let Err(reason) = validate_plugin_http_request(&parsed_req, &allowlist) {
                    tracing::warn!(
                        plugin = %caller.data().slug,
                        reason = %reason,
                        "blocked disallowed plugin outbound HTTP request"
                    );
                    return -1;
                }
                caller.data_mut().http_count = caller.data().http_count.saturating_add(1);
                let resp = match executor.execute(&parsed_req, &allowlist) {
                    Ok(r) => r,
                    Err(err) => {
                        tracing::warn!(
                            plugin = %caller.data().slug,
                            error = %err,
                            "plugin outbound HTTP request failed"
                        );
                        if err.contains("SSRF")
                            || err.contains("allowlist")
                            || err.contains("https://")
                        {
                            return -1;
                        }
                        if err.contains("limit") || err.contains("256 KiB") {
                            return -4;
                        }
                        return -2;
                    }
                };
                if resp.body.len() > MAX_PLUGIN_HTTP_RESP_BODY_BYTES {
                    return -4;
                }
                let Ok(encoded) = serde_json::to_vec(&resp) else {
                    return -3;
                };
                write_guest_bytes(&mut caller, out_ptr, out_cap, &encoded)
            },
        )
        .map_err(|e| PluginHostError::CompileFailed(e.to_string()))?;

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use ferrous_cms_plugin_sdk::PluginSiteContext;
    use serde_json::json;

    #[test]
    fn sandbox_halts_infinite_loop_via_fuel_limit() -> Result<(), PluginHostError> {
        let rt = PluginRuntime::new()?;
        let wat = r#"
            (module
              (memory (export "memory") 1)
              (func (export "fcms_alloc") (param i32) (result i32)
                i32.const 1024)
              (func (export "fcms_invoke") (param i32 i32) (result i64)
                (loop $spin (br $spin))
                i64.const 0)
            )
        "#;
        let limits = PluginLimits {
            max_memory_mb: 2,
            max_execution_ms: 200,
            max_fuel: 20_000,
        };
        let req = PluginInvokeRequest {
            kind: "hook".to_string(),
            name: "filter:seo.meta".to_string(),
            payload: json!({}),
            settings: json!({}),
            context: PluginSiteContext::default(),
        };
        let err = rt.execute_blocking(
            "infinite-loop-test",
            wat.as_bytes(),
            &limits,
            &PluginPermissions::default(),
            BTreeMap::new(),
            None,
            &req,
        );
        assert!(err.is_err(), "infinite loop must trap via fuel limit");
        Ok(())
    }

    #[test]
    fn sandbox_blocks_memory_bomb_and_isolates_traps() -> Result<(), PluginHostError> {
        let rt = PluginRuntime::new()?;
        // Try growing linear memory by 100 pages (~6.4 MB) when cap is 1 MB
        let oom_wat = r#"
            (module
              (memory (export "memory") 1)
              (func (export "fcms_alloc") (param i32) (result i32)
                i32.const 1024)
              (func (export "fcms_invoke") (param i32 i32) (result i64)
                (if (i32.eq (memory.grow (i32.const 100)) (i32.const -1))
                  (then (unreachable)))
                i64.const 0)
            )
        "#;
        let limits = PluginLimits {
            max_memory_mb: 1,
            max_execution_ms: 200,
            max_fuel: 200_000,
        };
        let req = PluginInvokeRequest {
            kind: "hook".to_string(),
            name: "filter:seo.meta".to_string(),
            payload: json!({}),
            settings: json!({}),
            context: PluginSiteContext::default(),
        };
        let res = rt.execute_blocking(
            "oom-test",
            oom_wat.as_bytes(),
            &limits,
            &PluginPermissions::default(),
            BTreeMap::new(),
            None,
            &req,
        );
        assert!(
            res.is_err(),
            "memory growth past cap must fail cleanly without crashing host"
        );
        Ok(())
    }

    #[test]
    fn bundled_sample_plugins_load_and_execute_cleanly() -> Result<(), PluginHostError> {
        let rt = PluginRuntime::new()?;
        let bundled = list_bundled_plugins();
        assert_eq!(bundled.len(), 3, "expected 3 bundled sample WASM plugins");

        // Run ferrous-seo filter:seo.meta
        let seo_pkg = load_bundled_plugin_package("ferrous-seo")?;
        let seo_req = PluginInvokeRequest {
            kind: "hook".to_string(),
            name: "filter:seo.meta".to_string(),
            payload: json!({
                "title": "Rust WebAssembly",
                "description": "",
                "canonicalUrl": "https://cms.example.vn/p/post/wasm",
                "ogImage": ""
            }),
            settings: json!({ "title_suffix": " | Ferrous Test", "org_name": "Ferrous Labs" }),
            context: PluginSiteContext {
                site_title: "Ferrous News".to_string(),
                public_url: "https://cms.example.vn".to_string(),
                locale: "vi".to_string(),
            },
        };
        let out = rt.execute_blocking(
            &seo_pkg.manifest.slug,
            &seo_pkg.wasm_bytes,
            &seo_pkg.manifest.limits,
            &seo_pkg.manifest.permissions,
            BTreeMap::new(),
            None,
            &seo_req,
        )?;
        assert!(out.response.ok);
        assert_eq!(
            out.response.payload.get("title").and_then(Value::as_str),
            Some("Rust WebAssembly | Ferrous Test")
        );
        assert!(out.response.payload.get("jsonLd").is_some());

        // Verify permission denial when kv_storage is NOT approved on action:entry.published
        let pub_req = PluginInvokeRequest {
            kind: "hook".to_string(),
            name: "action:entry.published".to_string(),
            payload: json!({ "slug": "hello-world" }),
            settings: json!({}),
            context: PluginSiteContext::default(),
        };
        let mut denied_perms = seo_pkg.manifest.permissions.clone();
        denied_perms.kv_storage = false;
        let denied = rt.execute_blocking(
            &seo_pkg.manifest.slug,
            &seo_pkg.wasm_bytes,
            &seo_pkg.manifest.limits,
            &denied_perms,
            BTreeMap::new(),
            None,
            &pub_req,
        );
        assert!(
            matches!(denied, Err(PluginHostError::PermissionDenied(_))),
            "kv_writes must be rejected when kv_storage permission is not approved"
        );
        Ok(())
    }

    #[test]
    fn spec_v1_signed_plugin_zip_inspect_and_tamper_rejection() -> Result<(), PluginHostError> {
        use ferrous_cms_extension_spec::crypto::{
            generate_ed25519_keypair, sign_package_files, CHECKSUMS_FILENAME, SIGNATURE_FILENAME,
        };
        use std::io::{Cursor, Write as _};
        use zip::write::SimpleFileOptions;

        let rt = PluginRuntime::new()?;
        let seo_pkg = load_bundled_plugin_package("ferrous-seo")?;
        let kp = generate_ed25519_keypair();

        let toml = r#"
spec_version = 1
id = "acme.spec-seo"
slug = "acme-spec-seo"
name = "Acme Spec SEO"
version = "1.2.0"
description = "Signed Spec v1 plugin package"
author = "Acme OSS"
license = "MIT"
api_version = 1
wasm_file = "ferrous_seo.wasm"
locales = ["vi", "en"]

[compatibility]
cms = ">=0.1.0, <1.0.0"
abi = ">=1, <2"

[permissions]
kv_storage = true
hooks = ["filter:seo.meta", "shipping:quote"]
routes = ["/ext/acme-spec-seo/status"]

[[permissions.api_routes]]
path = "/api/v1/ext/acme-spec-seo/rates"
methods = ["GET", "POST"]
auth = "authenticated"

[[permissions.cron_jobs]]
name = "refresh_cache"
interval_seconds = 300
description = "Refresh cached metadata"
"#;

        let mut files = BTreeMap::new();
        files.insert("plugin.toml".to_string(), toml.as_bytes().to_vec());
        files.insert("ferrous_seo.wasm".to_string(), seo_pkg.wasm_bytes.clone());
        files.insert("README.md".to_string(), b"# Acme Spec SEO\n".to_vec());
        files.insert("LICENSE".to_string(), b"MIT\n".to_vec());
        files.insert(
            "locales/vi.json".to_string(),
            br#"{"title":"SEO"}"#.to_vec(),
        );

        let (checksums, detached) = sign_package_files(
            ExtensionKind::Plugin,
            "acme.spec-seo",
            "1.2.0",
            &files,
            &kp.secret_key_b64,
        )?;
        let sig_bytes =
            serde_json::to_vec_pretty(&detached).map_err(|e| PluginHostError::Io(e.to_string()))?;

        let build_zip = |items: &[(&str, &[u8])]| -> Result<Vec<u8>, PluginHostError> {
            let mut cur = Cursor::new(Vec::new());
            {
                let mut zw = zip::ZipWriter::new(&mut cur);
                let opts = SimpleFileOptions::default();
                for (name, data) in items {
                    zw.start_file(*name, opts)
                        .map_err(|e| PluginHostError::Io(e.to_string()))?;
                    zw.write_all(data)
                        .map_err(|e| PluginHostError::Io(e.to_string()))?;
                }
                zw.finish()
                    .map_err(|e| PluginHostError::Io(e.to_string()))?;
            }
            Ok(cur.into_inner())
        };

        let signed_zip = build_zip(&[
            ("acme-spec-seo/plugin.toml", toml.as_bytes()),
            ("acme-spec-seo/ferrous_seo.wasm", &seo_pkg.wasm_bytes),
            ("acme-spec-seo/README.md", b"# Acme Spec SEO\n"),
            ("acme-spec-seo/LICENSE", b"MIT\n"),
            ("acme-spec-seo/locales/vi.json", br#"{"title":"SEO"}"#),
            ("acme-spec-seo/CHECKSUMS.sha256", checksums.as_bytes()),
            ("acme-spec-seo/SIGNATURE.json", &sig_bytes),
        ])?;

        let trusted = vec![TrustedSigningKey {
            key_id: kp.key_id.clone(),
            label: "Acme Official".to_string(),
            public_key: kp.public_key_b64.clone(),
        }];

        let inspected = inspect_plugin_zip(&rt, &signed_zip, "0.1.0", &trusted)?;
        assert_eq!(inspected.manifest.id, "acme.spec-seo");
        assert_eq!(inspected.manifest.slug, "acme-spec-seo");
        assert_eq!(inspected.signature.status, SignatureStatus::VerifiedTrusted);
        assert!(inspected.compatibility.compatible);
        assert_eq!(inspected.manifest.permissions.api_routes.len(), 1);
        assert_eq!(inspected.manifest.permissions.cron_jobs.len(), 1);
        assert_eq!(inspected.readme_md.trim(), "# Acme Spec SEO");
        assert!(inspected.locales.contains_key("vi"));

        // Tamper README -> signature MUST fail hard
        let tampered_zip = build_zip(&[
            ("plugin.toml", toml.as_bytes()),
            ("ferrous_seo.wasm", &seo_pkg.wasm_bytes),
            ("README.md", b"# TAMPERED\n"),
            ("LICENSE", b"MIT\n"),
            ("locales/vi.json", br#"{"title":"SEO"}"#),
            (CHECKSUMS_FILENAME, checksums.as_bytes()),
            (SIGNATURE_FILENAME, &sig_bytes),
        ])?;
        assert!(inspect_plugin_zip(&rt, &tampered_zip, "0.1.0", &trusted).is_err());

        Ok(())
    }

    #[test]
    fn http_outbound_enforces_https_exact_allowlist_ssrf_and_call_cap(
    ) -> Result<(), PluginHostError> {
        struct MockHttpExecutor;
        impl PluginHttpExecutor for MockHttpExecutor {
            fn execute(
                &self,
                req: &PluginHttpRequest,
                _allowlist: &[String],
            ) -> Result<PluginHttpResponse, String> {
                Ok(PluginHttpResponse {
                    status: 200,
                    body: format!("ok:{}", req.url),
                })
            }
        }

        let allow = vec!["api.carrier.example".to_string()];
        // 1. Validate URL policy directly
        assert!(validate_plugin_http_request(
            &PluginHttpRequest {
                method: "GET".to_string(),
                url: "https://api.carrier.example/v1/rates".to_string(),
                headers: BTreeMap::new(),
                body: String::new(),
            },
            &allow
        )
        .is_ok());
        // Reject HTTP downgrade
        assert!(validate_plugin_http_request(
            &PluginHttpRequest {
                method: "GET".to_string(),
                url: "http://api.carrier.example/v1/rates".to_string(),
                headers: BTreeMap::new(),
                body: String::new(),
            },
            &allow
        )
        .is_err());
        // Reject subdomain wildcard bypass (must be exact match)
        assert!(validate_plugin_http_request(
            &PluginHttpRequest {
                method: "GET".to_string(),
                url: "https://evil.api.carrier.example/v1/rates".to_string(),
                headers: BTreeMap::new(),
                body: String::new(),
            },
            &allow
        )
        .is_err());
        // Reject raw IP / metadata / localhost
        assert!(validate_plugin_http_request(
            &PluginHttpRequest {
                method: "GET".to_string(),
                url: "https://169.254.169.254/latest/meta-data".to_string(),
                headers: BTreeMap::new(),
                body: String::new(),
            },
            &allow
        )
        .is_err());

        // 2. Real Wasmtime guest invoking `ferrous_host::http_request` 4 times:
        //    first 3 succeed (>=0 bytes), 4th returns -4 (rate cap), and unallowlisted returns -1.
        let ok_req = r#"{"method":"GET","url":"https://api.carrier.example/v1/rates"}"#;
        let bad_req = r#"{"method":"GET","url":"https://evil.example/steal"}"#;
        let ok_esc = ok_req.replace('"', "\\\"");
        let bad_esc = bad_req.replace('"', "\\\"");
        let resp_json = r#"{"ok":true,"payload":{"tested":true}}"#;
        let resp_esc = resp_json.replace('"', "\\\"");
        let packed_ret: i64 =
            i64::try_from((16384_u64 << 32) | u64::try_from(resp_json.len()).unwrap_or(0))
                .unwrap_or(0);

        let wat = format!(
            r#"
            (module
              (import "ferrous_host" "http_request" (func $http (param i32 i32 i32 i32) (result i32)))
              (memory (export "memory") 1)
              (data (i32.const 1024) "{ok_esc}")
              (data (i32.const 2048) "{bad_esc}")
              (data (i32.const 16384) "{resp_esc}")
              (func (export "fcms_alloc") (param i32) (result i32) i32.const 8192)
              (func (export "fcms_invoke") (param i32 i32) (result i64)
                (local $r1 i32)
                (local $r2 i32)
                (local $r3 i32)
                (local $r4 i32)
                (local $rbad i32)
                ;; Disallowed host MUST return -1
                (local.set $rbad (call $http (i32.const 2048) (i32.const {bad_len}) (i32.const 4096) (i32.const 1024)))
                (if (i32.ne (local.get $rbad) (i32.const -1)) (then unreachable))
                ;; Calls 1..3 MUST succeed (> 0 bytes)
                (local.set $r1 (call $http (i32.const 1024) (i32.const {ok_len}) (i32.const 4096) (i32.const 1024)))
                (if (i32.le_s (local.get $r1) (i32.const 0)) (then unreachable))
                (local.set $r2 (call $http (i32.const 1024) (i32.const {ok_len}) (i32.const 4096) (i32.const 1024)))
                (if (i32.le_s (local.get $r2) (i32.const 0)) (then unreachable))
                (local.set $r3 (call $http (i32.const 1024) (i32.const {ok_len}) (i32.const 4096) (i32.const 1024)))
                (if (i32.le_s (local.get $r3) (i32.const 0)) (then unreachable))
                ;; Call 4 MUST hit cap and return -4
                (local.set $r4 (call $http (i32.const 1024) (i32.const {ok_len}) (i32.const 4096) (i32.const 1024)))
                (if (i32.ne (local.get $r4) (i32.const -4)) (then unreachable))
                (i64.const {packed_ret})
              )
            )
            "#,
            bad_len = bad_req.len(),
            ok_len = ok_req.len(),
        );
        let rt = PluginRuntime::new()?;
        let approved = PluginPermissions {
            http_outbound: allow,
            ..Default::default()
        };
        let req = PluginInvokeRequest {
            kind: "shipping".to_string(),
            name: "shipping:quote".to_string(),
            payload: json!({}),
            settings: json!({}),
            context: PluginSiteContext::default(),
        };
        let out = rt.execute_blocking_with_http(
            "test-http",
            wat.as_bytes(),
            &PluginLimits::default(),
            &approved,
            BTreeMap::new(),
            None,
            Some(Arc::new(MockHttpExecutor)),
            &req,
        )?;
        assert!(out.response.ok);
        Ok(())
    }
}
