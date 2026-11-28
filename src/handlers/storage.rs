use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use axum::{
    extract::{Multipart, Query, State},
    http::{HeaderMap, StatusCode},
    Json,
};
use uuid::Uuid;

use crate::auth::authenticate_user;
use crate::models::{
    ErrorResponse, ImageRecord, SignedUrlQuery, SignedUrlResponse, UploadImageResponse,
};
use crate::state::AppState;
use crate::utils::{error_json, extension_for_image};

const MAX_IMAGE_BYTES: usize = 10 * 1024 * 1024; // 10 MB
const DEFAULT_SIGNED_URL_TTL_SECS: u64 = 300; // 5 minutes
const MIN_SIGNED_URL_TTL_SECS: u64 = 30;
const MAX_SIGNED_URL_TTL_SECS: u64 = 3600; // 1 hour

/// POST /api/images/upload
/// Uploads an image to Cloudinary as `authenticated`, stores the path in MongoDB, and returns it.
pub async fn upload_image(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    mut multipart: Multipart,
) -> Result<(StatusCode, Json<UploadImageResponse>), (StatusCode, Json<ErrorResponse>)> {
    let user = authenticate_user(&state, &headers).await?;

    let cloudinary = state.cloudinary.as_ref().ok_or_else(|| {
        error_json(
            StatusCode::SERVICE_UNAVAILABLE,
            "Cloudinary storage is not configured",
        )
    })?;

    let mut file_bytes: Option<Vec<u8>> = None;
    let mut file_content_type = String::new();
    let mut file_name: Option<String> = None;

    while let Some(field) = multipart
        .next_field()
        .await
        .map_err(|e| error_json(StatusCode::BAD_REQUEST, format!("Invalid multipart data: {e}")))?
    {
        if field.name() != Some("file") {
            continue;
        }

        file_name = field.file_name().map(|s| s.to_string());
        file_content_type = field.content_type().unwrap_or("").to_string();

        let bytes = field
            .bytes()
            .await
            .map_err(|e| error_json(StatusCode::BAD_REQUEST, format!("Failed to read file: {e}")))?;

        if bytes.len() > MAX_IMAGE_BYTES {
            return Err(error_json(
                StatusCode::PAYLOAD_TOO_LARGE,
                "Image exceeds 10 MB limit",
            ));
        }

        file_bytes = Some(bytes.to_vec());
        break;
    }

    let bytes = file_bytes
        .filter(|b| !b.is_empty())
        .ok_or_else(|| error_json(StatusCode::BAD_REQUEST, "Image file field 'file' is required"))?;

    let ext = extension_for_image(&file_content_type, file_name.as_deref()).ok_or_else(|| {
        error_json(
            StatusCode::BAD_REQUEST,
            "Unsupported image type. Allowed: jpeg, png, webp, gif, avif",
        )
    })?;

    let normalized_content_type = match ext {
        "jpg" => "image/jpeg",
        "png" => "image/png",
        "webp" => "image/webp",
        "gif" => "image/gif",
        "avif" => "image/avif",
        _ => "application/octet-stream",
    };

    let user_id = user.id.map(|id| id.to_hex()).unwrap_or_else(|| "anon".to_string());
    let folder = format!("uploads/{user_id}");
    let public_id = Uuid::new_v4().to_string();
    let upload_filename = file_name.unwrap_or_else(|| format!("{public_id}.{ext}"));
    let fallback_size = bytes.len() as u64;

    let (stored_path, uploaded_bytes) = cloudinary
        .upload_authenticated(&folder, &public_id, bytes, upload_filename, normalized_content_type)
        .await
        .map_err(|e| error_json(StatusCode::BAD_GATEWAY, e))?;

    let size = if uploaded_bytes > 0 {
        uploaded_bytes
    } else {
        fallback_size
    };

    let created_at = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();

    let record = ImageRecord {
        id: None,
        path: stored_path.clone(),
        content_type: normalized_content_type.to_string(),
        size,
        uploaded_by: user.id.map(|id| id.to_hex()),
        created_at,
    };

    state
        .images
        .insert_one(&record)
        .await
        .map_err(|e| error_json(StatusCode::INTERNAL_SERVER_ERROR, format!("DB error: {e}")))?;

    Ok((
        StatusCode::CREATED,
        Json(UploadImageResponse {
            path: stored_path,
            content_type: normalized_content_type.to_string(),
            size,
        }),
    ))
}

/// GET /api/images/signed-url?path=uploads/...&expires_in=300
/// Generates a short-lived signed Cloudinary URL for a stored image path.
pub async fn get_signed_url(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Query(query): Query<SignedUrlQuery>,
) -> Result<Json<SignedUrlResponse>, (StatusCode, Json<ErrorResponse>)> {
    let _user = authenticate_user(&state, &headers).await?;

    let cloudinary = state.cloudinary.as_ref().ok_or_else(|| {
        error_json(
            StatusCode::SERVICE_UNAVAILABLE,
            "Cloudinary storage is not configured",
        )
    })?;

    let path = query.path.trim().trim_start_matches('/').to_string();
    if path.is_empty() {
        return Err(error_json(
            StatusCode::BAD_REQUEST,
            "Query parameter 'path' is required",
        ));
    }

    let expires_in = query
        .expires_in
        .unwrap_or(DEFAULT_SIGNED_URL_TTL_SECS)
        .clamp(MIN_SIGNED_URL_TTL_SECS, MAX_SIGNED_URL_TTL_SECS);

    let url = cloudinary.signed_download_url(&path, expires_in);

    Ok(Json(SignedUrlResponse {
        path,
        url,
        expires_in,
    }))
}
