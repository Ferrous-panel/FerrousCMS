use crate::error::CoreError;
use sqlx::migrate::Migrator;
use sqlx::postgres::{PgPool, PgPoolOptions};
use sqlx::sqlite::{
    SqliteConnectOptions, SqliteJournalMode, SqlitePool, SqlitePoolOptions, SqliteSynchronous,
};
use std::path::Path;
use std::str::FromStr;
use std::time::Duration;

static SQLITE_MIGRATOR: Migrator = sqlx::migrate!("../../migrations/sqlite");
static POSTGRES_MIGRATOR: Migrator = sqlx::migrate!("../../migrations/postgres");

#[derive(Debug, Clone)]
pub enum DbPool {
    Sqlite(SqlitePool),
    Postgres(PgPool),
}

impl DbPool {
    pub async fn connect(database_url: &str, max_connections: u32) -> Result<Self, CoreError> {
        let trimmed = database_url.trim();
        if trimmed.starts_with("postgres://") || trimmed.starts_with("postgresql://") {
            let pool = PgPoolOptions::new()
                .max_connections(max_connections.max(2))
                .acquire_timeout(Duration::from_secs(10))
                .connect(trimmed)
                .await
                .map_err(|e| {
                    tracing::error!(error = %e, "failed to connect to PostgreSQL");
                    CoreError::Database("failed to connect to PostgreSQL".to_string())
                })?;
            Ok(Self::Postgres(pool))
        } else if trimmed.starts_with("sqlite:") {
            ensure_sqlite_parent_dir(trimmed)?;
            let opts = SqliteConnectOptions::from_str(trimmed)
                .map_err(|e| CoreError::Config(format!("invalid SQLite DATABASE_URL: {e}")))?
                .create_if_missing(true)
                .foreign_keys(true)
                .journal_mode(SqliteJournalMode::Wal)
                .synchronous(SqliteSynchronous::Normal)
                .busy_timeout(Duration::from_secs(5));
            let pool = SqlitePoolOptions::new()
                .max_connections(max_connections.max(1))
                .acquire_timeout(Duration::from_secs(10))
                .connect_with(opts)
                .await
                .map_err(|e| {
                    tracing::error!(error = %e, "failed to connect to SQLite");
                    CoreError::Database("failed to connect to SQLite".to_string())
                })?;
            Ok(Self::Sqlite(pool))
        } else {
            Err(CoreError::Config(
                "DATABASE_URL must start with 'sqlite:' or 'postgres://' or 'postgresql://'"
                    .to_string(),
            ))
        }
    }

    pub async fn migrate(&self) -> Result<(), CoreError> {
        match self {
            Self::Sqlite(pool) => SQLITE_MIGRATOR.run(pool).await.map_err(|e| {
                tracing::error!(error = %e, "SQLite migration failed");
                CoreError::Database("SQLite database migration failed".to_string())
            }),
            Self::Postgres(pool) => POSTGRES_MIGRATOR.run(pool).await.map_err(|e| {
                tracing::error!(error = %e, "PostgreSQL migration failed");
                CoreError::Database("PostgreSQL database migration failed".to_string())
            }),
        }
    }

    pub async fn ping(&self) -> Result<(), CoreError> {
        match self {
            Self::Sqlite(pool) => {
                sqlx::query("SELECT 1").execute(pool).await?;
            }
            Self::Postgres(pool) => {
                sqlx::query("SELECT 1").execute(pool).await?;
            }
        }
        Ok(())
    }

    pub const fn driver_name(&self) -> &'static str {
        match self {
            Self::Sqlite(_) => "sqlite",
            Self::Postgres(_) => "postgres",
        }
    }
}

fn ensure_sqlite_parent_dir(url: &str) -> Result<(), CoreError> {
    if url.contains(":memory:") || url.contains("mode=memory") {
        return Ok(());
    }
    let without_scheme = url
        .strip_prefix("sqlite://")
        .or_else(|| url.strip_prefix("sqlite:"))
        .unwrap_or(url);
    let path_part = without_scheme.split('?').next().unwrap_or(without_scheme);
    if path_part.is_empty() || path_part == ":memory:" {
        return Ok(());
    }
    if let Some(parent) = Path::new(path_part).parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)?;
        }
    }
    Ok(())
}
