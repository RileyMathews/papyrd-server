use laravel::{
    model::model,
    time::{Timestamp, civil::Date},
};
use uuid::Uuid;

#[model]
pub struct Publication {
    pub id: Uuid,
    pub source_identifier: String,
    pub title: String,
    pub sort_title: Option<String>,
    pub description: Option<String>,
    pub language_code: Option<String>,
    pub publisher: Option<String>,
    pub published_on: Option<Date>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}
