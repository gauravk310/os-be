use std::sync::Arc;

use axum::{
    extract::State,
    http::{HeaderMap, StatusCode},
    Json,
};
use mongodb::bson::{doc, oid::ObjectId};

use crate::auth::{authenticate_user, create_token};
use crate::models::{
    AuthResponse, CreateHostRequest, ErrorResponse, LoginRequest, Organization,
    OrganizationPublic, OrganizerSignupRequest, Role, SignupRequest, User, UserPublic,
};
use crate::state::AppState;
use crate::utils::error_json;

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
        organization_id: None,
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

/// POST /api/organizer-signup
/// Creates an Organization document and an Organizer User linked via organizationId.
pub async fn organizer_signup(
    State(state): State<Arc<AppState>>,
    Json(payload): Json<OrganizerSignupRequest>,
) -> Result<(StatusCode, Json<AuthResponse>), (StatusCode, Json<ErrorResponse>)> {
    let name = payload.name.trim().to_string();
    let email = payload.email.trim().to_lowercase();
    let phone = payload.phone.trim().to_string();
    let password = payload.password;
    let org_name = payload.organization_name.trim().to_string();
    let logo_url = payload
        .logo_url
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let instagram = payload
        .instagram
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());

    if name.is_empty() {
        return Err(error_json(StatusCode::BAD_REQUEST, "Name is required"));
    }
    if email.is_empty() || !email.contains('@') {
        return Err(error_json(StatusCode::BAD_REQUEST, "Valid email is required"));
    }
    if phone.is_empty() {
        return Err(error_json(
            StatusCode::BAD_REQUEST,
            "Phone number is required",
        ));
    }
    if password.len() < 6 {
        return Err(error_json(
            StatusCode::BAD_REQUEST,
            "Password must be at least 6 characters",
        ));
    }
    if org_name.is_empty() {
        return Err(error_json(
            StatusCode::BAD_REQUEST,
            "Organization name is required",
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

    let new_org = Organization {
        id: None,
        name: org_name,
        logo_url,
        instagram,
        owner_id: None,
    };

    let org_insert = state
        .organizations
        .insert_one(&new_org)
        .await
        .map_err(|e| error_json(StatusCode::INTERNAL_SERVER_ERROR, format!("DB error: {e}")))?;

    let org_id = org_insert
        .inserted_id
        .as_object_id()
        .map(|id| id.to_hex())
        .ok_or_else(|| error_json(StatusCode::INTERNAL_SERVER_ERROR, "Failed to get org id"))?;

    let mut new_user = User {
        id: None,
        name,
        email,
        phone: Some(phone),
        password: hashed_password,
        role: Role::Organizer,
        organization_id: Some(org_id.clone()),
        created_by: None,
    };

    let user_insert = state
        .users
        .insert_one(&new_user)
        .await
        .map_err(|e| error_json(StatusCode::INTERNAL_SERVER_ERROR, format!("DB error: {e}")))?;

    new_user.id = user_insert.inserted_id.as_object_id();

    if let (Some(org_oid), Some(user_id)) = (
        org_insert.inserted_id.as_object_id(),
        new_user.id.map(|id| id.to_hex()),
    ) {
        let _ = state
            .organizations
            .update_one(
                doc! { "_id": org_oid },
                doc! { "$set": { "owner_id": user_id } },
            )
            .await;
    }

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

/// GET /api/me
pub async fn me(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
) -> Result<Json<UserPublic>, (StatusCode, Json<ErrorResponse>)> {
    let user = authenticate_user(&state, &headers).await?;
    Ok(Json(UserPublic::from(user)))
}

/// GET /api/organization/me
pub async fn my_organization(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
) -> Result<Json<OrganizationPublic>, (StatusCode, Json<ErrorResponse>)> {
    let user = authenticate_user(&state, &headers).await?;
    let org_id = user.organization_id.ok_or_else(|| {
        error_json(
            StatusCode::NOT_FOUND,
            "No organization linked to this user",
        )
    })?;

    let oid = ObjectId::parse_str(&org_id)
        .map_err(|_| error_json(StatusCode::BAD_REQUEST, "Invalid organization id"))?;

    let org = state
        .organizations
        .find_one(doc! { "_id": oid })
        .await
        .map_err(|e| error_json(StatusCode::INTERNAL_SERVER_ERROR, format!("DB error: {e}")))?
        .ok_or_else(|| error_json(StatusCode::NOT_FOUND, "Organization not found"))?;

    Ok(Json(OrganizationPublic::from(org)))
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
        organization_id: organizer.organization_id.clone(),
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
