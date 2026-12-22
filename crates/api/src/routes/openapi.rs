use axum::http::{header, HeaderValue};
use axum::response::{Html, IntoResponse, Response};
use axum::Json;
use ferrous_cms_core::cms_models::{VALID_BLOCK_KINDS, VALID_WEBHOOK_EVENTS};
use ferrous_cms_core::models::CMS_VERSION;
use serde_json::{json, Map, Value};

fn add_path(paths: &mut Map<String, Value>, path: &str, ops: &[(&str, &str, &str)]) {
    let mut item = Map::new();
    for (method, tag, summary) in ops {
        item.insert(
            (*method).to_string(),
            json!({ "tags": [tag], "summary": summary }),
        );
    }
    paths.insert(path.to_string(), Value::Object(item));
}

/// Serves the live OpenAPI 3.1.0 JSON specification for all FerrousCMS REST endpoints.
pub async fn get_openapi_json() -> Json<Value> {
    let mut paths = Map::new();
    add_path(
        &mut paths,
        "/health",
        &[("get", "System", "Instance health status")],
    );
    add_path(
        &mut paths,
        "/openapi.json",
        &[("get", "Docs", "OpenAPI 3.1.0 schema")],
    );
    add_path(
        &mut paths,
        "/schemas",
        &[(
            "get",
            "Extension Spec v1",
            "List official JSON Schemas (Draft 2020-12)",
        )],
    );
    add_path(
        &mut paths,
        "/schemas/{name}",
        &[(
            "get",
            "Extension Spec v1",
            "Download a JSON Schema document (theme/plugin/settings/registry/layout)",
        )],
    );
    add_path(
        &mut paths,
        "/extensions/policy",
        &[
            (
                "get",
                "Extension Spec v1",
                "Read extension signing & circuit-breaker policy",
            ),
            (
                "put",
                "Extension Spec v1",
                "Update extension signing & circuit-breaker policy",
            ),
        ],
    );
    add_path(
        &mut paths,
        "/extensions/trusted-keys",
        &[
            (
                "get",
                "Extension Spec v1",
                "List trusted Ed25519 publisher signing keys",
            ),
            (
                "post",
                "Extension Spec v1",
                "Add a trusted Ed25519 publisher signing key",
            ),
        ],
    );
    add_path(
        &mut paths,
        "/extensions/registries",
        &[
            (
                "get",
                "Extension Spec v1",
                "List user-added external HTTPS extension registries",
            ),
            (
                "post",
                "Extension Spec v1",
                "Add an external HTTPS extension registry",
            ),
        ],
    );
    add_path(
        &mut paths,
        "/extensions/registries/{id}/sync",
        &[(
            "post",
            "Extension Spec v1",
            "Sync & verify external registry index.json (SSRF-guarded)",
        )],
    );
    add_path(
        &mut paths,
        "/extensions/inspect-upload",
        &[(
            "post",
            "Extension Spec v1",
            "Stage & inspect uploaded .zip extension before approval",
        )],
    );
    add_path(
        &mut paths,
        "/extensions/inspect-source",
        &[(
            "post",
            "Extension Spec v1",
            "Stage & inspect extension from HTTPS URL, GitHub Release, or Registry",
        )],
    );
    add_path(
        &mut paths,
        "/extensions/commit/{stage_id}",
        &[(
            "post",
            "Extension Spec v1",
            "Commit approved staged extension with rollback snapshot",
        )],
    );
    add_path(
        &mut paths,
        "/extensions/{kind}/{slug}/versions",
        &[(
            "get",
            "Extension Spec v1",
            "List installed version history & rollback snapshots",
        )],
    );
    add_path(
        &mut paths,
        "/extensions/{kind}/{slug}/rollback",
        &[(
            "post",
            "Extension Spec v1",
            "Atomically roll back theme or plugin to a previous version",
        )],
    );
    add_path(
        &mut paths,
        "/themes/{slug}/layout/{target}",
        &[
            (
                "get",
                "Visual Builder",
                "Read Visual Drag-and-Drop layout (home/header/footer/page:<slug>)",
            ),
            (
                "put",
                "Visual Builder",
                "Save & publish Visual Drag-and-Drop layout and sanitized custom CSS",
            ),
            (
                "delete",
                "Visual Builder",
                "Reset Visual Builder layout target back to classic theme default",
            ),
        ],
    );
    add_path(
        &mut paths,
        "/themes/{slug}/layout-export",
        &[(
            "get",
            "Visual Builder",
            "Export theme customizer tokens and all visual builder layouts as JSON",
        )],
    );
    add_path(
        &mut paths,
        "/themes/{slug}/layout-import",
        &[(
            "post",
            "Visual Builder",
            "Import theme customizer tokens and visual builder layouts from JSON",
        )],
    );
    add_path(
        &mut paths,
        "/patterns",
        &[
            (
                "get",
                "Visual Builder",
                "List reusable drag-and-drop row patterns",
            ),
            (
                "post",
                "Visual Builder",
                "Save a reusable drag-and-drop row pattern",
            ),
        ],
    );
    add_path(
        &mut paths,
        "/patterns/{id}",
        &[("delete", "Visual Builder", "Delete a saved layout pattern")],
    );
    add_path(
        &mut paths,
        "/themes/{slug}/fork",
        &[(
            "post",
            "Themes",
            "Create a custom child theme or standalone fork with custom SemVer version",
        )],
    );
    add_path(
        &mut paths,
        "/themes/{slug}/metadata",
        &[(
            "put",
            "Themes",
            "Update a custom theme's SemVer version, title, and descriptions",
        )],
    );
    add_path(
        &mut paths,
        "/themes/{slug}/export-zip",
        &[(
            "get",
            "Themes",
            "Package and download a theme as an installable .zip archive",
        )],
    );
    add_path(
        &mut paths,
        "/system/updates/status",
        &[(
            "get",
            "Updates & Versions",
            "Inspect CMS version, update settings, cached releases, and extension updates",
        )],
    );
    add_path(
        &mut paths,
        "/system/updates/config",
        &[(
            "put",
            "Updates & Versions",
            "Configure release channel, GitHub repo, pinned version, custom feed, and auto-backup",
        )],
    );
    add_path(
        &mut paths,
        "/system/updates/check",
        &[(
            "post",
            "Updates & Versions",
            "Live-check GitHub Releases or custom HTTPS manifest for newer CMS versions",
        )],
    );
    add_path(
        &mut paths,
        "/system/updates/apply",
        &[(
            "post",
            "Updates & Versions",
            "Run pre-update backup and apply verified SHA-256 CMS binary update",
        )],
    );
    add_path(
        &mut paths,
        "/system/updates/rollback",
        &[(
            "post",
            "Updates & Versions",
            "Restore previous CMS binary snapshot (.prev) for instant rollback",
        )],
    );
    add_path(
        &mut paths,
        "/setup/status",
        &[("get", "Setup", "Check first-run installation status")],
    );
    add_path(
        &mut paths,
        "/setup/install",
        &[("post", "Setup", "Run first-time CMS installation")],
    );
    add_path(
        &mut paths,
        "/auth/login",
        &[(
            "post",
            "Auth",
            "Authenticate with username/email + password (Argon2id)",
        )],
    );
    add_path(
        &mut paths,
        "/auth/2fa/verify",
        &[("post", "Auth", "Verify TOTP 2FA code or recovery code")],
    );
    add_path(
        &mut paths,
        "/auth/me",
        &[("get", "Auth", "Current user profile & CSRF token")],
    );
    add_path(
        &mut paths,
        "/auth/logout",
        &[("post", "Auth", "Revoke current session")],
    );
    add_path(
        &mut paths,
        "/auth/change-password",
        &[("post", "Auth", "Change password and revoke other sessions")],
    );
    add_path(
        &mut paths,
        "/auth/2fa/setup",
        &[("post", "Auth", "Generate TOTP secret & SVG QR code")],
    );
    add_path(
        &mut paths,
        "/auth/2fa/enable",
        &[("post", "Auth", "Enable TOTP 2FA and return recovery codes")],
    );
    add_path(
        &mut paths,
        "/auth/2fa/disable",
        &[("post", "Auth", "Disable TOTP 2FA")],
    );
    add_path(
        &mut paths,
        "/auth/sessions",
        &[("get", "Auth", "List active user sessions")],
    );
    add_path(
        &mut paths,
        "/auth/sessions/{id}",
        &[("delete", "Auth", "Revoke a specific session")],
    );
    add_path(
        &mut paths,
        "/system/overview",
        &[("get", "System", "Dashboard metrics & recent audit events")],
    );
    add_path(
        &mut paths,
        "/settings",
        &[
            ("get", "Settings", "Get site settings & module catalog"),
            (
                "put",
                "Settings",
                "Update site settings, locales, active modules & theme",
            ),
        ],
    );
    add_path(
        &mut paths,
        "/audit-logs",
        &[(
            "get",
            "Audit",
            "List immutable security & content audit logs",
        )],
    );
    add_path(
        &mut paths,
        "/roles",
        &[("get", "Users", "List RBAC roles and permissions")],
    );
    add_path(
        &mut paths,
        "/users",
        &[
            ("get", "Users", "List users"),
            ("post", "Users", "Create user"),
        ],
    );
    add_path(
        &mut paths,
        "/users/{id}",
        &[
            ("put", "Users", "Update user profile, status, or roles"),
            ("delete", "Users", "Delete user"),
        ],
    );
    add_path(
        &mut paths,
        "/users/{id}/reset-password",
        &[("post", "Users", "Admin password reset (revokes sessions)")],
    );
    add_path(
        &mut paths,
        "/content-types",
        &[
            (
                "get",
                "Content Types",
                "List dynamic content types and custom field schemas",
            ),
            ("post", "Content Types", "Create a dynamic content type"),
        ],
    );
    add_path(
        &mut paths,
        "/content-types/{id}",
        &[
            ("put", "Content Types", "Update dynamic content type schema"),
            ("delete", "Content Types", "Delete non-system content type"),
        ],
    );
    add_path(
        &mut paths,
        "/taxonomies",
        &[
            (
                "get",
                "Taxonomies",
                "List taxonomies (categories, tags, custom)",
            ),
            ("post", "Taxonomies", "Create a custom taxonomy"),
        ],
    );
    add_path(
        &mut paths,
        "/terms",
        &[(
            "get",
            "Taxonomies",
            "List terms filtered by taxonomyId/locale",
        )],
    );
    add_path(
        &mut paths,
        "/taxonomies/{id}/terms",
        &[
            ("get", "Taxonomies", "List terms in a taxonomy"),
            ("post", "Taxonomies", "Create term in a taxonomy"),
        ],
    );
    add_path(
        &mut paths,
        "/terms/{id}",
        &[("delete", "Taxonomies", "Delete term")],
    );
    add_path(
        &mut paths,
        "/entries",
        &[
            (
                "get",
                "Entries",
                "Search & filter entries by contentType, locale, status, q",
            ),
            (
                "post",
                "Entries",
                "Create block-based entry (validates custom schema & sanitizes HTML)",
            ),
        ],
    );
    add_path(
        &mut paths,
        "/entries/{id}",
        &[
            (
                "get",
                "Entries",
                "Get full entry with blocks, custom fields, terms & relations",
            ),
            (
                "put",
                "Entries",
                "Update entry and append immutable revision",
            ),
            ("delete", "Entries", "Delete entry and its FTS index"),
        ],
    );
    add_path(
        &mut paths,
        "/entries/{id}/revisions",
        &[("get", "Entries", "List entry revision history")],
    );
    add_path(
        &mut paths,
        "/entries/{id}/revisions/{revId}/restore",
        &[("post", "Entries", "Restore an entry to a previous revision")],
    );
    add_path(
        &mut paths,
        "/entries/{id}/preview-token",
        &[(
            "post",
            "Entries",
            "Create signed temporary preview link (/preview/{token})",
        )],
    );
    add_path(
        &mut paths,
        "/media",
        &[
            ("get", "Media", "List uploaded media assets & WebP/AVIF variants"),
            ("post", "Media", "Upload image via multipart/form-data (magic-byte verified, WebP + AVIF + resized variants)"),
        ],
    );
    add_path(
        &mut paths,
        "/media/{id}",
        &[
            ("put", "Media", "Update localized alt text & captions"),
            (
                "delete",
                "Media",
                "Delete media item and all generated files",
            ),
        ],
    );
    add_path(
        &mut paths,
        "/menus",
        &[
            ("get", "Menus", "List navigation menus"),
            (
                "post",
                "Menus",
                "Create navigation menu (header/footer/mobile/sidebar)",
            ),
        ],
    );
    add_path(
        &mut paths,
        "/menus/{id}",
        &[
            ("put", "Menus", "Update navigation menu items"),
            ("delete", "Menus", "Delete navigation menu"),
        ],
    );
    add_path(
        &mut paths,
        "/themes",
        &[(
            "get",
            "Themes",
            "List built-in and installed themes with customizer schemas & active values",
        )],
    );
    add_path(
        &mut paths,
        "/themes/install",
        &[(
            "post",
            "Themes",
            "Install a theme or child theme from a safe .zip archive (anti-zip-slip)",
        )],
    );
    add_path(
        &mut paths,
        "/themes/{slug}",
        &[("delete", "Themes", "Uninstall a non-active custom theme")],
    );
    add_path(
        &mut paths,
        "/themes/{slug}/activate",
        &[(
            "post",
            "Themes",
            "Activate a theme for public SSR rendering",
        )],
    );
    add_path(
        &mut paths,
        "/themes/{slug}/customize",
        &[
            (
                "get",
                "Themes",
                "Get theme customizer schema and effective values",
            ),
            (
                "put",
                "Themes",
                "Validate and save Live Customizer token values",
            ),
        ],
    );
    add_path(
        &mut paths,
        "/themes/{slug}/reset",
        &[(
            "post",
            "Themes",
            "Reset a theme's customizer settings to defaults",
        )],
    );
    add_path(
        &mut paths,
        "/public/shop/products",
        &[("get", "Shop", "List active storefront products & variants")],
    );
    add_path(
        &mut paths,
        "/public/shop/cart",
        &[(
            "get",
            "Shop",
            "Read server-hydrated cart with integer i64 totals",
        )],
    );
    add_path(
        &mut paths,
        "/public/shop/cart/items",
        &[(
            "post",
            "Shop",
            "Add or update cart item quantity (stock-checked)",
        )],
    );
    add_path(
        &mut paths,
        "/public/shop/cart/coupon",
        &[("post", "Shop", "Apply or remove coupon on server cart")],
    );
    add_path(
        &mut paths,
        "/public/shop/checkout",
        &[(
            "post",
            "Shop",
            "Atomic checkout with COD or EMVCo VietQR + SVG QR",
        )],
    );
    add_path(
        &mut paths,
        "/shop/config",
        &[
            ("get", "Shop Admin", "Get Shop config"),
            (
                "put",
                "Shop Admin",
                "Update Shop shipping, COD & VietQR settings",
            ),
        ],
    );
    add_path(
        &mut paths,
        "/shop/products",
        &[
            ("get", "Shop Admin", "List products"),
            (
                "post",
                "Shop Admin",
                "Create product with SKU variants & stock",
            ),
        ],
    );
    add_path(
        &mut paths,
        "/shop/products/{id}",
        &[
            ("put", "Shop Admin", "Update product"),
            ("delete", "Shop Admin", "Delete product"),
        ],
    );
    add_path(
        &mut paths,
        "/shop/coupons",
        &[
            ("get", "Shop Admin", "List coupons"),
            ("post", "Shop Admin", "Create fixed/percent coupon"),
        ],
    );
    add_path(
        &mut paths,
        "/shop/orders",
        &[("get", "Shop Admin", "List customer orders")],
    );
    add_path(
        &mut paths,
        "/shop/orders/{id}/status",
        &[(
            "put",
            "Shop Admin",
            "Update order fulfillment/payment status",
        )],
    );
    add_path(
        &mut paths,
        "/public/contact",
        &[(
            "post",
            "Company",
            "Submit public contact form (rate-limited + honeypot)",
        )],
    );
    add_path(
        &mut paths,
        "/company/leads",
        &[("get", "Company", "List incoming contact leads")],
    );
    add_path(
        &mut paths,
        "/company/leads/{id}/status",
        &[("put", "Company", "Update lead status")],
    );
    add_path(
        &mut paths,
        "/portfolio/projects",
        &[
            ("get", "Portfolio", "List portfolio projects"),
            ("post", "Portfolio", "Create portfolio project"),
        ],
    );
    add_path(
        &mut paths,
        "/portfolio/projects/{id}",
        &[
            ("put", "Portfolio", "Update project"),
            ("delete", "Portfolio", "Delete project"),
        ],
    );
    add_path(
        &mut paths,
        "/webhooks",
        &[
            (
                "get",
                "Webhooks",
                "List configured webhooks (secrets never exposed)",
            ),
            (
                "post",
                "Webhooks",
                "Create SSRF-guarded webhook with one-time HMAC-SHA256 signing secret",
            ),
        ],
    );
    add_path(
        &mut paths,
        "/webhooks/{id}",
        &[
            (
                "put",
                "Webhooks",
                "Update webhook URL, events, or active state",
            ),
            ("delete", "Webhooks", "Delete webhook"),
        ],
    );
    add_path(
        &mut paths,
        "/webhooks/{id}/deliveries",
        &[(
            "get",
            "Webhooks",
            "Inspect recent webhook delivery attempts",
        )],
    );
    add_path(
        &mut paths,
        "/webhooks/{id}/test",
        &[(
            "post",
            "Webhooks",
            "Send signed webhook.test delivery immediately",
        )],
    );
    add_path(
        &mut paths,
        "/backups",
        &[
            ("get", "Backups", "List .tar.zst backup archives"),
            (
                "post",
                "Backups",
                "Create crash-consistent .tar.zst backup (DB + media + SHA-256 manifest)",
            ),
        ],
    );
    add_path(
        &mut paths,
        "/backups/{filename}/download",
        &[("get", "Backups", "Download .tar.zst backup archive")],
    );
    add_path(
        &mut paths,
        "/backups/{filename}/restore",
        &[(
            "post",
            "Backups",
            "Verify SHA-256 manifest and restore .tar.zst archive",
        )],
    );
    add_path(
        &mut paths,
        "/backups/{filename}",
        &[("delete", "Backups", "Delete a backup archive")],
    );
    add_path(
        &mut paths,
        "/plugins",
        &[(
            "get",
            "Plugins",
            "List installed WASM plugins and bundled official sample plugins",
        )],
    );
    add_path(
        &mut paths,
        "/plugins/capabilities",
        &[(
            "get",
            "Plugins",
            "List active plugin blocks, payment gateways, shipping providers, custom fields, admin pages, and dashboard widgets",
        )],
    );
    add_path(
        &mut paths,
        "/plugins/widgets",
        &[(
            "get",
            "Plugins",
            "Fetch live rendered declarative dashboard widgets from active plugins",
        )],
    );
    add_path(
        &mut paths,
        "/plugins/cron-runs",
        &[(
            "get",
            "Plugins",
            "List scheduled plugin cron job run statuses and history",
        )],
    );
    add_path(
        &mut paths,
        "/plugins/{slug}/cron/{job_name}/run",
        &[(
            "post",
            "Plugins",
            "Manually execute an approved plugin cron job inside Wasmtime sandbox",
        )],
    );
    add_path(
        &mut paths,
        "/plugins/{slug}/admin-pages/{page_slug}",
        &[
            (
                "get",
                "Plugins",
                "Load a plugin declarative Schema UI admin page or sandbox iframe descriptor",
            ),
            (
                "post",
                "Plugins",
                "Submit an action to a plugin declarative Schema UI admin page",
            ),
        ],
    );
    add_path(
        &mut paths,
        "/plugins/{slug}/iframe/{asset}",
        &[(
            "get",
            "Plugins",
            "Serve strict-CSP sandboxed iframe asset from a plugin's admin_ui/ folder",
        )],
    );
    add_path(
        &mut paths,
        "/ext/{slug}/{subpath}",
        &[
            (
                "get",
                "Plugins",
                "Invoke approved plugin REST API endpoint (GET)",
            ),
            (
                "post",
                "Plugins",
                "Invoke approved plugin REST API endpoint (POST)",
            ),
            (
                "put",
                "Plugins",
                "Invoke approved plugin REST API endpoint (PUT)",
            ),
            (
                "delete",
                "Plugins",
                "Invoke approved plugin REST API endpoint (DELETE)",
            ),
        ],
    );
    add_path(
        &mut paths,
        "/public/shop/shipping-quotes",
        &[(
            "post",
            "Shop",
            "Calculate server-side shipping quotes across built-in and active shipping plugins (fail-open)",
        )],
    );
    add_path(
        &mut paths,
        "/shop/orders/{id}/payment-verify",
        &[(
            "post",
            "Shop",
            "Verify a plugin-paid order via the gateway's payment:verify hook",
        )],
    );
    add_path(
        &mut paths,
        "/shop/orders/{id}/payment-refund",
        &[(
            "post",
            "Shop",
            "Refund a plugin-paid order via the gateway's payment:refund hook",
        )],
    );
    add_path(
        &mut paths,
        "/plugins/install-bundled/{slug}",
        &[(
            "post",
            "Plugins",
            "Install a bundled sample WASM plugin into pending_approval state",
        )],
    );
    add_path(
        &mut paths,
        "/plugins/upload",
        &[(
            "post",
            "Plugins",
            "Upload a safe plugin .zip (plugin.toml + .wasm) into pending_approval state",
        )],
    );
    add_path(
        &mut paths,
        "/plugins/{slug}/approve",
        &[(
            "post",
            "Plugins",
            "Review and approve plugin permissions to activate it in Wasmtime sandbox",
        )],
    );
    add_path(
        &mut paths,
        "/plugins/{slug}/disable",
        &[("post", "Plugins", "Disable an active plugin")],
    );
    add_path(
        &mut paths,
        "/plugins/{slug}/settings",
        &[("put", "Plugins", "Update plugin configuration settings")],
    );
    add_path(
        &mut paths,
        "/plugins/{slug}",
        &[(
            "delete",
            "Plugins",
            "Uninstall plugin and wipe its sandbox data",
        )],
    );

    Json(json!({
        "openapi": "3.1.0",
        "info": {
            "title": "FerrousCMS REST API",
            "version": CMS_VERSION,
            "license": { "name": "MIT OR Apache-2.0" },
            "description": "Self-hosted pure-Rust CMS API. Cookie sessions enforce HttpOnly + SameSite=Strict + X-CSRF-Token on state-changing requests. Headless clients may authenticate with Authorization: Bearer <token>."
        },
        "servers": [
            { "url": "/api/v1", "description": "Current FerrousCMS instance" }
        ],
        "components": {
            "securitySchemes": {
                "SessionCookie": { "type": "apiKey", "in": "cookie", "name": "fcms_session" },
                "CsrfHeader": { "type": "apiKey", "in": "header", "name": "X-CSRF-Token" },
                "BearerAuth": { "type": "http", "scheme": "bearer" }
            },
            "schemas": {
                "ErrorEnvelope": {
                    "type": "object",
                    "required": ["error", "code", "requestId"],
                    "properties": {
                        "error": { "type": "string" },
                        "code": { "type": "string" },
                        "requestId": { "type": "string" }
                    }
                },
                "ContentBlock": {
                    "type": "object",
                    "required": ["id", "kind", "data"],
                    "properties": {
                        "id": { "type": "string" },
                        "kind": { "type": "string", "enum": VALID_BLOCK_KINDS },
                        "data": { "type": "object" }
                    }
                },
                "FieldSchema": {
                    "type": "object",
                    "required": ["key", "labelVi", "labelEn", "fieldType"],
                    "properties": {
                        "key": { "type": "string" },
                        "labelVi": { "type": "string" },
                        "labelEn": { "type": "string" },
                        "fieldType": { "type": "string", "enum": ["text", "textarea", "number", "boolean", "select", "date", "media", "relation"] },
                        "required": { "type": "boolean" },
                        "options": { "type": "array", "items": { "type": "string" } },
                        "targetContentType": { "type": "string" }
                    }
                },
                "WebhookEvents": {
                    "type": "string",
                    "enum": VALID_WEBHOOK_EVENTS
                }
            }
        },
        "paths": Value::Object(paths)
    }))
}

const OPENAPI_DOCS_HTML: &str = r#"<!doctype html>
<html lang="en">
<head>
  <meta charset="utf-8" />
  <meta name="viewport" content="width=device-width, initial-scale=1" />
  <title>FerrousCMS OpenAPI 3.1 Docs</title>
  <style>
    :root { --bg: #0b1120; --surface: #0f172a; --border: #1e293b; --ink: #f8fafc; --muted: #94a3b8; --accent: #ea580c; }
    * { box-sizing: border-box; }
    body { margin: 0; font-family: system-ui, -apple-system, sans-serif; background: var(--bg); color: var(--ink); line-height: 1.5; }
    .wrap { max-width: 1040px; margin: 0 auto; padding: 32px 20px 64px; }
    header { display: flex; flex-wrap: wrap; justify-content: space-between; align-items: center; gap: 12px; border-bottom: 1px solid var(--border); padding-bottom: 18px; margin-bottom: 24px; }
    h1 { margin: 0; font-size: 1.5rem; }
    .meta { color: var(--muted); font-size: 0.9rem; margin-top: 4px; }
    .pill { display: inline-block; font-family: ui-monospace, monospace; font-size: 0.78rem; padding: 4px 10px; border-radius: 999px; background: #1e293b; color: #fb923c; text-decoration: none; }
    .search { width: 100%; padding: 10px 14px; border-radius: 10px; border: 1px solid var(--border); background: var(--surface); color: var(--ink); font-size: 0.95rem; margin-bottom: 20px; }
    .group { margin-bottom: 24px; }
    .group h2 { font-size: 0.9rem; text-transform: uppercase; letter-spacing: 0.08em; color: var(--muted); margin: 0 0 10px; }
    .row { display: flex; flex-wrap: wrap; align-items: center; gap: 10px; background: var(--surface); border: 1px solid var(--border); border-radius: 10px; padding: 10px 14px; margin-bottom: 8px; }
    .method { font-family: ui-monospace, monospace; font-weight: 700; font-size: 0.75rem; padding: 3px 8px; border-radius: 6px; min-width: 66px; text-align: center; }
    .m-get { background: #0c4a6e; color: #7dd3fc; }
    .m-post { background: #14532d; color: #86efac; }
    .m-put { background: #78350f; color: #fcd34d; }
    .m-delete { background: #7f1d1d; color: #fca5a5; }
    .path { font-family: ui-monospace, monospace; font-size: 0.88rem; color: #f8fafc; }
    .summary { color: var(--muted); font-size: 0.86rem; margin-left: auto; }
  </style>
</head>
<body>
  <div class="wrap">
    <header>
      <div>
        <h1 id="api-title">FerrousCMS OpenAPI 3.1</h1>
        <div class="meta" id="api-desc">Loading specification…</div>
      </div>
      <div style="display:flex;gap:8px;">
        <a class="pill" href="/api/v1/openapi.json" target="_blank" rel="noopener">openapi.json</a>
        <a class="pill" href="/admin">Admin UI</a>
      </div>
    </header>
    <input id="api-filter" class="search" type="search" placeholder="Filter endpoints by path, method, or tag…" />
    <div id="api-list"></div>
  </div>
  <script src="/api/v1/docs.js" defer></script>
</body>
</html>
"#;

const OPENAPI_DOCS_JS: &str = r#"(function () {
  var listEl = document.getElementById('api-list');
  var titleEl = document.getElementById('api-title');
  var descEl = document.getElementById('api-desc');
  var filterEl = document.getElementById('api-filter');
  var entries = [];

  function render(query) {
    var q = (query || '').trim().toLowerCase();
    while (listEl.firstChild) listEl.removeChild(listEl.firstChild);
    var grouped = {};
    entries.forEach(function (item) {
      var hay = (item.tag + ' ' + item.method + ' ' + item.path + ' ' + item.summary).toLowerCase();
      if (q && hay.indexOf(q) === -1) return;
      if (!grouped[item.tag]) grouped[item.tag] = [];
      grouped[item.tag].push(item);
    });
    Object.keys(grouped).forEach(function (tag) {
      var sec = document.createElement('section');
      sec.className = 'group';
      var h2 = document.createElement('h2');
      h2.textContent = tag;
      sec.appendChild(h2);
      grouped[tag].forEach(function (op) {
        var row = document.createElement('div');
        row.className = 'row';
        var m = document.createElement('span');
        m.className = 'method m-' + op.method.toLowerCase();
        m.textContent = op.method;
        var p = document.createElement('code');
        p.className = 'path';
        p.textContent = '/api/v1' + op.path;
        var s = document.createElement('span');
        s.className = 'summary';
        s.textContent = op.summary;
        row.appendChild(m);
        row.appendChild(p);
        row.appendChild(s);
        sec.appendChild(row);
      });
      listEl.appendChild(sec);
    });
  }

  fetch('/api/v1/openapi.json')
    .then(function (r) { return r.json(); })
    .then(function (spec) {
      if (spec.info) {
        titleEl.textContent = spec.info.title + ' v' + spec.info.version;
        descEl.textContent = spec.info.description || '';
      }
      var paths = spec.paths || {};
      Object.keys(paths).forEach(function (path) {
        var ops = paths[path];
        Object.keys(ops).forEach(function (method) {
          var meta = ops[method] || {};
          var tag = (meta.tags && meta.tags[0]) ? meta.tags[0] : 'General';
          entries.push({ tag: tag, method: method.toUpperCase(), path: path, summary: meta.summary || '' });
        });
      });
      render('');
    })
    .catch(function () {
      descEl.textContent = 'Failed to load /api/v1/openapi.json';
    });

  if (filterEl) {
    filterEl.addEventListener('input', function () { render(filterEl.value); });
  }
})();
"#;

pub async fn get_openapi_docs_html() -> Html<&'static str> {
    Html(OPENAPI_DOCS_HTML)
}

pub async fn get_openapi_docs_js() -> Response {
    (
        [
            (
                header::CONTENT_TYPE,
                HeaderValue::from_static("application/javascript; charset=utf-8"),
            ),
            (
                header::CACHE_CONTROL,
                HeaderValue::from_static("public, max-age=3600"),
            ),
        ],
        OPENAPI_DOCS_JS,
    )
        .into_response()
}
