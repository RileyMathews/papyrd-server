use laravel::{model::model, time::Timestamp};
use uuid::Uuid;

#[model]
pub struct User {
    pub id: Uuid,
    pub username: String,
    pub normalized_username: String,
    #[serde(skip)]
    pub password_hash: String,
    #[serde(skip)]
    pub kosync_userkey_hash: Option<String>,
    #[serde(skip)]
    pub session_version: Option<Uuid>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}
