use askama::Template;
use axum::{
    extract::Path,
    response::{Html, Redirect},
};
use laravel::{
    db,
    http::{IntoResponse, Response},
};

use crate::{
    auth::{self, SessionJar},
    domain::publication::{AuthorSummary, PublicationSummary, catalog},
    error::AppError,
    handlers::nav::NavView,
    permissions::PermissionSet,
};

#[derive(Template)]
#[template(path = "pages/authors.html")]
struct AuthorsTemplate<'a> {
    authors: &'a [AuthorSummary],
    nav: NavView,
    active_nav: &'static str,
}

#[derive(Template)]
#[template(path = "pages/author_detail.html")]
struct AuthorDetailTemplate<'a> {
    author_name: &'a str,
    publications: &'a [PublicationSummary],
    nav: NavView,
    active_nav: &'static str,
}

pub async fn index(SessionJar(jar): SessionJar) -> Result<Response, AppError> {
    let Some(user) = auth::current_user(&jar).await? else {
        return Ok(Redirect::to("/signin").into_response());
    };
    let permissions = PermissionSet::for_user(user.id).await?;
    let nav = NavView::from_permissions(&permissions);

    let authors = catalog::list_authors().await?;
    let html = AuthorsTemplate {
        authors: &authors,
        nav,
        active_nav: "authors",
    }
    .render()?;

    Ok(Html(html).into_response())
}

pub async fn show(
    Path(author_key): Path<String>,
    SessionJar(jar): SessionJar,
) -> Result<Response, AppError> {
    let Some(user) = auth::current_user(&jar).await? else {
        return Ok(Redirect::to("/signin").into_response());
    };
    let permissions = PermissionSet::for_user(user.id).await?;
    let nav = NavView::from_permissions(&permissions);

    let author_key = author_key.trim().to_lowercase();
    let Some(author_name) = catalog::find_author_name(&author_key).await? else {
        return Ok(Redirect::to("/authors").into_response());
    };
    let author_publications = db::query!(
        "select
            p.id, p.source_identifier, p.title, max(cover.storage_path) as cover_image_path,
            coalesce(string_agg(distinct c_all.name, ', ' order by c_all.name), 'No contributors listed') as contributors,
            to_json(array_remove(array_agg(distinct c_all.name), null)) as contributor_names
         from publications p
         join publication_contributors pc_author on pc_author.publication_id = p.id and pc_author.role = 'author'
         join contributors c_author on c_author.id = pc_author.contributor_id
         left join publication_contributors pc_all on pc_all.publication_id = p.id
         left join contributors c_all on c_all.id = pc_all.contributor_id
         left join assets cover on cover.publication_id = p.id and cover.kind = 'cover_image'
         where lower(c_author.name) = {author_key}
         group by p.id
         order by lower(coalesce(p.sort_title, p.title)), p.created_at desc",
    )
    .select_as::<PublicationSummary>()
    .await?;

    let html = AuthorDetailTemplate {
        author_name: &author_name,
        publications: &author_publications,
        nav,
        active_nav: "authors",
    }
    .render()?;

    Ok(Html(html).into_response())
}
