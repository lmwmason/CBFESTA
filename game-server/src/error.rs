use axum::{Json, http::StatusCode, response::{IntoResponse, Response}};
use serde_json::json;

#[derive(Debug)]
pub struct ApiError(pub StatusCode, pub String);
pub type ApiResult<T> = Result<T, ApiError>;

impl ApiError {
    pub fn bad(msg: impl Into<String>) -> Self { Self(StatusCode::BAD_REQUEST, msg.into()) }
    pub fn unauthorized() -> Self { Self(StatusCode::UNAUTHORIZED, "Authentication required".into()) }
    pub fn forbidden() -> Self { Self(StatusCode::FORBIDDEN, "Not authorized".into()) }
    pub fn conflict(msg: impl Into<String>) -> Self { Self(StatusCode::CONFLICT, msg.into()) }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (self.0, Json(json!({ "error": self.1 }))).into_response()
    }
}

impl From<sqlx::Error> for ApiError {
    fn from(e: sqlx::Error) -> Self {
        tracing::error!("db: {e}");
        Self(StatusCode::INTERNAL_SERVER_ERROR, "Database error".into())
    }
}
