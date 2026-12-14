# FerrousCMS Architecture Reference

## 1. Crate Responsibilities

| Crate | Responsibility |
| :--- | :--- |
| `crates/core` (`ferrous-cms-core`) | Configuration (`cms.toml` + `FERROUS_CMS_*` env + `0600` AEAD `secret.key`), dual-driver SQLx `DbPool` (`sqlite` WAL + FTS5 & `postgres` GIN), embedded migrations (`0001_core.sql`, `0002_cms_core.sql`), Argon2id password hashing (`spawn_blocking`), RFC 6238 TOTP 2FA (SVG QR + recovery codes), RBAC, audit logging, i18n (`vi`/`en`), dynamic Content Types/Taxonomies/Entries/Revisions/Scheduling/Previews repository, WebP/AVIF media processing (`spawn_blocking` + `Semaphore(4)`), SSRF-guarded HMAC-SHA256 webhooks, and `.tar.zst` SHA-256 backup/restore. |
| `crates/api` (`ferrous-cms-api`) | Axum `/api/v1/*` handlers, OpenAPI 3.1 (`/openapi.json`, strict-CSP `/docs`), structured `ApiErrorEnvelope` with `X-Request-Id`, security headers middleware (strict CSP, `nosniff`, `X-Frame-Options: DENY`, HSTS), trusted-proxy IP resolution, `HttpOnly; SameSite=Strict` session cookies, server-bound CSRF verification, isolated 18 MiB body cap on `/media`, and 2FA challenge gating. |
| `crates/web` (`ferrous-cms-web`) | Sandboxed MiniJinja public SSR router (`/`, `/p/{type_slug}/{slug}`, `/preview/{token}` with `X-Robots-Tag: noindex, nofollow`), safe canonicalized `/media/{*path}` serving, design-token CSS + minimal progressive JS (zero inline scripts), `/healthz` & `/readyz` probes, and `rust-embed` delivery of the compiled `admin-ui/dist/` bundle under `/admin`. |
| `crates/theme` (`ferrous-cms-theme`) | Sandboxed MiniJinja environment (`AutoEscape::Html`, fuel limit `50_000`, recursion cap `32`, `ammonia` `sanitize_html` filter) and `ThemeManifest` (`theme.toml`) schema. |
| `crates/plugin-sdk` & `crates/plugin-host` | Plugin manifest & permission definitions (`api_version = 1`, memory/time/fuel limits) ready for Wasmtime sandboxing in Phase 5. |
| `crates/modules/{news,shop,company,portfolio}` | Modular site capability crates registered into the CMS module catalog and independently toggleable per site. |
| `crates/cli` (`ferrous-cms`) | Single production executable providing `serve` (with background scheduled-publish worker), `migrate`, `install` (non-interactive stdin/env password), `backup`, `restore`, `user`, `health`, and `version`. |

## 2. Authentication, CSRF & 2FA Security Flow

1. **Password Login (`POST /api/v1/auth/login`)**:
   - Enforces same-origin `Origin` check, sliding-window IP rate limit (`429` + `Retry-After`), per-account lockout (`5` failures -> 15 min lock), and Argon2id verification on Tokio's blocking pool.
   - If the user has `totp_enabled = false`: issues a 32-byte `OsRng` session token (SHA-256 hashed in DB), sets `fcms_session` (`HttpOnly; SameSite=Strict`; `+Secure` over HTTPS), and returns an in-memory `csrfToken`.
   - If the user has `totp_enabled = true`: creates a 5-minute **partial session** (`totp_verified = false`) that is rejected (`403`) on all admin API endpoints except `/api/v1/auth/me`, `/api/v1/auth/2fa/verify`, and `/api/v1/auth/logout`.
2. **2FA Challenge (`POST /api/v1/auth/2fa/verify`)**:
   - Decrypts `totp_secret_enc` (ChaCha20-Poly1305 AEAD), verifies the 6-digit TOTP code (±30s window, constant-time) or consumes a one-time SHA-256 hashed recovery code.
   - **Rotates** both the session cookie token and `csrfToken` in DB upon upgrade to prevent session fixation.
3. **CSRF Defense**:
   - Every cookie-authenticated `POST`/`PUT`/`PATCH`/`DELETE` request must satisfy both `Origin == Host/:authority` (when present) and constant-time match of `X-CSRF-Token == session.csrf_token`.

## 3. Database Schema Migrations

- `0001_core.sql` (SQLite & PostgreSQL): `site_settings`, `users`, `roles`, `role_permissions`, `user_roles`, `sessions`, `audit_logs`.
- `0002_cms_core.sql` (SQLite & PostgreSQL): `content_types` (seeded `post`, `page`), `media_items`, `entries` (+ `entries_fts` FTS5 in SQLite / `search_tsv` GIN in Postgres), `entry_revisions`, `entry_relations`, `entry_preview_tokens`, `taxonomies` (seeded `category`, `tag`), `terms`, `entry_terms`, `menus`, `webhooks`, `webhook_deliveries`.

## 4. REST API Overview (`/api/v1`)

See [`docs/api-and-webhooks.md`](api-and-webhooks.md) or browse the live OpenAPI 3.1 documentation at `/api/v1/docs` (`/api/v1/openapi.json`).
