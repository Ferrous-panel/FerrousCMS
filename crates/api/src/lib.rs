pub mod auth;
pub mod error;
pub mod middleware;
pub mod routes;

use axum::extract::DefaultBodyLimit;
use axum::routing::{delete, get, post, put};
use axum::Router;
use ferrous_cms_core::AppContext;

pub fn api_v1_router() -> Router<AppContext> {
    let media_upload_router = Router::new()
        .route(
            "/media",
            get(routes::media::list_media).post(routes::media::upload_media),
        )
        .layer(DefaultBodyLimit::max(18 * 1024 * 1024));

    let theme_upload_router = Router::new()
        .route(
            "/themes/install",
            post(routes::themes::install_theme_from_zip),
        )
        .layer(DefaultBodyLimit::max(12 * 1024 * 1024));

    let plugin_upload_router = Router::new()
        .route("/plugins/upload", post(routes::plugins::upload_plugin_zip))
        .layer(DefaultBodyLimit::max(10 * 1024 * 1024));

    let json_router = Router::new()
        .route("/health", get(routes::system::get_health))
        // OpenAPI 3.1 specification, JSON Schemas (Extension Spec v1) & offline strict-CSP docs
        .route("/openapi.json", get(routes::openapi::get_openapi_json))
        .route("/schemas", get(routes::system::list_json_schemas))
        .route("/schemas/{name}", get(routes::system::get_json_schema_doc))
        .route("/docs", get(routes::openapi::get_openapi_docs_html))
        .route("/docs.js", get(routes::openapi::get_openapi_docs_js))
        // First-run setup
        .route("/setup/status", get(routes::setup::get_setup_status))
        .route("/setup/install", post(routes::setup::post_setup_install))
        // Authentication, sessions & TOTP 2FA
        .route("/auth/login", post(routes::auth::post_login))
        .route("/auth/2fa/verify", post(routes::auth::post_verify_2fa))
        .route("/auth/me", get(routes::auth::get_me))
        .route("/auth/logout", post(routes::auth::post_logout))
        .route(
            "/auth/change-password",
            post(routes::auth::post_change_password),
        )
        .route("/auth/2fa/setup", post(routes::auth::post_setup_2fa))
        .route("/auth/2fa/enable", post(routes::auth::post_enable_2fa))
        .route("/auth/2fa/disable", post(routes::auth::post_disable_2fa))
        .route("/auth/sessions", get(routes::auth::get_sessions))
        .route("/auth/sessions/{id}", delete(routes::auth::delete_session))
        // Dashboard, site settings, modules, audit log & Version Update Center
        .route("/system/overview", get(routes::system::get_overview))
        .route(
            "/system/updates/status",
            get(routes::system::get_update_status),
        )
        .route(
            "/system/updates/config",
            put(routes::system::put_update_config),
        )
        .route(
            "/system/updates/check",
            post(routes::system::post_check_updates),
        )
        .route(
            "/system/updates/apply",
            post(routes::system::post_apply_update),
        )
        .route(
            "/system/updates/rollback",
            post(routes::system::post_rollback_update),
        )
        .route(
            "/settings",
            get(routes::system::get_settings).put(routes::system::put_settings),
        )
        .route("/audit-logs", get(routes::system::list_audit_logs))
        // Users & RBAC
        .route("/roles", get(routes::users::list_roles))
        .route(
            "/users",
            get(routes::users::list_users).post(routes::users::create_user),
        )
        .route(
            "/users/{id}",
            put(routes::users::update_user).delete(routes::users::delete_user),
        )
        .route(
            "/users/{id}/reset-password",
            post(routes::users::reset_user_password),
        )
        // Dynamic Content Types & Taxonomies
        .route(
            "/content-types",
            get(routes::content::list_content_types).post(routes::content::create_content_type),
        )
        .route(
            "/content-types/{id}",
            put(routes::content::update_content_type).delete(routes::content::delete_content_type),
        )
        .route(
            "/taxonomies",
            get(routes::content::list_taxonomies).post(routes::content::create_taxonomy),
        )
        .route("/terms", get(routes::content::list_terms))
        .route(
            "/taxonomies/{id}/terms",
            get(routes::content::list_taxonomy_terms).post(routes::content::create_term),
        )
        .route("/terms/{id}", delete(routes::content::delete_term))
        // Block-based Entries, Revisions & Tokenized Previews
        .route(
            "/entries",
            get(routes::content::list_entries).post(routes::content::create_entry),
        )
        .route(
            "/entries/{id}",
            get(routes::content::get_entry)
                .put(routes::content::update_entry)
                .delete(routes::content::delete_entry),
        )
        .route(
            "/entries/{id}/revisions",
            get(routes::content::list_entry_revisions),
        )
        .route(
            "/entries/{id}/revisions/{rev_id}/restore",
            post(routes::content::restore_entry_revision),
        )
        .route(
            "/entries/{id}/preview-token",
            post(routes::content::create_preview_token),
        )
        // Media metadata & deletion (upload uses media_upload_router above)
        .route(
            "/media/{id}",
            put(routes::media::update_media_meta).delete(routes::media::delete_media),
        )
        // Navigation Menus
        .route(
            "/menus",
            get(routes::menus::list_menus).post(routes::menus::create_menu),
        )
        .route(
            "/menus/{id}",
            put(routes::menus::update_menu).delete(routes::menus::delete_menu),
        )
        // Themes, Child Themes, Easy Version Fork/Bump & Live Customizer
        .route("/themes", get(routes::themes::get_themes))
        .route("/themes/{slug}", delete(routes::themes::uninstall_theme))
        .route(
            "/themes/{slug}/activate",
            post(routes::themes::activate_theme),
        )
        .route(
            "/themes/{slug}/customize",
            get(routes::themes::get_theme_customizer).put(routes::themes::put_theme_customizer),
        )
        .route(
            "/themes/{slug}/reset",
            post(routes::themes::reset_theme_customizer),
        )
        .route("/themes/{slug}/fork", post(routes::themes::fork_theme))
        .route(
            "/themes/{slug}/metadata",
            put(routes::themes::update_theme_metadata),
        )
        .route(
            "/themes/{slug}/export-zip",
            get(routes::themes::export_theme_zip),
        )
        .route(
            "/themes/{slug}/layout/{target}",
            get(routes::themes::get_theme_layout)
                .put(routes::themes::put_theme_layout)
                .delete(routes::themes::delete_theme_layout),
        )
        .route(
            "/themes/{slug}/layout-export",
            get(routes::themes::export_theme_layouts),
        )
        .route(
            "/themes/{slug}/layout-import",
            post(routes::themes::import_theme_layouts),
        )
        .route(
            "/patterns",
            get(routes::themes::list_layout_patterns).post(routes::themes::create_layout_pattern),
        )
        .route(
            "/patterns/{id}",
            delete(routes::themes::delete_layout_pattern),
        )
        // Module: Shop (Public storefront cart/checkout + Admin products/coupons/orders)
        .route(
            "/public/shop/products",
            get(routes::shop::public_list_products),
        )
        .route("/public/shop/cart", get(routes::shop::public_get_cart))
        .route(
            "/public/shop/cart/items",
            post(routes::shop::public_upsert_cart_item),
        )
        .route(
            "/public/shop/cart/items/{variant_id}",
            delete(routes::shop::public_remove_cart_item),
        )
        .route(
            "/public/shop/cart/coupon",
            post(routes::shop::public_apply_coupon),
        )
        .route(
            "/public/shop/shipping-quotes",
            post(routes::shop::public_shipping_quotes),
        )
        .route("/public/shop/checkout", post(routes::shop::public_checkout))
        .route(
            "/shop/config",
            get(routes::shop::admin_get_shop_config).put(routes::shop::admin_put_shop_config),
        )
        .route(
            "/shop/products",
            get(routes::shop::admin_list_products).post(routes::shop::admin_create_product),
        )
        .route(
            "/shop/products/{id}",
            put(routes::shop::admin_update_product).delete(routes::shop::admin_delete_product),
        )
        .route(
            "/shop/coupons",
            get(routes::shop::admin_list_coupons).post(routes::shop::admin_create_coupon),
        )
        .route(
            "/shop/coupons/{id}",
            delete(routes::shop::admin_delete_coupon),
        )
        .route("/shop/orders", get(routes::shop::admin_list_orders))
        .route(
            "/shop/orders/{id}/status",
            put(routes::shop::admin_update_order_status),
        )
        .route(
            "/shop/orders/{id}/payment-verify",
            post(routes::shop::admin_verify_order_payment),
        )
        .route(
            "/shop/orders/{id}/payment-refund",
            post(routes::shop::admin_refund_order_payment),
        )
        // Module: Company (Public contact form + Admin leads inbox)
        .route(
            "/public/contact",
            post(routes::company::public_submit_contact),
        )
        .route("/company/leads", get(routes::company::admin_list_leads))
        .route(
            "/company/leads/{id}/status",
            put(routes::company::admin_update_lead_status),
        )
        .route(
            "/company/leads/{id}",
            delete(routes::company::admin_delete_lead),
        )
        // Module: Portfolio (Projects, Gallery & Case Studies)
        .route(
            "/portfolio/projects",
            get(routes::portfolio::admin_list_projects)
                .post(routes::portfolio::admin_create_project),
        )
        .route(
            "/portfolio/projects/{id}",
            put(routes::portfolio::admin_update_project)
                .delete(routes::portfolio::admin_delete_project),
        )
        // Webhooks (SSRF-guarded, HMAC-SHA256)
        .route(
            "/webhooks",
            get(routes::webhooks::list_webhooks).post(routes::webhooks::create_webhook),
        )
        .route(
            "/webhooks/{id}",
            put(routes::webhooks::update_webhook).delete(routes::webhooks::delete_webhook),
        )
        .route(
            "/webhooks/{id}/deliveries",
            get(routes::webhooks::list_deliveries),
        )
        .route("/webhooks/{id}/test", post(routes::webhooks::test_webhook))
        // Backup & Restore (.tar.zst)
        .route(
            "/backups",
            get(routes::backups::get_backups).post(routes::backups::post_backup),
        )
        .route(
            "/backups/{filename}/download",
            get(routes::backups::download_backup),
        )
        .route(
            "/backups/{filename}/restore",
            post(routes::backups::post_restore_backup),
        )
        .route(
            "/backups/{filename}",
            delete(routes::backups::delete_backup),
        )
        // WebAssembly Plugins (Wasmtime Sandbox + Permission Approval + Phase E3 Extension Points)
        .route("/plugins", get(routes::plugins::list_plugins))
        .route(
            "/plugins/capabilities",
            get(routes::plugins::get_plugin_capabilities),
        )
        .route(
            "/plugins/widgets",
            get(routes::plugins::list_plugin_widgets),
        )
        .route(
            "/plugins/cron-runs",
            get(routes::plugins::list_plugin_cron_runs),
        )
        .route(
            "/plugins/{slug}/cron/{job_name}/run",
            post(routes::plugins::trigger_plugin_cron_run),
        )
        .route(
            "/plugins/{slug}/admin-pages/{page_slug}",
            get(routes::plugins::get_plugin_admin_page)
                .post(routes::plugins::post_plugin_admin_page),
        )
        .route(
            "/plugins/{slug}/iframe/{*asset}",
            get(routes::plugins::serve_plugin_iframe_asset),
        )
        .route(
            "/plugins/install-bundled/{slug}",
            post(routes::plugins::install_bundled_plugin),
        )
        .route(
            "/plugins/{slug}/approve",
            post(routes::plugins::approve_plugin),
        )
        .route(
            "/plugins/{slug}/enable",
            post(routes::plugins::enable_plugin),
        )
        .route(
            "/plugins/{slug}/disable",
            post(routes::plugins::disable_plugin),
        )
        .route(
            "/plugins/{slug}/settings",
            put(routes::plugins::update_plugin_settings),
        )
        .route("/plugins/{slug}", delete(routes::plugins::uninstall_plugin))
        // Plugin REST API endpoints (`/api/v1/ext/{slug}/{*subpath}`, dynamic per-route auth)
        .route(
            "/ext/{slug}/{*subpath}",
            get(routes::plugins::handle_plugin_api_route)
                .post(routes::plugins::handle_plugin_api_route)
                .put(routes::plugins::handle_plugin_api_route)
                .patch(routes::plugins::handle_plugin_api_route)
                .delete(routes::plugins::handle_plugin_api_route),
        )
        // Extension Ecosystem (Spec v1): External Install, Trust Keys, Registries, Rollback
        .route(
            "/extensions/policy",
            get(routes::extensions::get_extension_policy)
                .put(routes::extensions::put_extension_policy),
        )
        .route(
            "/extensions/trusted-keys",
            get(routes::extensions::list_trusted_keys).post(routes::extensions::add_trusted_key),
        )
        .route(
            "/extensions/trusted-keys/{id}",
            delete(routes::extensions::delete_trusted_key),
        )
        .route(
            "/extensions/registries",
            get(routes::extensions::list_registries).post(routes::extensions::create_registry),
        )
        .route(
            "/extensions/registries/{id}/sync",
            post(routes::extensions::sync_registry),
        )
        .route(
            "/extensions/registries/{id}",
            delete(routes::extensions::delete_registry),
        )
        .route(
            "/extensions/inspect-source",
            post(routes::extensions::inspect_external_source),
        )
        .route(
            "/extensions/staging/{stage_id}/preview/{*path}",
            get(routes::extensions::get_staged_preview_asset),
        )
        .route(
            "/extensions/commit/{stage_id}",
            post(routes::extensions::commit_staged_extension),
        )
        .route(
            "/extensions/{kind}/{slug}/versions",
            get(routes::extensions::list_extension_versions),
        )
        .route(
            "/extensions/{kind}/{slug}/rollback",
            post(routes::extensions::rollback_extension),
        )
        .layer(DefaultBodyLimit::max(1024 * 1024));

    let ext_upload_router = Router::new()
        .route(
            "/extensions/inspect-upload",
            post(routes::extensions::inspect_uploaded_extension),
        )
        .layer(DefaultBodyLimit::max(13 * 1024 * 1024));

    json_router
        .merge(media_upload_router)
        .merge(theme_upload_router)
        .merge(plugin_upload_router)
        .merge(ext_upload_router)
}
