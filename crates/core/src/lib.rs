pub mod config;
pub mod db;
pub mod error;
pub mod i18n;
pub mod models;
pub mod repo;
pub mod security;

use crate::config::Config;
use crate::db::DbPool;
use crate::error::CoreError;
use crate::models::{HealthStatus, CMS_VERSION};
use crate::security::RateLimiter;
use std::sync::Arc;
use std::time::{Duration, Instant};

#[derive(Debug, Clone)]
pub struct AppContext {
    pub config: Arc<Config>,
    pub db: DbPool,
    pub auth_rate_limiter: Arc<RateLimiter>,
    pub started_at: Instant,
}

impl AppContext {
    pub async fn init(config: Config) -> Result<Self, CoreError> {
        let db = DbPool::connect(&config.database_url, config.max_db_connections).await?;
        db.migrate().await?;
        Ok(Self {
            config: Arc::new(config),
            db,
            auth_rate_limiter: Arc::new(RateLimiter::new(8, Duration::from_secs(15 * 60), 4096)),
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
}
