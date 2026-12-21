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

/// Ensures an admin approval payload can NEVER exceed or weaken what the plugin manifest requested.
/// Always clones the authoritative manifest entries (`requested.*`) rather than caller-supplied
/// struct definitions so fields like `auth`, `required_permission`, and `interval_seconds` cannot be altered.
pub(crate) fn clamp_permissions(
    requested: &PluginPermissions,
    chosen: &PluginPermissions,
) -> PluginPermissions {
    let admin_iframe = requested.admin_iframe && chosen.admin_iframe;
    PluginPermissions {
        kv_storage: requested.kv_storage && chosen.kv_storage,
        routes: requested
            .routes
            .iter()
            .filter(|r| chosen.routes.contains(*r))
            .cloned()
            .collect(),
        api_routes: requested
            .api_routes
            .iter()
            .filter_map(|req_route| {
                let matched = chosen
                    .api_routes
                    .iter()
                    .find(|c| c.path == req_route.path)?;
                let mut safe_route = req_route.clone();
                if !matched.methods.is_empty() {
                    let allowed_methods: Vec<String> = req_route
                        .methods
                        .iter()
                        .filter(|m| matched.methods.iter().any(|cm| cm.eq_ignore_ascii_case(m)))
                        .cloned()
                        .collect();
                    if allowed_methods.is_empty() {
                        return None;
                    }
                    safe_route.methods = allowed_methods;
                }
                Some(safe_route)
            })
            .collect(),
        hooks: requested
            .hooks
            .iter()
            .filter(|h| chosen.hooks.contains(*h))
            .cloned()
            .collect(),
        blocks: requested
            .blocks
            .iter()
            .filter(|b| chosen.blocks.contains(*b))
            .cloned()
            .collect(),
        block_defs: requested
            .block_defs
            .iter()
            .filter(|r| chosen.block_defs.iter().any(|c| c.key == r.key))
            .cloned()
            .collect(),
        content_types: requested
            .content_types
            .iter()
            .filter(|r| chosen.content_types.iter().any(|c| c.slug == r.slug))
            .cloned()
            .collect(),
        field_types: requested
            .field_types
            .iter()
            .filter(|r| chosen.field_types.iter().any(|c| c.key == r.key))
            .cloned()
            .collect(),
        admin_pages: requested
            .admin_pages
            .iter()
            .filter(|r| {
                chosen.admin_pages.iter().any(|c| c.slug == r.slug)
                    && (r.ui_mode != "sandbox_iframe" || admin_iframe)
            })
            .cloned()
            .collect(),
        dashboard_widgets: requested
            .dashboard_widgets
            .iter()
            .filter(|r| chosen.dashboard_widgets.iter().any(|c| c.key == r.key))
            .cloned()
            .collect(),
        cron_jobs: requested
            .cron_jobs
            .iter()
            .filter(|r| chosen.cron_jobs.iter().any(|c| c.name == r.name))
            .cloned()
            .collect(),
        http_outbound: requested
            .http_outbound
            .iter()
            .filter(|h| chosen.http_outbound.contains(*h))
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
    auth.require_permission("plugins.manage")?;
    const MAX_LEGACY_PLUGIN_ZIP: usize = 10 * 1024 * 1024;
    let mut zip_bytes: Option<Vec<u8>> = None;
    while let Some(mut field) = multipart
        .next_field()
        .await
        .map_err(|e| CoreError::Validation(format!("multipart error: {e}")))?
    {
        if field.name() == Some("file") || field.file_name().is_some() {
            let mut buf = Vec::new();
            while let Some(chunk) = field
                .chunk()
                .await
                .map_err(|e| CoreError::Validation(format!("failed reading plugin zip: {e}")))?
            {
                if buf.len().saturating_add(chunk.len()) > MAX_LEGACY_PLUGIN_ZIP {
                    return Err(ApiError::from(CoreError::Validation(
                        "plugin ZIP exceeds 10 MiB limit".to_string(),
                    )));
                }
                buf.extend_from_slice(&chunk);
            }
            zip_bytes = Some(buf);
            break;
        }
    }
    let bytes = zip_bytes.ok_or_else(|| {
        ApiError::from(CoreError::Validation(
            "missing plugin .zip file field".into(),
        ))
    })?;

    // Enforce global signed-extension security policy even on the legacy direct upload endpoint.
    let policy = ctx.db.get_extension_policy().await;
    let trusted_keys: Vec<_> = ctx
        .db
        .list_trusted_signing_keys()
        .await?
        .into_iter()
        .map(
            |r| ferrous_cms_core::ferrous_cms_extension_spec::crypto::TrustedSigningKey {
                key_id: r.key_id,
                label: r.label,
                public_key: r.public_key,
            },
        )
        .collect();
    let runtime = ctx.plugin_runtime.clone();
    let check_bytes = bytes.clone();
    let inspected = tokio::task::spawn_blocking(move || {
        ferrous_cms_core::ferrous_cms_plugin_host::inspect_plugin_zip(
            &runtime,
            &check_bytes,
            ferrous_cms_core::models::CMS_VERSION,
            &trusted_keys,
        )
    })
    .await
    .map_err(|_| CoreError::Internal("plugin inspect worker failed".into()))?
    .map_err(|e| match e {
        ferrous_cms_core::ferrous_cms_plugin_host::PluginHostError::PermissionDenied(m)
            if m.contains("signature") || m.contains("integrity") =>
        {
            ApiError::from(CoreError::Forbidden(m))
        }
        other => ApiError::from(CoreError::Validation(other.to_string())),
    })?;
    use ferrous_cms_core::ferrous_cms_extension_spec::crypto::SignatureStatus;
    if inspected.signature.status == SignatureStatus::Invalid {
        return Err(ApiError::from(CoreError::Forbidden(
            "cannot install plugin with invalid signature or checksum".to_string(),
        )));
    }
    if policy.require_signed_extensions
        && inspected.signature.status != SignatureStatus::VerifiedTrusted
    {
        return Err(ApiError::from(CoreError::Forbidden(
            "site policy requires trusted Ed25519 signed extensions (requireSignedExtensions=true)"
                .to_string(),
        )));
    }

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

pub async fn enable_plugin(
    State(ctx): State<AppContext>,
    auth: AuthenticatedSession,
    ClientIp(ip): ClientIp,
    Path(slug): Path<String>,
) -> Result<Json<PluginRecord>, ApiError> {
    auth.require_any_permission(&["plugins.manage", "settings.write"])?;
    let enabled = ctx.enable_plugin(&slug).await?;
    ctx.db
        .append_audit_log(
            Some(&auth.user.id),
            &auth.user.username,
            &ip,
            "plugin.enabled",
            "plugin",
            &enabled.slug,
            json!({ "version": enabled.version }),
        )
        .await?;
    Ok(Json(enabled))
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UninstallPluginQuery {
    #[serde(default)]
    pub purge_data: bool,
}

pub async fn uninstall_plugin(
    State(ctx): State<AppContext>,
    auth: AuthenticatedSession,
    ClientIp(ip): ClientIp,
    Path(slug): Path<String>,
    axum::extract::Query(q): axum::extract::Query<UninstallPluginQuery>,
) -> Result<Json<PluginOkResponse>, ApiError> {
    auth.require_any_permission(&["plugins.manage", "settings.write"])?;
    let deleted = ctx
        .uninstall_plugin_with_options(&slug, q.purge_data)
        .await?;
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
            json!({ "purgeData": q.purge_data }),
        )
        .await?;
    Ok(Json(PluginOkResponse { ok: true }))
}
