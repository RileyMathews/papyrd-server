use laravel::{db, prelude::*, storage};
use uuid::Uuid;

use crate::models::{asset::Asset, publication::Publication};

pub mod downloads {
    use super::*;

    pub async fn show(Params(publication_id): Params<Uuid>) -> laravel::Result<Response> {
        let publication = Publication::query()
            .with_max(Publication::primary_epubs, Asset::storage_path)
            .with_max(Publication::primary_epubs, Asset::original_filename)
            .find(publication_id)
            .await?
            .or_abort(StatusCode::NOT_FOUND)?;
        let epub_path = publication
            .primary_epubs
            .max(Asset::storage_path)
            .or_abort(StatusCode::NOT_FOUND)?;
        let original_filename = publication.primary_epubs.max(Asset::original_filename);

        let filename = epub_download_filename(&publication.title, original_filename.as_deref());
        Ok(storage::disk("media")?
            .download(&epub_path)
            .map_err(asset_path_error)?
            .name(filename)
            .content_type("application/epub+zip")
            .into_response())
    }
}

pub mod covers {
    use super::*;

    pub async fn show(Params(publication_id): Params<Uuid>) -> laravel::Result<Response> {
        let (cover_path, media_type) = db::table("assets")
            .filter(Asset::publication_id.eq(publication_id) & Asset::kind.eq("cover_image"))
            .select((Asset::storage_path.max(), Asset::media_type.max()))
            .group_by([Asset::publication_id])
            .first::<(String, String)>()
            .await?
            .or_abort(StatusCode::NOT_FOUND)?;

        Ok(storage::disk("media")?
            .response(&cover_path)
            .map_err(asset_path_error)?
            .content_type(media_type)
            .into_response())
    }
}

fn epub_download_filename(title: &str, original_filename: Option<&str>) -> String {
    let filename = original_filename
        .map(sanitize_filename)
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| {
            let slug = title
                .chars()
                .map(|character| match character {
                    'a'..='z' | 'A'..='Z' | '0'..='9' => character,
                    _ => '_',
                })
                .collect::<String>()
                .trim_matches('_')
                .to_owned();

            if slug.is_empty() {
                "book".to_owned()
            } else {
                slug
            }
        });

    if filename.to_lowercase().ends_with(".epub") {
        filename
    } else {
        format!("{filename}.epub")
    }
}

fn sanitize_filename(input: &str) -> String {
    input
        .trim()
        .chars()
        .map(|character| match character {
            'a'..='z' | 'A'..='Z' | '0'..='9' | '.' | '-' | '_' | ' ' => character,
            _ => '_',
        })
        .collect::<String>()
        .trim_matches(['.', ' '])
        .to_owned()
}

fn asset_path_error(error: laravel::Error) -> laravel::Error {
    if error.is::<storage::InvalidPath>() {
        laravel::abort(StatusCode::NOT_FOUND)
    } else {
        error
    }
}
