pub mod backup;
pub mod cms_models;
pub mod cms_repo;
pub mod config;
pub mod db;
pub mod error;
pub mod extensions_repo;
pub mod i18n;
pub mod layout_builder;
pub mod media;
pub mod models;
pub mod modules_repo;
pub mod plugin_extensions;
pub mod plugins_repo;
pub mod repo;
pub mod security;
pub mod updater;
pub mod webhooks;

pub use ferrous_cms_extension_spec;
pub use ferrous_cms_mod_company;
pub use ferrous_cms_mod_news;
pub use ferrous_cms_mod_portfolio;
pub use ferrous_cms_mod_shop;
pub use ferrous_cms_plugin_host;
pub use ferrous_cms_plugin_sdk;
pub use ferrous_cms_theme;

use crate::config::Config;
use crate::db::DbPool;
use crate::error::CoreError;
use crate::models::{HealthStatus, CMS_VERSION};
use crate::security::RateLimiter;
use ferrous_cms_plugin_host::PluginRuntime;
use std::sync::Arc;
use std::time::{Duration, Instant};

#[derive(Debug, Clone)]
pub struct AppContext {
    pub config: Arc<Config>,
    pub db: DbPool,
    pub auth_rate_limiter: Arc<RateLimiter>,
    pub public_rate_limiter: Arc<RateLimiter>,
    pub plugin_runtime: Arc<PluginRuntime>,
    pub started_at: Instant,
}

impl AppContext {
    pub async fn init(config: Config) -> Result<Self, CoreError> {
        let db = DbPool::connect(&config.database_url, config.max_db_connections).await?;
        db.migrate().await?;
        let plugin_runtime = PluginRuntime::new().map_err(|e| {
            CoreError::Internal(format!("failed to init Wasmtime plugin runtime: {e}"))
        })?;
        Ok(Self {
            config: Arc::new(config),
            db,
            auth_rate_limiter: Arc::new(RateLimiter::new(8, Duration::from_secs(15 * 60), 4096)),
            public_rate_limiter: Arc::new(RateLimiter::new(30, Duration::from_secs(10 * 60), 4096)),
            plugin_runtime: Arc::new(plugin_runtime),
            started_at: Instant::now(),
        })
    }

    pub fn uptime_seconds(&self) -> u64 {
        self.started_at.elapsed().as_secs()
    }

    pub async fn health_status(&self) -> Result<HealthStatus, CoreError> {
        self.db.ping().await?;
        let settings = self.db.get_site_settings(&self.config.public_url).await?;
        Ok(HealthStatus {
            status: "ok".to_string(),
            service: "ferrous-cms".to_string(),
            version: CMS_VERSION.to_string(),
            db: "ok".to_string(),
            db_driver: self.db.driver_name().to_string(),
            installed: settings.installed_at.is_some(),
            uptime_seconds: self.uptime_seconds(),
            active_modules: settings.active_modules,
            active_theme: settings.active_theme,
        })
    }

    /// Runs one tick of the scheduled-content publisher (can be called by the background task or tests).
    pub async fn run_scheduled_publish_tick(&self) -> Result<Vec<String>, CoreError> {
        let published = self.db.publish_due_scheduled_entries().await?;
        for entry_id in &published {
            let _ = self
                .db
                .append_audit_log(
                    None,
                    "scheduler",
                    "127.0.0.1",
                    "entry.published",
                    "entry",
                    entry_id,
                    serde_json::json!({ "trigger": "scheduled" }),
                )
                .await;
            webhooks::dispatch_webhook_event(
                self.clone(),
                "entry.published",
                serde_json::json!({ "entryId": entry_id, "trigger": "scheduled" }),
            );
            self.run_plugin_action_hooks(
                "action:entry.published",
                serde_json::json!({ "entryId": entry_id, "trigger": "scheduled" }),
                "vi",
            )
            .await;
        }
        Ok(published)
    }

    /// Spawns a lightweight background scheduler publishing due scheduled entries and executing
    /// due sandboxed plugin cron jobs every 30s.
    pub fn spawn_background_scheduler(&self) -> tokio::task::JoinHandle<()> {
        let ctx = self.clone();
        tokio::spawn(async move {
            let mut interval = tokio::time::interval(Duration::from_secs(30));
            interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            loop {
                interval.tick().await;
                if let Err(err) = ctx.run_scheduled_publish_tick().await {
                    tracing::warn!(error = %err, "scheduled publish tick failed");
                }
                if let Err(err) = ctx.run_due_plugin_cron_tick().await {
                    tracing::warn!(error = %err, "plugin cron tick failed");
                }
            }
        })
    }
}
