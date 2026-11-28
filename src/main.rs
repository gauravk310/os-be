mod auth;
mod handlers;
mod models;
mod state;
mod utils;

use std::sync::Arc;

use axum::{
    routing::{get, post},
    Json, Router,
};
use mongodb::{bson::doc, options::IndexOptions, Client, IndexModel};
use serde::Serialize;

use crate::handlers::{lobby, storage};
use crate::models::{ImageRecord, Lobby, Organization, User};
use crate::state::AppState;
use crate::utils::{cors_layer_from_env, http_trace_layer, init_logger, CloudinaryStorage};

#[derive(Serialize)]
struct HelloResponse {
    message: &'static str,
}

async fn hello() -> Json<HelloResponse> {
    Json(HelloResponse {
        message: "Hello, world!",
    })
}

#[tokio::main]
async fn main() {
    dotenvy::dotenv().ok();
    init_logger();

    let mongo_uri = std::env::var("MONGODB_URI").expect("MONGODB_URI must be set in .env");
    let jwt_secret =
        std::env::var("JWT_SECRET").unwrap_or_else(|_| "dev-secret-change-in-production".into());

    let client = Client::with_uri_str(&mongo_uri)
        .await
        .expect("failed to connect to MongoDB");

    let db = client
        .default_database()
        .unwrap_or_else(|| client.database("qa"));
    let users = db.collection::<User>("users");
    let organizations = db.collection::<Organization>("organizations");
    let lobbies = db.collection::<Lobby>("lobbies");
    let images = db.collection::<ImageRecord>("images");

    let email_index = IndexModel::builder()
        .keys(doc! { "email": 1 })
        .options(IndexOptions::builder().unique(true).build())
        .build();
    users
        .create_index(email_index)
        .await
        .expect("failed to create unique email index");

    let cloudinary = CloudinaryStorage::from_env();
    if cloudinary.is_none() {
        tracing::warn!("Cloudinary environment variables not set; image upload/signed-url endpoints will return 503.");
    }

    let state = Arc::new(AppState {
        users,
        organizations,
        lobbies,
        images,
        cloudinary,
        jwt_secret,
    });

    let app = Router::new()
        .route("/hello", get(hello))
        .route("/api/signup", post(auth::signup))
        .route("/api/organizer-signup", post(auth::organizer_signup))
        .route("/api/login", post(auth::login))
        .route("/api/me", get(auth::me))
        .route("/api/organization/me", get(auth::my_organization))
        .route("/api/hosts", get(auth::list_hosts).post(auth::create_host))
        .route(
            "/api/lobbies",
            get(lobby::list_lobbies).post(lobby::create_lobby),
        )
        .route(
            "/api/lobbies/:id",
            get(lobby::get_lobby).patch(lobby::update_lobby),
        )
        .route("/api/public/lobbies/:id", get(lobby::get_public_lobby))
        .route(
            "/api/public/lobbies/:id/register",
            post(lobby::public_register_team),
        )
        .route("/api/images/upload", post(storage::upload_image))
        .route("/api/images/signed-url", get(storage::get_signed_url))
        .layer(cors_layer_from_env())
        .layer(http_trace_layer())
        .with_state(state);

    let port = std::env::var("PORT").unwrap_or_else(|_| "3000".into());
    let addr = format!("0.0.0.0:{port}");
    let listener = tokio::net::TcpListener::bind(&addr)
        .await
        .expect("failed to bind TCP listener");

    tracing::info!("Server listening on http://{addr}");

    axum::serve(listener, app)
        .await
        .expect("server error");
}
