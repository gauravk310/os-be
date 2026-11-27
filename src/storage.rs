use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use axum::{
    extract::{Multipart, Query, State},
    http::{HeaderMap, StatusCode},
    Json,
};
use reqwest::multipart::{Form, Part};
use serde::Deserialize;
use sha1::{Digest, Sha1};
use uuid::Uuid;

use crate::auth::{authenticate_user, error_json, AppState};
use crate::models::{ErrorResponse, ImageRecord, SignedUrlQuery, SignedUrlResponse, UploadImageResponse};

const MAX_IMAGE_BYTES: usize = 10 * 1024 * 1024; // 10 MB
const DEFAULT_SIGNED_URL_TTL_SECS: u64 = 300; // 5 minutes
const MIN_SIGNED_URL_TTL_SECS: u64 = 30;
const MAX_SIGNED_URL_TTL_SECS: u64 = 3600; // 1 hour

#[derive(Clone)]
pub struct CloudinaryStorage {
    http: reqwest::Client,
    cloud_name: String,
    api_key: String,
    api_secret: String,
}

#[derive(Debug, Deserialize)]
struct CloudinaryUploadResponse {
    public_id: String,
    #[serde(default)]
    format: String,
    #[serde(default)]
    bytes: u64,
}

impl CloudinaryStorage {
    /// Initializes Cloudinary storage from environment variables.
    /// Returns `None` if any required variable is missing.
    pub fn from_env() -> Option<Self> {
        let cloud_name = std::env::var("CLOUDINARY_CLOUD_NAME")
            .ok()
            .filter(|v| !v.is_empty())?;
        let api_key = std::env::var("CLOUDINARY_API_KEY")
            .ok()
            .filter(|v| !v.is_empty())?;
        let api_secret = std::env::var("CLOUDINARY_API_SECRET")
            .ok()
            .filter(|v| !v.is_empty())?;

        Some(Self {
            http: reqwest::Client::new(),
            cloud_name,
            api_key,
            api_secret,
        })
    }

    /// Computes Cloudinary's SHA-1 parameter signature:
    /// sorted `key=value` pairs joined by `&`, suffixed with `api_secret`.
    fn sign_params(&self, params: &BTreeMap<&str, String>) -> String {
        let to_sign = params
            .iter()
            .map(|(k, v)| format!("{k}={v}"))
            .collect::<Vec<_>>()
            .join("&");

        let mut hasher = Sha1::new();
        hasher.update(to_sign.as_bytes());
        hasher.update(self.api_secret.as_bytes());
        hex::encode(hasher.finalize())
    }

    pub async fn upload_authenticated(
        &self,
        folder: &str,
        public_id: &str,
        bytes: Vec<u8>,
        filename: String,
        content_type: &str,
    ) -> Result<(String, u64), String> {
        let timestamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs()
            .to_string();

        let mut sign_map = BTreeMap::new();
        sign_map.insert("folder", folder.to_string());
        sign_map.insert("public_id", public_id.to_string());
        sign_map.insert("timestamp", timestamp.clone());
        sign_map.insert("type", "authenticated".to_string());

        let signature = self.sign_params(&sign_map);

        let file_part = Part::bytes(bytes)
            .file_name(filename)
            .mime_str(content_type)
            .map_err(|e| format!("Invalid mime type: {e}"))?;

        let form = Form::new()
            .part("file", file_part)
            .text("api_key", self.api_key.clone())
            .text("folder", folder.to_string())
            .text("public_id", public_id.to_string())
            .text("timestamp", timestamp)
            .text("type", "authenticated".to_string())
            .text("signature", signature);

        let url = format!(
            "https://api.cloudinary.com/v1_1/{}/image/upload",
            self.cloud_name
        );

        let resp = self
            .http
            .post(&url)
            .multipart(form)
            .send()
            .await
            .map_err(|e| format!("Cloudinary request error: {e}"))?;

        if !resp.status().is_success() {
            let status = resp.status();
            let body = resp.text().await.unwrap_or_default();
            return Err(format!("Cloudinary upload failed ({status}): {body}"));
        }

        let parsed: CloudinaryUploadResponse = resp
            .json()
            .await
            .map_err(|e| format!("Failed to parse Cloudinary response: {e}"))?;

        let stored_path = if parsed.format.is_empty() {
            parsed.public_id
        } else {
            format!("{}.{}", parsed.public_id, parsed.format)
        };

        Ok((stored_path, parsed.bytes))
    }

    /// Generates a short-lived signed download URL using Cloudinary's `image/download` endpoint.
    pub fn signed_download_url(&self, path: &str, expires_in_secs: u64) -> String {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        let expires_at = (now + expires_in_secs).to_string();
        let timestamp = now.to_string();

        // Strip extension if present to get the Cloudinary public_id, and extract format if any.
        let (public_id, format) = match path.rsplit_once('.') {
            Some((id, ext)) if !id.is_empty() && !ext.contains('/') => (id, Some(ext)),
            _ => (path, None),
        };

        let mut params = BTreeMap::new();
        params.insert("expires_at", expires_at.clone());
        if let Some(fmt) = format {
            params.insert("format", fmt.to_string());
        }
        params.insert("public_id", public_id.to_string());
        params.insert("timestamp", timestamp.clone());
        params.insert("type", "authenticated".to_string());

        let signature = self.sign_params(&params);

        let mut serializer = url::form_urlencoded::Serializer::new(String::new());
        serializer.append_pair("api_key", &self.api_key);
        serializer.append_pair("expires_at", &expires_at);
        if let Some(fmt) = format {
            serializer.append_pair("format", fmt);
        }
        serializer.append_pair("public_id", public_id);
        serializer.append_pair("signature", &signature);
        serializer.append_pair("timestamp", &timestamp);
        serializer.append_pair("type", "authenticated");

        format!(
            "https://api.cloudinary.com/v1_1/{}/image/download?{}",
            self.cloud_name,
            serializer.finish()
        )
    }
}

fn extension_for_image(content_type: &str, filename: Option<&str>) -> Option<&'static str> {
    match content_type {
        "image/jpeg" | "image/jpg" => Some("jpg"),
        "image/png" => Some("png"),
        "image/webp" => Some("webp"),
        "image/gif" => Some("gif"),
        "image/avif" => Some("avif"),
        "application/octet-stream" | "" => {
            let ext = filename
                .and_then(|name| name.rsplit('.').next())
                .map(|s| s.to_ascii_lowercase());
            match ext.as_deref() {
                Some("jpg") | Some("jpeg") => Some("jpg"),
                Some("png") => Some("png"),
                Some("webp") => Some("webp"),
                Some("gif") => Some("gif"),
                Some("avif") => Some("avif"),
                _ => None,
            }
        }
        _ => None,
    }
}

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
