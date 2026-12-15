# FerrousCMS Versioning, Compatibility & Deprecation Policy

This policy defines strict stability guarantees so third-party **Theme** and **Plugin** authors can build extensions confidently without breaking across routine FerrousCMS upgrades.

---

## 1. Independent Version Tracks

FerrousCMS maintains three explicitly versioned contracts:

| Contract | Current Version | Controlled By | SemVer Guarantee |
| :--- | :---: | :--- | :--- |
| **CMS Core (`CMS_VERSION`)** | `0.1.x` | `Cargo.toml` | Standard SemVer 2.0.0 (`MAJOR.MINOR.PATCH`). Declared by extensions via `[compatibility].cms`. |
| **Extension Package Spec** | `1` | `spec_version = 1` | Additive fields only within Spec v1 (`#[serde(default)]`). Breaking archive layout changes require `spec_version = 2`. |
| **Plugin WASM ABI** | `1` | `api_version = 1` & `[compatibility].abi` | Exports (`memory`, `fcms_alloc`, `fcms_invoke`), `ferrous_host::*` import signatures, and JSON envelope keys remain backward-compatible for the entire lifetime of ABI v1. |

---

## 2. Backward Compatibility Rules

### Theme Template & Customizer Contract (v1)
- Existing template context variables (`lang`, `site_title`, `site_tagline`, `public_url`, `canonical_url`, `page_title`, `page_description`, `theme`, `header_menu`, `footer_menu`, `entry`, `recent_entries`, `modules`) will **never** change type or be removed in `1.x`.
- New context fields (e.g., `custom_header_html`, `custom_footer_html`, `widget_areas`, `theme_locale`) are always strictly additive with safe defaults so legacy themes ignore them cleanly.
- Legacy `theme.toml` files declaring only `slug` (without `id = "author.name"`) continue to parse and render identically.

### Plugin WASM ABI v1 Contract (`api_version = 1`)
- **Non-breaking (allowed within ABI v1)**:
  - Adding new `kind` / `name` values to `PluginInvokeRequest`.
  - Adding new optional `#[serde(default)]` fields to manifests, permissions, or payloads.
  - Adding new optional host imports under `ferrous_host::*` (existing guests never import them, so Wasmtime instantiation stays 100% compatible).
- **Breaking (requires ABI v2)**:
  - Changing the signature or memory ownership model of `fcms_alloc` or `fcms_invoke`.
  - Removing or changing parameter/return types of any existing `ferrous_host::*` import.
  - Removing or renaming an existing JSON field in `PluginInvokeRequest`, `PluginInvokeResponse`, or hook payloads.

---

## 3. Deprecation & Sunset Process

When any hook, template variable, API field, or ABI feature must be retired:

1. **Deprecation Notice**: Marked `[DEPRECATED]` in documentation, OpenAPI spec, and `ferrous-cms validate` CLI output, naming the replacement API and target removal version.
2. **Minimum Grace Window**:
   - At least **2 minor releases** AND **6 calendar months** before removal (for `1.x` releases).
   - Runtime structured warning logs (`tracing::warn!(deprecated = true, ...)`) emitted at most once per startup/plugin so operators notice without log flooding.
3. **Multi-ABI Coexistence**: If ABI v2 is ever introduced in the future, `crates/plugin-host` will support **both** `api_version = 1` and `api_version = 2` concurrently for at least one full major release cycle so existing `.wasm` plugins keep working while authors migrate.
