use laravel::{prelude::*, view::View};

use crate::{models::user::User, repositories::publications};

use super::nav::NavView;

pub async fn index(Authenticated(user): Authenticated<User>) -> laravel::Result<View> {
    let nav = NavView::for_user(&user).await?;
    let authors = publications::list_authors().await?;
    Ok(view(
        "pages.authors",
        data! { authors, nav, active_nav => "authors" },
    ))
}

pub async fn show(
    Authenticated(user): Authenticated<User>,
    Params(author_key): Params<String>,
) -> laravel::Result<Response> {
    let author_key = author_key.trim().to_lowercase();
    let Some(author_name) = publications::find_author_name(&author_key).await? else {
        return Ok(redirect!(index).status(303).into_response());
    };
    let nav = NavView::for_user(&user).await?;
    let books = publications::list_publications_by_author(&author_key).await?;
    Ok(view(
        "pages.author_detail",
        data! { author_name, books, nav, active_nav => "authors" },
    )
    .into_response())
}
