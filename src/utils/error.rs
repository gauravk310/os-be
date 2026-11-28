use axum::{http::StatusCode, Json};

use crate::models::ErrorResponse;

pub fn error_json(
    status: StatusCode,
    msg: impl Into<String>,
) -> (StatusCode, Json<ErrorResponse>) {
    let message = msg.into();
    if status.is_server_error() {
        tracing::error!(%status, error = %message, "Internal server error");
    } else if status.is_client_error() {
        tracing::debug!(%status, error = %message, "Client error");
    }
    (status, Json(ErrorResponse { error: message }))
}
