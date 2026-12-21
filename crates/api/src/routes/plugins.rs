use crate::auth::{authenticate_request, AuthenticatedSession};
use crate::error::ApiError;
use crate::middleware::{verify_same_origin_strict, ClientIp, OptionalPeer};
use axum::body::Bytes;
use axum::extract::{Multipart, Path, Query, State};
use axum::http::{header, HeaderMap, HeaderValue, Method, StatusCode, Uri};
use axum::response::{IntoResponse, Response};
use axum::Json;
use ferrous_cms_core::error::CoreError;
use ferrous_cms_core::ferrous_cms_plugin_host::{list_bundled_plugins, BundledPluginSummary};
use ferrous_cms_core::ferrous_cms_plugin_sdk::{
    AdminUiDocument, PluginApiRequest, PluginPermissions,
};
use ferrous_cms_core::plugin_extensions::{
    FullPluginCapabilities, PluginCronRunRecord, RenderedDashboardWidget,
};
use ferrous_cms_core::plugins_repo::PluginRecord;
use ferrous_cms_core::AppContext;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeMap;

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
pub struct PluginOkResponse {
    pub ok: bool,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LangOnlyQuery {
    pub lang: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CronRunsQuery {
    pub slug: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginAdminPageResponse {
    pub plugin_slug: String,
    pub plugin_name: String,
    pub page: ferrous_cms_core::ferrous_cms_plugin_sdk::PluginAdminPageDef,
    pub document: Option<AdminUiDocument>,
    pub iframe_url: Option<String>,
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
) -> Result<Json<FullPluginCapabilities>, ApiError> {
    auth.require_any_permission(&[
        "dashboard.read",
        "content.read",
        "plugins.manage",
        "shop.products.manage",
        "shop.orders.manage",
        "settings.read",
    ])?;
    let mut caps = ctx.get_full_plugin_capabilities().await?;
    caps.admin_pages
        .retain(|ap| auth.user.has_permission(&ap.page.required_permission));
    Ok(Json(caps))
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

// ============================================================================
// Phase E3: Dashboard Widgets, Schema/Iframe Admin Pages, Cron & Plugin REST API
// ============================================================================

pub async fn list_plugin_widgets(
    State(ctx): State<AppContext>,
    auth: AuthenticatedSession,
    Query(q): Query<LangOnlyQuery>,
) -> Result<Json<Vec<RenderedDashboardWidget>>, ApiError> {
    auth.require_permission("dashboard.read")?;
    let locale = q.lang.as_deref().unwrap_or("vi");
    let widgets = ctx.list_active_dashboard_widgets(locale).await?;
    Ok(Json(widgets))
}

pub async fn get_plugin_admin_page(
    State(ctx): State<AppContext>,
    auth: AuthenticatedSession,
    Path((slug, page_slug)): Path<(String, String)>,
    Query(q): Query<LangOnlyQuery>,
) -> Result<Json<PluginAdminPageResponse>, ApiError> {
    let (plugin, page) = ctx.get_active_plugin_admin_page(&slug, &page_slug).await?;
    auth.require_permission(&page.required_permission)?;
    let locale = q.lang.as_deref().unwrap_or("vi");

    if page.ui_mode == "sandbox_iframe" {
        let entry = if page.iframe_entry.trim().is_empty() {
            "index.html".to_string()
        } else {
            page.iframe_entry
                .trim()
                .trim_start_matches("admin_ui/")
                .to_string()
        };
        let iframe_url = format!("/api/v1/plugins/{}/iframe/{entry}", plugin.slug);
        return Ok(Json(PluginAdminPageResponse {
            plugin_slug: plugin.slug,
            plugin_name: plugin.name,
            page,
            document: None,
            iframe_url: Some(iframe_url),
        }));
    }

    let doc = ctx
        .invoke_plugin_admin_page(
            &plugin,
            &page.slug,
            "GET",
            json!({}),
            &auth.user.username,
            locale,
        )
        .await?;
    Ok(Json(PluginAdminPageResponse {
        plugin_slug: plugin.slug,
        plugin_name: plugin.name,
        page,
        document: Some(doc),
        iframe_url: None,
    }))
}

pub async fn post_plugin_admin_page(
    State(ctx): State<AppContext>,
    auth: AuthenticatedSession,
    ClientIp(ip): ClientIp,
    Path((slug, page_slug)): Path<(String, String)>,
    Query(q): Query<LangOnlyQuery>,
    Json(body): Json<Value>,
) -> Result<Json<PluginAdminPageResponse>, ApiError> {
    let (plugin, page) = ctx.get_active_plugin_admin_page(&slug, &page_slug).await?;
    auth.require_permission(&page.required_permission)?;
    if page.ui_mode != "schema" {
        return Err(ApiError::from(CoreError::Validation(
            "POST action is only supported on schema-mode plugin admin pages".to_string(),
        )));
    }
    let locale = q.lang.as_deref().unwrap_or("vi");
    let doc = ctx
        .invoke_plugin_admin_page(
            &plugin,
            &page.slug,
            "POST",
            body,
            &auth.user.username,
            locale,
        )
        .await?;
    let _ = ctx
        .db
        .append_audit_log(
            Some(&auth.user.id),
            &auth.user.username,
            &ip,
            "plugin.admin_page_action",
            "plugin",
            &plugin.slug,
            json!({ "page": page.slug }),
        )
        .await;
    Ok(Json(PluginAdminPageResponse {
        plugin_slug: plugin.slug,
        plugin_name: plugin.name,
        page,
        document: Some(doc),
        iframe_url: None,
    }))
}

/// Serves an asset inside `<data_dir>/plugins/<slug>/admin_ui/` for a `sandbox_iframe` admin page.
/// Emits `X-Frame-Options: SAMEORIGIN` and a strict CSP (`connect-src 'none'; form-action 'none';
/// base-uri 'none'; frame-ancestors 'self'`) so the iframe (rendered with `sandbox="allow-scripts"`,
/// NO `allow-same-origin`) can NEVER read cookies, DOM, or talk directly to the network — it must
/// communicate exclusively via the nonce-authenticated `postMessage` bridge in Admin UI.
pub async fn serve_plugin_iframe_asset(
    State(ctx): State<AppContext>,
    auth: AuthenticatedSession,
    Path((slug, asset)): Path<(String, String)>,
) -> Result<Response, ApiError> {
    // Require caller to have access to at least one sandbox_iframe admin page on this plugin.
    let plugin = ctx
        .db
        .get_plugin_by_slug(&slug)
        .await?
        .ok_or_else(|| CoreError::NotFound(format!("plugin '{slug}' not found")))?;
    let has_page_perm = plugin
        .approved_permissions
        .admin_pages
        .iter()
        .filter(|p| p.ui_mode == "sandbox_iframe")
        .any(|p| auth.user.has_permission(&p.required_permission));
    if !has_page_perm {
        return Err(ApiError::from(CoreError::Forbidden(
            "insufficient permission for plugin sandbox iframe".to_string(),
        )));
    }

    let (bytes, mime) = ctx.resolve_plugin_iframe_asset(&slug, &asset).await?;
    let mut resp = Response::new(axum::body::Body::from(bytes));
    if let Ok(ct) = HeaderValue::from_str(&mime) {
        resp.headers_mut().insert(header::CONTENT_TYPE, ct);
    }
    resp.headers_mut().insert(
        header::X_FRAME_OPTIONS,
        HeaderValue::from_static("SAMEORIGIN"),
    );
    resp.headers_mut().insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static(
            "default-src 'none'; script-src 'self' 'unsafe-inline'; style-src 'self' 'unsafe-inline'; img-src 'self' data:; font-src 'self'; connect-src 'none'; form-action 'none'; base-uri 'none'; frame-ancestors 'self'",
        ),
    );
    resp.headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    Ok(resp)
}

pub async fn list_plugin_cron_runs(
    State(ctx): State<AppContext>,
    auth: AuthenticatedSession,
    Query(q): Query<CronRunsQuery>,
) -> Result<Json<Vec<PluginCronRunRecord>>, ApiError> {
    auth.require_any_permission(&["plugins.manage", "settings.read", "dashboard.read"])?;
    let runs = ctx.db.list_plugin_cron_runs(q.slug.as_deref()).await?;
    Ok(Json(runs))
}

pub async fn trigger_plugin_cron_run(
    State(ctx): State<AppContext>,
    auth: AuthenticatedSession,
    ClientIp(ip): ClientIp,
    Path((slug, job_name)): Path<(String, String)>,
) -> Result<Json<PluginCronRunRecord>, ApiError> {
    auth.require_permission("plugins.manage")?;
    let run = ctx.trigger_plugin_cron_job(&slug, &job_name).await?;
    ctx.db
        .append_audit_log(
            Some(&auth.user.id),
            &auth.user.username,
            &ip,
            "plugin.cron_triggered",
            "plugin",
            &slug,
            json!({
                "jobName": job_name,
                "status": run.last_status,
                "durationMs": run.last_duration_ms
            }),
        )
        .await?;
    Ok(Json(run))
}

/// Dispatches Plugin REST API endpoints mounted at `/api/v1/ext/{slug}/{*subpath}` enforcing:
/// - Exact or `/*` wildcard match against approved `permissions.api_routes`
/// - Approved HTTP method allowlist
/// - Per-route `auth` policy: `public` (Same-Origin + rate-limit on mutations),
///   `authenticated` (session + 2FA + CSRF), or `permission:<perm>` (session + 2FA + CSRF + RBAC).
#[allow(clippy::too_many_arguments)]
pub async fn handle_plugin_api_route(
    State(ctx): State<AppContext>,
    OptionalPeer(peer): OptionalPeer,
    ClientIp(ip): ClientIp,
    Path((slug, subpath)): Path<(String, String)>,
    Query(query): Query<BTreeMap<String, String>>,
    method: Method,
    uri: Uri,
    headers: HeaderMap,
    body_bytes: Bytes,
) -> Result<Response, ApiError> {
    let clean_sub = subpath.trim_start_matches('/');
    let full_path = format!("/api/v1/ext/{slug}/{clean_sub}");
    let (plugin, route_def) = ctx
        .match_plugin_api_route(&slug, &full_path, method.as_str())
        .await?;

    let is_mutation = matches!(
        method,
        Method::POST | Method::PUT | Method::PATCH | Method::DELETE
    );
    let mut actor_user_id = None;
    let mut actor_username = None;
    let mut actor_roles = Vec::new();

    if route_def.auth == "public" {
        if is_mutation {
            if !verify_same_origin_strict(
                peer,
                &headers,
                uri.authority().map(|a| a.as_str()),
                &ctx.config,
            ) {
                return Err(ApiError::from(CoreError::Forbidden(
                    "cross-origin plugin API mutation rejected".to_string(),
                )));
            }
            let rate_key = format!("extapi:{slug}:{ip}");
            ctx.public_rate_limiter.check(&rate_key)?;
            ctx.public_rate_limiter.record(&rate_key);
        }
    } else if route_def.auth == "authenticated" {
        let auth = authenticate_request(&method, &uri, &headers, peer, &ctx).await?;
        actor_user_id = Some(auth.user.id);
        actor_username = Some(auth.user.username);
        actor_roles = auth.user.roles;
    } else if let Some(required_perm) = route_def.auth.strip_prefix("permission:") {
        let auth = authenticate_request(&method, &uri, &headers, peer, &ctx).await?;
        auth.require_permission(required_perm)?;
        actor_user_id = Some(auth.user.id);
        actor_username = Some(auth.user.username);
        actor_roles = auth.user.roles;
    } else {
        return Err(ApiError::from(CoreError::Forbidden(
            "unsupported plugin API auth policy".to_string(),
        )));
    }

    let body_val = if body_bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&body_bytes)
            .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&body_bytes).into_owned()))
    };
    let locale = query.get("lang").map(String::as_str).unwrap_or("vi");

    let out = ctx
        .invoke_plugin_api_route(
            &plugin,
            PluginApiRequest {
                method: method.as_str().to_string(),
                path: full_path,
                query: query.clone(),
                body: body_val,
                actor_user_id,
                actor_username,
                actor_roles,
            },
            locale,
        )
        .await?;

    let status = out
        .response
        .status_code
        .filter(|c| (200..=599).contains(c))
        .and_then(|c| StatusCode::from_u16(c).ok())
        .unwrap_or(if out.response.ok {
            StatusCode::OK
        } else {
            StatusCode::BAD_REQUEST
        });

    if !out.response.ok && out.response.payload.is_null() {
        return Ok((
            status,
            Json(json!({
                "ok": false,
                "error": out.response.error.unwrap_or_else(|| "plugin api error".to_string())
            })),
        )
            .into_response());
    }
    Ok((status, Json(out.response.payload)).into_response())
}
