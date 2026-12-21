use crate::auth::AuthenticatedSession;
use crate::error::ApiError;
use crate::middleware::ClientIp;
use axum::extract::{Multipart, Path, Query, State};
use axum::http::StatusCode;
use axum::Json;
use ferrous_cms_core::cms_models::{LocalizedMap, MediaItem};
use ferrous_cms_core::cms_repo::InsertMediaParams;
use ferrous_cms_core::error::CoreError;
use ferrous_cms_core::media::{process_and_store_image, remove_media_files, MAX_UPLOAD_BYTES};
use ferrous_cms_core::webhooks::dispatch_webhook_event;
use ferrous_cms_core::AppContext;
use serde::{Deserialize, Serialize};
use serde_json::json;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MediaListQuery {
    pub limit: Option<i64>,
    pub offset: Option<i64>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateMediaMetaRequest {
    #[serde(default)]
    pub alt: LocalizedMap,
    #[serde(default)]
    pub caption: LocalizedMap,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MediaDeleteResponse {
    pub ok: bool,
}

pub async fn list_media(
    State(ctx): State<AppContext>,
    auth: AuthenticatedSession,
    Query(q): Query<MediaListQuery>,
) -> Result<Json<Vec<MediaItem>>, ApiError> {
    auth.require_permission("media.read")?;
    let items = ctx
        .db
        .list_media_items(q.limit.unwrap_or(60), q.offset.unwrap_or(0))
        .await?;
    Ok(Json(items))
}

pub async fn upload_media(
    State(ctx): State<AppContext>,
    auth: AuthenticatedSession,
    ClientIp(ip): ClientIp,
    mut multipart: Multipart,
) -> Result<(StatusCode, Json<MediaItem>), ApiError> {
    auth.require_permission("media.upload")?;

    let mut file_name: Option<String> = None;
    let mut file_bytes: Option<Vec<u8>> = None;
    let mut alt = LocalizedMap::new();
    let mut caption = LocalizedMap::new();

    while let Some(mut field) = multipart.next_field().await.map_err(|e| {
        ApiError::from(CoreError::Validation(format!(
            "invalid multipart form: {e}"
        )))
    })? {
        let name = field.name().unwrap_or("").to_string();
        if name == "file" {
            let orig_name = field.file_name().unwrap_or("upload.png").to_string();
            let mut buf = Vec::new();
            while let Some(chunk) = field.chunk().await.map_err(|e| {
                ApiError::from(CoreError::Validation(format!(
                    "failed to read upload chunk: {e}"
                )))
            })? {
                if buf.len().saturating_add(chunk.len()) > MAX_UPLOAD_BYTES {
                    return Err(ApiError::from(CoreError::Validation(format!(
                        "uploaded file exceeds {} MiB limit",
                        MAX_UPLOAD_BYTES / (1024 * 1024)
                    ))));
                }
                buf.extend_from_slice(&chunk);
            }
            file_name = Some(orig_name);
            file_bytes = Some(buf);
        } else if matches!(name.as_str(), "altVi" | "altEn" | "captionVi" | "captionEn") {
            let text = field.text().await.unwrap_or_default();
            let clean: String = text.trim().chars().take(300).collect();
            if !clean.is_empty() {
                match name.as_str() {
                    "altVi" => {
                        alt.insert("vi".to_string(), clean);
                    }
                    "altEn" => {
                        alt.insert("en".to_string(), clean);
                    }
                    "captionVi" => {
                        caption.insert("vi".to_string(), clean);
                    }
                    "captionEn" => {
                        caption.insert("en".to_string(), clean);
                    }
                    _ => {}
                }
            }
        }
    }

    let (orig_name, raw_bytes) = match (file_name, file_bytes) {
        (Some(n), Some(b)) => (n, b),
        _ => {
            return Err(ApiError::from(CoreError::Validation(
                "multipart form must include a 'file' field".to_string(),
            )));
        }
    };

    let processed =
        process_and_store_image(ctx.config.data_dir.clone(), orig_name, raw_bytes).await?;

    let insert_res = ctx
        .db
        .insert_media_item(InsertMediaParams {
            id: processed.id.clone(),
            filename: processed.filename.clone(),
            storage_path: processed.storage_path.clone(),
            mime_type: processed.mime_type.clone(),
            size_bytes: processed.size_bytes,
            width: processed.width,
            height: processed.height,
            sha256: processed.sha256.clone(),
            alt,
            caption,
            variants: processed.variants.clone(),
            uploaded_by: Some(auth.user.id.clone()),
        })
        .await;

    let item = match insert_res {
        Ok(item) => item,
        Err(err) => {
            let data_dir = ctx.config.data_dir.clone();
            let sp = processed.storage_path;
            let vars = processed.variants;
            let _ = tokio::task::spawn_blocking(move || remove_media_files(&data_dir, &sp, &vars))
                .await;
            return Err(ApiError::from(err));
        }
    };

    ctx.db
        .append_audit_log(
            Some(&auth.user.id),
            &auth.user.username,
            &ip,
            "media.uploaded",
            "media",
            &item.id,
            json!({
                "filename": item.filename,
                "mimeType": item.mime_type,
                "sizeBytes": item.size_bytes,
                "width": item.width,
                "height": item.height
            }),
        )
        .await?;

    dispatch_webhook_event(
        ctx.clone(),
        "media.uploaded",
        json!({ "id": item.id, "url": item.url, "mimeType": item.mime_type }),
    );
    ctx.run_plugin_action_hooks(
        "action:media.uploaded",
        json!({
            "id": item.id,
            "filename": item.filename,
            "url": item.url,
            "mimeType": item.mime_type,
            "sizeBytes": item.size_bytes
        }),
        "vi",
    )
    .await;

    Ok((StatusCode::CREATED, Json(item)))
}

pub async fn update_media_meta(
    State(ctx): State<AppContext>,
    auth: AuthenticatedSession,
    ClientIp(ip): ClientIp,
    Path(id): Path<String>,
    Json(req): Json<UpdateMediaMetaRequest>,
) -> Result<Json<MediaItem>, ApiError> {
    auth.require_any_permission(&["media.upload", "media.delete"])?;
    let updated = ctx.db.update_media_meta(&id, req.alt, req.caption).await?;
    ctx.db
        .append_audit_log(
            Some(&auth.user.id),
            &auth.user.username,
            &ip,
            "media.updated",
            "media",
            &updated.id,
            json!({ "filename": updated.filename }),
        )
        .await?;
    Ok(Json(updated))
}

pub async fn delete_media(
    State(ctx): State<AppContext>,
    auth: AuthenticatedSession,
    ClientIp(ip): ClientIp,
    Path(id): Path<String>,
) -> Result<Json<MediaDeleteResponse>, ApiError> {
    auth.require_permission("media.delete")?;
    let deleted =
        ctx.db.delete_media_item(&id).await?.ok_or_else(|| {
            ApiError::from(CoreError::NotFound("media item not found".to_string()))
        })?;

    let data_dir = ctx.config.data_dir.clone();
    let sp = deleted.storage_path.clone();
    let vars = deleted.variants.clone();
    let _ = tokio::task::spawn_blocking(move || remove_media_files(&data_dir, &sp, &vars)).await;

    ctx.db
        .append_audit_log(
            Some(&auth.user.id),
            &auth.user.username,
            &ip,
            "media.deleted",
            "media",
            &deleted.id,
            json!({ "filename": deleted.filename }),
        )
        .await?;

    Ok(Json(MediaDeleteResponse { ok: true }))
}
