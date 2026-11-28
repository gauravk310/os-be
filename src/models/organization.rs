use mongodb::bson::oid::ObjectId;
use serde::{Deserialize, Serialize};

/// MongoDB Organization schema.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Organization {
    #[serde(rename = "_id", skip_serializing_if = "Option::is_none")]
    pub id: Option<ObjectId>,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none", rename = "logoURL")]
    pub logo_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instagram: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub owner_id: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct OrganizationPublic {
    pub id: String,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none", rename = "logoURL")]
    pub logo_url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub instagram: Option<String>,
}

impl From<Organization> for OrganizationPublic {
    fn from(org: Organization) -> Self {
        Self {
            id: org.id.map(|id| id.to_hex()).unwrap_or_default(),
            name: org.name,
            logo_url: org.logo_url,
            instagram: org.instagram,
        }
    }
}
