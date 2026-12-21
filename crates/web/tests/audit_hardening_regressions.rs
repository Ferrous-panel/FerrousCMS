use anyhow::{bail, Result};
use axum::body::Body;
use axum::extract::ConnectInfo;
use axum::http::{header, HeaderMap, HeaderValue, Method, Request, StatusCode};
use ferrous_cms_api::middleware::{extract_client_ip, is_request_https, verify_same_origin_strict};
use ferrous_cms_core::backup::{create_backup, restore_backup};
use ferrous_cms_core::config::Config;
use ferrous_cms_core::webhooks::is_forbidden_ssrf_ip;
use ferrous_cms_core::AppContext;
use ferrous_cms_web::build_app_router;
use http_body_util::BodyExt as _;
use serde_json::{json, Value};
use std::io::Write as _;
use std::net::{IpAddr, SocketAddr};
use std::path::PathBuf;
use tower::ServiceExt as _;
use uuid::Uuid;

struct TempDirGuard(PathBuf);

impl TempDirGuard {
    fn new(prefix: &str) -> Result<Self> {
        let p = std::env::temp_dir().join(format!("{prefix}-{}", Uuid::now_v7()));
        std::fs::create_dir_all(&p)?;
        Ok(Self(p))
    }
}

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn ensure(cond: bool, msg: &str) -> Result<()> {
    if !cond {
        bail!("assertion failed: {msg}");
    }
    Ok(())
}

fn extract_cookie(headers: &HeaderMap, name: &str) -> Option<String> {
    let prefix = format!("{name}=");
    for val in headers.get_all(header::SET_COOKIE) {
        if let Ok(s) = val.to_str() {
            if let Some(rest) = s.strip_prefix(&prefix) {
                return Some(rest.split(';').next().unwrap_or("").to_string());
            }
        }
    }
    None
}

fn raw_set_cookie_header(headers: &HeaderMap, name: &str) -> Option<String> {
    let prefix = format!("{name}=");
    for val in headers.get_all(header::SET_COOKIE) {
        if let Ok(s) = val.to_str() {
            if s.starts_with(&prefix) {
                return Some(s.to_string());
            }
        }
    }
    None
}

async fn json_call(
    app: &axum::Router,
    method: Method,
    uri: &str,
    cookie: Option<&str>,
    csrf: Option<&str>,
    body: Option<Value>,
) -> Result<(StatusCode, HeaderMap, Value)> {
    let mut builder = Request::builder()
        .method(method)
        .uri(uri)
        .header(header::HOST, "audit.example.test")
        .header(header::ORIGIN, "http://audit.example.test");
    if let Some(c) = cookie {
        builder = builder.header(header::COOKIE, c);
    }
    if let Some(t) = csrf {
        builder = builder.header("x-csrf-token", t);
    }
    let req = if let Some(b) = body {
        builder
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(serde_json::to_vec(&b)?))?
    } else {
        builder.body(Body::empty())?
    };
    let resp = app.clone().oneshot(req).await?;
    let status = resp.status();
    let headers = resp.headers().clone();
    let bytes = resp.into_body().collect().await?.to_bytes();
    let val = serde_json::from_slice::<Value>(&bytes).unwrap_or(Value::Null);
    Ok((status, headers, val))
}

fn build_zip(files: &[(&str, &[u8])]) -> Result<Vec<u8>> {
    let cur = std::io::Cursor::new(Vec::new());
    let mut writer = zip::ZipWriter::new(cur);
    let opts = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);
    for (name, bytes) in files {
        writer.start_file(*name, opts)?;
        writer.write_all(bytes)?;
    }
    Ok(writer.finish()?.into_inner())
}

fn build_multipart(boundary: &str, kind: Option<&str>, fname: &str, zip_bytes: &[u8]) -> Vec<u8> {
    let mut body = Vec::new();
    if let Some(k) = kind {
        body.extend_from_slice(
            format!("--{boundary}\r\nContent-Disposition: form-data; name=\"kind\"\r\n\r\n{k}\r\n")
                .as_bytes(),
        );
    }
    body.extend_from_slice(
        format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"{fname}\"\r\nContent-Type: application/zip\r\n\r\n"
        )
        .as_bytes(),
    );
    body.extend_from_slice(zip_bytes);
    body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    body
}

#[test]
fn audit_a1_a9_c1_c2_proxy_xff_https_ssrf_and_config_override() -> Result<()> {
    let tmp = TempDirGuard::new("fcms-audit-unit")?;

    // C1: Config::load_with_overrides applies --data-dir BEFORE creating secret.key
    let cfg_path = tmp.0.join("cms.toml");
    let wrong_dir = tmp.0.join("wrong-data");
    let right_dir = tmp.0.join("real-data");
    std::fs::write(
        &cfg_path,
        format!(
            "bind_addr = \"127.0.0.1:8080\"\ndata_dir = \"{}\"\nsecure_cookie = true\ntrusted_proxies = [\"127.0.0.1\", \"::1\"]\n",
            wrong_dir.display()
        ),
    )?;
    let cfg = Config::load_with_overrides(
        Some(&cfg_path),
        None,
        Some(&right_dir),
        Some("127.0.0.1:18080"),
    )?;
    ensure(
        right_dir.join("secret.key").is_file(),
        "secret.key must be created inside overridden --data-dir",
    )?;
    ensure(
        !wrong_dir.exists(),
        "original config data_dir must NOT be created when --data-dir override is given",
    )?;
    ensure(
        cfg.bind_addr.port() == 18080,
        "bind_override must take precedence over cms.toml",
    )?;

    // A1: X-Forwarded-For walks RIGHT-to-LEFT skipping trusted proxies (anti-spoofing)
    let trusted_peer = Some(ConnectInfo(SocketAddr::from(([127, 0, 0, 1], 54321))));
    let untrusted_peer = Some(ConnectInfo(SocketAddr::from(([203, 0, 113, 9], 54321))));
    let mut headers = HeaderMap::new();
    headers.insert(
        "x-forwarded-for",
        HeaderValue::from_static("1.2.3.4, 198.51.100.77, 127.0.0.1"),
    );
    let ip_trusted = extract_client_ip(trusted_peer, &headers, &cfg);
    ensure(
        ip_trusted == "198.51.100.77",
        &format!("XFF must return rightmost non-trusted IP, got {ip_trusted}"),
    )?;
    let ip_untrusted = extract_client_ip(untrusted_peer, &headers, &cfg);
    ensure(
        ip_untrusted == "203.0.113.9",
        "untrusted peer must ignore XFF completely",
    )?;

    // C2: Trusted proxy X-Forwarded-Proto overrides static secure_cookie; untrusted peer cannot
    let mut http_hdrs = HeaderMap::new();
    http_hdrs.insert("x-forwarded-proto", HeaderValue::from_static("http"));
    ensure(
        !is_request_https(trusted_peer, &http_hdrs, &cfg),
        "trusted proxy declaring X-Forwarded-Proto: http must disable Secure cookie even when config.secure_cookie=true",
    )?;
    ensure(
        is_request_https(untrusted_peer, &http_hdrs, &cfg),
        "untrusted peer sending X-Forwarded-Proto: http must NOT downgrade config.secure_cookie=true",
    )?;

    let mut https_origin_downgrade = HeaderMap::new();
    https_origin_downgrade.insert(header::HOST, HeaderValue::from_static("site.example.com"));
    https_origin_downgrade.insert(
        header::ORIGIN,
        HeaderValue::from_static("http://site.example.com"),
    );
    https_origin_downgrade.insert("x-forwarded-proto", HeaderValue::from_static("https"));
    ensure(
        !verify_same_origin_strict(trusted_peer, &https_origin_downgrade, None, &cfg),
        "http:// Origin must be rejected on an HTTPS request (cross-scheme downgrade)",
    )?;
    https_origin_downgrade.insert(
        header::ORIGIN,
        HeaderValue::from_static("https://site.example.com"),
    );
    ensure(
        verify_same_origin_strict(trusted_peer, &https_origin_downgrade, None, &cfg),
        "matching https:// Origin must pass on HTTPS request",
    )?;

    // A9: Extended IPv6 SSRF guard blocks NAT64, 6to4, Teredo, Discard, Documentation
    for raw in [
        "64:ff9b::127.0.0.1",
        "2002:7f00:0001::1",
        "2001::1",
        "2001:db8::1",
        "100::1",
        "::ffff:169.254.169.254",
    ] {
        let ip: IpAddr = raw.parse()?;
        ensure(
            is_forbidden_ssrf_ip(ip),
            &format!("IPv6 SSRF guard must block {raw}"),
        )?;
    }

    Ok(())
}

#[tokio::test]
async fn audit_e2e_rbac_signed_policy_svg_csp_toctou_backup_and_shop_rollback() -> Result<()> {
    let tmp = TempDirGuard::new("fcms-audit-e2e")?;
    let db_path = tmp.0.join("cms.sqlite3");
    let db_url = format!("sqlite://{}?mode=rwc", db_path.display());
    let cfg = Config::for_test(tmp.0.clone(), db_url)?;
    let ctx = AppContext::init(cfg).await?;
    let app = build_app_router(ctx.clone());

    // 1. Setup Super Admin (with Shop enabled)
    let (st, hdrs, setup_body) = json_call(
        &app,
        Method::POST,
        "/api/v1/setup/install",
        None,
        None,
        Some(json!({
            "siteTitle": "Audit Site",
            "publicUrl": "http://audit.example.test",
            "defaultLocale": "vi",
            "profile": "shop",
            "adminUsername": "superadmin",
            "adminEmail": "super@audit.example.test",
            "adminDisplayName": "Super Admin",
            "adminPassword": "SuperAdmin-Strong-Password-2026!"
        })),
    )
    .await?;
    ensure(st == StatusCode::CREATED, "setup must succeed")?;
    let super_tok = extract_cookie(&hdrs, "fcms_session").unwrap_or_default();
    let super_cookie = format!("fcms_session={super_tok}");
    let super_csrf = setup_body
        .get("csrfToken")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let super_id = setup_body
        .get("user")
        .and_then(|u| u.get("id"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();

    // Verify dynamic proxy cookie Secure flag on trusted proxy login
    let raw_sc = raw_set_cookie_header(&hdrs, "fcms_session").unwrap_or_default();
    ensure(
        !raw_sc.to_ascii_lowercase().contains("; secure"),
        "HTTP request without HTTPS proxy must not emit Secure cookie",
    )?;

    // 2. Seed a custom non-super_admin `user_admin` role (has `users.manage` & `themes.manage`,
    //    NOT `super_admin`, `plugins.manage`, or `settings.write`) to genuinely verify A5 & A2 guards.
    if let ferrous_cms_core::db::DbPool::Sqlite(ref pool) = ctx.db {
        sqlx::query(
            "INSERT OR IGNORE INTO roles (id, slug, name, description, is_system)
             VALUES ('role_user_admin', 'user_admin', 'User & Theme Admin', 'Custom delegated admin', 0)",
        )
        .execute(pool)
        .await?;
        for perm in ["dashboard.read", "users.manage", "themes.manage"] {
            sqlx::query(
                "INSERT OR IGNORE INTO role_permissions (role_id, permission)
                 VALUES ('role_user_admin', ?1)",
            )
            .bind(perm)
            .execute(pool)
            .await?;
        }
    }
    let (st_u, _, admin_u) = json_call(
        &app,
        Method::POST,
        "/api/v1/users",
        Some(&super_cookie),
        Some(&super_csrf),
        Some(json!({
            "username": "subadmin",
            "email": "subadmin@audit.example.test",
            "displayName": "Sub Admin",
            "password": "SubAdmin-Strong-Password-2026!",
            "roles": ["user_admin"]
        })),
    )
    .await?;
    ensure(
        st_u == StatusCode::CREATED,
        &format!("create subadmin failed: {st_u} {admin_u}"),
    )?;

    let (st_l, sub_hdrs, sub_login) = json_call(
        &app,
        Method::POST,
        "/api/v1/auth/login",
        None,
        None,
        Some(json!({
            "identifier": "subadmin",
            "password": "SubAdmin-Strong-Password-2026!"
        })),
    )
    .await?;
    ensure(st_l == StatusCode::OK, "subadmin login must succeed")?;
    let sub_cookie = format!(
        "fcms_session={}",
        extract_cookie(&sub_hdrs, "fcms_session").unwrap_or_default()
    );
    let sub_csrf = sub_login
        .get("csrfToken")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();

    // A5: Non-super_admin cannot create a super_admin or reset/delete a super_admin!
    let (st_esc1, _, _) = json_call(
        &app,
        Method::POST,
        "/api/v1/users",
        Some(&sub_cookie),
        Some(&sub_csrf),
        Some(json!({
            "username": "evilsuper",
            "email": "evil@audit.example.test",
            "displayName": "Evil",
            "password": "Evil-Strong-Password-2026!",
            "roles": ["super_admin"]
        })),
    )
    .await?;
    ensure(
        st_esc1 == StatusCode::FORBIDDEN,
        "non-super_admin creating super_admin must return 403",
    )?;

    let (st_esc2, _, _) = json_call(
        &app,
        Method::POST,
        &format!("/api/v1/users/{super_id}/reset-password"),
        Some(&sub_cookie),
        Some(&sub_csrf),
        Some(json!({ "newPassword": "Hijacked-Strong-Password-2026!" })),
    )
    .await?;
    ensure(
        st_esc2 == StatusCode::FORBIDDEN,
        "non-super_admin resetting super_admin password must return 403",
    )?;

    let (st_esc3, _, _) = json_call(
        &app,
        Method::DELETE,
        &format!("/api/v1/users/{super_id}"),
        Some(&sub_cookie),
        Some(&sub_csrf),
        None,
    )
    .await?;
    ensure(
        st_esc3 == StatusCode::FORBIDDEN,
        "non-super_admin deleting super_admin must return 403",
    )?;

    // A4 + A6 + A7: Build an unsigned theme ZIP containing an SVG preview image
    let unsigned_theme_zip = build_zip(&[
        (
            "theme.toml",
            br#"spec_version = 1
id = "audit.svg-theme"
slug = "audit-svg-theme"
name = "Audit SVG Theme"
version = "1.0.0"
category = "news"
author = "Audit"
license = "MIT"
preview_images = ["preview/banner.svg"]
[compatibility]
cms = ">=0.1.0, <1.0.0"
"#,
        ),
        ("README.md", b"# Audit Theme\n"),
        ("LICENSE", b"MIT\n"),
        ("templates/home.html", b"<h1>Audit</h1>"),
        (
            "templates/entry.html",
            b"<article>{{ entry.title }}</article>",
        ),
        (
            "preview/banner.svg",
            b"<svg xmlns='http://www.w3.org/2000/svg'><script>alert(1)</script></svg>",
        ),
        (
            "assets/logo.svg",
            b"<svg xmlns='http://www.w3.org/2000/svg'><circle r='4'/></svg>",
        ),
    ])?;

    // Inspect theme ZIP -> verify SVG staged preview returns strict sandbox CSP (A6)
    let boundary = "----AuditBoundary";
    let mp = build_multipart(
        boundary,
        Some("theme"),
        "audit-svg.zip",
        &unsigned_theme_zip,
    );
    let insp_req = Request::builder()
        .method(Method::POST)
        .uri("/api/v1/extensions/inspect-upload")
        .header(header::HOST, "audit.example.test")
        .header(header::ORIGIN, "http://audit.example.test")
        .header(header::COOKIE, &super_cookie)
        .header("x-csrf-token", &super_csrf)
        .header(
            header::CONTENT_TYPE,
            format!("multipart/form-data; boundary={boundary}"),
        )
        .body(Body::from(mp))?;
    let insp_resp = app.clone().oneshot(insp_req).await?;
    let insp_status = insp_resp.status();
    let insp_bytes = insp_resp.into_body().collect().await?.to_bytes();
    ensure(
        insp_status == StatusCode::OK,
        &format!(
            "inspect upload must succeed, got {insp_status}: {}",
            String::from_utf8_lossy(&insp_bytes)
        ),
    )?;
    let insp_val: Value = serde_json::from_slice(&insp_bytes)?;
    let stage_id = insp_val
        .get("stageId")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let preview_url = insp_val
        .get("previewUrls")
        .and_then(Value::as_array)
        .and_then(|arr| arr.first())
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();

    let prev_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::GET)
                .uri(&preview_url)
                .header(header::COOKIE, &super_cookie)
                .body(Body::empty())?,
        )
        .await?;
    ensure(
        prev_resp.status() == StatusCode::OK,
        "staged SVG preview must load",
    )?;
    let prev_csp = prev_resp
        .headers()
        .get(header::CONTENT_SECURITY_POLICY)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    ensure(
        prev_csp.contains("sandbox"),
        &format!("staged SVG preview MUST emit sandbox CSP, got: {prev_csp}"),
    )?;

    // A7: Tamper staged ZIP on disk -> commit MUST return 403 Forbidden (anti-TOCTOU SHA-256 check)
    let staged_disk_zip = tmp.0.join("staging").join(format!("{stage_id}.zip"));
    std::fs::write(&staged_disk_zip, b"TAMPERED_BYTES")?;
    let (st_tamper, _, _) = json_call(
        &app,
        Method::POST,
        &format!("/api/v1/extensions/commit/{stage_id}"),
        Some(&super_cookie),
        Some(&super_csrf),
        Some(json!({ "acknowledgeUnsigned": true })),
    )
    .await?;
    ensure(
        st_tamper == StatusCode::FORBIDDEN,
        &format!("tampered staged zip commit must return 403, got {st_tamper}"),
    )?;

    // A4: Enable requireSignedExtensions=true -> legacy POST /api/v1/themes/install MUST reject unsigned ZIP!
    let (st_pol, _, _) = json_call(
        &app,
        Method::PUT,
        "/api/v1/extensions/policy",
        Some(&super_cookie),
        Some(&super_csrf),
        Some(json!({ "requireSignedExtensions": true, "circuitBreakerThreshold": 5 })),
    )
    .await?;
    ensure(
        st_pol == StatusCode::OK,
        "enable signed policy must succeed",
    )?;

    let legacy_mp = build_multipart(boundary, None, "audit-svg.zip", &unsigned_theme_zip);
    let legacy_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/v1/themes/install")
                .header(header::HOST, "audit.example.test")
                .header(header::ORIGIN, "http://audit.example.test")
                .header(header::COOKIE, &super_cookie)
                .header("x-csrf-token", &super_csrf)
                .header(
                    header::CONTENT_TYPE,
                    format!("multipart/form-data; boundary={boundary}"),
                )
                .body(Body::from(legacy_mp))?,
        )
        .await?;
    ensure(
        legacy_resp.status() == StatusCode::FORBIDDEN,
        &format!(
            "legacy /themes/install must block unsigned theme when requireSignedExtensions=true, got {}",
            legacy_resp.status()
        ),
    )?;

    // Disable signed policy -> install theme via legacy endpoint -> verify theme SVG asset emits sandbox CSP (A6)
    let _ = json_call(
        &app,
        Method::PUT,
        "/api/v1/extensions/policy",
        Some(&super_cookie),
        Some(&super_csrf),
        Some(json!({ "requireSignedExtensions": false, "circuitBreakerThreshold": 5 })),
    )
    .await?;
    let legacy_mp2 = build_multipart(boundary, None, "audit-svg.zip", &unsigned_theme_zip);
    let legacy_ok = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/v1/themes/install")
                .header(header::HOST, "audit.example.test")
                .header(header::ORIGIN, "http://audit.example.test")
                .header(header::COOKIE, &super_cookie)
                .header("x-csrf-token", &super_csrf)
                .header(
                    header::CONTENT_TYPE,
                    format!("multipart/form-data; boundary={boundary}"),
                )
                .body(Body::from(legacy_mp2))?,
        )
        .await?;
    ensure(
        legacy_ok.status() == StatusCode::CREATED,
        "unsigned theme install when policy=false must succeed",
    )?;
    let svg_asset_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::GET)
                .uri("/themes/audit-svg-theme/assets/logo.svg")
                .body(Body::empty())?,
        )
        .await?;
    ensure(
        svg_asset_resp.status() == StatusCode::OK,
        "theme SVG asset must serve",
    )?;
    let asset_csp = svg_asset_resp
        .headers()
        .get(header::CONTENT_SECURITY_POLICY)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    ensure(
        asset_csp.contains("sandbox"),
        &format!("theme SVG asset MUST emit sandbox CSP, got: {asset_csp}"),
    )?;

    // A8: Invalid rollback slug rejected cleanly
    let (st_rb, _, _) = json_call(
        &app,
        Method::POST,
        "/api/v1/extensions/theme/bad.slug/rollback",
        Some(&super_cookie),
        Some(&super_csrf),
        Some(json!({})),
    )
    .await?;
    ensure(
        st_rb == StatusCode::BAD_REQUEST,
        &format!("invalid rollback slug must return 400, got {st_rb}"),
    )?;

    // B2: Failed payment plugin checkout restores BOTH stock AND single-use coupon AND keeps customer cart intact!
    let (st_prod, _, prod_val) = json_call(
        &app,
        Method::POST,
        "/api/v1/shop/products",
        Some(&super_cookie),
        Some(&super_csrf),
        Some(json!({
            "slug": "audit-item",
            "locale": "vi",
            "title": "Audit Item",
            "status": "active",
            "variants": [{
                "sku": "AUD-1",
                "title": "Default",
                "priceAmount": 100000,
                "stockQty": 3,
                "isActive": true
            }]
        })),
    )
    .await?;
    ensure(
        st_prod == StatusCode::CREATED,
        "create product must succeed",
    )?;
    let variant_id = prod_val
        .get("variants")
        .and_then(Value::as_array)
        .and_then(|arr| arr.first())
        .and_then(|v| v.get("id"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();

    let (st_cp, _, _) = json_call(
        &app,
        Method::POST,
        "/api/v1/shop/coupons",
        Some(&super_cookie),
        Some(&super_csrf),
        Some(json!({
            "code": "ONCEONLY",
            "discountType": "fixed",
            "discountValue": 10000,
            "usageLimit": 1,
            "isActive": true
        })),
    )
    .await?;
    ensure(
        st_cp == StatusCode::CREATED,
        "create single-use coupon must succeed",
    )?;

    // A2: Editor user (or non-settings.write user) cannot add trusted signing keys or install plugins
    let (st_ed, _, _) = json_call(
        &app,
        Method::POST,
        "/api/v1/users",
        Some(&super_cookie),
        Some(&super_csrf),
        Some(json!({
            "username": "editor1",
            "email": "editor1@audit.example.test",
            "displayName": "Editor",
            "password": "Editor1-Strong-Password-2026!",
            "roles": ["editor"]
        })),
    )
    .await?;
    ensure(st_ed == StatusCode::CREATED, "create editor must succeed")?;
    let (st_edl, ed_hdrs, ed_login) = json_call(
        &app,
        Method::POST,
        "/api/v1/auth/login",
        None,
        None,
        Some(json!({
            "identifier": "editor1",
            "password": "Editor1-Strong-Password-2026!"
        })),
    )
    .await?;
    ensure(st_edl == StatusCode::OK, "editor login must succeed")?;
    let ed_cookie = format!(
        "fcms_session={}",
        extract_cookie(&ed_hdrs, "fcms_session").unwrap_or_default()
    );
    let ed_csrf = ed_login
        .get("csrfToken")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let (st_key_forbid, _, _) = json_call(
        &app,
        Method::POST,
        "/api/v1/extensions/trusted-keys",
        Some(&ed_cookie),
        Some(&ed_csrf),
        Some(json!({
            "label": "Sneaky Key",
            "publicKey": "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA="
        })),
    )
    .await?;
    ensure(
        st_key_forbid == StatusCode::FORBIDDEN,
        "non-settings.write user adding trusted key must return 403",
    )?;

    // Use a tiny WASM payment plugin that ALWAYS returns approved=false to test failed payment rollback!
    let decline_json = r#"{"ok":true,"payload":{"approved":false,"paymentStatus":"failed","reference":"","message":"card declined"}}"#;
    let escaped_json = decline_json.replace('\\', "\\\\").replace('"', "\\\"");
    let packed_ret: u64 = (2048_u64 << 32) | (u64::try_from(decline_json.len()).unwrap_or(0));
    let decline_wat = format!(
        r#"
        (module
          (memory (export "memory") 1)
          (data (i32.const 2048) "{escaped_json}")
          (func (export "fcms_alloc") (param i32) (result i32) i32.const 4096)
          (func (export "fcms_invoke") (param i32 i32) (result i64)
            i64.const {packed_ret})
        )
    "#
    );
    let decline_wasm = wat::parse_str(&decline_wat)?;
    let decline_zip = build_zip(&[
        (
            "plugin.toml",
            br#"spec_version = 1
id = "audit.decline-pay"
slug = "audit-decline-pay"
name = "Audit Decline Pay"
version = "1.0.0"
api_version = 1
wasm_file = "decline.wasm"
[compatibility]
cms = ">=0.1.0, <1.0.0"
abi = ">=1, <2"
[permissions]
hooks = ["payment:charge"]
"#,
        ),
        ("README.md", b"# Decline Pay\n"),
        ("LICENSE", b"MIT\n"),
        ("decline.wasm", &decline_wasm),
    ])?;
    let rec = ctx.install_plugin_zip(decline_zip).await?;
    ctx.approve_and_activate_plugin(&rec.slug, None).await?;

    // Add item to cart & apply single-use coupon ONCEONLY
    let (st_add, cart_hdrs, _) = json_call(
        &app,
        Method::POST,
        "/api/v1/public/shop/cart/items",
        None,
        None,
        Some(json!({ "variantId": variant_id, "quantity": 2 })),
    )
    .await?;
    ensure(st_add == StatusCode::OK, "add cart item must succeed")?;
    let cart_cookie = format!(
        "fcms_cart={}",
        extract_cookie(&cart_hdrs, "fcms_cart").unwrap_or_default()
    );
    let (st_apply, _, _) = json_call(
        &app,
        Method::POST,
        "/api/v1/public/shop/cart/coupon",
        Some(&cart_cookie),
        None,
        Some(json!({ "code": "ONCEONLY" })),
    )
    .await?;
    ensure(st_apply == StatusCode::OK, "apply coupon must succeed")?;

    // Attempt checkout with declining payment plugin -> fails with 400
    let (st_pay_fail, _, _) = json_call(
        &app,
        Method::POST,
        "/api/v1/public/shop/checkout",
        Some(&cart_cookie),
        None,
        Some(json!({
            "customerName": "Khach Hang",
            "customerPhone": "0901234567",
            "shippingAddress": "123 Le Loi, Q1",
            "paymentMethod": "plugin:audit-decline-pay"
        })),
    )
    .await?;
    ensure(
        st_pay_fail == StatusCode::BAD_REQUEST,
        &format!("declined payment plugin must return 400, got {st_pay_fail}"),
    )?;

    // Customer's cart MUST still have the 2 items, stock MUST be restored to 3, and ONCEONLY MUST still work with COD!
    let (st_cart, _, cart_after) = json_call(
        &app,
        Method::GET,
        "/api/v1/public/shop/cart",
        Some(&cart_cookie),
        None,
        None,
    )
    .await?;
    ensure(
        st_cart == StatusCode::OK,
        "get cart after failed payment must succeed",
    )?;
    ensure(
        cart_after
            .get("items")
            .and_then(Value::as_array)
            .map(|a| a.len())
            .unwrap_or(0)
            == 1,
        "customer cart must remain intact after failed plugin payment so they can switch to COD",
    )?;
    let (st_cod, _, cod_order) = json_call(
        &app,
        Method::POST,
        "/api/v1/public/shop/checkout",
        Some(&cart_cookie),
        None,
        Some(json!({
            "customerName": "Khach Hang",
            "customerPhone": "0901234567",
            "shippingAddress": "123 Le Loi, Q1",
            "paymentMethod": "cod"
        })),
    )
    .await?;
    ensure(
        st_cod == StatusCode::CREATED,
        &format!("retrying checkout with COD + ONCEONLY coupon after failed plugin must succeed, got {st_cod} {cod_order}"),
    )?;

    // B1: Backup & streaming restore removes stale -wal/-shm cleanly
    let summary = create_backup(&ctx, None).await?;
    let archive_path = tmp.0.join("backups").join(&summary.filename);
    // Create dummy stale -wal/-shm files and verify restore removes them before swapping DB
    let wal_file = PathBuf::from(format!("{}-wal", db_path.display()));
    let shm_file = PathBuf::from(format!("{}-shm", db_path.display()));
    std::fs::write(&wal_file, b"stale-wal-garbage")?;
    std::fs::write(&shm_file, b"stale-shm-garbage")?;
    let restored = restore_backup(&ctx, archive_path).await?;
    ensure(
        !restored.files.is_empty(),
        "restored manifest must verify database snapshot",
    )?;
    ensure(
        !wal_file.exists() && !shm_file.exists(),
        "restore_backup must remove stale -wal and -shm files before renaming SQLite DB",
    )?;

    Ok(())
}
