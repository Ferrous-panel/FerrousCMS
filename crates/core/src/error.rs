use thiserror::Error;

#[derive(Debug, Error)]
pub enum CoreError {
    #[error("validation error: {0}")]
    Validation(String),
    #[error("unauthorized: {0}")]
    Unauthorized(String),
    #[error("forbidden: {0}")]
    Forbidden(String),
    #[error("not found: {0}")]
    NotFound(String),
    #[error("conflict: {0}")]
    Conflict(String),
    #[error("rate limited: retry after {retry_after_secs}s")]
    RateLimited { retry_after_secs: u64 },
    #[error("configuration error: {0}")]
    Config(String),
    #[error("database error: {0}")]
    Database(String),
    #[error("internal error: {0}")]
    Internal(String),
}

impl From<sqlx::Error> for CoreError {
    fn from(err: sqlx::Error) -> Self {
        match &err {
            sqlx::Error::RowNotFound => Self::NotFound("record not found".to_string()),
            sqlx::Error::Database(db_err) => {
                let code = db_err.code().unwrap_or_default();
                // 23505 = PostgreSQL unique violation; 2067 / 1555 = SQLite unique/pk constraint
                if code == "23505" || code == "2067" || code == "1555" {
                    return Self::Conflict("resource already exists".to_string());
                }
                tracing::error!(error = %err, "database query failed");
                Self::Database("database operation failed".to_string())
            }
            _ => {
                tracing::error!(error = %err, "database transport or pool error");
                Self::Database("database operation failed".to_string())
            }
        }
    }
}

impl From<std::io::Error> for CoreError {
    fn from(err: std::io::Error) -> Self {
        tracing::error!(error = %err, "I/O operation failed");
        Self::Internal("internal I/O failure".to_string())
    }
}
