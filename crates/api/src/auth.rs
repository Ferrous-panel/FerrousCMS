use crate::error::ApiError;
use axum::extract::FromRequestParts;
use axum::http::request::Parts;
use axum::http::{header, Method};
use axum_extra::extract::cookie::{Cookie, CookieJar, SameSite};
use ferrous_cms_core::error::CoreError;
use ferrous_cms_core::models::{PublicUser, SessionRecord};
use ferrous_cms_core::security::{ct_eq_str, sha256_hex};
use ferrous_cms_core::AppContext;

pub const SESSION_COOKIE_NAME: &str = "fcms_session";

pub fn build_session_cookie(token: String, secure: bool, max_age_secs: i64) -> Cookie<'static> {
    let mut builder = Cookie::build((SESSION_COOKIE_NAME, token))
        .path("/")
        .http_only(true)
        .same_site(SameSite::Strict)
        .max_age(time::Duration::seconds(max_age_secs.max(60)));
    if secure {
        builder = builder.secure(true);
    }
    builder.build()
}

pub fn build_clear_session_cookie(secure: bool) -> Cookie<'static> {
    let mut builder = Cookie::build((SESSION_COOKIE_NAME, String::new()))
        .path("/")
        .http_only(true)
        .same_site(SameSite::Strict)
        .max_age(time::Duration::seconds(0));
    if secure {
        builder = builder.secure(true);
    }
    builder.build()
}

/// Session that may still be awaiting 2FA verification (only allowed on `/auth/me`, `/auth/2fa/verify`, `/auth/logout`).
#[derive(Debug, Clone)]
pub struct PartialSession {
    pub session: SessionRecord,
    pub user: PublicUser,
    pub used_cookie: bool,
}

/// Fully verified authenticated session (2FA satisfied if enabled, CSRF & same-origin verified on mutations).
#[derive(Debug, Clone)]
pub struct AuthenticatedSession {
    pub session: SessionRecord,
    pub user: PublicUser,
}

impl AuthenticatedSession {
    pub fn require_permission(&self, perm: &str) -> Result<(), ApiError> {
        if self.user.has_permission(perm) {
            Ok(())
        } else {
            Err(ApiError::from(CoreError::Forbidden(format!(
                "missing required permission '{perm}'"
            ))))
        }
    }

    pub fn require_any_permission(&self, perms: &[&str]) -> Result<(), ApiError> {
        if perms.iter().any(|p| self.user.has_permission(p)) {
            Ok(())
        } else {
            Err(ApiError::from(CoreError::Forbidden(
                "insufficient permissions".to_string(),
            )))
        }
    }
}

async fn resolve_session_core(
    method: &Method,
    uri: &axum::http::Uri,
    headers: &axum::http::HeaderMap,
    peer: Option<axum::extract::ConnectInfo<std::net::SocketAddr>>,
    ctx: &AppContext,
) -> Result<PartialSession, ApiError> {
    let jar = CookieJar::from_headers(headers);
    let (raw_token, used_cookie) = if let Some(c) = jar.get(SESSION_COOKIE_NAME) {
        (c.value().to_string(), true)
    } else if let Some(auth_hdr) = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.strip_prefix("Bearer "))
    {
        (auth_hdr.trim().to_string(), false)
    } else {
        return Err(ApiError::from(CoreError::Unauthorized(
            "authentication required".to_string(),
        )));
    };

    if raw_token.len() < 32 {
        return Err(ApiError::from(CoreError::Unauthorized(
            "invalid session token".to_string(),
        )));
    }

    let token_hash = sha256_hex(raw_token.as_bytes());
    let session = ctx
        .db
        .get_session_by_token_hash(&token_hash)
        .await?
        .ok_or_else(|| {
            ApiError::from(CoreError::Unauthorized(
                "session expired or invalid".to_string(),
            ))
        })?;

    let is_mutation = matches!(
        *method,
        Method::POST | Method::PUT | Method::PATCH | Method::DELETE
    );
    if used_cookie && is_mutation {
        if !crate::middleware::verify_same_origin_strict(
            peer,
            headers,
            uri.authority().map(|a| a.as_str()),
            &ctx.config,
        ) {
            return Err(ApiError::from(CoreError::Forbidden(
                "cross-origin state-changing request rejected".to_string(),
            )));
        }
        let provided_csrf = headers
            .get("x-csrf-token")
            .and_then(|v| v.to_str().ok())
            .unwrap_or("");
        if !ct_eq_str(provided_csrf, &session.csrf_token) {
            return Err(ApiError::from(CoreError::Forbidden(
                "missing or invalid CSRF token".to_string(),
            )));
        }
    }

    let user = ctx
        .db
        .get_public_user(&session.user_id)
        .await?
        .ok_or_else(|| ApiError::from(CoreError::Unauthorized("user not found".to_string())))?;

    if !user.is_active {
        let _ = ctx.db.revoke_session_by_token_hash(&token_hash).await;
        return Err(ApiError::from(CoreError::Unauthorized(
            "account is disabled".to_string(),
        )));
    }

    Ok(PartialSession {
        session,
        user,
        used_cookie,
    })
}

async fn resolve_session_parts(
    parts: &Parts,
    ctx: &AppContext,
) -> Result<PartialSession, ApiError> {
    let peer = parts
        .extensions
        .get::<axum::extract::ConnectInfo<std::net::SocketAddr>>()
        .copied();
    resolve_session_core(&parts.method, &parts.uri, &parts.headers, peer, ctx).await
}

/// Explicitly authenticates a request (including 2FA, CSRF, and strict Same-Origin on mutations).
/// Used by routes with dynamic per-endpoint auth rules (such as Plugin REST API endpoints).
pub async fn authenticate_request(
    method: &Method,
    uri: &axum::http::Uri,
    headers: &axum::http::HeaderMap,
    peer: Option<axum::extract::ConnectInfo<std::net::SocketAddr>>,
    ctx: &AppContext,
) -> Result<AuthenticatedSession, ApiError> {
    let partial = resolve_session_core(method, uri, headers, peer, ctx).await?;
    if partial.user.totp_enabled && !partial.session.totp_verified {
        return Err(ApiError::from(CoreError::Forbidden(
            "2FA verification required".to_string(),
        )));
    }
    Ok(AuthenticatedSession {
        session: partial.session,
        user: partial.user,
    })
}

impl FromRequestParts<AppContext> for PartialSession {
    type Rejection = ApiError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppContext,
    ) -> Result<Self, Self::Rejection> {
        resolve_session_parts(parts, state).await
    }
}

impl FromRequestParts<AppContext> for AuthenticatedSession {
    type Rejection = ApiError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppContext,
    ) -> Result<Self, Self::Rejection> {
        let partial = resolve_session_parts(parts, state).await?;
        if partial.user.totp_enabled && !partial.session.totp_verified {
            return Err(ApiError::from(CoreError::Forbidden(
                "2FA verification required".to_string(),
            )));
        }
        Ok(Self {
            session: partial.session,
            user: partial.user,
        })
    }
}
