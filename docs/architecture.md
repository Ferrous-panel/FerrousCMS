# FerrousCMS Architecture Reference

## 1. Workspace Crate Responsibilities

| Crate | Responsibility |
| :--- | :--- |
| `crates/core` (`ferrous-cms-core`) | Configuration (`cms.toml` + `FERROUS_CMS_*` env + `0600` AEAD `secret.key`, bounded config reads, redacted `Debug`), dual-driver SQLx `DbPool` (`sqlite` WAL + FTS5 & `postgres` GIN), embedded migrations (`0001_core.sql` → `0005_plugins.sql`), Argon2id password hashing (`spawn_blocking`), RFC 6238 TOTP 2FA (SVG QR + recovery codes), RBAC, audit logging, i18n (`vi`/`en`), dynamic Content Types/Taxonomies/Entries/Revisions/Scheduling/Previews repository, WebP/AVIF media processing (`spawn_blocking` + `Semaphore(4)`), SSRF-guarded HMAC-SHA256 webhooks, `.tar.zst` SHA-256 backup/restore, theme customizer & module repositories, and Wasmtime plugin lifecycle repository. |
| `crates/api` (`ferrous-cms-api`) | Axum `/api/v1/*` handlers (Auth, 2FA, RBAC, Users, Content Types, Taxonomies, Entries, Revisions, Media, Menus, Themes, Modules, Plugins, Webhooks, Backups, OpenAPI 3.1 `/openapi.json` & strict-CSP `/docs`), per-route `DefaultBodyLimit`, structured `ApiErrorEnvelope` with `X-Request-Id`, strict security headers middleware (CSP, `nosniff`, `X-Frame-Options: DENY`, `Referrer-Policy`, `Permissions-Policy`, HSTS), trusted-proxy IP resolution, `HttpOnly; SameSite=Strict` cookies, and server-bound CSRF verification. |
| `crates/web` (`ferrous-cms-web`) | Sandboxed MiniJinja public SSR router (`/`, `/p/{type_slug}/{slug}`, `/preview/{token}`, `/news`, `/authors/{username}`, `/rss.xml`, `/sitemap.xml`, `/shop`, `/shop/{slug}`, `/portfolio`, `/portfolio/{slug}`, `/robots.txt`, `/favicon.svg`, `/ext/{slug}/{*subpath}` with 256 KiB cap), safe canonicalized `/media/{*path}` serving, design-token CSS + minimal progressive JS (zero inline scripts), Live Theme Customizer `SAMEORIGIN` preview, `/healthz` & `/readyz` probes, Brotli/Gzip compression, and `rust-embed` delivery of the compiled `admin-ui/dist/` bundle under `/admin`. |
| `crates/theme` (`ferrous-cms-theme`) | Sandboxed MiniJinja environment (`AutoEscape::Html`, fuel limit `50_000`, recursion cap `32`, `ammonia` `sanitize_html` filter), 4 embedded built-in themes (`ferrous-press`, `ferrous-atelier`, `ferrous-foundry`, `ferrous-folio`), child-theme template/asset inheritance, CSS token compiler, and anti-zip-slip ZIP theme installer. |
| `crates/plugin-sdk` (`ferrous-cms-plugin-sdk`) | Stable ABI v1 (`fcms_alloc`, `fcms_invoke`, `PluginManifest`, `PluginPermissions`, `PluginResourceLimits`, hook & route payloads) shared between host and Rust `wasm32-unknown-unknown` guest plugins. |
| `crates/plugin-host` (`ferrous-cms-plugin-host`) | Wasmtime 36 sandbox runtime with memory caps (`StoreLimitsBuilder`), CPU fuel caps (`consume_fuel`), wall-clock epoch interruption (`25ms` ticker), bounded SHA-256 compiled `Module` cache (max 64), permission-gated host imports (`kv`, `fs`, SSRF-checked `http`), anti-zip-slip plugin ZIP extractor, and crash isolation. |
| `crates/modules/{news,shop,company,portfolio}` | Independently toggleable site modules: **News** (categories, tags, authors, RSS, sitemap), **Shop** (server-side `i64` money, atomic inventory & coupons, COD + offline EMVCo/NAPAS 247 VietQR SVG QR), **Company** (composable landing blocks + honeypot/rate-limited Leads inbox), and **Portfolio** (projects, metrics, gallery, case studies). |
| `crates/cli` (`ferrous-cms`) | Single self-contained production binary providing `serve` (with background scheduled-publish worker), `migrate`, `install` (non-interactive STDIN/env password), `backup`, `restore`, `user`, `health`, and `version --json` — runs standalone or 1-click managed by Ferrous Panel. |

## 2. Authentication, CSRF & 2FA Security Flow

1. **Password Login (`POST /api/v1/auth/login`)**:
   - Enforces same-origin `Origin` check (HTTP/1.1 `Host` and HTTP/2 `:authority`), sliding-window IP rate limit (`429` + `Retry-After`), per-account lockout (`5` failures -> 15 min lock), and Argon2id verification on Tokio's blocking pool.
   - Without 2FA: issues a 32-byte `OsRng` session token (SHA-256 hashed in DB), sets `fcms_session` (`HttpOnly; SameSite=Strict`; `+Secure` over HTTPS), and returns an in-memory `csrfToken`.
   - With 2FA: creates a 5-minute **partial session** (`totp_verified = false`) blocked (`403`) on all admin API endpoints except `/api/v1/auth/me`, `/api/v1/auth/2fa/verify`, and `/api/v1/auth/logout`.
2. **2FA Challenge (`POST /api/v1/auth/2fa/verify`)**:
   - Decrypts `totp_secret_enc` (ChaCha20-Poly1305 AEAD), verifies 6-digit TOTP (±30s window, constant-time) or consumes a one-time SHA-256 hashed recovery code.
   - **Rotates** both the session cookie token and `csrfToken` in DB upon upgrade to prevent session fixation.
3. **CSRF Defense**:
   - Every cookie-authenticated `POST`/`PUT`/`PATCH`/`DELETE` request must pass both same-origin `Origin` verification and constant-time comparison (`subtle::ConstantTimeEq`) of `X-CSRF-Token == session.csrf_token`.

## 3. Database Schema Migrations (Dual SQLite 3 WAL & PostgreSQL 15+)

- `0001_core.sql`: `site_settings`, `users`, `roles`, `role_permissions`, `user_roles`, `sessions`, `audit_logs`.
- `0002_cms_core.sql`: `content_types` (`post`, `page`), `media_items`, `entries` (+ SQLite FTS5 `entries_fts` / Postgres GIN `search_tsv`), `entry_revisions`, `entry_relations`, `entry_preview_tokens`, `taxonomies` (`category`, `tag`), `terms`, `entry_terms`, `menus`, `webhooks`, `webhook_deliveries`.
- `0003_themes.sql`: `theme_settings` (per-theme customizer overrides).
- `0004_modules.sql`: `shop_config`, `shop_products`, `shop_variants`, `shop_coupons`, `shop_carts`, `shop_cart_items`, `shop_orders`, `shop_order_items`, `company_leads`, `portfolio_projects`.
- `0005_plugins.sql`: `installed_plugins` (status, manifest, approved permissions, settings, error log), `plugin_kv`.

## 4. Related Documentation

- [`docs/api-and-webhooks.md`](api-and-webhooks.md) — OpenAPI 3.1, HMAC-SHA256 webhooks, media pipeline, `.tar.zst` backup/restore.
- [`docs/themes-and-customizer.md`](themes-and-customizer.md) — 4 built-in themes, child themes, safe ZIP installer, Live Customizer.
- [`docs/modules-guide.md`](modules-guide.md) — News, Shop (server-side `i64` pricing + COD/VietQR), Company, and Portfolio.
- [`docs/plugin-sdk-guide.md`](plugin-sdk-guide.md) — Wasmtime 36 sandbox, ABI v1 SDK, and 3 compiled sample WASM plugins.
- [`docs/ferrous-panel-integration.md`](ferrous-panel-integration.md) — Ferrous Panel 1-Click, per-site `fcms_<slug>` isolation, FerrousX/Nginx, and standalone setup.
- [`docs/security-and-audits.md`](security-and-audits.md) — Security hardening checklist, WCAG AA contrast matrix, and verified Chrome Lighthouse audit results.
