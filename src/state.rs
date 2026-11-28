use mongodb::Collection;

use crate::models::{ImageRecord, Lobby, Organization, User};
use crate::utils::CloudinaryStorage;

pub struct AppState {
    pub users: Collection<User>,
    pub organizations: Collection<Organization>,
    pub lobbies: Collection<Lobby>,
    pub images: Collection<ImageRecord>,
    pub cloudinary: Option<CloudinaryStorage>,
    pub jwt_secret: String,
}
