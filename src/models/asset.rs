use laravel::{model::model, time::Timestamp};
use uuid::Uuid;

#[model]
pub struct Asset {
    pub id: Uuid,
    pub publication_id: Uuid,
    pub kind: String,
    pub storage_path: String,
    pub media_type: String,
    pub byte_size: Option<i64>,
    pub partial_md5: Option<String>,
    pub width: Option<i32>,
    pub height: Option<i32>,
    pub original_filename: Option<String>,
    pub created_at: Timestamp,
}
