use anyhow::{bail, Context, Result};
use axum::body::Body;
use axum::http::{header, Method, Request, StatusCode};
use chrono::{Duration, Utc};
use ferrous_cms_core::config::Config;
use ferrous_cms_core::AppContext;
use ferrous_cms_web::build_app_router;
use http_body_util::BodyExt as _;
use image::{DynamicImage, ImageBuffer, ImageFormat, Rgba};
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
    let bytes = body_bytes(resp).await?;
    Ok(String::from_utf8_lossy(&bytes).to_string())
}

async fn body_json(resp: axum::response::Response) -> Result<Value> {
    let raw = body_string(resp).await?;
    serde_json::from_str(&raw).with_context(|| format!("invalid JSON body: {raw}"))
}

fn build_multipart_file_body(
    boundary: &str,
    filename: &str,
    content_type: &str,
    bytes: &[u8],
) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
    out.extend_from_slice(
        format!(
            "Content-Disposition: form-data; name=\"file\"; filename=\"{filename}\"\r\nContent-Type: {content_type}\r\n\r\n"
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
async fn phase2_end_to_end_content_types_blocks_media_revisions_schedule_menus_webhooks_and_backup(
) -> Result<()> {
    let tmp = TempDir::new("phase2-e2e")?;
    let db_path = tmp.0.join("cms.sqlite3");
    let db_url = format!("sqlite://{}?mode=rwc", db_path.display());
    let cfg = Config::for_test(tmp.0.clone(), db_url)?;
    let ctx = AppContext::init(cfg).await?;
    let app = build_app_router(ctx.clone());

    // 1. Complete first-run setup to obtain Super Admin session cookie + CSRF token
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
                        "siteTitle": "FerrousCMS Phase2 Test",
                        "siteTagline": "Pure Rust CMS",
                        "publicUrl": "http://localhost:8080",
                        "defaultLocale": "vi",
                        "profile": "news",
                        "adminUsername": "admin",
                        "adminEmail": "admin@example.com",
                        "adminDisplayName": "Super Admin",
                        "adminPassword": "StrongPassword!2026"
                    })
                    .to_string(),
                ))?,
        )
        .await?;
    ensure(
        setup_resp.status() == StatusCode::CREATED,
        "setup/install must return 201",
    )?;
    let cookie = extract_session_cookie(&setup_resp)
        .ok_or_else(|| anyhow::anyhow!("missing session cookie"))?;
    let setup_json = body_json(setup_resp).await?;
    let csrf = setup_json
        .get("csrfToken")
        .and_then(Value::as_str)
        .ok_or_else(|| anyhow::anyhow!("missing csrfToken"))?
        .to_string();

    // 2. Dynamic Content Type creation + strict custom field validation
    let (ct_status, ct_json) = authed_json(
        &app,
        Method::POST,
        "/api/v1/content-types",
        &cookie,
        &csrf,
        Some(json!({
            "slug": "product-review",
            "name": { "vi": "Đánh giá sản phẩm", "en": "Product Review" },
            "description": "Custom structured review content type",
            "urlPrefix": "reviews",
            "hasArchive": true,
            "schema": [
                {
                    "key": "rating",
                    "labelVi": "Điểm số",
                    "labelEn": "Rating",
                    "fieldType": "number",
                    "required": true,
                    "options": []
                },
                {
                    "key": "verdict",
                    "labelVi": "Kết luận",
                    "labelEn": "Verdict",
                    "fieldType": "select",
                    "required": true,
                    "options": ["recommended", "neutral", "skip"]
                }
            ]
        })),
    )
    .await?;
    ensure(
        ct_status == StatusCode::CREATED,
        &format!("create content-type failed: {ct_json}"),
    )?;
    let ct_id = ct_json
        .get("id")
        .and_then(Value::as_str)
        .ok_or_else(|| anyhow::anyhow!("missing content type id"))?
        .to_string();

    // Missing required custom field `rating` must be rejected with 400
    let (bad_entry_status, _) = authed_json(
        &app,
        Method::POST,
        "/api/v1/entries",
        &cookie,
        &csrf,
        Some(json!({
            "contentTypeId": ct_id,
            "locale": "vi",
            "slug": "missing-rating",
            "title": "Review without rating",
            "status": "draft",
            "blocks": [],
            "fields": { "verdict": "recommended" }
        })),
    )
    .await?;
    ensure(
        bad_entry_status == StatusCode::BAD_REQUEST,
        "entry missing required custom schema field must return 400",
    )?;

    // 3. Taxonomies & Terms
    let (tax_status, tax_json) = authed_json(
        &app,
        Method::GET,
        "/api/v1/taxonomies",
        &cookie,
        &csrf,
        None,
    )
    .await?;
    ensure(
        tax_status == StatusCode::OK,
        "GET /taxonomies must return 200",
    )?;
    let cat_tax_id = tax_json
        .as_array()
        .and_then(|arr| {
            arr.iter()
                .find(|t| t.get("slug").and_then(Value::as_str) == Some("category"))
        })
        .and_then(|t| t.get("id").and_then(Value::as_str))
        .ok_or_else(|| anyhow::anyhow!("seeded category taxonomy missing"))?
        .to_string();

    let (term_status, term_json) = authed_json(
        &app,
        Method::POST,
        &format!("/api/v1/taxonomies/{cat_tax_id}/terms"),
        &cookie,
        &csrf,
        Some(json!({
            "locale": "vi",
            "slug": "rust-cms",
            "name": "Rust CMS"
        })),
    )
    .await?;
    ensure(
        term_status == StatusCode::CREATED,
        "create term must return 201",
    )?;
    let term_id = term_json
        .get("id")
        .and_then(Value::as_str)
        .ok_or_else(|| anyhow::anyhow!("missing term id"))?
        .to_string();

    // 4. Media Upload Pipeline: reject SVG XSS, accept real 420x280 PNG -> generate WebP + AVIF + thumb
    let boundary = "----FerrousCmsTestBoundary7MA4YWxk";
    let svg_body = build_multipart_file_body(
        boundary,
        "xss.svg",
        "image/svg+xml",
        b"<svg xmlns='http://www.w3.org/2000/svg' onload='alert(1)'></svg>",
    );
    let svg_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/v1/media")
                .header(header::HOST, "localhost")
                .header(header::ORIGIN, "http://localhost")
                .header(header::COOKIE, &cookie)
                .header("x-csrf-token", &csrf)
                .header(
                    header::CONTENT_TYPE,
                    format!("multipart/form-data; boundary={boundary}"),
                )
                .body(Body::from(svg_body))?,
        )
        .await?;
    ensure(
        svg_resp.status() == StatusCode::BAD_REQUEST,
        "SVG XSS upload must be rejected by magic-byte check",
    )?;

    let img = ImageBuffer::from_fn(420, 280, |x, y| {
        Rgba([
            u8::try_from(x % 256).unwrap_or(0),
            u8::try_from(y % 256).unwrap_or(0),
            160,
            255,
        ])
    });
    let mut png_cursor = Cursor::new(Vec::new());
    DynamicImage::ImageRgba8(img).write_to(&mut png_cursor, ImageFormat::Png)?;
    let png_body =
        build_multipart_file_body(boundary, "hero.png", "image/png", &png_cursor.into_inner());
    let upload_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/v1/media")
                .header(header::HOST, "localhost")
                .header(header::ORIGIN, "http://localhost")
                .header(header::COOKIE, &cookie)
                .header("x-csrf-token", &csrf)
                .header(
                    header::CONTENT_TYPE,
                    format!("multipart/form-data; boundary={boundary}"),
                )
                .body(Body::from(png_body))?,
        )
        .await?;
    ensure(
        upload_resp.status() == StatusCode::CREATED,
        "valid PNG upload must return 201",
    )?;
    let media_json = body_json(upload_resp).await?;
    let media_url = media_json
        .get("url")
        .and_then(Value::as_str)
        .ok_or_else(|| anyhow::anyhow!("missing media url"))?
        .to_string();
    let media_storage_path = media_json
        .get("storagePath")
        .and_then(Value::as_str)
        .ok_or_else(|| anyhow::anyhow!("missing media storagePath"))?
        .to_string();
    let webp_url = media_json
        .get("variants")
        .and_then(|v| v.get("webp"))
        .and_then(|v| v.get("url"))
        .and_then(Value::as_str)
        .ok_or_else(|| anyhow::anyhow!("missing webp variant"))?
        .to_string();
    let avif_url = media_json
        .get("variants")
        .and_then(|v| v.get("avif"))
        .and_then(|v| v.get("url"))
        .and_then(Value::as_str)
        .ok_or_else(|| anyhow::anyhow!("missing avif variant"))?
        .to_string();
    ensure(
        media_json
            .get("variants")
            .and_then(|v| v.get("thumbWebp"))
            .is_some()
            && media_json
                .get("variants")
                .and_then(|v| v.get("thumbAvif"))
                .is_some(),
        "420px image must produce 320w thumb WebP and AVIF variants",
    )?;

    // Serve WebP & AVIF over GET /media/* and verify path traversal is rejected
    let webp_resp = app
        .clone()
        .oneshot(Request::builder().uri(&webp_url).body(Body::empty())?)
        .await?;
    ensure(
        webp_resp.status() == StatusCode::OK,
        "GET webp variant must return 200",
    )?;
    ensure(
        webp_resp
            .headers()
            .get(header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            == Some("image/webp"),
        "WebP asset must have image/webp Content-Type",
    )?;
    let trav_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/media/..%2Fsecret.key")
                .body(Body::empty())?,
        )
        .await?;
    ensure(
        trav_resp.status() != StatusCode::OK,
        "media path traversal must never succeed",
    )?;

    // 5. Entry lifecycle: HTML sanitization, v1 -> v2 -> Live Preview -> Restore v1 -> v3
    let (e1_status, e1_json) = authed_json(
        &app,
        Method::POST,
        "/api/v1/entries",
        &cookie,
        &csrf,
        Some(json!({
            "contentTypeId": ct_id,
            "locale": "vi",
            "slug": "rust-cms-review",
            "title": "Đánh giá v1",
            "excerpt": "Bản nháp đầu tiên",
            "status": "draft",
            "termIds": [term_id],
            "fields": { "rating": 9.5, "verdict": "recommended" },
            "blocks": [
                { "id": "b1", "kind": "heading", "data": { "level": 2, "text": "Hiệu năng" } },
                { "id": "b2", "kind": "html", "data": { "html": "<p>An toàn</p><script>alert(1)</script><img src=x onerror=alert(2)>" } }
            ]
        })),
    )
    .await?;
    ensure(
        e1_status == StatusCode::CREATED,
        &format!("create entry v1 failed: {e1_json}"),
    )?;
    let entry_id = e1_json
        .get("id")
        .and_then(Value::as_str)
        .ok_or_else(|| anyhow::anyhow!("missing entry id"))?
        .to_string();
    let sanitized_html = e1_json
        .get("blocks")
        .and_then(Value::as_array)
        .and_then(|arr| arr.get(1))
        .and_then(|b| b.get("data"))
        .and_then(|d| d.get("html"))
        .and_then(Value::as_str)
        .unwrap_or("");
    ensure(
        sanitized_html.contains("<p>An toàn</p>")
            && !sanitized_html.contains("<script>")
            && !sanitized_html.contains("onerror"),
        "html block must be sanitized by ammonia on save",
    )?;

    // Update entry to v2 with an image block using WebP + AVIF
    let (e2_status, _) = authed_json(
        &app,
        Method::PUT,
        &format!("/api/v1/entries/{entry_id}"),
        &cookie,
        &csrf,
        Some(json!({
            "contentTypeId": ct_id,
            "locale": "vi",
            "slug": "rust-cms-review",
            "title": "Đánh giá v2 có ảnh AVIF",
            "excerpt": "Bản cập nhật v2",
            "status": "draft",
            "termIds": [term_id],
            "fields": { "rating": 10, "verdict": "recommended" },
            "blocks": [
                {
                    "id": "b_img",
                    "kind": "image",
                    "data": { "url": media_url, "webpUrl": webp_url, "avifUrl": avif_url, "alt": "Hero" }
                }
            ],
            "changeNote": "Added hero image"
        })),
    )
    .await?;
    ensure(
        e2_status == StatusCode::OK,
        "update entry to v2 must return 200",
    )?;

    // Tokenized Preview of Draft renders with X-Robots-Tag: noindex, nofollow and <picture> AVIF/WebP
    let (prev_tok_status, prev_tok_json) = authed_json(
        &app,
        Method::POST,
        &format!("/api/v1/entries/{entry_id}/preview-token"),
        &cookie,
        &csrf,
        Some(json!({ "ttlMinutes": 30 })),
    )
    .await?;
    ensure(
        prev_tok_status == StatusCode::CREATED,
        "create preview token must return 201",
    )?;
    let preview_url = prev_tok_json
        .get("previewUrl")
        .and_then(Value::as_str)
        .ok_or_else(|| anyhow::anyhow!("missing previewUrl"))?;
    let prev_page = app
        .clone()
        .oneshot(Request::builder().uri(preview_url).body(Body::empty())?)
        .await?;
    ensure(
        prev_page.status() == StatusCode::OK,
        "GET /preview/{token} must return 200",
    )?;
    ensure(
        prev_page
            .headers()
            .get("x-robots-tag")
            .and_then(|v| v.to_str().ok())
            == Some("noindex, nofollow"),
        "preview page must emit X-Robots-Tag: noindex, nofollow",
    )?;
    let prev_html = body_string(prev_page).await?;
    ensure(
        prev_html.contains("Đánh giá v2 có ảnh AVIF")
            && prev_html.contains("type=\"image/avif\"")
            && prev_html.contains("type=\"image/webp\""),
        "preview SSR must render draft title and responsive AVIF/WebP <picture>",
    )?;

    // List revisions and restore v1 -> creates v3 with v1's title
    let (revs_status, revs_json) = authed_json(
        &app,
        Method::GET,
        &format!("/api/v1/entries/{entry_id}/revisions"),
        &cookie,
        &csrf,
        None,
    )
    .await?;
    ensure(
        revs_status == StatusCode::OK,
        "GET revisions must return 200",
    )?;
    let v1_rev_id = revs_json
        .as_array()
        .and_then(|arr| {
            arr.iter()
                .find(|r| r.get("versionNum").and_then(Value::as_i64) == Some(1))
        })
        .and_then(|r| r.get("id").and_then(Value::as_str))
        .ok_or_else(|| anyhow::anyhow!("v1 revision missing"))?
        .to_string();

    let (restored_status, restored_json) = authed_json(
        &app,
        Method::POST,
        &format!("/api/v1/entries/{entry_id}/revisions/{v1_rev_id}/restore"),
        &cookie,
        &csrf,
        None,
    )
    .await?;
    ensure(
        restored_status == StatusCode::OK,
        "restore revision must return 200",
    )?;
    ensure(
        restored_json.get("title").and_then(Value::as_str) == Some("Đánh giá v1"),
        "restoring v1 must revert entry title back to v1",
    )?;

    // 6. Scheduled Publishing tick transitions due scheduled entry -> published & live SSR
    let past_time = (Utc::now() - Duration::minutes(2)).to_rfc3339();
    let (sched_status, sched_json) = authed_json(
        &app,
        Method::POST,
        "/api/v1/entries",
        &cookie,
        &csrf,
        Some(json!({
            "contentTypeId": "ct_post",
            "locale": "vi",
            "slug": "bai-len-lich",
            "title": "Bài viết lên lịch tự động",
            "excerpt": "Xuất bản bởi scheduler",
            "status": "scheduled",
            "scheduledAt": past_time,
            "blocks": [
                { "id": "p1", "kind": "paragraph", "data": { "text": "Nội dung đã lên lịch hoàn tất." } }
            ]
        })),
    )
    .await?;
    ensure(
        sched_status == StatusCode::CREATED,
        &format!("create scheduled post failed: {sched_json}"),
    )?;
    let sched_id = sched_json
        .get("id")
        .and_then(Value::as_str)
        .ok_or_else(|| anyhow::anyhow!("missing scheduled entry id"))?
        .to_string();

    // Must be 404 publicly BEFORE scheduler tick
    let pre_pub = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/p/post/bai-len-lich?lang=vi")
                .body(Body::empty())?,
        )
        .await?;
    ensure(
        pre_pub.status() == StatusCode::NOT_FOUND,
        "scheduled entry must not be public before publish tick",
    )?;

    let published_ids = ctx.run_scheduled_publish_tick().await?;
    ensure(
        published_ids.contains(&sched_id),
        "scheduled publish tick must publish due entry",
    )?;

    let post_pub = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/p/post/bai-len-lich?lang=vi")
                .body(Body::empty())?,
        )
        .await?;
    ensure(
        post_pub.status() == StatusCode::OK,
        "published entry must render live at /p/post/{slug}",
    )?;
    let post_html = body_string(post_pub).await?;
    ensure(
        post_html.contains("Bài viết lên lịch tự động")
            && post_html.contains("Nội dung đã lên lịch hoàn tất."),
        "public entry SSR must contain title and block content",
    )?;

    // 7. Navigation Menu CRUD rendered live on Public SSR homepage
    let (menu_status, _) = authed_json(
        &app,
        Method::POST,
        "/api/v1/menus",
        &cookie,
        &csrf,
        Some(json!({
            "slug": "primary-vi",
            "name": "Menu chính",
            "location": "header",
            "locale": "vi",
            "items": [
                { "id": "m1", "label": "Tin Rust", "url": "/p/post/bai-len-lich?lang=vi", "openInNewTab": false, "children": [] }
            ]
        })),
    )
    .await?;
    ensure(
        menu_status == StatusCode::CREATED,
        "create menu must return 201",
    )?;

    let home_resp = app
        .clone()
        .oneshot(Request::builder().uri("/?lang=vi").body(Body::empty())?)
        .await?;
    ensure(
        home_resp.status() == StatusCode::OK,
        "GET /?lang=vi must return 200",
    )?;
    let home_html = body_string(home_resp).await?;
    ensure(
        home_html.contains("Tin Rust") && home_html.contains("Bài viết lên lịch tự động"),
        "public homepage SSR must render active header menu and published entry",
    )?;

    // 8. Webhooks SSRF guard + one-time secret redaction + OpenAPI 3.1
    for blocked_url in [
        "http://127.0.0.1:9999/internal",
        "http://169.254.169.254/latest/meta-data/",
    ] {
        let (st, _) = authed_json(
            &app,
            Method::POST,
            "/api/v1/webhooks",
            &cookie,
            &csrf,
            Some(json!({
                "name": "Evil SSRF",
                "targetUrl": blocked_url,
                "events": ["entry.published"]
            })),
        )
        .await?;
        ensure(
            st == StatusCode::FORBIDDEN,
            &format!("SSRF webhook URL {blocked_url} must return 403"),
        )?;
    }

    let (wh_status, wh_json) = authed_json(
        &app,
        Method::POST,
        "/api/v1/webhooks",
        &cookie,
        &csrf,
        Some(json!({
            "name": "Deploy Hook",
            "targetUrl": "https://hooks.example.com/cms",
            "events": ["entry.published", "media.uploaded"]
        })),
    )
    .await?;
    ensure(
        wh_status == StatusCode::CREATED,
        "create valid webhook must return 201",
    )?;
    let signing_secret = wh_json
        .get("signingSecret")
        .and_then(Value::as_str)
        .ok_or_else(|| anyhow::anyhow!("missing one-time signingSecret"))?;
    ensure(
        signing_secret.starts_with("whsec_"),
        "signingSecret must start with whsec_",
    )?;

    let (wh_list_status, wh_list_json) =
        authed_json(&app, Method::GET, "/api/v1/webhooks", &cookie, &csrf, None).await?;
    ensure(
        wh_list_status == StatusCode::OK,
        "GET /webhooks must return 200",
    )?;
    ensure(
        !wh_list_json.to_string().contains(signing_secret),
        "GET /webhooks must NEVER expose signing secrets",
    )?;

    let openapi_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v1/openapi.json")
                .body(Body::empty())?,
        )
        .await?;
    ensure(
        openapi_resp.status() == StatusCode::OK,
        "GET /openapi.json must return 200",
    )?;
    let openapi_json = body_json(openapi_resp).await?;
    ensure(
        openapi_json.get("openapi").and_then(Value::as_str) == Some("3.1.0")
            && openapi_json
                .get("paths")
                .and_then(|p| p.get("/entries"))
                .is_some()
            && openapi_json
                .get("paths")
                .and_then(|p| p.get("/backups"))
                .is_some(),
        "OpenAPI 3.1 spec must document Phase 2 paths",
    )?;

    let docs_resp = app
        .clone()
        .oneshot(Request::builder().uri("/api/v1/docs").body(Body::empty())?)
        .await?;
    ensure(
        docs_resp.status() == StatusCode::OK,
        "GET /api/v1/docs must return 200",
    )?;
    let docs_html = body_string(docs_resp).await?;
    ensure(
        docs_html.contains("<script src=\"/api/v1/docs.js\" defer></script>"),
        "OpenAPI docs HTML must load external script compliant with strict CSP",
    )?;

    // 9. Backup (.tar.zst) + Download + Simulate media loss + SHA-256 Verified Restore
    let (bk_status, bk_json) =
        authed_json(&app, Method::POST, "/api/v1/backups", &cookie, &csrf, None).await?;
    ensure(
        bk_status == StatusCode::CREATED,
        &format!("create backup failed: {bk_json}"),
    )?;
    let bk_filename = bk_json
        .get("filename")
        .and_then(Value::as_str)
        .ok_or_else(|| anyhow::anyhow!("missing backup filename"))?
        .to_string();
    ensure(
        bk_filename.ends_with(".tar.zst"),
        "backup archive must use .tar.zst extension",
    )?;

    let dl_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!("/api/v1/backups/{bk_filename}/download"))
                .header(header::COOKIE, &cookie)
                .body(Body::empty())?,
        )
        .await?;
    ensure(
        dl_resp.status() == StatusCode::OK,
        "backup download must return 200",
    )?;
    let dl_bytes = body_bytes(dl_resp).await?;
    // Zstd frame magic number: 0x28, 0xB5, 0x2F, 0xFD
    ensure(
        dl_bytes.get(0..4) == Some(&[0x28, 0xB5, 0x2F, 0xFD]),
        "downloaded backup must have valid Zstandard magic header",
    )?;

    // Simulate losing the original uploaded PNG file on disk, then restore from backup!
    let orig_disk_path = tmp.0.join("media").join(&media_storage_path);
    std::fs::remove_file(&orig_disk_path)?;
    let lost_resp = app
        .clone()
        .oneshot(Request::builder().uri(&media_url).body(Body::empty())?)
        .await?;
    ensure(
        lost_resp.status() == StatusCode::NOT_FOUND,
        "deleted media file should 404 prior to restore",
    )?;

    let (restore_status, restore_json) = authed_json(
        &app,
        Method::POST,
        &format!("/api/v1/backups/{bk_filename}/restore"),
        &cookie,
        &csrf,
        None,
    )
    .await?;
    ensure(
        restore_status == StatusCode::OK,
        &format!("backup restore failed: {restore_json}"),
    )?;

    let recovered_resp = app
        .clone()
        .oneshot(Request::builder().uri(&media_url).body(Body::empty())?)
        .await?;
    ensure(
        recovered_resp.status() == StatusCode::OK,
        "restoring .tar.zst backup must recover missing media file",
    )?;

    Ok(())
}
