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
use std::io::Cursor;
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

async fn body_bytes(resp: axum::response::Response) -> Result<Vec<u8>> {
    Ok(resp.into_body().collect().await?.to_bytes().to_vec())
}

async fn body_string(resp: axum::response::Response) -> Result<String> {
    Ok(String::from_utf8_lossy(&body_bytes(resp).await?).to_string())
}

async fn body_json(resp: axum::response::Response) -> Result<Value> {
    let raw = body_string(resp).await?;
    serde_json::from_str(&raw).with_context(|| format!("invalid JSON: {raw}"))
}

async fn authed_req(
    app: &axum::Router,
    method: Method,
    uri: &str,
    cookie: &str,
    csrf: &str,
    payload: Option<Value>,
) -> Result<axum::response::Response> {
    let builder = Request::builder()
        .method(method)
        .uri(uri)
        .header(header::COOKIE, cookie)
        .header("x-csrf-token", csrf)
        .header(header::CONTENT_TYPE, "application/json");
    let body = match payload {
        Some(v) => Body::from(v.to_string()),
        None => Body::empty(),
    };
    Ok(app.clone().oneshot(builder.body(body)?).await?)
}

#[tokio::test]
async fn themes_v2_redesign_fork_version_bump_zip_export_and_update_center_e2e() -> Result<()> {
    let tmp = TempDir::new("themesv2")?;
    let db_path = tmp.0.join("cms.sqlite3");
    let db_url = format!("sqlite://{}?mode=rwc", db_path.display());
    let cfg = Config::for_test(tmp.0.clone(), db_url)?;
    let ctx = AppContext::init(cfg).await?;
    let app = build_app_router(ctx.clone());

    // 1. Setup admin session
    let setup = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/v1/setup/install")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({
                        "siteTitle": "Ferrous Modern Studio",
                        "siteTagline": "Refined v2 Themes & Effortless Updates",
                        "publicUrl": "http://127.0.0.1:8080",
                        "defaultLocale": "vi",
                        "profile": "company",
                        "adminUsername": "admin",
                        "adminEmail": "admin@modern.local",
                        "adminDisplayName": "Studio Admin",
                        "adminPassword": "ModernStudioPassword!2026"
                    })
                    .to_string(),
                ))?,
        )
        .await?;
    ensure(
        setup.status() == StatusCode::CREATED,
        "setup must return 201",
    )?;
    let cookie = extract_session_cookie(&setup).context("missing cookie")?;
    let csrf = body_json(setup)
        .await?
        .get("csrfToken")
        .and_then(Value::as_str)
        .context("missing csrf")?
        .to_string();

    // 2. Verify all 4 built-in themes upgraded to v2.0.0 with 3D hero & radius customizer options
    let themes_resp = authed_req(&app, Method::GET, "/api/v1/themes", &cookie, &csrf, None).await?;
    ensure(
        themes_resp.status() == StatusCode::OK,
        "GET /api/v1/themes must succeed",
    )?;
    let themes_json = body_json(themes_resp).await?;
    let themes_arr = themes_json
        .get("themes")
        .and_then(Value::as_array)
        .context("themes array missing")?;
    for slug in [
        "ferrous-press",
        "ferrous-atelier",
        "ferrous-foundry",
        "ferrous-folio",
    ] {
        let item = themes_arr
            .iter()
            .find(|t| t.get("slug").and_then(Value::as_str) == Some(slug))
            .with_context(|| format!("missing built-in theme {slug}"))?;
        ensure(
            item.get("version").and_then(Value::as_str) == Some("2.0.0"),
            &format!("theme {slug} must report v2.0.0"),
        )?;
        let cust = item
            .get("customizer")
            .and_then(Value::as_array)
            .context("customizer missing")?;
        ensure(
            cust.iter()
                .any(|f| f.get("key").and_then(Value::as_str) == Some("hero_3d_mode")),
            &format!("theme {slug} must expose hero_3d_mode customizer option"),
        )?;
    }

    // Verify redesigned ferrous-foundry renders Three.js 3D hero stage by default & removed grid-line CSS
    let home_html = body_string(
        app.clone()
            .oneshot(Request::builder().uri("/").body(Body::empty())?)
            .await?,
    )
    .await?;
    ensure(
        home_html.contains("ff-hero") && home_html.contains(r#"data-fc-scene3d="1""#),
        "ferrous-foundry v2 homepage must render modern ff-hero with Three.js 3D stage",
    )?;
    let foundry_css = body_string(
        app.clone()
            .oneshot(
                Request::builder()
                    .uri("/themes/ferrous-foundry/assets/theme.css")
                    .body(Body::empty())?,
            )
            .await?,
    )
    .await?;
    ensure(
        !foundry_css.contains("background-size: 40px 40px") && foundry_css.contains("backdrop-filter"),
        "ferrous-foundry v2 CSS must drop old grid-line cliché and use modern frosted glass styling",
    )?;

    // 3. Fork a built-in theme into a custom child theme, bump its SemVer version, and export `.zip`
    let fork_resp = authed_req(
        &app,
        Method::POST,
        "/api/v1/themes/ferrous-foundry/fork",
        &cookie,
        &csrf,
        Some(json!({
            "newSlug": "studio-foundry",
            "name": "Studio Foundry Edition",
            "version": "1.0.0",
            "author": "Studio Team",
            "asChild": true
        })),
    )
    .await?;
    ensure(
        fork_resp.status() == StatusCode::CREATED,
        "fork theme must return 201",
    )?;
    let forked = body_json(fork_resp).await?;
    ensure(
        forked.get("slug").and_then(Value::as_str) == Some("studio-foundry")
            && forked.get("parent").and_then(Value::as_str) == Some("ferrous-foundry")
            && forked.get("version").and_then(Value::as_str) == Some("1.0.0"),
        "forked theme summary must preserve parent and initial version",
    )?;

    // Mutating built-in theme metadata must be refused (403)
    let mutate_builtin = authed_req(
        &app,
        Method::PUT,
        "/api/v1/themes/ferrous-foundry/metadata",
        &cookie,
        &csrf,
        Some(json!({ "version": "9.9.9" })),
    )
    .await?;
    ensure(
        mutate_builtin.status() == StatusCode::FORBIDDEN,
        "built-in theme metadata mutation must be forbidden",
    )?;

    // Bump custom theme version 1.0.0 -> 1.1.0
    let bump_resp = authed_req(
        &app,
        Method::PUT,
        "/api/v1/themes/studio-foundry/metadata",
        &cookie,
        &csrf,
        Some(json!({
            "version": "1.1.0",
            "name": "Studio Foundry Pro"
        })),
    )
    .await?;
    ensure(
        bump_resp.status() == StatusCode::OK,
        "bump custom theme version must return 200",
    )?;
    let bumped = body_json(bump_resp).await?;
    ensure(
        bumped.get("version").and_then(Value::as_str) == Some("1.1.0")
            && bumped.get("name").and_then(Value::as_str) == Some("Studio Foundry Pro"),
        "custom theme version and name must update cleanly",
    )?;

    // Export custom theme as .zip and verify archive contains updated theme.toml
    let zip_resp = authed_req(
        &app,
        Method::GET,
        "/api/v1/themes/studio-foundry/export-zip",
        &cookie,
        &csrf,
        None,
    )
    .await?;
    ensure(
        zip_resp.status() == StatusCode::OK,
        "export-zip must return 200",
    )?;
    let ct = zip_resp
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    ensure(
        ct == "application/zip",
        "export-zip must return application/zip",
    )?;
    let zbytes = body_bytes(zip_resp).await?;
    let mut archive = zip::ZipArchive::new(Cursor::new(zbytes))?;
    let mut manifest_entry = archive.by_name("theme.toml")?;
    let mut manifest_txt = String::new();
    std::io::Read::read_to_string(&mut manifest_entry, &mut manifest_txt)?;
    ensure(
        manifest_txt.contains(r#"version = "1.1.0""#)
            && manifest_txt.contains(r#"parent = "ferrous-foundry""#),
        "exported theme ZIP must contain bumped version 1.1.0 and parent reference",
    )?;

    // 4. Version & Update Center API: read status, reject invalid config, save custom policy, run backup+apply
    let upd_status = authed_req(
        &app,
        Method::GET,
        "/api/v1/system/updates/status",
        &cookie,
        &csrf,
        None,
    )
    .await?;
    ensure(
        upd_status.status() == StatusCode::OK,
        "GET /system/updates/status must return 200",
    )?;
    let st_json = body_json(upd_status).await?;
    ensure(
        st_json
            .get("currentVersion")
            .and_then(Value::as_str)
            .is_some()
            && st_json
                .get("config")
                .and_then(|c| c.get("autoBackupBeforeUpdate"))
                .and_then(Value::as_bool)
                == Some(true),
        "update status must report currentVersion and default autoBackupBeforeUpdate=true",
    )?;

    // Reject insecure HTTP custom manifest URL
    let bad_cfg = authed_req(
        &app,
        Method::PUT,
        "/api/v1/system/updates/config",
        &cookie,
        &csrf,
        Some(json!({
            "channel": "custom",
            "repoOwner": "Ferrous-panel",
            "repoName": "FerrousCMS",
            "pinnedVersion": "",
            "customManifestUrl": "http://insecure.example/releases.json",
            "autoBackupBeforeUpdate": true,
            "autoCheckEnabled": true
        })),
    )
    .await?;
    ensure(
        bad_cfg.status() == StatusCode::BAD_REQUEST,
        "HTTP customManifestUrl must be rejected with 400",
    )?;

    // Save valid customized update policy (prerelease channel + pinned version)
    let save_cfg = authed_req(
        &app,
        Method::PUT,
        "/api/v1/system/updates/config",
        &cookie,
        &csrf,
        Some(json!({
            "channel": "prerelease",
            "repoOwner": "Ferrous-panel",
            "repoName": "FerrousCMS",
            "pinnedVersion": "v0.3.0-beta.1",
            "customManifestUrl": "",
            "autoBackupBeforeUpdate": true,
            "autoCheckEnabled": true
        })),
    )
    .await?;
    ensure(
        save_cfg.status() == StatusCode::OK,
        "PUT /system/updates/config must return 200",
    )?;
    let saved_st = body_json(save_cfg).await?;
    ensure(
        saved_st
            .get("config")
            .and_then(|c| c.get("channel"))
            .and_then(Value::as_str)
            == Some("prerelease")
            && saved_st
                .get("config")
                .and_then(|c| c.get("pinnedVersion"))
                .and_then(Value::as_str)
                == Some("v0.3.0-beta.1"),
        "saved update config must persist channel and pinnedVersion",
    )?;

    // Applying update without cached release creates real .tar.zst pre-update backup and returns truthful guidance
    let apply_resp = authed_req(
        &app,
        Method::POST,
        "/api/v1/system/updates/apply",
        &cookie,
        &csrf,
        Some(json!({ "targetTag": "v0.3.0-beta.1" })),
    )
    .await?;
    ensure(
        apply_resp.status() == StatusCode::OK,
        "POST /system/updates/apply must return 200",
    )?;
    let apply_json = body_json(apply_resp).await?;
    let backup_name = apply_json
        .get("backupFilename")
        .and_then(Value::as_str)
        .unwrap_or("");
    ensure(
        backup_name.ends_with(".tar.zst")
            && apply_json.get("requiresManualStep").and_then(Value::as_bool) == Some(true)
            && apply_json.get("fallbackCommand").and_then(Value::as_str).is_some(),
        "apply update must create .tar.zst pre-update backup and return fallbackCommand when no binary cached",
    )?;

    Ok(())
}
