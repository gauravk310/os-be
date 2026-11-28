use axum::{http::StatusCode, Json};

use crate::models::ErrorResponse;

pub fn error_json(
    status: StatusCode,
    msg: impl Into<String>,
) -> (StatusCode, Json<ErrorResponse>) {
    (status, Json(ErrorResponse { error: msg.into() }))
}
