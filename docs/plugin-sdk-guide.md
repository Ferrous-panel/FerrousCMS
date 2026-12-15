# FerrousCMS WebAssembly Plugin SDK & Sandbox Guide

FerrousCMS plugins execute inside an isolated **Wasmtime** WebAssembly sandbox (`crates/plugin-host`) using a clean, language-agnostic JSON-over-linear-memory ABI (`crates/plugin-sdk`, `api_version = 1`).

---

## 1. Security & Sandbox Guarantees

- **Zero Ambient Capabilities**: Plugins are compiled for `wasm32-unknown-unknown` (no WASI filesystem, socket, clock, or environment inheritance). Every host interaction goes through an explicitly approved capability import in `ferrous_host`.
- **Mandatory Administrator Permission Review**: Uploading a `.zip` or installing a bundled sample plugin always places it in `pending_approval`. Zero WASM instructions run until an Administrator reviews requested permissions and approves them (`POST /api/v1/plugins/{slug}/approve`). Admins can grant a narrower subset of permissions; approval is strictly clamped to requested permissions.
- **Dev-Only Guard**: Plugins declaring `dev_only = true` (such as `ferrous-dev-payment`) show a prominent warning banner in Admin UI and reject activation unless `confirmDevOnly: true` is explicitly passed.
- **Hard Resource Limits** (enforced per invocation in a fresh `wasmtime::Store` off the Tokio async worker pool via `spawn_blocking`):
  - **Linear memory cap**: `max_memory_mb` (clamped `1..=64 MB` via `StoreLimitsBuilder::memory_size`)
  - **CPU instruction fuel cap**: `max_fuel` (clamped `10,000..=50,000,000` via `consume_fuel(true)`)
  - **Wall-clock deadline**: `max_execution_ms` (clamped `10..=2000 ms` via 25ms epoch interruption ticker)
- **Crash Isolation**: Any WASM trap (`unreachable`, out-of-fuel, OOM, bad JSON) is caught cleanly, logged to `plugins.last_error`, and never crashes the CMS.
- **XSS Prevention**: Any HTML returned by plugin blocks (`plugin_block`) or `text/html` extension routes is sanitized via `ammonia`.

---

## 2. Manifest Format (`plugin.toml`)

```toml
slug = "my-extension"
name = "My Extension"
version = "1.0.0"
description = "Short human-readable summary."
author = "Your Name"
api_version = 1
wasm_file = "my_extension.wasm"
dev_only = false

[limits]
max_memory_mb = 8
max_execution_ms = 150
max_fuel = 3000000

[permissions]
kv_storage = true
routes = ["/ext/my-extension/status"]
hooks = ["filter:seo.meta", "action:entry.published"]
blocks = ["my_widget"]
http_outbound = []
fs_data = false

[[permissions.content_types]]
slug = "my_records"
name_vi = "Bản ghi"
name_en = "Records"
description = "Registered automatically on approval."

[[settings_schema]]
key = "api_label"
label_vi = "Nhãn hiển thị"
label_en = "Display Label"
kind = "text" # text | textarea | select | boolean
default_value = "Default"
```

---

## 3. Supported Hooks & Extension Points

| Capability | Identifier | Behavior |
|---|---|---|
| **Filter Hook** | `filter:seo.meta` | Receives `SeoMetaPayload`, returns enriched `title`, `description`, `robots`, `extraMeta`, `jsonLd` for SSR `<head>`. |
| **Filter Hook** | `filter:content.render` | Optional content filter hook. |
| **Action Hook** | `action:entry.published` | Fired whenever an entry is published. |
| **Action Hook** | `action:contact.submitted` | Fired when a genuine visitor submits a Contact form lead. |
| **Action Hook** | `action:order.created` | Fired after a Shop checkout completes. |
| **Payment Hook** | `payment:charge` | Enables `paymentMethod = "plugin:<slug>"` in Shop checkout (`PaymentChargeRequest` → `PaymentChargeResponse`). Declined/trapping charges automatically cancel & restore variant stock. |
| **Public Route** | `/ext/<slug>/<subpath>` | Handles `GET`/`POST` (same-origin enforced on `POST`). |
| **Custom Block** | `plugin_block` | Picked in Admin Block Editor; rendered via Wasmtime + `ammonia` on SSR. |
| **Content Types** | `permissions.content_types` | Auto-registered idempotently in `content_types` upon approval. |

---

## 4. Guest ↔ Host ABI v1

A WASM plugin exports:
- `memory`: linear WebAssembly memory
- `fcms_alloc(len: i32) -> i32`: allocates input buffer
- `fcms_invoke(req_ptr: i32, req_len: i32) -> i64`: reads JSON `PluginInvokeRequest`, returns packed `(res_ptr << 32) | res_len` pointing to JSON `PluginInvokeResponse`.

Available host imports in module `"ferrous_host"`:
- `log(level: i32, ptr: i32, len: i32)`
- `kv_get(key_ptr, key_len, out_ptr, out_cap) -> i32` (requires approved `kv_storage`)
- `kv_set(key_ptr, key_len, val_ptr, val_len) -> i32` (requires approved `kv_storage`)
- `fs_read(path_ptr, path_len, out_ptr, out_cap) -> i32` (requires approved `fs_data`, chrooted to `<data_dir>/plugin_data/<slug>/`)
- `fs_write(path_ptr, path_len, data_ptr, data_len) -> i32` (requires approved `fs_data`)

---

## 5. 3 Official Sample WASM Plugins (`plugins/samples/`)

1. **`ferrous-seo`** (`plugins/samples/ferrous-seo`): SEO title suffix, fallback description, JSON-LD publisher schema, `seo_summary` block, `action:entry.published` KV counter, and `/ext/ferrous-seo/audit`.
2. **`ferrous-contact-autoresponder`** (`plugins/samples/ferrous-contact-autoresponder`): tracks leads via `action:contact.submitted`, auto-registers `support_faq` content type, provides `quick_inquiry` block and `/ext/ferrous-contact-autoresponder/stats`.
3. **`ferrous-dev-payment`** (`plugins/samples/ferrous-dev-payment`): **`dev_only = true`** simulated Shop payment gateway (`approve` / `decline` modes) for safe development testing without real money.

### Rebuilding Sample Plugins from Rust Source

```bash
rustup target add wasm32-unknown-unknown
./scripts/build-sample-plugins.sh
```
