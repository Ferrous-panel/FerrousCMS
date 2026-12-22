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

async fn authed_json(
    app: &axum::Router,
    method: Method,
    uri: &str,
    cookie: &str,
    csrf: &str,
    payload: Option<Value>,
) -> Result<axum::response::Response> {
    let mut builder = Request::builder()
        .method(method)
        .uri(uri)
        .header(header::COOKIE, cookie)
        .header("x-csrf-token", csrf)
        .header(header::CONTENT_TYPE, "application/json");
    if payload.is_none() {
        builder = Request::builder()
            .method(Method::GET)
            .uri(uri)
            .header(header::COOKIE, cookie);
    }
    let body = match payload {
        Some(v) => Body::from(v.to_string()),
        None => Body::empty(),
    };
    let resp = app.clone().oneshot(builder.body(body)?).await?;
    Ok(resp)
}

#[tokio::test]
async fn threejs_scene_blocks_and_visual_drag_drop_builder_end_to_end() -> Result<()> {
    let tmp = TempDir::new("vb3d")?;
    let db_path = tmp.0.join("cms.sqlite3");
    let db_url = format!("sqlite://{}?mode=rwc", db_path.display());
    let cfg = Config::for_test(tmp.0.clone(), db_url)?;
    let ctx = AppContext::init(cfg).await?;
    let app = build_app_router(ctx.clone());

    // 1. Static Three.js runtime and Visual Builder CSS are served cleanly from the Rust binary
    let js_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/static/three-scene.js")
                .body(Body::empty())?,
        )
        .await?;
    ensure(
        js_resp.status() == StatusCode::OK,
        "/static/three-scene.js must return 200",
    )?;
    let js_ct = js_resp
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    ensure(
        js_ct.contains("javascript"),
        "/static/three-scene.js must have JavaScript content-type",
    )?;
    let js_body = body_string(js_resp).await?;
    ensure(
        js_body.contains("fc-scene3d-canvas") && js_body.contains("WebGLRenderer"),
        "embedded /static/three-scene.js must contain bundled Three.js scene runtime",
    )?;

    let css_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/static/visual-builder.css")
                .body(Body::empty())?,
        )
        .await?;
    ensure(
        css_resp.status() == StatusCode::OK,
        "/static/visual-builder.css must return 200",
    )?;
    let css_body = body_string(css_resp).await?;
    ensure(
        css_body.contains(".fc-scene3d-wrap") && css_body.contains(".fc-vb-grid"),
        "/static/visual-builder.css must include 3D stage and grid rules",
    )?;

    // 2. Complete initial setup to obtain admin session + CSRF token
    let install_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/v1/setup/install")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({
                        "siteTitle": "Ferrous 3D Studio",
                        "siteTagline": "Pure Rust + Three.js",
                        "publicUrl": "http://127.0.0.1:8080",
                        "defaultLocale": "vi",
                        "profile": "company",
                        "adminUsername": "studioadmin",
                        "adminEmail": "admin@studio.local",
                        "adminDisplayName": "Studio Admin",
                        "adminPassword": "StrongStudioPassword!2026"
                    })
                    .to_string(),
                ))?,
        )
        .await?;
    ensure(
        install_resp.status() == StatusCode::CREATED,
        "setup/install must return 201",
    )?;
    let cookie =
        extract_session_cookie(&install_resp).context("missing session cookie after setup")?;
    let install_json = body_json(install_resp).await?;
    let csrf = install_json
        .get("csrfToken")
        .and_then(Value::as_str)
        .context("missing csrfToken")?
        .to_string();

    // 3. Unauthenticated PUT to visual builder must be rejected (401)
    let unauth = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::PUT)
                .uri("/api/v1/themes/ferrous-foundry/layout/home")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({ "enabled": true, "rows": [] }).to_string(),
                ))?,
        )
        .await?;
    ensure(
        unauth.status() == StatusCode::UNAUTHORIZED,
        "unauthenticated visual layout write must return 401",
    )?;

    // 4. Reject malicious Custom CSS injection attempts
    for bad_css in [
        "</style><script>alert(1)</script>",
        "@import url('https://evil.example/a.css');",
        "body { background: url(https://evil.example/track.png); }",
        "a { behavior: url(xss.htc); }",
    ] {
        let resp = authed_json(
            &app,
            Method::PUT,
            "/api/v1/themes/ferrous-foundry/layout/home",
            &cookie,
            &csrf,
            Some(json!({
                "enabled": true,
                "rows": [],
                "customCss": bad_css
            })),
        )
        .await?;
        ensure(
            resp.status() == StatusCode::BAD_REQUEST,
            &format!("dangerous CSS '{bad_css}' must be rejected with 400"),
        )?;
    }

    // 5. Create a published entry with a Three.js `scene_3d` block & verify SSR output + strict CSP
    let create_entry = authed_json(
        &app,
        Method::POST,
        "/api/v1/entries",
        &cookie,
        &csrf,
        Some(json!({
            "contentTypeId": "ct_page",
            "locale": "vi",
            "slug": "khong-gian-3d",
            "title": "Không gian 3D Three.js",
            "excerpt": "Demo block scene_3d trên SSR",
            "status": "published",
            "blocks": [
                {
                    "id": "blk_3d_1",
                    "kind": "scene_3d",
                    "data": {
                        "preset": "crystal_icosahedron",
                        "primaryColor": "#D94E14",
                        "accentColor": "#F59E0B",
                        "bgColor": "#111318",
                        "height": 440,
                        "speed": 0.75,
                        "wireframe": false,
                        "interactive": true,
                        "kicker": "THREE.JS",
                        "title": "Khối <script>alert(1)</script> Tinh thể 3D",
                        "ctaLabel": "Xem thêm",
                        "ctaUrl": "javascript:alert(1)"
                    }
                }
            ]
        })),
    )
    .await?;
    ensure(
        create_entry.status() == StatusCode::CREATED,
        "creating entry with scene_3d block must succeed with 201",
    )?;

    let entry_page = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/p/page/khong-gian-3d?lang=vi")
                .body(Body::empty())?,
        )
        .await?;
    ensure(
        entry_page.status() == StatusCode::OK,
        "published scene_3d entry must render 200 OK",
    )?;
    let csp = entry_page
        .headers()
        .get(header::CONTENT_SECURITY_POLICY)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    ensure(
        csp.contains("script-src 'self'") && !csp.contains("script-src 'self' 'unsafe-inline'"),
        "entry page with scene_3d must preserve strict CSP",
    )?;
    let entry_html = body_string(entry_page).await?;
    ensure(
        entry_html.contains(r#"data-fc-scene3d="1""#)
            && entry_html.contains(r#"data-preset="crystal_icosahedron""#)
            && entry_html.contains(r#"<canvas class="fc-scene3d-canvas""#)
            && entry_html.contains(r#"<script src="/static/three-scene.js" defer></script>"#)
            && !entry_html.contains("<script>alert(1)</script>")
            && !entry_html.contains("javascript:alert(1)"),
        "scene_3d SSR output must hydrate safely without XSS or javascript: hrefs",
    )?;

    // 6. Save enabled Visual Builder Home, Header & Footer layouts for active theme (`ferrous-foundry`)
    let put_home = authed_json(
        &app,
        Method::PUT,
        "/api/v1/themes/ferrous-foundry/layout/home",
        &cookie,
        &csrf,
        Some(json!({
            "enabled": true,
            "customCss": ".fc-vb-page { gap: 2rem; }",
            "rows": [
                {
                    "id": "r1",
                    "label": "3D Stage",
                    "columns": 2,
                    "gap": "md",
                    "paddingY": "lg",
                    "background": "dark",
                    "radius": "lg",
                    "maxWidth": "container",
                    "items": [
                        {
                            "id": "i1",
                            "kind": "scene_3d",
                            "colSpan": 1,
                            "align": "left",
                            "data": {
                                "preset": "orbital_rings",
                                "primaryColor": "#D94E14",
                                "accentColor": "#F59E0B",
                                "bgColor": "#111318",
                                "height": 400,
                                "speed": 0.6,
                                "title": "Studio Orbit Hero"
                            }
                        },
                        {
                            "id": "i2",
                            "kind": "recent_entries",
                            "colSpan": 1,
                            "align": "left",
                            "data": { "heading": "Tin mới từ DB", "limit": 4 }
                        }
                    ]
                }
            ]
        })),
    )
    .await?;
    ensure(
        put_home.status() == StatusCode::OK,
        "PUT home visual layout must return 200",
    )?;

    let put_header = authed_json(
        &app,
        Method::PUT,
        "/api/v1/themes/ferrous-foundry/layout/header",
        &cookie,
        &csrf,
        Some(json!({
            "enabled": true,
            "rows": [],
            "header": {
                "sticky": true,
                "showTagline": true,
                "showLangSwitch": true,
                "showThemeToggle": true,
                "ctaLabel": "Liên hệ",
                "ctaUrl": "/p/page/khong-gian-3d",
                "leftWidgets": ["brand"],
                "centerWidgets": ["nav"],
                "rightWidgets": ["cta", "lang", "theme_toggle"]
            }
        })),
    )
    .await?;
    ensure(
        put_header.status() == StatusCode::OK,
        "PUT header layout must return 200",
    )?;

    let put_footer = authed_json(
        &app,
        Method::PUT,
        "/api/v1/themes/ferrous-foundry/layout/footer",
        &cookie,
        &csrf,
        Some(json!({
            "enabled": true,
            "rows": [],
            "footer": {
                "layoutStyle": "columns",
                "copyright": "© 2026 Ferrous 3D Studio",
                "showApiLinks": true,
                "columns": [
                    {
                        "id": "fc1",
                        "title": "Sản phẩm",
                        "text": "CMS Rust + Three.js",
                        "links": [{ "label": "Không gian 3D", "url": "/p/page/khong-gian-3d" }]
                    }
                ]
            }
        })),
    )
    .await?;
    ensure(
        put_footer.status() == StatusCode::OK,
        "PUT footer layout must return 200",
    )?;

    // Verify public homepage renders Visual Builder Home + Header + Footer + Custom CSS + 3D Scene
    let home_resp = app
        .clone()
        .oneshot(Request::builder().uri("/").body(Body::empty())?)
        .await?;
    ensure(
        home_resp.status() == StatusCode::OK,
        "GET / with visual layout must return 200",
    )?;
    let home_html = body_string(home_resp).await?;
    ensure(
        home_html.contains("fc-vb-page")
            && home_html.contains("fc-vb-header-sticky")
            && home_html.contains("fc-vb-footer")
            && home_html.contains("<nav ")
            && home_html.contains("Studio Orbit Hero")
            && home_html.contains(r#"data-preset="orbital_rings""#)
            && home_html.contains(".fc-vb-page { gap: 2rem; }")
            && home_html.contains("© 2026 Ferrous 3D Studio"),
        "public homepage must render custom visual header, 3D home layout, footer, and custom CSS",
    )?;

    // 7. Export JSON -> Reset Home -> verify classic fallback -> Import JSON -> verify restored
    let export_resp = authed_json(
        &app,
        Method::GET,
        "/api/v1/themes/ferrous-foundry/layout-export",
        &cookie,
        &csrf,
        None,
    )
    .await?;
    ensure(
        export_resp.status() == StatusCode::OK,
        "layout-export must return 200",
    )?;
    let exported = body_json(export_resp).await?;

    let reset_resp = authed_json(
        &app,
        Method::DELETE,
        "/api/v1/themes/ferrous-foundry/layout/home",
        &cookie,
        &csrf,
        Some(json!({})),
    )
    .await?;
    ensure(
        reset_resp.status() == StatusCode::OK,
        "DELETE home layout must return 200",
    )?;

    let classic_html = body_string(
        app.clone()
            .oneshot(Request::builder().uri("/").body(Body::empty())?)
            .await?,
    )
    .await?;
    ensure(
        !classic_html.contains("Studio Orbit Hero") && classic_html.contains("ff-hero"),
        "resetting home visual layout must fall back cleanly to classic theme template",
    )?;

    let import_resp = authed_json(
        &app,
        Method::POST,
        "/api/v1/themes/ferrous-foundry/layout-import",
        &cookie,
        &csrf,
        Some(exported),
    )
    .await?;
    ensure(
        import_resp.status() == StatusCode::OK,
        "layout-import must return 200",
    )?;
    let restored_html = body_string(
        app.clone()
            .oneshot(Request::builder().uri("/").body(Body::empty())?)
            .await?,
    )
    .await?;
    ensure(
        restored_html.contains("Studio Orbit Hero"),
        "importing layout bundle must restore published visual layout",
    )?;

    // 8. Reusable Patterns CRUD
    let create_pat = authed_json(
        &app,
        Method::POST,
        "/api/v1/patterns",
        &cookie,
        &csrf,
        Some(json!({
            "name": "3D Hero Row",
            "category": "3d",
            "description": "Reusable 3D showcase row",
            "row": {
                "id": "pat_1",
                "label": "3D Hero",
                "columns": 1,
                "items": [{ "id": "b1", "kind": "scene_3d", "colSpan": 1, "align": "left", "data": { "preset": "metallic_torus" } }]
            }
        })),
    )
    .await?;
    ensure(
        create_pat.status() == StatusCode::CREATED,
        "POST /api/v1/patterns must return 201",
    )?;
    let pat_json = body_json(create_pat).await?;
    let pat_id = pat_json
        .get("id")
        .and_then(Value::as_str)
        .context("missing pattern id")?
        .to_string();

    let list_pat = authed_json(&app, Method::GET, "/api/v1/patterns", &cookie, &csrf, None).await?;
    let list_json = body_json(list_pat).await?;
    ensure(
        list_json
            .get("items")
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .any(|p| p.get("id").and_then(Value::as_str) == Some(pat_id.as_str()))
            })
            .unwrap_or(false),
        "created pattern must appear in GET /api/v1/patterns",
    )?;

    let del_pat = authed_json(
        &app,
        Method::DELETE,
        &format!("/api/v1/patterns/{pat_id}"),
        &cookie,
        &csrf,
        Some(json!({})),
    )
    .await?;
    ensure(
        del_pat.status() == StatusCode::OK,
        "DELETE /api/v1/patterns/{id} must return 200",
    )?;

    Ok(())
}
