use axum::http::{header, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use ferrous_cms_core::error::CoreError;
use serde::Serialize;
use uuid::Uuid;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ApiErrorEnvelope {
    pub error: String,
    pub code: &'static str,
    pub request_id: String,
}

#[derive(Debug)]
pub struct ApiError {
    pub inner: CoreError,
    pub request_id: String,
}

impl From<CoreError> for ApiError {
    fn from(inner: CoreError) -> Self {
        Self {
            inner,
            request_id: Uuid::now_v7().to_string(),
        }
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let (status, code, public_msg, retry_after) = match &self.inner {
            CoreError::Validation(msg) => (
                StatusCode::BAD_REQUEST,
                "validation_error",
                msg.clone(),
                None,
            ),
            CoreError::Unauthorized(msg) => {
                (StatusCode::UNAUTHORIZED, "unauthorized", msg.clone(), None)
            }
            CoreError::Forbidden(msg) => (StatusCode::FORBIDDEN, "forbidden", msg.clone(), None),
            CoreError::NotFound(msg) => (StatusCode::NOT_FOUND, "not_found", msg.clone(), None),
            CoreError::Conflict(msg) => (StatusCode::CONFLICT, "conflict", msg.clone(), None),
            CoreError::RateLimited { retry_after_secs } => (
                StatusCode::TOO_MANY_REQUESTS,
                "rate_limited",
                format!("Too many requests. Please retry after {retry_after_secs} seconds."),
                Some(*retry_after_secs),
            ),
            CoreError::Config(_) => (
                StatusCode::INTERNAL_SERVER_ERROR,
                "config_error",
                "Server configuration error".to_string(),
                None,
            ),
            CoreError::Database(_) => (
                StatusCode::INTERNAL_SERVER_ERROR,
                "database_error",
                "Database operation failed".to_string(),
                None,
            ),
            CoreError::Internal(_) => (
                StatusCode::INTERNAL_SERVER_ERROR,
                "internal_error",
                "An internal server error occurred".to_string(),
                None,
            ),
        };

        if status.is_server_error() {
            tracing::error!(request_id = %self.request_id, err = %self.inner, "API server error");
        }

        let body = ApiErrorEnvelope {
            error: public_msg,
            code,
            request_id: self.request_id.clone(),
        };
        let mut resp = (status, Json(body)).into_response();
        if let Ok(val) = HeaderValue::from_str(&self.request_id) {
            resp.headers_mut().insert("x-request-id", val);
        }
        if let Some(secs) = retry_after {
            if let Ok(val) = HeaderValue::from_str(&secs.to_string()) {
                resp.headers_mut().insert(header::RETRY_AFTER, val);
            }
        }
        resp
    }
}
