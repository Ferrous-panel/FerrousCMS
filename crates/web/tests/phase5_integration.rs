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

fn extract_cookie(resp: &axum::response::Response, prefix: &str) -> Option<String> {
    for val in resp.headers().get_all(header::SET_COOKIE) {
        if let Ok(s) = val.to_str() {
            if let Some(pair) = s.split(';').next() {
                if pair.starts_with(prefix) {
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
    let val = body_json(resp).await?;
    Ok((status, val))
}

async fn public_json(
    app: &axum::Router,
    method: Method,
    uri: &str,
    cookie: Option<&str>,
    payload: Option<Value>,
) -> Result<(StatusCode, Option<String>, Value)> {
    let mut builder = Request::builder()
        .method(method)
        .uri(uri)
        .header(header::HOST, "localhost")
        .header(header::ORIGIN, "http://localhost");
    if let Some(c) = cookie {
        builder = builder.header(header::COOKIE, c);
    }
    let body = if let Some(val) = payload {
        builder = builder.header(header::CONTENT_TYPE, "application/json");
        Body::from(val.to_string())
    } else {
        Body::empty()
    };

    let resp = app.clone().oneshot(builder.body(body)?).await?;
    let status = resp.status();
    let cart_cookie = extract_cookie(&resp, "fcms_cart=");
    let val = body_json(resp).await?;
    Ok((status, cart_cookie, val))
}

async fn get_text(app: &axum::Router, uri: &str) -> Result<(StatusCode, String)> {
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::GET)
                .uri(uri)
                .header(header::HOST, "localhost")
                .body(Body::empty())?,
        )
        .await?;
    let status = resp.status();
    let text = body_string(resp).await?;
    Ok((status, text))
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

#[tokio::test]
async fn phase5_wasm_plugin_sandbox_approval_hooks_routes_blocks_payment_and_isolation(
) -> Result<()> {
    let tmp = TempDir::new("phase5")?;
    let db_path = tmp.0.join("cms.sqlite3");
    let db_url = format!("sqlite://{}?mode=rwc", db_path.display());
    let mut cfg = Config::for_test(tmp.0.clone(), db_url)?;
    cfg.public_url = "https://cms.example.vn".to_string();

    let ctx = AppContext::init(cfg).await?;
    let app = build_app_router(ctx);

    // Setup CMS and enable all 4 modules so Contact & Shop hooks can run end-to-end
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
                        "siteTitle": "Ferrous Plugin Portal",
                        "siteTagline": "Sandboxed WASM CMS",
                        "publicUrl": "https://cms.example.vn",
                        "defaultLocale": "vi",
                        "profile": "news",
                        "adminUsername": "admin",
                        "adminEmail": "admin@example.vn",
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
    let cookie = extract_cookie(&setup_resp, "fcms_session=").context("missing session cookie")?;
    let setup_body = body_json(setup_resp).await?;
    let csrf = setup_body
        .get("csrfToken")
        .and_then(Value::as_str)
        .context("missing csrfToken")?
        .to_string();

    let (st_set, _) = authed_json(
        &app,
        Method::PUT,
        "/api/v1/settings",
        &cookie,
        &csrf,
        Some(json!({
            "siteTitle": "Ferrous Plugin Portal",
            "siteTagline": "Sandboxed WASM CMS",
            "publicUrl": "https://cms.example.vn",
            "defaultLocale": "vi",
            "enabledLocales": ["vi", "en"],
            "activeModules": ["news", "shop", "company", "portfolio"],
            "activeTheme": "ferrous-press"
        })),
    )
    .await?;
    ensure(
        st_set == StatusCode::OK,
        "enabling all modules must succeed",
    )?;

    // ------------------------------------------------------------------------
    // 1. Discover 3 bundled sample WASM plugins & verify pending_approval blocks execution
    // ------------------------------------------------------------------------
    let (st_list, list_val) =
        authed_json(&app, Method::GET, "/api/v1/plugins", &cookie, &csrf, None).await?;
    ensure(
        st_list == StatusCode::OK,
        "GET /api/v1/plugins must succeed",
    )?;
    let bundled_len = list_val
        .get("bundled")
        .and_then(Value::as_array)
        .map(Vec::len)
        .unwrap_or(0);
    ensure(
        bundled_len == 3,
        "must ship 3 bundled compiled sample WASM plugins",
    )?;

    let (st_inst_seo, seo_rec) = authed_json(
        &app,
        Method::POST,
        "/api/v1/plugins/install-bundled/ferrous-seo",
        &cookie,
        &csrf,
        None,
    )
    .await?;
    ensure(
        st_inst_seo == StatusCode::CREATED,
        "installing bundled ferrous-seo must return 201",
    )?;
    ensure(
        seo_rec.get("status").and_then(Value::as_str) == Some("pending_approval"),
        "newly installed plugin must remain pending_approval until admin approves",
    )?;

    // Route MUST return 404 before approval!
    let (st_pre_route, _) = get_text(&app, "/ext/ferrous-seo/audit").await?;
    ensure(
        st_pre_route == StatusCode::NOT_FOUND,
        "unapproved plugin route must return 404",
    )?;

    // ------------------------------------------------------------------------
    // 2. Approve ferrous-seo: verify filter:seo.meta, action:entry.published, plugin_block & route
    // ------------------------------------------------------------------------
    let (st_app_seo, seo_active) = authed_json(
        &app,
        Method::POST,
        "/api/v1/plugins/ferrous-seo/approve",
        &cookie,
        &csrf,
        Some(json!({})),
    )
    .await?;
    ensure(
        st_app_seo == StatusCode::OK
            && seo_active.get("status").and_then(Value::as_str) == Some("active"),
        "approving ferrous-seo must activate it",
    )?;

    let (st_seo_cfg, _) = authed_json(
        &app,
        Method::PUT,
        "/api/v1/plugins/ferrous-seo/settings",
        &cookie,
        &csrf,
        Some(json!({
            "settings": {
                "title_suffix": " | Ferrous SEO Pro",
                "default_robots": "index, follow",
                "org_name": "Ferrous Labs VN"
            }
        })),
    )
    .await?;
    ensure(
        st_seo_cfg == StatusCode::OK,
        "updating ferrous-seo settings must succeed",
    )?;

    // Publish an entry containing a `plugin_block` rendered by `ferrous-seo`
    let (_, cts_val) = authed_json(
        &app,
        Method::GET,
        "/api/v1/content-types",
        &cookie,
        &csrf,
        None,
    )
    .await?;
    let post_ct_id = cts_val
        .as_array()
        .and_then(|arr| {
            arr.iter()
                .find(|c| c.get("slug").and_then(Value::as_str) == Some("post"))
        })
        .and_then(|c| c.get("id").and_then(Value::as_str))
        .context("post content type missing")?
        .to_string();

    let (st_entry, _) = authed_json(
        &app,
        Method::POST,
        "/api/v1/entries",
        &cookie,
        &csrf,
        Some(json!({
            "contentTypeId": post_ct_id,
            "locale": "vi",
            "title": "Wasmtime Plugin Architecture",
            "slug": "wasmtime-plugin-arch",
            "excerpt": "Sandboxed Rust plugins.",
            "status": "published",
            "blocks": [
                {
                    "id": "pblk1",
                    "kind": "plugin_block",
                    "data": {
                        "pluginSlug": "ferrous-seo",
                        "blockKind": "seo_summary",
                        "note": "Verified by Wasmtime"
                    }
                }
            ]
        })),
    )
    .await?;
    ensure(
        st_entry == StatusCode::CREATED,
        "publishing entry with plugin_block must succeed",
    )?;

    // Verify SSR HTML received SEO filter + JSON-LD + rendered plugin_block!
    let (st_ssr, html_post) = get_text(&app, "/p/post/wasmtime-plugin-arch?lang=vi").await?;
    ensure(
        st_ssr == StatusCode::OK,
        "published entry SSR must return 200",
    )?;
    ensure(
        html_post.contains("| Ferrous SEO Pro")
            && html_post.contains("x-ferrous-seo")
            && html_post.contains("Ferrous Labs VN")
            && html_post.contains("Verified by Wasmtime"),
        "SSR HTML must contain filtered SEO title suffix, meta tag, JSON-LD org name, and rendered plugin_block",
    )?;

    // Verify plugin route /ext/ferrous-seo/audit reflects KV state written by action:entry.published!
    let (st_audit_rt, _, audit_json) =
        public_json(&app, Method::GET, "/ext/ferrous-seo/audit", None, None).await?;
    ensure(
        st_audit_rt == StatusCode::OK,
        "/ext/ferrous-seo/audit must return 200",
    )?;
    ensure(
        audit_json
            .get("publishedEntriesTracked")
            .and_then(Value::as_i64)
            == Some(1)
            && audit_json.get("lastPublishedSlug").and_then(Value::as_str)
                == Some("wasmtime-plugin-arch"),
        "ferrous-seo KV storage must reflect 1 published entry recorded by action:entry.published",
    )?;

    // ------------------------------------------------------------------------
    // 3. ferrous-contact-autoresponder: registers content type + contact hook + stats route
    // ------------------------------------------------------------------------
    let (st_ic, _) = authed_json(
        &app,
        Method::POST,
        "/api/v1/plugins/install-bundled/ferrous-contact-autoresponder",
        &cookie,
        &csrf,
        None,
    )
    .await?;
    ensure(
        st_ic == StatusCode::CREATED,
        "install contact plugin must return 201",
    )?;
    let (st_ac, _) = authed_json(
        &app,
        Method::POST,
        "/api/v1/plugins/ferrous-contact-autoresponder/approve",
        &cookie,
        &csrf,
        Some(json!({})),
    )
    .await?;
    ensure(
        st_ac == StatusCode::OK,
        "approve contact plugin must return 200",
    )?;

    // Verify plugin-declared content type `support_faq` was registered automatically
    let (_, cts_after) = authed_json(
        &app,
        Method::GET,
        "/api/v1/content-types",
        &cookie,
        &csrf,
        None,
    )
    .await?;
    let has_support_faq = cts_after
        .as_array()
        .map(|arr| {
            arr.iter()
                .any(|c| c.get("slug").and_then(Value::as_str) == Some("support_faq"))
        })
        .unwrap_or(false);
    ensure(
        has_support_faq,
        "approving ferrous-contact-autoresponder must register support_faq content type",
    )?;

    // Submit real contact lead and verify plugin KV stats route updated!
    let (st_lead, _, _) = public_json(
        &app,
        Method::POST,
        "/api/v1/public/contact",
        None,
        Some(json!({
            "name": "Pham Minh Tuan",
            "email": "tuan@example.vn",
            "message": "Toi muon tich hop plugin WASM."
        })),
    )
    .await?;
    ensure(
        st_lead == StatusCode::CREATED,
        "contact form submission must succeed",
    )?;

    let (st_cstats, _, cstats) = public_json(
        &app,
        Method::GET,
        "/ext/ferrous-contact-autoresponder/stats",
        None,
        None,
    )
    .await?;
    ensure(
        st_cstats == StatusCode::OK
            && cstats.get("leadCount").and_then(Value::as_i64) == Some(1)
            && cstats.get("lastLeadEmail").and_then(Value::as_str) == Some("tuan@example.vn"),
        "contact autoresponder stats route must reflect lead persisted by action:contact.submitted",
    )?;

    // ------------------------------------------------------------------------
    // 4. ferrous-dev-payment: dev_only guard + Shop checkout approve & decline-restock
    // ------------------------------------------------------------------------
    let (st_ip, _) = authed_json(
        &app,
        Method::POST,
        "/api/v1/plugins/install-bundled/ferrous-dev-payment",
        &cookie,
        &csrf,
        None,
    )
    .await?;
    ensure(
        st_ip == StatusCode::CREATED,
        "install dev payment plugin must return 201",
    )?;

    // Approving dev_only plugin WITHOUT confirmDevOnly=true MUST fail with 400!
    let (st_deny_dev, _) = authed_json(
        &app,
        Method::POST,
        "/api/v1/plugins/ferrous-dev-payment/approve",
        &cookie,
        &csrf,
        Some(json!({ "confirmDevOnly": false })),
    )
    .await?;
    ensure(
        st_deny_dev == StatusCode::BAD_REQUEST,
        "approving dev_only plugin without confirmDevOnly=true must be rejected with 400",
    )?;

    let (st_ok_dev, _) = authed_json(
        &app,
        Method::POST,
        "/api/v1/plugins/ferrous-dev-payment/approve",
        &cookie,
        &csrf,
        Some(json!({ "confirmDevOnly": true })),
    )
    .await?;
    ensure(
        st_ok_dev == StatusCode::OK,
        "approving dev_only plugin with confirmation must succeed",
    )?;

    // Shop SSR must surface plugin payment option with [DEV ONLY] tag
    let (st_shop_ssr, html_shop) = get_text(&app, "/shop?lang=vi").await?;
    ensure(
        st_shop_ssr == StatusCode::OK
            && html_shop.contains("plugin:ferrous-dev-payment")
            && html_shop.contains("[DEV ONLY]"),
        "/shop SSR must list active payment plugin with [DEV ONLY] warning",
    )?;

    // Create a product (stock=2) and checkout using `plugin:ferrous-dev-payment`
    let (st_prod, prod_val) = authed_json(
        &app,
        Method::POST,
        "/api/v1/shop/products",
        &cookie,
        &csrf,
        Some(json!({
            "slug": "ao-thun-ferrous",
            "locale": "vi",
            "title": "Ao thun Ferrous Rust",
            "status": "active",
            "variants": [
                { "sku": "FC-TEE-L", "title": "Size L", "priceAmount": 250000, "stockQty": 2, "isActive": true }
            ]
        })),
    )
    .await?;
    ensure(
        st_prod == StatusCode::CREATED,
        "product creation must succeed",
    )?;
    let var_id = prod_val
        .get("variants")
        .and_then(Value::as_array)
        .and_then(|a| a.first())
        .and_then(|v| v.get("id"))
        .and_then(Value::as_str)
        .context("variant id missing")?
        .to_string();

    let (_, cart_cookie_opt, _) = public_json(
        &app,
        Method::POST,
        "/api/v1/public/shop/cart/items",
        None,
        Some(json!({ "variantId": var_id, "quantity": 1 })),
    )
    .await?;
    let cart_cookie = cart_cookie_opt.context("missing fcms_cart cookie")?;

    let (st_buy, _, order_val) = public_json(
        &app,
        Method::POST,
        "/api/v1/public/shop/checkout",
        Some(&cart_cookie),
        Some(json!({
            "customerName": "Nguyen Van B",
            "customerEmail": "b@example.vn",
            "customerPhone": "0912345678",
            "shippingAddress": "Ha Noi",
            "paymentMethod": "plugin:ferrous-dev-payment"
        })),
    )
    .await?;
    ensure(
        st_buy == StatusCode::CREATED,
        "checkout via dev payment plugin must return 201",
    )?;
    ensure(
        order_val.get("paymentStatus").and_then(Value::as_str) == Some("paid")
            && order_val
                .get("vietqrReference")
                .and_then(Value::as_str)
                .map(|r| r.starts_with("DEVTX-"))
                .unwrap_or(false),
        "dev payment plugin must mark order paid with DEVTX- reference",
    )?;

    // Switch dev payment plugin to `decline` mode -> checkout must fail AND restore stock back to 1!
    let (st_dec_cfg, _) = authed_json(
        &app,
        Method::PUT,
        "/api/v1/plugins/ferrous-dev-payment/settings",
        &cookie,
        &csrf,
        Some(json!({ "settings": { "merchant_label": "DEV", "simulate_mode": "decline" } })),
    )
    .await?;
    ensure(
        st_dec_cfg == StatusCode::OK,
        "setting simulate_mode=decline must succeed",
    )?;

    let (_, cart_cookie2_opt, _) = public_json(
        &app,
        Method::POST,
        "/api/v1/public/shop/cart/items",
        None,
        Some(json!({ "variantId": var_id, "quantity": 1 })),
    )
    .await?;
    let cart_cookie2 = cart_cookie2_opt.context("missing second cart cookie")?;

    let (st_declined, _, _) = public_json(
        &app,
        Method::POST,
        "/api/v1/public/shop/checkout",
        Some(&cart_cookie2),
        Some(json!({
            "customerName": "Nguyen Van C",
            "customerEmail": "c@example.vn",
            "customerPhone": "0912345679",
            "shippingAddress": "Da Nang",
            "paymentMethod": "plugin:ferrous-dev-payment"
        })),
    )
    .await?;
    ensure(
        st_declined == StatusCode::BAD_REQUEST,
        "declined payment plugin checkout must return 400",
    )?;

    let (_, prods_now) = authed_json(
        &app,
        Method::GET,
        "/api/v1/shop/products",
        &cookie,
        &csrf,
        None,
    )
    .await?;
    let remaining_stock = prods_now
        .as_array()
        .and_then(|a| a.first())
        .and_then(|p| p.get("totalStock"))
        .and_then(Value::as_i64);
    ensure(
        remaining_stock == Some(1),
        "declined payment plugin order must automatically restore reserved variant stock back to 1",
    )?;

    // ------------------------------------------------------------------------
    // 5. ZIP Upload Security (anti-zip-slip) & Faulty Plugin Crash Isolation
    // ------------------------------------------------------------------------
    let evil_slip_zip = build_zip(&[("../escape.wasm", b"\0asm\x01\0\0\0")])?;
    let boundary = "----FerrousPluginBoundary";
    let slip_body = build_multipart_zip(boundary, "slip.zip", &evil_slip_zip);
    let slip_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/v1/plugins/upload")
                .header(header::HOST, "localhost")
                .header(header::ORIGIN, "http://localhost")
                .header(header::COOKIE, &cookie)
                .header("x-csrf-token", &csrf)
                .header(
                    header::CONTENT_TYPE,
                    format!("multipart/form-data; boundary={boundary}"),
                )
                .body(Body::from(slip_body))?,
        )
        .await?;
    ensure(
        slip_resp.status() == StatusCode::BAD_REQUEST,
        "plugin zip with ../ traversal must be rejected with 400",
    )?;

    // Upload a valid WASM binary whose `fcms_invoke` immediately traps (`unreachable`),
    // proving a crashing plugin NEVER brings down the CMS!
    let crash_wasm = wat::parse_str(
        r#"
        (module
          (memory (export "memory") 1)
          (func (export "fcms_alloc") (param i32) (result i32)
            i32.const 1024)
          (func (export "fcms_invoke") (param i32 i32) (result i64)
            unreachable)
        )
        "#,
    )?;
    let crash_toml = r#"
slug = "crash-test"
name = "Faulty Crash Plugin"
version = "0.1.0"
api_version = 1
wasm_file = "crash.wasm"

[limits]
max_memory_mb = 4
max_execution_ms = 100
max_fuel = 100000

[permissions]
routes = ["/ext/crash-test/boom"]
"#;
    let crash_zip = build_zip(&[
        ("plugin.toml", crash_toml.as_bytes()),
        ("crash.wasm", &crash_wasm),
    ])?;
    let crash_body = build_multipart_zip(boundary, "crash.zip", &crash_zip);
    let upload_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/v1/plugins/upload")
                .header(header::HOST, "localhost")
                .header(header::ORIGIN, "http://localhost")
                .header(header::COOKIE, &cookie)
                .header("x-csrf-token", &csrf)
                .header(
                    header::CONTENT_TYPE,
                    format!("multipart/form-data; boundary={boundary}"),
                )
                .body(Body::from(crash_body))?,
        )
        .await?;
    ensure(
        upload_resp.status() == StatusCode::CREATED,
        "valid crash-test plugin zip upload must return 201",
    )?;
    let (st_app_crash, _) = authed_json(
        &app,
        Method::POST,
        "/api/v1/plugins/crash-test/approve",
        &cookie,
        &csrf,
        Some(json!({})),
    )
    .await?;
    ensure(
        st_app_crash == StatusCode::OK,
        "approve crash-test plugin must succeed",
    )?;

    // Trigger trap inside WASM guest -> returns clean 400 error, CMS stays 100% healthy!
    let (st_boom, _) = get_text(&app, "/ext/crash-test/boom").await?;
    ensure(
        st_boom == StatusCode::BAD_REQUEST,
        "trapping plugin route must return controlled error without crashing server",
    )?;

    let (st_health, _) = get_text(&app, "/healthz").await?;
    ensure(
        st_health == StatusCode::OK,
        "CMS /healthz must remain 200 OK after a plugin traps",
    )?;

    // Verify lastError was recorded in DB for admin visibility
    let (_, after_list) =
        authed_json(&app, Method::GET, "/api/v1/plugins", &cookie, &csrf, None).await?;
    let crash_err = after_list
        .get("installed")
        .and_then(Value::as_array)
        .and_then(|arr| {
            arr.iter()
                .find(|p| p.get("slug").and_then(Value::as_str) == Some("crash-test"))
        })
        .and_then(|p| p.get("lastError"))
        .and_then(Value::as_str)
        .unwrap_or("");
    ensure(
        !crash_err.is_empty(),
        "plugin trap must record diagnostic message in lastError",
    )?;

    Ok(())
}
