# FerrousCMS Theme Engine, Child Themes & Live Customizer Guide

## 1. Built-in Themes (Embedded in Production Binary)

FerrousCMS ships with **4 handcrafted, responsive, WCAG AA themes** embedded directly into the `ferrous-cms` binary via `rust-embed` (zero external CDN requests, zero inline scripts, dark & light mode built-in):

| Slug | Category | Aesthetic & Purpose |
| :--- | :--- | :--- |
| `ferrous-press` | `news` | Editorial broadsheet & digital magazine: warm newsprint canvas (`#FAF9F5`), editorial crimson (`#B91C1C`), serif headlines, multi-column frontpage lead + dispatches rail. |
| `ferrous-atelier` | `shop` | Tactile boutique storefront: warm stone canvas (`#FBFBF8`), deep botanical emerald (`#0F5132`), customizable top announcement ribbon, lookbook hero & COD/VietQR trust strip. |
| `ferrous-foundry` | `company` | Precision engineering & SaaS landing: architectural slate grid (`#F8FAFC`), signature Ferrous orange (`#C2410C`), technical telemetry hero & modular bento sections. |
| `ferrous-folio` | `portfolio` | Swiss typographic gallery: stark monochrome canvas (`#FFFFFF` / `#09090B`), oversized display typography, studio availability badge & numbered `01 / 02 / ...` case-study index. |

---

## 2. Theme Directory Format & Child Themes

Every theme (built-in under `themes/<slug>/` or installed into `<data_dir>/themes/<slug>/`) follows a clean directory structure:

```text
my-child-theme/
├── theme.toml                # Manifest + optional `parent = "ferrous-press"` + [[customizer]] schema
├── templates/
│   ├── base.html             # Optional when inheriting a parent
│   ├── home.html             # Override ONLY what you need!
│   └── entry.html
└── assets/
    ├── theme.css             # Optional asset overrides (fallback to parent automatically)
    └── theme.js
```

### Child Theme Example (`theme.toml`)
```toml
slug = "vn-press-child"
name = "VN Press Editorial Child"
version = "1.0.0"
category = "news"
parent = "ferrous-press"
author = "Your Studio"
license = "MIT"

[[customizer]]
key = "accent_color"
label_vi = "Màu nhấn tòa soạn"
label_en = "Editorial Accent Color"
field_type = "color"
default = "#1D4ED8"
css_var = "--fc-accent"
section = "colors"
```

Child themes inherit up to depth 3 (with cycle detection) for:
- **MiniJinja templates**: parent templates load first, child templates cleanly override matching filenames (`home.html`, `partials/blocks.html`, etc.).
- **Static assets**: `GET /themes/{slug}/assets/{*path}` resolves the child asset first and falls back to parent assets.
- **Customizer schema**: parent fields merge with child overrides/additions.

---

## 3. Live Customizer & Security Hardening

- **Admin UI Live Preview**: Opening **Themes & Customizer** in `/admin` renders a split-screen editor with Desktop / Tablet / Mobile viewport switching backed by `GET /theme-preview/{slug}` and `GET /theme-preview/{slug}/tokens.css`.
- **Framing isolation**: Every public & admin route sends `X-Frame-Options: DENY` and `frame-ancestors 'none'`. Only the authenticated `/theme-preview/{slug}` endpoint relaxes framing to `SAMEORIGIN` / `frame-ancestors 'self'` and sets `X-Robots-Tag: noindex, nofollow`.
- **Zero CSS Injection**: Every customizer value is strictly validated server-side (`color` -> `#RRGGBB`, `range` -> clamped integer, `select` -> allowlisted option, `text` -> no `< > { } ; url( expression(`) before saving to `theme_settings` or emitting `/themes/{slug}/tokens.css`.
- **Safe ZIP Installer (`POST /api/v1/themes/install`)**:
  - Caps compressed size at `10 MiB`, uncompressed total at `25 MiB` (stream-counted, ignoring untrusted ZIP header lengths to block zip bombs), and max `200` files.
  - Rejects `..` zip-slip paths, absolute paths, Unix symlinks, disallowed extensions (only `.toml`, `.html`, `.css`, `.js`, `.json`, `.svg`, `.png`, `.jpg`, `.webp`, `.avif`, `.woff2`, `.md`, `.txt`), built-in theme overwrites, missing parents, and invalid MiniJinja syntax before writing atomically to disk.
- **Sandboxed MiniJinja Rendering**: HTML auto-escaping by default, `ammonia` `sanitize_html` filter, recursion cap `32`, and instruction fuel cap `80,000`.
