use mongodb::bson::oid::ObjectId;
use serde::{Deserialize, Serialize};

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
