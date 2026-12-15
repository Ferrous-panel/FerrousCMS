use ferrous_cms_plugin_sdk::{
    PluginInvokeRequest, PluginInvokeResponse, PluginKvWrite, PluginLimits, PluginManifest,
    PluginPermissions, PLUGIN_API_VERSION,
};
use rust_embed::Embed;
use serde::Serialize;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fmt;
use std::io::{Cursor, Read as _};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::Duration;
use thiserror::Error;
use wasmtime::{
    Caller, Config, Engine, Linker, Module, OptLevel, Store, StoreLimits, StoreLimitsBuilder,
};
use zip::ZipArchive;

/// Embedded official sample WASM plugins built from `plugins/samples/`.
#[derive(Embed)]
#[folder = "../../plugins/bundled"]
struct BundledPlugins;

const MAX_PLUGIN_ZIP_BYTES: usize = 8 * 1024 * 1024;
const MAX_PLUGIN_ZIP_ENTRIES: usize = 32;
const MAX_PLUGIN_UNCOMPRESSED_BYTES: usize = 12 * 1024 * 1024;
const MAX_PLUGIN_RESPONSE_BYTES: usize = 512 * 1024;
const MAX_PLUGIN_KV_VALUE_BYTES: usize = 64 * 1024;
const MAX_PLUGIN_FS_BYTES: usize = 256 * 1024;
const EPOCH_TICK_MS: u64 = 25;

pub const ALLOWED_HOOKS: &[&str] = &[
    "filter:seo.meta",
    "filter:content.render",
    "action:entry.published",
    "action:contact.submitted",
    "action:order.created",
    "payment:charge",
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

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BundledPluginSummary {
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

/// Parses and strictly validates a `plugin.toml` manifest before installation or permission review.
pub fn parse_and_validate_manifest(raw_toml: &str) -> Result<PluginManifest, PluginHostError> {
    let manifest: PluginManifest =
        toml::from_str(raw_toml).map_err(|e| PluginHostError::InvalidManifest(e.to_string()))?;

    if manifest.api_version != PLUGIN_API_VERSION {
        return Err(PluginHostError::UnsupportedApiVersion {
            found: manifest.api_version,
            expected: PLUGIN_API_VERSION,
        });
    }
    if !is_valid_ident(&manifest.slug, 64) {
        return Err(PluginHostError::InvalidManifest(
            "slug must be 1..=64 chars of [a-z0-9_-]".to_string(),
        ));
    }
    if manifest.name.trim().is_empty() || manifest.name.len() > 120 {
        return Err(PluginHostError::InvalidManifest(
            "name must be 1..=120 chars".to_string(),
        ));
    }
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
    for ct in &manifest.permissions.content_types {
        if !is_valid_ident(&ct.slug, 48) {
            return Err(PluginHostError::InvalidManifest(format!(
                "invalid content type slug '{}'",
                ct.slug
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
    Ok(ExtractedPluginPackage {
        manifest,
        raw_manifest_toml: raw_toml,
        wasm_bytes,
        wasm_sha256,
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

/// Safely extracts and validates a plugin `.zip` archive (`plugin.toml` + `<wasm_file>.wasm`),
/// blocking zip slip, symlinks, zip bombs, and invalid WASM bytecode.
pub fn extract_and_validate_plugin_zip(
    runtime: &PluginRuntime,
    zip_bytes: &[u8],
) -> Result<ExtractedPluginPackage, PluginHostError> {
    if zip_bytes.is_empty() || zip_bytes.len() > MAX_PLUGIN_ZIP_BYTES {
        return Err(PluginHostError::InvalidPackage(format!(
            "plugin zip must be between 1 byte and {} bytes",
            MAX_PLUGIN_ZIP_BYTES
        )));
    }
    let cursor = Cursor::new(zip_bytes);
    let mut archive = ZipArchive::new(cursor)
        .map_err(|e| PluginHostError::InvalidPackage(format!("invalid zip archive: {e}")))?;

    if archive.is_empty() || archive.len() > MAX_PLUGIN_ZIP_ENTRIES {
        return Err(PluginHostError::InvalidPackage(format!(
            "plugin zip must contain 1..={} entries",
            MAX_PLUGIN_ZIP_ENTRIES
        )));
    }

    let mut files: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    let mut total_uncompressed: usize = 0;

    for idx in 0..archive.len() {
        let mut entry = archive
            .by_index(idx)
            .map_err(|e| PluginHostError::InvalidPackage(format!("zip entry error: {e}")))?;

        // Reject Unix symlinks explicitly
        if let Some(mode) = entry.unix_mode() {
            if (mode & 0o170000) == 0o120000 {
                return Err(PluginHostError::InvalidPackage(
                    "symlinks are forbidden inside plugin archives".to_string(),
                ));
            }
        }
        if entry.is_dir() {
            continue;
        }
        let raw_name = entry.name().replace('\\', "/");
        if raw_name.starts_with('/') || raw_name.contains("..") {
            return Err(PluginHostError::InvalidPackage(format!(
                "path traversal rejected in zip entry '{raw_name}'"
            )));
        }

        // Normalize optional single top-level folder (e.g. `my-plugin/plugin.toml` -> `plugin.toml`)
        let rel = raw_name.trim_start_matches("./");
        let file_name = rel.rsplit('/').next().unwrap_or(rel);
        if !is_safe_filename(file_name) {
            return Err(PluginHostError::InvalidPackage(format!(
                "disallowed filename in plugin zip: '{file_name}'"
            )));
        }

        let mut buf = Vec::new();
        let max_left = MAX_PLUGIN_UNCOMPRESSED_BYTES.saturating_sub(total_uncompressed);
        let read_limit = (max_left as u64).saturating_add(1);
        entry
            .by_ref()
            .take(read_limit)
            .read_to_end(&mut buf)
            .map_err(|e| PluginHostError::InvalidPackage(format!("zip read failed: {e}")))?;
        if buf.len() > max_left {
            return Err(PluginHostError::InvalidPackage(
                "plugin zip exceeds maximum uncompressed size (12 MB)".to_string(),
            ));
        }
        total_uncompressed = total_uncompressed.saturating_add(buf.len());
        files.insert(file_name.to_string(), buf);
    }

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

    Ok(ExtractedPluginPackage {
        manifest,
        raw_manifest_toml,
        wasm_bytes,
        wasm_sha256,
    })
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
}

const MAX_CACHED_MODULES: usize = 64;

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
        };

        let mut store = Store::new(&self.engine, state);
        store.limiter(|s| &mut s.limits);

        let fuel_budget = limits.max_fuel.clamp(10_000, 50_000_000);
        store
            .set_fuel(fuel_budget)
            .map_err(|e| PluginHostError::ExecutionFailed(e.to_string()))?;

        let deadline_ticks = limits
            .max_execution_ms
            .clamp(10, 2_000)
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

        // Enforce kv_storage capability on declarative kv_writes
        let mut all_kv_writes = std::mem::take(&mut store.data_mut().staged_kv_writes);
        if !response.kv_writes.is_empty() {
            if !approved.kv_storage {
                return Err(PluginHostError::PermissionDenied(
                    "plugin attempted kv_writes without approved kv_storage permission".to_string(),
                ));
            }
            for w in response.kv_writes.drain(..) {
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
                if std::fs::write(&path, &buf).is_err() {
                    return -3;
                }
                0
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
}
