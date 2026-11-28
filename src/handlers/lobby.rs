use std::collections::HashSet;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use axum::{
    extract::{Multipart, Path, State},
    http::{HeaderMap, StatusCode},
    Json,
};
use mongodb::bson::{doc, oid::ObjectId, to_bson};
use uuid::Uuid;

use crate::auth::authenticate_user;
use crate::models::lobby::{LobbyMode, SlotStatus, TeamEntry, UpdateLobbyRequest};
use crate::models::{CreateLobbyRequest, ErrorResponse, ImageRecord, Lobby, LobbyPublic, Role};
use crate::state::AppState;
use crate::utils::{error_json, extension_for_image};

/// GET /api/lobbies
pub async fn list_lobbies(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
) -> Result<Json<Vec<LobbyPublic>>, (StatusCode, Json<ErrorResponse>)> {
    let user = authenticate_user(&state, &headers).await?;

    let filter = if user.role == Role::Organizer || user.role == Role::Host {
        let user_id = user.id.map(|id| id.to_hex()).unwrap_or_default();
        if let Some(org_id) = user.organization_id {
            doc! { "$or": [{ "organizationId": org_id }, { "createdBy": user_id }] }
        } else {
            doc! { "createdBy": user_id }
        }
    } else {
        doc! {}
    };

    let mut cursor = state
        .lobbies
        .find(filter)
        .await
        .map_err(|e| error_json(StatusCode::INTERNAL_SERVER_ERROR, format!("DB error: {e}")))?;

    let mut lobbies = Vec::new();
    while cursor
        .advance()
        .await
        .map_err(|e| error_json(StatusCode::INTERNAL_SERVER_ERROR, format!("DB error: {e}")))?
    {
        if let Ok(lobby) = cursor.deserialize_current() {
            lobbies.push(LobbyPublic::from(lobby));
        }
    }

    Ok(Json(lobbies))
}

/// POST /api/lobbies
pub async fn create_lobby(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Json(payload): Json<CreateLobbyRequest>,
) -> Result<(StatusCode, Json<LobbyPublic>), (StatusCode, Json<ErrorResponse>)> {
    let user = authenticate_user(&state, &headers).await?;
    if user.role != Role::Host && user.role != Role::Superadmin {
        return Err(error_json(
            StatusCode::FORBIDDEN,
            "Only hosts can create lobbies",
        ));
    }

    let name = payload.name.trim().to_string();
    let start_time = payload.start_time.trim().to_string();
    let idp_time = payload.idp_time.trim().to_string();
    if name.is_empty() {
        return Err(error_json(StatusCode::BAD_REQUEST, "Name is required"));
    }
    if start_time.is_empty() {
        return Err(error_json(
            StatusCode::BAD_REQUEST,
            "Start time is required",
        ));
    }
    if idp_time.is_empty() {
        return Err(error_json(StatusCode::BAD_REQUEST, "IDP time is required"));
    }
    if payload.entry_fee < 0.0 || !payload.entry_fee.is_finite() {
        return Err(error_json(
            StatusCode::BAD_REQUEST,
            "Entry fee must be a valid non-negative number",
        ));
    }
    if payload.no_of_matches <= 0 {
        return Err(error_json(
            StatusCode::BAD_REQUEST,
            "Number of matches must be at least 1",
        ));
    }
    if payload.no_of_slots <= 0 {
        return Err(error_json(
            StatusCode::BAD_REQUEST,
            "Number of slots must be at least 1",
        ));
    }

    let price_pool_distribution = payload.price_pool_distribution.unwrap_or_default();
    for entry in &price_pool_distribution {
        if entry.position <= 0 || entry.position > payload.no_of_slots {
            return Err(error_json(
                StatusCode::BAD_REQUEST,
                "Prize pool position must be within 1..noOfSlots",
            ));
        }
        if entry.price < 0.0 || !entry.price.is_finite() {
            return Err(error_json(
                StatusCode::BAD_REQUEST,
                "Prize pool amount must be non-negative",
            ));
        }
    }

    let mut new_lobby = Lobby {
        id: None,
        name,
        lobby_mode: payload.lobby_mode,
        game_mode: payload.game_mode,
        entry_fee: payload.entry_fee,
        no_of_matches: payload.no_of_matches,
        no_of_slots: payload.no_of_slots,
        start_time,
        idp_time,
        price_pool_distribution,
        teams: Vec::new(),
        organization_id: user.organization_id.clone(),
        created_by: user.id.map(|id| id.to_hex()),
    };

    let insert_res = state
        .lobbies
        .insert_one(&new_lobby)
        .await
        .map_err(|e| error_json(StatusCode::INTERNAL_SERVER_ERROR, format!("DB error: {e}")))?;

    new_lobby.id = insert_res.inserted_id.as_object_id();

    Ok((StatusCode::CREATED, Json(LobbyPublic::from(new_lobby))))
}

/// GET /api/lobbies/:id
pub async fn get_lobby(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Result<Json<LobbyPublic>, (StatusCode, Json<ErrorResponse>)> {
    let _user = authenticate_user(&state, &headers).await?;

    let oid = ObjectId::parse_str(&id)
        .map_err(|_| error_json(StatusCode::BAD_REQUEST, "Invalid lobby id"))?;

    let lobby = state
        .lobbies
        .find_one(doc! { "_id": oid })
        .await
        .map_err(|e| error_json(StatusCode::INTERNAL_SERVER_ERROR, format!("DB error: {e}")))?
        .ok_or_else(|| error_json(StatusCode::NOT_FOUND, "Lobby not found"))?;

    Ok(Json(LobbyPublic::from(lobby)))
}

/// PATCH /api/lobbies/:id
pub async fn update_lobby(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(payload): Json<UpdateLobbyRequest>,
) -> Result<Json<LobbyPublic>, (StatusCode, Json<ErrorResponse>)> {
    let _user = authenticate_user(&state, &headers).await?;

    let oid = ObjectId::parse_str(&id)
        .map_err(|_| error_json(StatusCode::BAD_REQUEST, "Invalid lobby id"))?;

    let lobby = state
        .lobbies
        .find_one(doc! { "_id": oid })
        .await
        .map_err(|e| error_json(StatusCode::INTERNAL_SERVER_ERROR, format!("DB error: {e}")))?
        .ok_or_else(|| error_json(StatusCode::NOT_FOUND, "Lobby not found"))?;

    let mut set_doc = doc! {};
    if let Some(raw_name) = payload.name {
        let trimmed = raw_name.trim().to_string();
        if trimmed.is_empty() {
            return Err(error_json(StatusCode::BAD_REQUEST, "Name is required"));
        }
        set_doc.insert("name", trimmed);
    }
    if let Some(lm) = payload.lobby_mode {
        let val = to_bson(&lm)
            .map_err(|e| error_json(StatusCode::INTERNAL_SERVER_ERROR, format!("BSON error: {e}")))?;
        set_doc.insert("lobbyMode", val);
    }
    if let Some(gm) = payload.game_mode {
        let val = to_bson(&gm)
            .map_err(|e| error_json(StatusCode::INTERNAL_SERVER_ERROR, format!("BSON error: {e}")))?;
        set_doc.insert("gameMode", val);
    }
    if let Some(fee) = payload.entry_fee {
        if fee < 0.0 || !fee.is_finite() {
            return Err(error_json(
                StatusCode::BAD_REQUEST,
                "Entry fee must be a valid non-negative number",
            ));
        }
        set_doc.insert("entryFee", fee);
    }
    if let Some(matches) = payload.no_of_matches {
        if matches <= 0 {
            return Err(error_json(
                StatusCode::BAD_REQUEST,
                "Number of matches must be at least 1",
            ));
        }
        set_doc.insert("noOfMatches", matches);
    }
    let effective_slots = payload.no_of_slots.unwrap_or(lobby.no_of_slots);
    if let Some(slots) = payload.no_of_slots {
        if slots <= 0 {
            return Err(error_json(
                StatusCode::BAD_REQUEST,
                "Number of slots must be at least 1",
            ));
        }
        set_doc.insert("noOfSlots", slots);
    }
    if let Some(st) = payload.start_time {
        set_doc.insert("startTime", st.trim().to_string());
    }
    if let Some(it) = payload.idp_time {
        set_doc.insert("idpTime", it.trim().to_string());
    }
    if let Some(pool) = payload.price_pool_distribution {
        for entry in &pool {
            if entry.position <= 0 || entry.position > effective_slots {
                return Err(error_json(
                    StatusCode::BAD_REQUEST,
                    "Prize pool position must be within 1..noOfSlots",
                ));
            }
            if entry.price < 0.0 || !entry.price.is_finite() {
                return Err(error_json(
                    StatusCode::BAD_REQUEST,
                    "Prize pool amount must be non-negative",
                ));
            }
        }
        let pool_bson = to_bson(&pool)
            .map_err(|e| error_json(StatusCode::INTERNAL_SERVER_ERROR, format!("BSON error: {e}")))?;
        set_doc.insert("pricePoolDistribution", pool_bson);
    }

    if let Some(teams) = payload.teams {
        let teams_bson = to_bson(&teams)
            .map_err(|e| error_json(StatusCode::INTERNAL_SERVER_ERROR, format!("BSON error: {e}")))?;
        set_doc.insert("teams", teams_bson);
    }

    if !set_doc.is_empty() {
        state
            .lobbies
            .update_one(doc! { "_id": oid }, doc! { "$set": set_doc })
            .await
            .map_err(|e| error_json(StatusCode::INTERNAL_SERVER_ERROR, format!("DB error: {e}")))?;
    }

    let updated = state
        .lobbies
        .find_one(doc! { "_id": oid })
        .await
        .map_err(|e| error_json(StatusCode::INTERNAL_SERVER_ERROR, format!("DB error: {e}")))?
        .ok_or_else(|| error_json(StatusCode::NOT_FOUND, "Lobby not found"))?;

    Ok(Json(LobbyPublic::from(updated)))
}

const MAX_PUBLIC_PROOF_BYTES: usize = 10 * 1024 * 1024;

/// GET /api/public/lobbies/:id
/// Public endpoint for players opening the registration link.
pub async fn get_public_lobby(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> Result<Json<LobbyPublic>, (StatusCode, Json<ErrorResponse>)> {
    let oid = ObjectId::parse_str(&id)
        .map_err(|_| error_json(StatusCode::BAD_REQUEST, "Invalid lobby id"))?;

    let lobby = state
        .lobbies
        .find_one(doc! { "_id": oid })
        .await
        .map_err(|e| error_json(StatusCode::INTERNAL_SERVER_ERROR, format!("DB error: {e}")))?
        .ok_or_else(|| error_json(StatusCode::NOT_FOUND, "Lobby not found"))?;

    Ok(Json(LobbyPublic::from(lobby)))
}

/// POST /api/public/lobbies/:id/register
/// Public multipart endpoint for players to register their team & upload payment receipt.
pub async fn public_register_team(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    mut multipart: Multipart,
) -> Result<(StatusCode, Json<TeamEntry>), (StatusCode, Json<ErrorResponse>)> {
    let oid = ObjectId::parse_str(&id)
        .map_err(|_| error_json(StatusCode::BAD_REQUEST, "Invalid lobby id"))?;

    let lobby = state
        .lobbies
        .find_one(doc! { "_id": oid })
        .await
        .map_err(|e| error_json(StatusCode::INTERNAL_SERVER_ERROR, format!("DB error: {e}")))?
        .ok_or_else(|| error_json(StatusCode::NOT_FOUND, "Lobby not found"))?;

    let taken_slots: HashSet<i32> = lobby.teams.iter().map(|t| t.slot_number).collect();
    let next_slot = (1..=lobby.no_of_slots)
        .find(|s| !taken_slots.contains(s))
        .ok_or_else(|| error_json(StatusCode::BAD_REQUEST, "All slots in this lobby are full"))?;

    let mut team_name = String::new();
    let mut teammates_raw: Option<String> = None;
    let mut file_bytes: Option<Vec<u8>> = None;
    let mut file_content_type = String::new();
    let mut file_name: Option<String> = None;

    while let Some(field) = multipart
        .next_field()
        .await
        .map_err(|e| error_json(StatusCode::BAD_REQUEST, format!("Invalid multipart data: {e}")))?
    {
        match field.name() {
            Some("teamName") => {
                team_name = field
                    .text()
                    .await
                    .map_err(|e| error_json(StatusCode::BAD_REQUEST, format!("Invalid teamName: {e}")))?
                    .trim()
                    .to_string();
            }
            Some("teammates") => {
                teammates_raw = Some(
                    field
                        .text()
                        .await
                        .map_err(|e| error_json(StatusCode::BAD_REQUEST, format!("Invalid teammates: {e}")))?,
                );
            }
            Some("file") => {
                file_name = field.file_name().map(|s| s.to_string());
                file_content_type = field.content_type().unwrap_or("").to_string();
                let bytes = field
                    .bytes()
                    .await
                    .map_err(|e| error_json(StatusCode::BAD_REQUEST, format!("Failed to read file: {e}")))?;
                if bytes.len() > MAX_PUBLIC_PROOF_BYTES {
                    return Err(error_json(
                        StatusCode::PAYLOAD_TOO_LARGE,
                        "Image exceeds 10 MB limit",
                    ));
                }
                if !bytes.is_empty() {
                    file_bytes = Some(bytes.to_vec());
                }
            }
            _ => {}
        }
    }

    if team_name.is_empty() {
        return Err(error_json(StatusCode::BAD_REQUEST, "Team name is required"));
    }

    let no_of_players = match lobby.lobby_mode {
        LobbyMode::Solo => 1,
        LobbyMode::Duo => 2,
        LobbyMode::Trio => 3,
        LobbyMode::Squad => 4,
    };

    let parsed_teammates: Vec<String> = teammates_raw
        .and_then(|raw| serde_json::from_str::<Vec<String>>(&raw).ok())
        .unwrap_or_default();

    let resolved_teammates: Vec<String> = (0..no_of_players as usize)
        .map(|idx| {
            parsed_teammates
                .get(idx)
                .map(|s| s.trim())
                .filter(|s| !s.is_empty())
                .map(|s| s.to_string())
                .unwrap_or_else(|| format!("Player {}", idx + 1))
        })
        .collect();

    let mut payment_proof_file_url: Option<String> = None;
    if let Some(bytes) = file_bytes {
        let cloudinary = state.cloudinary.as_ref().ok_or_else(|| {
            error_json(
                StatusCode::SERVICE_UNAVAILABLE,
                "Cloudinary storage is not configured",
            )
        })?;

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

        let folder = format!("uploads/lobby_{id}");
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
            uploaded_by: None,
            created_at,
        };

        state
            .images
            .insert_one(&record)
            .await
            .map_err(|e| error_json(StatusCode::INTERNAL_SERVER_ERROR, format!("DB error: {e}")))?;

        payment_proof_file_url = Some(stored_path);
    }

    let new_team = TeamEntry {
        team_name,
        slot_number: next_slot,
        no_of_players,
        slot_status: SlotStatus::Proccessing,
        payment_proof_file_url,
        teammates: resolved_teammates,
    };

    let mut updated_teams = lobby.teams;
    updated_teams.push(new_team.clone());
    updated_teams.sort_by_key(|t| t.slot_number);

    let teams_bson = to_bson(&updated_teams)
        .map_err(|e| error_json(StatusCode::INTERNAL_SERVER_ERROR, format!("BSON error: {e}")))?;

    state
        .lobbies
        .update_one(doc! { "_id": oid }, doc! { "$set": { "teams": teams_bson } })
        .await
        .map_err(|e| error_json(StatusCode::INTERNAL_SERVER_ERROR, format!("DB error: {e}")))?;

    Ok((StatusCode::CREATED, Json(new_team)))
}
