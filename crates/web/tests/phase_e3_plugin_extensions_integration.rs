use anyhow::{bail, Result};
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
        bail!("assertion failed: {msg}")
    }
}

fn build_zip(entries: &[(&str, &[u8])]) -> Result<Vec<u8>> {
    let mut cur = Cursor::new(Vec::new());
    {
        let mut zw = zip::ZipWriter::new(&mut cur);
        let opts =
            SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        for (name, bytes) in entries {
            zw.start_file(*name, opts)?;
            zw.write_all(bytes)?;
        }
        zw.finish()?;
    }
    Ok(cur.into_inner())
}

fn extract_cookie(headers: &axum::http::HeaderMap, name: &str) -> Option<String> {
    let prefix = format!("{name}=");
    for val in headers.get_all(header::SET_COOKIE) {
        if let Ok(s) = val.to_str() {
            if let Some(rest) = s.strip_prefix(&prefix) {
                if let Some(tok) = rest.split(';').next() {
                    return Some(tok.to_string());
                }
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
) -> Result<(StatusCode, axum::http::HeaderMap, Value)> {
    let mut b = Request::builder()
        .method(method)
        .uri(uri)
        .header(header::HOST, "e3.example.test")
        .header(header::ORIGIN, "http://e3.example.test");
    if let Some(c) = cookie {
        b = b.header(header::COOKIE, c);
    }
    if let Some(t) = csrf {
        b = b.header("x-csrf-token", t);
    }
    let req = if let Some(val) = body {
        b = b.header(header::CONTENT_TYPE, "application/json");
        b.body(Body::from(serde_json::to_vec(&val)?))?
    } else {
        b.body(Body::empty())?
    };
    let resp = app.clone().oneshot(req).await?;
    let status = resp.status();
    let hdrs = resp.headers().clone();
    let bytes = resp.into_body().collect().await?.to_bytes();
    let parsed = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    Ok((status, hdrs, parsed))
}

/// Builds a tiny real WASM binary that returns a fixed JSON `PluginInvokeResponse`.
fn build_const_wasm(response_json: &str) -> Result<Vec<u8>> {
    let escaped = response_json.replace('\\', "\\\\").replace('"', "\\\"");
    let packed: i64 =
        i64::try_from((2048_u64 << 32) | u64::try_from(response_json.len()).unwrap_or(0))
            .unwrap_or(0);
    let wat = format!(
        r#"
        (module
          (memory (export "memory") 1)
          (data (i32.const 2048) "{escaped}")
          (func (export "fcms_alloc") (param i32) (result i32) i32.const 8192)
          (func (export "fcms_invoke") (param i32 i32) (result i64)
            i64.const {packed})
        )
        "#
    );
    Ok(wat::parse_str(&wat)?)
}

/// Builds a tiny real WASM binary that ALWAYS traps (`unreachable`) to test fail-open & circuit breaker.
fn build_trap_wasm() -> Result<Vec<u8>> {
    let wat = r#"
        (module
          (memory (export "memory") 1)
          (func (export "fcms_alloc") (param i32) (result i32) i32.const 1024)
          (func (export "fcms_invoke") (param i32 i32) (result i64) unreachable)
        )
    "#;
    Ok(wat::parse_str(wat)?)
}

#[tokio::test]
async fn phase_e3_full_plugin_extension_points_end_to_end() -> Result<()> {
    let tmp = TempDir::new("phase-e3")?;
    let db_path = tmp.0.join("e3.sqlite3");
    let db_url = format!("sqlite://{}?mode=rwc", db_path.display());
    let cfg = Config::load_with_overrides(None, Some(&db_url), Some(tmp.0.as_path()), None)?;
    let ctx = AppContext::init(cfg).await?;
    let app = build_app_router(ctx.clone());

    // 1. Setup site with Shop + News modules active
    let (st_setup, hdrs, setup_val) = json_call(
        &app,
        Method::POST,
        "/api/v1/setup/install",
        None,
        None,
        Some(json!({
            "siteTitle": "E3 Ecosystem Store",
            "siteTagline": "Phase E3 Testing",
            "publicUrl": "http://e3.example.test",
            "defaultLocale": "vi",
            "profile": "shop",
            "adminUsername": "admin",
            "adminEmail": "admin@e3.example.test",
            "adminDisplayName": "Admin E3",
            "adminPassword": "AdminE3-Strong-Password-2026!"
        })),
    )
    .await?;
    ensure(st_setup == StatusCode::CREATED, "setup must succeed")?;
    let admin_cookie = format!(
        "fcms_session={}",
        extract_cookie(&hdrs, "fcms_session").unwrap_or_default()
    );
    let admin_csrf = setup_val
        .get("csrfToken")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();

    // Create an editor user to verify `permission:settings.write` enforcement on Plugin REST APIs
    let (st_ed, _, _) = json_call(
        &app,
        Method::POST,
        "/api/v1/users",
        Some(&admin_cookie),
        Some(&admin_csrf),
        Some(json!({
            "username": "editor",
            "email": "editor@e3.example.test",
            "displayName": "Editor",
            "password": "EditorE3-Strong-Password-2026!",
            "roles": ["editor"]
        })),
    )
    .await?;
    ensure(st_ed == StatusCode::CREATED, "create editor must succeed")?;
    let (st_edl, ed_hdrs, ed_val) = json_call(
        &app,
        Method::POST,
        "/api/v1/auth/login",
        None,
        None,
        Some(json!({
            "identifier": "editor",
            "password": "EditorE3-Strong-Password-2026!"
        })),
    )
    .await?;
    ensure(st_edl == StatusCode::OK, "editor login must succeed")?;
    let ed_cookie = format!(
        "fcms_session={}",
        extract_cookie(&ed_hdrs, "fcms_session").unwrap_or_default()
    );
    let ed_csrf = ed_val
        .get("csrfToken")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();

    // 2. Install Plugin A: API routes (public, authenticated, permission:settings.write),
    //    Schema Admin Page + Sandboxed Iframe Page, Dashboard Widget, Cron Job, Rich Block Def
    let api_widget_wasm = build_const_wasm(
        r#"{"ok":true,"payload":{"kind":"metric","value":"42","subtitle":"Active Orders","tone":"ok","items":[],"title":"Plugin Admin Console","notice":"Action applied","components":[{"type":"stats","items":[{"label":"Ping","value":"OK"}]}],"pong":true}}"#,
    )?;
    let plugin_a_zip = build_zip(&[
        (
            "plugin.toml",
            r#"spec_version = 1
id = "acme.console-suite"
slug = "console-suite"
name = "Acme Console Suite"
version = "1.0.0"
api_version = 1
wasm_file = "suite.wasm"

[compatibility]
cms = ">=0.1.0, <1.0.0"
abi = ">=1, <2"

[permissions]
admin_iframe = true
blocks = ["promo_card"]

[[permissions.api_routes]]
path = "/api/v1/ext/console-suite/public-ping"
methods = ["GET"]
auth = "public"

[[permissions.api_routes]]
path = "/api/v1/ext/console-suite/member-info"
methods = ["GET"]
auth = "authenticated"

[[permissions.api_routes]]
path = "/api/v1/ext/console-suite/admin-only"
methods = ["POST"]
auth = "permission:settings.write"

[[permissions.block_defs]]
key = "promo_card"
label_vi = "Thẻ khuyến mãi"
label_en = "Promo Card"
category = "marketing"
icon = "sparkles"

[[permissions.block_defs.props_schema]]
key = "headline"
label_vi = "Tiêu đề"
label_en = "Headline"
kind = "text"
default_value = "Hot Deal"

[[permissions.admin_pages]]
slug = "overview"
title_vi = "Bảng điều khiển Suite"
title_en = "Suite Overview"
required_permission = "dashboard.read"
ui_mode = "schema"

[[permissions.admin_pages]]
slug = "canvas"
title_vi = "Sandbox Canvas"
title_en = "Sandbox Canvas"
required_permission = "plugins.manage"
ui_mode = "sandbox_iframe"
iframe_entry = "index.html"

[[permissions.dashboard_widgets]]
key = "orders_metric"
title_vi = "Đơn hôm nay"
title_en = "Today Orders"
size = "sm"

[[permissions.cron_jobs]]
name = "hourly_sync"
interval_seconds = 300
description = "Sync analytics metrics"
"#
            .as_bytes(),
        ),
        ("README.md", b"# Acme Console Suite\n"),
        ("LICENSE", b"MIT\n"),
        ("suite.wasm", &api_widget_wasm),
        (
            "admin_ui/index.html",
            b"<!doctype html><html><body><h1>Isolated Iframe</h1></body></html>",
        ),
    ])?;
    let rec_a = ctx.install_plugin_zip(plugin_a_zip).await?;
    ctx.approve_and_activate_plugin(&rec_a.slug, None).await?;

    // 2a. Verify Capabilities discovery returns rich blockDefs, adminPages, dashboardWidgets
    let (st_cap, _, cap_val) = json_call(
        &app,
        Method::GET,
        "/api/v1/plugins/capabilities",
        Some(&admin_cookie),
        None,
        None,
    )
    .await?;
    ensure(
        st_cap == StatusCode::OK,
        "capabilities endpoint must return 200",
    )?;
    ensure(
        cap_val
            .get("blocks")
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .any(|b| b.get("blockKind").and_then(Value::as_str) == Some("promo_card"))
            })
            .unwrap_or(false),
        "capabilities must include rich promo_card block",
    )?;
    ensure(
        cap_val
            .get("adminPages")
            .and_then(Value::as_array)
            .map(|a| a.len() == 2)
            .unwrap_or(false),
        "super_admin must see both schema and sandbox_iframe admin pages",
    )?;
    // Editor only sees `overview` (dashboard.read), NOT `canvas` (plugins.manage)
    let (st_ed_cap, _, ed_cap_val) = json_call(
        &app,
        Method::GET,
        "/api/v1/plugins/capabilities",
        Some(&ed_cookie),
        None,
        None,
    )
    .await?;
    ensure(
        st_ed_cap == StatusCode::OK,
        "editor capabilities must succeed",
    )?;
    ensure(
        ed_cap_val
            .get("adminPages")
            .and_then(Value::as_array)
            .map(|a| a.len() == 1)
            .unwrap_or(false),
        "editor must only see admin pages matching their RBAC permissions",
    )?;

    // 2b. Verify Plugin REST API dynamic auth (public vs authenticated vs permission:settings.write)
    let (st_pub, _, pub_val) = json_call(
        &app,
        Method::GET,
        "/api/v1/ext/console-suite/public-ping",
        None,
        None,
        None,
    )
    .await?;
    ensure(
        st_pub == StatusCode::OK && pub_val.get("pong").and_then(Value::as_bool) == Some(true),
        "public plugin API route must succeed without session",
    )?;
    let (st_unauth, _, _) = json_call(
        &app,
        Method::GET,
        "/api/v1/ext/console-suite/member-info",
        None,
        None,
        None,
    )
    .await?;
    ensure(
        st_unauth == StatusCode::UNAUTHORIZED,
        "authenticated plugin API route must reject anonymous caller with 401",
    )?;
    let (st_ed_ok, _, _) = json_call(
        &app,
        Method::GET,
        "/api/v1/ext/console-suite/member-info",
        Some(&ed_cookie),
        None,
        None,
    )
    .await?;
    ensure(
        st_ed_ok == StatusCode::OK,
        "authenticated plugin API route must accept logged-in editor",
    )?;
    let (st_ed_forb, _, _) = json_call(
        &app,
        Method::POST,
        "/api/v1/ext/console-suite/admin-only",
        Some(&ed_cookie),
        Some(&ed_csrf),
        Some(json!({ "op": "test" })),
    )
    .await?;
    ensure(
        st_ed_forb == StatusCode::FORBIDDEN,
        "permission:settings.write plugin API route must reject editor with 403",
    )?;
    let (st_adm_ok, _, _) = json_call(
        &app,
        Method::POST,
        "/api/v1/ext/console-suite/admin-only",
        Some(&admin_cookie),
        Some(&admin_csrf),
        Some(json!({ "op": "test" })),
    )
    .await?;
    ensure(
        st_adm_ok == StatusCode::OK,
        "permission:settings.write plugin API route must allow super_admin",
    )?;
    // Unapproved method on public-ping (only GET approved) -> 404
    let (st_bad_m, _, _) = json_call(
        &app,
        Method::POST,
        "/api/v1/ext/console-suite/public-ping",
        None,
        None,
        Some(json!({})),
    )
    .await?;
    ensure(
        st_bad_m == StatusCode::NOT_FOUND,
        "unapproved HTTP method on plugin API route must return 404",
    )?;

    // 2c. Verify Dashboard Widgets, Schema Admin Page (GET+POST), and Sandboxed Iframe asset headers
    let (st_w, _, widgets_val) = json_call(
        &app,
        Method::GET,
        "/api/v1/plugins/widgets?lang=en",
        Some(&admin_cookie),
        None,
        None,
    )
    .await?;
    ensure(st_w == StatusCode::OK, "widgets endpoint must succeed")?;
    ensure(
        widgets_val
            .as_array()
            .and_then(|a| a.first())
            .and_then(|w| w.get("payload"))
            .and_then(|p| p.get("value"))
            .and_then(Value::as_str)
            == Some("42"),
        "dashboard widget must execute WASM and return metric value '42'",
    )?;

    let (st_pg, _, pg_val) = json_call(
        &app,
        Method::GET,
        "/api/v1/plugins/console-suite/admin-pages/overview",
        Some(&admin_cookie),
        None,
        None,
    )
    .await?;
    ensure(
        st_pg == StatusCode::OK
            && pg_val
                .get("document")
                .and_then(|d| d.get("title"))
                .and_then(Value::as_str)
                == Some("Plugin Admin Console"),
        "schema admin page GET must return AdminUiDocument",
    )?;
    let (st_pg_post, _, _) = json_call(
        &app,
        Method::POST,
        "/api/v1/plugins/console-suite/admin-pages/overview",
        Some(&admin_cookie),
        Some(&admin_csrf),
        Some(json!({ "action": "refresh", "values": {} })),
    )
    .await?;
    ensure(
        st_pg_post == StatusCode::OK,
        "schema admin page POST action must succeed",
    )?;

    let iframe_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::GET)
                .uri("/api/v1/plugins/console-suite/iframe/index.html")
                .header(header::COOKIE, &admin_cookie)
                .body(Body::empty())?,
        )
        .await?;
    ensure(
        iframe_resp.status() == StatusCode::OK,
        "approved sandbox_iframe asset must return 200",
    )?;
    let iframe_csp = iframe_resp
        .headers()
        .get(header::CONTENT_SECURITY_POLICY)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    let iframe_xfo = iframe_resp
        .headers()
        .get(header::X_FRAME_OPTIONS)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    ensure(
        iframe_csp.contains("connect-src 'none'") && iframe_xfo == "SAMEORIGIN",
        &format!(
            "iframe asset MUST set strict CSP + SAMEORIGIN, got csp={iframe_csp} xfo={iframe_xfo}"
        ),
    )?;

    // 2d. Verify Cron Runs table sync & manual trigger
    let (st_crons, _, crons_val) = json_call(
        &app,
        Method::GET,
        "/api/v1/plugins/cron-runs",
        Some(&admin_cookie),
        None,
        None,
    )
    .await?;
    ensure(
        st_crons == StatusCode::OK && crons_val.as_array().map(|a| a.len()).unwrap_or(0) == 1,
        "activating plugin must register its approved cron job in plugin_cron_runs",
    )?;
    let (st_trig, _, trig_val) = json_call(
        &app,
        Method::POST,
        "/api/v1/plugins/console-suite/cron/hourly_sync/run",
        Some(&admin_cookie),
        Some(&admin_csrf),
        None,
    )
    .await?;
    ensure(
        st_trig == StatusCode::OK
            && trig_val.get("lastStatus").and_then(Value::as_str) == Some("ok"),
        "manual cron job trigger must execute in Wasmtime and record status 'ok'",
    )?;

    // 3. Install Plugin B: Custom Field Validator (`custom:sku-guard:sku_code`) + `filter:content.render`
    let field_reject_wasm = build_const_wasm(
        r#"{"ok":true,"payload":{"valid":false,"error":"SKU must start with FC-","entryId":"","contentType":"","slug":"","html":"<p>Filtered</p><script>alert(1)</script>"}}"#,
    )?;
    let plugin_b_zip = build_zip(&[
        (
            "plugin.toml",
            r#"spec_version = 1
id = "acme.sku-guard"
slug = "sku-guard"
name = "SKU Guard"
version = "1.0.0"
api_version = 1
wasm_file = "guard.wasm"

[compatibility]
cms = ">=0.1.0, <1.0.0"
abi = ">=1, <2"

[permissions]
hooks = ["filter:content.render"]

[[permissions.field_types]]
key = "sku_code"
label_vi = "Mã SKU chuẩn"
label_en = "Validated SKU"
storage_type = "string"
input_kind = "text"
"#
            .as_bytes(),
        ),
        ("README.md", b"# SKU Guard\n"),
        ("LICENSE", b"MIT\n"),
        ("guard.wasm", &field_reject_wasm),
    ])?;
    let rec_b = ctx.install_plugin_zip(plugin_b_zip).await?;
    ctx.approve_and_activate_plugin(&rec_b.slug, None).await?;

    // Create Content Type using `custom:sku-guard:sku_code`
    let (st_ct, _, ct_val) = json_call(
        &app,
        Method::POST,
        "/api/v1/content-types",
        Some(&admin_cookie),
        Some(&admin_csrf),
        Some(json!({
            "slug": "catalog-item",
            "name": { "vi": "Hàng hóa", "en": "Catalog Item" },
            "schema": [{
                "key": "item_sku",
                "labelVi": "Mã SKU",
                "labelEn": "SKU Code",
                "fieldType": "custom:sku-guard:sku_code",
                "required": true
            }]
        })),
    )
    .await?;
    ensure(
        st_ct == StatusCode::CREATED,
        &format!("content type with custom plugin field must succeed, got {st_ct} {ct_val}"),
    )?;
    let ct_id = ct_val.get("id").and_then(Value::as_str).unwrap_or("");
    // Creating an entry triggers WASM field validator which rejects with 400 + custom error!
    let (st_bad_entry, _, bad_entry_val) = json_call(
        &app,
        Method::POST,
        "/api/v1/entries",
        Some(&admin_cookie),
        Some(&admin_csrf),
        Some(json!({
            "contentTypeId": ct_id,
            "locale": "vi",
            "slug": "bad-sku-item",
            "title": "Bad SKU",
            "status": "draft",
            "fields": { "item_sku": "INVALID-123" }
        })),
    )
    .await?;
    ensure(
        st_bad_entry == StatusCode::BAD_REQUEST
            && bad_entry_val
                .get("error")
                .and_then(Value::as_str)
                .unwrap_or("")
                .contains("FC-"),
        &format!("custom field plugin validator must reject invalid SKU, got {st_bad_entry} {bad_entry_val}"),
    )?;

    // Verify `filter:content.render` runs and strips `<script>` via ammonia!
    let filtered = ctx
        .run_content_render_filters(
            ferrous_cms_core::ferrous_cms_plugin_sdk::ContentRenderFilterPayload {
                entry_id: "e1".into(),
                content_type: "post".into(),
                slug: "hello".into(),
                html: "<p>Orig</p>".into(),
            },
            "vi",
        )
        .await;
    ensure(
        filtered.html.contains("Filtered") && !filtered.html.contains("<script"),
        &format!(
            "filter:content.render must transform & sanitize HTML, got: {}",
            filtered.html
        ),
    )?;

    // 4. Shop Shipping Providers (`shipping:quote` + `shipping:create_shipment`),
    //    Fail-Open on broken shipping plugin, and Payment (`charge` + `verify` + `refund`)!
    let ship_ok_wasm = build_const_wasm(
        r#"{"ok":true,"payload":{"quotes":[{"serviceCode":"express_24h","label":"VietShip Hỏa Tốc 24h","feeAmount":42000,"estimatedDays":"1"}],"trackingCode":"VS-TRACK-998877","carrierStatus":"created","labelUrl":""}}"#,
    )?;
    let ship_ok_zip = build_zip(&[
        (
            "plugin.toml",
            br#"spec_version = 1
id = "vietship.carrier"
slug = "vietship-fast"
name = "VietShip Fast"
version = "1.0.0"
api_version = 1
wasm_file = "ship.wasm"
[compatibility]
cms = ">=0.1.0, <1.0.0"
abi = ">=1, <2"
[permissions]
hooks = ["shipping:quote", "shipping:create_shipment"]
"#,
        ),
        ("README.md", b"# VietShip\n"),
        ("LICENSE", b"MIT\n"),
        ("ship.wasm", &ship_ok_wasm),
    ])?;
    let rec_ship = ctx.install_plugin_zip(ship_ok_zip).await?;
    ctx.approve_and_activate_plugin(&rec_ship.slug, None)
        .await?;

    // Also install a BROKEN trapping shipping plugin to verify fail-open guarantee!
    let broken_ship_zip = build_zip(&[
        (
            "plugin.toml",
            br#"spec_version = 1
id = "broken.carrier"
slug = "broken-carrier"
name = "Broken Carrier"
version = "1.0.0"
api_version = 1
wasm_file = "trap.wasm"
[compatibility]
cms = ">=0.1.0, <1.0.0"
abi = ">=1, <2"
[permissions]
hooks = ["shipping:quote"]
"#,
        ),
        ("README.md", b"# Broken\n"),
        ("LICENSE", b"MIT\n"),
        ("trap.wasm", &build_trap_wasm()?),
    ])?;
    let rec_broken = ctx.install_plugin_zip(broken_ship_zip).await?;
    ctx.approve_and_activate_plugin(&rec_broken.slug, None)
        .await?;

    // Install full Payment Gateway plugin supporting `charge` + `verify` + `refund`
    let pay_full_wasm = build_const_wasm(
        r#"{"ok":true,"payload":{"approved":true,"verified":true,"refunded":true,"paymentStatus":"refunded","reference":"PAY-OK-101","refundReference":"REF-OK-202","message":"ok"}}"#,
    )?;
    let pay_full_zip = build_zip(&[
        (
            "plugin.toml",
            br#"spec_version = 1
id = "acme.pay-full"
slug = "acme-pay-full"
name = "Acme Full Pay"
version = "1.0.0"
api_version = 1
wasm_file = "pay.wasm"
[compatibility]
cms = ">=0.1.0, <1.0.0"
abi = ">=1, <2"
[permissions]
hooks = ["payment:charge", "payment:verify", "payment:refund"]
"#,
        ),
        ("README.md", b"# Acme Pay\n"),
        ("LICENSE", b"MIT\n"),
        ("pay.wasm", &pay_full_wasm),
    ])?;
    let rec_pay = ctx.install_plugin_zip(pay_full_zip).await?;
    ctx.approve_and_activate_plugin(&rec_pay.slug, None).await?;

    // Create a product & add to cart
    let (st_prod, _, prod_val) = json_call(
        &app,
        Method::POST,
        "/api/v1/shop/products",
        Some(&admin_cookie),
        Some(&admin_csrf),
        Some(json!({
            "slug": "rust-mug",
            "locale": "vi",
            "title": "Rust Ceramic Mug",
            "status": "active",
            "variants": [{
                "sku": "MUG-01",
                "title": "Black",
                "priceAmount": 150000,
                "stockQty": 10,
                "isActive": true
            }]
        })),
    )
    .await?;
    ensure(
        st_prod == StatusCode::CREATED,
        "create product must succeed",
    )?;
    let var_id = prod_val
        .get("variants")
        .and_then(Value::as_array)
        .and_then(|a| a.first())
        .and_then(|v| v.get("id"))
        .and_then(Value::as_str)
        .unwrap_or("");

    let (st_add, cart_hdrs, _) = json_call(
        &app,
        Method::POST,
        "/api/v1/public/shop/cart/items",
        None,
        None,
        Some(json!({ "variantId": var_id, "quantity": 1 })),
    )
    .await?;
    ensure(st_add == StatusCode::OK, "add cart item must succeed")?;
    let cart_cookie = format!(
        "fcms_cart={}",
        extract_cookie(&cart_hdrs, "fcms_cart").unwrap_or_default()
    );

    // 4a. Shipping quotes MUST succeed fail-open (skipping broken-carrier) and include builtin + vietship-fast!
    let (st_q, _, quotes_val) = json_call(
        &app,
        Method::POST,
        "/api/v1/public/shop/shipping-quotes",
        Some(&cart_cookie),
        None,
        Some(json!({
            "destinationAddress": "123 Nguyen Hue",
            "province": "Ho Chi Minh",
            "district": "Quan 1"
        })),
    )
    .await?;
    ensure(
        st_q == StatusCode::OK,
        "shipping quotes endpoint must succeed fail-open",
    )?;
    let quotes = quotes_val
        .get("quotes")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    ensure(
        quotes
            .iter()
            .any(|q| q.get("provider").and_then(Value::as_str) == Some("builtin"))
            && quotes.iter().any(|q| {
                q.get("provider").and_then(Value::as_str) == Some("vietship-fast")
                    && q.get("feeAmount").and_then(Value::as_i64) == Some(42000)
            }),
        &format!(
            "shipping quotes must include builtin AND vietship-fast (42000), got: {quotes_val}"
        ),
    )?;

    // 4b. Checkout with `vietship-fast` + `plugin:acme-pay-full` -> server computes total = 150000 + 42000 = 192000
    //     and persists shippingTrackingCode = "VS-TRACK-998877"!
    let (st_co, _, order_val) = json_call(
        &app,
        Method::POST,
        "/api/v1/public/shop/checkout",
        Some(&cart_cookie),
        None,
        Some(json!({
            "customerName": "Nguyen Van A",
            "customerPhone": "0909123456",
            "shippingAddress": "123 Nguyen Hue, Q1",
            "shippingProvince": "Ho Chi Minh",
            "shippingProvider": "vietship-fast",
            "shippingService": "express_24h",
            "paymentMethod": "plugin:acme-pay-full"
        })),
    )
    .await?;
    ensure(
        st_co == StatusCode::CREATED,
        &format!(
            "checkout with plugin shipping + plugin payment must succeed, got {st_co} {order_val}"
        ),
    )?;
    ensure(
        order_val.get("shippingProvider").and_then(Value::as_str) == Some("vietship-fast")
            && order_val.get("shippingAmount").and_then(Value::as_i64) == Some(42000)
            && order_val.get("totalAmount").and_then(Value::as_i64) == Some(192000)
            && order_val
                .get("shippingTrackingCode")
                .and_then(Value::as_str)
                == Some("VS-TRACK-998877"),
        &format!(
            "order must persist server-quoted shipping & carrier tracking code, got: {order_val}"
        ),
    )?;
    let order_id = order_val.get("id").and_then(Value::as_str).unwrap_or("");

    // 4c. Call Admin Payment Verify & Payment Refund endpoints on the plugin-paid order!
    let (st_ver, _, ver_val) = json_call(
        &app,
        Method::POST,
        &format!("/api/v1/shop/orders/{order_id}/payment-verify"),
        Some(&admin_cookie),
        Some(&admin_csrf),
        None,
    )
    .await?;
    ensure(
        st_ver == StatusCode::OK
            && ver_val
                .get("verification")
                .and_then(|v| v.get("verified"))
                .and_then(Value::as_bool)
                == Some(true),
        &format!("payment-verify must succeed, got {st_ver} {ver_val}"),
    )?;
    let (st_ref, _, ref_val) = json_call(
        &app,
        Method::POST,
        &format!("/api/v1/shop/orders/{order_id}/payment-refund"),
        Some(&admin_cookie),
        Some(&admin_csrf),
        Some(json!({ "reason": "Customer requested cancellation" })),
    )
    .await?;
    ensure(
        st_ref == StatusCode::OK
            && ref_val
                .get("order")
                .and_then(|o| o.get("paymentStatus"))
                .and_then(Value::as_str)
                == Some("refunded"),
        &format!(
            "payment-refund must update order paymentStatus to refunded, got {st_ref} {ref_val}"
        ),
    )?;

    Ok(())
}
