use std::collections::BTreeMap;
use std::time::{SystemTime, UNIX_EPOCH};

use reqwest::multipart::{Form, Part};
use serde::Deserialize;
use sha1::{Digest, Sha1};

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

pub fn extension_for_image(content_type: &str, filename: Option<&str>) -> Option<&'static str> {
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
