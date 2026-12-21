use axum::{extract::Path, response::Redirect};
use laravel::{
    http::{IntoResponse, Response},
    view::{data, view},
};
use serde_json::json;

use crate::{
    auth::{self, SessionJar},
    error::AppError,
    handlers::nav::NavView,
    repositories::{publications, user_permissions},
};

use super::{author_key_segment, books::book_cards};

pub async fn index(SessionJar(jar): SessionJar) -> Result<Response, AppError> {
    let Some(user) = auth::current_user(&jar).await? else {
        return Ok(Redirect::to("/signin").into_response());
    };
    let permissions = user_permissions::permission_set_for_user(user.id).await?;
    let nav = NavView::from_permissions(&permissions);

    let authors: Vec<_> = publications::list_authors()
        .await?
        .into_iter()
        .map(|author| {
            json!({
                "href": format!("/authors/{}", author_key_segment(&author.key)),
                "name": author.name,
                "publication_count": author.publication_count,
                "cover_publication_ids": author.cover_publication_ids,
            })
        })
        .collect();
    Ok(view(
        "pages.authors",
        data! { authors, nav, active_nav => "authors" },
    )
    .into_response())
}

pub async fn show(
    Path(author_key): Path<String>,
    SessionJar(jar): SessionJar,
) -> Result<Response, AppError> {
    let Some(user) = auth::current_user(&jar).await? else {
        return Ok(Redirect::to("/signin").into_response());
    };
    let permissions = user_permissions::permission_set_for_user(user.id).await?;
    let nav = NavView::from_permissions(&permissions);

    let author_key = author_key.trim().to_lowercase();
    let Some(author_name) = publications::find_author_name(&author_key).await? else {
        return Ok(Redirect::to("/authors").into_response());
    };
    let books = book_cards(publications::list_publications_by_author(&author_key).await?);
    Ok(view(
        "pages.author_detail",
        data! { author_name, books, nav, active_nav => "authors" },
    )
    .into_response())
}
