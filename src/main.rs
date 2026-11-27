mod auth;
mod lobby;
mod models;

use std::sync::Arc;

use axum::{
    routing::{get, post},
    Json, Router,
};
use mongodb::{bson::doc, options::IndexOptions, Client, IndexModel};
use serde::Serialize;

use crate::auth::AppState;
use crate::models::{Lobby, User};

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
    let lobbies = db.collection::<Lobby>("lobbies");

    let email_index = IndexModel::builder()
        .keys(doc! { "email": 1 })
        .options(IndexOptions::builder().unique(true).build())
        .build();
    users
        .create_index(email_index)
        .await
        .expect("failed to create unique email index");

    let state = Arc::new(AppState {
        users,
        lobbies,
        jwt_secret,
    });

    let app = Router::new()
        .route("/hello", get(hello))
        .route("/api/signup", post(auth::signup))
        .route("/api/login", post(auth::login))
        .route("/api/me", get(auth::me))
        .route("/api/hosts", get(auth::list_hosts).post(auth::create_host))
        .route(
            "/api/lobbies",
            get(lobby::list_lobbies).post(lobby::create_lobby),
        )
        .with_state(state);

    let port = std::env::var("PORT").unwrap_or_else(|_| "3000".into());
    let addr = format!("0.0.0.0:{port}");
    let listener = tokio::net::TcpListener::bind(&addr)
        .await
        .expect("failed to bind TCP listener");

    println!("Server listening on http://{addr}");

    axum::serve(listener, app)
        .await
        .expect("server error");
}
