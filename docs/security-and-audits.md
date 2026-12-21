# Security Hardening, WCAG AA & Lighthouse Audit Report

This document summarizes the security controls, static/runtime checks, WCAG 2.1 AA contrast verification, and real Headless Chrome Lighthouse 13.8.0 audits performed on **FerrousCMS**.

---

## 1. Rust & Memory-Safety Hardening

| Control | Implementation |
| :--- | :--- |
| **Zero `unsafe` in host** | Workspace-wide `[workspace.lints.rust] unsafe_code = "forbid"` across all 11 host crates (`core`, `api`, `web`, `theme`, `plugin-host`, `plugin-sdk`, `cli`, `modules/*`). |
| **Zero panics on untrusted input** | Workspace-wide Clippy denies: `unwrap_used`, `expect_used`, `panic`, `todo`, `unimplemented`, `await_holding_lock`, `dbg_macro`, `indexing_slicing`. |
| **Integer overflow protection** | `[profile.release] overflow-checks = true`, plus checked/saturating integer math for all Shop prices, discounts, quantities, and resource caps (`i64` currency units). |
| **Async worker safety** | All heavy CPU/disk tasks (Argon2id password hashing, WebP/AVIF image transcoding bounded by `Semaphore(4)`, MiniJinja template rendering, Wasmtime guest execution, `.tar.zst` backup/restore) run off Tokio worker threads via `tokio::task::spawn_blocking`. |
| **Secret hygiene & redaction** | AEAD symmetric `SecretKey` uses `zeroize::ZeroizeOnDrop` (`0600` file `secret.key`). Manual `fmt::Debug` implementations redact secrets on `SecretKey`, `Config`, `FileConfig` (`redact_database_url`), `UserRecord`, `SessionRecord`, `WebhookRecord`, `LoginRequest`, `CreateUserRequest`, `ResetPasswordRequest`, `ChangePasswordRequest`, `SetupInstallRequest`, `Setup2faResponse`, `Enable2faResponse`, and `Disable2faRequest`. Config & key file reads are size-capped (`128 KiB` / `1 KiB`). |

---

## 2. Web, Auth, Storage & Sandbox Defenses

- **Authentication & 2FA**:
  - Argon2id password hashing, 32-byte `OsRng` session tokens stored exclusively as SHA-256 hashes in SQLite/PostgreSQL, `subtle::ConstantTimeEq` checks.
  - Session cookies: `HttpOnly`, `SameSite=Strict`, plus `Secure` when served over HTTPS (`secure_cookie = true`).
  - RFC 6238 TOTP 2FA with ChaCha20-Poly1305 AEAD encrypted secrets, server-generated SVG QR codes, 8 SHA-256 hashed one-time recovery codes, partial-session isolation (`403` until verified), and mandatory session/CSRF token rotation on upgrade.
  - Sliding-window IP rate limiter + per-account lockout (`5` failures → 15 min) + dummy-hash timing equalization on missing users.
- **CSRF & Same-Origin**:
  - Server-bound `X-CSRF-Token` verified in constant time on all cookie-authenticated mutations.
  - Strict `Origin` vs `Host` / HTTP/2 `:authority` check on login, setup, public forms, and plugin extension `POST` routes.
- **HTTP Headers & Body Limits**:
  - `Content-Security-Policy`: `default-src 'self'; script-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data: blob:; font-src 'self' data:; connect-src 'self'; frame-ancestors 'none'; base-uri 'self'; form-action 'self'` (Live Customizer preview sets `frame-ancestors 'self'` + `X-Frame-Options: SAMEORIGIN` + `X-Robots-Tag: noindex, nofollow` + `Cache-Control: no-store`).
  - `X-Content-Type-Options: nosniff`, `X-Frame-Options: DENY`, `Referrer-Policy: strict-origin-when-cross-origin`, `Permissions-Policy: camera=(), microphone=(), geolocation=()`, `Strict-Transport-Security` (when HTTPS), and `X-Request-Id`.
  - Per-route payload caps: `1 MiB` JSON API, `256 KiB` plugin `/ext/*` routes, `10 MiB` plugin ZIP, `12 MiB` theme ZIP, `18 MiB` media upload.
- **XSS, SSRF, Path Traversal & Zip Slip**:
  - MiniJinja template sandbox with HTML auto-escaping, recursion cap (`32`), instruction fuel cap (`50_000`), and `ammonia` HTML sanitization for rich blocks and plugin HTML output.
  - Zero `dangerouslySetInnerHTML` in `admin-ui/`; `npm audit --omit=dev` reports **0 vulnerabilities**.
  - Webhooks & plugin HTTP calls resolve DNS and block loopback, RFC 1918, CGNAT, link-local/cloud metadata (`169.254.169.254`), and IPv6-mapped private addresses.
  - Media serving canonicalizes paths under `<data_dir>/media` and blocks traversal/symlinks; ZIP theme/plugin & `.tar.zst` backup extractors enforce entry count, uncompressed byte limits, anti-zip-bomb ratios, and reject symlinks/hardlinks/`..`.
- **WebAssembly Plugin Isolation (`Wasmtime 36`)**:
  - Guest `.wasm` runs with `StoreLimitsBuilder` RAM cap, CPU fuel cap (`consume_fuel`), `25ms` epoch deadline interruption, bounded SHA-256 `Module` cache (max 64), and administrator permission approval before activation. Traps/OOM/timeouts are isolated and never crash the CMS host.
- **Ferrous Panel Per-Site OS Isolation**:
  - Each managed site runs under its own non-login Linux system user (`fcms_<slug>`, never `root`) with `ProtectSystem=strict`, `ProtectHome=true`, `CapabilityBoundingSet=`, `NoNewPrivileges=true`, `0600` systemd `EnvironmentFile`, and STDIN password passing (`--admin-pass-stdin`).

---

## 3. WCAG 2.1 AA Contrast Verification (All 4 Built-In Themes, Light & Dark)

WCAG 2.1 AA requires **≥ 4.5:1** for normal body/link/button text. All 4 embedded themes exceed this threshold across **both Light and Dark modes**:

| Theme | Mode | Ink / Bg | Ink / Surface | Muted / Bg | Muted / Surface | Accent / Bg | Accent / Surface | Button Ink / Accent |
| :--- | :--- | :---: | :---: | :---: | :---: | :---: | :---: | :---: |
| **`ferrous-press`** | Light | 17.50:1 | 18.43:1 | 7.45:1 | 7.85:1 | 6.14:1 | 6.47:1 | 6.47:1 |
| **`ferrous-press`** | Dark | 17.29:1 | 15.68:1 | 7.49:1 | 6.80:1 | 6.88:1 | 6.24:1 | 7.24:1 |
| **`ferrous-atelier`** | Light | 16.87:1 | 17.49:1 | 7.36:1 | 7.63:1 | 9.03:1 | 9.36:1 | 9.36:1 |
| **`ferrous-atelier`** | Dark | 17.29:1 | 15.90:1 | 7.48:1 | 6.88:1 | 9.81:1 | 9.03:1 | 7.75:1 |
| **`ferrous-foundry`** | Light | 17.06:1 | 17.85:1 | 7.24:1 | 7.58:1 | 4.95:1 | 5.18:1 | 5.18:1 |
| **`ferrous-foundry`** | Dark | 18.81:1 | 17.06:1 | 7.68:1 | 6.96:1 | 8.70:1 | 7.89:1 | 8.70:1 |
| **`ferrous-folio`** | Light | 19.90:1 | 18.10:1 | 7.73:1 | 7.03:1 | 5.18:1 | 4.71:1 | 5.18:1 |
| **`ferrous-folio`** | Dark | 19.06:1 | 17.77:1 | 7.76:1 | 7.24:1 | 8.79:1 | 8.19:1 | 8.79:1 |

Semantic accessibility verified automatically in `crates/web/tests/phase7_security_and_a11y.rs`:
- Valid `<!doctype html>` & `<html lang="vi|en">`, responsive `<meta name="viewport">`, non-empty `<meta name="description">`, `<link rel="icon">`, `/robots.txt`, and `/sitemap.xml`.
- Keyboard skip-to-content link (`href="#main-content"`), `:focus-visible` outlines, and full ARIA/HTML5 landmark structure (`<header>`, `<nav aria-label>`, `<main id="main-content">`, `<footer>`).

---

## 4. Real Headless Chrome Lighthouse Audit Results

Measured with **Google Chrome Headless (`--headless=new`) + Lighthouse 13.8.0** directly against live running `ferrous-cms` SSR instances for all 4 built-in themes/profiles:

| Theme | Site Profile | Performance | Accessibility | Best Practices | SEO |
| :--- | :--- | :---: | :---: | :---: | :---: |
| **`ferrous-press`** | `news` | **100** | **100** | **100** | **100** |
| **`ferrous-atelier`** | `shop` | **100** | **100** | **100** | **100** |
| **`ferrous-foundry`** | `company` | **100** | **100** | **100** | **100** |
| **`ferrous-folio`** | `portfolio` | **100** | **100** | **100** | **100** |

---

## 5. Verification Coverage & Known Environment Notes

- **Verified live on every phase**:
  - `cd admin-ui && npm run build` (`tsc --noEmit && vite build`) + `npm audit --omit=dev` (0 vulnerabilities).
  - `cargo fmt --all -- --check`
  - `cargo clippy --workspace --all-targets -- -D warnings`
  - `cargo test --workspace` (unit tests + end-to-end integration tests Phases 1–7, Phase E2, and 4-Pillar Audit Regressions on SQLite 3 WAL + Wasmtime 36 + Axum SSR/API).
  - Reproducible static-pie musl release builds via `.github/workflows/release.yml` (`x86_64-unknown-linux-musl`, `overflow-checks = true`, `strip = true`) with embedded Admin UI, 4 themes, and 3 compiled `.wasm` sample plugins.
- **PostgreSQL runtime test note**: SQLx PostgreSQL migrations (`migrations/postgres/0001_core.sql` → `0006_extension_ecosystem.sql`) and PostgreSQL query paths compile cleanly with strict Clippy checks, and `Ferrous-Panel`'s PostgreSQL 1-Click provisioning is verified via unit/integration tests; end-to-end runtime execution against a live PostgreSQL 15+ daemon should be executed on a host with PostgreSQL running (`DATABASE_URL="postgres://..." cargo test`).

---

## 6. 4-Pillar Security, Dual-DB & Panel Integration Audit Remediation

All 19 findings across Security/RBAC/Wasmtime (`A1–A11`), Rust/Dual-DB (`B1–B4`), Ferrous Panel Integration (`C1–C2`), and Admin UI (`D1–D2`) have been fixed and locked with regression tests in `crates/web/tests/audit_hardening_regressions.rs`:

- **Proxy / Cookie / CSRF (`A1`, `A10`, `C2`)**: Right-to-left `X-Forwarded-For` parsing skipping `trusted_proxies`; proxy-aware HTTPS detection (`RequestSecure` via `X-Forwarded-Proto` only from trusted proxies) emitting dynamic `Secure` cookies + HSTS; strict cross-scheme `Origin` check preventing `http://` downgrade on HTTPS; Argon2id timing equalization on disabled accounts; poisoned-mutex recovery in `RateLimiter`.
- **RBAC & Extension Policy (`A2`, `A3`, `A4`, `A5`, `A7`, `A8`)**: Non-`super_admin` users cannot assign `super_admin` or modify/reset/delete `super_admin` accounts; per-kind RBAC on extension inspect/commit/rollback (`themes.manage` / `plugins.manage`) and `settings.write` on trusted signing keys/registries; authoritative manifest cloning in `clamp_permissions`; legacy `/api/v1/themes/install` and `/api/v1/plugins/upload` enforce `requireSignedExtensions` + streaming byte caps; anti-TOCTOU SHA-256 + policy re-verification on staged commit; strict rollback slug & `.history/{slug}/` containment.
- **SVG Sandbox & SSRF & Wasmtime Quotas (`A6`, `A9`, `A11`)**: Sandbox CSP (`default-src 'none'; sandbox`) on all SVG theme assets and staged SVG previews; IPv6 SSRF expansion blocking NAT64 (`64:ff9b::/96`, `64:ff9b:1::/48`), Teredo, 6to4, Discard, Documentation, Benchmarking + bounded 4 KiB webhook snippet reads + `Semaphore(16)` webhook concurrency; per-invocation Wasmtime host caps (`32` logs, `64` KV writes, `64` files / `16 MiB` sandbox FS quota).
- **Backup, Shop Atomicity & CLI (`B1–B4`, `C1`, `D1–D2`)**: Streaming 64 KiB SHA-256 verification and restore (zero full-archive RAM buffering), SQLite `PRAGMA wal_checkpoint(TRUNCATE)` + `-wal`/`-shm` cleanup before atomic DB swap, streaming backup download (`ReaderStream`), deferred cart clearing + single-use coupon rollback on failed plugin payments, expired staging `.zip` cleanup & pruned snapshot DB path clearing, `--data-dir` applied before `secret.key` initialization, and unified default 5-fault circuit breaker threshold across core & Admin UI.

