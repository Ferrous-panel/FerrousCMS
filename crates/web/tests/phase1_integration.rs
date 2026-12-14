use anyhow::{bail, Context, Result};
use axum::body::Body;
use axum::http::{header, Method, Request, StatusCode};
use chrono::Utc;
use ferrous_cms_core::config::Config;
use ferrous_cms_core::security::totp::compute_totp_at;
use ferrous_cms_core::AppContext;
use ferrous_cms_web::build_app_router;
use http_body_util::BodyExt as _;
use rand::rngs::OsRng;
use rand::RngCore;
use serde_json::{json, Value};
use std::path::PathBuf;
use tower::ServiceExt as _;

struct TempDir(PathBuf);

impl TempDir {
    fn new(prefix: &str) -> Result<Self> {
        let mut buf = [0u8; 8];
        OsRng
            .try_fill_bytes(&mut buf)
            .map_err(|_| anyhow::anyhow!("OsRng unavailable"))?;
        let mut hex = String::with_capacity(16);
        for b in buf {
            use std::fmt::Write as _;
            let _ = write!(hex, "{b:02x}");
        }
        let dir = std::env::temp_dir().join(format!("ferrous-cms-{prefix}-{hex}"));
        std::fs::create_dir_all(&dir)?;
        Ok(Self(dir))
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn ensure(cond: bool, msg: &str) -> Result<()> {
    if cond {
        Ok(())
    } else {
        bail!("{msg}")
    }
}

fn extract_session_cookie(resp: &axum::response::Response) -> Option<String> {
    for val in resp.headers().get_all(header::SET_COOKIE) {
        if let Ok(s) = val.to_str() {
            if let Some(pair) = s.split(';').next() {
                if pair.starts_with("fcms_session=") {
                    return Some(pair.to_string());
                }
            }
        }
    }
    None
}

async fn body_string(resp: axum::response::Response) -> Result<String> {
    let bytes = resp.into_body().collect().await?.to_bytes();
    Ok(String::from_utf8_lossy(&bytes).to_string())
}

async fn body_json(resp: axum::response::Response) -> Result<Value> {
    let raw = body_string(resp).await?;
    serde_json::from_str(&raw).with_context(|| format!("invalid JSON body: {raw}"))
}

#[tokio::test]
async fn phase1_end_to_end_setup_ssr_rbac_csrf_2fa_audit_and_rate_limit() -> Result<()> {
    let tmp = TempDir::new("phase1-e2e")?;
    let db_path = tmp.0.join("cms.sqlite3");
    let db_url = format!("sqlite://{}?mode=rwc", db_path.display());
    let cfg = Config::for_test(tmp.0.clone(), db_url)?;
    let ctx = AppContext::init(cfg).await?;
    let app = build_app_router(ctx);

    // 1. Before setup: public SSR home renders Vietnamese setup prompt + strict security headers
    let home_res = app
        .clone()
        .oneshot(Request::builder().uri("/").body(Body::empty())?)
        .await?;
    ensure(home_res.status() == StatusCode::OK, "GET / must return 200")?;
    ensure(
        home_res
            .headers()
            .get(header::X_CONTENT_TYPE_OPTIONS)
            .is_some()
            && home_res.headers().get(header::X_FRAME_OPTIONS).is_some()
            && home_res
                .headers()
                .get(header::CONTENT_SECURITY_POLICY)
                .is_some()
            && home_res.headers().get("x-request-id").is_some(),
        "security headers + x-request-id must be present",
    )?;
    let home_html = body_string(home_res).await?;
    ensure(
        home_html.contains("FerrousCMS chưa được cấu hình lần đầu"),
        "pre-setup SSR HTML must show Vietnamese setup prompt",
    )?;

    // 2. Embedded Admin UI SPA serves cleanly under /admin
    let admin_res = app
        .clone()
        .oneshot(Request::builder().uri("/admin").body(Body::empty())?)
        .await?;
    ensure(
        admin_res.status() == StatusCode::OK,
        "GET /admin must return 200",
    )?;
    let admin_html = body_string(admin_res).await?;
    ensure(
        admin_html.contains("<div id=\"root\"></div>"),
        "embedded React Admin UI index.html must be served",
    )?;

    // 3. Healthz reports installed=false before setup
    let hz_pre = app
        .clone()
        .oneshot(Request::builder().uri("/healthz").body(Body::empty())?)
        .await?;
    ensure(
        hz_pre.status() == StatusCode::OK,
        "/healthz must return 200",
    )?;
    let hz_json = body_json(hz_pre).await?;
    ensure(
        hz_json.get("installed") == Some(&json!(false)),
        "expected installed=false",
    )?;
    ensure(
        hz_json.get("dbDriver") == Some(&json!("sqlite")),
        "expected sqlite driver",
    )?;

    // 4. First-run setup creates super_admin, sets HttpOnly SameSite=Strict cookie & CSRF token
    let setup_payload = json!({
        "siteTitle": "Báo Sắt Việt",
        "siteTagline": "Tin tức công nghệ thuần Rust",
        "publicUrl": "https://news.example.vn",
        "defaultLocale": "vi",
        "profile": "news",
        "adminUsername": "superadmin",
        "adminEmail": "admin@example.vn",
        "adminDisplayName": "Quản trị viên",
        "adminPassword": "SuperSecure-Password-2026!"
    });
    let setup_res = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/v1/setup/install")
                .header(header::HOST, "127.0.0.1:8080")
                .header(header::ORIGIN, "http://127.0.0.1:8080")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(setup_payload.to_string()))?,
        )
        .await?;
    ensure(
        setup_res.status() == StatusCode::CREATED,
        "initial setup must return 201 Created",
    )?;
    let set_cookie_hdr = setup_res
        .headers()
        .get(header::SET_COOKIE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_string();
    ensure(
        set_cookie_hdr.contains("HttpOnly") && set_cookie_hdr.contains("SameSite=Strict"),
        &format!("session cookie must be HttpOnly + SameSite=Strict, got: {set_cookie_hdr}"),
    )?;
    let admin_cookie = extract_session_cookie(&setup_res).context("missing fcms_session cookie")?;
    let setup_json = body_json(setup_res).await?;
    let admin_csrf = setup_json
        .get("csrfToken")
        .and_then(Value::as_str)
        .context("missing csrfToken")?
        .to_string();

    // 5. Re-running setup must be rejected with 409 Conflict
    let repeat_setup = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/v1/setup/install")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(setup_payload.to_string()))?,
        )
        .await?;
    ensure(
        repeat_setup.status() == StatusCode::CONFLICT,
        "second setup attempt must fail with 409 Conflict",
    )?;

    // 6. Public SSR now reflects site title + active news module + English locale switch
    let home_en = app
        .clone()
        .oneshot(Request::builder().uri("/?lang=en").body(Body::empty())?)
        .await?;
    let home_en_html = body_string(home_en).await?;
    ensure(
        home_en_html.contains("Báo Sắt Việt") && home_en_html.contains("News &amp; Editorial"),
        "post-setup SSR page must render site title and English module label",
    )?;

    // 7. CSRF & cross-origin protection on cookie-authenticated mutations
    let settings_body = json!({
        "siteTitle": "Báo Sắt Việt",
        "siteTagline": "Tin tức & Thương mại thuần Rust",
        "publicUrl": "https://news.example.vn",
        "defaultLocale": "vi",
        "enabledLocales": ["vi", "en"],
        "activeModules": ["news", "shop"],
        "activeTheme": "ferrous-press"
    });
    let no_csrf = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::PUT)
                .uri("/api/v1/settings")
                .header(header::COOKIE, &admin_cookie)
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(settings_body.to_string()))?,
        )
        .await?;
    ensure(
        no_csrf.status() == StatusCode::FORBIDDEN,
        "cookie mutation without X-CSRF-Token must return 403",
    )?;

    let bad_origin = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::PUT)
                .uri("/api/v1/settings")
                .header(header::HOST, "127.0.0.1:8080")
                .header(header::ORIGIN, "https://evil.attacker.test")
                .header(header::COOKIE, &admin_cookie)
                .header("x-csrf-token", &admin_csrf)
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(settings_body.to_string()))?,
        )
        .await?;
    ensure(
        bad_origin.status() == StatusCode::FORBIDDEN,
        "cross-origin cookie mutation must return 403",
    )?;

    let valid_settings = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::PUT)
                .uri("/api/v1/settings")
                .header(header::HOST, "127.0.0.1:8080")
                .header(header::ORIGIN, "http://127.0.0.1:8080")
                .header(header::COOKIE, &admin_cookie)
                .header("x-csrf-token", &admin_csrf)
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(settings_body.to_string()))?,
        )
        .await?;
    ensure(
        valid_settings.status() == StatusCode::OK,
        "valid settings update must return 200",
    )?;

    // 8. RBAC: create an `editor` user, verify editor can read dashboard but is forbidden from users.manage & audit.read
    let create_editor = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/v1/users")
                .header(header::COOKIE, &admin_cookie)
                .header("x-csrf-token", &admin_csrf)
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({
                        "username": "editor1",
                        "email": "editor1@example.vn",
                        "displayName": "Biên tập viên 1",
                        "password": "Editor-Strong-Password-2026!",
                        "roles": ["editor"]
                    })
                    .to_string(),
                ))?,
        )
        .await?;
    ensure(
        create_editor.status() == StatusCode::CREATED,
        "super_admin creating editor must return 201",
    )?;

    let editor_login = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/v1/auth/login")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({
                        "identifier": "editor1",
                        "password": "Editor-Strong-Password-2026!",
                        "rememberMe": false
                    })
                    .to_string(),
                ))?,
        )
        .await?;
    ensure(
        editor_login.status() == StatusCode::OK,
        "editor login must succeed",
    )?;
    let editor_cookie = extract_session_cookie(&editor_login).context("editor cookie")?;

    let editor_overview = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v1/system/overview")
                .header(header::COOKIE, &editor_cookie)
                .body(Body::empty())?,
        )
        .await?;
    ensure(
        editor_overview.status() == StatusCode::OK,
        "editor has dashboard.read permission",
    )?;

    let editor_audit = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v1/audit-logs")
                .header(header::COOKIE, &editor_cookie)
                .body(Body::empty())?,
        )
        .await?;
    ensure(
        editor_audit.status() == StatusCode::FORBIDDEN,
        "editor must be forbidden from audit.read",
    )?;

    // 9. TOTP 2FA full lifecycle (setup -> enable -> logout -> partial session gated -> verify with recovery code -> rotated cookie)
    let setup_2fa = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/v1/auth/2fa/setup")
                .header(header::COOKIE, &admin_cookie)
                .header("x-csrf-token", &admin_csrf)
                .body(Body::empty())?,
        )
        .await?;
    ensure(
        setup_2fa.status() == StatusCode::OK,
        "2FA setup must succeed",
    )?;
    let setup_2fa_json = body_json(setup_2fa).await?;
    let totp_secret = setup_2fa_json
        .get("secret")
        .and_then(Value::as_str)
        .context("missing TOTP secret")?
        .to_string();
    ensure(
        setup_2fa_json
            .get("qrSvg")
            .and_then(Value::as_str)
            .unwrap_or("")
            .contains("<svg"),
        "2FA setup must return server-rendered SVG QR",
    )?;

    let now_u64 = u64::try_from(Utc::now().timestamp()).unwrap_or(0);
    let totp_code = compute_totp_at(&totp_secret, now_u64)?;
    let enable_2fa = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/v1/auth/2fa/enable")
                .header(header::COOKIE, &admin_cookie)
                .header("x-csrf-token", &admin_csrf)
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(json!({ "code": totp_code }).to_string()))?,
        )
        .await?;
    ensure(
        enable_2fa.status() == StatusCode::OK,
        "2FA enable must succeed",
    )?;
    let enable_2fa_json = body_json(enable_2fa).await?;
    let recovery_code = enable_2fa_json
        .get("recoveryCodes")
        .and_then(Value::as_array)
        .and_then(|arr| arr.first())
        .and_then(Value::as_str)
        .context("missing recovery code")?
        .to_string();

    // Logout old admin session
    let logout_res = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/v1/auth/logout")
                .header(header::COOKIE, &admin_cookie)
                .header("x-csrf-token", &admin_csrf)
                .body(Body::empty())?,
        )
        .await?;
    ensure(logout_res.status() == StatusCode::OK, "logout must succeed")?;

    // Re-login with password -> must yield requires2fa=true partial session
    let login_2fa = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/v1/auth/login")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({
                        "identifier": "superadmin",
                        "password": "SuperSecure-Password-2026!",
                        "rememberMe": false
                    })
                    .to_string(),
                ))?,
        )
        .await?;
    ensure(
        login_2fa.status() == StatusCode::OK,
        "2FA password step must succeed",
    )?;
    let partial_cookie = extract_session_cookie(&login_2fa).context("partial session cookie")?;
    let login_2fa_json = body_json(login_2fa).await?;
    ensure(
        login_2fa_json.get("requires2fa") == Some(&json!(true))
            && login_2fa_json.get("authenticated") == Some(&json!(false)),
        "login with 2FA enabled must require 2FA challenge",
    )?;
    let partial_csrf = login_2fa_json
        .get("csrfToken")
        .and_then(Value::as_str)
        .context("partial csrf")?
        .to_string();

    // Partial session MUST be blocked from accessing admin endpoints
    let blocked_partial = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v1/system/overview")
                .header(header::COOKIE, &partial_cookie)
                .body(Body::empty())?,
        )
        .await?;
    ensure(
        blocked_partial.status() == StatusCode::FORBIDDEN,
        "unverified 2FA partial session must be rejected with 403",
    )?;

    // Complete 2FA challenge using one-time recovery code -> rotates session cookie
    let verify_2fa = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/v1/auth/2fa/verify")
                .header(header::COOKIE, &partial_cookie)
                .header("x-csrf-token", &partial_csrf)
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(json!({ "code": recovery_code }).to_string()))?,
        )
        .await?;
    ensure(
        verify_2fa.status() == StatusCode::OK,
        "2FA verify with recovery code must succeed",
    )?;
    let rotated_cookie = extract_session_cookie(&verify_2fa).context("rotated session cookie")?;
    ensure(
        rotated_cookie != partial_cookie,
        "session token must rotate upon 2FA verification to prevent session fixation",
    )?;
    let verify_json = body_json(verify_2fa).await?;
    ensure(
        verify_json.get("usedRecoveryCode") == Some(&json!(true))
            && verify_json.get("remainingRecoveryCodes") == Some(&json!(7)),
        "recovery code must be consumed cleanly",
    )?;

    // Old partial cookie must no longer work; rotated cookie unlocks audit log
    let stale_partial = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v1/system/overview")
                .header(header::COOKIE, &partial_cookie)
                .body(Body::empty())?,
        )
        .await?;
    ensure(
        stale_partial.status() == StatusCode::UNAUTHORIZED,
        "old pre-rotation session cookie must return 401",
    )?;

    let audit_res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v1/audit-logs?limit=50")
                .header(header::COOKIE, &rotated_cookie)
                .body(Body::empty())?,
        )
        .await?;
    ensure(
        audit_res.status() == StatusCode::OK,
        "super_admin can read audit logs",
    )?;
    let audit_json = body_json(audit_res).await?;
    ensure(
        audit_json.get("total").and_then(Value::as_i64).unwrap_or(0) >= 5,
        "audit log must record setup, settings, user creation, 2FA, and login events",
    )?;

    // 10. Brute-force rate limiter triggers 429 + Retry-After on repeated bad logins
    let mut saw_429 = false;
    for _ in 0..10 {
        let bad = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/api/v1/auth/login")
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        json!({
                            "identifier": "nonexistent_user",
                            "password": "wrong-password-123"
                        })
                        .to_string(),
                    ))?,
            )
            .await?;
        if bad.status() == StatusCode::TOO_MANY_REQUESTS {
            ensure(
                bad.headers().get(header::RETRY_AFTER).is_some(),
                "429 response must include Retry-After header",
            )?;
            saw_429 = true;
            break;
        }
    }
    ensure(
        saw_429,
        "repeated failed logins must trigger HTTP 429 rate limit",
    )?;

    Ok(())
}
