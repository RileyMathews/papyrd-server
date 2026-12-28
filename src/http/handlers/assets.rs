use axum::extract::Path;
use laravel::{
    OrAbort,
    auth::Auth,
    db,
    http::{HeaderMap, IntoResponse, Redirect, Response, StatusCode, header},
    storage,
};
use uuid::Uuid;

use crate::{
    auth,
    models::{asset::Asset, publication::Publication, user::User},
};

pub mod downloads {
    use super::*;

    pub async fn show(
        Path(publication_id): Path<Uuid>,
        headers: HeaderMap,
        auth: Auth<User>,
    ) -> laravel::Result<Response> {
        let Some(_user) = authenticated_user(&auth, &headers).await? else {
            return Ok(Redirect::to("/login")
                .status(StatusCode::SEE_OTHER)
                .into_response());
        };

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

    pub async fn show(
        Path(publication_id): Path<Uuid>,
        headers: HeaderMap,
        auth: Auth<User>,
    ) -> laravel::Result<Response> {
        let Some(_user) = authenticated_user(&auth, &headers).await? else {
            return Ok(Redirect::to("/login")
                .status(StatusCode::SEE_OTHER)
                .into_response());
        };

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

async fn authenticated_user(
    auth: &Auth<User>,
    headers: &HeaderMap,
) -> laravel::Result<Option<User>> {
    if let Some(user) = auth.user().await? {
        return Ok(Some(user));
    }

    auth::basic_auth_user(headers.get(header::AUTHORIZATION)).await
}
