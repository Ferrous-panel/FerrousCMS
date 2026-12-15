# Site Modules Guide (`news`, `shop`, `company`, `portfolio`)

FerrousCMS ships with four independent, toggleable site modules. Each module can be enabled or disabled at any time in **Admin → Settings & Modules** (`PUT /api/v1/settings`). When a module is disabled, its public SSR pages and public mutation APIs strictly return `404 Not Found` so unused attack surface is closed automatically.

---

## 1. News & Editorial (`news`)

- **Public SSR Routes**:
  - `/news` — editorial index with full-text search (`?q=...`), category/tag term filtering (`?category=...` / `?tag=...`), featured stories filter (`?featured=1`), and multilingual switching (`?lang=vi|en`).
  - `/authors/{username}` — public author profile page listing bio and published articles.
  - `/rss.xml` — XML-escaped **RSS 2.0** feed (up to 50 latest published posts with RFC 2822 dates and canonical `<guid>`).
  - `/sitemap.xml` — dynamic **Sitemap XML** automatically aggregating active modules (News posts, Shop products, Portfolio projects).
- **Admin Workflow**: Manage posts, categories, tags, and the `isFeatured` flag in **Content & Blocks** and **Content Types & Tags**.

---

## 2. Online Shop (`shop`)

- **Integer Money Only (`i64`)**: All variant prices, cart subtotals, coupon discounts, shipping fees, and order totals are computed exclusively on the server using checked `i64` arithmetic (`ferrous_cms_mod_shop::calculate_order_totals`) — client-submitted totals are completely ignored.
- **Inventory & Oversell Protection**:
  - Adding to cart validates requested quantity against active variant stock (`409 Conflict` if exceeded).
  - Checkout runs inside a single database transaction (`BEGIN ... COMMIT`): decrements variant stock atomically (`WHERE stock_qty >= qty`), increments coupon `used_count` within `usage_limit`, persists immutable order line snapshots, and clears the cart.
  - Cancelling an order (`PUT /api/v1/shop/orders/{id}/status` with `orderStatus: "cancelled"`) automatically restores variant stock once (idempotent — re-cancelling does not double-restock).
- **Payment Methods**:
  - **COD (Cash on Delivery)** — configurable via Shop Settings.
  - **VietQR (EMVCo / NAPAS 247)** — builds standard EMVCo Merchant Presented Mode payloads (`A000000727`, BIN + account + exact integer amount + order reference + **CRC-16/CCITT-FALSE `0x1021`**) and renders a crisp **offline SVG QR code** on the server with zero third-party image/API calls.
  - External payment gateways (Stripe, VNPay, MoMo, etc.) are designed to plug in via the Phase 5 Wasmtime plugin system.
- **Public Routes**:
  - SSR Storefront: `/shop`, `/shop/{slug}`
  - Public Storefront API (cookie-backed `fcms_cart` + same-origin check + rate-limited checkout):
    - `GET /api/v1/public/shop/products`
    - `GET /api/v1/public/shop/cart`
    - `POST /api/v1/public/shop/cart/items`
    - `DELETE /api/v1/public/shop/cart/items/{variant_id}`
    - `POST /api/v1/public/shop/cart/coupon`
    - `POST /api/v1/public/shop/checkout`
- **Admin Routes** (`/api/v1/shop/*`): Shop configuration (currency, shipping fee, free-shipping threshold, COD & VietQR bank BIN/account), Products & Variants CRUD, Coupons CRUD (`fixed` / `percent` with min order, max cap, usage limit, expiry), and Orders management.
- **Webhook Event**: Emits `order.created` on every completed checkout.

---

## 3. Company & Landing Pages (`company`)

- **Composable Landing Blocks**: Four dedicated blocks in the Drag-and-Drop Block Editor rendered across all 4 built-in themes:
  - `services` — responsive service cards grid (`heading`, `items[{ title, description }]`).
  - `pricing` — pricing tiers comparison (`heading`, `tiers[{ name, price, features[], ctaLabel, ctaUrl }]`).
  - `faq` — accessible native `<details>`/`<summary>` accordion (`heading`, `items[{ question, answer }]`).
  - `contact_form` — live form (`data-fc-contact="1"`) wired via strict-CSP external `/static/modules.js` to `POST /api/v1/public/contact`.
- **Anti-Spam & Security**:
  - Invisible honeypot field (`website`): automated bots that fill it receive a silent `201 Created` without writing anything to the database.
  - Same-Origin enforcement + per-IP sliding-window rate limiter (`30 req / 10 min`).
- **Admin Inbox**: **Contact Leads** (`GET/PUT/DELETE /api/v1/company/leads`) supports filtering & status lifecycle (`new` → `read` → `replied` → `archived`).
- **Webhook Event**: Emits `lead.created` for each genuine visitor lead.

---

## 4. Portfolio (`portfolio`)

- **Public SSR Routes**:
  - `/portfolio` — showcase grid with tag filter (`?tag=...`) and locale support (`?lang=vi|en`).
  - `/portfolio/{slug}` — full case study page displaying client/year/role metadata, KPI metrics grid, responsive `<picture>` image gallery (AVIF/WebP/fallback), validated external live URL (`http://` / `https://` only), and rich Block Editor narrative.
- **Admin Management**: **Portfolio Projects** (`/api/v1/portfolio/projects`) with Media Library picker for cover & gallery images, dynamic KPI metrics rows, tags, and full Block Editor integration.
