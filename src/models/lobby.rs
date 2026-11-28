use mongodb::bson::oid::ObjectId;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum LobbyMode {
    #[default]
    Solo,
    Duo,
    Trio,
    Squad,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum GameMode {
    #[default]
    #[serde(rename = "BATTEL_ROYAL", alias = "BATTLE_ROYAL", alias = "Battle Royal")]
    BattelRoyal,
    #[serde(rename = "CS_MODE", alias = "CS Mode")]
    CsMode,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum SlotStatus {
    #[default]
    #[serde(rename = "OPEN")]
    Open,
    #[serde(rename = "PROCCESSING", alias = "PROCESSING")]
    Proccessing,
    #[serde(rename = "BOOKED")]
    Booked,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum PaymentStatus {
    #[default]
    #[serde(rename = "PENDING")]
    Pending,
    #[serde(rename = "COMPLETED")]
    Completed,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PrizePoolEntry {
    pub position: i32,
    pub price: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TeamEntry {
    pub team_name: String,
    pub slot_number: i32,
    pub no_of_players: i32,
    #[serde(default)]
    pub slot_status: SlotStatus,
    #[serde(default)]
    pub payment_status: PaymentStatus,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        rename = "paymentProoFileURL"
    )]
    pub payment_proof_file_url: Option<String>,
    #[serde(default)]
    pub teammates: Vec<String>,
}

/// MongoDB Lobby schema.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Lobby {
    #[serde(rename = "_id", skip_serializing_if = "Option::is_none")]
    pub id: Option<ObjectId>,
    pub name: String,
    #[serde(default)]
    pub lobby_mode: LobbyMode,
    #[serde(default)]
    pub game_mode: GameMode,
    #[serde(default)]
    pub entry_fee: f64,
    #[serde(default)]
    pub no_of_matches: i32,
    #[serde(default)]
    pub no_of_slots: i32,
    #[serde(default)]
    pub start_time: String,
    #[serde(default)]
    pub idp_time: String,
    #[serde(default)]
    pub price_pool_distribution: Vec<PrizePoolEntry>,
    #[serde(default)]
    pub teams: Vec<TeamEntry>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub organization_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub created_by: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateLobbyRequest {
    pub name: String,
    pub lobby_mode: LobbyMode,
    pub game_mode: GameMode,
    pub entry_fee: f64,
    pub no_of_matches: i32,
    pub no_of_slots: i32,
    #[serde(default)]
    pub start_time: String,
    #[serde(default)]
    pub idp_time: String,
    #[serde(default)]
    pub price_pool_distribution: Option<Vec<PrizePoolEntry>>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateLobbyRequest {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub lobby_mode: Option<LobbyMode>,
    #[serde(default)]
    pub game_mode: Option<GameMode>,
    #[serde(default)]
    pub entry_fee: Option<f64>,
    #[serde(default)]
    pub no_of_matches: Option<i32>,
    #[serde(default)]
    pub no_of_slots: Option<i32>,
    #[serde(default)]
    pub start_time: Option<String>,
    #[serde(default)]
    pub idp_time: Option<String>,
    #[serde(default)]
    pub price_pool_distribution: Option<Vec<PrizePoolEntry>>,
    #[serde(default)]
    pub teams: Option<Vec<TeamEntry>>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LobbyPublic {
    pub id: String,
    pub name: String,
    pub lobby_mode: LobbyMode,
    pub game_mode: GameMode,
    pub entry_fee: f64,
    pub no_of_matches: i32,
    pub no_of_slots: i32,
    pub start_time: String,
    pub idp_time: String,
    pub price_pool_distribution: Vec<PrizePoolEntry>,
    pub teams: Vec<TeamEntry>,
}

impl From<Lobby> for LobbyPublic {
    fn from(lobby: Lobby) -> Self {
        Self {
            id: lobby.id.map(|id| id.to_hex()).unwrap_or_default(),
            name: lobby.name,
            lobby_mode: lobby.lobby_mode,
            game_mode: lobby.game_mode,
            entry_fee: lobby.entry_fee,
            no_of_matches: lobby.no_of_matches,
            no_of_slots: lobby.no_of_slots,
            start_time: lobby.start_time,
            idp_time: lobby.idp_time,
            price_pool_distribution: lobby.price_pool_distribution,
            teams: lobby.teams,
        }
    }
}
