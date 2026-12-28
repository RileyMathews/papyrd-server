use laravel::storage;
use uuid::Uuid;

use crate::{
    domain::publication::{NewPublication, NewPublicationAsset},
    epub, kosync_hash,
    models::publication::Publication,
    repositories::publications,
};

#[derive(Clone, Debug)]
pub struct IngestedEpub {
    pub title: String,
}

#[derive(Debug)]
pub enum IngestError {
    Duplicate,
    Invalid(String),
    App(laravel::Error),
}

pub async fn ingest_epub(
    original_filename: Option<String>,
    bytes: Vec<u8>,
) -> Result<IngestedEpub, IngestError> {
    let parsed =
        epub::parse_metadata(&bytes).map_err(|error| IngestError::Invalid(error.to_string()))?;

    if Publication::query()
        .filter(Publication::source_identifier.eq(&parsed.source_identifier))
        .exists()
        .await
        .map_err(IngestError::App)?
    {
        return Err(IngestError::Duplicate);
    }

    let title = parsed.title.clone();
    let publication_id = Uuid::new_v4();
    let asset_id = Uuid::new_v4();
    let relative_path = format!("epubs/{publication_id}.epub");
    let publication = NewPublication {
        id: publication_id,
        source_identifier: parsed.source_identifier,
        title: parsed.title,
        contributors: parsed.contributors,
        primary_asset: NewPublicationAsset {
            id: asset_id,
            storage_path: relative_path,
            media_type: "application/epub+zip".to_owned(),
            byte_size: bytes.len() as i64,
            partial_md5: Some(kosync_hash::partial_md5(&bytes)),
            original_filename,
        },
        cover_asset: parsed.cover_image.as_ref().map(|cover| {
            let id = Uuid::new_v4();
            NewPublicationAsset {
                id,
                storage_path: format!("covers/{id}.{}", cover.file_extension),
                media_type: cover.media_type.clone(),
                byte_size: cover.bytes.len() as i64,
                partial_md5: None,
                original_filename: None,
            }
        }),
    };

    let media = storage::disk("media").map_err(IngestError::App)?;
    let epub_path = &publication.primary_asset.storage_path;
    media
        .put(epub_path, bytes)
        .await
        .map_err(IngestError::App)?;

    if let Some((asset, cover)) = publication.cover_asset.as_ref().zip(parsed.cover_image)
        && let Err(error) = media.put(&asset.storage_path, cover.bytes).await
    {
        remove_failed_asset(&media, epub_path).await;
        return Err(IngestError::App(error));
    }

    if let Err(error) = publications::create_publication(&publication).await {
        remove_failed_asset(&media, epub_path).await;
        if let Some(asset) = &publication.cover_asset {
            remove_failed_asset(&media, &asset.storage_path).await;
        }

        if is_duplicate_source_identifier_error(&error) {
            return Err(IngestError::Duplicate);
        }

        return Err(IngestError::App(error));
    }

    Ok(IngestedEpub { title })
}

async fn remove_failed_asset(media: &storage::Disk, path: &str) {
    if let Err(error) = media.delete(path).await {
        tracing::warn!(%path, error = ?error, "failed to clean up asset after ingest failure");
    }
}

fn is_duplicate_source_identifier_error(error: &laravel::Error) -> bool {
    matches!(
        error.downcast_ref::<laravel::db::DatabaseError>(),
        Some(laravel::db::DatabaseError::Database(error))
            if error.constraint.as_deref() == Some("publications_source_identifier_key")
    )
}
