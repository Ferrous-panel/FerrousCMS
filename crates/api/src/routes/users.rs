use crate::auth::AuthenticatedSession;
use crate::error::ApiError;
use crate::middleware::ClientIp;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::Json;
use ferrous_cms_core::error::CoreError;
use ferrous_cms_core::models::{validate_password, PublicUser, RoleWithPermissions};
use ferrous_cms_core::repo::{CreateUserParams, UpdateUserParams};
use ferrous_cms_core::security::hash_password;
use ferrous_cms_core::AppContext;
use serde::{Deserialize, Serialize};
use serde_json::json;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateUserRequest {
    pub username: String,
    pub email: String,
    pub display_name: String,
    pub password: String,
    #[serde(default)]
    pub bio: String,
    #[serde(default = "default_vi")]
    pub locale: String,
    #[serde(default = "default_true")]
    pub is_active: bool,
    pub roles: Vec<String>,
}

fn default_vi() -> String {
    "vi".to_string()
}

const fn default_true() -> bool {
    true
}

impl std::fmt::Debug for CreateUserRequest {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CreateUserRequest")
            .field("username", &self.username)
            .field("email", &self.email)
            .field("roles", &self.roles)
            .field("password", &"[REDACTED]")
            .finish()
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateUserRequest {
    pub display_name: Option<String>,
    pub email: Option<String>,
    pub bio: Option<String>,
    pub locale: Option<String>,
    pub is_active: Option<bool>,
    pub roles: Option<Vec<String>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResetPasswordRequest {
    pub new_password: String,
}

impl std::fmt::Debug for ResetPasswordRequest {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ResetPasswordRequest")
            .field("new_password", &"[REDACTED]")
            .finish()
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SimpleStatusResponse {
    pub ok: bool,
}

pub async fn list_roles(
    State(ctx): State<AppContext>,
    auth: AuthenticatedSession,
) -> Result<Json<Vec<RoleWithPermissions>>, ApiError> {
    auth.require_any_permission(&["roles.read", "users.read", "users.manage"])?;
    let roles = ctx.db.list_roles_with_permissions().await?;
    Ok(Json(roles))
}

pub async fn list_users(
    State(ctx): State<AppContext>,
    auth: AuthenticatedSession,
) -> Result<Json<Vec<PublicUser>>, ApiError> {
    auth.require_any_permission(&["users.read", "users.manage"])?;
    let users = ctx.db.list_users().await?;
    Ok(Json(users))
}

fn is_super_admin_roles(roles: &[String]) -> bool {
    roles.iter().any(|r| r == "super_admin")
}

pub async fn create_user(
    State(ctx): State<AppContext>,
    auth: AuthenticatedSession,
    ClientIp(ip): ClientIp,
    Json(req): Json<CreateUserRequest>,
) -> Result<(StatusCode, Json<PublicUser>), ApiError> {
    auth.require_permission("users.manage")?;
    if !is_super_admin_roles(&auth.user.roles) && is_super_admin_roles(&req.roles) {
        return Err(ApiError::from(CoreError::Forbidden(
            "only a super_admin may assign the super_admin role".to_string(),
        )));
    }
    validate_password(&req.password)?;
    let password_hash = hash_password(req.password).await?;
    let created = ctx
        .db
        .create_user(CreateUserParams {
            username: req.username,
            email: req.email,
            display_name: req.display_name,
            password_hash,
            bio: req.bio,
            locale: req.locale,
            is_active: req.is_active,
            role_slugs: req.roles,
        })
        .await?;

    ctx.db
        .append_audit_log(
            Some(&auth.user.id),
            &auth.user.username,
            &ip,
            "user.created",
            "user",
            &created.id,
            json!({ "username": created.username, "roles": created.roles }),
        )
        .await?;

    Ok((StatusCode::CREATED, Json(created)))
}

pub async fn update_user(
    State(ctx): State<AppContext>,
    auth: AuthenticatedSession,
    ClientIp(ip): ClientIp,
    Path(target_id): Path<String>,
    Json(req): Json<UpdateUserRequest>,
) -> Result<Json<PublicUser>, ApiError> {
    auth.require_permission("users.manage")?;
    let caller_is_super = is_super_admin_roles(&auth.user.roles);
    if !caller_is_super {
        if let Some(ref roles) = req.roles {
            if is_super_admin_roles(roles) {
                return Err(ApiError::from(CoreError::Forbidden(
                    "only a super_admin may assign the super_admin role".to_string(),
                )));
            }
        }
        if let Some(existing) = ctx.db.get_public_user(&target_id).await? {
            if is_super_admin_roles(&existing.roles) {
                return Err(ApiError::from(CoreError::Forbidden(
                    "only a super_admin may modify a super_admin account".to_string(),
                )));
            }
        }
    }
    let updated = ctx
        .db
        .update_user(
            &target_id,
            &auth.user.id,
            UpdateUserParams {
                display_name: req.display_name,
                email: req.email,
                bio: req.bio,
                locale: req.locale,
                is_active: req.is_active,
                role_slugs: req.roles,
            },
        )
        .await?;

    ctx.db
        .append_audit_log(
            Some(&auth.user.id),
            &auth.user.username,
            &ip,
            "user.updated",
            "user",
            &updated.id,
            json!({ "username": updated.username, "isActive": updated.is_active, "roles": updated.roles }),
        )
        .await?;

    Ok(Json(updated))
}

pub async fn reset_user_password(
    State(ctx): State<AppContext>,
    auth: AuthenticatedSession,
    ClientIp(ip): ClientIp,
    Path(target_id): Path<String>,
    Json(req): Json<ResetPasswordRequest>,
) -> Result<Json<SimpleStatusResponse>, ApiError> {
    auth.require_permission("users.manage")?;
    validate_password(&req.new_password)?;
    let target = ctx
        .db
        .get_user_by_id(&target_id)
        .await?
        .ok_or_else(|| ApiError::from(CoreError::NotFound("user not found".to_string())))?;
    if !is_super_admin_roles(&auth.user.roles) {
        if let Some(target_pub) = ctx.db.get_public_user(&target.id).await? {
            if is_super_admin_roles(&target_pub.roles) {
                return Err(ApiError::from(CoreError::Forbidden(
                    "only a super_admin may reset a super_admin password".to_string(),
                )));
            }
        }
    }

    let hash = hash_password(req.new_password).await?;
    ctx.db.update_user_password(&target.id, &hash, true).await?;

    ctx.db
        .append_audit_log(
            Some(&auth.user.id),
            &auth.user.username,
            &ip,
            "user.password_reset",
            "user",
            &target.id,
            json!({ "username": target.username }),
        )
        .await?;

    Ok(Json(SimpleStatusResponse { ok: true }))
}

pub async fn delete_user(
    State(ctx): State<AppContext>,
    auth: AuthenticatedSession,
    ClientIp(ip): ClientIp,
    Path(target_id): Path<String>,
) -> Result<Json<SimpleStatusResponse>, ApiError> {
    auth.require_permission("users.manage")?;
    let target = ctx
        .db
        .get_user_by_id(&target_id)
        .await?
        .ok_or_else(|| ApiError::from(CoreError::NotFound("user not found".to_string())))?;
    if !is_super_admin_roles(&auth.user.roles) {
        if let Some(target_pub) = ctx.db.get_public_user(&target.id).await? {
            if is_super_admin_roles(&target_pub.roles) {
                return Err(ApiError::from(CoreError::Forbidden(
                    "only a super_admin may delete a super_admin account".to_string(),
                )));
            }
        }
    }

    ctx.db.delete_user(&target_id, &auth.user.id).await?;

    ctx.db
        .append_audit_log(
            Some(&auth.user.id),
            &auth.user.username,
            &ip,
            "user.deleted",
            "user",
            &target.id,
            json!({ "username": target.username }),
        )
        .await?;

    Ok(Json(SimpleStatusResponse { ok: true }))
}
