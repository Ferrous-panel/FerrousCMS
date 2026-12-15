use axum::extract::{Path, Query, State};
use axum::http::{header, HeaderValue};
use axum::response::{Html, IntoResponse, Response};
use chrono::Utc;
use ferrous_cms_api::error::ApiError;
use ferrous_cms_core::error::CoreError;
use ferrous_cms_core::ferrous_cms_mod_news::{
    render_rss_xml, render_sitemap_xml, RssChannel, RssItem, SitemapUrl,
};
use ferrous_cms_core::ferrous_cms_mod_shop::format_money_int;
use ferrous_cms_core::i18n::{t, Locale};
use ferrous_cms_core::AppContext;
use ferrous_cms_theme::{
    build_sandboxed_env, load_theme, render_sandboxed, resolve_effective_values,
};
use serde::Deserialize;
use serde_json::json;

#[derive(Debug, Deserialize)]
pub struct NewsQuery {
    pub lang: Option<String>,
    pub category: Option<String>,
    pub tag: Option<String>,
    pub author: Option<String>,
    pub q: Option<String>,
    pub featured: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct LocaleTagQuery {
    pub lang: Option<String>,
    pub tag: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct SimpleLangQuery {
    pub lang: Option<String>,
}

const MODULE_BASE_SHELL: &str = r#"<!doctype html>
<html lang="{{ lang }}">
<head>
  <meta charset="utf-8" />
  <meta name="viewport" content="width=device-width, initial-scale=1" />
  <title>{{ page_title }}</title>
  <meta name="description" content="{{ page_description }}" />
  <link rel="canonical" href="{{ canonical_url }}" />
  <link rel="stylesheet" href="/themes/{{ theme_slug }}/assets/theme.css" />
  <link rel="stylesheet" href="/themes/{{ theme_slug }}/tokens.css" />
  <style>
    .fcm-wrap { max-width: var(--fc-container, 1160px); margin: 0 auto; padding: 36px 24px 72px; }
    .fcm-top { border-bottom: 1px solid var(--fc-border); background: var(--fc-surface); }
    .fcm-top-in { max-width: var(--fc-container, 1160px); margin: 0 auto; padding: 14px 24px; display: flex; justify-content: space-between; align-items: center; gap: 14px; flex-wrap: wrap; }
    .fcm-nav { display: flex; gap: 16px; flex-wrap: wrap; align-items: center; }
    .fcm-nav a { color: var(--fc-ink); text-decoration: none; font-size: 0.88rem; font-weight: 600; }
    .fcm-nav a:hover { color: var(--fc-accent); }
    .fcm-grid { display: grid; grid-template-columns: repeat(auto-fit, minmax(260px, 1fr)); gap: 20px; margin-top: 24px; }
    .fcm-card { background: var(--fc-surface); border: 1px solid var(--fc-border); border-radius: 12px; padding: 22px; display: flex; flex-direction: column; gap: 10px; }
    .fcm-card h2, .fcm-card h3 { margin: 0; font-size: 1.15rem; }
    .fcm-card h2 a, .fcm-card h3 a { color: var(--fc-ink); text-decoration: none; }
    .fcm-card h2 a:hover, .fcm-card h3 a:hover { color: var(--fc-accent); }
    .fcm-muted { color: var(--fc-muted); font-size: 0.9rem; margin: 0; }
    .fcm-pill { display: inline-block; font-size: 0.74rem; font-weight: 700; text-transform: uppercase; letter-spacing: 0.06em; color: var(--fc-accent); border: 1px solid var(--fc-border); padding: 3px 9px; border-radius: 999px; text-decoration: none; }
    .fcm-btn { display: inline-flex; align-items: center; justify-content: center; gap: 6px; padding: 9px 16px; border-radius: 8px; border: 0; background: var(--fc-accent); color: var(--fc-accent-ink, #fff); font-weight: 700; font-size: 0.88rem; text-decoration: none; cursor: pointer; }
    .fcm-input { padding: 9px 12px; border-radius: 8px; border: 1px solid var(--fc-border); background: var(--fc-surface); color: var(--fc-ink); font-size: 0.9rem; }
    .fcm-metrics { display: grid; grid-template-columns: repeat(auto-fit, minmax(150px, 1fr)); gap: 14px; margin: 24px 0; }
    .fcm-metric { background: var(--fc-surface); border: 1px solid var(--fc-border); border-radius: 10px; padding: 16px; }
    .fcm-metric strong { display: block; font-size: 1.4rem; color: var(--fc-accent); }
    .fcm-shop-layout { display: grid; grid-template-columns: minmax(0, 2fr) minmax(280px, 1fr); gap: 28px; align-items: start; margin-top: 24px; }
    @media (max-width: 860px) { .fcm-shop-layout { grid-template-columns: 1fr; } }
    .fcm-cart-box { background: var(--fc-surface); border: 1px solid var(--fc-border); border-radius: 12px; padding: 20px; position: sticky; top: 20px; }
    .fcm-qr { margin-top: 14px; padding: 14px; background: #fff; color: #0f172a; border-radius: 10px; text-align: center; }
    .fcm-img { width: 100%; height: 190px; object-fit: cover; border-radius: 8px; display: block; }
  </style>
</head>
<body>
  <header class="fcm-top">
    <div class="fcm-top-in">
      <a href="/?lang={{ lang }}" style="font-weight:800;font-size:1.1rem;color:var(--fc-ink);text-decoration:none;">{{ site_title }}</a>
      <nav class="fcm-nav" aria-label="Module Navigation">
        <a href="/?lang={{ lang }}">{% if lang == "en" %}Home{% else %}Trang chủ{% endif %}</a>
        {% if has_news %}<a href="/news?lang={{ lang }}">{% if lang == "en" %}News{% else %}Tin tức{% endif %}</a>{% endif %}
        {% if has_shop %}<a href="/shop?lang={{ lang }}">{% if lang == "en" %}Shop{% else %}Cửa hàng{% endif %}</a>{% endif %}
        {% if has_portfolio %}<a href="/portfolio?lang={{ lang }}">Portfolio</a>{% endif %}
        <a href="/?lang=vi">VI</a>
        <a href="/?lang=en">EN</a>
        <a class="fcm-btn" href="/admin">{{ lbl_admin }}</a>
      </nav>
    </div>
  </header>
  <main class="fcm-wrap">
    {% block body %}{% endblock %}
  </main>
  <script src="/themes/{{ theme_slug }}/assets/theme.js" defer></script>
  <script src="/static/modules.js" defer></script>
</body>
</html>
"#;

const NEWS_HUB_TPL: &str = r#"{% extends "shell.html" %}
{% block body %}
  <div style="display:flex;justify-content:space-between;align-items:end;flex-wrap:wrap;gap:14px;">
    <div>
      <span class="fcm-pill">NEWS · RSS & SITEMAP</span>
      <h1 style="margin:8px 0 4px;">{% if lang == "en" %}News & Editorial{% else %}Tin tức & Bài viết{% endif %}</h1>
      <p class="fcm-muted">{{ site_tagline }}</p>
    </div>
    <div style="display:flex;gap:10px;">
      <a class="fcm-pill" href="/rss.xml">RSS 2.0</a>
      <a class="fcm-pill" href="/sitemap.xml">Sitemap</a>
    </div>
  </div>

  <form method="get" action="/news" style="display:flex;gap:10px;flex-wrap:wrap;margin-top:20px;">
    <input type="hidden" name="lang" value="{{ lang }}" />
    <input class="fcm-input" style="flex:1;min-width:220px;" type="search" name="q" value="{{ search_q }}" placeholder="{% if lang == 'en' %}Search articles…{% else %}Tìm kiếm bài viết…{% endif %}" />
    <button type="submit" class="fcm-btn">{% if lang == "en" %}Search{% else %}Tìm kiếm{% endif %}</button>
  </form>

  {% if terms | length > 0 %}
  <div style="display:flex;gap:8px;flex-wrap:wrap;margin-top:16px;">
    <a class="fcm-pill" href="/news?lang={{ lang }}">{% if lang == "en" %}All{% else %}Tất cả{% endif %}</a>
    <a class="fcm-pill" href="/news?lang={{ lang }}&featured=1">{% if lang == "en" %}Featured{% else %}Nổi bật{% endif %}</a>
    {% for tm in terms %}
      <a class="fcm-pill" href="/news?lang={{ lang }}&category={{ tm.slug }}">{{ tm.name }}</a>
    {% endfor %}
  </div>
  {% endif %}

  <div class="fcm-grid">
    {% for card in cards %}
      <article class="fcm-card">
        <div style="display:flex;justify-content:space-between;gap:8px;">
          <span class="fcm-pill">{% if card.isFeatured %}{% if lang == "en" %}Featured{% else %}Nổi bật{% endif %}{% else %}Post{% endif %}</span>
          <a class="fcm-muted" href="/authors/{{ card.authorUsername }}?lang={{ lang }}">@{{ card.authorDisplayName }}</a>
        </div>
        <h2><a href="/p/post/{{ card.slug }}?lang={{ card.locale }}">{{ card.title }}</a></h2>
        {% if card.excerpt %}<p class="fcm-muted">{{ card.excerpt }}</p>{% endif %}
      </article>
    {% else %}
      <p class="fcm-muted">{% if lang == "en" %}No matching stories published yet.{% else %}Chưa có bài viết phù hợp nào được xuất bản.{% endif %}</p>
    {% endfor %}
  </div>
{% endblock %}
"#;

const AUTHOR_PAGE_TPL: &str = r#"{% extends "shell.html" %}
{% block body %}
  <section class="fcm-card" style="margin-bottom:24px;">
    <span class="fcm-pill">{% if lang == "en" %}Author Profile{% else %}Hồ sơ tác giả{% endif %}</span>
    <h1 style="margin:6px 0;">{{ author.displayName }}</h1>
    <p class="fcm-muted">@{{ author.username }}{% if author.bio %} — {{ author.bio }}{% endif %}</p>
  </section>
  <div class="fcm-grid">
    {% for card in cards %}
      <article class="fcm-card">
        <h2><a href="/p/post/{{ card.slug }}?lang={{ card.locale }}">{{ card.title }}</a></h2>
        {% if card.excerpt %}<p class="fcm-muted">{{ card.excerpt }}</p>{% endif %}
      </article>
    {% endfor %}
  </div>
{% endblock %}
"#;

const SHOP_LIST_TPL: &str = r#"{% extends "shell.html" %}
{% block body %}
  <span class="fcm-pill">SHOP · {{ currency }} · COD & VIETQR</span>
  <h1 style="margin:8px 0 4px;">{% if lang == "en" %}Online Storefront{% else %}Cửa hàng trực tuyến{% endif %}</h1>
  <p class="fcm-muted">{% if lang == "en" %}All prices and totals are computed strictly on the Rust server using integer currency.{% else %}Giá, mã giảm giá và tổng đơn hàng luôn được tính bằng số nguyên chính xác trên máy chủ Rust.{% endif %}</p>

  <div class="fcm-shop-layout">
    <div class="fcm-grid" style="margin-top:0;">
      {% for p in products %}
        <article class="fcm-card">
          {% if p.featuredImageUrl %}<img class="fcm-img" src="{{ p.featuredImageUrl }}" alt="{{ p.title }}" loading="lazy" />{% endif %}
          <h2><a href="/shop/{{ p.slug }}?lang={{ lang }}">{{ p.title }}</a></h2>
          {% if p.summary %}<p class="fcm-muted">{{ p.summary }}</p>{% endif %}
          <strong style="font-size:1.05rem;color:var(--fc-accent);">{{ p.priceFormatted }}</strong>
          <div style="display:flex;flex-direction:column;gap:8px;margin-top:auto;">
            {% for v in p.variants %}
              {% if v.isActive %}
              <div style="display:flex;justify-content:space-between;align-items:center;gap:8px;font-size:0.84rem;border-top:1px solid var(--fc-border);padding-top:8px;">
                <span>{{ v.title }} ({{ v.stockQty }})</span>
                <button type="button" class="fcm-btn" data-fc-add-variant="{{ v.id }}" {% if v.stockQty <= 0 %}disabled{% endif %}>
                  {% if v.stockQty <= 0 %}{% if lang == "en" %}Sold out{% else %}Hết hàng{% endif %}{% else %}+ {% if lang == "en" %}Add{% else %}Thêm{% endif %}{% endif %}
                </button>
              </div>
              {% endif %}
            {% endfor %}
          </div>
        </article>
      {% else %}
        <p class="fcm-muted">{% if lang == "en" %}No active products yet.{% else %}Chưa có sản phẩm đang bán.{% endif %}</p>
      {% endfor %}
    </div>

    <aside class="fcm-cart-box" id="fc-shop-cart" data-currency="{{ currency }}">
      <h2 style="margin:0 0 12px;font-size:1.1rem;">{% if lang == "en" %}Cart & Checkout{% else %}Giỏ hàng & Thanh toán{% endif %}</h2>
      <div id="fc-cart-items" class="fcm-muted">{% if lang == "en" %}Loading cart…{% else %}Đang tải giỏ hàng…{% endif %}</div>
      <div id="fc-cart-totals" style="margin-top:12px;border-top:1px solid var(--fc-border);padding-top:10px;font-size:0.9rem;"></div>

      <form id="fc-coupon-form" style="display:flex;gap:6px;margin-top:12px;">
        <input class="fcm-input" style="flex:1;min-width:0;" name="code" placeholder="{% if lang == 'en' %}Coupon code{% else %}Mã giảm giá{% endif %}" />
        <button type="submit" class="fcm-btn">{% if lang == "en" %}Apply{% else %}Áp dụng{% endif %}</button>
      </form>

      <form id="fc-checkout-form" style="display:flex;flex-direction:column;gap:8px;margin-top:16px;border-top:1px solid var(--fc-border);padding-top:14px;">
        <input class="fcm-input" required name="customerName" placeholder="{% if lang == 'en' %}Full name{% else %}Họ và tên{% endif %}" />
        <input class="fcm-input" required name="customerPhone" placeholder="{% if lang == 'en' %}Phone number{% else %}Số điện thoại{% endif %}" />
        <input class="fcm-input" name="customerEmail" type="email" placeholder="Email" />
        <input class="fcm-input" required name="shippingAddress" placeholder="{% if lang == 'en' %}Shipping address{% else %}Địa chỉ giao hàng{% endif %}" />
        <select class="fcm-input" name="paymentMethod">
          {% if cod_enabled %}<option value="cod">{% if lang == "en" %}Cash on Delivery (COD){% else %}Thanh toán khi nhận hàng (COD){% endif %}</option>{% endif %}
          {% if vietqr_enabled %}<option value="vietqr">{% if lang == "en" %}VietQR Bank Transfer{% else %}Chuyển khoản VietQR{% endif %}</option>{% endif %}
          {% for gw in plugin_gateways %}
            <option value="plugin:{{ gw.slug }}">{{ gw.name }}{% if gw.devOnly %} [DEV ONLY]{% endif %}</option>
          {% endfor %}
        </select>
        <button type="submit" class="fcm-btn">{% if lang == "en" %}Place Order{% else %}Đặt hàng ngay{% endif %}</button>
      </form>
      <div id="fc-checkout-result" style="margin-top:12px;"></div>
    </aside>
  </div>
{% endblock %}
"#;

const SHOP_DETAIL_TPL: &str = r#"{% extends "shell.html" %}
{% block body %}
  <a class="fcm-pill" href="/shop?lang={{ lang }}">← {% if lang == "en" %}Back to Shop{% else %}Quay lại cửa hàng{% endif %}</a>
  <div class="fcm-shop-layout">
    <article class="fcm-card">
      {% if product.featuredImageUrl %}<img class="fcm-img" style="height:320px;" src="{{ product.featuredImageUrl }}" alt="{{ product.title }}" />{% endif %}
      <h1 style="margin:8px 0 4px;">{{ product.title }}</h1>
      {% if product.summary %}<p class="fcm-muted">{{ product.summary }}</p>{% endif %}
      <div style="display:flex;flex-direction:column;gap:10px;margin-top:12px;">
        {% for v in product.variants %}
          {% if v.isActive %}
            <div style="display:flex;justify-content:space-between;align-items:center;padding:12px;border:1px solid var(--fc-border);border-radius:10px;">
              <div>
                <strong>{{ v.title }}</strong> <span class="fcm-muted">({{ v.sku }})</span>
                <div style="color:var(--fc-accent);font-weight:700;">{{ v.priceFormatted }} · {% if lang == "en" %}Stock{% else %}Tồn kho{% endif %}: {{ v.stockQty }}</div>
              </div>
              <button type="button" class="fcm-btn" data-fc-add-variant="{{ v.id }}" {% if v.stockQty <= 0 %}disabled{% endif %}>
                + {% if lang == "en" %}Add to Cart{% else %}Thêm vào giỏ{% endif %}
              </button>
            </div>
          {% endif %}
        {% endfor %}
      </div>
    </article>

    <aside class="fcm-cart-box" id="fc-shop-cart" data-currency="{{ currency }}">
      <h2 style="margin:0 0 12px;font-size:1.1rem;">{% if lang == "en" %}Your Cart{% else %}Giỏ hàng{% endif %}</h2>
      <div id="fc-cart-items" class="fcm-muted">…</div>
      <div id="fc-cart-totals" style="margin-top:12px;border-top:1px solid var(--fc-border);padding-top:10px;font-size:0.9rem;"></div>
      <a class="fcm-btn" style="width:100%;margin-top:14px;" href="/shop?lang={{ lang }}">{% if lang == "en" %}Proceed to Checkout{% else %}Tới trang thanh toán{% endif %}</a>
    </aside>
  </div>
{% endblock %}
"#;

const PORTFOLIO_LIST_TPL: &str = r#"{% extends "shell.html" %}
{% block body %}
  <span class="fcm-pill">PORTFOLIO · SELECTED WORKS</span>
  <h1 style="margin:8px 0 4px;">{% if lang == "en" %}Projects & Case Studies{% else %}Dự án & Case Study{% endif %}</h1>
  <p class="fcm-muted">{{ site_tagline }}</p>

  <div class="fcm-grid">
    {% for proj in projects %}
      <article class="fcm-card">
        {% if proj.coverImageUrl %}<img class="fcm-img" src="{{ proj.coverImageUrl }}" alt="{{ proj.title }}" loading="lazy" />{% endif %}
        <div style="display:flex;justify-content:space-between;">
          <span class="fcm-pill">{{ proj.projectYear | default('CASE STUDY') }}</span>
          <span class="fcm-muted">{{ proj.clientName }}</span>
        </div>
        <h2><a href="/portfolio/{{ proj.slug }}?lang={{ proj.locale }}">{{ proj.title }}</a></h2>
        {% if proj.summary %}<p class="fcm-muted">{{ proj.summary }}</p>{% endif %}
        <div style="display:flex;gap:6px;flex-wrap:wrap;">
          {% for tg in proj.tags %}<a class="fcm-pill" href="/portfolio?lang={{ lang }}&tag={{ tg }}">{{ tg }}</a>{% endfor %}
        </div>
      </article>
    {% else %}
      <p class="fcm-muted">{% if lang == "en" %}No published projects yet.{% else %}Chưa có dự án nào được xuất bản.{% endif %}</p>
    {% endfor %}
  </div>
{% endblock %}
"#;

const PORTFOLIO_DETAIL_TPL: &str = r#"{% extends "shell.html" %}
{% block body %}
  <a class="fcm-pill" href="/portfolio?lang={{ lang }}">← {% if lang == "en" %}All Projects{% else %}Tất cả dự án{% endif %}</a>
  <article style="margin-top:20px;max-width:860px;">
    <p class="fcm-muted">{{ project.clientName }} · {{ project.projectYear }} · {{ project.roleSummary }}</p>
    <h1 style="margin:8px 0 12px;font-size:clamp(1.9rem,4vw,3rem);">{{ project.title }}</h1>
    {% if project.summary %}<p class="fcm-muted" style="font-size:1.08rem;">{{ project.summary }}</p>{% endif %}
    {% if project.liveUrl %}
      <p style="margin-top:14px;"><a class="fcm-btn" href="{{ project.liveUrl }}" target="_blank" rel="noopener noreferrer">{% if lang == "en" %}Visit Live Project ↗{% else %}Xem sản phẩm thực tế ↗{% endif %}</a></p>
    {% endif %}

    {% if project.metrics | length > 0 %}
    <div class="fcm-metrics">
      {% for m in project.metrics %}
        <div class="fcm-metric">
          <strong>{{ m.value }}</strong>
          <span class="fcm-muted">{{ m.label }}</span>
        </div>
      {% endfor %}
    </div>
    {% endif %}

    {% if project.gallery | length > 0 %}
    <div class="fcm-grid">
      {% for g in project.gallery %}
        <figure style="margin:0;">
          <picture>
            {% if g.avifUrl %}<source srcset="{{ g.avifUrl }}" type="image/avif" />{% endif %}
            {% if g.webpUrl %}<source srcset="{{ g.webpUrl }}" type="image/webp" />{% endif %}
            <img class="fcm-img" style="height:240px;" src="{{ g.url }}" alt="{{ g.caption | default(project.title) }}" loading="lazy" />
          </picture>
          {% if g.caption %}<figcaption class="fcm-muted" style="margin-top:6px;">{{ g.caption }}</figcaption>{% endif %}
        </figure>
      {% endfor %}
    </div>
    {% endif %}

    <div style="margin-top:28px;">
      {% for blk in project.blocks %}
        {% if blk.kind == "heading" %}<h2>{{ blk.data.text }}</h2>
        {% elif blk.kind == "paragraph" %}<p>{{ blk.data.text }}</p>
        {% elif blk.kind == "quote" %}<blockquote><p>{{ blk.data.text }}</p></blockquote>
        {% elif blk.kind == "html" %}<div>{{ blk.data.html | default('') | sanitize_html }}</div>
        {% endif %}
      {% endfor %}
    </div>
  </article>
{% endblock %}
"#;

const PUBLIC_MODULES_JS: &str = r#"(function () {
  // 1. Company Contact Form handler (honeypot + JSON POST to /api/v1/public/contact)
  document.querySelectorAll('form[data-fc-contact="1"]').forEach(function (form) {
    form.addEventListener('submit', function (ev) {
      ev.preventDefault();
      var fd = new FormData(form);
      var statusEl = form.querySelector('.fc-form-status');
      var payload = {
        name: String(fd.get('name') || ''),
        email: String(fd.get('email') || ''),
        phone: String(fd.get('phone') || ''),
        company: String(fd.get('company') || ''),
        subject: String(fd.get('subject') || ''),
        message: String(fd.get('message') || ''),
        website: String(fd.get('website') || ''),
        sourcePage: window.location.pathname
      };
      if (statusEl) statusEl.textContent = 'Sending…';
      fetch('/api/v1/public/contact', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json', 'Accept': 'application/json' },
        body: JSON.stringify(payload)
      })
        .then(function (r) { return r.json().then(function (j) { return { ok: r.ok, body: j }; }); })
        .then(function (res) {
          if (res.ok) {
            form.reset();
            if (statusEl) statusEl.textContent = res.body.message || 'Sent successfully.';
          } else {
            if (statusEl) statusEl.textContent = res.body.error || 'Submission failed.';
          }
        })
        .catch(function () {
          if (statusEl) statusEl.textContent = 'Network error.';
        });
    });
  });

  // 2. Shop Cart, Coupon & COD/VietQR Checkout (100% server-calculated i64 totals)
  var cartBox = document.getElementById('fc-shop-cart');
  if (!cartBox) return;

  var itemsEl = document.getElementById('fc-cart-items');
  var totalsEl = document.getElementById('fc-cart-totals');
  var resultEl = document.getElementById('fc-checkout-result');

  function fmtMoney(n, cur) {
    var s = Math.trunc(Number(n) || 0).toString().replace(/\B(?=(\d{3})+(?!\d))/g, '.');
    return (cur || 'VND') === 'VND' ? (s + ' ₫') : (s + ' ' + cur);
  }

  function renderCart(cart) {
    if (!itemsEl || !totalsEl) return;
    while (itemsEl.firstChild) itemsEl.removeChild(itemsEl.firstChild);
    while (totalsEl.firstChild) totalsEl.removeChild(totalsEl.firstChild);

    if (!cart.items || cart.items.length === 0) {
      itemsEl.textContent = 'Cart is empty.';
      return;
    }
    cart.items.forEach(function (it) {
      var row = document.createElement('div');
      row.style.cssText = 'display:flex;justify-content:space-between;align-items:center;gap:8px;margin-bottom:8px;font-size:0.86rem;';
      var lbl = document.createElement('span');
      lbl.textContent = it.productTitle + ' (' + it.variantTitle + ') × ' + it.quantity + ' — ' + fmtMoney(it.lineTotal, cart.currency);
      var rm = document.createElement('button');
      rm.type = 'button';
      rm.textContent = '×';
      rm.style.cssText = 'border:1px solid currentColor;background:transparent;cursor:pointer;padding:2px 7px;border-radius:6px;';
      rm.addEventListener('click', function () {
        fetch('/api/v1/public/shop/cart/items/' + encodeURIComponent(it.variantId), { method: 'DELETE' })
          .then(function (r) { return r.json(); })
          .then(renderCart);
      });
      row.appendChild(lbl);
      row.appendChild(rm);
      itemsEl.appendChild(row);
    });

    [
      ['Subtotal', fmtMoney(cart.subtotalAmount, cart.currency)],
      ['Discount', '-' + fmtMoney(cart.discountAmount, cart.currency)],
      ['Shipping', fmtMoney(cart.shippingAmount, cart.currency)],
      ['Total', fmtMoney(cart.totalAmount, cart.currency)]
    ].forEach(function (pair) {
      var p = document.createElement('div');
      p.style.cssText = 'display:flex;justify-content:space-between;margin-bottom:4px;';
      var k = document.createElement('span');
      k.textContent = pair[0];
      var v = document.createElement('strong');
      v.textContent = pair[1];
      p.appendChild(k);
      p.appendChild(v);
      totalsEl.appendChild(p);
    });
    if (cart.couponError) {
      var err = document.createElement('div');
      err.style.color = '#dc2626';
      err.textContent = cart.couponError;
      totalsEl.appendChild(err);
    }
  }

  function refreshCart() {
    fetch('/api/v1/public/shop/cart', { credentials: 'same-origin' })
      .then(function (r) { return r.json(); })
      .then(renderCart)
      .catch(function () {});
  }

  document.querySelectorAll('[data-fc-add-variant]').forEach(function (btn) {
    btn.addEventListener('click', function () {
      var vid = btn.getAttribute('data-fc-add-variant');
      fetch('/api/v1/public/shop/cart/items', {
        method: 'POST',
        credentials: 'same-origin',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ variantId: vid, quantity: 1 })
      })
        .then(function (r) { return r.json(); })
        .then(function (data) {
          if (data.error && resultEl) resultEl.textContent = data.error;
          else renderCart(data);
        });
    });
  });

  var couponForm = document.getElementById('fc-coupon-form');
  if (couponForm) {
    couponForm.addEventListener('submit', function (ev) {
      ev.preventDefault();
      var code = String(new FormData(couponForm).get('code') || '');
      fetch('/api/v1/public/shop/cart/coupon', {
        method: 'POST',
        credentials: 'same-origin',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ code: code || null })
      })
        .then(function (r) { return r.json(); })
        .then(function (data) {
          if (data.error && resultEl) resultEl.textContent = data.error;
          else renderCart(data);
        });
    });
  }

  var checkoutForm = document.getElementById('fc-checkout-form');
  if (checkoutForm) {
    checkoutForm.addEventListener('submit', function (ev) {
      ev.preventDefault();
      var fd = new FormData(checkoutForm);
      fetch('/api/v1/public/shop/checkout', {
        method: 'POST',
        credentials: 'same-origin',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({
          customerName: String(fd.get('customerName') || ''),
          customerPhone: String(fd.get('customerPhone') || ''),
          customerEmail: String(fd.get('customerEmail') || ''),
          shippingAddress: String(fd.get('shippingAddress') || ''),
          paymentMethod: String(fd.get('paymentMethod') || 'cod')
        })
      })
        .then(function (r) { return r.json().then(function (j) { return { ok: r.ok, body: j }; }); })
        .then(function (res) {
          if (!resultEl) return;
          while (resultEl.firstChild) resultEl.removeChild(resultEl.firstChild);
          if (!res.ok) {
            resultEl.textContent = res.body.error || 'Checkout failed.';
            return;
          }
          var msg = document.createElement('div');
          msg.textContent = 'Order ' + res.body.orderNumber + ' created! Total: ' + fmtMoney(res.body.totalAmount, res.body.currency);
          resultEl.appendChild(msg);
          if (res.body.vietqrSvg) {
            var qrWrap = document.createElement('div');
            qrWrap.className = 'fcm-qr';
            var doc = new DOMParser().parseFromString(res.body.vietqrSvg, 'image/svg+xml');
            if (doc && doc.documentElement && doc.documentElement.tagName.toLowerCase() === 'svg') {
              qrWrap.appendChild(document.importNode(doc.documentElement, true));
            }
            var ref = document.createElement('div');
            ref.style.fontSize = '0.8rem';
            ref.textContent = 'Transfer reference: ' + (res.body.vietqrReference || '');
            qrWrap.appendChild(ref);
            resultEl.appendChild(qrWrap);
          }
          checkoutForm.reset();
          refreshCart();
        });
    });
  }

  refreshCart();
})();
"#;

async fn base_shell_context(
    ctx: &AppContext,
    locale: Locale,
    page_title: String,
    page_description: String,
    canonical_path: &str,
) -> Result<(serde_json::Value, Vec<String>), ApiError> {
    let settings = ctx.db.get_site_settings(&ctx.config.public_url).await?;
    let data_dir = ctx.config.data_dir.clone();
    let slug = settings.active_theme.clone();
    let loaded = tokio::task::spawn_blocking(move || {
        load_theme(&data_dir, &slug).or_else(|_| load_theme(&data_dir, "ferrous-press"))
    })
    .await
    .map_err(|_| CoreError::Internal("load theme failed".into()))?
    .map_err(|e| CoreError::Internal(e.to_string()))?;
    let saved = ctx
        .db
        .get_theme_customizer_values(&loaded.manifest.slug)
        .await
        .unwrap_or_default();
    let theme_vals = resolve_effective_values(&loaded.effective_customizer, &saved, None);
    let mods = settings.active_modules.clone();
    let val = json!({
        "lang": locale.as_str(),
        "site_title": settings.site_title,
        "site_tagline": settings.site_tagline,
        "page_title": page_title,
        "page_description": page_description,
        "canonical_url": format!("{}{}", settings.public_url.trim_end_matches('/'), canonical_path),
        "theme_slug": loaded.manifest.slug,
        "theme": theme_vals,
        "has_news": mods.iter().any(|m| m == "news"),
        "has_shop": mods.iter().any(|m| m == "shop"),
        "has_portfolio": mods.iter().any(|m| m == "portfolio"),
        "lbl_admin": t(locale, "site.admin_portal"),
    });
    Ok((val, mods))
}

fn render_module_page(
    tpl_name: &str,
    tpl_src: &str,
    ctx_val: serde_json::Value,
) -> Result<Html<String>, ApiError> {
    let mut env = build_sandboxed_env();
    env.add_template("shell.html", MODULE_BASE_SHELL)
        .map_err(|e| CoreError::Internal(e.to_string()))?;
    env.add_template(tpl_name, tpl_src)
        .map_err(|e| CoreError::Internal(e.to_string()))?;
    let html = render_sandboxed(&env, tpl_name, ctx_val)
        .map_err(|e| CoreError::Internal(e.to_string()))?;
    Ok(Html(html))
}

pub async fn get_public_modules_js() -> Response {
    (
        [
            (
                header::CONTENT_TYPE,
                HeaderValue::from_static("application/javascript; charset=utf-8"),
            ),
            (
                header::CACHE_CONTROL,
                HeaderValue::from_static("public, max-age=3600"),
            ),
        ],
        PUBLIC_MODULES_JS,
    )
        .into_response()
}

// ============================================================================
// News SSR: /news, /authors/{username}, /rss.xml, /sitemap.xml
// ============================================================================

pub async fn get_news_hub(
    State(ctx): State<AppContext>,
    Query(q): Query<NewsQuery>,
) -> Result<Html<String>, ApiError> {
    let settings = ctx.db.get_site_settings(&ctx.config.public_url).await?;
    let locale = Locale::parse(q.lang.as_deref().unwrap_or(&settings.default_locale));
    let (mut base, mods) = base_shell_context(
        &ctx,
        locale,
        format!("News — {}", settings.site_title),
        settings.site_tagline.clone(),
        "/news",
    )
    .await?;
    if !mods.iter().any(|m| m == "news") {
        return Err(ApiError::from(CoreError::NotFound(
            "news module is disabled".to_string(),
        )));
    }
    let term_filter = q.category.as_deref().or(q.tag.as_deref());
    let featured_only = matches!(q.featured.as_deref(), Some("1" | "true"));
    let cards = ctx
        .db
        .list_news_cards(
            Some(locale.as_str()),
            term_filter,
            q.author.as_deref(),
            q.q.as_deref(),
            featured_only,
            40,
        )
        .await?;
    let terms = ctx.db.list_terms(None, Some(locale.as_str())).await?;

    if let Some(obj) = base.as_object_mut() {
        obj.insert("cards".into(), json!(cards));
        obj.insert("terms".into(), json!(terms));
        obj.insert("search_q".into(), json!(q.q.unwrap_or_default()));
    }
    render_module_page("news.html", NEWS_HUB_TPL, base)
}

pub async fn get_author_page(
    State(ctx): State<AppContext>,
    Path(username): Path<String>,
    Query(q): Query<SimpleLangQuery>,
) -> Result<Html<String>, ApiError> {
    let settings = ctx.db.get_site_settings(&ctx.config.public_url).await?;
    if !settings.active_modules.iter().any(|m| m == "news") {
        return Err(ApiError::from(CoreError::NotFound(
            "news module is disabled".to_string(),
        )));
    }
    let locale = Locale::parse(q.lang.as_deref().unwrap_or(&settings.default_locale));
    let author = ctx
        .db
        .get_public_author_profile(&username)
        .await?
        .ok_or_else(|| ApiError::from(CoreError::NotFound("author not found".to_string())))?;
    let cards = ctx
        .db
        .list_news_cards(
            Some(locale.as_str()),
            None,
            Some(&author.username),
            None,
            false,
            40,
        )
        .await?;
    let (mut base, _) = base_shell_context(
        &ctx,
        locale,
        format!("{} — {}", author.display_name, settings.site_title),
        author.bio.clone(),
        &format!("/authors/{}", author.username),
    )
    .await?;
    if let Some(obj) = base.as_object_mut() {
        obj.insert("author".into(), json!(author));
        obj.insert("cards".into(), json!(cards));
    }
    render_module_page("author.html", AUTHOR_PAGE_TPL, base)
}

pub async fn get_rss_xml(
    State(ctx): State<AppContext>,
    Query(q): Query<SimpleLangQuery>,
) -> Result<Response, ApiError> {
    let settings = ctx.db.get_site_settings(&ctx.config.public_url).await?;
    if !settings.active_modules.iter().any(|m| m == "news") {
        return Err(ApiError::from(CoreError::NotFound(
            "news module is disabled".to_string(),
        )));
    }
    let locale = Locale::parse(q.lang.as_deref().unwrap_or(&settings.default_locale));
    let (entries, _) = ctx
        .db
        .list_entries(
            Some("post"),
            Some(locale.as_str()),
            Some("published"),
            None,
            50,
            0,
        )
        .await?;
    let base_url = settings.public_url.trim_end_matches('/');
    let channel = RssChannel {
        title: settings.site_title,
        link: base_url.to_string(),
        description: settings.site_tagline,
        language: locale.as_str().to_string(),
    };
    let items: Vec<RssItem> = entries
        .into_iter()
        .map(|e| {
            let url = format!("{base_url}/p/post/{}?lang={}", e.slug, e.locale);
            let dt = e.published_at.unwrap_or(e.updated_at);
            RssItem {
                title: e.title,
                link: url.clone(),
                guid: url,
                description: e.excerpt,
                pub_date_rfc2822: dt.to_rfc2822(),
            }
        })
        .collect();
    let xml = render_rss_xml(&channel, &items);
    let mut resp = Response::new(axum::body::Body::from(xml));
    resp.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/rss+xml; charset=utf-8"),
    );
    Ok(resp)
}

pub async fn get_sitemap_xml(State(ctx): State<AppContext>) -> Result<Response, ApiError> {
    let settings = ctx.db.get_site_settings(&ctx.config.public_url).await?;
    let base_url = settings.public_url.trim_end_matches('/');
    let today = Utc::now().format("%Y-%m-%d").to_string();
    let mut urls = vec![SitemapUrl {
        loc: format!("{base_url}/"),
        lastmod: today.clone(),
        changefreq: "daily",
        priority: "1.0",
    }];

    if settings.active_modules.iter().any(|m| m == "news") {
        urls.push(SitemapUrl {
            loc: format!("{base_url}/news"),
            lastmod: today.clone(),
            changefreq: "hourly",
            priority: "0.9",
        });
    }
    if settings.active_modules.iter().any(|m| m == "shop") {
        urls.push(SitemapUrl {
            loc: format!("{base_url}/shop"),
            lastmod: today.clone(),
            changefreq: "daily",
            priority: "0.9",
        });
        if let Ok(prods) = ctx.db.list_products(Some("active"), None).await {
            for p in prods {
                urls.push(SitemapUrl {
                    loc: format!("{base_url}/shop/{}", p.slug),
                    lastmod: p.updated_at.format("%Y-%m-%d").to_string(),
                    changefreq: "weekly",
                    priority: "0.8",
                });
            }
        }
    }
    if settings.active_modules.iter().any(|m| m == "portfolio") {
        urls.push(SitemapUrl {
            loc: format!("{base_url}/portfolio"),
            lastmod: today.clone(),
            changefreq: "weekly",
            priority: "0.8",
        });
        if let Ok(projs) = ctx
            .db
            .list_portfolio_projects(Some("published"), None, None)
            .await
        {
            for pr in projs {
                urls.push(SitemapUrl {
                    loc: format!("{base_url}/portfolio/{}?lang={}", pr.slug, pr.locale),
                    lastmod: pr.updated_at.format("%Y-%m-%d").to_string(),
                    changefreq: "monthly",
                    priority: "0.7",
                });
            }
        }
    }

    if let Ok((entries, _)) = ctx
        .db
        .list_entries(None, None, Some("published"), None, 500, 0)
        .await
    {
        for e in entries {
            if e.seo.no_index {
                continue;
            }
            urls.push(SitemapUrl {
                loc: format!(
                    "{base_url}/p/{}/{}?lang={}",
                    e.content_type_slug, e.slug, e.locale
                ),
                lastmod: e.updated_at.format("%Y-%m-%d").to_string(),
                changefreq: "weekly",
                priority: "0.7",
            });
        }
    }

    let xml = render_sitemap_xml(&urls);
    let mut resp = Response::new(axum::body::Body::from(xml));
    resp.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/xml; charset=utf-8"),
    );
    Ok(resp)
}

// ============================================================================
// Shop SSR: /shop, /shop/{slug}
// ============================================================================

pub async fn get_shop_catalog(
    State(ctx): State<AppContext>,
    Query(q): Query<SimpleLangQuery>,
) -> Result<Html<String>, ApiError> {
    let settings = ctx.db.get_site_settings(&ctx.config.public_url).await?;
    let locale = Locale::parse(q.lang.as_deref().unwrap_or(&settings.default_locale));
    let (mut base, mods) = base_shell_context(
        &ctx,
        locale,
        format!("Shop — {}", settings.site_title),
        settings.site_tagline.clone(),
        "/shop",
    )
    .await?;
    if !mods.iter().any(|m| m == "shop") {
        return Err(ApiError::from(CoreError::NotFound(
            "shop module is disabled".to_string(),
        )));
    }
    let shop_cfg = ctx.db.get_shop_config().await?;
    let raw_products = ctx.db.list_products(Some("active"), None).await?;
    let products_view: Vec<serde_json::Value> = raw_products
        .into_iter()
        .map(|p| {
            let mut v = json!(p);
            if let Some(obj) = v.as_object_mut() {
                obj.insert(
                    "priceFormatted".into(),
                    json!(format_money_int(p.min_price, &shop_cfg.currency)),
                );
            }
            v
        })
        .collect();

    let (_, gateways_raw) = ctx
        .list_active_plugin_capabilities()
        .await
        .unwrap_or_default();
    let plugin_gateways: Vec<serde_json::Value> = gateways_raw
        .into_iter()
        .map(|(slug, name, dev_only)| {
            json!({
                "slug": slug,
                "name": name,
                "devOnly": dev_only,
            })
        })
        .collect();

    if let Some(obj) = base.as_object_mut() {
        obj.insert("products".into(), json!(products_view));
        obj.insert("currency".into(), json!(shop_cfg.currency));
        obj.insert("cod_enabled".into(), json!(shop_cfg.cod_enabled));
        obj.insert("vietqr_enabled".into(), json!(shop_cfg.vietqr_enabled));
        obj.insert("plugin_gateways".into(), json!(plugin_gateways));
    }
    render_module_page("shop.html", SHOP_LIST_TPL, base)
}

pub async fn get_shop_product_detail(
    State(ctx): State<AppContext>,
    Path(slug): Path<String>,
    Query(q): Query<SimpleLangQuery>,
) -> Result<Html<String>, ApiError> {
    let settings = ctx.db.get_site_settings(&ctx.config.public_url).await?;
    if !settings.active_modules.iter().any(|m| m == "shop") {
        return Err(ApiError::from(CoreError::NotFound(
            "shop module is disabled".to_string(),
        )));
    }
    let locale = Locale::parse(q.lang.as_deref().unwrap_or(&settings.default_locale));
    let shop_cfg = ctx.db.get_shop_config().await?;
    let product = ctx
        .db
        .get_active_product_by_slug(&slug)
        .await?
        .ok_or_else(|| ApiError::from(CoreError::NotFound("product not found".to_string())))?;

    let (mut base, _) = base_shell_context(
        &ctx,
        locale,
        format!("{} — {}", product.title, settings.site_title),
        product.summary.clone(),
        &format!("/shop/{}", product.slug),
    )
    .await?;

    let variants_view: Vec<serde_json::Value> = product
        .variants
        .iter()
        .map(|var| {
            let mut vv = json!(var);
            if let Some(o) = vv.as_object_mut() {
                o.insert(
                    "priceFormatted".into(),
                    json!(format_money_int(var.price_amount, &shop_cfg.currency)),
                );
            }
            vv
        })
        .collect();
    let mut prod_val = json!(product);
    if let Some(o) = prod_val.as_object_mut() {
        o.insert("variants".into(), json!(variants_view));
    }

    if let Some(obj) = base.as_object_mut() {
        obj.insert("product".into(), prod_val);
        obj.insert("currency".into(), json!(shop_cfg.currency));
    }
    render_module_page("shop_detail.html", SHOP_DETAIL_TPL, base)
}

// ============================================================================
// Portfolio SSR: /portfolio, /portfolio/{slug}
// ============================================================================

pub async fn get_portfolio_index(
    State(ctx): State<AppContext>,
    Query(q): Query<LocaleTagQuery>,
) -> Result<Html<String>, ApiError> {
    let settings = ctx.db.get_site_settings(&ctx.config.public_url).await?;
    let locale = Locale::parse(q.lang.as_deref().unwrap_or(&settings.default_locale));
    let (mut base, mods) = base_shell_context(
        &ctx,
        locale,
        format!("Portfolio — {}", settings.site_title),
        settings.site_tagline.clone(),
        "/portfolio",
    )
    .await?;
    if !mods.iter().any(|m| m == "portfolio") {
        return Err(ApiError::from(CoreError::NotFound(
            "portfolio module is disabled".to_string(),
        )));
    }
    let projects = ctx
        .db
        .list_portfolio_projects(Some("published"), Some(locale.as_str()), q.tag.as_deref())
        .await?;
    if let Some(obj) = base.as_object_mut() {
        obj.insert("projects".into(), json!(projects));
    }
    render_module_page("portfolio.html", PORTFOLIO_LIST_TPL, base)
}

pub async fn get_portfolio_case_study(
    State(ctx): State<AppContext>,
    Path(slug): Path<String>,
    Query(q): Query<SimpleLangQuery>,
) -> Result<Html<String>, ApiError> {
    let settings = ctx.db.get_site_settings(&ctx.config.public_url).await?;
    if !settings.active_modules.iter().any(|m| m == "portfolio") {
        return Err(ApiError::from(CoreError::NotFound(
            "portfolio module is disabled".to_string(),
        )));
    }
    let locale = Locale::parse(q.lang.as_deref().unwrap_or(&settings.default_locale));
    let project = ctx
        .db
        .get_published_portfolio_project(&slug, locale.as_str())
        .await?
        .ok_or_else(|| ApiError::from(CoreError::NotFound("project not found".to_string())))?;

    let (mut base, _) = base_shell_context(
        &ctx,
        locale,
        format!("{} — {}", project.title, settings.site_title),
        project.summary.clone(),
        &format!("/portfolio/{}", project.slug),
    )
    .await?;
    if let Some(obj) = base.as_object_mut() {
        obj.insert("project".into(), json!(project));
    }
    render_module_page("portfolio_detail.html", PORTFOLIO_DETAIL_TPL, base)
}
