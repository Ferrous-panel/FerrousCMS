use crate::auth::AuthenticatedSession;
use crate::error::ApiError;
use crate::middleware::{verify_same_origin, ClientIp};
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::Json;
use ferrous_cms_core::error::CoreError;
use ferrous_cms_core::ferrous_cms_mod_company::{
    validate_contact_submission, ContactSubmissionInput,
};
use ferrous_cms_core::modules_repo::ContactLeadRecord;
use ferrous_cms_core::webhooks::dispatch_webhook_event;
use ferrous_cms_core::AppContext;
use serde::{Deserialize, Serialize};
use serde_json::json;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LeadsQuery {
    pub status: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateLeadStatusRequest {
    pub status: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ContactSubmitResponse {
    pub ok: bool,
    pub message: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CompanyOkResponse {
    pub ok: bool,
}

/// Public Contact Form submission endpoint (requires `company` module enabled, rate-limited, honeypot protected).
pub async fn public_submit_contact(
    State(ctx): State<AppContext>,
    headers: HeaderMap,
    ClientIp(ip): ClientIp,
    Json(req): Json<ContactSubmissionInput>,
) -> Result<(StatusCode, Json<ContactSubmitResponse>), ApiError> {
    let settings = ctx.db.get_site_settings(&ctx.config.public_url).await?;
    if !settings.active_modules.iter().any(|m| m == "company") {
        return Err(ApiError::from(CoreError::NotFound(
            "company module is disabled".to_string(),
        )));
    }
    if !verify_same_origin(&headers, None) {
        return Err(ApiError::from(CoreError::Forbidden(
            "cross-origin contact form submission rejected".to_string(),
        )));
    }
    let rate_key = format!("contact:{ip}");
    ctx.public_rate_limiter.check(&rate_key)?;
    ctx.public_rate_limiter.record(&rate_key);

    let clean_opt = validate_contact_submission(&req).map_err(CoreError::Validation)?;
    if let Some(clean) = clean_opt {
        let saved = ctx.db.create_contact_lead(clean, &ip).await?;
        ctx.db
            .append_audit_log(
                None,
                "visitor",
                &ip,
                "lead.created",
                "contact_lead",
                &saved.id,
                json!({ "email": saved.email, "sourcePage": saved.source_page }),
            )
            .await?;
        dispatch_webhook_event(
            ctx.clone(),
            "lead.created",
            json!({ "id": saved.id, "name": saved.name, "email": saved.email, "subject": saved.subject }),
        );
        ctx.run_plugin_action_hooks(
            "action:contact.submitted",
            json!({
                "id": saved.id,
                "name": saved.name,
                "email": saved.email,
                "phone": saved.phone,
                "company": saved.company,
                "subject": saved.subject,
                "message": saved.message
            }),
            "vi",
        )
        .await;
    }

    Ok((
        StatusCode::CREATED,
        Json(ContactSubmitResponse {
            ok: true,
            message: "Thank you — your message has been received.".to_string(),
        }),
    ))
}

pub async fn admin_list_leads(
    State(ctx): State<AppContext>,
    auth: AuthenticatedSession,
    Query(q): Query<LeadsQuery>,
) -> Result<Json<Vec<ContactLeadRecord>>, ApiError> {
    auth.require_any_permission(&["content.read", "settings.read", "users.manage"])?;
    Ok(Json(ctx.db.list_contact_leads(q.status.as_deref()).await?))
}

pub async fn admin_update_lead_status(
    State(ctx): State<AppContext>,
    auth: AuthenticatedSession,
    ClientIp(ip): ClientIp,
    Path(id): Path<String>,
    Json(req): Json<UpdateLeadStatusRequest>,
) -> Result<Json<CompanyOkResponse>, ApiError> {
    auth.require_any_permission(&["content.write", "settings.write"])?;
    let ok = ctx.db.update_contact_lead_status(&id, &req.status).await?;
    if !ok {
        return Err(ApiError::from(CoreError::NotFound(
            "contact lead not found".to_string(),
        )));
    }
    ctx.db
        .append_audit_log(
            Some(&auth.user.id),
            &auth.user.username,
            &ip,
            "lead.status_updated",
            "contact_lead",
            &id,
            json!({ "status": req.status }),
        )
        .await?;
    Ok(Json(CompanyOkResponse { ok: true }))
}

pub async fn admin_delete_lead(
    State(ctx): State<AppContext>,
    auth: AuthenticatedSession,
    ClientIp(ip): ClientIp,
    Path(id): Path<String>,
) -> Result<Json<CompanyOkResponse>, ApiError> {
    auth.require_any_permission(&["content.publish", "settings.write"])?;
    let ok = ctx.db.delete_contact_lead(&id).await?;
    if !ok {
        return Err(ApiError::from(CoreError::NotFound(
            "contact lead not found".to_string(),
        )));
    }
    ctx.db
        .append_audit_log(
            Some(&auth.user.id),
            &auth.user.username,
            &ip,
            "lead.deleted",
            "contact_lead",
            &id,
            json!({}),
        )
        .await?;
    Ok(Json(CompanyOkResponse { ok: true }))
}
