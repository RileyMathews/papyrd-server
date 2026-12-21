use axum::{extract::Path, response::Redirect};
use laravel::{
    container::Inject,
    db::{self, col},
    http::{IntoResponse, Response},
    view::{data, view},
};
use serde::Serialize;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::{
    auth::{self, SessionJar},
    domain::{
        publication::{PublicationDetail, PublicationSummary},
        reading_progress::ReadingProgress,
    },
    error::AppError,
    handlers::nav::NavView,
    permissions::Permission,
    repositories::{publications, user_permissions},
    state::AppState,
};

use super::author_key_segment;

#[derive(Serialize)]
struct SyncStatusView {
    percentage: String,
    percentage_value: String,
    device: String,
    updated_at: String,
}

pub async fn index(SessionJar(jar): SessionJar) -> Result<Response, AppError> {
    let Some(user) = auth::current_user(&jar).await? else {
        return Ok(Redirect::to("/signin").into_response());
    };
    let permissions = user_permissions::permission_set_for_user(user.id).await?;
    let nav = NavView::from_permissions(&permissions);

    let books = book_cards(publications::list_publications().await?);
    Ok(view("pages.books", data! { books, nav, active_nav => "books" }).into_response())
}

pub async fn show(
    Path(publication_id): Path<Uuid>,
    SessionJar(jar): SessionJar,
) -> Result<Response, AppError> {
    let Some(user) = auth::current_user(&jar).await? else {
        return Ok(Redirect::to("/signin").into_response());
    };
    let permissions = user_permissions::permission_set_for_user(user.id).await?;
    let nav = NavView::from_permissions(&permissions);

    let Some(publication) = publications::find_publication_by_id(publication_id).await? else {
        return Ok(Redirect::to("/books").into_response());
    };
    let progress = match kosync_document_for_publication(&publication) {
        Some(document) => {
            db::table("reading_progress")
                .select([
                    "progress",
                    "percentage",
                    "device",
                    "device_id",
                    "updated_at",
                ])
                .filter(col("user_id").eq(user.id) & col("document").eq(document))
                .first::<ReadingProgress>()
                .await?
        }
        None => None,
    };

    let contributors: Vec<_> = publication
        .contributors
        .iter()
        .map(|contributor| {
            json!({
                "href": format!("/authors/{}", author_key_segment(&contributor.key())),
                "name": contributor.name,
                "role_suffix": contributor.role_suffix(),
            })
        })
        .collect();
    let sync_status = progress.map(|progress| {
        let percentage = progress.percentage.clamp(0.0, 1.0) * 100.0;
        SyncStatusView {
            percentage: format!("{percentage:.0}%"),
            percentage_value: percentage.to_string(),
            device: progress.device,
            updated_at: progress
                .updated_at
                .strftime("%Y-%m-%d %H:%M UTC")
                .to_string(),
        }
    });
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

pub(super) fn book_cards(publications: Vec<PublicationSummary>) -> Vec<Value> {
    publications
        .into_iter()
        .map(|publication| {
            let contributors: Vec<_> = publication
                .contributor_links
                .into_iter()
                .map(|link| {
                    json!({
                        "href": format!("/authors/{}", author_key_segment(&link.key)),
                        "name": link.name,
                    })
                })
                .collect();
            json!({
                "id": publication.id,
                "title": publication.title,
                "title_initial": publication.title_initial,
                "has_cover": publication.cover_image_path.is_some(),
                "contributors": contributors,
            })
        })
        .collect()
}

fn kosync_document_for_publication(publication: &PublicationDetail) -> Option<String> {
    publication
        .epub_partial_md5
        .as_deref()
        .filter(|value| !value.trim().is_empty())
        .map(str::to_owned)
}

pub async fn delete(
    state: Inject<AppState>,
    Path(publication_id): Path<Uuid>,
    SessionJar(jar): SessionJar,
) -> Result<Response, AppError> {
    let Some(user) = auth::current_user(&jar).await? else {
        return Ok(Redirect::to("/signin").into_response());
    };
    let permissions = user_permissions::permission_set_for_user(user.id).await?;
    permissions.require(Permission::PublicationDelete)?;

    let asset_paths = publications::delete_publication(publication_id).await?;

    for asset_path in asset_paths {
        let absolute_path = state.media_root().join(asset_path);

        if let Err(error) = tokio::fs::remove_file(&absolute_path).await
            && error.kind() != std::io::ErrorKind::NotFound
        {
            tracing::warn!(path = %absolute_path.display(), error = ?error, "failed to remove publication asset");
        }
    }

    Ok(Redirect::to("/books").into_response())
}
