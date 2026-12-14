use anyhow::{bail, Context, Result};
use axum::body::Body;
use axum::http::{header, Method, Request, StatusCode};
use ferrous_cms_core::config::Config;
use ferrous_cms_core::AppContext;
use ferrous_cms_web::build_app_router;
use http_body_util::BodyExt as _;
use rand::rngs::OsRng;
use rand::RngCore;
use serde_json::{json, Value};
use std::io::{Cursor, Write as _};
use std::path::PathBuf;
use tower::ServiceExt as _;
use zip::write::SimpleFileOptions;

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

fn build_zip(entries: &[(&str, &[u8])]) -> Result<Vec<u8>> {
    let mut cursor = Cursor::new(Vec::new());
    {
        let mut zw = zip::ZipWriter::new(&mut cursor);
        let opts = SimpleFileOptions::default();
        for (name, bytes) in entries {
            zw.start_file(*name, opts)?;
            zw.write_all(bytes)?;
        }
        zw.finish()?;
    }
    Ok(cursor.into_inner())
}

fn build_multipart_zip(boundary: &str, filename: &str, bytes: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
    out.extend_from_slice(
        format!(
            "Content-Disposition: form-data; name=\"file\"; filename=\"{filename}\"\r\nContent-Type: application/zip\r\n\r\n"
        )
        .as_bytes(),
    );
    out.extend_from_slice(bytes);
    out.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    out
}

async fn authed_json(
    app: &axum::Router,
    method: Method,
    uri: &str,
    cookie: &str,
    csrf: &str,
    payload: Option<Value>,
) -> Result<(StatusCode, Value)> {
    let mut builder = Request::builder()
        .method(method)
        .uri(uri)
        .header(header::HOST, "localhost")
        .header(header::ORIGIN, "http://localhost")
        .header(header::COOKIE, cookie)
        .header("x-csrf-token", csrf);

    let body = if let Some(val) = payload {
        builder = builder.header(header::CONTENT_TYPE, "application/json");
        Body::from(val.to_string())
    } else {
        Body::empty()
    };

    let resp = app.clone().oneshot(builder.body(body)?).await?;
    let status = resp.status();
    let json_val = body_json(resp).await?;
    Ok((status, json_val))
}

#[tokio::test]
async fn phase3_end_to_end_four_themes_customizer_live_preview_and_child_theme_zip() -> Result<()> {
    let tmp = TempDir::new("phase3-e2e")?;
    let db_path = tmp.0.join("cms.sqlite3");
    let db_url = format!("sqlite://{}?mode=rwc", db_path.display());
    let cfg = Config::for_test(tmp.0.clone(), db_url)?;
    let ctx = AppContext::init(cfg).await?;
    let app = build_app_router(ctx);

    // 1. Setup CMS instance
    let setup_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/v1/setup/install")
                .header(header::HOST, "localhost")
                .header(header::ORIGIN, "http://localhost")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({
                        "siteTitle": "Ferrous Theme Showcase",
                        "siteTagline": "Pure Rust Themes",
                        "publicUrl": "http://localhost:8080",
                        "defaultLocale": "vi",
                        "profile": "news",
                        "adminUsername": "admin",
                        "adminEmail": "admin@example.com",
                        "adminDisplayName": "Admin",
                        "adminPassword": "StrongPassword!2026"
                    })
                    .to_string(),
                ))?,
        )
        .await?;
    ensure(
        setup_resp.status() == StatusCode::CREATED,
        "setup must succeed",
    )?;
    let cookie = extract_session_cookie(&setup_resp)
        .ok_or_else(|| anyhow::anyhow!("missing session cookie"))?;
    let setup_json = body_json(setup_resp).await?;
    let csrf = setup_json
        .get("csrfToken")
        .and_then(Value::as_str)
        .ok_or_else(|| anyhow::anyhow!("missing csrfToken"))?
        .to_string();

    // 2. List themes: all 4 built-in themes must be present
    let (list_st, list_json) =
        authed_json(&app, Method::GET, "/api/v1/themes", &cookie, &csrf, None).await?;
    ensure(
        list_st == StatusCode::OK,
        "GET /api/v1/themes must return 200",
    )?;
    let theme_slugs: Vec<&str> = list_json
        .get("themes")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|t| t.get("slug").and_then(Value::as_str))
                .collect()
        })
        .unwrap_or_default();
    for expected in [
        "ferrous-press",
        "ferrous-atelier",
        "ferrous-foundry",
        "ferrous-folio",
    ] {
        ensure(
            theme_slugs.contains(&expected),
            &format!("built-in theme '{expected}' must be listed"),
        )?;
    }

    // 3. Switch across all 4 built-in themes & verify distinct SSR markup + CSS + tokens
    for (slug, marker) in [
        ("ferrous-atelier", "fa-body"),
        ("ferrous-foundry", "ff-body"),
        ("ferrous-folio", "fl-body"),
        ("ferrous-press", "fp-body"),
    ] {
        let (act_st, _) = authed_json(
            &app,
            Method::POST,
            &format!("/api/v1/themes/{slug}/activate"),
            &cookie,
            &csrf,
            None,
        )
        .await?;
        ensure(
            act_st == StatusCode::OK,
            &format!("activate {slug} must return 200"),
        )?;

        let home = app
            .clone()
            .oneshot(Request::builder().uri("/").body(Body::empty())?)
            .await?;
        ensure(home.status() == StatusCode::OK, "GET / must return 200")?;
        let html = body_string(home).await?;
        ensure(
            html.contains(marker) && html.contains(&format!("/themes/{slug}/assets/theme.css")),
            &format!("homepage must render {slug} marker '{marker}'"),
        )?;

        let css_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri(format!("/themes/{slug}/assets/theme.css"))
                    .body(Body::empty())?,
            )
            .await?;
        ensure(
            css_resp.status() == StatusCode::OK,
            "theme.css must serve 200",
        )?;
    }

    // 4. Live Customizer: reject CSS injection, save valid tokens, verify /tokens.css & SAMEORIGIN /theme-preview
    let (bad_cust_st, _) = authed_json(
        &app,
        Method::PUT,
        "/api/v1/themes/ferrous-foundry/customize",
        &cookie,
        &csrf,
        Some(json!({
            "values": {
                "accent_color": "#000000; } body { display: none }"
            }
        })),
    )
    .await?;
    ensure(
        bad_cust_st == StatusCode::BAD_REQUEST,
        "CSS injection in customizer color must return 400",
    )?;

    let (ok_cust_st, _) = authed_json(
        &app,
        Method::PUT,
        "/api/v1/themes/ferrous-foundry/customize",
        &cookie,
        &csrf,
        Some(json!({
            "values": {
                "accent_color": "#0284C7",
                "container_width": "1280",
                "hero_badge": "CUSTOM FOUNDRY BADGE"
            }
        })),
    )
    .await?;
    ensure(
        ok_cust_st == StatusCode::OK,
        "valid customizer save must return 200",
    )?;

    let tokens_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/themes/ferrous-foundry/tokens.css")
                .body(Body::empty())?,
        )
        .await?;
    ensure(
        tokens_resp.status() == StatusCode::OK,
        "tokens.css must return 200",
    )?;
    let tokens_css = body_string(tokens_resp).await?;
    ensure(
        tokens_css.contains("--fc-accent: #0284C7;")
            && tokens_css.contains("--fc-container: 1280px;"),
        &format!("saved tokens must appear in tokens.css, got: {tokens_css}"),
    )?;

    // Authenticated Live Preview must allow SAMEORIGIN framing and reflect unsaved query override!
    let preview_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/theme-preview/ferrous-foundry?hero_badge=UNSAVED-LIVE-BADGE&accent_color=%2316A34A")
                .header(header::COOKIE, &cookie)
                .body(Body::empty())?,
        )
        .await?;
    ensure(
        preview_resp.status() == StatusCode::OK,
        "authenticated /theme-preview/{slug} must return 200",
    )?;
    ensure(
        preview_resp
            .headers()
            .get(header::X_FRAME_OPTIONS)
            .and_then(|v| v.to_str().ok())
            == Some("SAMEORIGIN"),
        "/theme-preview must emit X-Frame-Options: SAMEORIGIN",
    )?;
    let preview_html = body_string(preview_resp).await?;
    ensure(
        preview_html.contains("UNSAVED-LIVE-BADGE"),
        "live preview HTML must reflect unsaved customizer text override",
    )?;

    let preview_css_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/theme-preview/ferrous-foundry/tokens.css?accent_color=%2316A34A")
                .header(header::COOKIE, &cookie)
                .body(Body::empty())?,
        )
        .await?;
    ensure(
        preview_css_resp.status() == StatusCode::OK,
        "preview tokens.css must return 200",
    )?;
    let preview_css = body_string(preview_css_resp).await?;
    ensure(
        preview_css.contains("--fc-accent: #16A34A;"),
        "preview tokens.css must reflect unsaved color override",
    )?;

    // 5. ZIP Theme Installer: reject zip-slip, install valid child theme inheriting ferrous-press
    let boundary = "----FerrousThemeZipBoundary99123";
    let evil_zip = build_zip(&[("../escape.txt", b"zip-slip")])?;
    let evil_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/v1/themes/install")
                .header(header::HOST, "localhost")
                .header(header::ORIGIN, "http://localhost")
                .header(header::COOKIE, &cookie)
                .header("x-csrf-token", &csrf)
                .header(
                    header::CONTENT_TYPE,
                    format!("multipart/form-data; boundary={boundary}"),
                )
                .body(Body::from(build_multipart_zip(
                    boundary, "evil.zip", &evil_zip,
                )))?,
        )
        .await?;
    ensure(
        evil_resp.status() == StatusCode::FORBIDDEN
            || evil_resp.status() == StatusCode::BAD_REQUEST,
        "zip-slip theme upload must be rejected",
    )?;

    let child_zip = build_zip(&[
        (
            "vn-press-child/theme.toml",
            br#"
slug = "vn-press-child"
name = "VN Press Child"
version = "1.0.0"
category = "news"
parent = "ferrous-press"
"#,
        ),
        (
            "vn-press-child/templates/home.html",
            br#"{% extends "base.html" %}{% block content %}<section class="child-marker"><h1>CHILD-THEME-LIVE: {{ site_title }}</h1></section>{% endblock %}"#,
        ),
    ])?;
    let install_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/v1/themes/install")
                .header(header::HOST, "localhost")
                .header(header::ORIGIN, "http://localhost")
                .header(header::COOKIE, &cookie)
                .header("x-csrf-token", &csrf)
                .header(
                    header::CONTENT_TYPE,
                    format!("multipart/form-data; boundary={boundary}"),
                )
                .body(Body::from(build_multipart_zip(
                    boundary,
                    "vn-press-child.zip",
                    &child_zip,
                )))?,
        )
        .await?;
    ensure(
        install_resp.status() == StatusCode::CREATED,
        "valid child theme ZIP upload must return 201",
    )?;

    // Activate child theme & verify overridden home.html + inherited parent theme.css!
    let (act_child_st, _) = authed_json(
        &app,
        Method::POST,
        "/api/v1/themes/vn-press-child/activate",
        &cookie,
        &csrf,
        None,
    )
    .await?;
    ensure(
        act_child_st == StatusCode::OK,
        "activate child theme must return 200",
    )?;

    let child_home = app
        .clone()
        .oneshot(Request::builder().uri("/").body(Body::empty())?)
        .await?;
    ensure(
        child_home.status() == StatusCode::OK,
        "GET / with child theme must return 200",
    )?;
    let child_html = body_string(child_home).await?;
    ensure(
        child_html.contains("CHILD-THEME-LIVE: Ferrous Theme Showcase"),
        "child theme overridden home.html must render inside inherited parent base.html",
    )?;

    let inherited_css = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/themes/vn-press-child/assets/theme.css")
                .body(Body::empty())?,
        )
        .await?;
    ensure(
        inherited_css.status() == StatusCode::OK,
        "child theme must inherit parent theme.css cleanly",
    )?;

    // Cannot delete active theme -> 409 Conflict; switch back then delete -> 200 OK
    let (del_active_st, _) = authed_json(
        &app,
        Method::DELETE,
        "/api/v1/themes/vn-press-child",
        &cookie,
        &csrf,
        None,
    )
    .await?;
    ensure(
        del_active_st == StatusCode::CONFLICT,
        "deleting currently active theme must return 409",
    )?;

    let _ = authed_json(
        &app,
        Method::POST,
        "/api/v1/themes/ferrous-press/activate",
        &cookie,
        &csrf,
        None,
    )
    .await?;
    let (del_ok_st, _) = authed_json(
        &app,
        Method::DELETE,
        "/api/v1/themes/vn-press-child",
        &cookie,
        &csrf,
        None,
    )
    .await?;
    ensure(
        del_ok_st == StatusCode::OK,
        "deleting inactive custom theme must return 200",
    )?;

    Ok(())
}
