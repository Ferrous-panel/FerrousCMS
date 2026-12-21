use crate::auth::AuthenticatedSession;
use crate::error::ApiError;
use crate::middleware::ClientIp;
use axum::extract::{Path, State};
use axum::http::{header, HeaderValue, StatusCode};
use axum::response::Response;
use axum::Json;
use ferrous_cms_core::backup::{
    create_backup, list_backups, resolve_backup_file, restore_backup, validate_backup_filename,
};
use ferrous_cms_core::cms_models::{BackupManifest, BackupSummary};
use ferrous_cms_core::error::CoreError;
use ferrous_cms_core::AppContext;
use serde::Serialize;
use serde_json::json;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupDeleteResponse {
    pub ok: bool,
}

pub async fn get_backups(
    State(ctx): State<AppContext>,
    auth: AuthenticatedSession,
) -> Result<Json<Vec<BackupSummary>>, ApiError> {
    auth.require_permission("backups.manage")?;
    let data_dir = ctx.config.data_dir.clone();
    let list = tokio::task::spawn_blocking(move || list_backups(&data_dir))
        .await
        .map_err(|_| CoreError::Internal("list backups task failed".into()))??;
    Ok(Json(list))
}

pub async fn post_backup(
    State(ctx): State<AppContext>,
    auth: AuthenticatedSession,
    ClientIp(ip): ClientIp,
) -> Result<(StatusCode, Json<BackupSummary>), ApiError> {
    auth.require_permission("backups.manage")?;
    let summary = create_backup(&ctx, None).await?;

    ctx.db
        .append_audit_log(
            Some(&auth.user.id),
            &auth.user.username,
            &ip,
            "backup.created",
            "backup",
            &summary.filename,
            json!({ "sizeBytes": summary.size_bytes, "sha256": summary.sha256 }),
        )
        .await?;

    Ok((StatusCode::CREATED, Json(summary)))
}

pub async fn download_backup(
    State(ctx): State<AppContext>,
    auth: AuthenticatedSession,
    Path(filename): Path<String>,
) -> Result<Response, ApiError> {
    auth.require_permission("backups.manage")?;
    let clean_name = validate_backup_filename(&filename)?;
    let data_dir = ctx.config.data_dir.clone();
    let name_c = clean_name.clone();
    let path = tokio::task::spawn_blocking(move || resolve_backup_file(&data_dir, &name_c))
        .await
        .map_err(|_| CoreError::Internal("resolve backup task failed".into()))??;
    let file = tokio::fs::File::open(&path)
        .await
        .map_err(|_| CoreError::NotFound("backup archive not found".to_string()))?;
    let stream = tokio_util::io::ReaderStream::with_capacity(file, 64 * 1024);

    let mut resp = Response::new(axum::body::Body::from_stream(stream));
    resp.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/zstd"),
    );
    if let Ok(cd) = HeaderValue::from_str(&format!("attachment; filename=\"{clean_name}\"")) {
        resp.headers_mut().insert(header::CONTENT_DISPOSITION, cd);
    }
    resp.headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    Ok(resp)
}

pub async fn post_restore_backup(
    State(ctx): State<AppContext>,
    auth: AuthenticatedSession,
    ClientIp(ip): ClientIp,
    Path(filename): Path<String>,
) -> Result<Json<BackupManifest>, ApiError> {
    auth.require_permission("backups.manage")?;
    let clean_name = validate_backup_filename(&filename)?;
    let data_dir = ctx.config.data_dir.clone();
    let name_c = clean_name.clone();
    let path = tokio::task::spawn_blocking(move || resolve_backup_file(&data_dir, &name_c))
        .await
        .map_err(|_| CoreError::Internal("resolve backup task failed".into()))??;
    let manifest = restore_backup(&ctx, path).await?;

    ctx.db
        .append_audit_log(
            Some(&auth.user.id),
            &auth.user.username,
            &ip,
            "backup.restored",
            "backup",
            &clean_name,
            json!({ "filesCount": manifest.files.len(), "dbDriver": manifest.db_driver }),
        )
        .await?;

    Ok(Json(manifest))
}

pub async fn delete_backup(
    State(ctx): State<AppContext>,
    auth: AuthenticatedSession,
    ClientIp(ip): ClientIp,
    Path(filename): Path<String>,
) -> Result<Json<BackupDeleteResponse>, ApiError> {
    auth.require_permission("backups.manage")?;
    let clean_name = validate_backup_filename(&filename)?;
    let data_dir = ctx.config.data_dir.clone();
    let name_c = clean_name.clone();
    let path = tokio::task::spawn_blocking(move || resolve_backup_file(&data_dir, &name_c))
        .await
        .map_err(|_| CoreError::Internal("resolve backup task failed".into()))??;
    tokio::fs::remove_file(&path)
        .await
        .map_err(|e| CoreError::Internal(format!("remove backup failed: {e}")))?;

    ctx.db
        .append_audit_log(
            Some(&auth.user.id),
            &auth.user.username,
            &ip,
            "backup.deleted",
            "backup",
            &clean_name,
            json!({}),
        )
        .await?;

    Ok(Json(BackupDeleteResponse { ok: true }))
}
