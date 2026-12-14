use crate::auth::AuthenticatedSession;
use crate::error::ApiError;
use crate::middleware::ClientIp;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::Json;
use ferrous_cms_core::cms_models::{MenuItemNode, MenuRecord};
use ferrous_cms_core::error::CoreError;
use ferrous_cms_core::webhooks::dispatch_webhook_event;
use ferrous_cms_core::AppContext;
use serde::{Deserialize, Serialize};
use serde_json::json;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveMenuRequest {
    pub slug: String,
    pub name: String,
    pub location: String,
    #[serde(default = "default_vi")]
    pub locale: String,
    #[serde(default)]
    pub items: Vec<MenuItemNode>,
}

fn default_vi() -> String {
    "vi".to_string()
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MenuDeleteResponse {
    pub ok: bool,
}

pub async fn list_menus(
    State(ctx): State<AppContext>,
    auth: AuthenticatedSession,
) -> Result<Json<Vec<MenuRecord>>, ApiError> {
    auth.require_any_permission(&["menus.manage", "content.read", "settings.read"])?;
    let menus = ctx.db.list_menus().await?;
    Ok(Json(menus))
}

pub async fn create_menu(
    State(ctx): State<AppContext>,
    auth: AuthenticatedSession,
    ClientIp(ip): ClientIp,
    Json(req): Json<SaveMenuRequest>,
) -> Result<(StatusCode, Json<MenuRecord>), ApiError> {
    auth.require_permission("menus.manage")?;
    let saved = ctx
        .db
        .save_menu(
            None,
            &req.slug,
            &req.name,
            &req.location,
            &req.locale,
            req.items,
        )
        .await?;

    ctx.db
        .append_audit_log(
            Some(&auth.user.id),
            &auth.user.username,
            &ip,
            "menu.created",
            "menu",
            &saved.id,
            json!({ "slug": saved.slug, "location": saved.location, "locale": saved.locale }),
        )
        .await?;

    dispatch_webhook_event(
        ctx.clone(),
        "menu.updated",
        json!({ "id": saved.id, "slug": saved.slug, "location": saved.location }),
    );

    Ok((StatusCode::CREATED, Json(saved)))
}

pub async fn update_menu(
    State(ctx): State<AppContext>,
    auth: AuthenticatedSession,
    ClientIp(ip): ClientIp,
    Path(id): Path<String>,
    Json(req): Json<SaveMenuRequest>,
) -> Result<Json<MenuRecord>, ApiError> {
    auth.require_permission("menus.manage")?;
    let saved = ctx
        .db
        .save_menu(
            Some(&id),
            &req.slug,
            &req.name,
            &req.location,
            &req.locale,
            req.items,
        )
        .await?;

    ctx.db
        .append_audit_log(
            Some(&auth.user.id),
            &auth.user.username,
            &ip,
            "menu.updated",
            "menu",
            &saved.id,
            json!({ "slug": saved.slug, "location": saved.location, "locale": saved.locale }),
        )
        .await?;

    dispatch_webhook_event(
        ctx.clone(),
        "menu.updated",
        json!({ "id": saved.id, "slug": saved.slug, "location": saved.location }),
    );

    Ok(Json(saved))
}

pub async fn delete_menu(
    State(ctx): State<AppContext>,
    auth: AuthenticatedSession,
    ClientIp(ip): ClientIp,
    Path(id): Path<String>,
) -> Result<Json<MenuDeleteResponse>, ApiError> {
    auth.require_permission("menus.manage")?;
    let deleted = ctx.db.delete_menu(&id).await?;
    if !deleted {
        return Err(ApiError::from(CoreError::NotFound(
            "menu not found".to_string(),
        )));
    }

    ctx.db
        .append_audit_log(
            Some(&auth.user.id),
            &auth.user.username,
            &ip,
            "menu.deleted",
            "menu",
            &id,
            json!({}),
        )
        .await?;

    dispatch_webhook_event(ctx.clone(), "menu.updated", json!({ "deletedId": id }));

    Ok(Json(MenuDeleteResponse { ok: true }))
}
