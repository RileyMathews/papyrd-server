use laravel::{model::model, time::Timestamp};
use uuid::Uuid;

#[model]
pub struct Contributor {
    pub id: Uuid,
    pub name: String,
    pub sort_name: Option<String>,
    pub created_at: Timestamp,
}
