use axum::extract::{Path, Query, State};
use axum::http::{header, HeaderValue, StatusCode};
use axum::middleware::from_fn_with_state;
use axum::response::{Html, IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use ferrous_cms_api::api_v1_router;
use ferrous_cms_api::error::ApiError;
use ferrous_cms_api::middleware::security_headers_middleware;
use ferrous_cms_core::cms_models::{EntryRecord, MenuItemNode};
use ferrous_cms_core::error::CoreError;
use ferrous_cms_core::i18n::{t, Locale};
use ferrous_cms_core::media::safe_resolve_media_path;
use ferrous_cms_core::models::{catalog_modules, CMS_VERSION};
use ferrous_cms_core::AppContext;
use ferrous_cms_theme::{build_sandboxed_env, render_sandboxed};
use rust_embed::RustEmbed;
use serde::Deserialize;
use serde_json::json;
use tower_http::compression::CompressionLayer;

#[derive(RustEmbed)]
#[folder = "../../admin-ui/dist"]
struct AdminUiAssets;

const PUBLIC_HOME_TEMPLATE: &str = r#"<!doctype html>
<html lang="{{ lang }}">
<head>
  <meta charset="utf-8" />
  <meta name="viewport" content="width=device-width, initial-scale=1" />
  <title>{{ page_title }}</title>
  <meta name="description" content="{{ page_description }}" />
  <link rel="canonical" href="{{ canonical_url }}" />
  <link rel="alternate" hreflang="vi" href="{{ public_url }}/?lang=vi" />
  <link rel="alternate" hreflang="en" href="{{ public_url }}/?lang=en" />
  <meta property="og:type" content="website" />
  <meta property="og:title" content="{{ page_title }}" />
  <meta property="og:description" content="{{ page_description }}" />
  <meta property="og:url" content="{{ canonical_url }}" />
  <link rel="stylesheet" href="/static/site.css" />
</head>
<body>
  <header class="fc-header">
    <div class="fc-container fc-header-inner">
      <a class="fc-brand" href="/?lang={{ lang }}">
        <span class="fc-mark" aria-hidden="true">FC</span>
        <span>{{ site_title }}</span>
      </a>
      <nav class="fc-nav" aria-label="Primary">
        {% for item in header_menu %}
          <a class="fc-link" href="{{ item.url }}"{% if item.openInNewTab %} target="_blank" rel="noopener noreferrer"{% endif %}>{{ item.label }}</a>
        {% endfor %}
        <a class="fc-link" href="/?lang=vi"{% if lang == "vi" %} aria-current="page"{% endif %}>VI</a>
        <a class="fc-link" href="/?lang=en"{% if lang == "en" %} aria-current="page"{% endif %}>EN</a>
        <button type="button" id="fc-theme-toggle" class="fc-btn-ghost">{{ lbl_dark_mode }}</button>
        <a class="fc-btn" href="/admin">{{ lbl_admin }}</a>
      </nav>
    </div>
  </header>

  <main class="fc-container fc-main">
    {% if not installed %}
      <section class="fc-hero fc-card">
        <p class="fc-kicker">FerrousCMS v{{ version }} · {{ db_driver }}</p>
        <h1>{{ lbl_not_installed_title }}</h1>
        <p class="fc-lead">{{ lbl_not_installed_desc }}</p>
        <div class="fc-actions">
          <a class="fc-btn fc-btn-lg" href="/admin">{{ lbl_open_setup }} →</a>
        </div>
      </section>
    {% else %}
      <section class="fc-hero">
        <p class="fc-kicker">{{ active_theme }} · FerrousCMS v{{ version }}</p>
        <h1>{{ site_title }}</h1>
        <p class="fc-lead">{{ site_tagline }}</p>
      </section>

      {% if recent_entries | length > 0 %}
      <section class="fc-section" aria-labelledby="recent-heading">
        <h2 id="recent-heading">{% if lang == "en" %}Latest Content{% else %}Nội dung mới nhất{% endif %}</h2>
        <div class="fc-grid">
          {% for entry in recent_entries %}
            <article class="fc-card">
              <span class="fc-badge">{{ entry.contentTypeSlug }}</span>
              <h3 style="margin-top:8px;">
                <a class="fc-entry-link" href="/p/{{ entry.contentTypeSlug }}/{{ entry.slug }}?lang={{ entry.locale }}">{{ entry.title }}</a>
              </h3>
              {% if entry.excerpt %}<p>{{ entry.excerpt }}</p>{% endif %}
            </article>
          {% endfor %}
        </div>
      </section>
      {% endif %}

      <section class="fc-section" aria-labelledby="modules-heading" style="margin-top:32px;">
        <h2 id="modules-heading">{{ lbl_active_modules }}</h2>
        <div class="fc-grid">
          {% for m in modules %}
            {% if m.enabled %}
              <article class="fc-card">
                <h3>{% if lang == "en" %}{{ m.nameEn }}{% else %}{{ m.nameVi }}{% endif %}</h3>
                <p>{% if lang == "en" %}{{ m.descriptionEn }}{% else %}{{ m.descriptionVi }}{% endif %}</p>
                <span class="fc-badge">{{ m.id }}</span>
              </article>
            {% endif %}
          {% endfor %}
        </div>
      </section>
    {% endif %}
  </main>

  <footer class="fc-footer">
    <div class="fc-container fc-footer-inner">
      <span>{{ lbl_powered_by }}</span>
      <div class="fc-nav">
        {% for item in footer_menu %}
          <a class="fc-link" href="{{ item.url }}"{% if item.openInNewTab %} target="_blank" rel="noopener noreferrer"{% endif %}>{{ item.label }}</a>
        {% endfor %}
        <a class="fc-link" href="/api/v1/docs">OpenAPI</a>
        <a class="fc-link" href="/healthz">healthz</a>
      </div>
    </div>
  </footer>
  <script src="/static/site.js" defer></script>
</body>
</html>
"#;

const PUBLIC_ENTRY_TEMPLATE: &str = r#"<!doctype html>
<html lang="{{ lang }}">
<head>
  <meta charset="utf-8" />
  <meta name="viewport" content="width=device-width, initial-scale=1" />
  <title>{{ page_title }}</title>
  <meta name="description" content="{{ page_description }}" />
  {% if is_preview or no_index %}<meta name="robots" content="noindex, nofollow" />{% endif %}
  <link rel="canonical" href="{{ canonical_url }}" />
  <meta property="og:type" content="article" />
  <meta property="og:title" content="{{ page_title }}" />
  <meta property="og:description" content="{{ page_description }}" />
  {% if og_image_url %}<meta property="og:image" content="{{ og_image_url }}" />{% endif %}
  <link rel="stylesheet" href="/static/site.css" />
</head>
<body>
  {% if is_preview %}
  <div class="fc-preview-banner">
    {% if lang == "en" %}
      PREVIEW MODE ({{ entry.status }}) — This tokenized preview link is temporary and excluded from search indexing.
    {% else %}
      CHẾ ĐỘ XEM TRƯỚC ({{ entry.status }}) — Liên kết xem trước tạm thời này không được lập chỉ mục công cụ tìm kiếm.
    {% endif %}
  </div>
  {% endif %}

  <header class="fc-header">
    <div class="fc-container fc-header-inner">
      <a class="fc-brand" href="/?lang={{ lang }}">
        <span class="fc-mark" aria-hidden="true">FC</span>
        <span>{{ site_title }}</span>
      </a>
      <nav class="fc-nav" aria-label="Primary">
        {% for item in header_menu %}
          <a class="fc-link" href="{{ item.url }}"{% if item.openInNewTab %} target="_blank" rel="noopener noreferrer"{% endif %}>{{ item.label }}</a>
        {% endfor %}
        <button type="button" id="fc-theme-toggle" class="fc-btn-ghost">{{ lbl_dark_mode }}</button>
        <a class="fc-btn" href="/admin">{{ lbl_admin }}</a>
      </nav>
    </div>
  </header>

  <main class="fc-container fc-main fc-prose">
    <article>
      <p class="fc-kicker">{{ entry.contentTypeSlug }} · {{ entry.locale }}</p>
      <h1 class="fc-article-title">{{ entry.title }}</h1>
      {% if entry.excerpt %}<p class="fc-lead" style="margin-bottom:28px;">{{ entry.excerpt }}</p>{% endif %}

      <div class="fc-blocks">
        {% for blk in entry.blocks %}
          {% if blk.kind == "heading" %}
            {% set lvl = blk.data.level | default(2) %}
            {% if lvl == 1 %}<h1>{{ blk.data.text }}</h1>
            {% elif lvl == 3 %}<h3>{{ blk.data.text }}</h3>
            {% elif lvl == 4 %}<h4>{{ blk.data.text }}</h4>
            {% else %}<h2>{{ blk.data.text }}</h2>{% endif %}
          {% elif blk.kind == "paragraph" %}
            <p>{{ blk.data.text }}</p>
          {% elif blk.kind == "quote" %}
            <blockquote class="fc-quote">
              <p>{{ blk.data.text }}</p>
              {% if blk.data.author %}<cite>— {{ blk.data.author }}</cite>{% endif %}
            </blockquote>
          {% elif blk.kind == "code" %}
            <pre class="fc-code"><code>{{ blk.data.code }}</code></pre>
          {% elif blk.kind == "list" %}
            {% if blk.data.ordered %}
              <ol>{% for it in blk.data.items %}<li>{{ it }}</li>{% endfor %}</ol>
            {% else %}
              <ul>{% for it in blk.data.items %}<li>{{ it }}</li>{% endfor %}</ul>
            {% endif %}
          {% elif blk.kind == "callout" %}
            <aside class="fc-callout">
              {% if blk.data.title %}<strong>{{ blk.data.title }}</strong>{% endif %}
              <p>{{ blk.data.text }}</p>
            </aside>
          {% elif blk.kind == "hero" %}
            <section class="fc-card fc-hero-block">
              <h2>{{ blk.data.headline }}</h2>
              {% if blk.data.subheadline %}<p>{{ blk.data.subheadline }}</p>{% endif %}
              {% if blk.data.ctaLabel and blk.data.ctaUrl %}
                <a class="fc-btn" href="{{ blk.data.ctaUrl }}">{{ blk.data.ctaLabel }}</a>
              {% endif %}
            </section>
          {% elif blk.kind == "cta" %}
            <section class="fc-card fc-cta-block">
              <h3>{{ blk.data.title }}</h3>
              {% if blk.data.description %}<p>{{ blk.data.description }}</p>{% endif %}
              {% if blk.data.buttonLabel and blk.data.buttonUrl %}
                <a class="fc-btn" href="{{ blk.data.buttonUrl }}">{{ blk.data.buttonLabel }}</a>
              {% endif %}
            </section>
          {% elif blk.kind == "image" %}
            <figure class="fc-figure">
              <picture>
                {% if blk.data.avifUrl %}<source srcset="{{ blk.data.avifUrl }}" type="image/avif" />{% endif %}
                {% if blk.data.webpUrl %}<source srcset="{{ blk.data.webpUrl }}" type="image/webp" />{% endif %}
                <img src="{{ blk.data.url }}" alt="{{ blk.data.alt | default('') }}" loading="lazy" />
              </picture>
              {% if blk.data.caption %}<figcaption>{{ blk.data.caption }}</figcaption>{% endif %}
            </figure>
          {% elif blk.kind == "html" %}
            <div class="fc-rich-html">{{ blk.data.html | default('') | sanitize_html }}</div>
          {% endif %}
        {% endfor %}
      </div>
    </article>
  </main>

  <footer class="fc-footer">
    <div class="fc-container fc-footer-inner">
      <span>{{ lbl_powered_by }}</span>
      <div class="fc-nav">
        {% for item in footer_menu %}
          <a class="fc-link" href="{{ item.url }}"{% if item.openInNewTab %} target="_blank" rel="noopener noreferrer"{% endif %}>{{ item.label }}</a>
        {% endfor %}
        <a class="fc-link" href="/?lang={{ lang }}">{% if lang == "en" %}Home{% else %}Trang chủ{% endif %}</a>
      </div>
    </div>
  </footer>
  <script src="/static/site.js" defer></script>
</body>
</html>
"#;

const PUBLIC_SITE_CSS: &str = r#":root {
  --fc-bg: #f8fafc;
  --fc-surface: #ffffff;
  --fc-border: #e2e8f0;
  --fc-ink: #0f172a;
  --fc-muted: #475569;
  --fc-accent: #ea580c;
  --fc-accent-ink: #ffffff;
  --fc-radius: 14px;
  --fc-font-sans: system-ui, -apple-system, BlinkMacSystemFont, "Segoe UI", Roboto, sans-serif;
  --fc-font-mono: ui-monospace, SFMono-Regular, Menlo, Monaco, Consolas, monospace;
}
@media (prefers-color-scheme: dark) {
  :root:not([data-theme="light"]) {
    --fc-bg: #0b1120;
    --fc-surface: #0f172a;
    --fc-border: #1e293b;
    --fc-ink: #f8fafc;
    --fc-muted: #94a3b8;
  }
}
:root[data-theme="dark"] {
  --fc-bg: #0b1120;
  --fc-surface: #0f172a;
  --fc-border: #1e293b;
  --fc-ink: #f8fafc;
  --fc-muted: #94a3b8;
}
* { box-sizing: border-box; }
body {
  margin: 0;
  font-family: var(--fc-font-sans);
  background: var(--fc-bg);
  color: var(--fc-ink);
  line-height: 1.65;
  min-height: 100vh;
  display: flex;
  flex-direction: column;
}
.fc-preview-banner { background: #78350f; color: #fef3c7; text-align: center; padding: 10px 16px; font-size: 0.85rem; font-weight: 600; }
.fc-container { width: 100%; max-width: 1080px; margin: 0 auto; padding: 0 20px; }
.fc-prose { max-width: 780px; }
.fc-header { border-bottom: 1px solid var(--fc-border); background: var(--fc-surface); }
.fc-header-inner { display: flex; align-items: center; justify-content: space-between; min-height: 64px; gap: 16px; flex-wrap: wrap; }
.fc-brand { display: inline-flex; align-items: center; gap: 10px; font-weight: 700; color: var(--fc-ink); text-decoration: none; font-size: 1.05rem; }
.fc-mark { display: inline-flex; align-items: center; justify-content: center; width: 32px; height: 32px; border-radius: 8px; background: var(--fc-accent); color: var(--fc-accent-ink); font-size: 0.85rem; font-weight: 800; }
.fc-nav { display: flex; align-items: center; gap: 12px; flex-wrap: wrap; }
.fc-link { color: var(--fc-muted); text-decoration: none; font-size: 0.875rem; font-weight: 600; }
.fc-link:hover, .fc-link[aria-current="page"] { color: var(--fc-accent); }
.fc-entry-link { color: var(--fc-ink); text-decoration: none; }
.fc-entry-link:hover { color: var(--fc-accent); }
.fc-btn { display: inline-flex; align-items: center; justify-content: center; padding: 8px 14px; border-radius: 10px; background: var(--fc-accent); color: var(--fc-accent-ink); text-decoration: none; font-size: 0.875rem; font-weight: 600; border: 0; cursor: pointer; }
.fc-btn-lg { padding: 12px 20px; font-size: 0.95rem; }
.fc-btn-ghost { padding: 6px 10px; border-radius: 8px; border: 1px solid var(--fc-border); background: transparent; color: var(--fc-ink); font-size: 0.8rem; cursor: pointer; }
.fc-main { flex: 1; padding-top: 48px; padding-bottom: 64px; }
.fc-hero { margin-bottom: 36px; }
.fc-kicker { font-family: var(--fc-font-mono); font-size: 0.78rem; text-transform: uppercase; letter-spacing: 0.08em; color: var(--fc-accent); margin: 0 0 8px; }
.fc-hero h1, .fc-article-title { font-size: clamp(1.85rem, 4vw, 2.75rem); line-height: 1.15; margin: 0 0 12px; letter-spacing: -0.02em; }
.fc-lead { color: var(--fc-muted); font-size: 1.05rem; max-width: 64ch; margin: 0; }
.fc-actions { margin-top: 24px; }
.fc-section h2 { font-size: 1.15rem; margin: 0 0 16px; }
.fc-grid { display: grid; grid-template-columns: repeat(auto-fit, minmax(240px, 1fr)); gap: 16px; }
.fc-card { background: var(--fc-surface); border: 1px solid var(--fc-border); border-radius: var(--fc-radius); padding: 22px; }
.fc-card h3 { margin: 0 0 8px; font-size: 1rem; }
.fc-card p { margin: 0 0 14px; color: var(--fc-muted); font-size: 0.9rem; }
.fc-badge { display: inline-block; font-family: var(--fc-font-mono); font-size: 0.75rem; padding: 2px 8px; border-radius: 999px; border: 1px solid var(--fc-border); color: var(--fc-accent); }
.fc-blocks > * { margin-bottom: 1.25rem; }
.fc-quote { margin: 1.5rem 0; padding: 12px 20px; border-left: 4px solid var(--fc-accent); background: var(--fc-surface); border-radius: 0 10px 10px 0; }
.fc-quote cite { display: block; margin-top: 8px; font-size: 0.85rem; color: var(--fc-muted); }
.fc-code { background: #0f172a; color: #f8fafc; padding: 16px; border-radius: 10px; overflow-x: auto; font-family: var(--fc-font-mono); font-size: 0.85rem; }
.fc-callout { padding: 16px 20px; border-radius: 12px; border: 1px solid var(--fc-border); background: var(--fc-surface); border-left: 4px solid var(--fc-accent); }
.fc-figure { margin: 1.5rem 0; }
.fc-figure img { max-width: 100%; height: auto; border-radius: 12px; display: block; }
.fc-figure figcaption { margin-top: 8px; font-size: 0.82rem; color: var(--fc-muted); text-align: center; }
.fc-footer { border-top: 1px solid var(--fc-border); background: var(--fc-surface); padding: 18px 0; font-size: 0.82rem; color: var(--fc-muted); }
.fc-footer-inner { display: flex; justify-content: space-between; align-items: center; gap: 12px; flex-wrap: wrap; }
"#;

const PUBLIC_SITE_JS: &str = r#"(function () {
  var key = 'fc_theme';
  var saved = null;
  try { saved = localStorage.getItem(key); } catch (e) {}
  if (saved === 'dark' || saved === 'light') {
    document.documentElement.setAttribute('data-theme', saved);
  }
  var btn = document.getElementById('fc-theme-toggle');
  if (btn) {
    btn.addEventListener('click', function () {
      var cur = document.documentElement.getAttribute('data-theme');
      var next = cur === 'dark' ? 'light' : 'dark';
      document.documentElement.setAttribute('data-theme', next);
      try { localStorage.setItem(key, next); } catch (e) {}
    });
  }
})();
"#;

#[derive(Debug, Deserialize)]
struct LangQuery {
    lang: Option<String>,
}

async fn get_healthz(
    State(ctx): State<AppContext>,
) -> Result<Json<ferrous_cms_core::models::HealthStatus>, ApiError> {
    let status = ctx.health_status().await?;
    Ok(Json(status))
}

async fn get_readyz(State(ctx): State<AppContext>) -> Result<Json<serde_json::Value>, ApiError> {
    ctx.db.ping().await?;
    let installed = ctx.db.is_installed().await?;
    Ok(Json(json!({
        "ready": true,
        "installed": installed,
        "dbDriver": ctx.db.driver_name(),
    })))
}

async fn load_menu_items(ctx: &AppContext, location: &str, locale: &str) -> Vec<MenuItemNode> {
    ctx.db
        .get_menu_for_location(location, locale)
        .await
        .ok()
        .flatten()
        .map(|m| m.items)
        .unwrap_or_default()
}

async fn get_public_home(
    State(ctx): State<AppContext>,
    Query(query): Query<LangQuery>,
) -> Result<Html<String>, ApiError> {
    let settings = ctx.db.get_site_settings(&ctx.config.public_url).await?;
    let locale = Locale::parse(query.lang.as_deref().unwrap_or(&settings.default_locale));
    let installed = settings.installed_at.is_some();
    let modules = catalog_modules(&settings.active_modules);
    let header_menu = load_menu_items(&ctx, "header", locale.as_str()).await;
    let footer_menu = load_menu_items(&ctx, "footer", locale.as_str()).await;
    let (recent_entries, _) = if installed {
        ctx.db
            .list_entries(None, Some(locale.as_str()), Some("published"), None, 6, 0)
            .await
            .unwrap_or_else(|_| (Vec::new(), 0))
    } else {
        (Vec::new(), 0)
    };

    let mut env = build_sandboxed_env();
    env.add_template("home.html", PUBLIC_HOME_TEMPLATE)
        .map_err(|e| CoreError::Internal(e.to_string()))?;

    let page_title = if installed {
        settings.site_title.clone()
    } else {
        t(locale, "site.not_installed_title").to_string()
    };
    let page_description = if installed {
        settings.site_tagline.clone()
    } else {
        t(locale, "site.not_installed_desc").to_string()
    };

    let html = render_sandboxed(
        &env,
        "home.html",
        json!({
            "lang": locale.as_str(),
            "version": CMS_VERSION,
            "db_driver": ctx.db.driver_name(),
            "installed": installed,
            "site_title": settings.site_title,
            "site_tagline": settings.site_tagline,
            "public_url": settings.public_url,
            "canonical_url": format!("{}/", settings.public_url),
            "page_title": page_title,
            "page_description": page_description,
            "active_theme": settings.active_theme,
            "modules": modules,
            "header_menu": header_menu,
            "footer_menu": footer_menu,
            "recent_entries": recent_entries,
            "lbl_not_installed_title": t(locale, "site.not_installed_title"),
            "lbl_not_installed_desc": t(locale, "site.not_installed_desc"),
            "lbl_open_setup": t(locale, "site.open_setup"),
            "lbl_admin": t(locale, "site.admin_portal"),
            "lbl_powered_by": t(locale, "site.powered_by"),
            "lbl_active_modules": t(locale, "site.active_modules"),
            "lbl_dark_mode": t(locale, "site.dark_mode"),
        }),
    )
    .map_err(|e| CoreError::Internal(e.to_string()))?;

    Ok(Html(html))
}

async fn render_entry_page(
    ctx: &AppContext,
    entry: &EntryRecord,
    is_preview: bool,
) -> Result<Response, ApiError> {
    let settings = ctx.db.get_site_settings(&ctx.config.public_url).await?;
    let locale = Locale::parse(&entry.locale);
    let header_menu = load_menu_items(ctx, "header", locale.as_str()).await;
    let footer_menu = load_menu_items(ctx, "footer", locale.as_str()).await;

    let mut env = build_sandboxed_env();
    env.add_template("entry.html", PUBLIC_ENTRY_TEMPLATE)
        .map_err(|e| CoreError::Internal(e.to_string()))?;

    let page_title = if entry.seo.meta_title.trim().is_empty() {
        format!("{} — {}", entry.title, settings.site_title)
    } else {
        entry.seo.meta_title.clone()
    };
    let page_description = if entry.seo.meta_description.trim().is_empty() {
        entry.excerpt.clone()
    } else {
        entry.seo.meta_description.clone()
    };
    let canonical_url = if entry.seo.canonical_url.trim().is_empty() {
        format!(
            "{}/p/{}/{}?lang={}",
            settings.public_url.trim_end_matches('/'),
            entry.content_type_slug,
            entry.slug,
            entry.locale
        )
    } else {
        entry.seo.canonical_url.clone()
    };

    let html = render_sandboxed(
        &env,
        "entry.html",
        json!({
            "lang": locale.as_str(),
            "site_title": settings.site_title,
            "page_title": page_title,
            "page_description": page_description,
            "canonical_url": canonical_url,
            "og_image_url": entry.seo.og_image_url,
            "no_index": entry.seo.no_index,
            "is_preview": is_preview,
            "entry": entry,
            "header_menu": header_menu,
            "footer_menu": footer_menu,
            "lbl_admin": t(locale, "site.admin_portal"),
            "lbl_powered_by": t(locale, "site.powered_by"),
            "lbl_dark_mode": t(locale, "site.dark_mode"),
        }),
    )
    .map_err(|e| CoreError::Internal(e.to_string()))?;

    let mut resp = Html(html).into_response();
    if is_preview || entry.seo.no_index {
        resp.headers_mut().insert(
            "x-robots-tag",
            HeaderValue::from_static("noindex, nofollow"),
        );
    }
    Ok(resp)
}

async fn get_public_entry(
    State(ctx): State<AppContext>,
    Path((type_slug, slug)): Path<(String, String)>,
    Query(query): Query<LangQuery>,
) -> Result<Response, ApiError> {
    let settings = ctx.db.get_site_settings(&ctx.config.public_url).await?;
    let locale = Locale::parse(query.lang.as_deref().unwrap_or(&settings.default_locale));
    let entry = ctx
        .db
        .get_published_entry_by_slug(&type_slug, locale.as_str(), &slug)
        .await?
        .ok_or_else(|| ApiError::from(CoreError::NotFound("page not found".to_string())))?;
    render_entry_page(&ctx, &entry, false).await
}

async fn get_preview_entry(
    State(ctx): State<AppContext>,
    Path(token): Path<String>,
) -> Result<Response, ApiError> {
    let entry = ctx.db.resolve_preview_token(&token).await?.ok_or_else(|| {
        ApiError::from(CoreError::NotFound(
            "preview link expired or invalid".to_string(),
        ))
    })?;
    render_entry_page(&ctx, &entry, true).await
}

async fn serve_media_file(
    State(ctx): State<AppContext>,
    Path(rel_path): Path<String>,
) -> Result<Response, ApiError> {
    let data_dir = ctx.config.data_dir.clone();
    let resolved =
        tokio::task::spawn_blocking(move || safe_resolve_media_path(&data_dir, &rel_path))
            .await
            .map_err(|_| CoreError::Internal("media resolve failed".into()))??;

    let bytes = tokio::fs::read(&resolved)
        .await
        .map_err(|_| CoreError::NotFound("media asset not found".to_string()))?;

    let mime = match resolved.extension().and_then(|s| s.to_str()) {
        Some("webp") => "image/webp",
        Some("avif") => "image/avif",
        Some("png") => "image/png",
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("gif") => "image/gif",
        _ => "application/octet-stream",
    };

    let mut resp = Response::new(axum::body::Body::from(bytes));
    resp.headers_mut()
        .insert(header::CONTENT_TYPE, HeaderValue::from_static(mime));
    resp.headers_mut().insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("public, max-age=31536000, immutable"),
    );
    Ok(resp)
}

async fn get_public_css() -> Response {
    (
        [
            (
                header::CONTENT_TYPE,
                HeaderValue::from_static("text/css; charset=utf-8"),
            ),
            (
                header::CACHE_CONTROL,
                HeaderValue::from_static("public, max-age=3600"),
            ),
        ],
        PUBLIC_SITE_CSS,
    )
        .into_response()
}

async fn get_public_js() -> Response {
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
        PUBLIC_SITE_JS,
    )
        .into_response()
}

async fn serve_admin_root() -> Response {
    serve_admin_asset("index.html")
}

async fn serve_admin_subpath(Path(subpath): Path<String>) -> Response {
    let trimmed = subpath.trim_start_matches('/');
    if trimmed.is_empty() {
        return serve_admin_asset("index.html");
    }
    if AdminUiAssets::get(trimmed).is_some() {
        return serve_admin_asset(trimmed);
    }
    // Client-side SPA fallback for routes without an asset extension.
    if !trimmed.contains('.') {
        return serve_admin_asset("index.html");
    }
    StatusCode::NOT_FOUND.into_response()
}

fn serve_admin_asset(path: &str) -> Response {
    let Some(file) = AdminUiAssets::get(path) else {
        return (
            StatusCode::NOT_FOUND,
            "Admin UI assets not built. Run `npm run build` in admin-ui/.",
        )
            .into_response();
    };
    let mime = mime_guess::from_path(path).first_or_octet_stream();
    let cache = if path.starts_with("assets/") {
        "public, max-age=31536000, immutable"
    } else {
        "no-cache"
    };

    let mut resp = Response::new(axum::body::Body::from(file.data.into_owned()));
    if let Ok(ct) = HeaderValue::from_str(mime.as_ref()) {
        resp.headers_mut().insert(header::CONTENT_TYPE, ct);
    }
    resp.headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static(cache));
    resp
}

/// Builds the full production FerrousCMS Axum router combining Public SSR, Media serving,
/// Tokenized Previews, Embedded Admin UI, REST API v1, health probes, compression, and security headers.
pub fn build_app_router(ctx: AppContext) -> Router {
    Router::new()
        .route("/", get(get_public_home))
        .route("/p/{type_slug}/{slug}", get(get_public_entry))
        .route("/preview/{token}", get(get_preview_entry))
        .route("/media/{*path}", get(serve_media_file))
        .route("/static/site.css", get(get_public_css))
        .route("/static/site.js", get(get_public_js))
        .route("/healthz", get(get_healthz))
        .route("/readyz", get(get_readyz))
        .route("/admin", get(serve_admin_root))
        .route("/admin/", get(serve_admin_root))
        .route("/admin/{*path}", get(serve_admin_subpath))
        .nest("/api/v1", api_v1_router())
        .layer(CompressionLayer::new())
        .layer(from_fn_with_state(ctx.clone(), security_headers_middleware))
        .with_state(ctx)
}
