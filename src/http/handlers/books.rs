use laravel::{prelude::*, time::Timestamp, view::View};
use serde::Serialize;
use uuid::Uuid;

use crate::{
    actions,
    domain::{publication::Contributor, reading_progress::ReadingProgress},
    models::user::User,
    permissions::Permission,
    repositories::{publications, user_permissions},
    state::AppState,
};

mod uploads;

use super::nav::NavView;
pub use uploads::{create, store};

#[derive(Serialize)]
struct ContributorView<'a> {
    key: String,
    name: &'a str,
    role_suffix: &'static str,
}

impl<'a> From<&'a Contributor> for ContributorView<'a> {
    fn from(contributor: &'a Contributor) -> Self {
        Self {
            key: contributor.key(),
            name: &contributor.name,
            role_suffix: contributor.role_suffix(),
        }
    }
}

#[derive(Serialize)]
struct SyncStatusView {
    percentage: String,
    percentage_value: f64,
    device: String,
    updated_at: Timestamp,
}

impl From<ReadingProgress> for SyncStatusView {
    fn from(progress: ReadingProgress) -> Self {
        let percentage = progress.percentage.clamp(0.0, 1.0) * 100.0;
        Self {
            percentage: format!("{percentage:.0}%"),
            percentage_value: percentage,
            device: progress.device,
            updated_at: progress.updated_at,
        }
    }
}

pub async fn home(user: Authenticated<User>) -> laravel::Result<View> {
    index(user).await
}

pub async fn index(Authenticated(user): Authenticated<User>) -> laravel::Result<View> {
    let nav = NavView::for_user(&user).await?;
    let books = publications::list_publications().await?;
    Ok(view(
        "pages.books",
        data! { books, nav, active_nav => "books" },
    ))
}

pub async fn show(
    Authenticated(user): Authenticated<User>,
    Params(publication_id): Params<Uuid>,
) -> laravel::Result<Response> {
    let Some(publication) = publications::find_publication_by_id(publication_id).await? else {
        return Ok(redirect!(index).status(303).into_response());
    };
    let nav = NavView::for_user(&user).await?;
    let document = publication
        .epub_partial_md5
        .as_deref()
        .filter(|value| !value.trim().is_empty());
    let progress = match document {
        Some(document) => ReadingProgress::find(user.id, document).await?,
        None => None,
    };

    let contributors: Vec<_> = publication
        .contributors
        .iter()
        .map(ContributorView::from)
        .collect();
    let sync_status = progress.map(SyncStatusView::from);
    Ok(view(
        "pages.book_detail",
        data! {
            id => publication.id,
            title => publication.title,
            has_cover => publication.cover_image_path.is_some(),
            title_initial => publication.title_initial,
            has_epub => publication.epub_path.is_some(),
            source_identifier => publication.source_identifier,
            original_filename => publication.original_filename,
            contributors,
            sync_status,
            nav,
            active_nav => "books",
        },
    )
    .into_response())
}

pub async fn destroy(
    Authenticated(user): Authenticated<User>,
    state: Inject<AppState>,
    Params(publication_id): Params<Uuid>,
) -> laravel::Result<Redirect> {
    let permissions = user_permissions::permission_set_for_user(user.id).await?;
    permissions.require(Permission::PublicationDelete)?;

    actions::books::delete(&state, publication_id).await?;
    Ok(redirect!(index).status(303))
}
