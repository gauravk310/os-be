use std::sync::Arc;

use axum::{
    extract::State,
    http::{HeaderMap, StatusCode},
    Json,
};
use mongodb::bson::doc;

use crate::auth::authenticate_user;
use crate::models::{CreateLobbyRequest, ErrorResponse, Lobby, LobbyPublic, Role};
use crate::state::AppState;
use crate::utils::error_json;

/// GET /api/lobbies
pub async fn list_lobbies(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
) -> Result<Json<Vec<LobbyPublic>>, (StatusCode, Json<ErrorResponse>)> {
    let user = authenticate_user(&state, &headers).await?;

    let filter = if user.role == Role::Organizer {
        let organizer_id = user.id.map(|id| id.to_hex()).unwrap_or_default();
        doc! { "created_by": organizer_id }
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
        let lobby = cursor
            .deserialize_current()
            .map_err(|e| error_json(StatusCode::INTERNAL_SERVER_ERROR, format!("DB error: {e}")))?;
        lobbies.push(LobbyPublic::from(lobby));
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

    let name = payload.name.trim().to_string();
    let shift = payload.shift.trim().to_string();
    let time = payload.time.trim().to_string();

    if name.is_empty() {
        return Err(error_json(StatusCode::BAD_REQUEST, "Name is required"));
    }
    if shift.is_empty() {
        return Err(error_json(StatusCode::BAD_REQUEST, "Shift is required"));
    }
    if time.is_empty() {
        return Err(error_json(StatusCode::BAD_REQUEST, "Time is required"));
    }
    if payload.price < 0.0 || !payload.price.is_finite() {
        return Err(error_json(
            StatusCode::BAD_REQUEST,
            "Price must be a valid non-negative number",
        ));
    }
    if payload.no_of_matches == 0 {
        return Err(error_json(
            StatusCode::BAD_REQUEST,
            "Number of matches must be at least 1",
        ));
    }

    let mut new_lobby = Lobby {
        id: None,
        name,
        shift,
        time,
        price: payload.price,
        no_of_matches: payload.no_of_matches,
        team_format: payload.team_format,
        mode: payload.mode,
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
