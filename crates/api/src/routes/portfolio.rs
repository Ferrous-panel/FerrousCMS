use crate::auth::AuthenticatedSession;
use crate::error::ApiError;
use crate::middleware::ClientIp;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::Json;
use ferrous_cms_core::error::CoreError;
use ferrous_cms_core::modules_repo::{PortfolioProjectRecord, SavePortfolioProjectInput};
use ferrous_cms_core::AppContext;
use serde::{Deserialize, Serialize};
use serde_json::json;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PortfolioQuery {
    pub status: Option<String>,
    pub locale: Option<String>,
    pub tag: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PortfolioOkResponse {
    pub ok: bool,
}

pub async fn admin_list_projects(
    State(ctx): State<AppContext>,
    auth: AuthenticatedSession,
    Query(q): Query<PortfolioQuery>,
) -> Result<Json<Vec<PortfolioProjectRecord>>, ApiError> {
    auth.require_permission("content.read")?;
    let items = ctx
        .db
        .list_portfolio_projects(q.status.as_deref(), q.locale.as_deref(), q.tag.as_deref())
        .await?;
    Ok(Json(items))
}

pub async fn admin_create_project(
    State(ctx): State<AppContext>,
    auth: AuthenticatedSession,
    ClientIp(ip): ClientIp,
    Json(req): Json<SavePortfolioProjectInput>,
) -> Result<(StatusCode, Json<PortfolioProjectRecord>), ApiError> {
    auth.require_permission("content.write")?;
    let saved = ctx.db.save_portfolio_project(None, req).await?;
    ctx.db
        .append_audit_log(
            Some(&auth.user.id),
            &auth.user.username,
            &ip,
            "portfolio.created",
            "portfolio_project",
            &saved.id,
            json!({ "slug": saved.slug, "status": saved.status }),
        )
        .await?;
    Ok((StatusCode::CREATED, Json(saved)))
}

pub async fn admin_update_project(
    State(ctx): State<AppContext>,
    auth: AuthenticatedSession,
    ClientIp(ip): ClientIp,
    Path(id): Path<String>,
    Json(req): Json<SavePortfolioProjectInput>,
) -> Result<Json<PortfolioProjectRecord>, ApiError> {
    auth.require_permission("content.write")?;
    let saved = ctx.db.save_portfolio_project(Some(&id), req).await?;
    ctx.db
        .append_audit_log(
            Some(&auth.user.id),
            &auth.user.username,
            &ip,
            "portfolio.updated",
            "portfolio_project",
            &saved.id,
            json!({ "slug": saved.slug, "status": saved.status }),
        )
        .await?;
    Ok(Json(saved))
}

pub async fn admin_delete_project(
    State(ctx): State<AppContext>,
    auth: AuthenticatedSession,
    ClientIp(ip): ClientIp,
    Path(id): Path<String>,
) -> Result<Json<PortfolioOkResponse>, ApiError> {
    auth.require_any_permission(&["content.publish", "content.write"])?;
    let deleted = ctx.db.delete_portfolio_project(&id).await?;
    if !deleted {
        return Err(ApiError::from(CoreError::NotFound(
            "portfolio project not found".to_string(),
        )));
    }
    ctx.db
        .append_audit_log(
            Some(&auth.user.id),
            &auth.user.username,
            &ip,
            "portfolio.deleted",
            "portfolio_project",
            &id,
            json!({}),
        )
        .await?;
    Ok(Json(PortfolioOkResponse { ok: true }))
}
