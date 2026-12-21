use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

pub const PLUGIN_API_VERSION: u32 = 1;
pub const PLUGIN_SPEC_VERSION: u32 = 1;

const fn default_spec_version() -> u32 {
    PLUGIN_SPEC_VERSION
}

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

/// SemVer compatibility declaration in `plugin.toml` (`[compatibility]`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginCompatibility {
    #[serde(default = "default_spec_version")]
    pub spec: u32,
    #[serde(default)]
    pub cms: String,
    #[serde(default)]
    pub abi: String,
}

impl Default for PluginCompatibility {
    fn default() -> Self {
        Self {
            spec: PLUGIN_SPEC_VERSION,
            cms: String::new(),
            abi: String::new(),
        }
    }
}

/// Extension or core-module dependency declared in `[[dependencies]]`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginDependency {
    pub id: String,
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub optional: bool,
}

/// Optional inline `[integrity]` metadata in `plugin.toml`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginIntegrity {
    #[serde(default = "default_sha256_algo")]
    pub algorithm: String,
    #[serde(default = "default_checksums_name", alias = "checksums_file")]
    pub checksums_file: String,
    #[serde(default)]
    pub files: BTreeMap<String, String>,
}

fn default_sha256_algo() -> String {
    "sha256".to_string()
}

fn default_checksums_name() -> String {
    "CHECKSUMS.sha256".to_string()
}

/// Optional inline `[signature]` metadata in `plugin.toml` (companion `SIGNATURE.json` is preferred).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginSignature {
    pub algorithm: String,
    #[serde(alias = "key_id")]
    pub key_id: String,
    #[serde(alias = "public_key")]
    pub public_key: String,
    #[serde(default, alias = "signed_at")]
    pub signed_at: String,
    pub sig: String,
}

/// Optional field definition inside a plugin-registered content type.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginContentFieldDef {
    pub key: String,
    #[serde(alias = "label_vi")]
    pub label_vi: String,
    #[serde(alias = "label_en")]
    pub label_en: String,
    /// `text` | `textarea` | `number` | `boolean` | `select` | `date` | `media` | `relation`
    #[serde(default = "default_setting_kind", alias = "field_type")]
    pub field_type: String,
    #[serde(default)]
    pub required: bool,
    #[serde(default)]
    pub options: Vec<String>,
    #[serde(default, alias = "target_content_type")]
    pub target_content_type: Option<String>,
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
    #[serde(default)]
    pub fields: Vec<PluginContentFieldDef>,
}

/// Dynamic settings/props field rendered declaratively in Admin UI without untrusted JS.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginSettingField {
    pub key: String,
    #[serde(alias = "label_vi")]
    pub label_vi: String,
    #[serde(alias = "label_en")]
    pub label_en: String,
    /// `text` | `textarea` | `number` | `boolean` | `select` | `color` | `secret`
    #[serde(default = "default_setting_kind")]
    pub kind: String,
    #[serde(default, alias = "default_value")]
    pub default_value: String,
    #[serde(default)]
    pub options: Vec<String>,
    #[serde(default)]
    pub required: bool,
    #[serde(default)]
    pub min: Option<i64>,
    #[serde(default)]
    pub max: Option<i64>,
    #[serde(default)]
    pub description: String,
}

fn default_setting_kind() -> String {
    "text".to_string()
}

/// Declarative REST API route exposed at `/api/v1/ext/<slug>/...`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginApiRouteDef {
    pub path: String,
    #[serde(default = "default_api_methods")]
    pub methods: Vec<String>,
    /// `public` | `authenticated` | `permission:<perm>`
    #[serde(default = "default_api_auth")]
    pub auth: String,
}

fn default_api_methods() -> Vec<String> {
    vec!["GET".to_string()]
}

fn default_api_auth() -> String {
    "authenticated".to_string()
}

/// Rich block definition with declarative inspector properties schema.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginBlockDef {
    pub key: String,
    #[serde(default, alias = "label_vi")]
    pub label_vi: String,
    #[serde(default, alias = "label_en")]
    pub label_en: String,
    #[serde(default)]
    pub category: String,
    #[serde(default)]
    pub icon: String,
    #[serde(default, alias = "props_schema")]
    pub props_schema: Vec<PluginSettingField>,
}

/// Custom field type contributed to Content Types (`custom:<slug>:<key>`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginFieldTypeDef {
    pub key: String,
    #[serde(alias = "label_vi")]
    pub label_vi: String,
    #[serde(alias = "label_en")]
    pub label_en: String,
    /// `string` | `number` | `json`
    #[serde(default = "default_storage_type", alias = "storage_type")]
    pub storage_type: String,
    /// `text` | `textarea` | `select` | `number` | `json`
    #[serde(default = "default_setting_kind", alias = "input_kind")]
    pub input_kind: String,
    #[serde(default)]
    pub options: Vec<String>,
}

fn default_storage_type() -> String {
    "string".to_string()
}

/// Admin page declared by a plugin (rendered via declarative schema or sandboxed iframe).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginAdminPageDef {
    pub slug: String,
    #[serde(alias = "title_vi")]
    pub title_vi: String,
    #[serde(alias = "title_en")]
    pub title_en: String,
    #[serde(default)]
    pub icon: String,
    #[serde(default = "default_admin_perm", alias = "required_permission")]
    pub required_permission: String,
    /// `schema` (default, zero-JS) | `sandbox_iframe` (requires approved `admin_iframe = true`)
    #[serde(default = "default_ui_mode", alias = "ui_mode")]
    pub ui_mode: String,
    #[serde(default, alias = "iframe_entry")]
    pub iframe_entry: String,
}

fn default_admin_perm() -> String {
    "plugins.manage".to_string()
}

fn default_ui_mode() -> String {
    "schema".to_string()
}

/// Dashboard widget declared by a plugin (rendered declaratively on the Admin Dashboard).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginDashboardWidgetDef {
    pub key: String,
    #[serde(alias = "title_vi")]
    pub title_vi: String,
    #[serde(alias = "title_en")]
    pub title_en: String,
    /// `sm` | `md` | `lg`
    #[serde(default = "default_widget_size")]
    pub size: String,
}

fn default_widget_size() -> String {
    "md".to_string()
}

/// Recurring background cron job declared by a plugin.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginCronJobDef {
    pub name: String,
    #[serde(alias = "interval_seconds")]
    pub interval_seconds: u64,
    #[serde(default)]
    pub description: String,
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
    /// Plugin REST API endpoints (must begin with `/api/v1/ext/<slug>/`).
    #[serde(default, alias = "api_routes")]
    pub api_routes: Vec<PluginApiRouteDef>,
    /// Action, filter, payment, and shipping hook names.
    #[serde(default)]
    pub hooks: Vec<String>,
    /// Custom block kinds exposed by this plugin (rendered as `plugin_block`).
    #[serde(default)]
    pub blocks: Vec<String>,
    /// Rich block definitions with declarative property schemas.
    #[serde(default, alias = "block_defs")]
    pub block_defs: Vec<PluginBlockDef>,
    /// Custom content types registered when this plugin is approved.
    #[serde(default, alias = "content_types")]
    pub content_types: Vec<PluginContentTypeDef>,
    /// Custom field types added to Content Types.
    #[serde(default, alias = "field_types")]
    pub field_types: Vec<PluginFieldTypeDef>,
    /// Declarative or sandbox-iframe Admin UI pages.
    #[serde(default, alias = "admin_pages")]
    pub admin_pages: Vec<PluginAdminPageDef>,
    /// Declarative Dashboard widgets.
    #[serde(default, alias = "dashboard_widgets")]
    pub dashboard_widgets: Vec<PluginDashboardWidgetDef>,
    /// Scheduled cron jobs executed inside the Wasmtime sandbox.
    #[serde(default, alias = "cron_jobs")]
    pub cron_jobs: Vec<PluginCronJobDef>,
    /// Explicit host allowlist for outbound HTTP (always SSRF-filtered against private/loopback IPs).
    #[serde(default, alias = "http_outbound")]
    pub http_outbound: Vec<String>,
    /// Scoped read/write file access strictly inside `<data_dir>/plugin_data/<slug>/`.
    #[serde(default, alias = "fs_data")]
    pub fs_data: bool,
    /// Required when any `admin_pages` entry uses `ui_mode = "sandbox_iframe"`.
    #[serde(default, alias = "admin_iframe")]
    pub admin_iframe: bool,
}

/// Parsed `plugin.toml` manifest (Spec v1 + 100% backward compatible with ABI v1 legacy manifests).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginManifest {
    #[serde(default = "default_spec_version", alias = "spec_version")]
    pub spec_version: u32,
    /// Canonical `author.name` ID (Spec v1). Auto-derived for legacy `slug`-only manifests.
    #[serde(default)]
    pub id: String,
    /// URL-safe slug (legacy required; optional in Spec v1 when `id` is set).
    #[serde(default)]
    pub slug: String,
    pub name: String,
    pub version: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub author: String,
    #[serde(default)]
    pub homepage: String,
    #[serde(default)]
    pub repository: String,
    #[serde(default)]
    pub license: String,
    #[serde(alias = "api_version")]
    pub api_version: u32,
    #[serde(alias = "wasm_file")]
    pub wasm_file: String,
    #[serde(default, alias = "dev_only")]
    pub dev_only: bool,
    #[serde(default, alias = "preview_images")]
    pub preview_images: Vec<String>,
    #[serde(default)]
    pub locales: Vec<String>,
    #[serde(default)]
    pub compatibility: PluginCompatibility,
    #[serde(default)]
    pub dependencies: Vec<PluginDependency>,
    #[serde(default)]
    pub limits: PluginLimits,
    #[serde(default)]
    pub permissions: PluginPermissions,
    #[serde(default, alias = "settings_schema")]
    pub settings_schema: Vec<PluginSettingField>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub integrity: Option<PluginIntegrity>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub signature: Option<PluginSignature>,
}

// ============================================================================
// Guest <-> Host JSON ABI v1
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
    /// `hook` | `route` | `api` | `block` | `field_type` | `admin_page` | `dashboard_widget` | `cron` | `payment` | `shipping`
    pub kind: String,
    /// Hook name, route/API path, block key, field key, admin page slug, widget key, cron job name, etc.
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

/// Rendered entry content payload filtered by `filter:content.render`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ContentRenderFilterPayload {
    pub entry_id: String,
    pub content_type: String,
    pub slug: String,
    pub html: String,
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

/// Shop shipping quote request passed to `shipping:quote` plugins (all money in integer `i64`).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ShippingQuoteRequest {
    pub destination_address: String,
    #[serde(default)]
    pub province: String,
    #[serde(default)]
    pub district: String,
    pub subtotal_amount: i64,
    pub currency: String,
    pub items_count: i64,
    #[serde(default)]
    pub weight_grams: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ShippingQuoteOption {
    pub service_code: String,
    pub label: String,
    /// Non-negative server-side integer shipping fee in minor/base integer currency units.
    pub fee_amount: i64,
    pub estimated_days: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ShippingQuoteResponse {
    pub quotes: Vec<ShippingQuoteOption>,
}

/// Shipment creation payload passed to `shipping:create_shipment` plugins.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ShipmentCreateRequest {
    pub order_number: String,
    pub service_code: String,
    pub recipient_name: String,
    pub recipient_phone: String,
    pub destination_address: String,
    #[serde(default)]
    pub province: String,
    pub cod_amount: i64,
    pub total_amount: i64,
    pub currency: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ShipmentCreateResponse {
    pub tracking_code: String,
    pub carrier_status: String,
    #[serde(default)]
    pub label_url: String,
}

/// Declarative Dashboard widget response payload (rendered safely by trusted React components).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DashboardWidgetPayload {
    /// `metric` | `list` | `status` | `bars`
    pub kind: String,
    #[serde(default)]
    pub value: String,
    #[serde(default)]
    pub subtitle: String,
    #[serde(default)]
    pub tone: String,
    #[serde(default)]
    pub items: Vec<DashboardWidgetItem>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DashboardWidgetItem {
    pub label: String,
    pub value: String,
    #[serde(default)]
    pub percent: Option<u8>,
}

/// Declarative Admin Page document returned by `admin_page` plugins (`ui_mode = "schema"`).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AdminUiDocument {
    pub title: String,
    #[serde(default)]
    pub subtitle: String,
    #[serde(default)]
    pub notice: String,
    #[serde(default)]
    pub components: Vec<Value>,
}

/// Cron job invocation request (`kind = "cron"`).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CronRunRequest {
    pub job_name: String,
    pub triggered_manually: bool,
    pub timestamp: String,
}

/// Custom field validation payload (`kind = "field_type"`, `name = "<key>:validate"`).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FieldValidateRequest {
    pub field_key: String,
    pub field_type_key: String,
    pub value: Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FieldValidateResponse {
    pub valid: bool,
    #[serde(default)]
    pub normalized: Option<Value>,
    #[serde(default)]
    pub error: String,
}

/// Shop payment verification payload passed to `payment:verify` plugins.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PaymentVerifyRequest {
    pub order_number: String,
    pub reference: String,
    pub amount: i64,
    pub currency: String,
}

/// Shop payment verification outcome returned by `payment:verify` plugins.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PaymentVerifyResponse {
    pub verified: bool,
    pub payment_status: String,
    #[serde(default)]
    pub reference: String,
    #[serde(default)]
    pub message: String,
}

/// Shop payment refund payload passed to `payment:refund` plugins.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PaymentRefundRequest {
    pub order_number: String,
    pub reference: String,
    pub amount: i64,
    pub currency: String,
    #[serde(default)]
    pub reason: String,
}

/// Shop payment refund outcome returned by `payment:refund` plugins.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PaymentRefundResponse {
    pub refunded: bool,
    pub payment_status: String,
    #[serde(default)]
    pub refund_reference: String,
    #[serde(default)]
    pub message: String,
}

/// Structured request payload passed into `kind = "api"` (`/api/v1/ext/<slug>/*`) invocations.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginApiRequest {
    pub method: String,
    pub path: String,
    #[serde(default)]
    pub query: BTreeMap<String, String>,
    #[serde(default)]
    pub body: Value,
    #[serde(default)]
    pub actor_user_id: Option<String>,
    #[serde(default)]
    pub actor_username: Option<String>,
    #[serde(default)]
    pub actor_roles: Vec<String>,
}
