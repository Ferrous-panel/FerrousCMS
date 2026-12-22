# FerrousCMS

Open-source (`MIT OR Apache-2.0`), self-hosted, pure-Rust Content Management System built with **Axum**, **Tokio**, **SQLx** (PostgreSQL + SQLite), **MiniJinja** SSR, **Wasmtime** plugin sandboxing, and an embedded **React + TypeScript + Vite + Tailwind CSS** Admin UI — designed to run **100% standalone** as a single Rust binary or integrate seamlessly with **[Ferrous Panel](https://github.com/Ferrous-panel/Ferrous-Panel)**.

[![License: MIT OR Apache-2.0](https://img.shields.io/badge/License-MIT%20%7C%20Apache--2.0-orange.svg)](LICENSE-MIT)
[![Rust: 1.85+](https://img.shields.io/badge/Rust-1.85%2B-dea584.svg)](Cargo.toml)

---

## Architecture Highlights

- **Single Production Binary (Zero Node.js in Production)**: Node.js is strictly used at development/build time for `admin-ui/`. Production compiles the React/Tailwind bundle directly into the `ferrous-cms` binary via `rust-embed`.
- **Dual Database (`SQLx`)**: First-class migrations (`0001_core.sql` → `0007_visual_builder.sql`) and parameterized repositories for both **PostgreSQL 15+** and **SQLite 3 (WAL + FK + FTS5)**.
- **Core CMS Engine**:
  - **Dynamic Content Types & Taxonomies**: Create custom content types from the Admin UI with typed custom fields (`text`, `textarea`, `number`, `boolean`, `select`, `date`, `media`, `relation`) enforced server-side, plus multilingual taxonomies & terms.
  - **Drag-and-Drop Block Editor + Three.js 3D Scenes**: 16 structured block kinds including **`scene_3d`** (real-time **Three.js WebGL** with 5 crafted presets — *Forged Metallic Knot*, *Topographic Wave Terrain*, *Faceted Crystal Core*, *Gyroscope Orbital Rings*, *Modular Block Lattice* — served locally from `/static/three-scene.js` under strict CSP with zero CDN dependencies), plus `heading`, `paragraph`, `image` (AVIF/WebP), `quote`, `code`, `list`, `callout`, `hero`, `cta`, `services`, `pricing`, `faq`, `contact_form`, `plugin_block`, and `html` (`ammonia`-sanitized), with Undo/Redo, drafts, scheduled publishing, immutable revisions, and tokenized previews.
  - **Visual Drag-and-Drop Studio (`Phase E4`)**: 3-pane no-code layout customizer for **Homepage**, **Header (3 drag-and-drop widget zones)**, and **Footer (multi-column)** per theme, with live Three.js 3D previews, Desktop/Tablet/Mobile viewports, responsive visibility controls, reusable saved **Patterns** (`/api/v1/patterns`), Design Tokens, Undo/Redo, JSON Export/Import, and server-sanitized Custom CSS.
  - **Toggleable Site Modules**:
    - **News** (`/news`, `/authors/{username}`, `/rss.xml`, `/sitemap.xml`) with categories, tags, featured stories, and search.
    - **Shop** (`/shop`, `/shop/{slug}`, `/api/v1/public/shop/*`, Admin Shop) with strict server-side `i64` integer pricing, atomic inventory decrement + cancel-restock (including single-use coupon rollback & intact cart on plugin payment failure), coupons, **COD** & offline **EMVCo / NAPAS 247 VietQR** SVG QR generator.
    - **Company** — composable landing blocks (`hero`, `services`, `pricing`, `faq`, `contact_form`) + honeypot/rate-limited Contact Leads inbox.
    - **Portfolio** (`/portfolio`, `/portfolio/{slug}`) — projects, metrics, responsive gallery, and block-powered case studies.
  - **Safe Media Library**: Magic-byte format verification (PNG/JPEG/WebP/GIF — blocks SVG XSS), decompression-bomb guard (max 8192px / 32MP), off-worker `spawn_blocking` + `Semaphore(4)` pipeline generating resized (`320w`, `800w`, `1600w`) **WebP & AVIF** variants, and symlink/traversal-proof serving under `/media/*`.
  - **Navigation Menus**: Multilingual `header` / `footer` / `mobile` / `sidebar` menus rendered live on public SSR pages.
  - **REST API + OpenAPI 3.1 + SSRF-Guarded Webhooks**: Live `/api/v1/openapi.json` and offline strict-CSP `/api/v1/docs`, plus HMAC-SHA256 signed webhooks with DNS-pinned SSRF protection (blocks loopback, RFC1918, CGNAT, link-local/metadata, NAT64/6to4/Teredo IPv6) and bounded concurrency/streaming delivery logs.
  - **Crash-Consistent Backup & Restore (`.tar.zst`)**: SQLite `VACUUM INTO` / PostgreSQL JSON snapshot + `media/` + SHA-256 `manifest.json`, with streaming SHA-256 verification, SQLite WAL truncation/cleanup, anti-zip-slip / anti-symlink restore via both Admin UI and CLI.
  - **Themes `v2.0.0` + Easy Theme Versioning & Version/Update Center**: All 4 built-in themes (`ferrous-press`, `ferrous-atelier`, `ferrous-foundry`, `ferrous-folio`) feature modern editorial/architectural styling, frosted-glass sticky navigation, elevated tactile cards, configurable `card_radius`, and optional built-in **Three.js 3D** hero showcases (`hero_3d_mode`); admins can 1-click **Fork** any theme into a Child or Standalone custom theme, bump SemVer versions (`+patch`/`+minor`/`+major`), and export installable `.zip` packages. The **Version & Update Center** (`/api/v1/system/updates/*`) supports customizable release channels (`stable` / `prerelease` / `custom`), GitHub repository selection, SemVer version pinning, custom SSRF-guarded HTTPS release feeds, automatic `.tar.zst` pre-update backups, SHA-256 verified atomic binary swap with `.prev` rollback, and 1-click synced registry updates for themes and plugins.
- **Defense-in-Depth Security**:
  - Workspace-wide `#![forbid(unsafe_code)]`, strict Clippy denies (`unwrap_used`, `expect_used`, `panic`, `await_holding_lock`, `indexing_slicing`), release `overflow-checks = true`.
  - **Argon2id** password hashing on Tokio's blocking pool (with timing equalization), **HttpOnly + SameSite=Strict** session cookies (proxy-aware `Secure` + HSTS via `trusted_proxies`), right-to-left `X-Forwarded-For` IP extraction, server-bound **CSRF tokens**, strict cross-scheme `Origin` verification, bounded sliding-window rate limiting + account lockouts, strict **CSP** (zero inline scripts + sandboxed SVG asset delivery), RBAC anti-escalation guard for `super_admin`, and **RFC 6238 TOTP 2FA** (ChaCha20-Poly1305 AEAD encrypted secrets, server SVG QR codes, 8 hashed recovery codes, session rotation).
  - **MiniJinja Template Sandbox**: HTML auto-escaping by default, `ammonia` rich-HTML sanitization, bounded recursion and instruction fuel limits.

---

## Implementation Progress

- [x] **Phase 1 — Workspace, Dual DB (PG/SQLite), Core Auth/RBAC/2FA, Audit Log, i18n (`vi`/`en`), Setup Wizard (Web + CLI), Public SSR Foundation & Embedded Admin UI**
- [x] **Phase 2 — Dynamic Content Types, Drag-and-Drop Block Editor, Revisions/Scheduling/Preview, Media Library (resize + WebP/AVIF), Menus, OpenAPI 3.1, Webhooks & `.tar.zst` Backup/Restore**
- [x] **Phase 3 — Theme Engine, Child Themes, Safe ZIP Installer, Live Customizer & 4 Built-in Themes (`ferrous-press`, `ferrous-atelier`, `ferrous-foundry`, `ferrous-folio`)**
- [x] **Phase 4 — Full Site Modules (`news`, `shop` with server-side `i64` money + COD/VietQR, `company`, `portfolio`)**
- [x] **Phase 5 — Wasmtime Plugin Sandbox, Permission Approval Flow, `plugin-sdk` & 3 Compiled Sample WASM Plugins (`ferrous-seo`, `ferrous-contact-autoresponder`, `ferrous-dev-payment`)**
- [x] **Phase 6 — Ferrous Panel 1-Click Deploy (`tpl-ferrous-cms`), Dedicated Per-Site Linux User (`fcms_<slug>`), Per-Site FerrousX/Nginx Reverse Proxy, Live `/healthz`, `.tar.zst` Backup, Update/Migrate & Clean Uninstall**
- [x] **Phase 7 — Final Security Hardening Audit, WCAG 2.1 AA (Light & Dark) Contrast Verification, Real Chrome Lighthouse 100/100/100/100 Audits on All 4 Built-In Themes, Single Release Binary Build & Final Documentation**

### Extension Ecosystem & No-Code Builder (Spec v1)

- [x] **Phase E1 — Extension Spec v1 (`crates/extension-spec`), Ed25519 Signing & Canonical Checksums, Zip-Bomb Ratio Guard, 5 Draft 2020-12 JSON Schemas (`/api/v1/schemas/*`) & Backward-Compatible Theme/Plugin Manifests**
- [x] **Phase E2 + 4-Pillar Security Audit — External Installer (ZIP/HTTPS/GitHub/Registry), Staging Inspect & Trust Keys, Anti-TOCTOU Rollback, Safe Uninstall, 5-Fault Circuit Breaker & Full Security/Dual-DB/Panel Hardening**
- [x] **Phase E3 — Full Plugin Extension Points (`ferrous_host::http_request` DNS-Pinned HTTPS SSRF Guard, Hooks, Filters, Dynamic-Auth `/api/v1/ext/*` REST APIs, Rich `block_defs`, Custom `field_types`, Zero-JS Schema UI + Sandboxed `<iframe sandbox="allow-scripts">` Nonce Bridge, Dashboard Widgets, Cron Scheduler, Fail-Open Shop Shipping & Payment Verify/Refund)**
- [x] **Phase E4 — Visual Drag-and-Drop Studio & Three.js 3D Engine (Homepage/Header/Footer Drag-and-Drop Builder, 5 Embedded Strict-CSP Three.js WebGL 3D Presets via `/static/three-scene.js`, Forged Editorial Studio Admin UI Redesign, Responsive Controls, Reusable Saved Patterns, Undo/Redo, Export/Import & Server-Sanitized Custom CSS)**
- [x] **Phase E5 — Unified Developer CLI Tooling (`ferrous-cms keygen`, `theme|plugin new|dev|validate|pack|sign` with hot reload) & Full Spec/Hooks/Versioning Docs**
- [x] **Phase E6 — Standalone External Theme ([`ferrous-theme-nordic`](https://github.com/Ferrous-panel/ferrous-theme-nordic)) & External WASM Plugin ([`ferrous-plugin-vietship`](https://github.com/Ferrous-panel/ferrous-plugin-vietship)) + Live Signed External-Install E2E Acceptance Verification (Without Rebuilding CMS)**
- [x] **Phase E7 — Themes `v2.0.0` Redesign (4 Modernized Built-In Themes with Frosted Sticky Nav, Elevated Cards & Three.js 3D Hero Stage), Theme Fork / SemVer Version Bump / ZIP Export & CMS/Extension Version & Update Center (`/api/v1/system/updates/*`)**

### Verified Quality & Lighthouse Scores (Chrome + Lighthouse 13.8.0)

| Built-In Theme | Profile | Performance | Accessibility | Best Practices | SEO | WCAG 2.1 AA (Light & Dark) |
| :--- | :--- | :---: | :---: | :---: | :---: | :---: |
| **`ferrous-press`** | News / Blog | **100** | **100** | **100** | **100** | ≥ 6.14:1 |
| **`ferrous-atelier`** | Online Shop | **100** | **100** | **100** | **100** | ≥ 6.88:1 |
| **`ferrous-foundry`** | Company Landing | **100** | **100** | **100** | **100** | ≥ 4.95:1 |
| **`ferrous-folio`** | Portfolio / Studio | **100** | **100** | **100** | **100** | ≥ 4.71:1 |

---

## Quick Start (Standalone)

### 1. Build Admin UI & Rust Binary
```bash
cd admin-ui && npm install && npm run build && cd ..
cargo build --release --bin ferrous-cms --locked
```

### 2. Run the Server (SQLite Zero-Config Default)
```bash
./target/release/ferrous-cms serve --bind 127.0.0.1:8080
```
Open:
- Public SSR site: `http://127.0.0.1:8080/`
- First-Run Setup Wizard / Admin UI: `http://127.0.0.1:8080/admin`
- Interactive OpenAPI 3.1 Docs: `http://127.0.0.1:8080/api/v1/docs` (spec at `/api/v1/openapi.json`)
- Health probes: `http://127.0.0.1:8080/healthz` and `/readyz`

### 3. Non-Interactive CLI Install, Backup & Restore
```bash
printf '%s' 'ChangeMe-StrongPass-2026!' | DATABASE_URL="sqlite://./data/ferrous-cms.sqlite3?mode=rwc" \
  ./target/release/ferrous-cms install \
  --site-title "My News Portal" \
  --public-url "https://news.example.com" \
  --default-locale vi \
  --profile news \
  --admin-user admin \
  --admin-email admin@example.com \
  --admin-pass-stdin

# Create crash-consistent .tar.zst backup (DB + media + SHA-256 manifest)
./target/release/ferrous-cms backup --output ./my-site-backup.tar.zst

# Verify SHA-256 checksums and restore
./target/release/ferrous-cms restore --input ./my-site-backup.tar.zst
```

### 4. CLI Commands
```bash
# Server & operations
ferrous-cms serve [--config cms.toml] [--bind 127.0.0.1:8080]
ferrous-cms migrate [--config cms.toml]
ferrous-cms install --admin-user ... --admin-email ... --admin-pass-stdin [--profile news|shop|company|portfolio]
ferrous-cms backup [--output path.tar.zst]
ferrous-cms restore --input path.tar.zst
ferrous-cms user list | create | reset-password
ferrous-cms health --url http://127.0.0.1:8080/healthz
ferrous-cms version [--json]

# Extension Developer Tooling (Spec v1 / ABI v1)
ferrous-cms keygen --out ~/.ferrous-keys --name publisher
ferrous-cms theme new <dir> --id author.name --name "Theme Title"
ferrous-cms theme validate <dir-or-zip> [--trusted-key publisher.pub]
ferrous-cms theme pack <dir> [--out theme.zip] [--sign-key publisher.key]
ferrous-cms theme sign <dir-or-zip> --key publisher.key [--out signed.zip]
ferrous-cms theme dev <dir> --data-dir ./dev-data [--bind 127.0.0.1:8080]
ferrous-cms plugin new <dir> --id author.name --name "Plugin Title" [--template basic|shipping|widget]
ferrous-cms plugin validate <dir-or-zip> [--trusted-key publisher.pub]
ferrous-cms plugin pack <dir> [--build] [--out plugin.zip] [--sign-key publisher.key]
ferrous-cms plugin sign <dir-or-zip> --key publisher.key [--out signed.zip]
ferrous-cms plugin dev <dir> --data-dir ./dev-data [--bind 127.0.0.1:8080]
```

---

## Workspace Structure

```text
├── Cargo.toml
├── schemas/                           # Draft 2020-12 JSON Schemas (theme/plugin/settings/registry/layout)
├── migrations/
│   ├── sqlite/                        # SQLite 3 WAL + FTS5 migrations (0001 → 0006)
│   └── postgres/                      # PostgreSQL 15+ GIN migrations (0001 → 0006)
├── crates/
│   ├── core/                          # Dual DB (SQLx), Auth/2FA/RBAC, CMS repo, WebP/AVIF media, Webhooks, Backup/Restore
│   ├── api/                           # Axum REST API (/api/v1/*), OpenAPI 3.1, JSON Schemas, CSRF/Origin/RateLimit/CSP
│   ├── web/                           # MiniJinja sandboxed public SSR, /p/*, /preview/*, /media/*, /robots.txt, rust-embed Admin UI
│   ├── extension-spec/                # Extension Spec v1: author.name ID, SemVer, Ed25519 signing, checksums, zip-bomb guard, schemas
│   ├── theme/                         # MiniJinja sandbox, ammonia sanitizer, Spec v1 theme manifest & child-theme engine
│   ├── plugin-host/                   # Wasmtime 36 sandbox runtime (RAM/fuel/epoch limits), SHA-256 cache & Spec v1 ZIP verifier
│   ├── plugin-sdk/                    # Stable plugin ABI v1 & Spec v1 manifest SDK
│   ├── cli/                           # `ferrous-cms` unified production binary & Extension Developer CLI
│   └── modules/                       # Toggleable site modules: news, shop, company, portfolio
├── admin-ui/                          # React 19 + TypeScript + Vite 6 + Tailwind CSS v4 (dev/build only)
├── themes/                            # 4 built-in themes embedded via rust-embed (press, atelier, foundry, folio)
├── plugins/                           # 3 sample Rust WASM plugins (`samples/` source + `bundled/` .wasm)
└── docs/
    ├── architecture.md                # Full architecture & database schema reference
    ├── extension-spec-v1.md           # FerrousCMS Extension Spec v1 (package layout, Ed25519 signing, CLI, JSON Schemas, Registry v1)
    ├── plugin-hooks-reference.md      # Complete 21-hook catalog, ABI v1 host imports, SSRF policy & Schema/Iframe Admin UI spec
    ├── versioning-and-deprecation.md  # SemVer compatibility, deprecation window, circuit breaker & Ed25519 key rotation policy
    ├── api-and-webhooks.md            # OpenAPI 3.1, HMAC webhook verification, media & backup guide
    ├── themes-and-customizer.md       # Theme engine, child themes, safe ZIP installer & Live Customizer
    ├── modules-guide.md               # News, Shop (i64 money + COD/VietQR), Company & Portfolio modules
    ├── plugin-sdk-guide.md            # Wasmtime sandbox, manifest/ABI v1 & 3 sample WASM plugins
    ├── ferrous-panel-integration.md   # Ferrous Panel 1-Click, per-site UID isolation, FerrousX/Nginx & standalone guide
    └── security-and-audits.md         # Security hardening checklist, WCAG AA contrast matrix & Lighthouse audit results
```

---

## Verification Commands

```bash
cd admin-ui && npm run build && cd ..
./scripts/build-sample-plugins.sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo build --release --bin ferrous-cms --locked
```

## License

Dual-licensed under [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE) at your option.
