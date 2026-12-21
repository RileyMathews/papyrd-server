use chrono::{DateTime, Utc};
use laravel::db::{self, Json, Row};
use uuid::Uuid;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ContributorRole {
    Author,
    Editor,
    Translator,
    Illustrator,
    Contributor,
}

impl ContributorRole {
    pub fn as_db_value(&self) -> &'static str {
        match self {
            Self::Author => "author",
            Self::Editor => "editor",
            Self::Translator => "translator",
            Self::Illustrator => "illustrator",
            Self::Contributor => "contributor",
        }
    }

    pub fn from_db_value(value: &str) -> Self {
        match value {
            "author" => Self::Author,
            "editor" => Self::Editor,
            "translator" => Self::Translator,
            "illustrator" => Self::Illustrator,
            _ => Self::Contributor,
        }
    }
}

impl std::fmt::Display for ContributorRole {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_db_value())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Contributor {
    pub name: String,
    pub role: ContributorRole,
}

impl Contributor {
    pub fn key(&self) -> String {
        self.name.to_lowercase()
    }

    pub fn role_suffix(&self) -> &'static str {
        match self.role {
            ContributorRole::Contributor => "",
            ContributorRole::Author => " (author)",
            ContributorRole::Editor => " (editor)",
            ContributorRole::Translator => " (translator)",
            ContributorRole::Illustrator => " (illustrator)",
        }
    }
}

#[derive(Clone, Debug)]
pub struct ContributorLink {
    pub name: String,
    pub key: String,
}

#[derive(Clone, Debug)]
pub struct PublicationSummary {
    pub id: Uuid,
    pub source_identifier: String,
    pub title: String,
    pub contributors: String,
    pub contributor_links: Vec<ContributorLink>,
    pub cover_image_path: Option<String>,
    pub title_initial: String,
}

#[derive(Clone, Debug)]
pub struct AuthorSummary {
    pub key: String,
    pub name: String,
    pub publication_count: i64,
    pub cover_publication_ids: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct PublicationDetail {
    pub id: Uuid,
    pub source_identifier: String,
    pub title: String,
    pub contributors: Vec<Contributor>,
    pub updated_at: DateTime<Utc>,
    pub cover_image_path: Option<String>,
    pub cover_image_media_type: Option<String>,
    pub title_initial: String,
    pub epub_path: Option<String>,
    pub epub_partial_md5: Option<String>,
    pub original_filename: Option<String>,
}

#[derive(Clone, Debug)]
pub struct OpdsPublicationSummary {
    pub id: Uuid,
    pub source_identifier: String,
    pub title: String,
    pub authors: Vec<String>,
    pub updated_at: DateTime<Utc>,
    pub cover_image_path: Option<String>,
}

pub const DEFAULT_PAGE_SIZE: i64 = 20;
pub const MAX_PAGE_SIZE: i64 = 100;

#[derive(Clone, Debug)]
pub struct PaginatedResult<T> {
    pub items: Vec<T>,
    pub total_items: i64,
}

#[derive(Clone, Debug)]
pub struct NewPublication {
    pub id: Uuid,
    pub source_identifier: String,
    pub title: String,
    pub contributors: Vec<Contributor>,
    pub primary_asset: NewPublicationAsset,
    pub cover_asset: Option<NewPublicationAsset>,
}

#[derive(Clone, Debug)]
pub struct NewPublicationAsset {
    pub id: Uuid,
    pub storage_path: String,
    pub media_type: String,
    pub byte_size: i64,
    pub partial_md5: Option<String>,
    pub original_filename: Option<String>,
}

impl db::FromRow for PublicationSummary {
    fn from_row(row: &Row) -> laravel::Result<Self> {
        let title: String = row.try_get("title")?;
        let Json(names): Json<Vec<String>> = row.try_get("contributor_names")?;
        Ok(Self {
            id: row.try_get("id")?,
            source_identifier: row.try_get("source_identifier")?,
            title_initial: title_initial(&title),
            title,
            contributors: row.try_get("contributors")?,
            contributor_links: names
                .into_iter()
                .filter(|name| !name.is_empty())
                .map(|name| ContributorLink {
                    key: name.to_lowercase(),
                    name,
                })
                .collect(),
            cover_image_path: row.try_get("cover_image_path")?,
        })
    }
}

impl db::FromRow for AuthorSummary {
    fn from_row(row: &Row) -> laravel::Result<Self> {
        Ok(Self {
            key: row.try_get("author_key")?,
            name: row.try_get("author_name")?,
            publication_count: row.try_get("publication_count")?,
            cover_publication_ids: row.try_get::<Json<Vec<String>>>("cover_publication_ids")?.0,
        })
    }
}

impl db::FromRow for PublicationDetail {
    fn from_row(row: &Row) -> laravel::Result<Self> {
        let title: String = row.try_get("title")?;
        let updated: laravel::time::Timestamp = row.try_get("updated_at")?;
        Ok(Self {
            id: row.try_get("id")?,
            source_identifier: row.try_get("source_identifier")?,
            title_initial: title_initial(&title),
            title,
            contributors: Vec::new(),
            updated_at: DateTime::from_timestamp_micros(updated.as_microsecond())
                .ok_or_else(|| laravel::Error::msg("Timestamp in updated_at is out of range"))?,
            cover_image_path: row.try_get("cover_image_path")?,
            cover_image_media_type: row.try_get("cover_image_media_type")?,
            epub_path: row.try_get("epub_path")?,
            epub_partial_md5: row.try_get("epub_partial_md5")?,
            original_filename: row.try_get("original_filename")?,
        })
    }
}

impl db::FromRow for OpdsPublicationSummary {
    fn from_row(row: &Row) -> laravel::Result<Self> {
        let updated: laravel::time::Timestamp = row.try_get("updated_at")?;
        Ok(Self {
            id: row.try_get("id")?,
            source_identifier: row.try_get("source_identifier")?,
            title: row.try_get("title")?,
            authors: row.try_get::<Json<Vec<String>>>("authors")?.0,
            updated_at: DateTime::from_timestamp_micros(updated.as_microsecond())
                .ok_or_else(|| laravel::Error::msg("Timestamp in updated_at is out of range"))?,
            cover_image_path: row.try_get("cover_image_path")?,
        })
    }
}

pub fn title_initial(title: &str) -> String {
    title
        .chars()
        .find(|character| character.is_alphanumeric())
        .map(|character| character.to_uppercase().collect())
        .unwrap_or_else(|| "?".to_owned())
}
