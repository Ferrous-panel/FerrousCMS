# FerrousCMS Architecture & Phase 1 Reference

## 1. Crate Responsibilities

| Crate | Responsibility |
| :--- | :--- |
| `crates/core` (`ferrous-cms-core`) | Configuration (`cms.toml` + `FERROUS_CMS_*` env + `0600` AEAD `secret.key`), dual-driver SQLx `DbPool` (`sqlite` WAL & `postgres`), embedded migrations, Argon2id password hashing (`spawn_blocking`), RFC 6238 TOTP 2FA (SVG QR + recovery codes), RBAC, audit logging, i18n (`vi`/`en`), and strict input validators. |
| `crates/api` (`ferrous-cms-api`) | Axum `/api/v1/*` handlers, structured `ApiErrorEnvelope` with `X-Request-Id`, security headers middleware (strict CSP, `nosniff`, `X-Frame-Options: DENY`, HSTS), trusted-proxy IP resolution, `HttpOnly; SameSite=Strict` session cookies, server-bound CSRF verification, and 2FA challenge gating. |
| `crates/web` (`ferrous-cms-web`) | Sandboxed MiniJinja public SSR router (`/`), design-token CSS + minimal progressive JS (zero inline scripts), `/healthz` & `/readyz` probes, and `rust-embed` delivery of the compiled `admin-ui/dist/` bundle under `/admin`. |
| `crates/theme` (`ferrous-cms-theme`) | Sandboxed MiniJinja environment (`AutoEscape::Html`, fuel limit `50_000`, recursion cap `32`, `ammonia` `sanitize_html` filter) and `ThemeManifest` (`theme.toml`) schema. |
| `crates/plugin-sdk` & `crates/plugin-host` | Plugin manifest & permission definitions (`api_version = 1`, memory/time/fuel limits) ready for Wasmtime sandboxing in Phase 5. |
| `crates/modules/{news,shop,company,portfolio}` | Modular site capability crates registered into the CMS module catalog and independently toggleable per site. |
| `crates/cli` (`ferrous-cms`) | Single production executable providing `serve`, `migrate`, `install` (non-interactive stdin/env password), `user`, `health`, and `version`. |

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

## 3. Phase 1 REST API Endpoints (`/api/v1`)

| Endpoint | Auth / Permission | Purpose |
| :--- | :--- | :--- |
| `GET /healthz`, `GET /readyz`, `GET /api/v1/health` | Public | Liveness & readiness probes (compatible with Ferrous Panel). |
| `GET /api/v1/setup/status` | Public | Check installation status, version, DB driver, default locale. |
| `POST /api/v1/setup/install` | Public (one-time atomic, `409` after) | Create initial `super_admin`, site settings, starter profile, and session. |
| `POST /api/v1/auth/login` | Public (rate-limited) | Password login; initiates 2FA challenge if enabled. |
| `POST /api/v1/auth/2fa/verify` | Partial session + CSRF | Verify TOTP or recovery code and rotate session token. |
| `GET /api/v1/auth/me` | Partial/Full session | Inspect current session state and retrieve in-memory CSRF token. |
| `POST /api/v1/auth/logout` | Partial/Full session + CSRF | Revoke session and clear cookie. |
| `POST /api/v1/auth/change-password` | Authenticated + CSRF | Verify old password, update Argon2id hash, revoke all old sessions, issue fresh session. |
| `POST /api/v1/auth/2fa/setup` | Authenticated + CSRF | Generate encrypted TOTP secret, `otpauth://` URI, and server-rendered SVG QR. |
| `POST /api/v1/auth/2fa/enable` | Authenticated + CSRF | Verify 6-digit code, activate 2FA, return 8 one-time recovery codes. |
| `POST /api/v1/auth/2fa/disable` | Authenticated + CSRF | Disable 2FA (requires current password + valid TOTP/recovery code). |
| `GET /api/v1/auth/sessions`, `DELETE /api/v1/auth/sessions/{id}` | Authenticated (+ CSRF on DELETE) | List and revoke active sessions. |
| `GET /api/v1/system/overview` | `dashboard.read` | Live DB stats, active modules, settings, and recent audit logs. |
| `GET /api/v1/settings`, `PUT /api/v1/settings` | `settings.read` / `settings.write` | Read and update site metadata, locales (`vi`/`en`), and module toggles. |
| `GET /api/v1/roles` | `roles.read` / `users.read` / `users.manage` | List RBAC roles and permissions. |
| `GET/POST /api/v1/users`, `PUT/DELETE /api/v1/users/{id}`, `POST /api/v1/users/{id}/reset-password` | `users.read` / `users.manage` | Full RBAC user lifecycle with last-`super_admin` and self-lockout guards. |
| `GET /api/v1/audit-logs` | `audit.read` | Paginated immutable audit log with action filter. |
