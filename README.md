# FerrousCMS

Open-source (`MIT OR Apache-2.0`), self-hosted, pure-Rust Content Management System built with **Axum**, **Tokio**, **SQLx** (PostgreSQL + SQLite), **MiniJinja** SSR, **Wasmtime** plugin sandboxing, and an embedded **React + TypeScript + Vite + Tailwind CSS** Admin UI — designed to run **100% standalone** as a single Rust binary or integrate seamlessly with **[Ferrous Panel](https://github.com/Ferrous-panel/Ferrous-Panel)**.

[![License: MIT OR Apache-2.0](https://img.shields.io/badge/License-MIT%20%7C%20Apache--2.0-orange.svg)](LICENSE-MIT)
[![Rust: 1.85+](https://img.shields.io/badge/Rust-1.85%2B-dea584.svg)](Cargo.toml)

---

## Architecture Highlights

- **Single Production Binary (Zero Node.js in Production)**: Node.js is strictly used at development/build time for `admin-ui/`. Production compiles the React/Tailwind bundle directly into the `ferrous-cms` binary via `rust-embed`.
- **Dual Database (`SQLx`)**: First-class migrations and parameterized repositories for both **PostgreSQL 15+** and **SQLite 3 (WAL + FK)**.
- **Defense-in-Depth Security**:
  - Workspace-wide `#![forbid(unsafe_code)]`, strict Clippy denies (`unwrap_used`, `expect_used`, `panic`, `await_holding_lock`, `indexing_slicing`), release `overflow-checks = true`.
  - **Argon2id** password hashing on Tokio's blocking pool (zero async starvation).
  - **HttpOnly, SameSite=Strict** (+ `Secure` over HTTPS) session cookies, server-bound **CSRF tokens**, strict same-origin `Origin` verification, bounded sliding-window rate limiting + account lockouts, strict **CSP** (zero inline scripts), and **RFC 6238 TOTP 2FA** (ChaCha20-Poly1305 AEAD encrypted secrets, server-rendered SVG QR codes, 8 hashed one-time recovery codes, session token rotation on 2FA verification).
  - **MiniJinja Template Sandbox**: HTML auto-escaping by default, `ammonia` rich-HTML sanitization, bounded recursion and instruction fuel limits.

---

## Implementation Progress

- [x] **Phase 1 — Workspace, Dual DB (PG/SQLite), Core Auth/RBAC/2FA, Audit Log, i18n (`vi`/`en`), Setup Wizard (Web + CLI), Public SSR Foundation & Embedded Admin UI**
- [ ] **Phase 2** — Dynamic Content Types, Drag-and-Drop Block Editor, Revisions/Scheduling/Preview, Media Library (resize + WebP/AVIF), Menus, OpenAPI 3.1, Webhooks & `.tar.zst` Backup/Restore
- [ ] **Phase 3** — Theme Engine, Child Themes, Safe ZIP Installer, Live Customizer & 4 Built-in Themes (`ferrous-press`, `ferrous-atelier`, `ferrous-foundry`, `ferrous-folio`)
- [ ] **Phase 4** — Full Site Modules (`news`, `shop` with server-side `i64` money + COD/VietQR, `company`, `portfolio`)
- [ ] **Phase 5** — Wasmtime Plugin Sandbox, Permission Approval Flow, `plugin-sdk` & 3 Sample WASM Plugins
- [ ] **Phase 6** — Ferrous Panel 1-Click Deploy, Dedicated Per-Site Linux User (`fcms_<slug>`), Nginx/FerrousX, Update/Backup/Uninstall Integration
- [ ] **Phase 7** — Security Hardening Review, Lighthouse/WCAG AA Audit & Final Documentation

---

## Quick Start (Standalone)

### 1. Build Admin UI & Rust Binary
```bash
cd admin-ui && npm install && npm run build && cd ..
cargo build --release --bin ferrous-cms
```

### 2. Run the Server (SQLite Zero-Config Default)
```bash
./target/release/ferrous-cms serve --bind 127.0.0.1:8080
```
Open:
- Public SSR site: `http://127.0.0.1:8080/`
- First-Run Setup Wizard / Admin UI: `http://127.0.0.1:8080/admin`
- Health probes: `http://127.0.0.1:8080/healthz` and `/readyz`

### 3. Non-Interactive CLI Install (PostgreSQL or SQLite)
```bash
printf '%s' 'ChangeMe-StrongPass-2026!' | ./target/release/ferrous-cms \
  --database-url "sqlite://./data/ferrous-cms.sqlite3?mode=rwc" \
  install \
  --site-title "My News Portal" \
  --public-url "https://news.example.com" \
  --default-locale vi \
  --profile news \
  --admin-user admin \
  --admin-email admin@example.com \
  --admin-pass-stdin
```

### 4. CLI Commands
```bash
ferrous-cms serve [--config cms.toml] [--bind 127.0.0.1:8080] [--database-url ...]
ferrous-cms migrate [--database-url ...]
ferrous-cms install --admin-user ... --admin-email ... --admin-pass-stdin [--profile news|shop|company|portfolio]
ferrous-cms user list | create | reset-password
ferrous-cms health --url http://127.0.0.1:8080/healthz
ferrous-cms version [--json]
```

---

## Workspace Structure

```text
├── Cargo.toml
├── migrations/
│   ├── sqlite/                        # SQLite 3 WAL migrations
│   └── postgres/                      # PostgreSQL 15+ migrations
├── crates/
│   ├── core/                          # Dual DB (SQLx), Config, Argon2id, TOTP 2FA, RBAC, Audit, i18n
│   ├── api/                           # Axum REST API (/api/v1/*), CSRF/Origin/RateLimit/CSP middleware
│   ├── web/                           # MiniJinja sandboxed public SSR + rust-embed Admin UI + /healthz
│   ├── theme/                         # MiniJinja sandbox, ammonia sanitizer, theme manifest loader
│   ├── plugin-host/                   # Plugin manifest validation & Wasmtime sandbox host
│   ├── plugin-sdk/                    # Shared plugin ABI/manifest SDK
│   ├── cli/                           # `ferrous-cms` standalone & Panel-managed binary
│   └── modules/                       # Toggleable site modules: news, shop, company, portfolio
├── admin-ui/                          # React 19 + TypeScript + Vite 6 + Tailwind CSS v4 (dev/build only)
└── docs/
    └── architecture.md                # Full architecture & database schema reference
```

---

## Verification Commands

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cd admin-ui && npm run build
```

## License

Dual-licensed under [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE) at your option.
