use crate::auth::AuthenticatedSession;
use crate::error::ApiError;
use crate::middleware::ClientIp;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::Json;
use ferrous_cms_core::cms_models::{PublicWebhook, WebhookDeliveryRecord};
use ferrous_cms_core::error::CoreError;
use ferrous_cms_core::security::{encrypt_secret, generate_token_hex};
use ferrous_cms_core::webhooks::{
    deliver_webhook_now, validate_webhook_events, validate_webhook_url_syntax,
};
use ferrous_cms_core::AppContext;
use serde::{Deserialize, Serialize};
use serde_json::json;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveWebhookRequest {
    pub name: String,
    pub target_url: String,
    pub events: Vec<String>,
    #[serde(default = "default_true")]
    pub is_active: bool,
}

const fn default_true() -> bool {
    true
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CreatedWebhookResponse {
    pub webhook: PublicWebhook,
    /// Returned ONLY ONCE upon creation so operators can verify `X-FerrousCMS-Signature`.
    pub signing_secret: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeliveriesQuery {
    pub limit: Option<i64>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WebhookTestResponse {
    pub status_code: Option<i64>,
    pub response_snippet: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WebhookDeleteResponse {
    pub ok: bool,
}

pub async fn list_webhooks(
    State(ctx): State<AppContext>,
    auth: AuthenticatedSession,
) -> Result<Json<Vec<PublicWebhook>>, ApiError> {
    auth.require_any_permission(&["webhooks.manage", "settings.write"])?;
    let hooks = ctx.db.list_webhooks().await?;
    Ok(Json(hooks))
}

pub async fn create_webhook(
    State(ctx): State<AppContext>,
    auth: AuthenticatedSession,
    ClientIp(ip): ClientIp,
    Json(req): Json<SaveWebhookRequest>,
) -> Result<(StatusCode, Json<CreatedWebhookResponse>), ApiError> {
    auth.require_any_permission(&["webhooks.manage", "settings.write"])?;
    let parsed_url = validate_webhook_url_syntax(&req.target_url)?;
    let events = validate_webhook_events(&req.events)?;

    let raw_secret = format!("whsec_{}", generate_token_hex(24)?);
    let secret_enc = encrypt_secret(&ctx.config.secret_key, raw_secret.as_bytes())?;

    let webhook = ctx
        .db
        .create_webhook(
            &req.name,
            parsed_url.as_str(),
            &secret_enc,
            events,
            req.is_active,
        )
        .await?;

    ctx.db
        .append_audit_log(
            Some(&auth.user.id),
            &auth.user.username,
            &ip,
            "webhook.created",
            "webhook",
            &webhook.id,
            json!({ "name": webhook.name, "targetUrl": webhook.target_url, "events": webhook.events }),
        )
        .await?;

    Ok((
        StatusCode::CREATED,
        Json(CreatedWebhookResponse {
            webhook,
            signing_secret: raw_secret,
        }),
    ))
}

pub async fn update_webhook(
    State(ctx): State<AppContext>,
    auth: AuthenticatedSession,
    ClientIp(ip): ClientIp,
    Path(id): Path<String>,
    Json(req): Json<SaveWebhookRequest>,
) -> Result<Json<PublicWebhook>, ApiError> {
    auth.require_any_permission(&["webhooks.manage", "settings.write"])?;
    let parsed_url = validate_webhook_url_syntax(&req.target_url)?;
    let events = validate_webhook_events(&req.events)?;

    let updated = ctx
        .db
        .update_webhook(&id, &req.name, parsed_url.as_str(), events, req.is_active)
        .await?;

    ctx.db
        .append_audit_log(
            Some(&auth.user.id),
            &auth.user.username,
            &ip,
            "webhook.updated",
            "webhook",
            &updated.id,
            json!({ "name": updated.name, "isActive": updated.is_active }),
        )
        .await?;

    Ok(Json(updated))
}

pub async fn delete_webhook(
    State(ctx): State<AppContext>,
    auth: AuthenticatedSession,
    ClientIp(ip): ClientIp,
    Path(id): Path<String>,
) -> Result<Json<WebhookDeleteResponse>, ApiError> {
    auth.require_any_permission(&["webhooks.manage", "settings.write"])?;
    let deleted = ctx.db.delete_webhook(&id).await?;
    if !deleted {
        return Err(ApiError::from(CoreError::NotFound(
            "webhook not found".to_string(),
        )));
    }
    ctx.db
        .append_audit_log(
            Some(&auth.user.id),
            &auth.user.username,
            &ip,
            "webhook.deleted",
            "webhook",
            &id,
            json!({}),
        )
        .await?;
    Ok(Json(WebhookDeleteResponse { ok: true }))
}

pub async fn list_deliveries(
    State(ctx): State<AppContext>,
    auth: AuthenticatedSession,
    Path(id): Path<String>,
    Query(q): Query<DeliveriesQuery>,
) -> Result<Json<Vec<WebhookDeliveryRecord>>, ApiError> {
    auth.require_any_permission(&["webhooks.manage", "settings.write"])?;
    let deliveries = ctx
        .db
        .list_webhook_deliveries(&id, q.limit.unwrap_or(50))
        .await?;
    Ok(Json(deliveries))
}

pub async fn test_webhook(
    State(ctx): State<AppContext>,
    auth: AuthenticatedSession,
    ClientIp(ip): ClientIp,
    Path(id): Path<String>,
) -> Result<Json<WebhookTestResponse>, ApiError> {
    auth.require_any_permission(&["webhooks.manage", "settings.write"])?;
    let hook = ctx
        .db
        .get_webhook_record(&id)
        .await?
        .ok_or_else(|| ApiError::from(CoreError::NotFound("webhook not found".to_string())))?;

    let (status_code, response_snippet) = deliver_webhook_now(
        &ctx,
        &hook,
        "webhook.test",
        json!({ "triggeredBy": auth.user.username, "webhookId": hook.id }),
    )
    .await?;

    ctx.db
        .append_audit_log(
            Some(&auth.user.id),
            &auth.user.username,
            &ip,
            "webhook.tested",
            "webhook",
            &hook.id,
            json!({ "statusCode": status_code }),
        )
        .await?;

    Ok(Json(WebhookTestResponse {
        status_code,
        response_snippet,
    }))
}
