use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use axum::{
    extract::State,
    http::{header, HeaderMap, StatusCode},
    Json,
};
use jsonwebtoken::{decode, encode, DecodingKey, EncodingKey, Header, Validation};
use mongodb::{bson::doc, Collection};
use serde::{Deserialize, Serialize};

use crate::models::{
    AuthResponse, CreateHostRequest, ErrorResponse, ImageRecord, Lobby, LoginRequest, Role,
    SignupRequest, User, UserPublic,
};
use crate::storage::CloudinaryStorage;

pub struct AppState {
    pub users: Collection<User>,
    pub lobbies: Collection<Lobby>,
    pub images: Collection<ImageRecord>,
    pub cloudinary: Option<CloudinaryStorage>,
    pub jwt_secret: String,
}

#[derive(Debug, Serialize, Deserialize)]
struct Claims {
    sub: String,
    email: String,
    name: String,
    #[serde(default)]
    role: Role,
    exp: usize,
}

pub(crate) fn error_json(
    status: StatusCode,
    msg: impl Into<String>,
) -> (StatusCode, Json<ErrorResponse>) {
    (status, Json(ErrorResponse { error: msg.into() }))
}

fn create_token(user: &User, secret: &str) -> Result<String, jsonwebtoken::errors::Error> {
    let expiration = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as usize
        + 60 * 60 * 24 * 7; // 7 days

    let claims = Claims {
        sub: user.id.map(|id| id.to_hex()).unwrap_or_default(),
        email: user.email.clone(),
        name: user.name.clone(),
        role: user.role,
        exp: expiration,
    };

    encode(
        &Header::default(),
        &claims,
        &EncodingKey::from_secret(secret.as_bytes()),
    )
}

/// POST /api/signup
pub async fn signup(
    State(state): State<Arc<AppState>>,
    Json(payload): Json<SignupRequest>,
) -> Result<(StatusCode, Json<AuthResponse>), (StatusCode, Json<ErrorResponse>)> {
    let name = payload.name.trim().to_string();
    let email = payload.email.trim().to_lowercase();
    let password = payload.password;

    if name.is_empty() {
        return Err(error_json(StatusCode::BAD_REQUEST, "Name is required"));
    }
    if email.is_empty() || !email.contains('@') {
        return Err(error_json(StatusCode::BAD_REQUEST, "Valid email is required"));
    }
    if password.len() < 6 {
        return Err(error_json(
            StatusCode::BAD_REQUEST,
            "Password must be at least 6 characters",
        ));
    }

    let existing = state
        .users
        .find_one(doc! { "email": &email })
        .await
        .map_err(|e| error_json(StatusCode::INTERNAL_SERVER_ERROR, format!("DB error: {e}")))?;

    if existing.is_some() {
        return Err(error_json(
            StatusCode::CONFLICT,
            "An account with this email already exists",
        ));
    }

    let hashed_password = bcrypt::hash(&password, bcrypt::DEFAULT_COST)
        .map_err(|e| error_json(StatusCode::INTERNAL_SERVER_ERROR, format!("Hash error: {e}")))?;

    let phone = payload
        .phone
        .map(|p| p.trim().to_string())
        .filter(|p| !p.is_empty());

    let mut new_user = User {
        id: None,
        name,
        email,
        phone,
        password: hashed_password,
        role: payload.role.unwrap_or_default(),
        created_by: None,
    };

    let insert_res = state
        .users
        .insert_one(&new_user)
        .await
        .map_err(|e| error_json(StatusCode::INTERNAL_SERVER_ERROR, format!("DB error: {e}")))?;

    new_user.id = insert_res.inserted_id.as_object_id();

    let token = create_token(&new_user, &state.jwt_secret)
        .map_err(|e| error_json(StatusCode::INTERNAL_SERVER_ERROR, format!("Token error: {e}")))?;

    Ok((
        StatusCode::CREATED,
        Json(AuthResponse {
            token,
            user: UserPublic::from(new_user),
        }),
    ))
}

/// POST /api/login
pub async fn login(
    State(state): State<Arc<AppState>>,
    Json(payload): Json<LoginRequest>,
) -> Result<Json<AuthResponse>, (StatusCode, Json<ErrorResponse>)> {
    let email = payload.email.trim().to_lowercase();
    let password = payload.password;

    if email.is_empty() || password.is_empty() {
        return Err(error_json(
            StatusCode::BAD_REQUEST,
            "Email and password are required",
        ));
    }

    let user = state
        .users
        .find_one(doc! { "email": &email })
        .await
        .map_err(|e| error_json(StatusCode::INTERNAL_SERVER_ERROR, format!("DB error: {e}")))?
        .ok_or_else(|| error_json(StatusCode::UNAUTHORIZED, "Invalid email or password"))?;

    let is_valid = bcrypt::verify(&password, &user.password)
        .map_err(|e| error_json(StatusCode::INTERNAL_SERVER_ERROR, format!("Verify error: {e}")))?;

    if !is_valid {
        return Err(error_json(
            StatusCode::UNAUTHORIZED,
            "Invalid email or password",
        ));
    }

    let token = create_token(&user, &state.jwt_secret)
        .map_err(|e| error_json(StatusCode::INTERNAL_SERVER_ERROR, format!("Token error: {e}")))?;

    Ok(Json(AuthResponse {
        token,
        user: UserPublic::from(user),
    }))
}

pub(crate) async fn authenticate_user(
    state: &AppState,
    headers: &HeaderMap,
) -> Result<User, (StatusCode, Json<ErrorResponse>)> {
    let auth_header = headers
        .get(header::AUTHORIZATION)
        .and_then(|val| val.to_str().ok())
        .ok_or_else(|| error_json(StatusCode::UNAUTHORIZED, "Missing Authorization header"))?;

    let token = auth_header
        .strip_prefix("Bearer ")
        .ok_or_else(|| error_json(StatusCode::UNAUTHORIZED, "Invalid Authorization scheme"))?;

    let token_data = decode::<Claims>(
        token,
        &DecodingKey::from_secret(state.jwt_secret.as_bytes()),
        &Validation::default(),
    )
    .map_err(|_| error_json(StatusCode::UNAUTHORIZED, "Invalid or expired token"))?;

    state
        .users
        .find_one(doc! { "email": &token_data.claims.email })
        .await
        .map_err(|e| error_json(StatusCode::INTERNAL_SERVER_ERROR, format!("DB error: {e}")))?
        .ok_or_else(|| error_json(StatusCode::UNAUTHORIZED, "User not found"))
}

/// GET /api/me
pub async fn me(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
) -> Result<Json<UserPublic>, (StatusCode, Json<ErrorResponse>)> {
    let user = authenticate_user(&state, &headers).await?;
    Ok(Json(UserPublic::from(user)))
}

/// GET /api/hosts
pub async fn list_hosts(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
) -> Result<Json<Vec<UserPublic>>, (StatusCode, Json<ErrorResponse>)> {
    let user = authenticate_user(&state, &headers).await?;
    if user.role != Role::Organizer && user.role != Role::Superadmin {
        return Err(error_json(
            StatusCode::FORBIDDEN,
            "Only organizers can view hosts",
        ));
    }

    let filter = if user.role == Role::Superadmin {
        doc! { "role": "host" }
    } else {
        let organizer_id = user.id.map(|id| id.to_hex()).unwrap_or_default();
        doc! { "role": "host", "created_by": organizer_id }
    };

    let mut cursor = state
        .users
        .find(filter)
        .await
        .map_err(|e| error_json(StatusCode::INTERNAL_SERVER_ERROR, format!("DB error: {e}")))?;

    let mut hosts = Vec::new();
    while cursor
        .advance()
        .await
        .map_err(|e| error_json(StatusCode::INTERNAL_SERVER_ERROR, format!("DB error: {e}")))?
    {
        let host = cursor
            .deserialize_current()
            .map_err(|e| error_json(StatusCode::INTERNAL_SERVER_ERROR, format!("DB error: {e}")))?;
        hosts.push(UserPublic::from(host));
    }

    Ok(Json(hosts))
}

/// POST /api/hosts
pub async fn create_host(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Json(payload): Json<CreateHostRequest>,
) -> Result<(StatusCode, Json<UserPublic>), (StatusCode, Json<ErrorResponse>)> {
    let organizer = authenticate_user(&state, &headers).await?;
    if organizer.role != Role::Organizer && organizer.role != Role::Superadmin {
        return Err(error_json(
            StatusCode::FORBIDDEN,
            "Only organizers can create hosts",
        ));
    }

    let name = payload.name.trim().to_string();
    let phone = payload.phone.trim().to_string();
    let email = payload.email.trim().to_lowercase();
    let password = payload.password;

    if name.is_empty() {
        return Err(error_json(StatusCode::BAD_REQUEST, "Name is required"));
    }
    if phone.is_empty() {
        return Err(error_json(StatusCode::BAD_REQUEST, "Phone is required"));
    }
    if email.is_empty() || !email.contains('@') {
        return Err(error_json(StatusCode::BAD_REQUEST, "Valid email is required"));
    }
    if password.len() < 6 {
        return Err(error_json(
            StatusCode::BAD_REQUEST,
            "Password must be at least 6 characters",
        ));
    }

    let existing = state
        .users
        .find_one(doc! { "email": &email })
        .await
        .map_err(|e| error_json(StatusCode::INTERNAL_SERVER_ERROR, format!("DB error: {e}")))?;

    if existing.is_some() {
        return Err(error_json(
            StatusCode::CONFLICT,
            "An account with this email already exists",
        ));
    }

    let hashed_password = bcrypt::hash(&password, bcrypt::DEFAULT_COST)
        .map_err(|e| error_json(StatusCode::INTERNAL_SERVER_ERROR, format!("Hash error: {e}")))?;

    let mut new_host = User {
        id: None,
        name,
        email,
        phone: Some(phone),
        password: hashed_password,
        role: Role::Host,
        created_by: organizer.id.map(|id| id.to_hex()),
    };

    let insert_res = state
        .users
        .insert_one(&new_host)
        .await
        .map_err(|e| error_json(StatusCode::INTERNAL_SERVER_ERROR, format!("DB error: {e}")))?;

    new_host.id = insert_res.inserted_id.as_object_id();

    Ok((StatusCode::CREATED, Json(UserPublic::from(new_host))))
}
