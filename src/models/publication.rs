use laravel::{
    auth::policy,
    model::{HasMany, model},
    time::{Timestamp, civil::Date},
};
use uuid::Uuid;

use crate::permissions::Permission;

use super::{asset::Asset, user::User};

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
    #[has_many(filter = Asset::kind.eq("cover_image"))]
    pub cover_images: HasMany<Asset>,
    #[has_many(filter = Asset::kind.eq("primary_epub"))]
    pub primary_epubs: HasMany<Asset>,
}

pub struct PublicationPolicy;

#[policy]
impl PublicationPolicy {
    pub async fn upload(user: &User) -> laravel::Result<bool> {
        user.has_permission(Permission::PublicationUpload).await
    }

    pub async fn delete(user: &User) -> laravel::Result<bool> {
        user.has_permission(Permission::PublicationDelete).await
    }
}
