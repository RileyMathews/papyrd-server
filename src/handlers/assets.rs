use axum::extract::Path;
use axum_extra::extract::PrivateCookieJar;
use laravel::{
    OrAbort,
    db::{self, col},
    http::{HeaderMap, IntoResponse, Redirect, Response, StatusCode, header},
    storage,
};
use uuid::Uuid;

use crate::auth::{self, SessionJar};

pub async fn download_epub(
    Path(publication_id): Path<Uuid>,
    headers: HeaderMap,
    SessionJar(jar): SessionJar,
) -> laravel::Result<Response> {
    let Some(_user) = authenticated_user(&jar, &headers).await? else {
        return Ok(Redirect::to("/signin")
            .status(StatusCode::SEE_OTHER)
            .into_response());
    };

    let (title, epub_path, original_filename) = db::table("publications as p")
        .join("assets as epub", col("epub.publication_id").eq(col("p.id")))
        .filter(col("p.id").eq(publication_id) & col("epub.kind").eq("primary_epub"))
        .select((
            "p.title",
            col("epub.storage_path").max(),
            col("epub.original_filename").max(),
        ))
        .group_by(["p.id"])
        .first::<(String, String, Option<String>)>()
        .await?
        .or_abort(StatusCode::NOT_FOUND)?;

    let filename = epub_download_filename(&title, original_filename.as_deref());
    Ok(storage::disk("media")?
        .download(&epub_path)
        .map_err(asset_path_error)?
        .name(filename)
        .content_type("application/epub+zip")
        .into_response())
}

pub async fn cover_image(
    Path(publication_id): Path<Uuid>,
    headers: HeaderMap,
    SessionJar(jar): SessionJar,
) -> laravel::Result<Response> {
    let Some(_user) = authenticated_user(&jar, &headers).await? else {
        return Ok(Redirect::to("/signin")
            .status(StatusCode::SEE_OTHER)
            .into_response());
    };

    let (cover_path, media_type) = db::table("assets")
        .filter(col("publication_id").eq(publication_id) & col("kind").eq("cover_image"))
        .select((col("storage_path").max(), col("media_type").max()))
        .group_by(["publication_id"])
        .first::<(String, String)>()
        .await?
        .or_abort(StatusCode::NOT_FOUND)?;

    Ok(storage::disk("media")?
        .response(&cover_path)
        .map_err(asset_path_error)?
        .content_type(media_type)
        .into_response())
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
    jar: &PrivateCookieJar,
    headers: &HeaderMap,
) -> laravel::Result<Option<crate::domain::user::User>> {
    if let Some(user) = auth::current_user(jar).await? {
        return Ok(Some(user));
    }

    auth::basic_auth_user(headers.get(header::AUTHORIZATION)).await
}
