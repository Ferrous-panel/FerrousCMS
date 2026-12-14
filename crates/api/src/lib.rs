pub mod auth;
pub mod error;
pub mod middleware;
pub mod routes;

use axum::extract::DefaultBodyLimit;
use axum::routing::{delete, get, post, put};
use axum::Router;
use ferrous_cms_core::AppContext;

pub fn api_v1_router() -> Router<AppContext> {
    Router::new()
        .route("/health", get(routes::system::get_health))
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
        // Dashboard, site settings, modules & audit log
        .route("/system/overview", get(routes::system::get_overview))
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
        .layer(DefaultBodyLimit::max(1024 * 1024))
}
