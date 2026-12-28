use laravel::{auth::Authenticatable, hash::PasswordHash, model::model, time::Timestamp};
use uuid::Uuid;

#[model]
pub struct User {
    pub id: Uuid,
    pub username: String,
    pub normalized_username: String,
    #[serde(skip)]
    pub password_hash: PasswordHash,
    #[serde(skip)]
    pub kosync_userkey_hash: Option<String>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

impl Authenticatable for User {
    type Id = Uuid;

    fn auth_id(&self) -> Uuid {
        self.id
    }

    fn auth_password(&self) -> Option<&PasswordHash> {
        Some(&self.password_hash)
    }

    fn remember_token(&self) -> Option<&str> {
        None
    }
}
