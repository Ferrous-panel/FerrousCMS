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
    let json = body_json(resp).await?;
    Ok((status, json))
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
    let json = body_json(resp).await?;
    Ok((status, cart_cookie, json))
}

async fn get_text(app: &axum::Router, uri: &str) -> Result<(StatusCode, String, String)> {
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
    let ct = resp
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_string();
    let text = body_string(resp).await?;
    Ok((status, ct, text))
}

async fn setup_app() -> Result<(TempDir, axum::Router, String, String)> {
    let tmp = TempDir::new("phase4")?;
    let db_path = tmp.0.join("cms.sqlite3");
    let db_url = format!("sqlite://{}?mode=rwc", db_path.display());

    let mut cfg = Config::for_test(tmp.0.clone(), db_url)?;
    cfg.public_url = "https://cms.example.vn".to_string();

    let ctx = AppContext::init(cfg).await?;
    let app = build_app_router(ctx);

    // Install with ONLY `news` active first so we can verify module gating (404 when disabled).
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
                        "siteTitle": "Ferrous Phase 4 Suite",
                        "siteTagline": "Pure Rust Modular CMS",
                        "publicUrl": "https://cms.example.vn",
                        "defaultLocale": "vi",
                        "profile": "news",
                        "adminUsername": "admin",
                        "adminEmail": "admin@example.vn",
                        "adminDisplayName": "Bien Tap Vien",
                        "adminPassword": "StrongPassword!2026"
                    })
                    .to_string(),
                ))?,
        )
        .await?;
    ensure(
        setup_resp.status() == StatusCode::CREATED,
        "setup install should return 201",
    )?;
    let cookie = extract_cookie(&setup_resp, "fcms_session=")
        .context("missing session cookie after setup")?;
    let setup_body = body_json(setup_resp).await?;
    let csrf = setup_body
        .get("csrfToken")
        .and_then(Value::as_str)
        .context("missing csrfToken")?
        .to_string();

    Ok((tmp, app, cookie, csrf))
}

#[tokio::test]
async fn phase4_module_gating_news_shop_company_portfolio_end_to_end() -> Result<()> {
    let (_tmp, app, cookie, csrf) = setup_app().await?;

    // ------------------------------------------------------------------------
    // 1. Module Enable/Disable Gating (shop, company, portfolio start disabled)
    // ------------------------------------------------------------------------
    let (st_shop_off, _, _) = get_text(&app, "/shop").await?;
    ensure(
        st_shop_off == StatusCode::NOT_FOUND,
        "/shop must return 404 when shop module is disabled",
    )?;
    let (st_port_off, _, _) = get_text(&app, "/portfolio").await?;
    ensure(
        st_port_off == StatusCode::NOT_FOUND,
        "/portfolio must return 404 when portfolio module is disabled",
    )?;
    let (st_pub_shop_off, _, _) = public_json(
        &app,
        Method::GET,
        "/api/v1/public/shop/products",
        None,
        None,
    )
    .await?;
    ensure(
        st_pub_shop_off == StatusCode::NOT_FOUND,
        "/api/v1/public/shop/products must return 404 when shop module is disabled",
    )?;
    let (st_contact_off, _, _) = public_json(
        &app,
        Method::POST,
        "/api/v1/public/contact",
        None,
        Some(json!({
            "name": "Nguyen Van A",
            "email": "a@example.vn",
            "message": "Testing disabled company module."
        })),
    )
    .await?;
    ensure(
        st_contact_off == StatusCode::NOT_FOUND,
        "/api/v1/public/contact must return 404 when company module is disabled",
    )?;

    // Enable all 4 site modules via PUT /api/v1/settings
    let (st_set, _) = authed_json(
        &app,
        Method::PUT,
        "/api/v1/settings",
        &cookie,
        &csrf,
        Some(json!({
            "siteTitle": "Ferrous Phase 4 Suite",
            "siteTagline": "Pure Rust Modular CMS",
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
        "PUT /api/v1/settings must succeed",
    )?;

    // Static module script must serve with JS MIME type (strict CSP, no inline script)
    let (st_js, ct_js, body_js) = get_text(&app, "/static/modules.js").await?;
    ensure(
        st_js == StatusCode::OK,
        "/static/modules.js must return 200",
    )?;
    ensure(
        ct_js.contains("javascript") && body_js.contains("/api/v1/public/shop/checkout"),
        "/static/modules.js must return JS containing shop & contact handlers",
    )?;

    // ------------------------------------------------------------------------
    // 2. News Module: Categories, Featured Posts, Search, Author Profile, RSS & Sitemap
    // ------------------------------------------------------------------------
    let (st_tax, tax_val) = authed_json(
        &app,
        Method::GET,
        "/api/v1/taxonomies",
        &cookie,
        &csrf,
        None,
    )
    .await?;
    ensure(
        st_tax == StatusCode::OK,
        "GET /api/v1/taxonomies must succeed",
    )?;
    let cat_tax_id = tax_val
        .as_array()
        .and_then(|arr| {
            arr.iter()
                .find(|t| t.get("slug").and_then(Value::as_str) == Some("category"))
        })
        .and_then(|t| t.get("id").and_then(Value::as_str))
        .context("category taxonomy must be seeded")?
        .to_string();

    let (st_term, term_val) = authed_json(
        &app,
        Method::POST,
        &format!("/api/v1/taxonomies/{cat_tax_id}/terms"),
        &cookie,
        &csrf,
        Some(json!({
            "locale": "vi",
            "name": "Ky Thuat Rust",
            "slug": "ky-thuat-rust",
            "description": "Bai viet chuyen sau ve Rust"
        })),
    )
    .await?;
    ensure(
        st_term == StatusCode::CREATED,
        "creating category term must return 201",
    )?;
    let term_id = term_val
        .get("id")
        .and_then(Value::as_str)
        .context("term id missing")?
        .to_string();

    let (st_cts, cts_val) = authed_json(
        &app,
        Method::GET,
        "/api/v1/content-types",
        &cookie,
        &csrf,
        None,
    )
    .await?;
    ensure(
        st_cts == StatusCode::OK,
        "GET /api/v1/content-types must succeed",
    )?;
    let post_ct_id = cts_val
        .as_array()
        .and_then(|arr| {
            arr.iter()
                .find(|c| c.get("slug").and_then(Value::as_str) == Some("post"))
        })
        .and_then(|c| c.get("id").and_then(Value::as_str))
        .context("post content type must exist")?
        .to_string();
    let page_ct_id = cts_val
        .as_array()
        .and_then(|arr| {
            arr.iter()
                .find(|c| c.get("slug").and_then(Value::as_str) == Some("page"))
        })
        .and_then(|c| c.get("id").and_then(Value::as_str))
        .context("page content type must exist")?
        .to_string();

    // Publish 1 featured Rust post + 1 regular post
    let (st_p1, _) = authed_json(
        &app,
        Method::POST,
        "/api/v1/entries",
        &cookie,
        &csrf,
        Some(json!({
            "contentTypeId": post_ct_id,
            "locale": "vi",
            "title": "Toi uu Tokio & Axum tren VPS",
            "slug": "toi-uu-tokio-axum",
            "excerpt": "Huong dan toi uu hieu nang Rust backend & XML <escaped>.",
            "status": "published",
            "isFeatured": true,
            "termIds": [term_id],
            "blocks": [
                { "id": "b1", "kind": "paragraph", "data": { "text": "FerrousCMS chay thuan Rust voi do tre thap." } }
            ]
        })),
    )
    .await?;
    ensure(
        st_p1 == StatusCode::CREATED,
        "creating featured post must succeed",
    )?;

    let (st_p2, _) = authed_json(
        &app,
        Method::POST,
        "/api/v1/entries",
        &cookie,
        &csrf,
        Some(json!({
            "contentTypeId": post_ct_id,
            "locale": "vi",
            "title": "Ban tin thuong nhat",
            "slug": "ban-tin-thuong-nhat",
            "excerpt": "Bai viet thong thuong khong noi bat.",
            "status": "published",
            "isFeatured": false,
            "blocks": []
        })),
    )
    .await?;
    ensure(
        st_p2 == StatusCode::CREATED,
        "creating regular post must succeed",
    )?;

    // Verify /news?featured=1 filters strictly to featured post
    let (st_feat, _, html_feat) = get_text(&app, "/news?lang=vi&featured=1").await?;
    ensure(
        st_feat == StatusCode::OK,
        "/news?featured=1 must return 200",
    )?;
    ensure(
        html_feat.contains("Toi uu Tokio &amp; Axum tren VPS")
            && !html_feat.contains("Ban tin thuong nhat"),
        "/news?featured=1 must include only featured stories",
    )?;

    // Verify /news?category=ky-thuat-rust & search q=Tokio
    let (st_cat, _, html_cat) =
        get_text(&app, "/news?lang=vi&category=ky-thuat-rust&q=Tokio").await?;
    ensure(
        st_cat == StatusCode::OK,
        "/news category+search must return 200",
    )?;
    ensure(
        html_cat.contains("Toi uu Tokio &amp; Axum tren VPS"),
        "/news category+search must match the categorized post",
    )?;

    // Verify author profile page /authors/admin
    let (st_author, _, html_author) = get_text(&app, "/authors/admin?lang=vi").await?;
    ensure(
        st_author == StatusCode::OK,
        "/authors/admin must return 200",
    )?;
    ensure(
        html_author.contains("Bien Tap Vien")
            && html_author.contains("Toi uu Tokio &amp; Axum tren VPS"),
        "/authors/admin must render author display name and posts",
    )?;

    // Verify RSS 2.0 XML escaping
    let (st_rss, ct_rss, body_rss) = get_text(&app, "/rss.xml").await?;
    ensure(st_rss == StatusCode::OK, "/rss.xml must return 200")?;
    ensure(
        ct_rss.contains("rss+xml") || ct_rss.contains("xml"),
        "/rss.xml must return XML content type",
    )?;
    ensure(
        body_rss.contains("<rss version=\"2.0\"")
            && body_rss.contains("Toi uu Tokio &amp; Axum tren VPS")
            && body_rss.contains("&lt;escaped&gt;"),
        "/rss.xml must be valid XML-escaped RSS 2.0 feed",
    )?;

    // ------------------------------------------------------------------------
    // 3. Shop Module: Integer i64 Pricing, Stock Guard, Coupon, Tamper-Proof VietQR Checkout & Restock
    // ------------------------------------------------------------------------
    let (st_scfg, _) = authed_json(
        &app,
        Method::PUT,
        "/api/v1/shop/config",
        &cookie,
        &csrf,
        Some(json!({
            "currency": "VND",
            "defaultShippingFee": 30000,
            "freeShippingThreshold": 500000,
            "codEnabled": true,
            "vietqrEnabled": true,
            "bankBin": "970422",
            "bankName": "MB Bank",
            "bankAccount": "0123456789",
            "bankAccountName": "CONG TY FERROUS"
        })),
    )
    .await?;
    ensure(
        st_scfg == StatusCode::OK,
        "PUT /api/v1/shop/config must succeed",
    )?;

    let (st_prod, prod_val) = authed_json(
        &app,
        Method::POST,
        "/api/v1/shop/products",
        &cookie,
        &csrf,
        Some(json!({
            "slug": "ban-phim-co-rust",
            "locale": "vi",
            "title": "Ban phim co Ferrous 75",
            "summary": "Khung nhom CNC, switch co em ai.",
            "status": "active",
            "isFeatured": true,
            "variants": [
                {
                    "sku": "FC-KB75-BLK",
                    "title": "Den Nhom / Linear",
                    "priceAmount": 300000,
                    "stockQty": 3,
                    "isActive": true
                }
            ]
        })),
    )
    .await?;
    ensure(
        st_prod == StatusCode::CREATED,
        "creating product must return 201",
    )?;
    let variant_id = prod_val
        .get("variants")
        .and_then(Value::as_array)
        .and_then(|arr| arr.first())
        .and_then(|v| v.get("id"))
        .and_then(Value::as_str)
        .context("product variant id missing")?
        .to_string();

    // Create 10% coupon SAVE10 (usageLimit = 2)
    let (st_cpn, _) = authed_json(
        &app,
        Method::POST,
        "/api/v1/shop/coupons",
        &cookie,
        &csrf,
        Some(json!({
            "code": "SAVE10",
            "discountType": "percent",
            "discountValue": 10,
            "minOrderAmount": 100000,
            "usageLimit": 2
        })),
    )
    .await?;
    ensure(
        st_cpn == StatusCode::CREATED,
        "creating coupon SAVE10 must return 201",
    )?;

    // Verify SSR storefront & product detail render cleanly
    let (st_shop_ssr, _, html_shop) = get_text(&app, "/shop?lang=vi").await?;
    ensure(
        st_shop_ssr == StatusCode::OK && html_shop.contains("Ban phim co Ferrous 75"),
        "/shop SSR must list active product",
    )?;
    let (st_pdp, _, html_pdp) = get_text(&app, "/shop/ban-phim-co-rust?lang=vi").await?;
    ensure(
        st_pdp == StatusCode::OK && html_pdp.contains("FC-KB75-BLK"),
        "/shop/{slug} SSR must render product detail and variant SKU",
    )?;

    // Oversell guard: trying to add qty=10 when stock is 3 must be rejected (409 Conflict)
    let (st_over, _, _) = public_json(
        &app,
        Method::POST,
        "/api/v1/public/shop/cart/items",
        None,
        Some(json!({ "variantId": variant_id, "quantity": 10 })),
    )
    .await?;
    ensure(
        st_over == StatusCode::CONFLICT,
        "adding quantity exceeding stock must return 409 Conflict",
    )?;

    // Add valid qty=2 (2 * 300_000 = 600_000 VND) and capture fcms_cart cookie
    let (st_add, cart_cookie_opt, cart_val) = public_json(
        &app,
        Method::POST,
        "/api/v1/public/shop/cart/items",
        None,
        Some(json!({ "variantId": variant_id, "quantity": 2 })),
    )
    .await?;
    ensure(
        st_add == StatusCode::OK,
        "adding 2 items to cart must succeed",
    )?;
    let cart_cookie = cart_cookie_opt.context("fcms_cart cookie must be set")?;
    ensure(
        cart_val.get("subtotalAmount").and_then(Value::as_i64) == Some(600_000),
        "subtotal must be exactly 600000 integer VND",
    )?;

    // Apply coupon SAVE10 -> discount = 60_000, net = 540_000 >= freeShippingThreshold(500_000) -> shipping = 0, total = 540_000
    let (st_apply, _, cart_after_cpn) = public_json(
        &app,
        Method::POST,
        "/api/v1/public/shop/cart/coupon",
        Some(&cart_cookie),
        Some(json!({ "code": "SAVE10" })),
    )
    .await?;
    ensure(st_apply == StatusCode::OK, "applying coupon must succeed")?;
    ensure(
        cart_after_cpn.get("discountAmount").and_then(Value::as_i64) == Some(60_000)
            && cart_after_cpn.get("shippingAmount").and_then(Value::as_i64) == Some(0)
            && cart_after_cpn.get("totalAmount").and_then(Value::as_i64) == Some(540_000),
        "server must compute exact integer totals: discount=60000, shipping=0, total=540000",
    )?;

    // Checkout via VietQR — intentionally include tampered client totalAmount=1 to prove server ignores it!
    let (st_chk, _, order_val) = public_json(
        &app,
        Method::POST,
        "/api/v1/public/shop/checkout",
        Some(&cart_cookie),
        Some(json!({
            "customerName": "Tran Minh Hoang",
            "customerEmail": "hoang@example.vn",
            "customerPhone": "0901234567",
            "shippingAddress": "123 Le Loi, Q1, TP.HCM",
            "note": "Giao gio hanh chinh",
            "paymentMethod": "vietqr",
            "totalAmount": 1,
            "subtotalAmount": 1
        })),
    )
    .await?;
    ensure(
        st_chk == StatusCode::CREATED,
        "VietQR checkout must return 201",
    )?;
    ensure(
        order_val.get("totalAmount").and_then(Value::as_i64) == Some(540_000),
        "server-side integer totalAmount must ignore tampered client values and equal 540000",
    )?;
    let vietqr_payload = order_val
        .get("vietqrPayload")
        .and_then(Value::as_str)
        .context("missing vietqrPayload")?;
    let vietqr_svg = order_val
        .get("vietqrSvg")
        .and_then(Value::as_str)
        .context("missing vietqrSvg")?;
    ensure(
        vietqr_payload.contains("A000000727")
            && vietqr_payload.contains("970422")
            && vietqr_payload.contains("5406540000")
            && vietqr_svg.contains("<svg"),
        "VietQR checkout must generate EMVCo NAPAS 247 payload with exact amount & SVG QR",
    )?;
    let order_id = order_val
        .get("id")
        .and_then(Value::as_str)
        .context("missing order id")?
        .to_string();

    // Verify variant stock decremented atomically from 3 -> 1
    let (st_prods1, prods_after_buy) = authed_json(
        &app,
        Method::GET,
        "/api/v1/shop/products",
        &cookie,
        &csrf,
        None,
    )
    .await?;
    ensure(
        st_prods1 == StatusCode::OK,
        "admin list products must succeed",
    )?;
    let stock_after_buy = prods_after_buy
        .as_array()
        .and_then(|arr| arr.first())
        .and_then(|p| p.get("totalStock"))
        .and_then(Value::as_i64);
    ensure(
        stock_after_buy == Some(1),
        "stock must decrement atomically from 3 to 1 after checkout",
    )?;

    // Cancel order via admin API -> verify stock is automatically restored from 1 -> 3!
    let (st_cancel, _) = authed_json(
        &app,
        Method::PUT,
        &format!("/api/v1/shop/orders/{order_id}/status"),
        &cookie,
        &csrf,
        Some(json!({
            "orderStatus": "cancelled",
            "paymentStatus": "refunded"
        })),
    )
    .await?;
    ensure(
        st_cancel == StatusCode::OK,
        "cancelling order must return 200",
    )?;

    let (_, prods_after_cancel) = authed_json(
        &app,
        Method::GET,
        "/api/v1/shop/products",
        &cookie,
        &csrf,
        None,
    )
    .await?;
    let stock_after_cancel = prods_after_cancel
        .as_array()
        .and_then(|arr| arr.first())
        .and_then(|p| p.get("totalStock"))
        .and_then(Value::as_i64);
    ensure(
        stock_after_cancel == Some(3),
        "cancelling an order must restore variant stock back from 1 to 3",
    )?;

    // ------------------------------------------------------------------------
    // 4. Company Module: Landing Page Blocks + Contact Form + Anti-Spam Honeypot + Lead Inbox
    // ------------------------------------------------------------------------
    let (st_lp, _) = authed_json(
        &app,
        Method::POST,
        "/api/v1/entries",
        &cookie,
        &csrf,
        Some(json!({
            "contentTypeId": page_ct_id,
            "locale": "vi",
            "title": "Giai phap Ha tang Doanh nghiep",
            "slug": "giai-phap-doanh-nghiep",
            "excerpt": "Trang dich cong ty ghep tu block.",
            "status": "published",
            "blocks": [
                {
                    "id": "svc1",
                    "kind": "services",
                    "data": {
                        "heading": "Dich vu Cloud Rust",
                        "items": [
                            { "title": "Quan tri VPS", "description": "Van hanh Ferrous Panel 24/7." }
                        ]
                    }
                },
                {
                    "id": "prc1",
                    "kind": "pricing",
                    "data": {
                        "heading": "Bang gia Doanh nghiep",
                        "tiers": [
                            {
                                "name": "Enterprise",
                                "price": "4.900.000 d/thang",
                                "features": ["SLA 99.99%", "Backup tu dong"],
                                "ctaLabel": "Nhan tu van",
                                "ctaUrl": "#contact"
                            }
                        ]
                    }
                },
                {
                    "id": "faq1",
                    "kind": "faq",
                    "data": {
                        "heading": "Cau hoi thuong gap",
                        "items": [
                            { "question": "Co ho tro di chuyen VPS?", "answer": "Co, mien phi 100%." }
                        ]
                    }
                },
                {
                    "id": "cnt1",
                    "kind": "contact_form",
                    "data": {
                        "heading": "Lien he tu van ngay",
                        "description": "Phan hoi trong 30 phut.",
                        "submitLabel": "Gui yeu cau"
                    }
                }
            ]
        })),
    )
    .await?;
    ensure(
        st_lp == StatusCode::CREATED,
        "creating Company landing page must succeed",
    )?;

    let (st_lp_ssr, _, html_lp) = get_text(&app, "/p/page/giai-phap-doanh-nghiep?lang=vi").await?;
    ensure(
        st_lp_ssr == StatusCode::OK
            && html_lp.contains("Dich vu Cloud Rust")
            && html_lp.contains("Bang gia Doanh nghiep")
            && html_lp.contains("Co ho tro di chuyen VPS?")
            && html_lp.contains("data-fc-contact=\"1\""),
        "Company landing page SSR must render services, pricing, FAQ, and contact_form blocks",
    )?;

    // Bot submission with filled honeypot `website` -> returns 201 silently WITHOUT persisting!
    let (st_bot, _, _) = public_json(
        &app,
        Method::POST,
        "/api/v1/public/contact",
        None,
        Some(json!({
            "name": "Spam Bot",
            "email": "bot@spam.invalid",
            "message": "Buy cheap links right now!",
            "website": "https://spam.invalid"
        })),
    )
    .await?;
    ensure(
        st_bot == StatusCode::CREATED,
        "honeypot spam must silently ack 201",
    )?;

    // Real visitor submission -> persists as contact lead
    let (st_human, _, _) = public_json(
        &app,
        Method::POST,
        "/api/v1/public/contact",
        None,
        Some(json!({
            "name": "Le Thu Ha",
            "email": "ha@corp.vn",
            "phone": "0988777666",
            "company": "VietTech JSC",
            "subject": "Trien khai FerrousCMS",
            "message": "Chung toi can tu van goi Enterprise cho 5 website.",
            "sourcePage": "/p/page/giai-phap-doanh-nghiep"
        })),
    )
    .await?;
    ensure(
        st_human == StatusCode::CREATED,
        "human contact lead must return 201",
    )?;

    let (st_leads, leads_val) = authed_json(
        &app,
        Method::GET,
        "/api/v1/company/leads",
        &cookie,
        &csrf,
        None,
    )
    .await?;
    ensure(st_leads == StatusCode::OK, "admin GET leads must succeed")?;
    let leads_arr = leads_val.as_array().context("leads must be array")?;
    ensure(
        leads_arr.len() == 1,
        "only the genuine human lead should be stored (bot honeypot discarded)",
    )?;
    let lead_id = leads_arr
        .first()
        .and_then(|l| l.get("id"))
        .and_then(Value::as_str)
        .context("lead id missing")?
        .to_string();

    let (st_lead_upd, _) = authed_json(
        &app,
        Method::PUT,
        &format!("/api/v1/company/leads/{lead_id}/status"),
        &cookie,
        &csrf,
        Some(json!({ "status": "replied" })),
    )
    .await?;
    ensure(
        st_lead_upd == StatusCode::OK,
        "updating lead status to replied must succeed",
    )?;

    // ------------------------------------------------------------------------
    // 5. Portfolio Module: Projects, Gallery, Metrics, Tag Filter & Case Study SSR
    // ------------------------------------------------------------------------
    let (st_pf, _) = authed_json(
        &app,
        Method::POST,
        "/api/v1/portfolio/projects",
        &cookie,
        &csrf,
        Some(json!({
            "slug": "he-thong-thanh-toan-rust",
            "locale": "vi",
            "title": "He thong Cong Thanh Toan Rust",
            "clientName": "Ngan hang So ABC",
            "projectYear": "2026",
            "roleSummary": "Lead Rust Architecture",
            "summary": "Xu ly 20,000 giao dich/giay voi do tre P99 < 4ms.",
            "liveUrl": "https://abc.example.vn",
            "tags": ["rust", "fintech"],
            "status": "published",
            "isFeatured": true,
            "metrics": [
                { "label": "P99 Latency", "value": "3.8ms" },
                { "label": "Uptime", "value": "99.995%" }
            ],
            "gallery": [
                {
                    "url": "/media/demo-arch.png",
                    "alt": "So do kien truc",
                    "caption": "Kien truc da nut khong diem loi don"
                }
            ],
            "blocks": [
                { "id": "cs1", "kind": "heading", "data": { "level": 2, "text": "Thach thuc ky thuat" } },
                { "id": "cs2", "kind": "paragraph", "data": { "text": "Chuyen doi tu he thong cu sang Rust giam 70% RAM." } }
            ]
        })),
    )
    .await?;
    ensure(
        st_pf == StatusCode::CREATED,
        "creating portfolio project must return 201",
    )?;

    let (st_pf_idx, _, html_pf_idx) = get_text(&app, "/portfolio?lang=vi&tag=fintech").await?;
    ensure(
        st_pf_idx == StatusCode::OK && html_pf_idx.contains("He thong Cong Thanh Toan Rust"),
        "/portfolio?tag=fintech must list matching project",
    )?;

    let (st_pf_det, _, html_pf_det) =
        get_text(&app, "/portfolio/he-thong-thanh-toan-rust?lang=vi").await?;
    ensure(
        st_pf_det == StatusCode::OK
            && html_pf_det.contains("3.8ms")
            && html_pf_det.contains("Kien truc da nut khong diem loi don")
            && html_pf_det.contains("Chuyen doi tu he thong cu sang Rust giam 70% RAM."),
        "/portfolio/{slug} must render metrics, gallery caption, and case study blocks",
    )?;

    // ------------------------------------------------------------------------
    // 6. Sitemap XML must aggregate all active modules (News + Shop + Portfolio)
    // ------------------------------------------------------------------------
    let (st_sm, ct_sm, body_sm) = get_text(&app, "/sitemap.xml").await?;
    ensure(
        st_sm == StatusCode::OK && ct_sm.contains("xml"),
        "/sitemap.xml must return 200 XML",
    )?;
    ensure(
        body_sm.contains("https://cms.example.vn/news")
            && body_sm.contains("https://cms.example.vn/p/post/toi-uu-tokio-axum")
            && body_sm.contains("https://cms.example.vn/shop")
            && body_sm.contains("https://cms.example.vn/shop/ban-phim-co-rust")
            && body_sm.contains("https://cms.example.vn/portfolio")
            && body_sm.contains("https://cms.example.vn/portfolio/he-thong-thanh-toan-rust"),
        "/sitemap.xml must list News posts, Shop products, and Portfolio projects",
    )?;

    Ok(())
}
