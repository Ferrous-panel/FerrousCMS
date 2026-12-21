use anyhow::{bail, Context, Result};
use axum::body::Body;
use axum::extract::State as AxumState;
use axum::http::{header, Method, Request, StatusCode};
use axum::routing::get;
use axum::Router;
use ferrous_cms_core::config::Config;
use ferrous_cms_core::ferrous_cms_extension_spec::crypto::{
    generate_ed25519_keypair, sha256_hex, sign_package_files,
};
use ferrous_cms_core::ferrous_cms_extension_spec::registry::{
    sign_registry_index, RegistryExtensionEntry, RegistryIndex, RegistryReleaseEntry,
};
use ferrous_cms_core::ferrous_cms_extension_spec::ExtensionKind;
use ferrous_cms_core::AppContext;
use ferrous_cms_web::build_app_router;
use http_body_util::BodyExt as _;
use rand::rngs::OsRng;
use rand::RngCore;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::io::{Cursor, Write as _};
use std::path::PathBuf;
use std::sync::Arc;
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

async fn authed_json(
    app: &Router,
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
    let val = body_json(resp)
        .await
        .with_context(|| format!("{uri} returned HTTP {status}"))?;
    Ok((status, val))
}

async fn get_text(app: &Router, uri: &str) -> Result<(StatusCode, String)> {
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

fn build_zip_from_map(files: &BTreeMap<String, Vec<u8>>) -> Result<Vec<u8>> {
    let mut cursor = Cursor::new(Vec::new());
    {
        let mut zw = zip::ZipWriter::new(&mut cursor);
        let opts = SimpleFileOptions::default();
        for (name, bytes) in files {
            zw.start_file(name, opts)?;
            zw.write_all(bytes)?;
        }
        zw.finish()?;
    }
    Ok(cursor.into_inner())
}

fn build_signed_zip(
    kind: ExtensionKind,
    id: &str,
    version: &str,
    mut files: BTreeMap<String, Vec<u8>>,
    secret_key: Option<&str>,
) -> Result<Vec<u8>> {
    if let Some(sk) = secret_key {
        let (checksums, sig) = sign_package_files(kind, id, version, &files, sk)?;
        let sig_json = serde_json::to_vec_pretty(&sig)?;
        files.insert("CHECKSUMS.sha256".to_string(), checksums.into_bytes());
        files.insert("SIGNATURE.json".to_string(), sig_json);
    }
    build_zip_from_map(&files)
}

fn build_multipart_inspect(boundary: &str, kind: &str, filename: &str, bytes: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
    out.extend_from_slice(b"Content-Disposition: form-data; name=\"kind\"\r\n\r\n");
    out.extend_from_slice(kind.as_bytes());
    out.extend_from_slice(format!("\r\n--{boundary}\r\n").as_bytes());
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

/// Minimal valid 1x1 PNG bytes for preview image verification.
fn tiny_png() -> Vec<u8> {
    vec![
        0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44,
        0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x02, 0x00, 0x00, 0x00, 0x90,
        0x77, 0x53, 0xDE, 0x00, 0x00, 0x00, 0x0C, 0x49, 0x44, 0x41, 0x54, 0x08, 0xD7, 0x63, 0xF8,
        0xCF, 0xC0, 0x00, 0x00, 0x03, 0x01, 0x01, 0x00, 0x18, 0xDD, 0x8D, 0xB0, 0x00, 0x00, 0x00,
        0x00, 0x49, 0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
    ]
}

/// Builds a tiny valid WASM binary implementing ABI v1 (`fcms_alloc` + `fcms_invoke`)
/// that returns a static JSON `PluginInvokeResponse` with `{"ok":true,"payload":{"tag":"<tag>"}}`.
fn make_responder_wasm(tag: &str) -> Result<Vec<u8>> {
    let payload = json!({
        "ok": true,
        "statusCode": 200,
        "contentType": "application/json",
        "payload": { "tag": tag }
    })
    .to_string();
    let payload_len = payload.len();
    let escaped = payload.replace('\\', "\\\\").replace('"', "\\\"");
    let ptr: u64 = 2048;
    let packed: u64 = (ptr << 32) | (payload_len as u64);
    let wat_src = format!(
        r#"
        (module
          (memory (export "memory") 1)
          (data (i32.const 2048) "{escaped}")
          (func (export "fcms_alloc") (param i32) (result i32)
            i32.const 4096)
          (func (export "fcms_invoke") (param i32 i32) (result i64)
            i64.const {packed})
        )
        "#
    );
    Ok(wat::parse_str(&wat_src)?)
}

fn make_crashing_wasm() -> Result<Vec<u8>> {
    Ok(wat::parse_str(
        r#"
        (module
          (memory (export "memory") 1)
          (func (export "fcms_alloc") (param i32) (result i32)
            i32.const 1024)
          (func (export "fcms_invoke") (param i32 i32) (result i64)
            unreachable)
        )
        "#,
    )?)
}

fn make_theme_package(version: &str, headline: &str, secret_key: Option<&str>) -> Result<Vec<u8>> {
    let theme_toml = format!(
        r##"
spec_version = 1
id = "community.arctic-press"
slug = "arctic-press"
name = "Arctic Press"
version = "{version}"
category = "news"
parent = "ferrous-press"
author = "Community Labs"
license = "MIT"
cms_compatibility = ">=0.1.0, <1.0.0"
description_vi = "Giao diện báo chí tối giản v{version}"
description_en = "Minimal editorial theme v{version}"

[[customizer]]
key = "accent_color"
label_vi = "Màu nhấn"
label_en = "Accent color"
field_type = "color"
default = "#0ea5e9"
css_var = "--brand-accent"
section = "colors"
"##
    );
    let mut files = BTreeMap::new();
    files.insert("theme.toml".to_string(), theme_toml.into_bytes());
    files.insert(
        "README.md".to_string(),
        format!("# Arctic Press v{version}\n\n{headline}\n").into_bytes(),
    );
    files.insert("LICENSE".to_string(), b"MIT License".to_vec());
    files.insert("preview/cover.png".to_string(), tiny_png());
    files.insert(
        "locales/vi.json".to_string(),
        r#"{"read_more":"Đọc tiếp"}"#.as_bytes().to_vec(),
    );
    files.insert(
        "templates/home.html".to_string(),
        format!(
            "{{% extends \"base.html\" %}}{{% block content %}}<h1>{headline}</h1>{{% endblock %}}"
        )
        .into_bytes(),
    );
    build_signed_zip(
        ExtensionKind::Theme,
        "community.arctic-press",
        version,
        files,
        secret_key,
    )
}

fn make_plugin_package(
    id: &str,
    slug: &str,
    version: &str,
    routes: &[&str],
    wasm_bytes: Vec<u8>,
    secret_key: Option<&str>,
) -> Result<Vec<u8>> {
    let routes_toml = routes
        .iter()
        .map(|r| format!("\"{r}\""))
        .collect::<Vec<_>>()
        .join(", ");
    let plugin_toml = format!(
        r#"
id = "{id}"
slug = "{slug}"
name = "External Plugin {slug}"
version = "{version}"
api_version = 1
author = "Community Labs"
license = "MIT"
description = "External plugin {slug} v{version}"
wasm_file = "plugin.wasm"

[compatibility]
spec = 1
cms = ">=0.1.0, <1.0.0"
abi = "^1.0"

[limits]
max_memory_mb = 4
max_execution_ms = 200
max_fuel = 500000

[permissions]
kv_storage = true
routes = [{routes_toml}]

[[settings_schema]]
key = "greeting"
label_vi = "Lời chào"
label_en = "Greeting"
kind = "text"
default_value = "Hello"
"#
    );
    let mut files = BTreeMap::new();
    files.insert("plugin.toml".to_string(), plugin_toml.into_bytes());
    files.insert("plugin.wasm".to_string(), wasm_bytes);
    files.insert(
        "README.md".to_string(),
        format!("# {slug} v{version}\nExternal WASM plugin.\n").into_bytes(),
    );
    files.insert("LICENSE".to_string(), b"MIT License".to_vec());
    files.insert("preview/banner.png".to_string(), tiny_png());
    files.insert(
        "locales/en.json".to_string(),
        b"{\"title\":\"External Plugin\"}".to_vec(),
    );
    build_signed_zip(ExtensionKind::Plugin, id, version, files, secret_key)
}

async fn setup_cms_and_login(app: &Router) -> Result<(String, String)> {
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
                        "siteTitle": "Ferrous Extension Test",
                        "siteTagline": "Spec v1 Ecosystem",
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
        "setup must succeed with 201",
    )?;
    let cookie = extract_cookie(&setup_resp, "fcms_session=").context("missing session cookie")?;
    let body = body_json(setup_resp).await?;
    let csrf = body
        .get("csrfToken")
        .and_then(Value::as_str)
        .context("missing csrfToken")?
        .to_string();
    Ok((cookie, csrf))
}

#[derive(Clone)]
struct MockRegistryState {
    index_json: Vec<u8>,
    zips: BTreeMap<String, Vec<u8>>,
}

async fn serve_mock_index(AxumState(state): AxumState<Arc<MockRegistryState>>) -> Vec<u8> {
    state.index_json.clone()
}

async fn serve_mock_zip(
    AxumState(state): AxumState<Arc<MockRegistryState>>,
    axum::extract::Path(name): axum::extract::Path<String>,
) -> std::result::Result<Vec<u8>, StatusCode> {
    state.zips.get(&name).cloned().ok_or(StatusCode::NOT_FOUND)
}

#[tokio::test]
async fn phase_e2_ssrf_guard_blocks_loopback_and_private_urls_by_default() -> Result<()> {
    let tmp = TempDir::new("phase-e2-ssrf")?;
    let db_url = format!("sqlite://{}?mode=rwc", tmp.0.join("cms.sqlite3").display());
    let cfg = Config::for_test(tmp.0.clone(), db_url)?;
    // Explicitly verify default is FALSE!
    ensure(
        !cfg.allow_loopback_extension_urls_for_test,
        "allow_loopback_extension_urls_for_test must default to false",
    )?;
    let ctx = AppContext::init(cfg).await?;
    let app = build_app_router(ctx);
    let (cookie, csrf) = setup_cms_and_login(&app).await?;

    for bad_url in [
        "http://127.0.0.1:9999/pkg.zip",
        "https://127.0.0.1/pkg.zip",
        "https://localhost/index.json",
        "https://169.254.169.254/latest/meta-data/",
        "https://10.0.0.1/pkg.zip",
    ] {
        let (st_reg, _) = authed_json(
            &app,
            Method::POST,
            "/api/v1/extensions/registries",
            &cookie,
            &csrf,
            Some(json!({ "name": "Evil Reg", "url": bad_url })),
        )
        .await?;
        ensure(
            st_reg == StatusCode::FORBIDDEN,
            &format!("SSRF guard must block registry url {bad_url} with 403, got {st_reg}"),
        )?;

        let (st_insp, _) = authed_json(
            &app,
            Method::POST,
            "/api/v1/extensions/inspect-source",
            &cookie,
            &csrf,
            Some(json!({ "kind": "plugin", "sourceType": "url", "url": bad_url })),
        )
        .await?;
        ensure(
            st_insp == StatusCode::FORBIDDEN,
            &format!("SSRF guard must block inspect url {bad_url} with 403, got {st_insp}"),
        )?;
    }

    Ok(())
}

#[tokio::test]
async fn phase_e2_signed_registry_lifecycle_rollback_unsigned_policy_and_circuit_breaker(
) -> Result<()> {
    // 1. Generate publisher & registry Ed25519 keypairs and build signed Spec v1 packages
    let pub_kp = generate_ed25519_keypair();
    let reg_kp = generate_ed25519_keypair();

    let theme_v1 = make_theme_package("1.0.0", "Arctic Headline V1", Some(&pub_kp.secret_key_b64))?;
    let theme_v2 = make_theme_package("1.1.0", "Arctic Headline V2", Some(&pub_kp.secret_key_b64))?;
    let plugin_v1 = make_plugin_package(
        "community.hello-ext",
        "hello-ext",
        "1.0.0",
        &["/ext/hello-ext/ping"],
        make_responder_wasm("hello-v1")?,
        Some(&pub_kp.secret_key_b64),
    )?;
    let plugin_v2 = make_plugin_package(
        "community.hello-ext",
        "hello-ext",
        "1.1.0",
        &["/ext/hello-ext/ping", "/ext/hello-ext/v2"],
        make_responder_wasm("hello-v2")?,
        Some(&pub_kp.secret_key_b64),
    )?;

    // Start local mock registry HTTP server on ephemeral loopback port
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let addr = listener.local_addr()?;
    let base_url = format!("http://{addr}");

    let mut reg_index = RegistryIndex {
        spec_version: 1,
        registry_name: "Community Test Registry".to_string(),
        description: "Signed local integration test registry".to_string(),
        homepage: base_url.clone(),
        generated_at: "2026-12-15T12:00:00Z".to_string(),
        extensions: vec![
            RegistryExtensionEntry {
                id: "community.arctic-press".to_string(),
                slug: "arctic-press".to_string(),
                kind: ExtensionKind::Theme,
                name: "Arctic Press".to_string(),
                summary: "Minimal editorial theme".to_string(),
                author: "Community Labs".to_string(),
                license: "MIT".to_string(),
                homepage: base_url.clone(),
                preview_image: String::new(),
                releases: vec![
                    RegistryReleaseEntry {
                        version: "1.1.0".to_string(),
                        cms_compatibility: ">=0.1.0, <1.0.0".to_string(),
                        abi_compatibility: String::new(),
                        download_url: format!("{base_url}/zips/arctic-1.1.0.zip"),
                        sha256: sha256_hex(&theme_v2),
                        signed: true,
                        key_id: pub_kp.key_id.clone(),
                        published_at: "2026-12-15T12:00:00Z".to_string(),
                    },
                    RegistryReleaseEntry {
                        version: "1.0.0".to_string(),
                        cms_compatibility: ">=0.1.0, <1.0.0".to_string(),
                        abi_compatibility: String::new(),
                        download_url: format!("{base_url}/zips/arctic-1.0.0.zip"),
                        sha256: sha256_hex(&theme_v1),
                        signed: true,
                        key_id: pub_kp.key_id.clone(),
                        published_at: "2026-12-14T12:00:00Z".to_string(),
                    },
                ],
            },
            RegistryExtensionEntry {
                id: "community.hello-ext".to_string(),
                slug: "hello-ext".to_string(),
                kind: ExtensionKind::Plugin,
                name: "External Plugin hello-ext".to_string(),
                summary: "Signed external plugin".to_string(),
                author: "Community Labs".to_string(),
                license: "MIT".to_string(),
                homepage: base_url.clone(),
                preview_image: String::new(),
                releases: vec![
                    RegistryReleaseEntry {
                        version: "1.1.0".to_string(),
                        cms_compatibility: ">=0.1.0, <1.0.0".to_string(),
                        abi_compatibility: "^1.0".to_string(),
                        download_url: format!("{base_url}/zips/hello-1.1.0.zip"),
                        sha256: sha256_hex(&plugin_v2),
                        signed: true,
                        key_id: pub_kp.key_id.clone(),
                        published_at: "2026-12-15T12:00:00Z".to_string(),
                    },
                    RegistryReleaseEntry {
                        version: "1.0.0".to_string(),
                        cms_compatibility: ">=0.1.0, <1.0.0".to_string(),
                        abi_compatibility: "^1.0".to_string(),
                        download_url: format!("{base_url}/zips/hello-1.0.0.zip"),
                        sha256: sha256_hex(&plugin_v1),
                        signed: true,
                        key_id: pub_kp.key_id.clone(),
                        published_at: "2026-12-14T12:00:00Z".to_string(),
                    },
                ],
            },
        ],
        signature: None,
    };
    reg_index.signature = Some(sign_registry_index(&reg_index, &reg_kp.secret_key_b64)?);

    let mut zips = BTreeMap::new();
    zips.insert("arctic-1.0.0.zip".to_string(), theme_v1);
    zips.insert("arctic-1.1.0.zip".to_string(), theme_v2);
    zips.insert("hello-1.0.0.zip".to_string(), plugin_v1);
    zips.insert("hello-1.1.0.zip".to_string(), plugin_v2);
    let mock_state = Arc::new(MockRegistryState {
        index_json: serde_json::to_vec(&reg_index)?,
        zips,
    });
    let mock_router = Router::new()
        .route("/index.json", get(serve_mock_index))
        .route("/zips/{name}", get(serve_mock_zip))
        .with_state(mock_state);
    let server_handle = tokio::spawn(async move {
        let _ = axum::serve(listener, mock_router).await;
    });

    // 2. Boot FerrousCMS test instance (loopback flag explicitly enabled ONLY in test code)
    let tmp = TempDir::new("phase-e2-full")?;
    let db_url = format!("sqlite://{}?mode=rwc", tmp.0.join("cms.sqlite3").display());
    let mut cfg = Config::for_test(tmp.0.clone(), db_url)?;
    cfg.allow_loopback_extension_urls_for_test = true;
    let ctx = AppContext::init(cfg).await?;
    let app = build_app_router(ctx);
    let (cookie, csrf) = setup_cms_and_login(&app).await?;

    // 3. Verify JSON Schemas endpoints
    let (st_sch, sch_list) = get_text(&app, "/api/v1/schemas").await?;
    ensure(
        st_sch == StatusCode::OK,
        "GET /api/v1/schemas must return 200",
    )?;
    ensure(
        sch_list.contains("plugin-manifest.v1.schema.json")
            && sch_list.contains("theme-manifest.v1.schema.json"),
        "schemas index must list plugin & theme v1 schemas",
    )?;
    let (st_pm, pm_raw) = get_text(&app, "/api/v1/schemas/plugin-manifest.v1.schema.json").await?;
    ensure(
        st_pm == StatusCode::OK,
        "plugin-manifest schema must return 200",
    )?;
    let pm_json: Value = serde_json::from_str(&pm_raw)?;
    ensure(
        pm_json.get("$schema").and_then(Value::as_str)
            == Some("https://json-schema.org/draft/2020-12/schema"),
        "schema must be Draft 2020-12",
    )?;

    // 4. Add publisher Ed25519 key to Trusted Keys
    let (st_tk, tk_val) = authed_json(
        &app,
        Method::POST,
        "/api/v1/extensions/trusted-keys",
        &cookie,
        &csrf,
        Some(json!({
            "label": "Community Labs Official",
            "publicKey": pub_kp.public_key_b64
        })),
    )
    .await?;
    ensure(
        st_tk == StatusCode::CREATED,
        "adding trusted key must return 201",
    )?;
    ensure(
        tk_val.get("keyId").and_then(Value::as_str) == Some(pub_kp.key_id.as_str()),
        "returned keyId must match publisher keypair",
    )?;

    // 5. Register & sync Ed25519-signed External Registry
    let (st_reg, reg_val) = authed_json(
        &app,
        Method::POST,
        "/api/v1/extensions/registries",
        &cookie,
        &csrf,
        Some(json!({
            "name": "Community Test Registry",
            "url": format!("{base_url}/index.json"),
            "publicKey": reg_kp.public_key_b64
        })),
    )
    .await?;
    ensure(
        st_reg == StatusCode::CREATED,
        "creating registry must return 201",
    )?;
    let reg_id = reg_val
        .get("id")
        .and_then(Value::as_str)
        .context("missing registry id")?
        .to_string();

    let (st_sync, synced_val) = authed_json(
        &app,
        Method::POST,
        &format!("/api/v1/extensions/registries/{reg_id}/sync"),
        &cookie,
        &csrf,
        Some(json!({})),
    )
    .await?;
    ensure(
        st_sync == StatusCode::OK,
        "syncing signed registry must succeed",
    )?;
    let ext_count = synced_val
        .get("cachedIndex")
        .and_then(|c| c.get("extensions"))
        .and_then(Value::as_array)
        .map(Vec::len)
        .unwrap_or(0);
    ensure(ext_count == 2, "synced registry must cache 2 extensions")?;

    // 6. Theme Lifecycle: Inspect v1.0.0 -> Verify Preview -> Commit -> Customize -> Upgrade v1.1.0 -> Rollback v1.0.0 -> Safe Uninstall
    let (st_ti1, ti1) = authed_json(
        &app,
        Method::POST,
        "/api/v1/extensions/inspect-source",
        &cookie,
        &csrf,
        Some(json!({
            "kind": "theme",
            "sourceType": "registry",
            "registryId": reg_id,
            "extensionId": "community.arctic-press",
            "version": "1.0.0"
        })),
    )
    .await?;
    ensure(
        st_ti1 == StatusCode::OK,
        "theme v1.0.0 inspect must return 200",
    )?;
    ensure(
        ti1.get("signature")
            .and_then(|s| s.get("status"))
            .and_then(Value::as_str)
            == Some("verified_trusted"),
        "theme v1.0.0 signature must be verified_trusted",
    )?;
    ensure(
        ti1.get("requiresUnsignedAck").and_then(Value::as_bool) == Some(false),
        "trusted signed theme must not require unsigned ack",
    )?;
    let theme_stage1 = ti1
        .get("stageId")
        .and_then(Value::as_str)
        .context("missing theme stageId")?
        .to_string();
    let preview_url = ti1
        .get("previewUrls")
        .and_then(Value::as_array)
        .and_then(|a| a.first())
        .and_then(Value::as_str)
        .context("missing theme preview url")?
        .to_string();
    let prev_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::GET)
                .uri(&preview_url)
                .header(header::HOST, "localhost")
                .header(header::COOKIE, &cookie)
                .body(Body::empty())?,
        )
        .await?;
    ensure(
        prev_resp.status() == StatusCode::OK
            && prev_resp
                .headers()
                .get(header::CONTENT_TYPE)
                .and_then(|v| v.to_str().ok())
                == Some("image/png"),
        "staged preview asset must serve image/png",
    )?;

    let (st_tc1, tc1) = authed_json(
        &app,
        Method::POST,
        &format!("/api/v1/extensions/commit/{theme_stage1}"),
        &cookie,
        &csrf,
        Some(json!({})),
    )
    .await?;
    ensure(
        st_tc1 == StatusCode::CREATED,
        "theme v1.0.0 commit must return 201",
    )?;
    ensure(
        tc1.get("version").and_then(Value::as_str) == Some("1.0.0"),
        "committed theme version must be 1.0.0",
    )?;

    // Activate theme & save customizer value
    let (st_act, _) = authed_json(
        &app,
        Method::POST,
        "/api/v1/themes/arctic-press/activate",
        &cookie,
        &csrf,
        Some(json!({})),
    )
    .await?;
    ensure(
        st_act == StatusCode::OK,
        "activate arctic-press must succeed",
    )?;
    let (st_cust, _) = authed_json(
        &app,
        Method::PUT,
        "/api/v1/themes/arctic-press/customize",
        &cookie,
        &csrf,
        Some(json!({ "values": { "accent_color": "#123456" } })),
    )
    .await?;
    ensure(
        st_cust == StatusCode::OK,
        "saving theme customizer must succeed",
    )?;
    let (st_home1, home1) = get_text(&app, "/").await?;
    ensure(
        st_home1 == StatusCode::OK && home1.contains("Arctic Headline V1"),
        "SSR homepage must render Arctic Press v1.0.0 template",
    )?;

    // Upgrade Theme 1.0.0 -> 1.1.0
    let (st_ti2, ti2) = authed_json(
        &app,
        Method::POST,
        "/api/v1/extensions/inspect-source",
        &cookie,
        &csrf,
        Some(json!({
            "kind": "theme",
            "sourceType": "registry",
            "registryId": reg_id,
            "extensionId": "community.arctic-press",
            "version": "1.1.0"
        })),
    )
    .await?;
    ensure(
        st_ti2 == StatusCode::OK
            && ti2.get("existingVersion").and_then(Value::as_str) == Some("1.0.0"),
        "theme v1.1.0 inspect must detect existingVersion=1.0.0",
    )?;
    let theme_stage2 = ti2
        .get("stageId")
        .and_then(Value::as_str)
        .context("missing theme stage2")?
        .to_string();
    let (st_tc2, _) = authed_json(
        &app,
        Method::POST,
        &format!("/api/v1/extensions/commit/{theme_stage2}"),
        &cookie,
        &csrf,
        Some(json!({})),
    )
    .await?;
    ensure(
        st_tc2 == StatusCode::CREATED,
        "theme v1.1.0 upgrade must return 201",
    )?;
    let (st_home2, home2) = get_text(&app, "/").await?;
    ensure(
        st_home2 == StatusCode::OK && home2.contains("Arctic Headline V2"),
        "SSR homepage must render upgraded Arctic Press v1.1.0 template",
    )?;

    // 1-Click Rollback Theme 1.1.0 -> 1.0.0
    let (st_trb, trb) = authed_json(
        &app,
        Method::POST,
        "/api/v1/extensions/theme/arctic-press/rollback",
        &cookie,
        &csrf,
        Some(json!({ "version": "1.0.0" })),
    )
    .await?;
    ensure(
        st_trb == StatusCode::OK
            && trb.get("version").and_then(Value::as_str) == Some("1.0.0")
            && trb.get("previousVersion").and_then(Value::as_str) == Some("1.1.0"),
        "theme rollback must restore v1.0.0 from v1.1.0",
    )?;
    let (st_home_rb, home_rb) = get_text(&app, "/").await?;
    ensure(
        st_home_rb == StatusCode::OK && home_rb.contains("Arctic Headline V1"),
        "SSR homepage must render rolled-back Arctic Press v1.0.0 template",
    )?;

    // Safe Non-Destructive Theme Uninstall (?purgeData=false preserves customizer values)
    let (st_sw, _) = authed_json(
        &app,
        Method::POST,
        "/api/v1/themes/ferrous-press/activate",
        &cookie,
        &csrf,
        Some(json!({})),
    )
    .await?;
    ensure(
        st_sw == StatusCode::OK,
        "switch back to ferrous-press must succeed",
    )?;
    let (st_tdel, _) = authed_json(
        &app,
        Method::DELETE,
        "/api/v1/themes/arctic-press?purgeData=false",
        &cookie,
        &csrf,
        None,
    )
    .await?;
    ensure(
        st_tdel == StatusCode::OK,
        "non-destructive theme uninstall must succeed",
    )?;
    // Reinstall v1.0.0 and verify customizer value `#123456` survived!
    let (_, ti_re) = authed_json(
        &app,
        Method::POST,
        "/api/v1/extensions/inspect-source",
        &cookie,
        &csrf,
        Some(json!({
            "kind": "theme",
            "sourceType": "registry",
            "registryId": reg_id,
            "extensionId": "community.arctic-press",
            "version": "1.0.0"
        })),
    )
    .await?;
    let stage_re = ti_re
        .get("stageId")
        .and_then(Value::as_str)
        .context("missing stage_re")?;
    let (st_cre, _) = authed_json(
        &app,
        Method::POST,
        &format!("/api/v1/extensions/commit/{stage_re}"),
        &cookie,
        &csrf,
        Some(json!({})),
    )
    .await?;
    ensure(
        st_cre == StatusCode::CREATED,
        "theme reinstall must succeed",
    )?;
    let (_, cust_after) = authed_json(
        &app,
        Method::GET,
        "/api/v1/themes/arctic-press/customize",
        &cookie,
        &csrf,
        None,
    )
    .await?;
    ensure(
        cust_after
            .get("values")
            .and_then(|v| v.get("accent_color"))
            .and_then(Value::as_str)
            == Some("#123456"),
        "theme customizer values must be preserved when purgeData=false",
    )?;
    // Full purgeData=true uninstall
    let (st_tpurge, _) = authed_json(
        &app,
        Method::DELETE,
        "/api/v1/themes/arctic-press?purgeData=true",
        &cookie,
        &csrf,
        None,
    )
    .await?;
    ensure(
        st_tpurge == StatusCode::OK,
        "purgeData=true theme uninstall must succeed",
    )?;

    // 7. Plugin Lifecycle: Signed Registry Install -> Upgrade with Permission Diff -> Rollback -> Safe Uninstall
    let (st_pi1, pi1) = authed_json(
        &app,
        Method::POST,
        "/api/v1/extensions/inspect-source",
        &cookie,
        &csrf,
        Some(json!({
            "kind": "plugin",
            "sourceType": "registry",
            "registryId": reg_id,
            "extensionId": "community.hello-ext",
            "version": "1.0.0"
        })),
    )
    .await?;
    ensure(
        st_pi1 == StatusCode::OK
            && pi1
                .get("signature")
                .and_then(|s| s.get("status"))
                .and_then(Value::as_str)
                == Some("verified_trusted"),
        "signed plugin v1.0.0 inspect must verify as verified_trusted",
    )?;
    let p_stage1 = pi1
        .get("stageId")
        .and_then(Value::as_str)
        .context("missing p_stage1")?;
    let (st_pc1, _) = authed_json(
        &app,
        Method::POST,
        &format!("/api/v1/extensions/commit/{p_stage1}"),
        &cookie,
        &csrf,
        Some(json!({
            "activateImmediately": true,
            "approvedPermissions": pi1.get("requestedPermissions").cloned().unwrap_or(json!({}))
        })),
    )
    .await?;
    ensure(
        st_pc1 == StatusCode::CREATED,
        "plugin v1.0.0 commit must return 201",
    )?;
    let (st_ping1, ping1) = get_text(&app, "/ext/hello-ext/ping").await?;
    ensure(
        st_ping1 == StatusCode::OK && ping1.contains("\"hello-v1\""),
        &format!("active plugin v1.0.0 must respond with hello-v1, got: {ping1}"),
    )?;

    // Save plugin setting before upgrade/rollback/uninstall
    let (st_pset, _) = authed_json(
        &app,
        Method::PUT,
        "/api/v1/plugins/hello-ext/settings",
        &cookie,
        &csrf,
        Some(json!({ "settings": { "greeting": "Xin chao" } })),
    )
    .await?;
    ensure(
        st_pset == StatusCode::OK,
        "saving plugin settings must succeed",
    )?;

    // Inspect v1.1.0 -> verify permissionDiff detects new route `/ext/hello-ext/v2`
    let (st_pi2, pi2) = authed_json(
        &app,
        Method::POST,
        "/api/v1/extensions/inspect-source",
        &cookie,
        &csrf,
        Some(json!({
            "kind": "plugin",
            "sourceType": "registry",
            "registryId": reg_id,
            "extensionId": "community.hello-ext",
            "version": "1.1.0"
        })),
    )
    .await?;
    ensure(
        st_pi2 == StatusCode::OK,
        "plugin v1.1.0 inspect must return 200",
    )?;
    let has_route_diff = pi2
        .get("permissionDiff")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .any(|x| x.as_str() == Some("+ route:/ext/hello-ext/v2"))
        })
        .unwrap_or(false);
    ensure(
        has_route_diff,
        "plugin v1.1.0 upgrade inspect must flag '+ route:/ext/hello-ext/v2' in permissionDiff",
    )?;
    let p_stage2 = pi2
        .get("stageId")
        .and_then(Value::as_str)
        .context("missing p_stage2")?;
    let (st_pc2, _) = authed_json(
        &app,
        Method::POST,
        &format!("/api/v1/extensions/commit/{p_stage2}"),
        &cookie,
        &csrf,
        Some(json!({
            "activateImmediately": true,
            "approvedPermissions": pi2.get("requestedPermissions").cloned().unwrap_or(json!({}))
        })),
    )
    .await?;
    ensure(
        st_pc2 == StatusCode::CREATED,
        "plugin v1.1.0 upgrade must return 201",
    )?;
    let (st_ping2, ping2) = get_text(&app, "/ext/hello-ext/ping").await?;
    ensure(
        st_ping2 == StatusCode::OK && ping2.contains("\"hello-v2\""),
        &format!("upgraded plugin v1.1.0 must respond with hello-v2, got: {ping2}"),
    )?;

    // Rollback Plugin 1.1.0 -> 1.0.0
    let (st_prb, prb) = authed_json(
        &app,
        Method::POST,
        "/api/v1/extensions/plugin/hello-ext/rollback",
        &cookie,
        &csrf,
        Some(json!({ "version": "1.0.0" })),
    )
    .await?;
    ensure(
        st_prb == StatusCode::OK
            && prb.get("version").and_then(Value::as_str) == Some("1.0.0")
            && prb.get("status").and_then(Value::as_str) == Some("active"),
        "plugin rollback must restore active v1.0.0",
    )?;
    let (st_ping_rb, ping_rb) = get_text(&app, "/ext/hello-ext/ping").await?;
    ensure(
        st_ping_rb == StatusCode::OK && ping_rb.contains("\"hello-v1\""),
        &format!("rolled-back plugin v1.0.0 must respond with hello-v1, got: {ping_rb}"),
    )?;
    ensure(
        prb.get("plugin")
            .and_then(|p| p.get("settings"))
            .and_then(|s| s.get("greeting"))
            .and_then(Value::as_str)
            == Some("Xin chao"),
        "plugin settings must survive rollback",
    )?;

    // Safe Non-Destructive Plugin Uninstall (?purgeData=false)
    let (st_pdel, _) = authed_json(
        &app,
        Method::DELETE,
        "/api/v1/plugins/hello-ext?purgeData=false",
        &cookie,
        &csrf,
        None,
    )
    .await?;
    ensure(
        st_pdel == StatusCode::OK,
        "non-destructive plugin uninstall must succeed",
    )?;
    let (_, plist_after_del) =
        authed_json(&app, Method::GET, "/api/v1/plugins", &cookie, &csrf, None).await?;
    let preserved_rec = plist_after_del
        .get("installed")
        .and_then(Value::as_array)
        .and_then(|a| {
            a.iter()
                .find(|p| p.get("slug").and_then(Value::as_str) == Some("hello-ext"))
        })
        .context("preserved plugin record must still exist when purgeData=false")?;
    ensure(
        preserved_rec.get("status").and_then(Value::as_str) == Some("uninstalled_preserved")
            && preserved_rec
                .get("settings")
                .and_then(|s| s.get("greeting"))
                .and_then(Value::as_str)
                == Some("Xin chao"),
        "purgeData=false must preserve settings and mark status=uninstalled_preserved",
    )?;
    // Full Purge (?purgeData=true)
    let (st_ppurge, _) = authed_json(
        &app,
        Method::DELETE,
        "/api/v1/plugins/hello-ext?purgeData=true",
        &cookie,
        &csrf,
        None,
    )
    .await?;
    ensure(
        st_ppurge == StatusCode::OK,
        "purgeData=true plugin uninstall must succeed",
    )?;
    let (_, plist_after_purge) =
        authed_json(&app, Method::GET, "/api/v1/plugins", &cookie, &csrf, None).await?;
    let still_there = plist_after_purge
        .get("installed")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .any(|p| p.get("slug").and_then(Value::as_str) == Some("hello-ext"))
        })
        .unwrap_or(false);
    ensure(
        !still_there,
        "purgeData=true must completely delete plugin row",
    )?;

    // 8. Unsigned Package Warning, Strict Signed Policy & Fault Circuit Breaker (`auto_disabled`)
    let crash_unsigned_zip = make_plugin_package(
        "community.crash-breaker",
        "crash-breaker",
        "1.0.0",
        &["/ext/crash-breaker/boom"],
        make_crashing_wasm()?,
        None, // UNSIGNED
    )?;
    let boundary = "----FerrousE2Boundary";
    let mp_body =
        build_multipart_inspect(boundary, "plugin", "crash-breaker.zip", &crash_unsigned_zip);
    let insp_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/v1/extensions/inspect-upload")
                .header(header::HOST, "localhost")
                .header(header::ORIGIN, "http://localhost")
                .header(header::COOKIE, &cookie)
                .header("x-csrf-token", &csrf)
                .header(
                    header::CONTENT_TYPE,
                    format!("multipart/form-data; boundary={boundary}"),
                )
                .body(Body::from(mp_body))?,
        )
        .await?;
    ensure(
        insp_resp.status() == StatusCode::OK,
        "unsigned zip inspect-upload must return 200 with warning report",
    )?;
    let uns_rep = body_json(insp_resp).await?;
    ensure(
        uns_rep
            .get("signature")
            .and_then(|s| s.get("status"))
            .and_then(Value::as_str)
            == Some("unsigned")
            && uns_rep.get("requiresUnsignedAck").and_then(Value::as_bool) == Some(true),
        "unsigned package must be flagged with signature.status=unsigned and requiresUnsignedAck=true",
    )?;
    let uns_stage = uns_rep
        .get("stageId")
        .and_then(Value::as_str)
        .context("missing unsigned stageId")?;

    // Reject commit without acknowledgeUnsigned
    let (st_noack, _) = authed_json(
        &app,
        Method::POST,
        &format!("/api/v1/extensions/commit/{uns_stage}"),
        &cookie,
        &csrf,
        Some(json!({ "acknowledgeUnsigned": false })),
    )
    .await?;
    ensure(
        st_noack == StatusCode::BAD_REQUEST,
        "committing unsigned package without acknowledgeUnsigned must fail with 400",
    )?;

    // Turn ON requireSignedExtensions=true -> commit MUST be forbidden (403) even with acknowledgeUnsigned=true!
    let (st_pol_on, _) = authed_json(
        &app,
        Method::PUT,
        "/api/v1/extensions/policy",
        &cookie,
        &csrf,
        Some(json!({ "requireSignedExtensions": true, "circuitBreakerThreshold": 3 })),
    )
    .await?;
    ensure(
        st_pol_on == StatusCode::OK,
        "enabling requireSignedExtensions must succeed",
    )?;
    let (st_pol_blk, _) = authed_json(
        &app,
        Method::POST,
        &format!("/api/v1/extensions/commit/{uns_stage}"),
        &cookie,
        &csrf,
        Some(json!({ "acknowledgeUnsigned": true })),
    )
    .await?;
    ensure(
        st_pol_blk == StatusCode::FORBIDDEN,
        "requireSignedExtensions=true must block unsigned package with 403",
    )?;

    // Restore requireSignedExtensions=false -> commit succeeds with acknowledgeUnsigned=true
    let (st_pol_off, _) = authed_json(
        &app,
        Method::PUT,
        "/api/v1/extensions/policy",
        &cookie,
        &csrf,
        Some(json!({ "requireSignedExtensions": false, "circuitBreakerThreshold": 3 })),
    )
    .await?;
    ensure(
        st_pol_off == StatusCode::OK,
        "disabling requireSignedExtensions must succeed",
    )?;
    let (st_uns_ok, _) = authed_json(
        &app,
        Method::POST,
        &format!("/api/v1/extensions/commit/{uns_stage}"),
        &cookie,
        &csrf,
        Some(json!({
            "acknowledgeUnsigned": true,
            "activateImmediately": true,
            "approvedPermissions": uns_rep.get("requestedPermissions").cloned().unwrap_or(json!({}))
        })),
    )
    .await?;
    ensure(
        st_uns_ok == StatusCode::CREATED,
        "committing unsigned plugin with acknowledgeUnsigned=true must succeed",
    )?;

    // Trigger 3 consecutive WASM traps -> Fault Circuit Breaker auto-disables on 3rd failure!
    for attempt in 1..=3 {
        let (st_boom, _) = get_text(&app, "/ext/crash-breaker/boom").await?;
        ensure(
            st_boom == StatusCode::BAD_REQUEST,
            &format!("trap attempt {attempt} must return controlled 400"),
        )?;
    }

    let (_, plist_tripped) =
        authed_json(&app, Method::GET, "/api/v1/plugins", &cookie, &csrf, None).await?;
    let tripped = plist_tripped
        .get("installed")
        .and_then(Value::as_array)
        .and_then(|a| {
            a.iter()
                .find(|p| p.get("slug").and_then(Value::as_str) == Some("crash-breaker"))
        })
        .context("crash-breaker plugin missing")?;
    ensure(
        tripped.get("status").and_then(Value::as_str) == Some("auto_disabled")
            && tripped.get("consecutiveFailures").and_then(Value::as_i64) == Some(3)
            && tripped
                .get("autoDisabledAt")
                .and_then(Value::as_str)
                .is_some(),
        "plugin must transition to status=auto_disabled after 3 consecutive traps",
    )?;

    // 4th call must NOT run the broken plugin (returns 404)
    let (st_4th, _) = get_text(&app, "/ext/crash-breaker/boom").await?;
    ensure(
        st_4th == StatusCode::NOT_FOUND,
        "auto_disabled plugin route must return 404 without executing WASM",
    )?;

    // Audit log must record `plugin.auto_disabled`
    let (_, audit_val) = authed_json(
        &app,
        Method::GET,
        "/api/v1/audit-logs",
        &cookie,
        &csrf,
        None,
    )
    .await?;
    let has_auto_disable_audit = audit_val
        .as_array()
        .or_else(|| audit_val.get("items").and_then(Value::as_array))
        .map(|arr| {
            arr.iter()
                .any(|e| e.get("action").and_then(Value::as_str) == Some("plugin.auto_disabled"))
        })
        .unwrap_or(false);
    ensure(
        has_auto_disable_audit,
        "audit log must record plugin.auto_disabled event",
    )?;

    // Admin Re-enable resets consecutiveFailures=0 and restores status=active
    let (st_en, en_val) = authed_json(
        &app,
        Method::POST,
        "/api/v1/plugins/crash-breaker/enable",
        &cookie,
        &csrf,
        Some(json!({})),
    )
    .await?;
    ensure(
        st_en == StatusCode::OK
            && en_val.get("status").and_then(Value::as_str) == Some("active")
            && en_val.get("consecutiveFailures").and_then(Value::as_i64) == Some(0),
        "POST /api/v1/plugins/{slug}/enable must restore active status and reset consecutiveFailures",
    )?;

    server_handle.abort();
    Ok(())
}
