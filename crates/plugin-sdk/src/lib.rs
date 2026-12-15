use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

pub const PLUGIN_API_VERSION: u32 = 1;

/// Resource limits declared by a plugin manifest and hard-capped by the host runtime.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginLimits {
    #[serde(default = "default_max_memory_mb", alias = "max_memory_mb")]
    pub max_memory_mb: u32,
    #[serde(default = "default_max_execution_ms", alias = "max_execution_ms")]
    pub max_execution_ms: u64,
    #[serde(default = "default_max_fuel", alias = "max_fuel")]
    pub max_fuel: u64,
}

const fn default_max_memory_mb() -> u32 {
    16
}
const fn default_max_execution_ms() -> u64 {
    250
}
const fn default_max_fuel() -> u64 {
    5_000_000
}

impl Default for PluginLimits {
    fn default() -> Self {
        Self {
            max_memory_mb: default_max_memory_mb(),
            max_execution_ms: default_max_execution_ms(),
            max_fuel: default_max_fuel(),
        }
    }
}

/// Optional content type declaration registered automatically upon admin approval.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginContentTypeDef {
    pub slug: String,
    #[serde(alias = "name_vi")]
    pub name_vi: String,
    #[serde(alias = "name_en")]
    pub name_en: String,
    #[serde(default)]
    pub description: String,
}

/// Dynamic settings field rendered on the plugin's Settings panel in Admin UI.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginSettingField {
    pub key: String,
    #[serde(alias = "label_vi")]
    pub label_vi: String,
    #[serde(alias = "label_en")]
    pub label_en: String,
    /// `text` | `textarea` | `boolean` | `select`
    #[serde(default = "default_setting_kind")]
    pub kind: String,
    #[serde(default, alias = "default_value")]
    pub default_value: String,
    #[serde(default)]
    pub options: Vec<String>,
    #[serde(default)]
    pub description: String,
}

fn default_setting_kind() -> String {
    "text".to_string()
}

/// Capabilities explicitly requested in `plugin.toml` and reviewed by an Administrator before activation.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginPermissions {
    #[serde(default, alias = "kv_storage")]
    pub kv_storage: bool,
    /// Public extension route paths (must begin with `/ext/<slug>/`).
    #[serde(default)]
    pub routes: Vec<String>,
    /// Hook names: `filter:seo.meta`, `filter:content.render`, `action:entry.published`,
    /// `action:contact.submitted`, `action:order.created`, `payment:charge`.
    #[serde(default)]
    pub hooks: Vec<String>,
    /// Custom block kinds exposed by this plugin (rendered as `plugin:<slug>:<block>`).
    #[serde(default)]
    pub blocks: Vec<String>,
    /// Custom content types registered when this plugin is approved.
    #[serde(default, alias = "content_types")]
    pub content_types: Vec<PluginContentTypeDef>,
    /// Explicit host allowlist for outbound HTTP (always SSRF-filtered against private/loopback IPs).
    #[serde(default, alias = "http_outbound")]
    pub http_outbound: Vec<String>,
    /// Scoped read/write file access strictly inside `<data_dir>/plugin_data/<slug>/`.
    #[serde(default, alias = "fs_data")]
    pub fs_data: bool,
}

/// Parsed `plugin.toml` manifest.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginManifest {
    pub slug: String,
    pub name: String,
    pub version: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub author: String,
    #[serde(alias = "api_version")]
    pub api_version: u32,
    #[serde(alias = "wasm_file")]
    pub wasm_file: String,
    #[serde(default, alias = "dev_only")]
    pub dev_only: bool,
    #[serde(default)]
    pub limits: PluginLimits,
    #[serde(default)]
    pub permissions: PluginPermissions,
    #[serde(default, alias = "settings_schema")]
    pub settings_schema: Vec<PluginSettingField>,
}

// ============================================================================
// Guest ↔ Host JSON ABI v1
// ============================================================================

/// Context snapshot passed into every plugin invocation.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginSiteContext {
    pub site_title: String,
    pub public_url: String,
    pub locale: String,
}

/// Standard JSON envelope passed into the WASM guest `fcms_invoke(ptr, len)`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginInvokeRequest {
    /// `hook` | `route` | `block` | `payment`
    pub kind: String,
    /// Hook name, route subpath, block key, or `payment:charge`.
    pub name: String,
    pub payload: Value,
    #[serde(default)]
    pub settings: Value,
    #[serde(default)]
    pub context: PluginSiteContext,
}

/// Declarative KV mutation emitted by a guest plugin (enforced against `kv_storage` permission).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginKvWrite {
    pub key: String,
    pub value: Value,
}

/// Standard JSON envelope returned from the WASM guest `fcms_invoke(ptr, len)`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginInvokeResponse {
    pub ok: bool,
    #[serde(default)]
    pub payload: Value,
    #[serde(default)]
    pub kv_writes: Vec<PluginKvWrite>,
    #[serde(default)]
    pub status_code: Option<u16>,
    #[serde(default)]
    pub content_type: Option<String>,
    #[serde(default)]
    pub error: Option<String>,
}

impl PluginInvokeResponse {
    pub fn success(payload: Value) -> Self {
        Self {
            ok: true,
            payload,
            kv_writes: Vec::new(),
            status_code: None,
            content_type: None,
            error: None,
        }
    }

    pub fn failure(message: impl Into<String>) -> Self {
        Self {
            ok: false,
            payload: Value::Null,
            kv_writes: Vec::new(),
            status_code: Some(400),
            content_type: None,
            error: Some(message.into()),
        }
    }
}

/// Outbound HTTP request descriptor used by `ferrous_host::http_request`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginHttpRequest {
    pub method: String,
    pub url: String,
    #[serde(default)]
    pub headers: BTreeMap<String, String>,
    #[serde(default)]
    pub body: String,
}

/// Outbound HTTP response returned by `ferrous_host::http_request`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginHttpResponse {
    pub status: u16,
    pub body: String,
}

/// SEO metadata payload filtered by `filter:seo.meta`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SeoMetaPayload {
    pub title: String,
    pub description: String,
    pub canonical_url: String,
    pub og_image: String,
    #[serde(default)]
    pub robots: String,
    #[serde(default)]
    pub extra_meta: Vec<SeoMetaTag>,
    #[serde(default)]
    pub json_ld: Option<Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SeoMetaTag {
    pub name: String,
    pub content: String,
}

/// Shop payment charge payload passed to `payment:charge` plugins.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PaymentChargeRequest {
    pub order_number: String,
    pub amount: i64,
    pub currency: String,
    pub customer_name: String,
    pub customer_email: String,
    pub customer_phone: String,
}

/// Shop payment charge result returned by `payment:charge` plugins.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PaymentChargeResponse {
    pub approved: bool,
    pub payment_status: String,
    pub reference: String,
    pub message: String,
    #[serde(default)]
    pub dev_only: bool,
}
