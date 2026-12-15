use crate::auth::AuthenticatedSession;
use crate::error::ApiError;
use crate::middleware::ClientIp;
use axum::extract::{Query, State};
use axum::Json;
use ferrous_cms_core::models::{
    catalog_modules, AuditLogItem, HealthStatus, ModuleDescriptor, SiteSettings, SystemOverview,
};
use ferrous_cms_core::AppContext;
use serde::{Deserialize, Serialize};
use serde_json::json;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SettingsResponse {
    pub settings: SiteSettings,
    pub modules: Vec<ModuleDescriptor>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateSettingsRequest {
    pub site_title: String,
    #[serde(default)]
    pub site_tagline: String,
    pub public_url: String,
    pub default_locale: String,
    pub enabled_locales: Vec<String>,
    pub active_modules: Vec<String>,
    #[serde(default)]
    pub active_theme: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AuditQuery {
    pub action: Option<String>,
    pub limit: Option<i64>,
    pub offset: Option<i64>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AuditListResponse {
    pub items: Vec<AuditLogItem>,
    pub total: i64,
    pub limit: i64,
    pub offset: i64,
}

pub async fn get_health(State(ctx): State<AppContext>) -> Result<Json<HealthStatus>, ApiError> {
    let status = ctx.health_status().await?;
    Ok(Json(status))
}

pub async fn get_overview(
    State(ctx): State<AppContext>,
    auth: AuthenticatedSession,
) -> Result<Json<SystemOverview>, ApiError> {
    auth.require_permission("dashboard.read")?;
    let ov = ctx
        .db
        .get_system_overview(&ctx.config.public_url, ctx.uptime_seconds())
        .await?;
    Ok(Json(ov))
}

pub async fn get_settings(
    State(ctx): State<AppContext>,
    auth: AuthenticatedSession,
) -> Result<Json<SettingsResponse>, ApiError> {
    auth.require_any_permission(&["settings.read", "settings.write"])?;
    let settings = ctx.db.get_site_settings(&ctx.config.public_url).await?;
    let modules = catalog_modules(&settings.active_modules);
    Ok(Json(SettingsResponse { settings, modules }))
}

pub async fn put_settings(
    State(ctx): State<AppContext>,
    auth: AuthenticatedSession,
    ClientIp(ip): ClientIp,
    Json(req): Json<UpdateSettingsRequest>,
) -> Result<Json<SettingsResponse>, ApiError> {
    auth.require_permission("settings.write")?;
    let saved = ctx
        .db
        .save_site_settings(
            SiteSettings {
                site_title: req.site_title,
                site_tagline: req.site_tagline,
                public_url: req.public_url,
                default_locale: req.default_locale,
                enabled_locales: req.enabled_locales,
                active_modules: req.active_modules,
                active_theme: req.active_theme,
                installed_at: None,
            },
            Some(&auth.user.id),
        )
        .await?;

    ctx.db
        .append_audit_log(
            Some(&auth.user.id),
            &auth.user.username,
            &ip,
            "settings.updated",
            "site",
            "site.core",
            json!({
                "siteTitle": saved.site_title,
                "defaultLocale": saved.default_locale,
                "activeModules": saved.active_modules,
                "activeTheme": saved.active_theme,
            }),
        )
        .await?;

    let modules = catalog_modules(&saved.active_modules);
    Ok(Json(SettingsResponse {
        settings: saved,
        modules,
    }))
}

pub async fn list_audit_logs(
    State(ctx): State<AppContext>,
    auth: AuthenticatedSession,
    Query(q): Query<AuditQuery>,
) -> Result<Json<AuditListResponse>, ApiError> {
    auth.require_permission("audit.read")?;
    let limit = q.limit.unwrap_or(50).clamp(1, 200);
    let offset = q.offset.unwrap_or(0).max(0);
    let (items, total) = ctx
        .db
        .list_audit_logs(q.action.as_deref(), limit, offset)
        .await?;
    Ok(Json(AuditListResponse {
        items,
        total,
        limit,
        offset,
    }))
}

pub async fn list_json_schemas() -> Json<serde_json::Value> {
    let names = ferrous_cms_core::ferrous_cms_extension_spec::schemas::SCHEMA_NAMES;
    let items: Vec<serde_json::Value> = names
        .iter()
        .map(|n| {
            json!({
                "name": n,
                "url": format!("/api/v1/schemas/{n}")
            })
        })
        .collect();
    Json(json!({
        "specVersion": ferrous_cms_core::ferrous_cms_extension_spec::EXTENSION_SPEC_VERSION,
        "schemas": items
    }))
}

pub async fn get_json_schema_doc(
    axum::extract::Path(name): axum::extract::Path<String>,
) -> Result<axum::response::Response, ApiError> {
    let raw = ferrous_cms_core::ferrous_cms_extension_spec::schemas::get_json_schema(&name)
        .ok_or_else(|| {
            ApiError::from(ferrous_cms_core::error::CoreError::NotFound(format!(
                "JSON schema '{name}' not found"
            )))
        })?;
    let mut resp = axum::response::Response::new(axum::body::Body::from(raw));
    resp.headers_mut().insert(
        axum::http::header::CONTENT_TYPE,
        axum::http::HeaderValue::from_static("application/schema+json; charset=utf-8"),
    );
    resp.headers_mut().insert(
        axum::http::header::CACHE_CONTROL,
        axum::http::HeaderValue::from_static("public, max-age=3600"),
    );
    Ok(resp)
}
