mod modules_ssr;

use axum::extract::{Path, Query, State};
use axum::http::{header, HeaderValue, StatusCode};
use axum::middleware::from_fn_with_state;
use axum::response::{Html, IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use ferrous_cms_api::api_v1_router;
use ferrous_cms_api::auth::AuthenticatedSession;
use ferrous_cms_api::error::ApiError;
use ferrous_cms_api::middleware::security_headers_middleware;
use ferrous_cms_core::cms_models::{EntryRecord, MenuItemNode};
use ferrous_cms_core::error::CoreError;
use ferrous_cms_core::i18n::{t, Locale};
use ferrous_cms_core::media::safe_resolve_media_path;
use ferrous_cms_core::models::{catalog_modules, CMS_VERSION};
use ferrous_cms_core::AppContext;
use ferrous_cms_theme::{
    build_tokens_css, load_theme, render_theme_template, resolve_effective_values,
    resolve_theme_asset, ThemeError,
};
use rust_embed::RustEmbed;
use serde::Deserialize;
use serde_json::json;
use std::collections::BTreeMap;
use tower_http::compression::CompressionLayer;

#[derive(RustEmbed)]
#[folder = "../../admin-ui/dist"]
struct AdminUiAssets;

const PREVIEW_CSP_POLICY: &str = "default-src 'self'; script-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data: blob:; font-src 'self' data:; connect-src 'self'; frame-ancestors 'self'; base-uri 'self'; form-action 'self'";

#[derive(Debug, Deserialize)]
struct LangQuery {
    lang: Option<String>,
}

fn map_theme_error(err: ThemeError) -> ApiError {
    match err {
        ThemeError::NotFound(m) => ApiError::from(CoreError::NotFound(m)),
        ThemeError::InvalidManifest(m) | ThemeError::Validation(m) => {
            ApiError::from(CoreError::Validation(m))
        }
        ThemeError::Security(m) => ApiError::from(CoreError::Forbidden(m)),
        ThemeError::Render(m) | ThemeError::Io(m) => ApiError::from(CoreError::Internal(m)),
    }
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
    let base = ctx
        .db
        .get_menu_for_location(location, locale)
        .await
        .ok()
        .flatten()
        .map(|m| m.items)
        .unwrap_or_default();
    ctx.run_menu_items_filters(location, base, locale).await
}

async fn render_home_for_theme(
    ctx: &AppContext,
    theme_slug: &str,
    locale: Locale,
    preview_overrides: Option<&BTreeMap<String, String>>,
    preview_query: &str,
) -> Result<String, ApiError> {
    let settings = ctx.db.get_site_settings(&ctx.config.public_url).await?;
    let installed = settings.installed_at.is_some();
    let modules = catalog_modules(&settings.active_modules);
    let header_menu = load_menu_items(ctx, "header", locale.as_str()).await;
    let footer_menu = load_menu_items(ctx, "footer", locale.as_str()).await;
    let (recent_entries, _) = if installed {
        ctx.db
            .list_entries(None, Some(locale.as_str()), Some("published"), None, 6, 0)
            .await
            .unwrap_or_else(|_| (Vec::new(), 0))
    } else {
        (Vec::new(), 0)
    };

    let data_dir = ctx.config.data_dir.clone();
    let req_slug = theme_slug.to_string();
    let loaded = tokio::task::spawn_blocking(move || {
        load_theme(&data_dir, &req_slug).or_else(|_| load_theme(&data_dir, "ferrous-press"))
    })
    .await
    .map_err(|_| CoreError::Internal("load theme task failed".into()))?
    .map_err(map_theme_error)?;

    let saved_vals = ctx
        .db
        .get_theme_customizer_values(&loaded.manifest.slug)
        .await
        .unwrap_or_default();
    let theme_values =
        resolve_effective_values(&loaded.effective_customizer, &saved_vals, preview_overrides);

    let base_title = if installed {
        settings.site_title.clone()
    } else {
        t(locale, "site.not_installed_title").to_string()
    };
    let base_desc = if installed {
        settings.site_tagline.clone()
    } else {
        t(locale, "site.not_installed_desc").to_string()
    };
    let canonical_url = format!("{}/", settings.public_url.trim_end_matches('/'));

    let seo = if installed && preview_overrides.is_none() {
        ctx.run_seo_meta_filters(
            ferrous_cms_core::ferrous_cms_plugin_sdk::SeoMetaPayload {
                title: base_title,
                description: base_desc,
                canonical_url: canonical_url.clone(),
                og_image: String::new(),
                robots: String::new(),
                extra_meta: Vec::new(),
                json_ld: None,
            },
            locale.as_str(),
        )
        .await
    } else {
        ferrous_cms_core::ferrous_cms_plugin_sdk::SeoMetaPayload {
            title: base_title,
            description: base_desc,
            canonical_url: canonical_url.clone(),
            og_image: String::new(),
            robots: String::new(),
            extra_meta: Vec::new(),
            json_ld: None,
        }
    };

    // Load Visual Drag-and-Drop Builder layouts for this theme (opt-in: disabled by default)
    let mut visual_home_html = String::new();
    let mut visual_header_html = String::new();
    let mut visual_footer_html = String::new();
    let mut visual_css_parts: Vec<String> = Vec::new();

    if installed {
        if let Ok(Some(rec)) = ctx.db.get_theme_layout(&loaded.manifest.slug, "home").await {
            if rec.enabled {
                visual_home_html = ferrous_cms_core::layout_builder::render_visual_home_html(
                    &rec.layout,
                    locale.as_str(),
                    &recent_entries,
                    &modules,
                );
                if !rec.custom_css.trim().is_empty() {
                    visual_css_parts.push(rec.custom_css);
                }
            }
        }
        if let Ok(Some(rec)) = ctx
            .db
            .get_theme_layout(&loaded.manifest.slug, "header")
            .await
        {
            if rec.enabled {
                visual_header_html = ferrous_cms_core::layout_builder::render_visual_header_html(
                    &rec.layout,
                    &settings.site_title,
                    &settings.site_tagline,
                    locale.as_str(),
                    &header_menu,
                    t(locale, "site.dark_mode"),
                    t(locale, "site.admin_portal"),
                );
                if !rec.custom_css.trim().is_empty() {
                    visual_css_parts.push(rec.custom_css);
                }
            }
        }
        if let Ok(Some(rec)) = ctx
            .db
            .get_theme_layout(&loaded.manifest.slug, "footer")
            .await
        {
            if rec.enabled {
                visual_footer_html = ferrous_cms_core::layout_builder::render_visual_footer_html(
                    &rec.layout,
                    &settings.site_title,
                    &footer_menu,
                    t(locale, "site.powered_by"),
                );
                if !rec.custom_css.trim().is_empty() {
                    visual_css_parts.push(rec.custom_css);
                }
            }
        }
    }
    let visual_custom_css = visual_css_parts.join("\n");

    let render_ctx = json!({
        "lang": locale.as_str(),
        "version": CMS_VERSION,
        "db_driver": ctx.db.driver_name(),
        "installed": installed,
        "site_title": settings.site_title,
        "site_tagline": settings.site_tagline,
        "public_url": settings.public_url,
        "canonical_url": seo.canonical_url,
        "page_title": seo.title,
        "page_description": seo.description,
        "seo_robots": seo.robots,
        "seo_extra_meta": seo.extra_meta,
        "seo_json_ld": seo.json_ld.as_ref().and_then(|v| serde_json::to_string(v).ok()).map(|s| s.replace("</", "<\\/").replace("<!--", "<\\!--")),
        "og_type": "website",
        "is_preview": false,
        "no_index": preview_overrides.is_some(),
        "theme_slug": loaded.manifest.slug,
        "theme_name": loaded.manifest.name,
        "active_theme": loaded.manifest.slug,
        "theme": theme_values,
        "preview_query": preview_query,
        "modules": modules,
        "header_menu": header_menu,
        "footer_menu": footer_menu,
        "recent_entries": recent_entries,
        "visual_home_html": visual_home_html,
        "visual_header_html": visual_header_html,
        "visual_footer_html": visual_footer_html,
        "visual_custom_css": visual_custom_css,
        "lbl_not_installed_title": t(locale, "site.not_installed_title"),
        "lbl_not_installed_desc": t(locale, "site.not_installed_desc"),
        "lbl_open_setup": t(locale, "site.open_setup"),
        "lbl_admin": t(locale, "site.admin_portal"),
        "lbl_powered_by": t(locale, "site.powered_by"),
        "lbl_active_modules": t(locale, "site.active_modules"),
        "lbl_dark_mode": t(locale, "site.dark_mode"),
    });

    let data_dir_r = ctx.config.data_dir.clone();
    let eff_slug = loaded.manifest.slug.clone();
    let html = tokio::task::spawn_blocking(move || {
        render_theme_template(&data_dir_r, &eff_slug, "home.html", render_ctx)
    })
    .await
    .map_err(|_| CoreError::Internal("render home task failed".into()))?
    .map_err(map_theme_error)?;

    Ok(html)
}

async fn get_public_home(
    State(ctx): State<AppContext>,
    Query(query): Query<LangQuery>,
) -> Result<Html<String>, ApiError> {
    let settings = ctx.db.get_site_settings(&ctx.config.public_url).await?;
    let locale = Locale::parse(query.lang.as_deref().unwrap_or(&settings.default_locale));
    let html = render_home_for_theme(&ctx, &settings.active_theme, locale, None, "").await?;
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

    let data_dir = ctx.config.data_dir.clone();
    let active_slug = settings.active_theme.clone();
    let loaded = tokio::task::spawn_blocking(move || {
        load_theme(&data_dir, &active_slug).or_else(|_| load_theme(&data_dir, "ferrous-press"))
    })
    .await
    .map_err(|_| CoreError::Internal("load theme task failed".into()))?
    .map_err(map_theme_error)?;

    let saved_vals = ctx
        .db
        .get_theme_customizer_values(&loaded.manifest.slug)
        .await
        .unwrap_or_default();
    let theme_values = resolve_effective_values(&loaded.effective_customizer, &saved_vals, None);

    let base_title = if entry.seo.meta_title.trim().is_empty() {
        format!("{} — {}", entry.title, settings.site_title)
    } else {
        entry.seo.meta_title.clone()
    };
    let base_desc = if entry.seo.meta_description.trim().is_empty() {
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

    let seo = ctx
        .run_seo_meta_filters(
            ferrous_cms_core::ferrous_cms_plugin_sdk::SeoMetaPayload {
                title: base_title,
                description: base_desc,
                canonical_url,
                og_image: entry.seo.og_image_url.clone(),
                robots: String::new(),
                extra_meta: Vec::new(),
                json_ld: None,
            },
            locale.as_str(),
        )
        .await;

    // Hydrate any `plugin_block` blocks via active sandboxed WASM plugins (ammonia-sanitized HTML)
    let mut rendered_entry = entry.clone();
    for blk in &mut rendered_entry.blocks {
        if blk.kind == "plugin_block" {
            let p_slug = blk
                .data
                .get("pluginSlug")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let b_kind = blk
                .data
                .get("blockKind")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            if !p_slug.is_empty() && !b_kind.is_empty() {
                if let Some(clean_html) = ctx
                    .render_plugin_block(&p_slug, &b_kind, blk.data.clone(), locale.as_str())
                    .await
                {
                    if let Some(obj) = blk.data.as_object_mut() {
                        obj.insert(
                            "renderedHtml".to_string(),
                            serde_json::Value::String(clean_html),
                        );
                    }
                }
            }
        } else if blk.kind == "html" {
            if let Some(raw_html) = blk.data.get("html").and_then(|v| v.as_str()) {
                let filtered = ctx
                    .run_content_render_filters(
                        ferrous_cms_core::ferrous_cms_plugin_sdk::ContentRenderFilterPayload {
                            entry_id: rendered_entry.id.clone(),
                            content_type: rendered_entry.content_type_slug.clone(),
                            slug: rendered_entry.slug.clone(),
                            html: raw_html.to_string(),
                        },
                        locale.as_str(),
                    )
                    .await;
                if let Some(obj) = blk.data.as_object_mut() {
                    obj.insert("html".to_string(), serde_json::Value::String(filtered.html));
                }
            }
        }
    }

    let mut visual_header_html = String::new();
    let mut visual_footer_html = String::new();
    let mut visual_css_parts: Vec<String> = Vec::new();
    if let Ok(Some(rec)) = ctx
        .db
        .get_theme_layout(&loaded.manifest.slug, "header")
        .await
    {
        if rec.enabled {
            visual_header_html = ferrous_cms_core::layout_builder::render_visual_header_html(
                &rec.layout,
                &settings.site_title,
                &settings.site_tagline,
                locale.as_str(),
                &header_menu,
                t(locale, "site.dark_mode"),
                t(locale, "site.admin_portal"),
            );
            if !rec.custom_css.trim().is_empty() {
                visual_css_parts.push(rec.custom_css);
            }
        }
    }
    if let Ok(Some(rec)) = ctx
        .db
        .get_theme_layout(&loaded.manifest.slug, "footer")
        .await
    {
        if rec.enabled {
            visual_footer_html = ferrous_cms_core::layout_builder::render_visual_footer_html(
                &rec.layout,
                &settings.site_title,
                &footer_menu,
                t(locale, "site.powered_by"),
            );
            if !rec.custom_css.trim().is_empty() {
                visual_css_parts.push(rec.custom_css);
            }
        }
    }
    let visual_custom_css = visual_css_parts.join("\n");

    let render_ctx = json!({
        "lang": locale.as_str(),
        "site_title": settings.site_title,
        "site_tagline": settings.site_tagline,
        "public_url": settings.public_url,
        "page_title": seo.title,
        "page_description": seo.description,
        "canonical_url": seo.canonical_url,
        "seo_robots": seo.robots,
        "seo_extra_meta": seo.extra_meta,
        "seo_json_ld": seo.json_ld.as_ref().and_then(|v| serde_json::to_string(v).ok()).map(|s| s.replace("</", "<\\/").replace("<!--", "<\\!--")),
        "og_type": "article",
        "og_image_url": seo.og_image,
        "no_index": entry.seo.no_index,
        "is_preview": is_preview,
        "theme_slug": loaded.manifest.slug,
        "theme_name": loaded.manifest.name,
        "theme": theme_values,
        "preview_query": "",
        "entry": rendered_entry,
        "header_menu": header_menu,
        "footer_menu": footer_menu,
        "visual_header_html": visual_header_html,
        "visual_footer_html": visual_footer_html,
        "visual_custom_css": visual_custom_css,
        "lbl_admin": t(locale, "site.admin_portal"),
        "lbl_powered_by": t(locale, "site.powered_by"),
        "lbl_dark_mode": t(locale, "site.dark_mode"),
    });

    let data_dir_r = ctx.config.data_dir.clone();
    let eff_slug = loaded.manifest.slug.clone();
    let html = tokio::task::spawn_blocking(move || {
        render_theme_template(&data_dir_r, &eff_slug, "entry.html", render_ctx)
    })
    .await
    .map_err(|_| CoreError::Internal("render entry task failed".into()))?
    .map_err(map_theme_error)?;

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

async fn serve_theme_asset_handler(
    State(ctx): State<AppContext>,
    Path((slug, rel_path)): Path<(String, String)>,
) -> Result<Response, ApiError> {
    let data_dir = ctx.config.data_dir.clone();
    let (bytes, mime) =
        tokio::task::spawn_blocking(move || resolve_theme_asset(&data_dir, &slug, &rel_path))
            .await
            .map_err(|_| CoreError::Internal("resolve theme asset failed".into()))?
            .map_err(map_theme_error)?;

    let mut resp = Response::new(axum::body::Body::from(bytes));
    if let Ok(ct) = HeaderValue::from_str(&mime) {
        resp.headers_mut().insert(header::CONTENT_TYPE, ct);
    }
    if mime.eq_ignore_ascii_case("image/svg+xml") {
        resp.headers_mut().insert(
            header::CONTENT_SECURITY_POLICY,
            HeaderValue::from_static(
                "default-src 'none'; sandbox; style-src 'unsafe-inline'; img-src 'none'",
            ),
        );
    }
    resp.headers_mut().insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("public, max-age=3600"),
    );
    Ok(resp)
}

async fn serve_theme_tokens_css(
    State(ctx): State<AppContext>,
    Path(slug): Path<String>,
) -> Result<Response, ApiError> {
    let data_dir = ctx.config.data_dir.clone();
    let slug_c = slug.clone();
    let loaded = tokio::task::spawn_blocking(move || load_theme(&data_dir, &slug_c))
        .await
        .map_err(|_| CoreError::Internal("load theme failed".into()))?
        .map_err(map_theme_error)?;
    let saved = ctx
        .db
        .get_theme_customizer_values(&loaded.manifest.slug)
        .await
        .unwrap_or_default();
    let effective = resolve_effective_values(&loaded.effective_customizer, &saved, None);
    let css = build_tokens_css(&loaded.effective_customizer, &effective);

    let mut resp = Response::new(axum::body::Body::from(css));
    resp.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("text/css; charset=utf-8"),
    );
    resp.headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));
    Ok(resp)
}

/// Authenticated Live Theme Customizer preview rendered inside the Admin UI's SAMEORIGIN iframe.
async fn get_live_theme_preview(
    State(ctx): State<AppContext>,
    auth: AuthenticatedSession,
    Path(slug): Path<String>,
    Query(params): Query<BTreeMap<String, String>>,
) -> Result<Response, ApiError> {
    auth.require_any_permission(&["themes.manage", "settings.read", "settings.write"])?;
    let settings = ctx.db.get_site_settings(&ctx.config.public_url).await?;
    let locale = Locale::parse(
        params
            .get("lang")
            .map(String::as_str)
            .unwrap_or(&settings.default_locale),
    );

    // Build URL-encoded preview query string for the iframe's live tokens stylesheet
    let mut encoded_pairs = Vec::new();
    for (k, v) in &params {
        if k == "lang" {
            continue;
        }
        let ek: String = url_encode_component(k);
        let ev: String = url_encode_component(v);
        encoded_pairs.push(format!("{ek}={ev}"));
    }
    let preview_qs = if encoded_pairs.is_empty() {
        String::new()
    } else {
        format!("?{}", encoded_pairs.join("&"))
    };

    // Render using `/theme-preview/{slug}/tokens.css` via `preview_query` rewrite
    let html_raw = render_home_for_theme(&ctx, &slug, locale, Some(&params), &preview_qs).await?;
    let html = html_raw.replace(
        &format!("/themes/{slug}/tokens.css"),
        &format!("/theme-preview/{slug}/tokens.css"),
    );

    let mut resp = Html(html).into_response();
    resp.headers_mut().insert(
        header::X_FRAME_OPTIONS,
        HeaderValue::from_static("SAMEORIGIN"),
    );
    resp.headers_mut().insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static(PREVIEW_CSP_POLICY),
    );
    resp.headers_mut().insert(
        "x-robots-tag",
        HeaderValue::from_static("noindex, nofollow"),
    );
    resp.headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    Ok(resp)
}

async fn get_live_theme_preview_tokens_css(
    State(ctx): State<AppContext>,
    auth: AuthenticatedSession,
    Path(slug): Path<String>,
    Query(params): Query<BTreeMap<String, String>>,
) -> Result<Response, ApiError> {
    auth.require_any_permission(&["themes.manage", "settings.read", "settings.write"])?;
    let data_dir = ctx.config.data_dir.clone();
    let slug_c = slug.clone();
    let loaded = tokio::task::spawn_blocking(move || load_theme(&data_dir, &slug_c))
        .await
        .map_err(|_| CoreError::Internal("load theme failed".into()))?
        .map_err(map_theme_error)?;
    let saved = ctx
        .db
        .get_theme_customizer_values(&loaded.manifest.slug)
        .await
        .unwrap_or_default();
    let effective = resolve_effective_values(&loaded.effective_customizer, &saved, Some(&params));
    let css = build_tokens_css(&loaded.effective_customizer, &effective);

    let mut resp = Response::new(axum::body::Body::from(css));
    resp.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("text/css; charset=utf-8"),
    );
    resp.headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    Ok(resp)
}

fn url_encode_component(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for b in input.as_bytes() {
        if b.is_ascii_alphanumeric() || matches!(*b, b'-' | b'_' | b'.' | b'~') {
            out.push(char::from(*b));
        } else {
            use std::fmt::Write as _;
            let _ = write!(out, "%{b:02X}");
        }
    }
    out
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

const FAVICON_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64" width="64" height="64"><rect width="64" height="64" rx="14" fill="#0F172A"/><path d="M18 16h28v8H27v9h15v8H27v13h-9V16z" fill="#EA580C"/><circle cx="44" cy="46" r="5" fill="#F8FAFC"/></svg>"##;

async fn get_robots_txt(State(ctx): State<AppContext>) -> Response {
    let public_url = ctx
        .db
        .get_site_settings(&ctx.config.public_url)
        .await
        .map(|s| s.public_url)
        .unwrap_or_else(|_| ctx.config.public_url.clone());
    let base = public_url.trim_end_matches('/');
    let body = format!(
        "User-agent: *\nAllow: /\nDisallow: /admin\nDisallow: /api/\nDisallow: /preview/\nDisallow: /theme-preview/\nSitemap: {base}/sitemap.xml\n"
    );
    let mut resp = Response::new(axum::body::Body::from(body));
    resp.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("text/plain; charset=utf-8"),
    );
    resp.headers_mut().insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("public, max-age=3600"),
    );
    resp
}

async fn get_favicon_svg() -> Response {
    let mut resp = Response::new(axum::body::Body::from(FAVICON_SVG));
    resp.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("image/svg+xml; charset=utf-8"),
    );
    resp.headers_mut().insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("public, max-age=86400"),
    );
    resp
}

async fn get_three_scene_js() -> Response {
    let body = AdminUiAssets::get("three-scene.js")
        .map(|f| f.data.into_owned())
        .unwrap_or_else(|| b"/* FerrousCMS Three.js runtime not yet built */\n".to_vec());
    let mut resp = Response::new(axum::body::Body::from(body));
    resp.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/javascript; charset=utf-8"),
    );
    resp.headers_mut().insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("public, max-age=3600"),
    );
    resp
}

async fn get_visual_builder_css() -> Response {
    let mut resp = Response::new(axum::body::Body::from(
        ferrous_cms_core::layout_builder::VISUAL_BUILDER_CSS,
    ));
    resp.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("text/css; charset=utf-8"),
    );
    resp.headers_mut().insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("public, max-age=3600"),
    );
    resp
}

async fn handle_plugin_extension_route(
    State(ctx): State<AppContext>,
    Path((slug, subpath)): Path<(String, String)>,
    Query(query): Query<BTreeMap<String, String>>,
    method: axum::http::Method,
    uri: axum::http::Uri,
    headers: axum::http::HeaderMap,
    body_bytes: axum::body::Bytes,
) -> Result<Response, ApiError> {
    if method != axum::http::Method::GET
        && !ferrous_cms_api::middleware::verify_same_origin(
            &headers,
            uri.authority().map(|a| a.as_str()),
        )
    {
        return Err(ApiError::from(CoreError::Forbidden(
            "cross-origin plugin extension POST rejected".to_string(),
        )));
    }
    let clean_sub = subpath.trim_start_matches('/');
    let full_path = format!("/ext/{slug}/{clean_sub}");
    let body_val = if body_bytes.is_empty() {
        serde_json::Value::Null
    } else {
        serde_json::from_slice(&body_bytes).unwrap_or_else(|_| {
            serde_json::Value::String(String::from_utf8_lossy(&body_bytes).into_owned())
        })
    };
    let locale = query.get("lang").map(String::as_str).unwrap_or("vi");

    let out = ctx
        .invoke_plugin_route(
            &slug,
            &full_path,
            method.as_str(),
            query.clone(),
            body_val,
            locale,
        )
        .await?;

    let status = out
        .response
        .status_code
        .and_then(|code| StatusCode::from_u16(code).ok())
        .unwrap_or(if out.response.ok {
            StatusCode::OK
        } else {
            StatusCode::BAD_REQUEST
        });

    let ct = out
        .response
        .content_type
        .as_deref()
        .unwrap_or("application/json");

    if ct.starts_with("text/html") {
        let raw_html = out
            .response
            .payload
            .get("html")
            .and_then(|v| v.as_str())
            .or_else(|| out.response.payload.as_str())
            .unwrap_or("");
        let clean = ammonia::clean(raw_html);
        return Ok((status, Html(clean)).into_response());
    }

    Ok((status, Json(out.response.payload)).into_response())
}

/// Builds the full production FerrousCMS Axum router combining Theme-driven Public SSR,
/// Child-theme assets, Live Theme Customizer preview, Media serving, Tokenized Previews,
/// Sandboxed WebAssembly plugin routes, Embedded Admin UI, REST API v1, health probes,
/// compression, and security headers.
pub fn build_app_router(ctx: AppContext) -> Router {
    let plugin_ext_router = Router::new()
        .route(
            "/ext/{slug}/{*subpath}",
            get(handle_plugin_extension_route).post(handle_plugin_extension_route),
        )
        .layer(axum::extract::DefaultBodyLimit::max(256 * 1024));

    Router::new()
        .route("/", get(get_public_home))
        .route("/robots.txt", get(get_robots_txt))
        .route("/favicon.svg", get(get_favicon_svg))
        .route("/favicon.ico", get(get_favicon_svg))
        .route("/p/{type_slug}/{slug}", get(get_public_entry))
        .route("/preview/{token}", get(get_preview_entry))
        // Phase 4 toggleable site module public routes
        .route("/news", get(modules_ssr::get_news_hub))
        .route("/authors/{username}", get(modules_ssr::get_author_page))
        .route("/rss.xml", get(modules_ssr::get_rss_xml))
        .route("/sitemap.xml", get(modules_ssr::get_sitemap_xml))
        .route("/shop", get(modules_ssr::get_shop_catalog))
        .route("/shop/{slug}", get(modules_ssr::get_shop_product_detail))
        .route("/portfolio", get(modules_ssr::get_portfolio_index))
        .route(
            "/portfolio/{slug}",
            get(modules_ssr::get_portfolio_case_study),
        )
        .route(
            "/static/modules.js",
            get(modules_ssr::get_public_modules_js),
        )
        .route("/static/three-scene.js", get(get_three_scene_js))
        .route("/static/visual-builder.css", get(get_visual_builder_css))
        // Phase 5 sandboxed WASM plugin extension routes (strict 256 KiB payload cap)
        .merge(plugin_ext_router)
        .route(
            "/themes/{slug}/assets/{*path}",
            get(serve_theme_asset_handler),
        )
        .route("/themes/{slug}/tokens.css", get(serve_theme_tokens_css))
        .route("/theme-preview/{slug}", get(get_live_theme_preview))
        .route(
            "/theme-preview/{slug}/tokens.css",
            get(get_live_theme_preview_tokens_css),
        )
        .route("/media/{*path}", get(serve_media_file))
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
