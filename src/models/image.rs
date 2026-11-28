use mongodb::bson::oid::ObjectId;
use serde::{Deserialize, Serialize};

/// MongoDB ImageRecord schema storing the Cloudinary object path and metadata.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ImageRecord {
    #[serde(rename = "_id", skip_serializing_if = "Option::is_none")]
    pub id: Option<ObjectId>,
    pub path: String,
    pub content_type: String,
    pub size: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub uploaded_by: Option<String>,
    pub created_at: u64,
}

#[derive(Debug, Serialize)]
pub struct UploadImageResponse {
    pub path: String,
    pub content_type: String,
    pub size: u64,
}

#[derive(Debug, Deserialize)]
pub struct SignedUrlQuery {
    pub path: String,
    #[serde(default)]
    pub expires_in: Option<u64>,
}

#[derive(Debug, Serialize)]
pub struct SignedUrlResponse {
    pub path: String,
    pub url: String,
    pub expires_in: u64,
}
