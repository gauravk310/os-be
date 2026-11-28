use std::sync::Arc;

use axum::{
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    Json,
};
use mongodb::bson::{doc, oid::ObjectId, to_bson};

use crate::auth::authenticate_user;
use crate::models::lobby::UpdateLobbyRequest;
use crate::models::{CreateLobbyRequest, ErrorResponse, Lobby, LobbyPublic, Role};
use crate::state::AppState;
use crate::utils::error_json;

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
