use axum::body::Body;
use axum::http::{header, Method, Request, StatusCode};
use ferrous_cms_core::config::{redact_database_url, Config, FileConfig};
use ferrous_cms_core::models::{SiteProfile, SiteSettings};
use ferrous_cms_core::repo::InitialInstallParams;
use ferrous_cms_core::security::hash_password;
use ferrous_cms_core::AppContext;
use ferrous_cms_web::build_app_router;
use http_body_util::BodyExt as _;
use std::path::PathBuf;
use tower::ServiceExt as _;

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error + Send + Sync>>;

fn ensure(cond: bool, msg: &str) -> TestResult {
    if cond {
        Ok(())
    } else {
        Err(msg.to_string().into())
    }
}

struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> TestResult<Self> {
        let mut raw = [0u8; 8];
        rand::RngCore::fill_bytes(&mut rand::rngs::OsRng, &mut raw);
        let mut hex = String::with_capacity(16);
        for b in raw {
            use std::fmt::Write as _;
            let _ = write!(hex, "{b:02x}");
        }
        let dir = std::env::temp_dir().join(format!("ferrous-cms-{tag}-{hex}"));
        std::fs::create_dir_all(&dir)?;
        Ok(Self(dir))
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[tokio::test]
async fn phase7_security_redaction_headers_body_caps_seo_and_wcag_landmarks() -> TestResult {
    // 1. Secret redaction in Debug output of Config / FileConfig / redact_database_url
    let pg_url = "postgres://fcms_user:SuperSecretPgPass99@127.0.0.1:5432/fcms_news";
    let redacted = redact_database_url(pg_url);
    ensure(
        !redacted.contains("SuperSecretPgPass99") && redacted.contains("REDACTED"),
        "redact_database_url must mask PostgreSQL password",
    )?;

    let fc = FileConfig {
        database_url: pg_url.to_string(),
        ..FileConfig::default()
    };
    let fc_dbg = format!("{fc:?}");
    ensure(
        !fc_dbg.contains("SuperSecretPgPass99"),
        "FileConfig Debug output must never leak DB password",
    )?;

    let tmp = TempDir::new("phase7")?;
    let mut cfg = Config::for_test(tmp.0.clone(), pg_url.to_string())?;
    let cfg_dbg = format!("{cfg:?}");
    ensure(
        !cfg_dbg.contains("SuperSecretPgPass99") && cfg_dbg.contains("SecretKey([REDACTED])"),
        "Config Debug output must redact both DB password and AEAD secret_key",
    )?;

    // 2. Oversized cms.toml (> 128 KiB) must be rejected cleanly
    let huge_cfg = tmp.0.join("huge.toml");
    let junk = "#".repeat(140 * 1024);
    std::fs::write(&huge_cfg, junk)?;
    ensure(
        Config::load(Some(&huge_cfg)).is_err(),
        "Config::load must reject config files exceeding 128 KiB",
    )?;

    // 3. Spin up real SQLite AppContext & full router
    let db_path = tmp.0.join("cms.sqlite3");
    cfg.database_url = format!("sqlite://{}?mode=rwc", db_path.display());
    cfg.public_url = "https://cms.example.vn".to_string();
    let ctx = AppContext::init(cfg).await?;

    let pw_hash = hash_password("Phase7AuditPass!2026".to_string()).await?;
    let (_admin, mut settings) = ctx
        .db
        .complete_initial_setup(InitialInstallParams {
            site_title: "FerrousCMS Audit Portal".to_string(),
            site_tagline: "Pure Rust CMS verified for security, SEO, and WCAG AA.".to_string(),
            public_url: "https://cms.example.vn".to_string(),
            default_locale: "vi".to_string(),
            profile: SiteProfile::News,
            admin_username: "admin".to_string(),
            admin_email: "admin@cms.example.vn".to_string(),
            admin_display_name: "Admin".to_string(),
            admin_password_hash: pw_hash,
            ip_addr: "127.0.0.1".to_string(),
        })
        .await?;

    let app = build_app_router(ctx.clone());

    // 4. Verify /robots.txt & /favicon.svg + /favicon.ico
    let robots_resp = app
        .clone()
        .oneshot(Request::builder().uri("/robots.txt").body(Body::empty())?)
        .await?;
    ensure(
        robots_resp.status() == StatusCode::OK,
        "/robots.txt must return 200 OK",
    )?;
    let robots_body =
        String::from_utf8(robots_resp.into_body().collect().await?.to_bytes().to_vec())?;
    ensure(
        robots_body.contains("Disallow: /admin")
            && robots_body.contains("Sitemap: https://cms.example.vn/sitemap.xml"),
        "/robots.txt must disallow /admin and advertise sitemap.xml",
    )?;

    for fav_uri in ["/favicon.svg", "/favicon.ico"] {
        let fav_resp = app
            .clone()
            .oneshot(Request::builder().uri(fav_uri).body(Body::empty())?)
            .await?;
        ensure(
            fav_resp.status() == StatusCode::OK,
            &format!("{fav_uri} must return 200 OK"),
        )?;
        let ct = fav_resp
            .headers()
            .get(header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("");
        ensure(
            ct.contains("image/svg+xml"),
            &format!("{fav_uri} must serve SVG content-type"),
        )?;
    }

    // 5. Verify security headers + WCAG AA semantic landmarks across ALL 4 built-in themes
    for theme_slug in [
        "ferrous-press",
        "ferrous-atelier",
        "ferrous-foundry",
        "ferrous-folio",
    ] {
        let updated = SiteSettings {
            active_theme: theme_slug.to_string(),
            ..settings.clone()
        };
        settings = ctx.db.save_site_settings(updated, None).await?;

        let resp = app
            .clone()
            .oneshot(Request::builder().uri("/").body(Body::empty())?)
            .await?;
        ensure(
            resp.status() == StatusCode::OK,
            &format!("home page for theme '{theme_slug}' must return 200 OK"),
        )?;

        let headers = resp.headers().clone();
        ensure(
            headers
                .get(header::X_CONTENT_TYPE_OPTIONS)
                .and_then(|v| v.to_str().ok())
                == Some("nosniff"),
            "X-Content-Type-Options must be nosniff",
        )?;
        ensure(
            headers
                .get(header::X_FRAME_OPTIONS)
                .and_then(|v| v.to_str().ok())
                == Some("DENY"),
            "X-Frame-Options must be DENY on public pages",
        )?;
        let csp = headers
            .get(header::CONTENT_SECURITY_POLICY)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("");
        ensure(
            csp.contains("script-src 'self'")
                && !csp.contains("script-src 'self' 'unsafe-inline'")
                && csp.contains("frame-ancestors 'none'"),
            "CSP must forbid inline scripts and framing",
        )?;
        ensure(
            headers.contains_key("x-request-id"),
            "X-Request-Id header must be attached",
        )?;

        let html = String::from_utf8(resp.into_body().collect().await?.to_bytes().to_vec())?;
        ensure(
            html.starts_with("<!doctype html>")
                && html.contains("<html lang=\"vi\"")
                && html.contains("<meta name=\"viewport\"")
                && html.contains("<meta name=\"description\"")
                && html.contains("<link rel=\"icon\" type=\"image/svg+xml\" href=\"/favicon.svg\"")
                && html.contains("href=\"#main-content\"")
                && html.contains("<header")
                && html.contains("<nav")
                && html.contains("<main id=\"main-content\"")
                && html.contains("<footer"),
            &format!(
                "theme '{theme_slug}' must render valid semantic HTML5, SEO meta, favicon, and WCAG skip-link landmarks"
            ),
        )?;
    }

    // 6. Media path traversal attempts must never succeed
    for bad_uri in [
        "/media/../../etc/passwd",
        "/media/%2e%2e/%2e%2e/etc/passwd",
        "/media/..%2fsecret.key",
    ] {
        let resp = app
            .clone()
            .oneshot(Request::builder().uri(bad_uri).body(Body::empty())?)
            .await?;
        ensure(
            resp.status().is_client_error(),
            &format!(
                "path traversal probe '{bad_uri}' must return 4xx, got {}",
                resp.status()
            ),
        )?;
    }

    // 7. Plugin /ext/* POST must reject cross-origin requests and payloads > 256 KiB
    let xorigin = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/ext/ferrous-seo/ping")
                .header(header::HOST, "cms.example.vn")
                .header(header::ORIGIN, "https://evil.attacker")
                .body(Body::from("{}"))?,
        )
        .await?;
    ensure(
        xorigin.status() == StatusCode::FORBIDDEN,
        "cross-origin plugin POST must return 403 Forbidden",
    )?;

    let oversized = vec![b'a'; 300 * 1024];
    let too_big = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/ext/ferrous-seo/ping")
                .header(header::HOST, "cms.example.vn")
                .header(header::ORIGIN, "https://cms.example.vn")
                .body(Body::from(oversized))?,
        )
        .await?;
    ensure(
        too_big.status() == StatusCode::PAYLOAD_TOO_LARGE,
        &format!(
            "plugin /ext/* POST > 256 KiB must return 413 Payload Too Large, got {}",
            too_big.status()
        ),
    )?;

    Ok(())
}
