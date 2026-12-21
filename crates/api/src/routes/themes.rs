use crate::auth::AuthenticatedSession;
use crate::error::ApiError;
use crate::middleware::ClientIp;
use axum::extract::{Multipart, Path, State};
use axum::http::StatusCode;
use axum::Json;
use ferrous_cms_core::error::CoreError;
use ferrous_cms_core::AppContext;
use ferrous_cms_theme::{
    delete_custom_theme, install_theme_zip, list_themes, load_theme, resolve_effective_values,
    validate_customizer_values, ThemeError, ThemeSummary, MAX_THEME_ZIP_BYTES,
};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::BTreeMap;

fn map_theme_err(err: ThemeError) -> ApiError {
    match err {
        ThemeError::NotFound(m) => ApiError::from(CoreError::NotFound(m)),
        ThemeError::InvalidManifest(m) | ThemeError::Validation(m) => {
            ApiError::from(CoreError::Validation(m))
        }
        ThemeError::Security(m) => ApiError::from(CoreError::Forbidden(m)),
        ThemeError::Render(m) | ThemeError::Io(m) => ApiError::from(CoreError::Internal(m)),
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ThemeWithState {
    #[serde(flatten)]
    pub summary: ThemeSummary,
    pub is_active: bool,
    pub values: BTreeMap<String, String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ThemesListResponse {
    pub active_theme: String,
    pub themes: Vec<ThemeWithState>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateCustomizerRequest {
    pub values: BTreeMap<String, String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CustomizerResponse {
    pub theme: ThemeSummary,
    pub is_active: bool,
    pub values: BTreeMap<String, String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ThemeStatusResponse {
    pub ok: bool,
    pub active_theme: String,
}

pub async fn get_themes(
    State(ctx): State<AppContext>,
    auth: AuthenticatedSession,
) -> Result<Json<ThemesListResponse>, ApiError> {
    auth.require_any_permission(&["themes.manage", "settings.read", "settings.write"])?;
    let settings = ctx.db.get_site_settings(&ctx.config.public_url).await?;
    let data_dir = ctx.config.data_dir.clone();
    let summaries = tokio::task::spawn_blocking(move || list_themes(&data_dir))
        .await
        .map_err(|_| CoreError::Internal("list themes task failed".into()))?;

    let mut items = Vec::with_capacity(summaries.len());
    for summary in summaries {
        let saved = ctx
            .db
            .get_theme_customizer_values(&summary.slug)
            .await
            .unwrap_or_default();
        let data_dir_inner = ctx.config.data_dir.clone();
        let slug_inner = summary.slug.clone();
        let effective = tokio::task::spawn_blocking(move || {
            load_theme(&data_dir_inner, &slug_inner)
                .map(|l| resolve_effective_values(&l.effective_customizer, &saved, None))
                .unwrap_or_default()
        })
        .await
        .map_err(|_| CoreError::Internal("resolve theme values failed".into()))?;

        let is_active = settings.active_theme == summary.slug;
        items.push(ThemeWithState {
            summary,
            is_active,
            values: effective,
        });
    }

    Ok(Json(ThemesListResponse {
        active_theme: settings.active_theme,
        themes: items,
    }))
}

pub async fn activate_theme(
    State(ctx): State<AppContext>,
    auth: AuthenticatedSession,
    ClientIp(ip): ClientIp,
    Path(slug): Path<String>,
) -> Result<Json<ThemeStatusResponse>, ApiError> {
    auth.require_any_permission(&["themes.manage", "settings.write"])?;
    let data_dir = ctx.config.data_dir.clone();
    let slug_check = slug.clone();
    let loaded = tokio::task::spawn_blocking(move || load_theme(&data_dir, &slug_check))
        .await
        .map_err(|_| CoreError::Internal("load theme failed".into()))?
        .map_err(map_theme_err)?;

    let updated = ctx
        .db
        .set_active_theme(
            &loaded.manifest.slug,
            &ctx.config.public_url,
            Some(&auth.user.id),
        )
        .await?;

    ctx.db
        .append_audit_log(
            Some(&auth.user.id),
            &auth.user.username,
            &ip,
            "theme.activated",
            "theme",
            &loaded.manifest.slug,
            json!({ "name": loaded.manifest.name }),
        )
        .await?;

    ctx.run_plugin_action_hooks(
        "action:theme.activated",
        json!({
            "slug": loaded.manifest.slug,
            "name": loaded.manifest.name,
            "version": loaded.manifest.version
        }),
        "vi",
    )
    .await;

    Ok(Json(ThemeStatusResponse {
        ok: true,
        active_theme: updated.active_theme,
    }))
}

pub async fn get_theme_customizer(
    State(ctx): State<AppContext>,
    auth: AuthenticatedSession,
    Path(slug): Path<String>,
) -> Result<Json<CustomizerResponse>, ApiError> {
    auth.require_any_permission(&["themes.manage", "settings.read", "settings.write"])?;
    let settings = ctx.db.get_site_settings(&ctx.config.public_url).await?;
    let data_dir = ctx.config.data_dir.clone();
    let slug_c = slug.clone();
    let loaded = tokio::task::spawn_blocking(move || load_theme(&data_dir, &slug_c))
        .await
        .map_err(|_| CoreError::Internal("load theme failed".into()))?
        .map_err(map_theme_err)?;

    let saved = ctx
        .db
        .get_theme_customizer_values(&loaded.manifest.slug)
        .await?;
    let effective = resolve_effective_values(&loaded.effective_customizer, &saved, None);

    Ok(Json(CustomizerResponse {
        is_active: settings.active_theme == loaded.manifest.slug,
        theme: loaded.to_summary(),
        values: effective,
    }))
}

pub async fn put_theme_customizer(
    State(ctx): State<AppContext>,
    auth: AuthenticatedSession,
    ClientIp(ip): ClientIp,
    Path(slug): Path<String>,
    Json(req): Json<UpdateCustomizerRequest>,
) -> Result<Json<CustomizerResponse>, ApiError> {
    auth.require_any_permission(&["themes.manage", "settings.write"])?;
    let settings = ctx.db.get_site_settings(&ctx.config.public_url).await?;
    let data_dir = ctx.config.data_dir.clone();
    let slug_c = slug.clone();
    let loaded = tokio::task::spawn_blocking(move || load_theme(&data_dir, &slug_c))
        .await
        .map_err(|_| CoreError::Internal("load theme failed".into()))?
        .map_err(map_theme_err)?;

    let validated = validate_customizer_values(&loaded.effective_customizer, &req.values)
        .map_err(map_theme_err)?;
    ctx.db
        .save_theme_customizer_values(&loaded.manifest.slug, &validated, Some(&auth.user.id))
        .await?;

    ctx.db
        .append_audit_log(
            Some(&auth.user.id),
            &auth.user.username,
            &ip,
            "theme.customized",
            "theme",
            &loaded.manifest.slug,
            json!({ "keys": validated.keys().collect::<Vec<_>>() }),
        )
        .await?;

    let effective = resolve_effective_values(&loaded.effective_customizer, &validated, None);
    Ok(Json(CustomizerResponse {
        is_active: settings.active_theme == loaded.manifest.slug,
        theme: loaded.to_summary(),
        values: effective,
    }))
}

pub async fn reset_theme_customizer(
    State(ctx): State<AppContext>,
    auth: AuthenticatedSession,
    ClientIp(ip): ClientIp,
    Path(slug): Path<String>,
) -> Result<Json<CustomizerResponse>, ApiError> {
    auth.require_any_permission(&["themes.manage", "settings.write"])?;
    let settings = ctx.db.get_site_settings(&ctx.config.public_url).await?;
    let data_dir = ctx.config.data_dir.clone();
    let slug_c = slug.clone();
    let loaded = tokio::task::spawn_blocking(move || load_theme(&data_dir, &slug_c))
        .await
        .map_err(|_| CoreError::Internal("load theme failed".into()))?
        .map_err(map_theme_err)?;

    ctx.db
        .reset_theme_customizer_values(&loaded.manifest.slug)
        .await?;

    ctx.db
        .append_audit_log(
            Some(&auth.user.id),
            &auth.user.username,
            &ip,
            "theme.reset",
            "theme",
            &loaded.manifest.slug,
            json!({}),
        )
        .await?;

    let effective = resolve_effective_values(&loaded.effective_customizer, &BTreeMap::new(), None);
    Ok(Json(CustomizerResponse {
        is_active: settings.active_theme == loaded.manifest.slug,
        theme: loaded.to_summary(),
        values: effective,
    }))
}

pub async fn install_theme_from_zip(
    State(ctx): State<AppContext>,
    auth: AuthenticatedSession,
    ClientIp(ip): ClientIp,
    mut multipart: Multipart,
) -> Result<(StatusCode, Json<ThemeSummary>), ApiError> {
    auth.require_any_permission(&["themes.manage", "settings.write"])?;

    let mut zip_bytes: Option<Vec<u8>> = None;
    while let Some(mut field) = multipart.next_field().await.map_err(|e| {
        ApiError::from(CoreError::Validation(format!(
            "invalid multipart form: {e}"
        )))
    })? {
        if field.name() == Some("file") {
            let mut buf = Vec::new();
            while let Some(chunk) = field.chunk().await.map_err(|e| {
                ApiError::from(CoreError::Validation(format!(
                    "failed reading zip chunk: {e}"
                )))
            })? {
                if buf.len().saturating_add(chunk.len()) > MAX_THEME_ZIP_BYTES {
                    return Err(ApiError::from(CoreError::Validation(format!(
                        "theme ZIP exceeds {} MiB limit",
                        MAX_THEME_ZIP_BYTES / (1024 * 1024)
                    ))));
                }
                buf.extend_from_slice(&chunk);
            }
            zip_bytes = Some(buf);
        }
    }

    let raw = zip_bytes.ok_or_else(|| {
        ApiError::from(CoreError::Validation(
            "multipart upload must include a 'file' field with a .zip theme archive".to_string(),
        ))
    })?;

    // Enforce global signed-extension security policy on the legacy theme upload endpoint too.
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
    let data_dir_chk = ctx.config.data_dir.clone();
    let raw_chk = raw.clone();
    let inspected = tokio::task::spawn_blocking(move || {
        ferrous_cms_theme::inspect_theme_zip(
            &data_dir_chk,
            &raw_chk,
            ferrous_cms_core::models::CMS_VERSION,
            &trusted_keys,
        )
    })
    .await
    .map_err(|_| CoreError::Internal("theme inspect task failed".into()))?
    .map_err(map_theme_err)?;

    use ferrous_cms_core::ferrous_cms_extension_spec::crypto::SignatureStatus;
    if inspected.signature.status == SignatureStatus::Invalid {
        return Err(ApiError::from(CoreError::Forbidden(
            "cannot install theme with invalid signature or checksum".to_string(),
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

    let data_dir = ctx.config.data_dir.clone();
    let summary = tokio::task::spawn_blocking(move || install_theme_zip(&data_dir, &raw))
        .await
        .map_err(|_| CoreError::Internal("theme install task failed".into()))?
        .map_err(map_theme_err)?;

    ctx.db
        .append_audit_log(
            Some(&auth.user.id),
            &auth.user.username,
            &ip,
            "theme.installed",
            "theme",
            &summary.slug,
            json!({ "name": summary.name, "version": summary.version, "parent": summary.parent }),
        )
        .await?;

    Ok((StatusCode::CREATED, Json(summary)))
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UninstallThemeQuery {
    #[serde(default)]
    pub purge_data: bool,
}

pub async fn uninstall_theme(
    State(ctx): State<AppContext>,
    auth: AuthenticatedSession,
    ClientIp(ip): ClientIp,
    Path(slug): Path<String>,
    axum::extract::Query(q): axum::extract::Query<UninstallThemeQuery>,
) -> Result<Json<ThemeStatusResponse>, ApiError> {
    auth.require_any_permission(&["themes.manage", "settings.write"])?;
    let settings = ctx.db.get_site_settings(&ctx.config.public_url).await?;
    if settings.active_theme == slug {
        return Err(ApiError::from(CoreError::Conflict(
            "cannot uninstall the currently active theme; activate another theme first".to_string(),
        )));
    }

    let data_dir = ctx.config.data_dir.clone();
    let slug_c = slug.clone();
    tokio::task::spawn_blocking(move || delete_custom_theme(&data_dir, &slug_c))
        .await
        .map_err(|_| CoreError::Internal("delete theme task failed".into()))?
        .map_err(map_theme_err)?;

    let _ = ctx.db.mark_theme_uninstalled(&slug, q.purge_data).await;
    if q.purge_data {
        let _ = ctx.db.reset_theme_customizer_values(&slug).await;
        let _ = ctx.db.delete_extension_versions("theme", &slug).await;
    }
    ctx.db
        .append_audit_log(
            Some(&auth.user.id),
            &auth.user.username,
            &ip,
            "theme.deleted",
            "theme",
            &slug,
            json!({ "purgeData": q.purge_data }),
        )
        .await?;

    Ok(Json(ThemeStatusResponse {
        ok: true,
        active_theme: settings.active_theme,
    }))
}
