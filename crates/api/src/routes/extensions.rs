use crate::auth::AuthenticatedSession;
use crate::error::ApiError;
use crate::middleware::ClientIp;
use crate::routes::plugins::clamp_permissions;
use axum::extract::{Multipart, Path, State};
use axum::http::{header, HeaderValue, StatusCode};
use axum::response::Response;
use axum::Json;
use ferrous_cms_core::error::CoreError;
use ferrous_cms_core::extensions_repo::{
    fetch_github_release_zip, ssrf_fetch_bytes, CommitExtensionParams, CommitExtensionResult,
    ExtensionInspectReport, ExtensionPolicy, ExtensionRegistryRecord, ExtensionVersionRecord,
    TrustedSigningKeyRecord, MAX_EXTERNAL_PACKAGE_BYTES,
};
use ferrous_cms_core::ferrous_cms_extension_spec::crypto::sha256_hex;
use ferrous_cms_core::ferrous_cms_extension_spec::ExtensionKind;
use ferrous_cms_core::AppContext;
use serde::{Deserialize, Serialize};
use serde_json::json;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TrustedKeysListResponse {
    pub items: Vec<TrustedSigningKeyRecord>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AddTrustedKeyRequest {
    pub label: String,
    pub public_key: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RegistriesListResponse {
    pub items: Vec<ExtensionRegistryRecord>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateRegistryRequest {
    pub name: String,
    pub url: String,
    #[serde(default)]
    pub public_key: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InspectSourceRequest {
    pub kind: String,
    /// `url` | `github` | `registry`
    pub source_type: String,
    #[serde(default)]
    pub url: String,
    #[serde(default)]
    pub github_repo: String,
    #[serde(default)]
    pub github_tag: String,
    #[serde(default)]
    pub registry_id: String,
    #[serde(default)]
    pub extension_id: String,
    #[serde(default)]
    pub version: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExtensionVersionsListResponse {
    pub items: Vec<ExtensionVersionRecord>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RollbackExtensionRequest {
    #[serde(default)]
    pub version: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExtensionOkResponse {
    pub ok: bool,
}

fn require_kind_manage(auth: &AuthenticatedSession, kind: ExtensionKind) -> Result<(), ApiError> {
    match kind {
        ExtensionKind::Theme => auth.require_permission("themes.manage"),
        ExtensionKind::Plugin => auth.require_permission("plugins.manage"),
    }
}

fn require_ext_read(auth: &AuthenticatedSession) -> Result<(), ApiError> {
    auth.require_any_permission(&[
        "plugins.manage",
        "themes.manage",
        "settings.read",
        "settings.write",
    ])
}

// ============================================================================
// Extension Security Policy
// ============================================================================

pub async fn get_extension_policy(
    State(ctx): State<AppContext>,
    auth: AuthenticatedSession,
) -> Result<Json<ExtensionPolicy>, ApiError> {
    require_ext_read(&auth)?;
    Ok(Json(ctx.db.get_extension_policy().await))
}

pub async fn put_extension_policy(
    State(ctx): State<AppContext>,
    auth: AuthenticatedSession,
    ClientIp(ip): ClientIp,
    Json(req): Json<ExtensionPolicy>,
) -> Result<Json<ExtensionPolicy>, ApiError> {
    auth.require_permission("settings.write")?;
    let saved = ctx
        .db
        .save_extension_policy(req, Some(&auth.user.id))
        .await?;
    ctx.db
        .append_audit_log(
            Some(&auth.user.id),
            &auth.user.username,
            &ip,
            "extensions.policy_updated",
            "policy",
            "extensions.policy",
            json!({
                "requireSignedExtensions": saved.require_signed_extensions,
                "circuitBreakerThreshold": saved.circuit_breaker_threshold,
            }),
        )
        .await?;
    Ok(Json(saved))
}

// ============================================================================
// Trusted Ed25519 Signing Keys
// ============================================================================

pub async fn list_trusted_keys(
    State(ctx): State<AppContext>,
    auth: AuthenticatedSession,
) -> Result<Json<TrustedKeysListResponse>, ApiError> {
    require_ext_read(&auth)?;
    let items = ctx.db.list_trusted_signing_keys().await?;
    Ok(Json(TrustedKeysListResponse { items }))
}

pub async fn add_trusted_key(
    State(ctx): State<AppContext>,
    auth: AuthenticatedSession,
    ClientIp(ip): ClientIp,
    Json(req): Json<AddTrustedKeyRequest>,
) -> Result<(StatusCode, Json<TrustedSigningKeyRecord>), ApiError> {
    auth.require_permission("settings.write")?;
    let created = ctx
        .db
        .add_trusted_signing_key(&req.label, &req.public_key, Some(&auth.user.id))
        .await?;
    ctx.db
        .append_audit_log(
            Some(&auth.user.id),
            &auth.user.username,
            &ip,
            "extensions.trusted_key_added",
            "signing_key",
            &created.key_id,
            json!({ "label": created.label }),
        )
        .await?;
    Ok((StatusCode::CREATED, Json(created)))
}

pub async fn delete_trusted_key(
    State(ctx): State<AppContext>,
    auth: AuthenticatedSession,
    ClientIp(ip): ClientIp,
    Path(id): Path<String>,
) -> Result<Json<ExtensionOkResponse>, ApiError> {
    auth.require_permission("settings.write")?;
    let deleted = ctx.db.delete_trusted_signing_key(&id).await?;
    if !deleted {
        return Err(ApiError::from(CoreError::NotFound(format!(
            "trusted signing key '{id}' not found"
        ))));
    }
    ctx.db
        .append_audit_log(
            Some(&auth.user.id),
            &auth.user.username,
            &ip,
            "extensions.trusted_key_deleted",
            "signing_key",
            &id,
            json!({}),
        )
        .await?;
    Ok(Json(ExtensionOkResponse { ok: true }))
}

// ============================================================================
// External Extension Registries
// ============================================================================

pub async fn list_registries(
    State(ctx): State<AppContext>,
    auth: AuthenticatedSession,
) -> Result<Json<RegistriesListResponse>, ApiError> {
    require_ext_read(&auth)?;
    let items = ctx.db.list_extension_registries().await?;
    Ok(Json(RegistriesListResponse { items }))
}

pub async fn create_registry(
    State(ctx): State<AppContext>,
    auth: AuthenticatedSession,
    ClientIp(ip): ClientIp,
    Json(req): Json<CreateRegistryRequest>,
) -> Result<(StatusCode, Json<ExtensionRegistryRecord>), ApiError> {
    auth.require_permission("settings.write")?;
    let created = ctx
        .db
        .create_extension_registry(
            &req.name,
            &req.url,
            &req.public_key,
            ctx.config.allow_loopback_extension_urls_for_test,
        )
        .await?;
    ctx.db
        .append_audit_log(
            Some(&auth.user.id),
            &auth.user.username,
            &ip,
            "extensions.registry_added",
            "registry",
            &created.id,
            json!({ "name": created.name, "url": created.url }),
        )
        .await?;
    Ok((StatusCode::CREATED, Json(created)))
}

pub async fn sync_registry(
    State(ctx): State<AppContext>,
    auth: AuthenticatedSession,
    ClientIp(ip): ClientIp,
    Path(id): Path<String>,
) -> Result<Json<ExtensionRegistryRecord>, ApiError> {
    auth.require_any_permission(&["plugins.manage", "themes.manage", "settings.write"])?;
    let synced = ctx.sync_extension_registry(&id).await?;
    ctx.db
        .append_audit_log(
            Some(&auth.user.id),
            &auth.user.username,
            &ip,
            "extensions.registry_synced",
            "registry",
            &synced.id,
            json!({
                "name": synced.name,
                "extensionsCount": synced.cached_index.as_ref().map(|i| i.extensions.len()).unwrap_or(0)
            }),
        )
        .await?;
    Ok(Json(synced))
}

pub async fn delete_registry(
    State(ctx): State<AppContext>,
    auth: AuthenticatedSession,
    ClientIp(ip): ClientIp,
    Path(id): Path<String>,
) -> Result<Json<ExtensionOkResponse>, ApiError> {
    auth.require_permission("settings.write")?;
    let deleted = ctx.db.delete_extension_registry(&id).await?;
    if !deleted {
        return Err(ApiError::from(CoreError::NotFound(format!(
            "registry '{id}' not found"
        ))));
    }
    ctx.db
        .append_audit_log(
            Some(&auth.user.id),
            &auth.user.username,
            &ip,
            "extensions.registry_deleted",
            "registry",
            &id,
            json!({}),
        )
        .await?;
    Ok(Json(ExtensionOkResponse { ok: true }))
}

// ============================================================================
// 2-Step External Install: Inspect (Stage) & Commit
// ============================================================================

pub async fn inspect_uploaded_extension(
    State(ctx): State<AppContext>,
    auth: AuthenticatedSession,
    mut multipart: Multipart,
) -> Result<Json<ExtensionInspectReport>, ApiError> {
    auth.require_any_permission(&["plugins.manage", "themes.manage"])?;

    let mut kind_str = String::new();
    let mut zip_bytes: Option<Vec<u8>> = None;
    let mut file_label = String::from("upload.zip");

    while let Some(mut field) = multipart
        .next_field()
        .await
        .map_err(|e| CoreError::Validation(format!("multipart error: {e}")))?
    {
        let name = field.name().unwrap_or_default().to_string();
        if name == "kind" {
            kind_str = field
                .text()
                .await
                .map_err(|e| CoreError::Validation(format!("failed reading kind: {e}")))?;
        } else if name == "file" || field.file_name().is_some() {
            if let Some(fname) = field.file_name() {
                file_label = fname.chars().take(120).collect();
            }
            let mut buf = Vec::new();
            while let Some(chunk) = field
                .chunk()
                .await
                .map_err(|e| CoreError::Validation(format!("failed reading zip chunk: {e}")))?
            {
                if buf.len().saturating_add(chunk.len()) > MAX_EXTERNAL_PACKAGE_BYTES {
                    return Err(ApiError::from(CoreError::Validation(
                        "uploaded extension ZIP exceeds 12 MiB limit".to_string(),
                    )));
                }
                buf.extend_from_slice(&chunk);
            }
            zip_bytes = Some(buf);
        }
    }

    let kind = ExtensionKind::parse(&kind_str)
        .map_err(|e| ApiError::from(CoreError::Validation(e.to_string())))?;
    require_kind_manage(&auth, kind)?;
    let bytes = zip_bytes.ok_or_else(|| {
        ApiError::from(CoreError::Validation(
            "multipart form must include a 'file' (.zip) field".to_string(),
        ))
    })?;

    let report = ctx
        .inspect_extension_zip(kind, bytes, "upload", &file_label, Some(&auth.user.id))
        .await?;
    Ok(Json(report))
}

pub async fn inspect_external_source(
    State(ctx): State<AppContext>,
    auth: AuthenticatedSession,
    Json(req): Json<InspectSourceRequest>,
) -> Result<Json<ExtensionInspectReport>, ApiError> {
    let kind = ExtensionKind::parse(&req.kind)
        .map_err(|e| ApiError::from(CoreError::Validation(e.to_string())))?;
    require_kind_manage(&auth, kind)?;

    let (zip_bytes, source_type, source_ref) = match req
        .source_type
        .trim()
        .to_ascii_lowercase()
        .as_str()
    {
        "url" => {
            let (bytes, final_url) = ssrf_fetch_bytes(
                &req.url,
                MAX_EXTERNAL_PACKAGE_BYTES,
                ctx.config.allow_loopback_extension_urls_for_test,
                None,
            )
            .await?;
            (bytes, "url".to_string(), final_url)
        }
        "github" => {
            let tag_opt = if req.github_tag.trim().is_empty() {
                None
            } else {
                Some(req.github_tag.as_str())
            };
            let (bytes, resolved_ref) = fetch_github_release_zip(
                &req.github_repo,
                tag_opt,
                ctx.config.allow_loopback_extension_urls_for_test,
            )
            .await?;
            (bytes, "github".to_string(), resolved_ref)
        }
        "registry" => {
            let reg = ctx
                .db
                .get_extension_registry(&req.registry_id)
                .await?
                .ok_or_else(|| {
                    ApiError::from(CoreError::NotFound(format!(
                        "registry '{}' not found",
                        req.registry_id
                    )))
                })?;
            let index = match reg.cached_index {
                Some(idx) => idx,
                None => {
                    let synced = ctx.sync_extension_registry(&reg.id).await?;
                    synced.cached_index.ok_or_else(|| {
                        CoreError::Validation("registry index is empty".to_string())
                    })?
                }
            };
            let ext = index
                .extensions
                .iter()
                .find(|e| e.kind == kind && e.id.eq_ignore_ascii_case(req.extension_id.trim()))
                .ok_or_else(|| {
                    ApiError::from(CoreError::NotFound(format!(
                        "extension '{}' not found in registry '{}'",
                        req.extension_id, reg.name
                    )))
                })?;
            let rel = if req.version.trim().is_empty() {
                ext.releases.first()
            } else {
                ext.releases
                    .iter()
                    .find(|r| r.version == req.version.trim())
            }
            .ok_or_else(|| {
                ApiError::from(CoreError::NotFound(format!(
                    "release '{}' not found for '{}'",
                    req.version, ext.id
                )))
            })?;

            let (bytes, _) = ssrf_fetch_bytes(
                &rel.download_url,
                MAX_EXTERNAL_PACKAGE_BYTES,
                ctx.config.allow_loopback_extension_urls_for_test,
                None,
            )
            .await?;
            let actual_sha = sha256_hex(&bytes);
            let expected_sha = rel.sha256.trim().to_ascii_lowercase();
            if expected_sha.len() != 64
                || !ferrous_cms_core::security::ct_eq_str(&actual_sha, &expected_sha)
            {
                return Err(ApiError::from(CoreError::Forbidden(format!(
                    "downloaded package SHA-256 ({actual_sha}) does not match registry checksum ({})",
                    rel.sha256
                ))));
            }
            (
                bytes,
                "registry".to_string(),
                format!("{}::{}@{}", reg.id, ext.id, rel.version),
            )
        }
        other => {
            return Err(ApiError::from(CoreError::Validation(format!(
                "unsupported sourceType '{other}'; expected 'url', 'github', or 'registry'"
            ))));
        }
    };

    let report = ctx
        .inspect_extension_zip(
            kind,
            zip_bytes,
            &source_type,
            &source_ref,
            Some(&auth.user.id),
        )
        .await?;
    Ok(Json(report))
}

pub async fn get_staged_preview_asset(
    State(ctx): State<AppContext>,
    auth: AuthenticatedSession,
    Path((stage_id, rel_path)): Path<(String, String)>,
) -> Result<Response, ApiError> {
    auth.require_any_permission(&["plugins.manage", "themes.manage"])?;
    let (bytes, mime) = ctx.read_staged_preview_asset(&stage_id, &rel_path).await?;
    let mut resp = Response::new(axum::body::Body::from(bytes));
    resp.headers_mut()
        .insert(header::CONTENT_TYPE, HeaderValue::from_static(mime));
    resp.headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    resp.headers_mut().insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static(
            "default-src 'none'; sandbox; style-src 'unsafe-inline'; img-src 'none'",
        ),
    );
    Ok(resp)
}

pub async fn commit_staged_extension(
    State(ctx): State<AppContext>,
    auth: AuthenticatedSession,
    ClientIp(ip): ClientIp,
    Path(stage_id): Path<String>,
    Json(mut params): Json<CommitExtensionParams>,
) -> Result<(StatusCode, Json<CommitExtensionResult>), ApiError> {
    let Some((staged_report, _)) = ctx.db.load_staged_extension(&stage_id).await? else {
        return Err(ApiError::from(CoreError::NotFound(
            "staged extension expired or not found; please re-inspect".to_string(),
        )));
    };
    require_kind_manage(&auth, staged_report.kind)?;
    if params.trust_signer_key {
        auth.require_permission("settings.write")?;
    }

    // Strictly clamp admin-supplied permissions to what the staged plugin actually requested!
    if let (Some(ref requested), Some(ref chosen)) = (
        staged_report.requested_permissions,
        params.approved_permissions.clone(),
    ) {
        params.approved_permissions = Some(clamp_permissions(requested, chosen));
    }

    let result = ctx
        .commit_staged_extension(&stage_id, params, Some(&auth.user.id))
        .await?;

    ctx.db
        .append_audit_log(
            Some(&auth.user.id),
            &auth.user.username,
            &ip,
            &format!("{}.committed_external", result.kind.as_str()),
            result.kind.as_str(),
            &result.slug,
            json!({
                "extensionId": result.extension_id,
                "version": result.version,
                "previousVersion": result.previous_version,
                "status": result.status
            }),
        )
        .await?;

    Ok((StatusCode::CREATED, Json(result)))
}

// ============================================================================
// Version History & 1-Click Rollback
// ============================================================================

pub async fn list_extension_versions(
    State(ctx): State<AppContext>,
    auth: AuthenticatedSession,
    Path((kind_raw, slug)): Path<(String, String)>,
) -> Result<Json<ExtensionVersionsListResponse>, ApiError> {
    let kind = ExtensionKind::parse(&kind_raw)
        .map_err(|e| ApiError::from(CoreError::Validation(e.to_string())))?;
    require_kind_manage(&auth, kind)?;
    let items = ctx.db.list_extension_versions(kind.as_str(), &slug).await?;
    Ok(Json(ExtensionVersionsListResponse { items }))
}

pub async fn rollback_extension(
    State(ctx): State<AppContext>,
    auth: AuthenticatedSession,
    ClientIp(ip): ClientIp,
    Path((kind_raw, slug)): Path<(String, String)>,
    Json(req): Json<RollbackExtensionRequest>,
) -> Result<Json<CommitExtensionResult>, ApiError> {
    let kind = ExtensionKind::parse(&kind_raw)
        .map_err(|e| ApiError::from(CoreError::Validation(e.to_string())))?;
    require_kind_manage(&auth, kind)?;
    let rolled = ctx
        .rollback_extension(kind, &slug, req.version.as_deref())
        .await?;
    ctx.db
        .append_audit_log(
            Some(&auth.user.id),
            &auth.user.username,
            &ip,
            &format!("{}.rolled_back", kind.as_str()),
            kind.as_str(),
            &slug,
            json!({
                "restoredVersion": rolled.version,
                "previousVersion": rolled.previous_version,
            }),
        )
        .await?;
    Ok(Json(rolled))
}
