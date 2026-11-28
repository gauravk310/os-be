use axum::http::{header, HeaderValue, Method};
use tower_http::cors::{AllowOrigin, CorsLayer};

/// Builds a `CorsLayer` from `CORS_ALLOWED_ORIGINS` (comma-separated URLs).
/// Defaults to allowing any origin if unset, empty, or `"*"`.
pub fn cors_layer_from_env() -> CorsLayer {
    let raw = std::env::var("CORS_ALLOWED_ORIGINS").unwrap_or_default();
    let trimmed = raw.trim();

    let allow_origin = if trimmed.is_empty() || trimmed == "*" {
        if trimmed.is_empty() {
            eprintln!("Warning: CORS_ALLOWED_ORIGINS not set; allowing any origin.");
        }
        AllowOrigin::any()
    } else {
        let origins: Vec<HeaderValue> = trimmed
            .split(',')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|origin| {
                origin
                    .parse::<HeaderValue>()
                    .unwrap_or_else(|e| panic!("Invalid origin in CORS_ALLOWED_ORIGINS '{origin}': {e}"))
            })
            .collect();

        if origins.is_empty() {
            AllowOrigin::any()
        } else {
            AllowOrigin::list(origins)
        }
    };

    CorsLayer::new()
        .allow_origin(allow_origin)
        .allow_methods([
            Method::GET,
            Method::POST,
            Method::PUT,
            Method::PATCH,
            Method::DELETE,
            Method::OPTIONS,
        ])
        .allow_headers([header::AUTHORIZATION, header::CONTENT_TYPE, header::ACCEPT])
}
