# FerrousCMS Plugin Hooks, ABI v1 & Admin UI Reference

This document is the authoritative contract for external developers building **FerrousCMS WebAssembly Plugins** (`api_version = 1`, Extension Spec v1) without modifying or rebuilding FerrousCMS.

---

## 1. Guest ↔ Host ABI v1 (`wasm32-unknown-unknown`)

Every plugin compiles to `wasm32-unknown-unknown` (`crate-type = ["cdylib"]`) with **zero WASI ambient capabilities** and exports 3 symbols:

| Export | Signature | Purpose |
| :--- | :--- | :--- |
| `memory` | linear memory | Shared buffer for JSON request/response exchange |
| `fcms_alloc` | `(len: i32) -> i32` | Allocates `len` bytes in guest linear memory |
| `fcms_invoke` | `(req_ptr: i32, req_len: i32) -> i64` | Processes JSON `PluginInvokeRequest`, returns packed `(res_ptr << 32) \| res_len` pointing to JSON `PluginInvokeResponse` |

### 1.1 Envelope Types (`crates/plugin-sdk`)

```json
// Host -> Guest (PluginInvokeRequest)
{
  "kind": "hook | payment | shipping | route | api | block | field_type | dashboard_widget | admin_page | cron",
  "name": "<hook_name | route_path | block_key | field_key:validate | widget_key | page_slug | cron_name>",
  "payload": {},
  "settings": {},
  "context": {
    "siteTitle": "My Site",
    "publicUrl": "https://example.com",
    "locale": "vi"
  }
}

// Guest -> Host (PluginInvokeResponse)
{
  "ok": true,
  "payload": {},
  "error": null,
  "kvWrites": [{ "key": "counter", "value": 42 }],
  "statusCode": 200,
  "contentType": "application/json"
}
```

### 1.2 Host Imports (`#[link(wasm_import_module = "ferrous_host")]`)

| Function | Signature | Required Permission | Limits & Return Codes |
| :--- | :--- | :--- | :--- |
| `log` | `(level: i32, ptr: i32, len: i32)` | None | `level`: `1`=info, `2`=warn, `3`=error. Max 32 calls/invoke, max 512 bytes/message. |
| `kv_get` | `(k_ptr, k_len, out_ptr, out_cap) -> i32` | `kv_storage = true` | Returns `>=0` bytes written (JSON), `-1` denied, `-2` not found, `-3`/`-4` buffer error. |
| `kv_set` | `(k_ptr, k_len, v_ptr, v_len) -> i32` | `kv_storage = true` | Max 64 writes/invoke, key `<= 128 B`, JSON value `<= 64 KiB`. |
| `fs_read` | `(p_ptr, p_len, out_ptr, out_cap) -> i32` | `fs_data = true` | Chrooted strictly to `<data_dir>/plugin_data/<slug>/`. Flat safe filenames only, symlinks rejected. |
| `fs_write` | `(p_ptr, p_len, d_ptr, d_len) -> i32` | `fs_data = true` | Quota: max 64 files / 16 MiB per plugin. |
| `http_request` | `(req_ptr, req_len, out_ptr, out_cap) -> i32` | Exact host in `http_outbound` | **HTTPS-only**, exact host allowlist (no wildcards), DNS-pinned anti-SSRF (blocks loopback, RFC1918, CGNAT, link-local, metadata, IPv6-mapped/NAT64/6to4/Teredo), max 2 allowlisted redirects, timeout `<= 5s`, request body `<= 64 KiB`, response body `<= 256 KiB`, max **3 calls/invoke**. Returns `>=0` bytes of JSON `PluginHttpResponse { status, body }`, `-1` denied/SSRF, `-2` network error, `-3` bad request, `-4` cap/buffer exceeded. |

---

## 2. Complete Hook Registry (All 21 Extension Points)

### 2.1 Filter Hooks (`kind = "hook"`)

| Hook Name | Trigger Point | Input `payload` | Expected Output `payload` | Security Enforcement |
| :--- | :--- | :--- | :--- | :--- |
| `filter:seo.meta` | Public SSR `<head>` | `SeoMetaPayload { title, description, canonicalUrl, ogImage, robots, extraMeta, jsonLd }` | Modified `SeoMetaPayload` | Auto-escaped by MiniJinja; `jsonLd` serialized via `serde_json`. |
| `filter:content.render` | Public entry SSR after block rendering | `ContentRenderFilterPayload { entryId, contentType, slug, html }` | `ContentRenderFilterPayload` | Output HTML is **always** re-sanitized via `ammonia::clean`. |
| `filter:entry.before_save` | Create & update content entry | `{ mode, contentTypeSlug, slug, locale, title, excerpt, fields, status }` | `{ excerpt?, fields? }` or `ok: false` to reject save | Rejected with HTTP `400` if `ok: false`. |
| `filter:menu.items` | Header & footer menu render | `{ location, locale, items: MenuItem[] }` | `{ items: MenuItem[] }` | Re-validated through `validate_menu_items` (blocks `javascript:` / XSS URLs). |

### 2.2 Action Hooks (`kind = "hook"`, non-blocking lifecycle events)

| Hook Name | Trigger Point | Input `payload` |
| :--- | :--- | :--- |
| `action:entry.created` | Entry created via Admin API | `{ id, contentTypeSlug, slug, locale, status, title }` |
| `action:entry.updated` | Entry updated via Admin API | `{ id, contentTypeSlug, slug, locale, status, title }` |
| `action:entry.published` | Entry published (manual or scheduled) | `{ id, contentTypeSlug, slug, locale, title }` |
| `action:entry.deleted` | Entry deleted | `{ id, contentTypeSlug, slug, locale }` |
| `action:contact.submitted` | Public contact form submission | `{ id, name, email, subject, message }` |
| `action:order.created` | Shop order created | `{ orderId, orderNumber, totalAmount, paymentMethod, customerEmail }` |
| `action:order.status_changed` | Shop order status updated | `{ orderId, orderNumber, previousStatus, status, paymentStatus }` |
| `action:media.uploaded` | Media file processed & stored | `{ id, filename, mimeType, sizeBytes, url }` |
| `action:theme.activated` | Active theme switched | `{ slug, previousSlug, name }` |

### 2.3 Shop Payment (`kind = "payment"`) & Shipping (`kind = "shipping"`) Hooks

| Hook Name (`kind`) | Trigger Point | Input `payload` | Expected Output `payload` | Fault Policy |
| :--- | :--- | :--- | :--- | :--- |
| `payment:charge` (`payment`) | Public Shop checkout (`paymentMethod = "plugin:<slug>"`) | `PaymentChargeRequest { orderNumber, amount, currency, customerName, customerEmail, customerPhone }` | `PaymentChargeResponse { approved, paymentStatus, reference, message, devOnly }` | **Fail-open for core methods**: COD & VietQR always available. Declined/trapping plugin restores stock & single-use coupon and leaves cart intact. |
| `payment:verify` (`payment`) | Admin `POST /api/v1/shop/orders/{id}/verify-payment` | `PaymentVerifyRequest { orderNumber, reference, amount, currency }` | `PaymentVerifyResponse { verified, paymentStatus, reference, message }` | Updates `orders.payment_status` to `paid` when verified. |
| `payment:refund` (`payment`) | Admin `POST /api/v1/shop/orders/{id}/refund` | `PaymentRefundRequest { orderNumber, reference, amount, currency, reason }` | `PaymentRefundResponse { refunded, paymentStatus, refundReference, message }` | Transitions order to `refunded` / `cancelled` when refunded. |
| `shipping:quote` (`shipping`) | `POST /api/v1/public/shop/shipping-quotes` & checkout | `ShippingQuoteRequest { destinationAddress, province, district, subtotalAmount, currency, itemsCount, weightGrams }` | `ShippingQuoteResponse { quotes: [{ serviceCode, label, feeAmount, estimatedDays }] }` | **Fail-open**: failing plugin skipped (falls back to built-in Shop shipping fee); increments circuit breaker. `feeAmount` clamped to `>= 0` integer. |
| `shipping:create_shipment` (`shipping`) | Checkout when carrier selected | `ShipmentCreateRequest { orderNumber, serviceCode, recipientName, recipientPhone, destinationAddress, province, codAmount, totalAmount, currency }` | `ShipmentCreateResponse { trackingCode, carrierStatus, labelUrl }` | Stores `shipping_provider`, `shipping_service`, `shipping_tracking_code` on order; failures never roll back a paid order. |

### 2.4 Structural & UI Extension Points

| Extension Point | `plugin.toml` Key | `PluginInvokeRequest` (`kind` / `name`) | Endpoint / Integration |
| :--- | :--- | :--- | :--- |
| **Public Route** | `permissions.routes` | `kind = "route"`, `name = "/ext/<slug>/..."` | `GET`/`POST /ext/{slug}/{*subpath}` (Same-Origin enforced on `POST`; HTML output sanitized via `ammonia`). |
| **REST API Route** | `[[permissions.api_routes]]` | `kind = "api"`, `name = "/api/v1/ext/<slug>/..."` | `GET\|POST\|PUT\|PATCH\|DELETE /api/v1/ext/{slug}/{*subpath}`. Supports `auth = "public"`, `"authenticated"`, or `"permission:<perm>"`. |
| **Rich Block** | `[[permissions.block_defs]]` | `kind = "block"`, `name = "<block_key>"` | Structured `props_schema` rendered in Block Editor; SSR output `{ html }` sanitized via `ammonia`. |
| **Custom Field Type** | `[[permissions.field_types]]` | `kind = "field_type"`, `name = "<field_key>:validate"` | Registered as `custom:<slug>:<field_key>` in Content Types; validates/normalizes field value on entry save (`FieldValidateResponse`). |
| **Content Types** | `[[permissions.content_types]]` | *(declarative)* | Auto-registered idempotently in `content_types` on plugin approval. |
| **Dashboard Widget** | `[[permissions.dashboard_widgets]]` | `kind = "dashboard_widget"`, `name = "<widget_key>"` | Rendered on Admin Dashboard via `GET /api/v1/plugins/widgets` (`DashboardWidgetPayload`: `metric`, `list`, `status`, `bars`). |
| **Admin Page** | `[[permissions.admin_pages]]` | `kind = "admin_page"`, `name = "<page_slug>"` | Default `ui_mode = "schema"` (`AdminUiDocument`). Optional `ui_mode = "sandbox_iframe"` (see Section 3). Uses `required_permission`. |
| **Cron Job** | `[[permissions.cron_jobs]]` | `kind = "cron"`, `name = "<job_name>"` | Interval `60..=86400` seconds. Tracked in `plugin_cron_runs`, run by background scheduler & manual `POST /api/v1/plugins/{slug}/cron/{job}/run`. |

---

## 3. Admin UI Contracts (Zero-JS Schema & Sandboxed Iframe)

### 3.1 Zero-JS Declarative Schema UI (`ui_mode = "schema"`, Default)

When the Admin opens or submits a form on `/api/v1/plugins/{slug}/admin-pages/{page}`, the host invokes the plugin with `kind = "admin_page"`, `name = "<page>"`, and `payload = { "method": "GET"|"POST", "page": "<page>", "actor": "<username>", "data": <request_body> }`. The plugin returns an `AdminUiDocument`:

```json
{
  "title": "Shipping Rates",
  "subtitle": "Manage domestic delivery fees",
  "components": [
    { "type": "alert", "level": "info", "message": "All rates are integer VND." },
    {
      "type": "stats",
      "items": [
        { "label": "Shipments Today", "value": "14", "hint": "VietShip" }
      ]
    },
    {
      "type": "keyValue",
      "title": "Carrier Configuration",
      "items": [{ "key": "Mode", "value": "Domestic" }]
    },
    {
      "type": "table",
      "title": "Service Tiers",
      "headers": ["Code", "Service", "Fee (VND)"],
      "rows": [["standard", "Standard 2-3d", "30000"]]
    },
    {
      "type": "form",
      "action": "save_rates",
      "submitLabel": "Save Rates",
      "fields": [
        { "key": "base_fee", "label": "Base Fee (VND)", "kind": "text", "defaultValue": "30000", "required": true }
      ]
    }
  ]
}
```

### 3.2 Sandboxed Iframe Admin UI (`ui_mode = "sandbox_iframe"`, Opt-In)

Requires **both** `admin_iframe = true` in `plugin.toml` AND explicit Administrator approval.

1. Static files under `admin_ui/` are served at `/api/v1/plugins/{slug}/iframe/{*asset}` with:
   - `Content-Security-Policy: default-src 'self'; script-src 'self' 'unsafe-inline'; style-src 'self' 'unsafe-inline'; img-src 'self' data:; connect-src 'none'; frame-ancestors 'self'`
   - `X-Frame-Options: SAMEORIGIN`
2. The Admin UI mounts `<iframe sandbox="allow-scripts">` (**strictly WITHOUT `allow-same-origin`** — opaque origin, zero access to Admin cookies, `localStorage`, DOM, or CSRF token).
3. On load, the parent sends `{ type: "ferrous:init", nonce: "<64-hex>", pluginSlug: "<slug>" }`.
4. To call its own plugin API, the iframe sends:
   ```js
   window.parent.postMessage({
     type: "ferrous:api",
     nonce: initNonce,
     id: "req-1",
     method: "GET",
     path: "/api/v1/ext/<slug>/status",
     body: null
   }, "*");
   ```
5. The Admin host verifies the `nonce` and strictly rejects any `path` outside `/api/v1/ext/<slug>/`, proxies the request with the Admin's session, and replies `{ type: "ferrous:api:response", nonce, id, status, data }`.
