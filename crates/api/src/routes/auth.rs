use crate::auth::{
    build_clear_session_cookie, build_session_cookie, AuthenticatedSession, PartialSession,
};
use crate::error::ApiError;
use crate::middleware::{verify_same_origin_strict, ClientIp, OptionalPeer, RequestSecure};
use axum::extract::{Path, State};
use axum::http::{header, HeaderMap, Uri};
use axum::Json;
use axum_extra::extract::cookie::CookieJar;
use chrono::{Duration, Utc};
use ferrous_cms_core::error::CoreError;
use ferrous_cms_core::models::{validate_password, PublicSession, PublicUser};
use ferrous_cms_core::security::totp::{
    build_otpauth_uri, consume_recovery_code, generate_recovery_codes, generate_totp_secret,
    render_qr_svg, verify_totp_code,
};
use ferrous_cms_core::security::{
    decrypt_secret, encrypt_secret, generate_token_hex, hash_password, sha256_hex, verify_password,
};
use ferrous_cms_core::AppContext;
use serde::{Deserialize, Serialize};
use serde_json::json;

const MAX_FAILED_ACCOUNT_LOGINS: i64 = 5;
const PARTIAL_2FA_TTL_SECS: i64 = 300; // 5 minutes to complete 2FA challenge

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LoginRequest {
    pub identifier: String,
    pub password: String,
    #[serde(default)]
    pub remember_me: bool,
}

impl std::fmt::Debug for LoginRequest {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LoginRequest")
            .field("identifier", &self.identifier)
            .field("remember_me", &self.remember_me)
            .field("password", &"[REDACTED]")
            .finish()
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AuthStateResponse {
    pub authenticated: bool,
    pub requires_2fa: bool,
    pub csrf_token: String,
    pub user: Option<PublicUser>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Verify2faRequest {
    pub code: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Verify2faResponse {
    pub authenticated: bool,
    pub csrf_token: String,
    pub user: PublicUser,
    pub used_recovery_code: bool,
    pub remaining_recovery_codes: usize,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Setup2faResponse {
    pub secret: String,
    pub otpauth_uri: String,
    pub qr_svg: String,
}

impl std::fmt::Debug for Setup2faResponse {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Setup2faResponse")
            .field("secret", &"[REDACTED]")
            .field("otpauth_uri", &"[REDACTED]")
            .field("qr_svg_len", &self.qr_svg.len())
            .finish()
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Enable2faRequest {
    pub code: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Enable2faResponse {
    pub enabled: bool,
    pub recovery_codes: Vec<String>,
}

impl std::fmt::Debug for Enable2faResponse {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Enable2faResponse")
            .field("enabled", &self.enabled)
            .field("recovery_codes_count", &self.recovery_codes.len())
            .finish()
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Disable2faRequest {
    pub current_password: String,
    pub code: String,
}

impl std::fmt::Debug for Disable2faRequest {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Disable2faRequest")
            .field("current_password", &"[REDACTED]")
            .field("code", &"[REDACTED]")
            .finish()
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChangePasswordRequest {
    pub current_password: String,
    pub new_password: String,
}

impl std::fmt::Debug for ChangePasswordRequest {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ChangePasswordRequest")
            .field("current_password", &"[REDACTED]")
            .field("new_password", &"[REDACTED]")
            .finish()
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OkResponse {
    pub ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub csrf_token: Option<String>,
}

#[allow(clippy::too_many_arguments)]
pub async fn post_login(
    State(ctx): State<AppContext>,
    OptionalPeer(peer): OptionalPeer,
    ClientIp(ip): ClientIp,
    RequestSecure(secure_cookie): RequestSecure,
    headers: HeaderMap,
    uri: Uri,
    jar: CookieJar,
    Json(req): Json<LoginRequest>,
) -> Result<(CookieJar, Json<AuthStateResponse>), ApiError> {
    if !verify_same_origin_strict(
        peer,
        &headers,
        uri.authority().map(|a| a.as_str()),
        &ctx.config,
    ) {
        return Err(ApiError::from(CoreError::Forbidden(
            "cross-origin login request rejected".to_string(),
        )));
    }
    let ip_key = format!("login:ip:{ip}");
    ctx.auth_rate_limiter.check(&ip_key)?;

    let ident = req.identifier.trim().to_ascii_lowercase();
    if ident.is_empty() || req.password.is_empty() || req.password.len() > 128 {
        ctx.auth_rate_limiter.record(&ip_key);
        return Err(ApiError::from(CoreError::Unauthorized(
            "invalid credentials".to_string(),
        )));
    }

    let user_opt = ctx.db.find_user_by_identifier(&ident).await?;
    let Some(user_rec) = user_opt else {
        // Equalize timing via dummy hash verification to reduce user enumeration signal.
        let _ = hash_password(format!("dummy-{ident}")).await;
        ctx.auth_rate_limiter.record(&ip_key);
        let _ = ctx
            .db
            .append_audit_log(
                None,
                &ident,
                &ip,
                "auth.login_failed",
                "session",
                "",
                json!({ "reason": "invalid_credentials" }),
            )
            .await;
        return Err(ApiError::from(CoreError::Unauthorized(
            "invalid credentials".to_string(),
        )));
    };

    if !user_rec.is_active {
        // Equalize timing identically to non-existent users so disabled accounts cannot be enumerated.
        let _ = hash_password(format!("disabled-{ident}")).await;
        ctx.auth_rate_limiter.record(&ip_key);
        return Err(ApiError::from(CoreError::Unauthorized(
            "invalid credentials".to_string(),
        )));
    }

    if let Some(locked_until) = user_rec.locked_until {
        if locked_until > Utc::now() {
            let secs = (locked_until - Utc::now()).num_seconds().max(1);
            return Err(ApiError::from(CoreError::RateLimited {
                retry_after_secs: u64::try_from(secs).unwrap_or(60),
            }));
        }
    }

    let password_ok = verify_password(req.password, user_rec.password_hash.clone()).await?;
    if !password_ok {
        ctx.auth_rate_limiter.record(&ip_key);
        let _ = ctx
            .db
            .record_failed_login(&user_rec.id, MAX_FAILED_ACCOUNT_LOGINS)
            .await;
        let _ = ctx
            .db
            .append_audit_log(
                Some(&user_rec.id),
                &user_rec.username,
                &ip,
                "auth.login_failed",
                "user",
                &user_rec.id,
                json!({ "reason": "bad_password" }),
            )
            .await;
        return Err(ApiError::from(CoreError::Unauthorized(
            "invalid credentials".to_string(),
        )));
    }

    ctx.auth_rate_limiter.clear(&ip_key);

    let requires_2fa = user_rec.totp_enabled;
    let raw_token = generate_token_hex(32)?;
    let token_hash = sha256_hex(raw_token.as_bytes());
    let csrf_token = generate_token_hex(32)?;
    let ua = headers
        .get(header::USER_AGENT)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");

    let full_ttl_secs = if req.remember_me {
        ctx.config.session_ttl_hours.saturating_mul(3600)
    } else {
        12 * 3600
    };
    let ttl_secs = if requires_2fa {
        PARTIAL_2FA_TTL_SECS
    } else {
        full_ttl_secs
    };
    let expires_at = Utc::now() + Duration::seconds(ttl_secs);

    ctx.db
        .create_session(
            &user_rec.id,
            &token_hash,
            &csrf_token,
            !requires_2fa,
            &ip,
            ua,
            expires_at,
        )
        .await?;

    if !requires_2fa {
        ctx.db.record_successful_login(&user_rec.id).await?;
        let _ = ctx
            .db
            .append_audit_log(
                Some(&user_rec.id),
                &user_rec.username,
                &ip,
                "auth.login",
                "user",
                &user_rec.id,
                json!({ "mfa": false }),
            )
            .await;
    }

    let public_user = ctx.db.to_public_user(user_rec).await?;
    let cookie = build_session_cookie(raw_token, secure_cookie, ttl_secs);
    Ok((
        jar.add(cookie),
        Json(AuthStateResponse {
            authenticated: !requires_2fa,
            requires_2fa,
            csrf_token,
            user: if requires_2fa {
                None
            } else {
                Some(public_user)
            },
        }),
    ))
}

pub async fn post_verify_2fa(
    State(ctx): State<AppContext>,
    partial: PartialSession,
    ClientIp(ip): ClientIp,
    RequestSecure(secure_cookie): RequestSecure,
    jar: CookieJar,
    Json(req): Json<Verify2faRequest>,
) -> Result<(CookieJar, Json<Verify2faResponse>), ApiError> {
    let rate_key = format!("2fa:{}:{}", partial.user.id, ip);
    ctx.auth_rate_limiter.check(&rate_key)?;

    let user_rec = ctx
        .db
        .get_user_by_id(&partial.user.id)
        .await?
        .ok_or_else(|| ApiError::from(CoreError::Unauthorized("user not found".into())))?;

    if !user_rec.totp_enabled {
        return Err(ApiError::from(CoreError::Validation(
            "2FA is not enabled for this account".to_string(),
        )));
    }
    let enc_secret = user_rec
        .totp_secret_enc
        .as_deref()
        .ok_or_else(|| ApiError::from(CoreError::Internal("missing TOTP secret".into())))?;
    let secret_bytes = decrypt_secret(&ctx.config.secret_key, enc_secret)?;
    let secret_str = String::from_utf8(secret_bytes)
        .map_err(|_| ApiError::from(CoreError::Internal("corrupted TOTP secret".into())))?;

    let mut used_recovery = false;
    let mut remaining_recovery = user_rec.totp_recovery_hashes.len();
    let totp_ok = verify_totp_code(&secret_str, &req.code)?;
    if !totp_ok {
        if let Some(next_hashes) = consume_recovery_code(&user_rec.totp_recovery_hashes, &req.code)
        {
            used_recovery = true;
            remaining_recovery = next_hashes.len();
            ctx.db
                .update_user_recovery_hashes(&user_rec.id, &next_hashes)
                .await?;
        } else {
            ctx.auth_rate_limiter.record(&rate_key);
            let _ = ctx
                .db
                .append_audit_log(
                    Some(&user_rec.id),
                    &user_rec.username,
                    &ip,
                    "auth.2fa_failed",
                    "user",
                    &user_rec.id,
                    json!({}),
                )
                .await;
            return Err(ApiError::from(CoreError::Unauthorized(
                "invalid 2FA or recovery code".to_string(),
            )));
        }
    }

    ctx.auth_rate_limiter.clear(&rate_key);

    // Rotate session token & CSRF token on privilege upgrade to prevent session fixation.
    let new_raw_token = generate_token_hex(32)?;
    let new_token_hash = sha256_hex(new_raw_token.as_bytes());
    let new_csrf = generate_token_hex(32)?;
    let ttl_secs = ctx.config.session_ttl_hours.saturating_mul(3600);
    let new_expires = Utc::now() + Duration::seconds(ttl_secs);

    ctx.db
        .upgrade_session_totp_and_rotate(
            &partial.session.id,
            &new_token_hash,
            &new_csrf,
            new_expires,
        )
        .await?;
    ctx.db.record_successful_login(&user_rec.id).await?;
    let _ = ctx
        .db
        .append_audit_log(
            Some(&user_rec.id),
            &user_rec.username,
            &ip,
            "auth.login",
            "user",
            &user_rec.id,
            json!({ "mfa": true, "usedRecoveryCode": used_recovery }),
        )
        .await;

    let cookie = build_session_cookie(new_raw_token, secure_cookie, ttl_secs);
    Ok((
        jar.add(cookie),
        Json(Verify2faResponse {
            authenticated: true,
            csrf_token: new_csrf,
            user: partial.user,
            used_recovery_code: used_recovery,
            remaining_recovery_codes: remaining_recovery,
        }),
    ))
}

pub async fn get_me(partial: PartialSession) -> Json<AuthStateResponse> {
    let requires_2fa = partial.user.totp_enabled && !partial.session.totp_verified;
    Json(AuthStateResponse {
        authenticated: !requires_2fa,
        requires_2fa,
        csrf_token: partial.session.csrf_token,
        user: if requires_2fa {
            None
        } else {
            Some(partial.user)
        },
    })
}

pub async fn post_logout(
    State(ctx): State<AppContext>,
    partial: PartialSession,
    ClientIp(ip): ClientIp,
    RequestSecure(secure_cookie): RequestSecure,
    jar: CookieJar,
) -> Result<(CookieJar, Json<OkResponse>), ApiError> {
    ctx.db
        .revoke_session_by_id(&partial.session.id, &partial.user.id)
        .await?;
    let _ = ctx
        .db
        .append_audit_log(
            Some(&partial.user.id),
            &partial.user.username,
            &ip,
            "auth.logout",
            "session",
            &partial.session.id,
            json!({}),
        )
        .await;
    Ok((
        jar.add(build_clear_session_cookie(secure_cookie)),
        Json(OkResponse {
            ok: true,
            csrf_token: None,
        }),
    ))
}

pub async fn post_change_password(
    State(ctx): State<AppContext>,
    auth: AuthenticatedSession,
    ClientIp(ip): ClientIp,
    RequestSecure(secure_cookie): RequestSecure,
    headers: HeaderMap,
    jar: CookieJar,
    Json(req): Json<ChangePasswordRequest>,
) -> Result<(CookieJar, Json<OkResponse>), ApiError> {
    validate_password(&req.new_password)?;
    let user_rec = ctx
        .db
        .get_user_by_id(&auth.user.id)
        .await?
        .ok_or_else(|| ApiError::from(CoreError::Unauthorized("user not found".into())))?;

    let valid = verify_password(req.current_password, user_rec.password_hash).await?;
    if !valid {
        return Err(ApiError::from(CoreError::Unauthorized(
            "current password is incorrect".to_string(),
        )));
    }

    let new_hash = hash_password(req.new_password).await?;
    ctx.db
        .update_user_password(&auth.user.id, &new_hash, true)
        .await?;

    // Re-issue a fresh verified session for the current user after revoking all old tokens.
    let ua = headers
        .get(header::USER_AGENT)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    let raw_token = generate_token_hex(32)?;
    let token_hash = sha256_hex(raw_token.as_bytes());
    let csrf_token = generate_token_hex(32)?;
    let ttl_secs = ctx.config.session_ttl_hours.saturating_mul(3600);
    let expires_at = Utc::now() + Duration::seconds(ttl_secs);

    ctx.db
        .create_session(
            &auth.user.id,
            &token_hash,
            &csrf_token,
            true,
            &ip,
            ua,
            expires_at,
        )
        .await?;
    ctx.db
        .append_audit_log(
            Some(&auth.user.id),
            &auth.user.username,
            &ip,
            "auth.password_changed",
            "user",
            &auth.user.id,
            json!({}),
        )
        .await?;

    let cookie = build_session_cookie(raw_token, secure_cookie, ttl_secs);
    Ok((
        jar.add(cookie),
        Json(OkResponse {
            ok: true,
            csrf_token: Some(csrf_token),
        }),
    ))
}

pub async fn post_setup_2fa(
    State(ctx): State<AppContext>,
    auth: AuthenticatedSession,
) -> Result<Json<Setup2faResponse>, ApiError> {
    let settings = ctx.db.get_site_settings(&ctx.config.public_url).await?;
    let secret = generate_totp_secret()?;
    let encrypted = encrypt_secret(&ctx.config.secret_key, secret.as_bytes())?;
    ctx.db
        .store_pending_totp_secret(&auth.user.id, &encrypted)
        .await?;
    let otpauth_uri = build_otpauth_uri(&settings.site_title, &auth.user.email, &secret);
    let qr_svg = render_qr_svg(&otpauth_uri)?;
    Ok(Json(Setup2faResponse {
        secret,
        otpauth_uri,
        qr_svg,
    }))
}

pub async fn post_enable_2fa(
    State(ctx): State<AppContext>,
    auth: AuthenticatedSession,
    ClientIp(ip): ClientIp,
    Json(req): Json<Enable2faRequest>,
) -> Result<Json<Enable2faResponse>, ApiError> {
    let user_rec = ctx
        .db
        .get_user_by_id(&auth.user.id)
        .await?
        .ok_or_else(|| ApiError::from(CoreError::Unauthorized("user not found".into())))?;

    let enc = user_rec.totp_secret_enc.as_deref().ok_or_else(|| {
        ApiError::from(CoreError::Validation(
            "run 2FA setup first before enabling".to_string(),
        ))
    })?;
    let raw_bytes = decrypt_secret(&ctx.config.secret_key, enc)?;
    let secret = String::from_utf8(raw_bytes)
        .map_err(|_| ApiError::from(CoreError::Internal("corrupted TOTP secret".into())))?;

    if !verify_totp_code(&secret, &req.code)? {
        return Err(ApiError::from(CoreError::Validation(
            "invalid 6-digit TOTP verification code".to_string(),
        )));
    }

    let (plain_codes, hashed_codes) = generate_recovery_codes()?;
    ctx.db
        .enable_user_totp(&auth.user.id, &hashed_codes)
        .await?;
    ctx.db
        .append_audit_log(
            Some(&auth.user.id),
            &auth.user.username,
            &ip,
            "auth.2fa_enabled",
            "user",
            &auth.user.id,
            json!({}),
        )
        .await?;

    Ok(Json(Enable2faResponse {
        enabled: true,
        recovery_codes: plain_codes,
    }))
}

pub async fn post_disable_2fa(
    State(ctx): State<AppContext>,
    auth: AuthenticatedSession,
    ClientIp(ip): ClientIp,
    Json(req): Json<Disable2faRequest>,
) -> Result<Json<OkResponse>, ApiError> {
    let user_rec = ctx
        .db
        .get_user_by_id(&auth.user.id)
        .await?
        .ok_or_else(|| ApiError::from(CoreError::Unauthorized("user not found".into())))?;

    if !user_rec.totp_enabled {
        return Err(ApiError::from(CoreError::Validation(
            "2FA is already disabled".to_string(),
        )));
    }
    let pw_ok = verify_password(req.current_password, user_rec.password_hash).await?;
    if !pw_ok {
        return Err(ApiError::from(CoreError::Unauthorized(
            "current password is incorrect".to_string(),
        )));
    }
    let enc = user_rec
        .totp_secret_enc
        .as_deref()
        .ok_or_else(|| ApiError::from(CoreError::Internal("missing TOTP secret".into())))?;
    let raw_bytes = decrypt_secret(&ctx.config.secret_key, enc)?;
    let secret = String::from_utf8(raw_bytes)
        .map_err(|_| ApiError::from(CoreError::Internal("corrupted TOTP secret".into())))?;

    let code_ok = verify_totp_code(&secret, &req.code)?
        || consume_recovery_code(&user_rec.totp_recovery_hashes, &req.code).is_some();
    if !code_ok {
        return Err(ApiError::from(CoreError::Unauthorized(
            "invalid TOTP or recovery code".to_string(),
        )));
    }

    ctx.db.disable_user_totp(&auth.user.id).await?;
    ctx.db
        .append_audit_log(
            Some(&auth.user.id),
            &auth.user.username,
            &ip,
            "auth.2fa_disabled",
            "user",
            &auth.user.id,
            json!({}),
        )
        .await?;

    Ok(Json(OkResponse {
        ok: true,
        csrf_token: None,
    }))
}

pub async fn get_sessions(
    State(ctx): State<AppContext>,
    auth: AuthenticatedSession,
) -> Result<Json<Vec<PublicSession>>, ApiError> {
    let sessions = ctx
        .db
        .list_user_sessions(&auth.user.id, &auth.session.id)
        .await?;
    Ok(Json(sessions))
}

pub async fn delete_session(
    State(ctx): State<AppContext>,
    auth: AuthenticatedSession,
    ClientIp(ip): ClientIp,
    Path(session_id): Path<String>,
) -> Result<Json<OkResponse>, ApiError> {
    let removed = ctx
        .db
        .revoke_session_by_id(&session_id, &auth.user.id)
        .await?;
    if !removed {
        return Err(ApiError::from(CoreError::NotFound(
            "session not found".to_string(),
        )));
    }
    let _ = ctx
        .db
        .append_audit_log(
            Some(&auth.user.id),
            &auth.user.username,
            &ip,
            "auth.session_revoked",
            "session",
            &session_id,
            json!({}),
        )
        .await;
    Ok(Json(OkResponse {
        ok: true,
        csrf_token: None,
    }))
}
