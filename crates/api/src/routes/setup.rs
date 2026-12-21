use crate::auth::build_session_cookie;
use crate::error::ApiError;
use crate::middleware::{verify_same_origin_strict, ClientIp, OptionalPeer, RequestSecure};
use axum::extract::State;
use axum::http::{header, HeaderMap, StatusCode, Uri};
use axum::Json;
use axum_extra::extract::cookie::CookieJar;
use chrono::{Duration, Utc};
use ferrous_cms_core::error::CoreError;
use ferrous_cms_core::models::{
    validate_password, PublicUser, SiteProfile, SiteSettings, CMS_VERSION,
};
use ferrous_cms_core::repo::InitialInstallParams;
use ferrous_cms_core::security::{generate_token_hex, hash_password, sha256_hex};
use ferrous_cms_core::AppContext;
use serde::{Deserialize, Serialize};

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SetupStatusResponse {
    pub installed: bool,
    pub version: String,
    pub db_driver: String,
    pub default_locale: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SetupInstallRequest {
    pub site_title: String,
    #[serde(default)]
    pub site_tagline: String,
    #[serde(default)]
    pub public_url: String,
    #[serde(default = "default_vi")]
    pub default_locale: String,
    #[serde(default = "default_profile")]
    pub profile: String,
    pub admin_username: String,
    pub admin_email: String,
    pub admin_display_name: String,
    pub admin_password: String,
}

fn default_vi() -> String {
    "vi".to_string()
}

fn default_profile() -> String {
    "news".to_string()
}

impl std::fmt::Debug for SetupInstallRequest {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SetupInstallRequest")
            .field("site_title", &self.site_title)
            .field("admin_username", &self.admin_username)
            .field("admin_email", &self.admin_email)
            .field("profile", &self.profile)
            .field("admin_password", &"[REDACTED]")
            .finish()
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SetupInstallResponse {
    pub installed: bool,
    pub csrf_token: String,
    pub user: PublicUser,
    pub settings: SiteSettings,
}

pub async fn get_setup_status(
    State(ctx): State<AppContext>,
) -> Result<Json<SetupStatusResponse>, ApiError> {
    let settings = ctx.db.get_site_settings(&ctx.config.public_url).await?;
    Ok(Json(SetupStatusResponse {
        installed: settings.installed_at.is_some(),
        version: CMS_VERSION.to_string(),
        db_driver: ctx.db.driver_name().to_string(),
        default_locale: settings.default_locale,
    }))
}

#[allow(clippy::too_many_arguments)]
pub async fn post_setup_install(
    State(ctx): State<AppContext>,
    OptionalPeer(peer): OptionalPeer,
    ClientIp(ip): ClientIp,
    RequestSecure(secure_cookie): RequestSecure,
    headers: HeaderMap,
    uri: Uri,
    jar: CookieJar,
    Json(req): Json<SetupInstallRequest>,
) -> Result<(StatusCode, CookieJar, Json<SetupInstallResponse>), ApiError> {
    if !verify_same_origin_strict(
        peer,
        &headers,
        uri.authority().map(|a| a.as_str()),
        &ctx.config,
    ) {
        return Err(ApiError::from(CoreError::Forbidden(
            "cross-origin setup request rejected".to_string(),
        )));
    }
    let rate_key = format!("setup:{ip}");
    ctx.auth_rate_limiter.check(&rate_key)?;
    ctx.auth_rate_limiter.record(&rate_key);

    if ctx.db.is_installed().await? {
        return Err(ApiError::from(CoreError::Conflict(
            "FerrousCMS is already installed".to_string(),
        )));
    }

    validate_password(&req.admin_password)?;
    let profile = SiteProfile::parse(&req.profile)?;
    let public_url = if req.public_url.trim().is_empty() {
        ctx.config.public_url.clone()
    } else {
        req.public_url.clone()
    };

    let password_hash = hash_password(req.admin_password).await?;
    let (user, settings) = ctx
        .db
        .complete_initial_setup(InitialInstallParams {
            site_title: req.site_title,
            site_tagline: req.site_tagline,
            public_url,
            default_locale: req.default_locale,
            profile,
            admin_username: req.admin_username,
            admin_email: req.admin_email,
            admin_display_name: req.admin_display_name,
            admin_password_hash: password_hash,
            ip_addr: ip.clone(),
        })
        .await?;

    // Immediately sign the newly created Super Admin in with a hardened session cookie.
    let raw_token = generate_token_hex(32)?;
    let token_hash = sha256_hex(raw_token.as_bytes());
    let csrf_token = generate_token_hex(32)?;
    let ua = headers
        .get(header::USER_AGENT)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    let ttl_secs = ctx.config.session_ttl_hours.saturating_mul(3600);
    let expires_at = Utc::now() + Duration::seconds(ttl_secs);

    ctx.db
        .create_session(
            &user.id,
            &token_hash,
            &csrf_token,
            true,
            &ip,
            ua,
            expires_at,
        )
        .await?;

    let cookie = build_session_cookie(raw_token, secure_cookie, ttl_secs);
    Ok((
        StatusCode::CREATED,
        jar.add(cookie),
        Json(SetupInstallResponse {
            installed: true,
            csrf_token,
            user,
            settings,
        }),
    ))
}
