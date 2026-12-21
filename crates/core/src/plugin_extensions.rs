use crate::cms_models::MenuItemNode;
use crate::db::DbPool;
use crate::error::CoreError;
use crate::plugins_repo::PluginRecord;
use crate::webhooks::is_forbidden_ssrf_ip;
use crate::AppContext;
use chrono::{DateTime, Duration, Utc};
use ferrous_cms_plugin_host::{
    validate_plugin_http_request, PluginExecutionOutput, PluginHttpExecutor,
    MAX_PLUGIN_HTTP_RESP_BODY_BYTES, PLUGIN_HTTP_TIMEOUT_SECS,
};
use ferrous_cms_plugin_sdk::{
    AdminUiDocument, ContentRenderFilterPayload, CronRunRequest, DashboardWidgetPayload,
    FieldValidateRequest, FieldValidateResponse, PaymentRefundRequest, PaymentRefundResponse,
    PaymentVerifyRequest, PaymentVerifyResponse, PluginAdminPageDef, PluginApiRequest,
    PluginApiRouteDef, PluginCronJobDef, PluginDashboardWidgetDef, PluginFieldTypeDef,
    PluginHttpRequest, PluginHttpResponse, ShipmentCreateRequest, ShipmentCreateResponse,
    ShippingQuoteRequest, ShippingQuoteResponse,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sqlx::Row;
use std::collections::BTreeMap;
use std::net::SocketAddr;
use std::path::{Component, Path, PathBuf};
use std::time::{Duration as StdDuration, Instant};
use tokio::net::lookup_host;
use url::Url;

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
// 1. DNS-Pinned, HTTPS-Only, Exact-Allowlist SSRF-Guarded Plugin HTTP Executor
// ============================================================================

/// Executes guest `ferrous_host::http_request` calls using Tokio's handle inside `spawn_blocking`:
/// - Strictly enforces HTTPS-only + exact host allowlist (no wildcards)
/// - Resolves DNS and rejects ANY private/loopback/CGNAT/link-local/metadata/NAT64/6to4/Teredo IP
/// - Pins the verified public `SocketAddr` list directly into `reqwest` to eliminate DNS rebinding
/// - Disables automatic redirects; manually follows at most 2 redirects ONLY if the redirect
///   target is also HTTPS, inside the exact approved allowlist, and resolves strictly to public IPs
/// - Enforces hard timeout (`<= 5s`) and streaming body cap (`<= 256 KiB`)
#[derive(Debug)]
pub struct SsrfGuardedPluginHttpExecutor {
    handle: tokio::runtime::Handle,
}

impl SsrfGuardedPluginHttpExecutor {
    pub fn new(handle: tokio::runtime::Handle) -> Self {
        Self { handle }
    }
}

async fn resolve_public_socket_addrs(url: &Url) -> Result<(String, Vec<SocketAddr>), String> {
    let host = url
        .host_str()
        .ok_or_else(|| "missing host".to_string())?
        .to_ascii_lowercase();
    let port = url.port_or_known_default().unwrap_or(443);
    let addrs: Vec<SocketAddr> = lookup_host((host.as_str(), port))
        .await
        .map_err(|_| format!("failed to resolve host '{host}'"))?
        .collect();
    if addrs.is_empty() {
        return Err(format!("DNS returned no addresses for '{host}'"));
    }
    for addr in &addrs {
        if is_forbidden_ssrf_ip(addr.ip()) {
            return Err(format!(
                "blocked outbound request: host '{host}' resolved to non-public IP (SSRF guard)"
            ));
        }
    }
    Ok((host, addrs))
}

async fn execute_ssrf_guarded_http_async(
    req: &PluginHttpRequest,
    allowlist: &[String],
) -> Result<PluginHttpResponse, String> {
    let mut current_url = validate_plugin_http_request(req, allowlist)?;
    let mut current_method = req
        .method
        .trim()
        .to_ascii_uppercase()
        .parse::<reqwest::Method>()
        .map_err(|_| "invalid HTTP method".to_string())?;
    let mut send_body = !req.body.is_empty();

    for redirect_hop in 0..=2_u8 {
        let (host, pinned_addrs) = resolve_public_socket_addrs(&current_url).await?;
        let client = reqwest::Client::builder()
            .timeout(StdDuration::from_secs(PLUGIN_HTTP_TIMEOUT_SECS))
            .connect_timeout(StdDuration::from_secs(3))
            .redirect(reqwest::redirect::Policy::none())
            .user_agent(concat!("FerrousCMS-PluginHost/", env!("CARGO_PKG_VERSION")))
            .resolve_to_addrs(&host, &pinned_addrs)
            .build()
            .map_err(|e| format!("build http client failed: {e}"))?;

        let mut builder = client.request(current_method.clone(), current_url.clone());
        for (k, v) in &req.headers {
            if let (Ok(hn), Ok(hv)) = (
                reqwest::header::HeaderName::from_bytes(k.trim().as_bytes()),
                reqwest::header::HeaderValue::from_str(v),
            ) {
                builder = builder.header(hn, hv);
            }
        }
        if send_body {
            builder = builder.body(req.body.clone());
        }

        let mut resp = builder
            .send()
            .await
            .map_err(|e| format!("upstream request failed: {e}"))?;

        let status = resp.status();
        if status.is_redirection() {
            if redirect_hop >= 2 {
                return Err("too many redirects on outbound plugin HTTP request".to_string());
            }
            let loc = resp
                .headers()
                .get(reqwest::header::LOCATION)
                .and_then(|v| v.to_str().ok())
                .ok_or_else(|| "redirect missing Location header".to_string())?;
            let next_url = current_url
                .join(loc)
                .map_err(|_| "invalid redirect URL".to_string())?;
            let next_probe = PluginHttpRequest {
                method: "GET".to_string(),
                url: next_url.to_string(),
                headers: BTreeMap::new(),
                body: String::new(),
            };
            // Re-validate redirect target against HTTPS-only + exact allowlist BEFORE resolving DNS!
            current_url = validate_plugin_http_request(&next_probe, allowlist)?;
            if status.as_u16() == 303 {
                current_method = reqwest::Method::GET;
                send_body = false;
            }
            continue;
        }

        if let Some(cl) = resp.content_length() {
            if cl > u64::try_from(MAX_PLUGIN_HTTP_RESP_BODY_BYTES).unwrap_or(u64::MAX) {
                return Err("upstream response exceeds 256 KiB limit".to_string());
            }
        }

        let mut buf = Vec::new();
        while let Some(chunk) = resp
            .chunk()
            .await
            .map_err(|e| format!("reading upstream body failed: {e}"))?
        {
            if buf.len().saturating_add(chunk.len()) > MAX_PLUGIN_HTTP_RESP_BODY_BYTES {
                return Err("upstream response exceeds 256 KiB limit".to_string());
            }
            buf.extend_from_slice(&chunk);
        }

        return Ok(PluginHttpResponse {
            status: status.as_u16(),
            body: String::from_utf8_lossy(&buf).into_owned(),
        });
    }

    Err("redirect loop aborted".to_string())
}

impl PluginHttpExecutor for SsrfGuardedPluginHttpExecutor {
    fn execute(
        &self,
        req: &PluginHttpRequest,
        allowlist: &[String],
    ) -> Result<PluginHttpResponse, String> {
        self.handle
            .block_on(execute_ssrf_guarded_http_async(req, allowlist))
    }
}

// ============================================================================
// 2. Plugin Cron Runs Repository (SQLite + PostgreSQL)
// ============================================================================

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginCronRunRecord {
    pub plugin_id: String,
    pub plugin_slug: String,
    pub plugin_name: String,
    pub job_name: String,
    pub interval_seconds: i64,
    pub last_run_at: Option<DateTime<Utc>>,
    pub next_run_at: DateTime<Utc>,
    pub last_status: String,
    pub last_duration_ms: i64,
    pub last_error: String,
}

impl DbPool {
    /// Synchronizes approved `cron_jobs` for a plugin into `plugin_cron_runs`.
    pub async fn sync_plugin_cron_jobs(
        &self,
        plugin_id: &str,
        jobs: &[PluginCronJobDef],
    ) -> Result<(), CoreError> {
        let now = Utc::now();
        let keep_names: Vec<&str> = jobs.iter().map(|j| j.name.as_str()).collect();

        match self {
            Self::Sqlite(pool) => {
                let existing: Vec<(String,)> =
                    sqlx::query_as("SELECT job_name FROM plugin_cron_runs WHERE plugin_id = ?1")
                        .bind(plugin_id)
                        .fetch_all(pool)
                        .await?;
                for (name,) in existing {
                    if !keep_names.contains(&name.as_str()) {
                        sqlx::query(
                            "DELETE FROM plugin_cron_runs WHERE plugin_id = ?1 AND job_name = ?2",
                        )
                        .bind(plugin_id)
                        .bind(&name)
                        .execute(pool)
                        .await?;
                    }
                }
                for job in jobs {
                    let secs = i64::try_from(job.interval_seconds)
                        .unwrap_or(300)
                        .clamp(60, 86_400);
                    let next_run = (now + Duration::seconds(secs)).to_rfc3339();
                    sqlx::query(
                        "INSERT INTO plugin_cron_runs
                            (plugin_id, job_name, interval_seconds, last_run_at, next_run_at,
                             last_status, last_duration_ms, last_error)
                         VALUES (?1, ?2, ?3, NULL, ?4, 'pending', 0, '')
                         ON CONFLICT(plugin_id, job_name) DO UPDATE SET
                            interval_seconds = excluded.interval_seconds",
                    )
                    .bind(plugin_id)
                    .bind(&job.name)
                    .bind(secs)
                    .bind(&next_run)
                    .execute(pool)
                    .await?;
                }
            }
            Self::Postgres(pool) => {
                let existing: Vec<(String,)> =
                    sqlx::query_as("SELECT job_name FROM plugin_cron_runs WHERE plugin_id = $1")
                        .bind(plugin_id)
                        .fetch_all(pool)
                        .await?;
                for (name,) in existing {
                    if !keep_names.contains(&name.as_str()) {
                        sqlx::query(
                            "DELETE FROM plugin_cron_runs WHERE plugin_id = $1 AND job_name = $2",
                        )
                        .bind(plugin_id)
                        .bind(&name)
                        .execute(pool)
                        .await?;
                    }
                }
                for job in jobs {
                    let secs = i64::try_from(job.interval_seconds)
                        .unwrap_or(300)
                        .clamp(60, 86_400);
                    let next_run = now + Duration::seconds(secs);
                    sqlx::query(
                        "INSERT INTO plugin_cron_runs
                            (plugin_id, job_name, interval_seconds, last_run_at, next_run_at,
                             last_status, last_duration_ms, last_error)
                         VALUES ($1, $2, $3, NULL, $4, 'pending', 0, '')
                         ON CONFLICT(plugin_id, job_name) DO UPDATE SET
                            interval_seconds = EXCLUDED.interval_seconds",
                    )
                    .bind(plugin_id)
                    .bind(&job.name)
                    .bind(secs)
                    .bind(next_run)
                    .execute(pool)
                    .await?;
                }
            }
        }
        Ok(())
    }

    pub async fn list_plugin_cron_runs(
        &self,
        slug_filter: Option<&str>,
    ) -> Result<Vec<PluginCronRunRecord>, CoreError> {
        let slug_norm = slug_filter.map(|s| s.trim().to_ascii_lowercase());
        match self {
            Self::Sqlite(pool) => {
                let rows = sqlx::query(
                    "SELECT c.plugin_id, p.slug AS plugin_slug, p.name AS plugin_name,
                            c.job_name, c.interval_seconds, c.last_run_at, c.next_run_at,
                            c.last_status, c.last_duration_ms, c.last_error
                     FROM plugin_cron_runs c
                     INNER JOIN plugins p ON p.id = c.plugin_id
                     WHERE (?1 IS NULL OR p.slug = ?1)
                     ORDER BY p.slug ASC, c.job_name ASC",
                )
                .bind(slug_norm.as_deref())
                .fetch_all(pool)
                .await?;
                Ok(rows
                    .iter()
                    .map(|r| PluginCronRunRecord {
                        plugin_id: r.try_get("plugin_id").unwrap_or_default(),
                        plugin_slug: r.try_get("plugin_slug").unwrap_or_default(),
                        plugin_name: r.try_get("plugin_name").unwrap_or_default(),
                        job_name: r.try_get("job_name").unwrap_or_default(),
                        interval_seconds: r.try_get("interval_seconds").unwrap_or(60),
                        last_run_at: parse_opt_dt(r.try_get("last_run_at").ok().flatten()),
                        next_run_at: parse_dt(
                            &r.try_get::<String, _>("next_run_at").unwrap_or_default(),
                        ),
                        last_status: r
                            .try_get("last_status")
                            .unwrap_or_else(|_| "pending".into()),
                        last_duration_ms: r.try_get("last_duration_ms").unwrap_or(0),
                        last_error: r.try_get("last_error").unwrap_or_default(),
                    })
                    .collect())
            }
            Self::Postgres(pool) => {
                let rows = sqlx::query(
                    "SELECT c.plugin_id, p.slug AS plugin_slug, p.name AS plugin_name,
                            c.job_name, c.interval_seconds, c.last_run_at, c.next_run_at,
                            c.last_status, c.last_duration_ms, c.last_error
                     FROM plugin_cron_runs c
                     INNER JOIN plugins p ON p.id = c.plugin_id
                     WHERE ($1::TEXT IS NULL OR p.slug = $1)
                     ORDER BY p.slug ASC, c.job_name ASC",
                )
                .bind(slug_norm.as_deref())
                .fetch_all(pool)
                .await?;
                Ok(rows
                    .iter()
                    .map(|r| PluginCronRunRecord {
                        plugin_id: r.try_get("plugin_id").unwrap_or_default(),
                        plugin_slug: r.try_get("plugin_slug").unwrap_or_default(),
                        plugin_name: r.try_get("plugin_name").unwrap_or_default(),
                        job_name: r.try_get("job_name").unwrap_or_default(),
                        interval_seconds: r.try_get("interval_seconds").unwrap_or(60),
                        last_run_at: r.try_get("last_run_at").ok().flatten(),
                        next_run_at: r.try_get("next_run_at").unwrap_or_else(|_| Utc::now()),
                        last_status: r
                            .try_get("last_status")
                            .unwrap_or_else(|_| "pending".into()),
                        last_duration_ms: r.try_get("last_duration_ms").unwrap_or(0),
                        last_error: r.try_get("last_error").unwrap_or_default(),
                    })
                    .collect())
            }
        }
    }

    pub async fn list_due_plugin_cron_runs(&self) -> Result<Vec<PluginCronRunRecord>, CoreError> {
        let now = Utc::now();
        match self {
            Self::Sqlite(pool) => {
                let rows = sqlx::query(
                    "SELECT c.plugin_id, p.slug AS plugin_slug, p.name AS plugin_name,
                            c.job_name, c.interval_seconds, c.last_run_at, c.next_run_at,
                            c.last_status, c.last_duration_ms, c.last_error
                     FROM plugin_cron_runs c
                     INNER JOIN plugins p ON p.id = c.plugin_id
                     WHERE p.status = 'active' AND c.next_run_at <= ?1
                     ORDER BY c.next_run_at ASC
                     LIMIT 32",
                )
                .bind(now.to_rfc3339())
                .fetch_all(pool)
                .await?;
                Ok(rows
                    .iter()
                    .map(|r| PluginCronRunRecord {
                        plugin_id: r.try_get("plugin_id").unwrap_or_default(),
                        plugin_slug: r.try_get("plugin_slug").unwrap_or_default(),
                        plugin_name: r.try_get("plugin_name").unwrap_or_default(),
                        job_name: r.try_get("job_name").unwrap_or_default(),
                        interval_seconds: r.try_get("interval_seconds").unwrap_or(60),
                        last_run_at: parse_opt_dt(r.try_get("last_run_at").ok().flatten()),
                        next_run_at: parse_dt(
                            &r.try_get::<String, _>("next_run_at").unwrap_or_default(),
                        ),
                        last_status: r
                            .try_get("last_status")
                            .unwrap_or_else(|_| "pending".into()),
                        last_duration_ms: r.try_get("last_duration_ms").unwrap_or(0),
                        last_error: r.try_get("last_error").unwrap_or_default(),
                    })
                    .collect())
            }
            Self::Postgres(pool) => {
                let rows = sqlx::query(
                    "SELECT c.plugin_id, p.slug AS plugin_slug, p.name AS plugin_name,
                            c.job_name, c.interval_seconds, c.last_run_at, c.next_run_at,
                            c.last_status, c.last_duration_ms, c.last_error
                     FROM plugin_cron_runs c
                     INNER JOIN plugins p ON p.id = c.plugin_id
                     WHERE p.status = 'active' AND c.next_run_at <= $1
                     ORDER BY c.next_run_at ASC
                     LIMIT 32",
                )
                .bind(now)
                .fetch_all(pool)
                .await?;
                Ok(rows
                    .iter()
                    .map(|r| PluginCronRunRecord {
                        plugin_id: r.try_get("plugin_id").unwrap_or_default(),
                        plugin_slug: r.try_get("plugin_slug").unwrap_or_default(),
                        plugin_name: r.try_get("plugin_name").unwrap_or_default(),
                        job_name: r.try_get("job_name").unwrap_or_default(),
                        interval_seconds: r.try_get("interval_seconds").unwrap_or(60),
                        last_run_at: r.try_get("last_run_at").ok().flatten(),
                        next_run_at: r.try_get("next_run_at").unwrap_or_else(|_| Utc::now()),
                        last_status: r
                            .try_get("last_status")
                            .unwrap_or_else(|_| "pending".into()),
                        last_duration_ms: r.try_get("last_duration_ms").unwrap_or(0),
                        last_error: r.try_get("last_error").unwrap_or_default(),
                    })
                    .collect())
            }
        }
    }

    pub async fn record_plugin_cron_run(
        &self,
        plugin_id: &str,
        job_name: &str,
        interval_seconds: i64,
        status: &str,
        duration_ms: i64,
        last_error: &str,
    ) -> Result<(), CoreError> {
        let now = Utc::now();
        let next_run = now + Duration::seconds(interval_seconds.clamp(60, 86_400));
        let clean_err: String = last_error.chars().take(400).collect();
        match self {
            Self::Sqlite(pool) => {
                sqlx::query(
                    "INSERT INTO plugin_cron_runs
                        (plugin_id, job_name, interval_seconds, last_run_at, next_run_at,
                         last_status, last_duration_ms, last_error)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
                     ON CONFLICT(plugin_id, job_name) DO UPDATE SET
                        interval_seconds = excluded.interval_seconds,
                        last_run_at = excluded.last_run_at,
                        next_run_at = excluded.next_run_at,
                        last_status = excluded.last_status,
                        last_duration_ms = excluded.last_duration_ms,
                        last_error = excluded.last_error",
                )
                .bind(plugin_id)
                .bind(job_name)
                .bind(interval_seconds.clamp(60, 86_400))
                .bind(now.to_rfc3339())
                .bind(next_run.to_rfc3339())
                .bind(status)
                .bind(duration_ms.max(0))
                .bind(&clean_err)
                .execute(pool)
                .await?;
            }
            Self::Postgres(pool) => {
                sqlx::query(
                    "INSERT INTO plugin_cron_runs
                        (plugin_id, job_name, interval_seconds, last_run_at, next_run_at,
                         last_status, last_duration_ms, last_error)
                     VALUES ($1, $2, $3, $4, $5, $6, $7, $8)
                     ON CONFLICT(plugin_id, job_name) DO UPDATE SET
                        interval_seconds = EXCLUDED.interval_seconds,
                        last_run_at = EXCLUDED.last_run_at,
                        next_run_at = EXCLUDED.next_run_at,
                        last_status = EXCLUDED.last_status,
                        last_duration_ms = EXCLUDED.last_duration_ms,
                        last_error = EXCLUDED.last_error",
                )
                .bind(plugin_id)
                .bind(job_name)
                .bind(interval_seconds.clamp(60, 86_400))
                .bind(now)
                .bind(next_run)
                .bind(status)
                .bind(duration_ms.max(0))
                .bind(&clean_err)
                .execute(pool)
                .await?;
            }
        }
        Ok(())
    }
}

// ============================================================================
// 3. Full Phase E3 Capability & Runtime Invocation DTOs
// ============================================================================

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ActivePluginBlockInfo {
    pub plugin_slug: String,
    pub plugin_name: String,
    pub block_kind: String,
    pub label_vi: String,
    pub label_en: String,
    pub category: String,
    pub icon: String,
    pub props_schema: Vec<ferrous_cms_plugin_sdk::PluginSettingField>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ActivePaymentGatewayInfo {
    pub plugin_slug: String,
    pub plugin_name: String,
    pub dev_only: bool,
    pub supports_verify: bool,
    pub supports_refund: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ActiveShippingProviderInfo {
    pub plugin_slug: String,
    pub plugin_name: String,
    pub supports_shipment: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ActiveFieldTypeInfo {
    pub plugin_slug: String,
    pub plugin_name: String,
    pub def: PluginFieldTypeDef,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ActiveAdminPageInfo {
    pub plugin_slug: String,
    pub plugin_name: String,
    pub page: PluginAdminPageDef,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ActiveDashboardWidgetInfo {
    pub plugin_slug: String,
    pub plugin_name: String,
    pub widget: PluginDashboardWidgetDef,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RenderedDashboardWidget {
    pub plugin_slug: String,
    pub plugin_name: String,
    pub key: String,
    pub title_vi: String,
    pub title_en: String,
    pub size: String,
    pub ok: bool,
    pub payload: Option<DashboardWidgetPayload>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FullPluginCapabilities {
    pub blocks: Vec<ActivePluginBlockInfo>,
    pub payment_gateways: Vec<ActivePaymentGatewayInfo>,
    pub shipping_providers: Vec<ActiveShippingProviderInfo>,
    pub field_types: Vec<ActiveFieldTypeInfo>,
    pub admin_pages: Vec<ActiveAdminPageInfo>,
    pub dashboard_widgets: Vec<ActiveDashboardWidgetInfo>,
}

/// Unified shipping quote option returned to public storefront & checkout (built-in or plugin).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ShippingQuoteEntry {
    pub provider: String,
    pub provider_name: String,
    pub service_code: String,
    pub label: String,
    pub fee_amount: i64,
    pub estimated_days: String,
}

fn api_route_pattern_matches(pattern: &str, full_path: &str) -> bool {
    if let Some(prefix) = pattern.strip_suffix("/*") {
        full_path == prefix || full_path.starts_with(&format!("{prefix}/"))
    } else {
        pattern == full_path
    }
}

fn validate_safe_rel_asset_path(rel: &str) -> Result<PathBuf, CoreError> {
    let trimmed = rel.trim().trim_start_matches('/');
    if trimmed.is_empty() || trimmed.len() > 200 || trimmed.contains('\\') || trimmed.contains('\0')
    {
        return Err(CoreError::Validation("invalid iframe asset path".into()));
    }
    let p = Path::new(trimmed);
    let mut clean = PathBuf::new();
    for comp in p.components() {
        match comp {
            Component::Normal(seg) => {
                let s = seg.to_string_lossy();
                if s.starts_with('.') {
                    return Err(CoreError::Forbidden(
                        "hidden files are not accessible in plugin admin_ui".into(),
                    ));
                }
                clean.push(seg);
            }
            _ => {
                return Err(CoreError::Forbidden(
                    "path traversal blocked in plugin admin_ui".into(),
                ));
            }
        }
    }
    if clean.as_os_str().is_empty() {
        return Err(CoreError::Validation("empty iframe asset path".into()));
    }
    Ok(clean)
}

impl AppContext {
    // ------------------------------------------------------------------------
    // Capabilities Discovery
    // ------------------------------------------------------------------------

    pub async fn get_full_plugin_capabilities(&self) -> Result<FullPluginCapabilities, CoreError> {
        let plugins = self.db.list_plugins().await?;
        let mut blocks = Vec::new();
        let mut payment_gateways = Vec::new();
        let mut shipping_providers = Vec::new();
        let mut field_types = Vec::new();
        let mut admin_pages = Vec::new();
        let mut dashboard_widgets = Vec::new();

        for p in plugins {
            if p.status != "active" {
                continue;
            }
            let mut seen_block_keys = Vec::new();
            for def in &p.approved_permissions.block_defs {
                seen_block_keys.push(def.key.clone());
                blocks.push(ActivePluginBlockInfo {
                    plugin_slug: p.slug.clone(),
                    plugin_name: p.name.clone(),
                    block_kind: def.key.clone(),
                    label_vi: if def.label_vi.is_empty() {
                        def.key.clone()
                    } else {
                        def.label_vi.clone()
                    },
                    label_en: if def.label_en.is_empty() {
                        def.key.clone()
                    } else {
                        def.label_en.clone()
                    },
                    category: def.category.clone(),
                    icon: def.icon.clone(),
                    props_schema: def.props_schema.clone(),
                });
            }
            for blk in &p.approved_permissions.blocks {
                if !seen_block_keys.contains(blk) {
                    blocks.push(ActivePluginBlockInfo {
                        plugin_slug: p.slug.clone(),
                        plugin_name: p.name.clone(),
                        block_kind: blk.clone(),
                        label_vi: blk.clone(),
                        label_en: blk.clone(),
                        category: "plugin".to_string(),
                        icon: "puzzle".to_string(),
                        props_schema: Vec::new(),
                    });
                }
            }
            if p.approved_permissions
                .hooks
                .iter()
                .any(|h| h == "payment:charge")
            {
                payment_gateways.push(ActivePaymentGatewayInfo {
                    plugin_slug: p.slug.clone(),
                    plugin_name: p.name.clone(),
                    dev_only: p.dev_only,
                    supports_verify: p
                        .approved_permissions
                        .hooks
                        .iter()
                        .any(|h| h == "payment:verify"),
                    supports_refund: p
                        .approved_permissions
                        .hooks
                        .iter()
                        .any(|h| h == "payment:refund"),
                });
            }
            if p.approved_permissions
                .hooks
                .iter()
                .any(|h| h == "shipping:quote")
            {
                shipping_providers.push(ActiveShippingProviderInfo {
                    plugin_slug: p.slug.clone(),
                    plugin_name: p.name.clone(),
                    supports_shipment: p
                        .approved_permissions
                        .hooks
                        .iter()
                        .any(|h| h == "shipping:create_shipment"),
                });
            }
            for ft in &p.approved_permissions.field_types {
                field_types.push(ActiveFieldTypeInfo {
                    plugin_slug: p.slug.clone(),
                    plugin_name: p.name.clone(),
                    def: ft.clone(),
                });
            }
            for page in &p.approved_permissions.admin_pages {
                if page.ui_mode == "sandbox_iframe" && !p.approved_permissions.admin_iframe {
                    continue;
                }
                admin_pages.push(ActiveAdminPageInfo {
                    plugin_slug: p.slug.clone(),
                    plugin_name: p.name.clone(),
                    page: page.clone(),
                });
            }
            for widget in &p.approved_permissions.dashboard_widgets {
                dashboard_widgets.push(ActiveDashboardWidgetInfo {
                    plugin_slug: p.slug.clone(),
                    plugin_name: p.name.clone(),
                    widget: widget.clone(),
                });
            }
        }

        Ok(FullPluginCapabilities {
            blocks,
            payment_gateways,
            shipping_providers,
            field_types,
            admin_pages,
            dashboard_widgets,
        })
    }

    // ------------------------------------------------------------------------
    // Plugin REST API Routes (/api/v1/ext/{slug}/{*subpath})
    // ------------------------------------------------------------------------

    pub async fn match_plugin_api_route(
        &self,
        slug: &str,
        full_path: &str,
        method: &str,
    ) -> Result<(PluginRecord, PluginApiRouteDef), CoreError> {
        let plugin = self
            .db
            .get_plugin_by_slug(slug)
            .await?
            .ok_or_else(|| CoreError::NotFound(format!("plugin '{slug}' not found")))?;
        if plugin.status != "active" {
            return Err(CoreError::NotFound(format!(
                "plugin '{slug}' is not active"
            )));
        }
        let matched = plugin
            .approved_permissions
            .api_routes
            .iter()
            .find(|r| {
                api_route_pattern_matches(&r.path, full_path)
                    && r.methods.iter().any(|m| m.eq_ignore_ascii_case(method))
            })
            .cloned()
            .ok_or_else(|| {
                CoreError::NotFound(format!(
                    "plugin API route '{method} {full_path}' is not registered or approved"
                ))
            })?;
        Ok((plugin, matched))
    }

    pub async fn invoke_plugin_api_route(
        &self,
        plugin: &PluginRecord,
        req: PluginApiRequest,
        locale: &str,
    ) -> Result<PluginExecutionOutput, CoreError> {
        let path = req.path.clone();
        let payload = serde_json::to_value(req).map_err(|e| CoreError::Internal(e.to_string()))?;
        self.execute_plugin(plugin, "api", &path, payload, locale)
            .await
    }

    // ------------------------------------------------------------------------
    // Content / Entry / Menu Filters
    // ------------------------------------------------------------------------

    /// Runs `filter:content.render` across active plugins and ALWAYS re-sanitizes HTML via `ammonia`.
    pub async fn run_content_render_filters(
        &self,
        mut payload: ContentRenderFilterPayload,
        locale: &str,
    ) -> ContentRenderFilterPayload {
        let Ok(plugins) = self.db.list_plugins().await else {
            return payload;
        };
        for p in plugins {
            if p.status != "active"
                || !p
                    .approved_permissions
                    .hooks
                    .iter()
                    .any(|h| h == "filter:content.render")
            {
                continue;
            }
            let Ok(val) = serde_json::to_value(&payload) else {
                continue;
            };
            if let Ok(out) = self
                .execute_plugin(&p, "hook", "filter:content.render", val, locale)
                .await
            {
                if out.response.ok {
                    if let Ok(mut next) =
                        serde_json::from_value::<ContentRenderFilterPayload>(out.response.payload)
                    {
                        next.html = ammonia::clean(&next.html);
                        payload = next;
                    }
                }
            }
        }
        payload
    }

    /// Runs `filter:entry.before_save` across active plugins. Allows plugins to inspect/augment
    /// `excerpt` and `fields` or reject the save with a clear validation error.
    pub async fn run_entry_before_save_filters(
        &self,
        mut entry_payload: Value,
        locale: &str,
    ) -> Result<Value, CoreError> {
        let Ok(plugins) = self.db.list_plugins().await else {
            return Ok(entry_payload);
        };
        for p in plugins {
            if p.status != "active"
                || !p
                    .approved_permissions
                    .hooks
                    .iter()
                    .any(|h| h == "filter:entry.before_save")
            {
                continue;
            }
            match self
                .execute_plugin(
                    &p,
                    "hook",
                    "filter:entry.before_save",
                    entry_payload.clone(),
                    locale,
                )
                .await
            {
                Ok(out) if out.response.ok => {
                    if out.response.payload.is_object() {
                        entry_payload = out.response.payload;
                    }
                }
                Ok(out) => {
                    let msg = out
                        .response
                        .error
                        .unwrap_or_else(|| format!("entry rejected by plugin '{}'", p.slug));
                    return Err(CoreError::Validation(msg));
                }
                Err(_) => {
                    // Fail-open if a filter plugin crashes (already tracked by circuit breaker)
                }
            }
        }
        Ok(entry_payload)
    }

    /// Runs `filter:menu.items` across active plugins, enforcing `validate_menu_items` on output.
    pub async fn run_menu_items_filters(
        &self,
        location: &str,
        mut items: Vec<MenuItemNode>,
        locale: &str,
    ) -> Vec<MenuItemNode> {
        let Ok(plugins) = self.db.list_plugins().await else {
            return items;
        };
        for p in plugins {
            if p.status != "active"
                || !p
                    .approved_permissions
                    .hooks
                    .iter()
                    .any(|h| h == "filter:menu.items")
            {
                continue;
            }
            let payload = json!({
                "location": location,
                "items": items,
            });
            if let Ok(out) = self
                .execute_plugin(&p, "hook", "filter:menu.items", payload, locale)
                .await
            {
                if out.response.ok {
                    let candidate = out
                        .response
                        .payload
                        .get("items")
                        .cloned()
                        .unwrap_or(out.response.payload);
                    if let Ok(next_items) = serde_json::from_value::<Vec<MenuItemNode>>(candidate) {
                        if crate::cms_models::validate_menu_items(&next_items, 0).is_ok() {
                            items = next_items;
                        }
                    }
                }
            }
        }
        items
    }

    // ------------------------------------------------------------------------
    // Custom Field Type Validation (`custom:<plugin_slug>:<field_key>`)
    // ------------------------------------------------------------------------

    pub async fn validate_plugin_custom_field(
        &self,
        plugin_slug: &str,
        field_type_key: &str,
        field_key: &str,
        value: Value,
        locale: &str,
    ) -> Result<Value, CoreError> {
        let Some(plugin) = self.db.get_plugin_by_slug(plugin_slug).await? else {
            // Plugin uninstalled -> preserve existing value compatibility rather than locking out editors
            return Ok(value);
        };
        if plugin.status != "active"
            || !plugin
                .approved_permissions
                .field_types
                .iter()
                .any(|ft| ft.key == field_type_key)
        {
            return Ok(value);
        }
        let req = FieldValidateRequest {
            field_key: field_key.to_string(),
            field_type_key: field_type_key.to_string(),
            value: value.clone(),
        };
        let payload = serde_json::to_value(req).map_err(|e| CoreError::Internal(e.to_string()))?;
        let hook_name = format!("{field_type_key}:validate");
        match self
            .execute_plugin(&plugin, "field_type", &hook_name, payload, locale)
            .await
        {
            Ok(out) if out.response.ok => {
                let res: FieldValidateResponse = serde_json::from_value(out.response.payload)
                    .map_err(|e| {
                        CoreError::Validation(format!(
                            "invalid field_type validator response from '{plugin_slug}': {e}"
                        ))
                    })?;
                if !res.valid {
                    let msg = if res.error.trim().is_empty() {
                        format!("field '{field_key}' failed validation by plugin '{plugin_slug}'")
                    } else {
                        res.error
                    };
                    return Err(CoreError::Validation(msg));
                }
                Ok(res.normalized.unwrap_or(value))
            }
            Ok(out) => Err(CoreError::Validation(out.response.error.unwrap_or_else(
                || format!("field '{field_key}' rejected by '{plugin_slug}'"),
            ))),
            Err(_) => {
                // Fail-open if field validator plugin traps (fault counted by circuit breaker)
                Ok(value)
            }
        }
    }

    // ------------------------------------------------------------------------
    // Dashboard Widgets & Admin Pages (Schema UI + Sandboxed Iframe Assets)
    // ------------------------------------------------------------------------

    pub async fn list_active_dashboard_widgets(
        &self,
        locale: &str,
    ) -> Result<Vec<RenderedDashboardWidget>, CoreError> {
        let plugins = self.db.list_plugins().await?;
        let mut out = Vec::new();
        for p in plugins {
            if p.status != "active" || p.approved_permissions.dashboard_widgets.is_empty() {
                continue;
            }
            for w in &p.approved_permissions.dashboard_widgets {
                match self
                    .execute_plugin(&p, "dashboard_widget", &w.key, json!({}), locale)
                    .await
                {
                    Ok(exec) if exec.response.ok => {
                        match serde_json::from_value::<DashboardWidgetPayload>(
                            exec.response.payload,
                        ) {
                            Ok(parsed) => out.push(RenderedDashboardWidget {
                                plugin_slug: p.slug.clone(),
                                plugin_name: p.name.clone(),
                                key: w.key.clone(),
                                title_vi: w.title_vi.clone(),
                                title_en: w.title_en.clone(),
                                size: w.size.clone(),
                                ok: true,
                                payload: Some(parsed),
                                error: None,
                            }),
                            Err(e) => out.push(RenderedDashboardWidget {
                                plugin_slug: p.slug.clone(),
                                plugin_name: p.name.clone(),
                                key: w.key.clone(),
                                title_vi: w.title_vi.clone(),
                                title_en: w.title_en.clone(),
                                size: w.size.clone(),
                                ok: false,
                                payload: None,
                                error: Some(format!("invalid widget payload: {e}")),
                            }),
                        }
                    }
                    Ok(exec) => out.push(RenderedDashboardWidget {
                        plugin_slug: p.slug.clone(),
                        plugin_name: p.name.clone(),
                        key: w.key.clone(),
                        title_vi: w.title_vi.clone(),
                        title_en: w.title_en.clone(),
                        size: w.size.clone(),
                        ok: false,
                        payload: None,
                        error: Some(
                            exec.response
                                .error
                                .unwrap_or_else(|| "widget returned failure".into()),
                        ),
                    }),
                    Err(e) => out.push(RenderedDashboardWidget {
                        plugin_slug: p.slug.clone(),
                        plugin_name: p.name.clone(),
                        key: w.key.clone(),
                        title_vi: w.title_vi.clone(),
                        title_en: w.title_en.clone(),
                        size: w.size.clone(),
                        ok: false,
                        payload: None,
                        error: Some(e.to_string()),
                    }),
                }
            }
        }
        Ok(out)
    }

    pub async fn get_active_plugin_admin_page(
        &self,
        slug: &str,
        page_slug: &str,
    ) -> Result<(PluginRecord, PluginAdminPageDef), CoreError> {
        let plugin = self
            .db
            .get_plugin_by_slug(slug)
            .await?
            .ok_or_else(|| CoreError::NotFound(format!("plugin '{slug}' not found")))?;
        if plugin.status != "active" {
            return Err(CoreError::Forbidden(format!(
                "plugin '{slug}' is not active"
            )));
        }
        let page = plugin
            .approved_permissions
            .admin_pages
            .iter()
            .find(|p| p.slug == page_slug)
            .cloned()
            .ok_or_else(|| {
                CoreError::NotFound(format!(
                    "admin page '{page_slug}' is not registered or approved for plugin '{slug}'"
                ))
            })?;
        if page.ui_mode == "sandbox_iframe" && !plugin.approved_permissions.admin_iframe {
            return Err(CoreError::Forbidden(format!(
                "plugin '{slug}' does not have approved admin_iframe permission"
            )));
        }
        Ok((plugin, page))
    }

    pub async fn invoke_plugin_admin_page(
        &self,
        plugin: &PluginRecord,
        page_slug: &str,
        method: &str,
        action_body: Value,
        actor_username: &str,
        locale: &str,
    ) -> Result<AdminUiDocument, CoreError> {
        let payload = json!({
            "method": method,
            "page": page_slug,
            "actor": actor_username,
            "data": action_body,
        });
        let out = self
            .execute_plugin(plugin, "admin_page", page_slug, payload, locale)
            .await?;
        if !out.response.ok {
            return Err(CoreError::Validation(
                out.response
                    .error
                    .unwrap_or_else(|| "plugin admin page action failed".to_string()),
            ));
        }
        serde_json::from_value(out.response.payload)
            .map_err(|e| CoreError::Validation(format!("invalid AdminUiDocument payload: {e}")))
    }

    /// Safely resolves & reads a static asset inside `<data_dir>/plugins/<slug>/admin_ui/`
    /// for plugins with approved `admin_iframe = true`.
    pub async fn resolve_plugin_iframe_asset(
        &self,
        slug: &str,
        rel_path: &str,
    ) -> Result<(Vec<u8>, String), CoreError> {
        let plugin = self
            .db
            .get_plugin_by_slug(slug)
            .await?
            .ok_or_else(|| CoreError::NotFound(format!("plugin '{slug}' not found")))?;
        if plugin.status != "active" || !plugin.approved_permissions.admin_iframe {
            return Err(CoreError::Forbidden(format!(
                "plugin '{slug}' is not active or lacks approved admin_iframe permission"
            )));
        }
        let clean_rel = validate_safe_rel_asset_path(rel_path)?;
        let ext = clean_rel
            .extension()
            .and_then(|s| s.to_str())
            .map(str::to_ascii_lowercase)
            .unwrap_or_default();
        let mime = match ext.as_str() {
            "html" | "htm" => "text/html; charset=utf-8",
            "js" | "mjs" => "application/javascript; charset=utf-8",
            "css" => "text/css; charset=utf-8",
            "json" => "application/json; charset=utf-8",
            "svg" => "image/svg+xml; charset=utf-8",
            "png" => "image/png",
            "jpg" | "jpeg" => "image/jpeg",
            "webp" => "image/webp",
            "woff2" => "font/woff2",
            _ => {
                return Err(CoreError::Forbidden(format!(
                    "disallowed plugin iframe asset extension '.{ext}'"
                )));
            }
        }
        .to_string();

        let base_dir = self.plugins_store_dir().join(&plugin.slug).join("admin_ui");
        let bytes = tokio::task::spawn_blocking(move || -> Result<Vec<u8>, CoreError> {
            let canon_base = std::fs::canonicalize(&base_dir)
                .map_err(|_| CoreError::NotFound("plugin admin_ui directory not found".into()))?;
            let candidate = canon_base.join(&clean_rel);
            let meta = std::fs::symlink_metadata(&candidate)
                .map_err(|_| CoreError::NotFound("plugin iframe asset not found".into()))?;
            if meta.file_type().is_symlink() || !meta.is_file() {
                return Err(CoreError::Forbidden(
                    "symlinks are forbidden in plugin admin_ui".into(),
                ));
            }
            let canon_target = std::fs::canonicalize(&candidate)
                .map_err(|_| CoreError::NotFound("plugin iframe asset not found".into()))?;
            if !canon_target.starts_with(&canon_base) {
                return Err(CoreError::Forbidden(
                    "plugin admin_ui path traversal blocked".into(),
                ));
            }
            if meta.len() > 2 * 1024 * 1024 {
                return Err(CoreError::Validation(
                    "plugin iframe asset exceeds 2 MiB limit".into(),
                ));
            }
            std::fs::read(&canon_target).map_err(CoreError::from)
        })
        .await
        .map_err(|_| CoreError::Internal("read plugin iframe asset worker failed".into()))??;

        Ok((bytes, mime))
    }

    // ------------------------------------------------------------------------
    // Background Cron Scheduler Execution
    // ------------------------------------------------------------------------

    /// Executes all due active plugin cron jobs inside the Wasmtime sandbox and records results.
    pub async fn run_due_plugin_cron_tick(&self) -> Result<usize, CoreError> {
        let due = self.db.list_due_plugin_cron_runs().await?;
        let mut ran = 0usize;
        for job in due {
            if self
                .execute_single_plugin_cron(&job.plugin_slug, &job.job_name, false)
                .await
                .is_ok()
            {
                ran = ran.saturating_add(1);
            }
        }
        Ok(ran)
    }

    pub async fn trigger_plugin_cron_job(
        &self,
        slug: &str,
        job_name: &str,
    ) -> Result<PluginCronRunRecord, CoreError> {
        self.execute_single_plugin_cron(slug, job_name, true)
            .await?;
        let runs = self.db.list_plugin_cron_runs(Some(slug)).await?;
        runs.into_iter()
            .find(|r| r.job_name == job_name)
            .ok_or_else(|| CoreError::NotFound(format!("cron job '{job_name}' not found")))
    }

    async fn execute_single_plugin_cron(
        &self,
        slug: &str,
        job_name: &str,
        triggered_manually: bool,
    ) -> Result<(), CoreError> {
        let plugin = self
            .db
            .get_plugin_by_slug(slug)
            .await?
            .ok_or_else(|| CoreError::NotFound(format!("plugin '{slug}' not found")))?;
        if plugin.status != "active" {
            return Err(CoreError::Forbidden(format!(
                "plugin '{slug}' is not active"
            )));
        }
        let job_def = plugin
            .approved_permissions
            .cron_jobs
            .iter()
            .find(|j| j.name == job_name)
            .ok_or_else(|| {
                CoreError::NotFound(format!(
                    "cron job '{job_name}' is not approved for plugin '{slug}'"
                ))
            })?;
        let interval_secs = i64::try_from(job_def.interval_seconds)
            .unwrap_or(300)
            .clamp(60, 86_400);

        let started = Instant::now();
        let req = CronRunRequest {
            job_name: job_name.to_string(),
            triggered_manually,
            timestamp: Utc::now().to_rfc3339(),
        };
        let payload = serde_json::to_value(req).map_err(|e| CoreError::Internal(e.to_string()))?;
        let exec_res = self
            .execute_plugin(&plugin, "cron", job_name, payload, "vi")
            .await;
        let duration_ms = i64::try_from(started.elapsed().as_millis()).unwrap_or(i64::MAX);

        match exec_res {
            Ok(out) if out.response.ok => {
                self.db
                    .record_plugin_cron_run(
                        &plugin.id,
                        job_name,
                        interval_secs,
                        "ok",
                        duration_ms,
                        "",
                    )
                    .await?;
                Ok(())
            }
            Ok(out) => {
                let err_msg = out
                    .response
                    .error
                    .unwrap_or_else(|| "cron job returned ok=false".to_string());
                self.db
                    .record_plugin_cron_run(
                        &plugin.id,
                        job_name,
                        interval_secs,
                        "error",
                        duration_ms,
                        &err_msg,
                    )
                    .await?;
                Err(CoreError::Validation(err_msg))
            }
            Err(err) => {
                let err_msg = err.to_string();
                self.db
                    .record_plugin_cron_run(
                        &plugin.id,
                        job_name,
                        interval_secs,
                        "error",
                        duration_ms,
                        &err_msg,
                    )
                    .await?;
                Err(err)
            }
        }
    }

    // ------------------------------------------------------------------------
    // Shop Shipping Providers (Fail-Open) & Payment Verify / Refund
    // ------------------------------------------------------------------------

    /// Queries built-in Shop shipping AND every active plugin with approved `shipping:quote`.
    /// **Fail-open guarantee**: failing or misbehaving shipping plugins are skipped cleanly
    /// (while incrementing circuit-breaker faults) so checkout NEVER breaks.
    pub async fn quote_shipping_options(
        &self,
        req: ShippingQuoteRequest,
        locale: &str,
    ) -> Result<Vec<ShippingQuoteEntry>, CoreError> {
        let shop_cfg = self.db.get_shop_config().await?;
        let builtin_fee = if shop_cfg.free_shipping_threshold > 0
            && req.subtotal_amount >= shop_cfg.free_shipping_threshold
        {
            0
        } else {
            shop_cfg.default_shipping_fee.max(0)
        };
        let mut quotes = vec![ShippingQuoteEntry {
            provider: "builtin".to_string(),
            provider_name: if locale == "en" {
                "Store Standard Delivery".to_string()
            } else {
                "Giao hàng tiêu chuẩn".to_string()
            },
            service_code: "standard".to_string(),
            label: if builtin_fee == 0 {
                if locale == "en" {
                    "Standard Shipping (Free)".to_string()
                } else {
                    "Giao tiêu chuẩn (Miễn phí)".to_string()
                }
            } else if locale == "en" {
                "Standard Shipping".to_string()
            } else {
                "Giao hàng tiêu chuẩn".to_string()
            },
            fee_amount: builtin_fee,
            estimated_days: "2-4".to_string(),
        }];

        let plugins = self.db.list_plugins().await.unwrap_or_default();
        let req_payload = serde_json::to_value(&req).unwrap_or(Value::Null);
        for p in plugins {
            if p.status != "active"
                || !p
                    .approved_permissions
                    .hooks
                    .iter()
                    .any(|h| h == "shipping:quote")
            {
                continue;
            }
            let Ok(out) = self
                .execute_plugin(
                    &p,
                    "shipping",
                    "shipping:quote",
                    req_payload.clone(),
                    locale,
                )
                .await
            else {
                continue;
            };
            if !out.response.ok {
                continue;
            }
            if let Ok(parsed) =
                serde_json::from_value::<ShippingQuoteResponse>(out.response.payload)
            {
                for opt in parsed.quotes.into_iter().take(8) {
                    if opt.fee_amount < 0 || opt.service_code.trim().is_empty() {
                        continue;
                    }
                    quotes.push(ShippingQuoteEntry {
                        provider: p.slug.clone(),
                        provider_name: p.name.clone(),
                        service_code: opt.service_code.trim().chars().take(64).collect(),
                        label: opt.label.trim().chars().take(120).collect(),
                        fee_amount: opt.fee_amount,
                        estimated_days: opt.estimated_days.trim().chars().take(40).collect(),
                    });
                }
            }
        }
        Ok(quotes)
    }

    /// Calls `shipping:create_shipment` on an active shipping plugin; fail-open on error.
    pub async fn create_plugin_shipment(
        &self,
        slug: &str,
        req: ShipmentCreateRequest,
        locale: &str,
    ) -> Result<ShipmentCreateResponse, CoreError> {
        let plugin =
            self.db.get_plugin_by_slug(slug).await?.ok_or_else(|| {
                CoreError::NotFound(format!("shipping plugin '{slug}' not found"))
            })?;
        if plugin.status != "active"
            || !plugin
                .approved_permissions
                .hooks
                .iter()
                .any(|h| h == "shipping:create_shipment")
        {
            return Err(CoreError::Forbidden(format!(
                "shipping plugin '{slug}' lacks approved shipping:create_shipment permission"
            )));
        }
        let payload = serde_json::to_value(req).map_err(|e| CoreError::Internal(e.to_string()))?;
        let out = self
            .execute_plugin(
                &plugin,
                "shipping",
                "shipping:create_shipment",
                payload,
                locale,
            )
            .await?;
        if !out.response.ok {
            return Err(CoreError::Validation(
                out.response
                    .error
                    .unwrap_or_else(|| "shipment creation failed".to_string()),
            ));
        }
        serde_json::from_value(out.response.payload)
            .map_err(|e| CoreError::Validation(format!("invalid shipment response: {e}")))
    }

    /// Calls `payment:verify` on an active payment plugin.
    pub async fn verify_payment_plugin(
        &self,
        slug: &str,
        req: PaymentVerifyRequest,
        locale: &str,
    ) -> Result<PaymentVerifyResponse, CoreError> {
        let plugin = self
            .db
            .get_plugin_by_slug(slug)
            .await?
            .ok_or_else(|| CoreError::NotFound(format!("payment plugin '{slug}' not found")))?;
        if plugin.status != "active"
            || !plugin
                .approved_permissions
                .hooks
                .iter()
                .any(|h| h == "payment:verify")
        {
            return Err(CoreError::Forbidden(format!(
                "payment plugin '{slug}' is not active or lacks approved payment:verify permission"
            )));
        }
        let payload = serde_json::to_value(req).map_err(|e| CoreError::Internal(e.to_string()))?;
        let out = self
            .execute_plugin(&plugin, "payment", "payment:verify", payload, locale)
            .await?;
        if !out.response.ok {
            return Err(CoreError::Validation(
                out.response
                    .error
                    .unwrap_or_else(|| "payment verification failed".to_string()),
            ));
        }
        serde_json::from_value(out.response.payload)
            .map_err(|e| CoreError::Validation(format!("invalid payment:verify response: {e}")))
    }

    /// Calls `payment:refund` on an active payment plugin.
    pub async fn refund_payment_plugin(
        &self,
        slug: &str,
        req: PaymentRefundRequest,
        locale: &str,
    ) -> Result<PaymentRefundResponse, CoreError> {
        let plugin = self
            .db
            .get_plugin_by_slug(slug)
            .await?
            .ok_or_else(|| CoreError::NotFound(format!("payment plugin '{slug}' not found")))?;
        if plugin.status != "active"
            || !plugin
                .approved_permissions
                .hooks
                .iter()
                .any(|h| h == "payment:refund")
        {
            return Err(CoreError::Forbidden(format!(
                "payment plugin '{slug}' is not active or lacks approved payment:refund permission"
            )));
        }
        let payload = serde_json::to_value(req).map_err(|e| CoreError::Internal(e.to_string()))?;
        let out = self
            .execute_plugin(&plugin, "payment", "payment:refund", payload, locale)
            .await?;
        if !out.response.ok {
            return Err(CoreError::Validation(
                out.response
                    .error
                    .unwrap_or_else(|| "payment refund failed".to_string()),
            ));
        }
        serde_json::from_value(out.response.payload)
            .map_err(|e| CoreError::Validation(format!("invalid payment:refund response: {e}")))
    }
}
