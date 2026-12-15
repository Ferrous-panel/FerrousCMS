use crate::auth::AuthenticatedSession;
use crate::error::ApiError;
use crate::middleware::ClientIp;
use axum::extract::{Multipart, Path, State};
use axum::http::StatusCode;
use axum::Json;
use ferrous_cms_core::error::CoreError;
use ferrous_cms_core::ferrous_cms_plugin_host::{list_bundled_plugins, BundledPluginSummary};
use ferrous_cms_core::ferrous_cms_plugin_sdk::PluginPermissions;
use ferrous_cms_core::plugins_repo::PluginRecord;
use ferrous_cms_core::AppContext;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginsListResponse {
    pub installed: Vec<PluginRecord>,
    pub bundled: Vec<BundledPluginSummary>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ApprovePluginRequest {
    pub approved_permissions: Option<PluginPermissions>,
    #[serde(default)]
    pub confirm_dev_only: bool,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdatePluginSettingsRequest {
    pub settings: Value,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginBlockCapability {
    pub plugin_slug: String,
    pub block_kind: String,
    pub plugin_name: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginPaymentGateway {
    pub plugin_slug: String,
    pub plugin_name: String,
    pub dev_only: bool,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginCapabilitiesResponse {
    pub blocks: Vec<PluginBlockCapability>,
    pub payment_gateways: Vec<PluginPaymentGateway>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginOkResponse {
    pub ok: bool,
}

/// Ensures an admin approval payload can NEVER exceed what the plugin manifest requested.
pub(crate) fn clamp_permissions(
    requested: &PluginPermissions,
    chosen: &PluginPermissions,
) -> PluginPermissions {
    let admin_iframe = requested.admin_iframe && chosen.admin_iframe;
    PluginPermissions {
        kv_storage: requested.kv_storage && chosen.kv_storage,
        routes: chosen
            .routes
            .iter()
            .filter(|r| requested.routes.contains(*r))
            .cloned()
            .collect(),
        api_routes: chosen
            .api_routes
            .iter()
            .filter(|ar| requested.api_routes.iter().any(|r| r.path == ar.path))
            .cloned()
            .collect(),
        hooks: chosen
            .hooks
            .iter()
            .filter(|h| requested.hooks.contains(*h))
            .cloned()
            .collect(),
        blocks: chosen
            .blocks
            .iter()
            .filter(|b| requested.blocks.contains(*b))
            .cloned()
            .collect(),
        block_defs: chosen
            .block_defs
            .iter()
            .filter(|bd| requested.block_defs.iter().any(|r| r.key == bd.key))
            .cloned()
            .collect(),
        content_types: chosen
            .content_types
            .iter()
            .filter(|ct| requested.content_types.iter().any(|r| r.slug == ct.slug))
            .cloned()
            .collect(),
        field_types: chosen
            .field_types
            .iter()
            .filter(|ft| requested.field_types.iter().any(|r| r.key == ft.key))
            .cloned()
            .collect(),
        admin_pages: chosen
            .admin_pages
            .iter()
            .filter(|p| {
                requested.admin_pages.iter().any(|r| r.slug == p.slug)
                    && (p.ui_mode != "sandbox_iframe" || admin_iframe)
            })
            .cloned()
            .collect(),
        dashboard_widgets: chosen
            .dashboard_widgets
            .iter()
            .filter(|w| requested.dashboard_widgets.iter().any(|r| r.key == w.key))
            .cloned()
            .collect(),
        cron_jobs: chosen
            .cron_jobs
            .iter()
            .filter(|c| requested.cron_jobs.iter().any(|r| r.name == c.name))
            .cloned()
            .collect(),
        http_outbound: chosen
            .http_outbound
            .iter()
            .filter(|h| requested.http_outbound.contains(*h))
            .cloned()
            .collect(),
        fs_data: requested.fs_data && chosen.fs_data,
        admin_iframe,
    }
}

pub async fn list_plugins(
    State(ctx): State<AppContext>,
    auth: AuthenticatedSession,
) -> Result<Json<PluginsListResponse>, ApiError> {
    auth.require_any_permission(&["plugins.manage", "settings.read", "settings.write"])?;
    let installed = ctx.db.list_plugins().await?;
    let bundled = list_bundled_plugins();
    Ok(Json(PluginsListResponse { installed, bundled }))
}

pub async fn get_plugin_capabilities(
    State(ctx): State<AppContext>,
    auth: AuthenticatedSession,
) -> Result<Json<PluginCapabilitiesResponse>, ApiError> {
    auth.require_any_permission(&[
        "content.read",
        "plugins.manage",
        "shop.products.manage",
        "settings.read",
    ])?;
    let (blocks_raw, gateways_raw) = ctx.list_active_plugin_capabilities().await?;
    Ok(Json(PluginCapabilitiesResponse {
        blocks: blocks_raw
            .into_iter()
            .map(
                |(plugin_slug, block_kind, plugin_name)| PluginBlockCapability {
                    plugin_slug,
                    block_kind,
                    plugin_name,
                },
            )
            .collect(),
        payment_gateways: gateways_raw
            .into_iter()
            .map(
                |(plugin_slug, plugin_name, dev_only)| PluginPaymentGateway {
                    plugin_slug,
                    plugin_name,
                    dev_only,
                },
            )
            .collect(),
    }))
}

pub async fn install_bundled_plugin(
    State(ctx): State<AppContext>,
    auth: AuthenticatedSession,
    ClientIp(ip): ClientIp,
    Path(slug): Path<String>,
) -> Result<(StatusCode, Json<PluginRecord>), ApiError> {
    auth.require_any_permission(&["plugins.manage", "settings.write"])?;
    let rec = ctx.install_bundled_plugin(&slug).await?;
    ctx.db
        .append_audit_log(
            Some(&auth.user.id),
            &auth.user.username,
            &ip,
            "plugin.installed_bundled",
            "plugin",
            &rec.slug,
            json!({
                "version": rec.version,
                "sha256": rec.wasm_sha256,
                "status": rec.status,
                "devOnly": rec.dev_only
            }),
        )
        .await?;
    Ok((StatusCode::CREATED, Json(rec)))
}

pub async fn upload_plugin_zip(
    State(ctx): State<AppContext>,
    auth: AuthenticatedSession,
    ClientIp(ip): ClientIp,
    mut multipart: Multipart,
) -> Result<(StatusCode, Json<PluginRecord>), ApiError> {
    auth.require_any_permission(&["plugins.manage", "settings.write"])?;
    let mut zip_bytes: Option<Vec<u8>> = None;
    while let Some(field) = multipart
        .next_field()
        .await
        .map_err(|e| CoreError::Validation(format!("multipart error: {e}")))?
    {
        if field.name() == Some("file") || field.file_name().is_some() {
            let bytes = field
                .bytes()
                .await
                .map_err(|e| CoreError::Validation(format!("failed reading plugin zip: {e}")))?;
            zip_bytes = Some(bytes.to_vec());
            break;
        }
    }
    let bytes = zip_bytes.ok_or_else(|| {
        ApiError::from(CoreError::Validation(
            "missing plugin .zip file field".into(),
        ))
    })?;
    let rec = ctx.install_plugin_zip(bytes).await?;
    ctx.db
        .append_audit_log(
            Some(&auth.user.id),
            &auth.user.username,
            &ip,
            "plugin.uploaded_zip",
            "plugin",
            &rec.slug,
            json!({
                "version": rec.version,
                "sha256": rec.wasm_sha256,
                "status": rec.status,
                "devOnly": rec.dev_only
            }),
        )
        .await?;
    Ok((StatusCode::CREATED, Json(rec)))
}

pub async fn approve_plugin(
    State(ctx): State<AppContext>,
    auth: AuthenticatedSession,
    ClientIp(ip): ClientIp,
    Path(slug): Path<String>,
    Json(req): Json<ApprovePluginRequest>,
) -> Result<Json<PluginRecord>, ApiError> {
    auth.require_any_permission(&["plugins.manage", "settings.write"])?;
    let existing =
        ctx.db.get_plugin_by_slug(&slug).await?.ok_or_else(|| {
            ApiError::from(CoreError::NotFound(format!("plugin '{slug}' not found")))
        })?;

    if existing.dev_only && !req.confirm_dev_only {
        return Err(ApiError::from(CoreError::Validation(
            "this plugin is marked dev_only=true; set confirmDevOnly=true to explicitly acknowledge development-only usage".to_string(),
        )));
    }

    let effective_perms = req
        .approved_permissions
        .as_ref()
        .map(|chosen| clamp_permissions(&existing.requested_permissions, chosen));

    let activated = ctx
        .approve_and_activate_plugin(&slug, effective_perms)
        .await?;

    ctx.db
        .append_audit_log(
            Some(&auth.user.id),
            &auth.user.username,
            &ip,
            "plugin.approved_and_activated",
            "plugin",
            &activated.slug,
            json!({
                "version": activated.version,
                "devOnly": activated.dev_only,
                "approvedPermissions": activated.approved_permissions
            }),
        )
        .await?;

    Ok(Json(activated))
}

pub async fn disable_plugin(
    State(ctx): State<AppContext>,
    auth: AuthenticatedSession,
    ClientIp(ip): ClientIp,
    Path(slug): Path<String>,
) -> Result<Json<PluginRecord>, ApiError> {
    auth.require_any_permission(&["plugins.manage", "settings.write"])?;
    let existing =
        ctx.db.get_plugin_by_slug(&slug).await?.ok_or_else(|| {
            ApiError::from(CoreError::NotFound(format!("plugin '{slug}' not found")))
        })?;
    ctx.db
        .set_plugin_status_and_error(&existing.slug, "disabled", "")
        .await?;
    ctx.db
        .append_audit_log(
            Some(&auth.user.id),
            &auth.user.username,
            &ip,
            "plugin.disabled",
            "plugin",
            &existing.slug,
            json!({}),
        )
        .await?;
    let updated =
        ctx.db.get_plugin_by_slug(&slug).await?.ok_or_else(|| {
            ApiError::from(CoreError::NotFound(format!("plugin '{slug}' not found")))
        })?;
    Ok(Json(updated))
}

pub async fn update_plugin_settings(
    State(ctx): State<AppContext>,
    auth: AuthenticatedSession,
    ClientIp(ip): ClientIp,
    Path(slug): Path<String>,
    Json(req): Json<UpdatePluginSettingsRequest>,
) -> Result<Json<PluginRecord>, ApiError> {
    auth.require_any_permission(&["plugins.manage", "settings.write"])?;
    let updated = ctx.db.update_plugin_settings(&slug, req.settings).await?;
    ctx.db
        .append_audit_log(
            Some(&auth.user.id),
            &auth.user.username,
            &ip,
            "plugin.settings_updated",
            "plugin",
            &updated.slug,
            json!({ "keys": updated.settings.as_object().map(|m| m.keys().cloned().collect::<Vec<_>>()).unwrap_or_default() }),
        )
        .await?;
    Ok(Json(updated))
}

pub async fn uninstall_plugin(
    State(ctx): State<AppContext>,
    auth: AuthenticatedSession,
    ClientIp(ip): ClientIp,
    Path(slug): Path<String>,
) -> Result<Json<PluginOkResponse>, ApiError> {
    auth.require_any_permission(&["plugins.manage", "settings.write"])?;
    let deleted = ctx.uninstall_plugin(&slug).await?;
    if !deleted {
        return Err(ApiError::from(CoreError::NotFound(format!(
            "plugin '{slug}' not found"
        ))));
    }
    ctx.db
        .append_audit_log(
            Some(&auth.user.id),
            &auth.user.username,
            &ip,
            "plugin.uninstalled",
            "plugin",
            &slug,
            json!({}),
        )
        .await?;
    Ok(Json(PluginOkResponse { ok: true }))
}
