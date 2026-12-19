use std::path::Path;

use laravel::db;
use uuid::Uuid;

use crate::{
    domain::publication::{NewPublication, NewPublicationAsset},
    epub,
    error::AppError,
    kosync_hash,
    state::AppState,
};

#[derive(Clone, Debug)]
pub struct IngestedEpub {
    pub title: String,
}

#[derive(Debug)]
pub enum IngestError {
    Duplicate,
    Invalid(String),
    App(AppError),
}

pub async fn ingest_epub(
    state: &AppState,
    original_filename: Option<String>,
    bytes: &[u8],
) -> Result<IngestedEpub, IngestError> {
    let parsed =
        epub::parse_metadata(bytes).map_err(|error| IngestError::Invalid(error.to_string()))?;

    if db::query!(
        "select exists(select 1 from publications where source_identifier = {parsed.source_identifier})",
    ).scalar()
        .await
        .map_err(AppError::from)
        .map_err(IngestError::App)?.unwrap_or(false)
    {
        return Err(IngestError::Duplicate);
    }

    let title = parsed.title.clone();
    let publication_id = Uuid::new_v4();
    let asset_id = Uuid::new_v4();
    let relative_path = format!("epubs/{publication_id}.epub");
    let absolute_path = state.media_root().join(&relative_path);
    let cover_file = parsed.cover_image.as_ref().map(|cover_image| {
        let cover_asset_id = Uuid::new_v4();
        let relative_path = format!("covers/{cover_asset_id}.{}", cover_image.file_extension);
        let absolute_path = state.media_root().join(&relative_path);

        (cover_asset_id, relative_path, absolute_path)
    });

    write_upload(&absolute_path, bytes)
        .await
        .map_err(IngestError::App)?;

    if let (Some(cover_image), Some((_, _, cover_absolute_path))) =
        (&parsed.cover_image, &cover_file)
    {
        write_upload(cover_absolute_path, &cover_image.bytes)
            .await
            .map_err(IngestError::App)?;
    }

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
            partial_md5: Some(kosync_hash::partial_md5(bytes)),
            original_filename,
        },
        cover_asset: match (&parsed.cover_image, &cover_file) {
            (Some(cover_image), Some((cover_asset_id, cover_relative_path, _))) => {
                Some(NewPublicationAsset {
                    id: *cover_asset_id,
                    storage_path: cover_relative_path.clone(),
                    media_type: cover_image.media_type.clone(),
                    byte_size: cover_image.bytes.len() as i64,
                    partial_md5: None,
                    original_filename: None,
                })
            }
            _ => None,
        },
    };

    if let Err(error) = persist_publication(&publication).await {
        let _ = tokio::fs::remove_file(&absolute_path).await;
        if let Some((_, _, cover_absolute_path)) = &cover_file {
            let _ = tokio::fs::remove_file(cover_absolute_path).await;
        }

        if is_duplicate_source_identifier_error(&error) {
            return Err(IngestError::Duplicate);
        }

        return Err(IngestError::App(error.into()));
    }

    Ok(IngestedEpub { title })
}

async fn persist_publication(publication: &NewPublication) -> laravel::Result<()> {
    db::transaction(async |tx| {
        let sort_title = publication.title.to_lowercase();
        db::query!(
            tx,
            "insert into publications (id, source_identifier, title, sort_title)
             values ({publication.id}, {publication.source_identifier}, {publication.title}, {sort_title})",
        )
        .insert()
        .await?;

        for (position, contributor) in publication.contributors.iter().enumerate() {
            let contributor_id = Uuid::new_v4();
            db::query!(
                tx,
                "insert into contributors (id, name) values ({contributor_id}, {contributor.name})",
            )
            .insert()
            .await?;

            let role = contributor.role.as_db_value();
            let position = position as i32;
            db::query!(
                tx,
                "insert into publication_contributors (publication_id, contributor_id, role, position)
                 values ({publication.id}, {contributor_id}, {role}, {position})",
            )
            .insert()
            .await?;
        }

        let assets = std::iter::once(("primary_epub", &publication.primary_asset))
            .chain(publication.cover_asset.as_ref().map(|asset| ("cover_image", asset)));
        for (kind, asset) in assets {
            db::query!(
                tx,
                "insert into assets (
                    id, publication_id, kind, storage_path, media_type, byte_size, partial_md5, original_filename
                 ) values (
                    {asset.id}, {publication.id}, {kind}, {asset.storage_path}, {asset.media_type},
                    {asset.byte_size}, {asset.partial_md5}, {asset.original_filename}
                 )",
            )
            .insert()
            .await?;
        }
        Ok(())
    })
    .await
}

async fn write_upload(path: &Path, bytes: &[u8]) -> Result<(), AppError> {
    if let Some(parent) = path.parent() {
        tokio::fs::create_dir_all(parent).await?;
    }

    tokio::fs::write(path, bytes).await?;
    Ok(())
}

fn is_duplicate_source_identifier_error(error: &laravel::Error) -> bool {
    matches!(
        error.downcast_ref::<laravel::db::DatabaseError>(),
        Some(laravel::db::DatabaseError::Database(error))
            if error.constraint.as_deref() == Some("publications_source_identifier_key")
    )
}
