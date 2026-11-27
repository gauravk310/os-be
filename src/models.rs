use mongodb::bson::oid::ObjectId;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    Superadmin,
    Organizer,
    Host,
    #[default]
    Player,
}

/// MongoDB User schema with email, password (hashed), name, phone, and role.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct User {
    #[serde(rename = "_id", skip_serializing_if = "Option::is_none")]
    pub id: Option<ObjectId>,
    pub name: String,
    pub email: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phone: Option<String>,
    pub password: String,
    #[serde(default)]
    pub role: Role,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub created_by: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct SignupRequest {
    pub name: String,
    pub email: String,
    #[serde(default)]
    pub phone: Option<String>,
    pub password: String,
    #[serde(default)]
    pub role: Option<Role>,
}

#[derive(Debug, Deserialize)]
pub struct CreateHostRequest {
    pub name: String,
    pub phone: String,
    pub email: String,
    pub password: String,
}

#[derive(Debug, Deserialize)]
pub struct LoginRequest {
    pub email: String,
    pub password: String,
}

#[derive(Debug, Serialize)]
pub struct UserPublic {
    pub id: String,
    pub name: String,
    pub email: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub phone: Option<String>,
    pub role: Role,
}

impl From<User> for UserPublic {
    fn from(user: User) -> Self {
        Self {
            id: user.id.map(|id| id.to_hex()).unwrap_or_default(),
            name: user.name,
            email: user.email,
            phone: user.phone,
            role: user.role,
        }
    }
}

#[derive(Debug, Serialize)]
pub struct AuthResponse {
    pub token: String,
    pub user: UserPublic,
}

#[derive(Debug, Serialize)]
pub struct ErrorResponse {
    pub error: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TeamFormat {
    Solo,
    Duo,
    Trio,
    Squad,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum LobbyMode {
    #[serde(rename = "Battle Royal", alias = "Battel Royal")]
    BattleRoyal,
    #[serde(rename = "CS Mode")]
    CsMode,
}

/// MongoDB Lobby schema.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Lobby {
    #[serde(rename = "_id", skip_serializing_if = "Option::is_none")]
    pub id: Option<ObjectId>,
    pub name: String,
    pub shift: String,
    pub time: String,
    pub price: f64,
    pub no_of_matches: u32,
    pub team_format: TeamFormat,
    pub mode: LobbyMode,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub created_by: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct CreateLobbyRequest {
    pub name: String,
    pub shift: String,
    pub time: String,
    pub price: f64,
    pub no_of_matches: u32,
    pub team_format: TeamFormat,
    pub mode: LobbyMode,
}

#[derive(Debug, Serialize)]
pub struct LobbyPublic {
    pub id: String,
    pub name: String,
    pub shift: String,
    pub time: String,
    pub price: f64,
    pub no_of_matches: u32,
    pub team_format: TeamFormat,
    pub mode: LobbyMode,
}

impl From<Lobby> for LobbyPublic {
    fn from(lobby: Lobby) -> Self {
        Self {
            id: lobby.id.map(|id| id.to_hex()).unwrap_or_default(),
            name: lobby.name,
            shift: lobby.shift,
            time: lobby.time,
            price: lobby.price,
            no_of_matches: lobby.no_of_matches,
            team_format: lobby.team_format,
            mode: lobby.mode,
        }
    }
}

/// MongoDB ImageRecord schema storing the R2 object path and metadata.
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
